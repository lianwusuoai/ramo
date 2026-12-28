//! 给脚本和 AI Agent 用的两条本机扩展命令（不对应原版功能，登记在 catalog 的 ENGINE_ONLY）：
//!
//! - `edit.batch`：在**同一个事务**里依次执行一组修改。全部成功才记入历史，
//!   撤销一次整组还原；任何一条失败，整组回滚，文档、历史和未保存状态都回到执行前。
//!   后面的命令可以用 `{"$ref": "0.id"}` 引用前面命令的返回值，例如先新增主题再给它加子主题。
//! - `doc.preview`：把当前画布（或一个分支）渲染成 PNG 缩略图，返回 base64。
//!   让看不到窗口的 Agent 也能检查排版效果；只读，不写磁盘。

use super::*;

/// 一组最多多少条命令，防止一次请求占住界面线程太久。
const MAX_BATCH: usize = 2_000;
/// 缩略图最长边的默认值和上限（像素）。
const DEFAULT_PREVIEW_SIDE: u32 = 1_600;
const MAX_PREVIEW_SIDE: u32 = 4_096;

pub(super) fn batch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let calls = args
        .get("commands")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("commands 必须是数组".into()))?;
    if calls.is_empty() {
        return Err(CommandError::BadArgs("commands 不能为空".into()));
    }
    if calls.len() > MAX_BATCH {
        return Err(CommandError::BadArgs(format!(
            "一组最多 {MAX_BATCH} 条命令，收到 {} 条",
            calls.len()
        )));
    }
    let mut results: Vec<Value> = Vec::with_capacity(calls.len());
    for (index, call) in calls.iter().enumerate() {
        let step = |source: CommandError, command: &str| CommandError::Step {
            index,
            command: command.to_string(),
            source: Box::new(source),
        };
        let id = call
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| step(CommandError::BadArgs("缺少命令 id".into()), "?"))?;
        let spec = find(id).ok_or_else(|| step(CommandError::UnknownCommand(id.into()), id))?;
        if matches!(spec.id, "assist.apply" | "edit.batch") {
            return Err(step(
                CommandError::BadArgs("不能嵌套 edit.batch".into()),
                id,
            ));
        }
        if !matches!(spec.effect, Effect::Edit | Effect::Query) || spec.id.starts_with("ai.") {
            return Err(step(
                CommandError::BadArgs(
                    "edit.batch 只接受修改文档和只读查询的命令；打开、保存、导出、撤销和 ai.* 命令要单独执行"
                        .into(),
                ),
                id,
            ));
        }
        let raw = match call.get("args") {
            None | Some(Value::Null) => Args::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(step(
                    CommandError::BadArgs("args 必须是 JSON 对象".into()),
                    id,
                ));
            }
        };
        let resolved = resolve_refs(raw, &results).map_err(|e| step(e, id))?;
        spec.check_args(&resolved).map_err(|e| step(e, id))?;
        let value = (spec.run)(session, &resolved).map_err(|e| step(e, id))?;
        results.push(value);
    }
    Ok(json!({ "count": results.len(), "results": results }))
}

/// 把参数里的 `{"$ref": "<序号>.<字段>…"}` 换成前面命令的返回值。
/// 只认整值是这种对象的位置（顶层参数值和数组元素），不改写普通文字。
fn resolve_refs(args: Args, results: &[Value]) -> Result<Args, CommandError> {
    let mut out = Args::new();
    for (key, value) in args {
        out.insert(key, resolve_value(value, results)?);
    }
    Ok(out)
}

fn resolve_value(value: Value, results: &[Value]) -> Result<Value, CommandError> {
    match value {
        Value::Object(map) if map.len() == 1 && map.contains_key("$ref") => {
            let path = map
                .get("$ref")
                .and_then(Value::as_str)
                .ok_or_else(|| CommandError::BadArgs("$ref 必须是文字，例如 \"0.id\"".into()))?;
            lookup(path, results)
        }
        Value::Array(items) => items
            .into_iter()
            .map(|item| resolve_value(item, results))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        other => Ok(other),
    }
}

fn lookup(path: &str, results: &[Value]) -> Result<Value, CommandError> {
    let mut parts = path.split('.');
    let first = parts.next().unwrap_or_default();
    let index: usize = first
        .parse()
        .map_err(|_| CommandError::BadArgs(format!("$ref「{path}」要以前面命令的序号开头")))?;
    let mut current = results.get(index).ok_or_else(|| {
        CommandError::BadArgs(format!("$ref「{path}」引用的第 {index} 条命令还没有执行"))
    })?;
    for part in parts {
        current = match current {
            Value::Object(map) => map.get(part),
            Value::Array(items) => part.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => None,
        }
        .ok_or_else(|| CommandError::BadArgs(format!("$ref「{path}」在返回值里找不到 {part}")))?;
    }
    Ok(current.clone())
}

pub(super) fn preview(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let side = match index_arg(args, "maxSide") {
        None => DEFAULT_PREVIEW_SIDE,
        Some(n) => u32::try_from(n)
            .ok()
            .filter(|n| (64..=MAX_PREVIEW_SIDE).contains(n))
            .ok_or_else(|| {
                CommandError::BadArgs(format!("maxSide 要在 64 到 {MAX_PREVIEW_SIDE} 之间"))
            })?,
    };
    let (layout, adornments) = match topic(session, args, "topic")? {
        Some(key) => export_helpers::branch_layout_adornments(session, index, key)?,
        None => export_helpers::layout_with_adornments(session, index)?,
    };
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let overlays = export_helpers::export_overlays(session, index, true);
    let (bytes, width, height) = mm_export::preview_png(
        &mm_export::SceneInput {
            doc: session.doc(),
            layout: &layout,
            image: &image,
            adornments: Some(&adornments),
            overlays: &overlays,
        },
        side,
    )
    .map_err(CommandError::BadArgs)?;
    Ok(json!({
        "mimeType": "image/png",
        "width": width,
        "height": height,
        "sheet": index,
        "note": "按导出用的估算字宽排版，字形与窗口里看到的可能有细微差别",
        "data": base64(&bytes),
    }))
}

fn index_arg(args: &Args, name: &str) -> Option<u64> {
    args.get(name).and_then(Value::as_u64)
}

/// 标准 base64（RFC 4648，带补位）。
pub(super) fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_rfc_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (input, expected) in cases {
            assert_eq!(base64(input.as_bytes()), expected);
        }
    }
}
