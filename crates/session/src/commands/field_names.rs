//! 统一管理一张画布上的属性名和可选值：`fields.names`、`fields.rename`、`fields.options`。
//! 可选值存在画布扩展 `ramo.fields` 的 `options` 里：`{"状态": ["未开始", "进行中"]}`。

use super::fields::{Owner, array_field, set_extension, set_field, unknown_shape};
use super::properties::{read, valid};
use super::{Args, flag, id_of, sheet, text};
use crate::{CommandError, Session};
use mm_layout::conditions;
use mm_layout::fields::{self, FIELDS, same_name};
use mm_layout::formula::{self, FORMULA};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

const MOST_VALUES: usize = 200;

fn bad(s: &str) -> CommandError {
    CommandError::BadArgs(s.into())
}

fn options_of(data: &Value) -> Result<Map<String, Value>, CommandError> {
    match data.get("options") {
        None => Ok(Map::new()),
        Some(Value::Object(map)) if map.values().all(Value::is_array) => Ok(map.clone()),
        _ => Err(unknown_shape(FIELDS)),
    }
}

/// 这个属性规定的可选值；没有规定返回空。
pub(super) fn allowed(
    session: &Session,
    page: usize,
    name: &str,
) -> Result<Option<Vec<String>>, CommandError> {
    let options = options_of(&read(session, Owner::Sheet(page), FIELDS)?)?;
    let found = options.into_iter().find(|(n, _)| same_name(n, name));
    Ok(found.map(|(_, values)| {
        let values = values.as_array().into_iter().flatten();
        values.map(fields::text).collect()
    }))
}

struct Used {
    name: String,
    topics: Vec<TopicKey>,
    /// 用过的值和次数，先出现的在前。
    values: Vec<(String, usize)>,
}

fn used(session: &Session, page: usize) -> Vec<Used> {
    let doc = session.doc();
    let mut out: Vec<Used> = Vec::new();
    let mut at = std::collections::HashMap::<String, usize>::new();
    for key in doc.walk(doc.sheets()[page].root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        for (name, value) in fields::list(&topic.extra) {
            let i = *at.entry(name.trim().to_lowercase()).or_insert_with(|| {
                out.push(Used {
                    name: name.trim().to_owned(),
                    topics: Vec::new(),
                    values: Vec::new(),
                });
                out.len() - 1
            });
            let entry = &mut out[i];
            entry.topics.push(key);
            let value = fields::text(value);
            match entry.values.iter().position(|(v, _)| *v == value) {
                Some(i) => entry.values[i].1 += 1,
                None if entry.values.len() < MOST_VALUES => entry.values.push((value, 1)),
                None => {}
            }
        }
    }
    out
}

pub(super) fn names(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let mut options = options_of(&read(session, Owner::Sheet(page), FIELDS)?)?;
    let mut rows: Vec<Value> = Vec::new();
    for entry in used(session, page) {
        let key = options.keys().find(|n| same_name(n, &entry.name)).cloned();
        let allowed = key.and_then(|k| options.shift_remove(&k));
        // 规定了可选值以后，早先填的可能不在里面。
        let outside = allowed.as_ref().map(|list| {
            let list: Vec<String> = list
                .as_array()
                .into_iter()
                .flatten()
                .map(fields::text)
                .collect();
            let odd = entry.values.iter();
            odd.filter(|(v, _)| !v.is_empty() && !list.contains(v))
                .map(|(_, n)| n)
                .sum::<usize>()
        });
        let values = entry.values.iter();
        rows.push(json!({
            "name": entry.name,
            "topics": entry.topics.len(),
            "values": values.map(|(v, n)| json!({"value": v, "topics": n})).collect::<Vec<_>>(),
            "options": allowed,
            "outside": outside.unwrap_or(0),
        }));
    }
    // 规定了可选值、还没有主题用到的。
    for (name, list) in options {
        rows.push(json!({"name": name, "topics": 0, "values": [], "options": list, "outside": 0}));
    }
    Ok(json!({"sheetIndex": page, "names": rows}))
}

pub(super) fn options(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(session, args)?);
    let name = text(args, "name").unwrap_or_default().trim();
    if !valid(name) {
        return Err(bad("请填写属性名，最多 128 个字"));
    }
    // 界面上一行一个，脚本里也可以直接给数组。
    let given: Vec<String> = match args.get("values") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(lines)) => lines.lines().map(str::to_owned).collect(),
        Some(Value::Array(list)) => list.iter().map(fields::text).collect(),
        Some(_) => return Err(bad("可选值要一行一个，或者给一个数组")),
    };
    let mut list: Vec<String> = Vec::new();
    for value in given {
        let value = value.trim().to_owned();
        if value.chars().count() > 1024 {
            return Err(bad("一个可选值最多 1024 个字"));
        }
        if !value.is_empty() && !list.contains(&value) {
            list.push(value);
        }
    }
    if list.len() > MOST_VALUES {
        return Err(CommandError::BadArgs(format!(
            "一个属性最多 {MOST_VALUES} 个可选值"
        )));
    }
    let mut data = read(session, owner, FIELDS)?;
    let mut options = options_of(&data)?;
    let old = options.keys().find(|n| same_name(n, name)).cloned();
    if list.is_empty() {
        if let Some(old) = old {
            options.shift_remove(&old);
        }
    } else {
        options.insert(old.unwrap_or_else(|| name.to_owned()), json!(list));
    }
    if let Some(map) = data.as_object_mut() {
        if options.is_empty() {
            map.shift_remove("options");
        } else {
            map.insert("options".into(), Value::Object(options));
        }
    }
    let content = data.as_object().filter(|m| !m.is_empty()).is_some();
    let changed = set_extension(session, owner, FIELDS, content.then_some(data))?;
    Ok(json!({"changed": changed, "options": list}))
}

/// 把条件里引用的旧属性名换掉。规则可以套着「并且、或者」，用栈走，不递归。
fn rename_conditions(value: &mut Value, old: &str, new: &str) {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        if let Value::Object(map) = value {
            let when = map.get("when").and_then(Value::as_str);
            if when.and_then(conditions::wants).is_some_and(|w| w.named())
                && let Some(name) = map.get_mut("name")
                && name.as_str().is_some_and(|n| same_name(n, old))
            {
                *name = json!(new);
            }
        }
        match value {
            Value::Object(map) => stack.extend(map.values_mut()),
            Value::Array(list) => stack.extend(list),
            _ => {}
        }
    }
}

/// 改名或整个删掉。公式、显示设置、可选值、这张画布的条件样式一起跟着改，一次撤销。
pub(super) fn rename(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let old = text(args, "name").unwrap_or_default().trim().to_owned();
    let remove = flag(args, "remove") == Some(true);
    let new = text(args, "to").unwrap_or_default().trim().to_owned();
    if old.is_empty() || (remove != new.is_empty()) || (!remove && !valid(&new)) {
        return Err(bad("请填写新的属性名，最多 128 个字，或选择删除"));
    }
    if !remove && new.contains(['[', ']', '【', '】']) {
        return Err(bad("属性名不能含有方括号"));
    }
    let mut formulas = 0;
    let root = session.doc().sheets()[page].root;
    let keys: Vec<TopicKey> = session.doc().walk(root).collect();
    let mut topics = 0;
    let mut plan: Vec<(TopicKey, &str, Value)> = Vec::new();
    for key in keys {
        let Some(topic) = session.doc().topic(key) else {
            continue;
        };
        let has = |n: &str| fields::get(&topic.extra, n).is_some();
        if has(&old) {
            if !remove && !same_name(&old, &new) && has(&new) {
                return Err(CommandError::BadArgs(format!(
                    "主题 {} 已经有「{new}」，两个属性不能合成一个",
                    id_of(session, key)
                )));
            }
            let mut data = read(session, Owner::Topic(key), FIELDS)?;
            let rows = data["list"].as_array_mut();
            let rows = rows.ok_or_else(|| unknown_shape(FIELDS))?;
            let hit = |row: &Value| row["name"].as_str().is_some_and(|n| same_name(n, &old));
            if remove {
                rows.retain(|row| !hit(row));
            } else {
                for row in rows.iter_mut().filter(|row| hit(row)) {
                    row["name"] = json!(new);
                }
            }
            topics += 1;
            plan.push((key, FIELDS, data));
        }
        if !remove
            && let Some(expr) = formula::text_of(&topic.extra)
            && let Some(expr) = formula::rename_field(expr, &old, &new)
        {
            let mut data = read(session, Owner::Topic(key), FORMULA)?;
            data["expr"] = json!(expr);
            formulas += 1;
            plan.push((key, FORMULA, data));
        }
    }
    for (key, provider, data) in plan {
        set_extension(session, Owner::Topic(key), provider, Some(data))?;
    }
    let owner = Owner::Sheet(page);
    let mut items = array_field(session, owner, "extensions")?;
    for item in &mut items {
        match item.get("provider").and_then(Value::as_str) {
            Some(FIELDS) => {
                let content = &mut item["content"];
                if let Some(show) = content.get_mut("show").and_then(Value::as_array_mut) {
                    if remove {
                        show.retain(|n| !n.as_str().is_some_and(|n| same_name(n, &old)));
                    }
                    for name in show {
                        if name.as_str().is_some_and(|n| same_name(n, &old)) {
                            *name = json!(new);
                        }
                    }
                }
                if let Some(options) = content.get_mut("options").and_then(Value::as_object_mut) {
                    let key = options.keys().find(|n| same_name(n, &old)).cloned();
                    if let Some(list) = key.and_then(|k| options.shift_remove(&k))
                        && !remove
                    {
                        options.insert(new.clone(), list);
                    }
                }
            }
            Some(provider) if !remove && provider.starts_with("ramo.") => {
                rename_conditions(&mut item["content"], &old, &new);
            }
            _ => {}
        }
    }
    if !items.is_empty() {
        set_field(session, owner, "extensions", Some(Value::Array(items)))?;
    }
    Ok(json!({"topics": topics, "formulas": formulas}))
}
