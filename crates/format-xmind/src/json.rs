use crate::FormatError;
use serde::Deserialize;
use serde_json::Value;

/// JSON 嵌套层数上限。一层主题占三层 JSON，对应大约 2,700 层主题。
pub const MAX_JSON_DEPTH: usize = 8_192;

/// 超过这个层数就换到大栈线程里解析。serde_json 默认的递归上限是 128。
const INLINE_DEPTH: usize = 100;
const DEEP_PARSE_STACK: usize = 256 * 1024 * 1024;

/// 不解析，只数括号，得到最大嵌套层数。
pub(crate) fn nesting_depth(bytes: &[u8]) -> usize {
    let (mut depth, mut max) = (0usize, 0usize);
    let (mut in_string, mut escaped) = (false, false);
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                max = max.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Value, FormatError> {
    parse_located(bytes).map_err(|(e, _)| e)
}

/// 语法出错时另外给出错在第几个字节。
pub(crate) fn parse_located(bytes: &[u8]) -> Result<Value, (FormatError, Option<usize>)> {
    let located = |e: serde_json::Error| {
        // 没有位置信息时行号是 0。
        let at = (e.line() > 0).then(|| {
            let lines = bytes.split_inclusive(|&b| b == b'\n');
            let before: usize = lines
                .take(e.line().saturating_sub(1))
                .map(<[u8]>::len)
                .sum();
            before.saturating_add(e.column()).min(bytes.len())
        });
        (FormatError::from(e), at)
    };
    let depth = nesting_depth(bytes);
    if depth > MAX_JSON_DEPTH {
        let max = MAX_JSON_DEPTH;
        return Err((FormatError::TooDeep { depth, max }, None));
    }
    if depth <= INLINE_DEPTH {
        return serde_json::from_slice(bytes).map_err(located);
    }
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("deep-json".into())
            .stack_size(DEEP_PARSE_STACK)
            .spawn_scoped(scope, || -> Result<Value, serde_json::Error> {
                let mut de = serde_json::Deserializer::from_slice(bytes);
                de.disable_recursion_limit();
                let value = Value::deserialize(&mut de)?;
                de.end()?;
                Ok(value)
            })
            .map_err(|e| (FormatError::from(e), None))?;
        match worker.join() {
            Ok(result) => result.map_err(located),
            Err(_) => Err((FormatError::Json("解析线程异常退出".into()), None)),
        }
    })
}

/// 用显式栈拆掉一个 JSON 值。serde_json 释放嵌套的值是逐层递归的，
/// 几千层深的值在调试版的普通线程栈（2 MB）上释放会栈溢出。
/// 拆的时候把子值逐个取出放进栈里，每次真正释放的都只是一层。
pub(crate) fn drop_deep(value: Value) {
    let mut stack = vec![value];
    while let Some(mut value) = stack.pop() {
        match &mut value {
            Value::Array(items) => stack.append(items),
            Value::Object(map) => {
                let taken = std::mem::take(map);
                stack.extend(taken.into_iter().map(|(_, v)| v));
            }
            _ => {}
        }
    }
}
