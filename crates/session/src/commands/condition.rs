//! 过滤、一次选中、批量改和变样式规则共用的条件参数。判断在 `mm-style` 的 `conditions`。
//!
//! 参数有两种写法：一个条件直接写 `when`、`value`、`name`、`not`；组合条件写进 `if`，
//! 例如 `{"any": [{"when": "label", "value": "急"}, {"not": {"when": "done"}}]}`。

use super::{Args, flag, text};
use crate::CommandError;
use mm_layout::conditions::{self, Condition, Wants};
use serde_json::{Map, Value, json};

/// 参数里写了条件没有。
pub(super) fn given(args: &Args) -> bool {
    args.contains_key("if") || args.contains_key("when")
}

/// 读出参数里的条件，写成能存进文件的样子，读不懂就报错。
pub(super) fn rule_part(args: &Args) -> Result<Map<String, Value>, CommandError> {
    let mut rule = Map::new();
    if let Some(whole) = args.get("if") {
        rule.insert("if".into(), whole.clone());
    } else {
        let when = text(args, "when").unwrap_or_default().trim();
        rule.insert("when".into(), json!(when));
        // 条件不认识时交给下面的解析去报错，那里会列出全部条件。
        let wants = conditions::wants(when).unwrap_or(Wants::Nothing);
        if wants.named() {
            let name = text(args, "name").unwrap_or_default().trim();
            rule.insert("name".into(), json!(name));
        }
        if let Some(value) = args
            .get("value")
            .filter(|_| wants.value() != Wants::Nothing)
        {
            rule.insert("value".into(), tidy(value, wants.value()));
        }
        for key in ["not", "case", "word", "loose"] {
            if flag(args, key) == Some(true) {
                rule.insert(key.into(), json!(true));
            }
        }
    }
    parse(&Value::Object(rule.clone()))?;
    Ok(rule)
}

/// 数字存成数字，文字去掉两头空格。
fn tidy(value: &Value, wants: Wants) -> Value {
    let Some(text) = value.as_str().map(str::trim) else {
        return value.clone();
    };
    match text.parse::<f64>() {
        Ok(number) if wants == Wants::Number && number.is_finite() => json!(number),
        _ => json!(text),
    }
}

pub(super) fn parse(rule: &Value) -> Result<Condition, CommandError> {
    mm_layout::rules::condition(rule).map_err(CommandError::BadArgs)
}

/// 参数里的条件，规范成一个条件值。
pub(super) fn value_of(args: &Args) -> Result<Value, CommandError> {
    let mut rule = rule_part(args)?;
    Ok(rule.remove("if").unwrap_or(Value::Object(rule)))
}
