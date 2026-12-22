//! 花费、工时合计，和按条件变色。计算和画法在 `mm-style`，这里只管读写扩展。

use super::fields::{Owner, extension, set_extension};
use super::topic_edit::targets;
use super::{Args, flag, id_of, index, sheet, text};
use crate::{CommandError, Session};
use mm_layout::Color;
use mm_layout::numbers::{self, NUMBERS};
use mm_layout::rules::{CONDITIONS, RULES, Wants};
use serde_json::{Map, Value, json};

/// 一张画布最多多少条变色规则。
const MAX_RULES: usize = 50;

fn object(value: Option<(usize, Value)>) -> Map<String, Value> {
    match value {
        Some((_, Value::Object(map))) => map,
        _ => Map::new(),
    }
}

/// `numbers.set`：给主题填花费、工时；传 `null` 清掉那一项。
pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let clear = flag(args, "clear") == Some(true);
    if !clear && !args.contains_key("cost") && !args.contains_key("hours") {
        return Err(CommandError::BadArgs("请填花费或工时".into()));
    }
    let keys = targets(session, args)?;
    for &key in &keys {
        let owner = Owner::Topic(key);
        let mut content = object(extension(session, owner, NUMBERS)?);
        for name in ["cost", "hours"] {
            if clear {
                content.remove(name);
            } else if let Some(value) = args.get(name) {
                let number = value
                    .as_f64()
                    .filter(|n| n.is_finite() && n.abs() < 1e12)
                    .ok_or_else(|| CommandError::BadArgs("花费和工时要填数字".into()))?;
                if name == "hours" && number < 0.0 {
                    return Err(CommandError::BadArgs("工时不能是负数".into()));
                }
                content.insert(name.into(), json!(number));
            }
        }
        let content = (!content.is_empty()).then_some(Value::Object(content));
        set_extension(session, owner, NUMBERS, content)?;
    }
    Ok(json!({"changed": keys.len()}))
}

/// `numbers.display`：画布上显示不显示，用什么货币符号。
pub(super) fn display(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(session, args)?);
    let mut content = object(extension(session, owner, NUMBERS)?);
    if let Some(shown) = flag(args, "enabled") {
        if shown {
            content.remove("hidden");
        } else {
            content.insert("hidden".into(), json!(true));
        }
    }
    if let Some(currency) = text(args, "currency") {
        let currency = currency.trim();
        if currency.chars().count() > 5 || currency.chars().any(char::is_control) {
            return Err(CommandError::BadArgs("货币符号最多 5 个字".into()));
        }
        content.insert("currency".into(), json!(currency));
    }
    let content = (!content.is_empty()).then_some(Value::Object(content));
    set_extension(session, owner, NUMBERS, content)?;
    Ok(Value::Null)
}

/// `numbers.report`：每个有数的主题自己的和连下级的合计。
pub(super) fn report(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let doc = session.doc();
    let root = doc.sheets()[index].root;
    let totals = numbers::totals(doc, root);
    let rows: Vec<Value> = doc
        .walk(root)
        .filter_map(|key| {
            let total = totals.get(&key)?;
            let topic = doc.topic(key)?;
            let own = numbers::own(&topic.extra);
            Some(json!({
                "topic": topic.id, "title": topic.title, "depth": doc.depth(key),
                "cost": own.cost, "hours": own.hours,
                "totalCost": total.cost, "totalHours": total.hours,
            }))
        })
        .collect();
    let all = totals.get(&root).copied().unwrap_or_default();
    Ok(json!({"rows": rows, "totalCost": all.cost, "totalHours": all.hours}))
}

fn rules_of(session: &Session, owner: Owner) -> Result<Vec<Value>, CommandError> {
    Ok(object(extension(session, owner, RULES)?)
        .remove("list")
        .and_then(|v| match v {
            Value::Array(list) => Some(list),
            _ => None,
        })
        .unwrap_or_default())
}

fn save_rules(
    session: &mut Session,
    owner: Owner,
    list: Vec<Value>,
) -> Result<Value, CommandError> {
    let count = list.len();
    let content = (count > 0).then(|| json!({"list": list}));
    set_extension(session, owner, RULES, content)?;
    Ok(json!({"rules": count}))
}

/// `rules.add`：加一条变色规则。
pub(super) fn add_rule(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(session, args)?);
    let when = text(args, "when").unwrap_or_default();
    let wants = CONDITIONS
        .iter()
        .find(|(id, _)| *id == when)
        .map(|(_, wants)| *wants)
        .ok_or_else(|| {
            let known: Vec<&str> = CONDITIONS.iter().map(|(id, _)| *id).collect();
            CommandError::BadArgs(format!("when 只能是 {}", known.join("、")))
        })?;
    let mut rule = Map::new();
    rule.insert("when".into(), json!(when));
    let value = text(args, "value").map(str::trim).unwrap_or_default();
    match wants {
        Wants::Nothing => {}
        Wants::Text if value.is_empty() => {
            return Err(CommandError::BadArgs("请填这个条件要比的文字".into()));
        }
        Wants::Text => {
            rule.insert("value".into(), json!(value));
        }
        Wants::Number => {
            let number: f64 = value
                .parse()
                .ok()
                .filter(|n: &f64| n.is_finite())
                .ok_or_else(|| CommandError::BadArgs("这个条件要填数字".into()))?;
            rule.insert("value".into(), json!(number));
        }
    }
    let mut colored = false;
    for (arg, field) in [
        ("fill", "fill"),
        ("textColor", "text"),
        ("borderColor", "border"),
    ] {
        if let Some(color) = text(args, arg).filter(|c| !c.is_empty()) {
            let color = Color::parse(color)
                .ok_or_else(|| CommandError::BadArgs("颜色要写成 #RRGGBB".into()))?;
            rule.insert(field.into(), json!(color.to_hex()));
            colored = true;
        }
    }
    if !colored {
        return Err(CommandError::BadArgs("至少选一种颜色".into()));
    }
    let mut list = rules_of(session, owner)?;
    if list.len() >= MAX_RULES {
        return Err(CommandError::BadArgs("规则太多了，先删掉几条".into()));
    }
    let at = index(args, "index").unwrap_or(list.len()).min(list.len());
    list.insert(at, Value::Object(rule));
    save_rules(session, owner, list)
}

/// `rules.remove`：删一条，或全部删掉。
pub(super) fn remove_rule(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(session, args)?);
    let mut list = rules_of(session, owner)?;
    match index(args, "index") {
        Some(at) if at < list.len() => {
            list.remove(at);
        }
        Some(_) => return Err(CommandError::BadArgs("没有这条规则".into())),
        None => list.clear(),
    }
    save_rules(session, owner, list)
}

/// `rules.list`：现有的规则，和每条现在对上了哪些主题。
pub(super) fn list_rules(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let list = rules_of(session, Owner::Sheet(page))?;
    let hits = mm_layout::rules::matches(session.doc(), page);
    let rows: Vec<Value> = list
        .into_iter()
        .enumerate()
        .map(|(i, rule)| {
            let topics: Vec<String> = hits
                .iter()
                .filter(|(at, _)| *at == i)
                .map(|(_, key)| id_of(session, *key))
                .collect();
            json!({"index": i, "rule": rule, "topics": topics})
        })
        .collect();
    Ok(json!({"rules": rows}))
}
