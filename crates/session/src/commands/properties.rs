//! 主题的自定义属性和别名，写在千枝自己的扩展里，未经原版确认。
use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::topic_edit::targets;
use super::{Args, flag, id_of, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_layout::fields::{self, FIELDS, same_name};
use mm_layout::formula::{self, ALIAS};
use serde_json::{Value, json};

fn bad(s: &str) -> CommandError {
    CommandError::BadArgs(s.into())
}

pub(super) fn read(s: &Session, owner: Owner, provider: &str) -> Result<Value, CommandError> {
    match extension(s, owner, provider)? {
        None => Ok(json!({})),
        Some((_, v)) if v.is_object() => Ok(v),
        _ => Err(unknown_shape(provider)),
    }
}

pub(super) fn valid(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 128 && !name.chars().any(char::is_control)
}

pub(super) fn set(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    let name = text(a, "name").unwrap_or_default().trim();
    if !valid(name) {
        return Err(bad("请填写属性名，最多 128 个字"));
    }
    let remove = flag(a, "remove") == Some(true);
    let value = match (a.get("value"), remove) {
        (None, true) => None,
        (Some(v), false) if v.is_number() || v.as_str().is_some_and(|t| t.len() <= 65536) => {
            Some(v)
        }
        _ => return Err(bad("请填属性值（文字或数字），或选择删除")),
    };
    let mut count = 0;
    let chosen = targets(s, a)?;
    // 规定了可选值的只能填里面的，空着也行。
    if let (Some(v), Some(page)) = (value, chosen.first().and_then(|k| s.doc().sheet_of(*k)))
        && let Some(allowed) = super::field_names::allowed(s, page, name)?
        && !fields::text(v).is_empty()
        && !allowed.contains(&fields::text(v))
    {
        return Err(CommandError::BadArgs(format!(
            "「{name}」只能填：{}",
            allowed.join("、")
        )));
    }
    for k in chosen {
        let owner = Owner::Topic(k);
        let mut data = read(s, owner, FIELDS)?;
        if data.get("list").is_none() {
            data["list"] = json!([]);
        }
        let rows = data["list"]
            .as_array_mut()
            .ok_or_else(|| unknown_shape(FIELDS))?;
        let at = rows
            .iter()
            .position(|f| f["name"].as_str().is_some_and(|n| same_name(n, name)));
        if let Some(i) = at {
            let row = &mut rows[i];
            if !matches!(
                row.get("value"),
                None | Some(Value::Null | Value::String(_) | Value::Number(_))
            ) {
                return Err(unknown_shape(FIELDS));
            }
            if let Some(v) = value {
                row["value"] = v.clone();
            } else {
                if row
                    .as_object()
                    .is_some_and(|r| r.keys().any(|k| k != "name" && k != "value"))
                {
                    return Err(unknown_shape(FIELDS));
                }
                rows.remove(i);
            }
        } else if let Some(v) = value {
            if rows.len() >= 512 {
                return Err(bad("一个主题最多可添加 512 个属性"));
            }
            rows.push(json!({"name":name,"value":v}));
        } else {
            continue;
        }
        if set_extension(s, owner, FIELDS, Some(data))? {
            count += 1
        }
    }
    Ok(json!({"changed":count}))
}

pub(super) fn display(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(s, a)?);
    let mut data = read(s, owner, FIELDS)?;
    if let Some(v) = a.get("show") {
        let recognized = |v: &Value| {
            matches!(v.as_str(), Some("all" | "none"))
                || v.as_array()
                    .is_some_and(|arr| arr.iter().all(Value::is_string))
        };
        if data.get("show").is_some_and(|old| !recognized(old)) {
            return Err(unknown_shape(FIELDS));
        }
        if !recognized(v)
            || v.as_array().is_some_and(|arr| {
                arr.len() > 512 || arr.iter().any(|x| !valid(x.as_str().unwrap_or_default()))
            })
        {
            return Err(bad("显示方式请用 all、none 或属性名列表"));
        }
        data["show"] = v.clone();
    }
    if let Some(empty) = flag(a, "empty") {
        if data.get("empty").is_some_and(|v| !v.is_boolean()) {
            return Err(unknown_shape(FIELDS));
        }
        data["empty"] = json!(empty);
    }
    if !a.contains_key("show") && !a.contains_key("empty") {
        return Err(bad("请选择要显示的属性"));
    }
    let changed = set_extension(s, owner, FIELDS, Some(data))?;
    Ok(json!({"changed":changed}))
}

pub(super) fn list(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    let k = required_topic(s, a, "topic")?;
    let extra = &s
        .doc()
        .topic(k)
        .ok_or(mm_model::ModelError::NoSuchTopic)?
        .extra;
    let fields: Vec<_> = fields::list(extra)
        .map(|(name, value)| json!({"name":name,"value":value}))
        .collect();
    let page = s
        .doc()
        .sheet_of(k)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let config = fields::Display::of(&s.doc().sheets()[page].extra);
    Ok(
        json!({"fields":fields,"alias":formula::alias_of(extra),"show":config.only,"empty":config.empty,"line":config.line(extra)}),
    )
}

pub(super) fn alias(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    let k = required_topic(s, a, "topic")?;
    let name = text(a, "name").unwrap_or_default().trim();
    let page = s
        .doc()
        .sheet_of(k)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let doc = s.doc();
    if !name.is_empty() {
        if !valid(name) || name.contains(['[', ']', '【', '】']) {
            return Err(bad("别名最多 128 个字，不能含有方括号"));
        }
        if doc.walk(doc.sheets()[page].root).any(|t| {
            t != k
                && doc
                    .topic(t)
                    .and_then(|x| formula::alias_of(&x.extra))
                    .is_some_and(|n| same_name(n, name))
        }) {
            return Err(bad("这张画布上已经有这个别名了"));
        }
    }
    let owner = Owner::Topic(k);
    let mut data = read(s, owner, ALIAS)?;
    if data.get("name").is_some_and(|x| !x.is_string()) {
        return Err(unknown_shape(ALIAS));
    }
    if name.is_empty() {
        if data.get("name").is_none() {
            return Ok(json!({"changed":false}));
        }
        if let Some(map) = data.as_object_mut() {
            map.remove("name");
        }
    } else {
        data["name"] = json!(name);
    }
    Ok(json!({"changed":set_extension(s,owner,ALIAS,Some(data))?}))
}

pub(super) fn trace(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    let k = required_topic(s, a, "topic")?;
    let page = s
        .doc()
        .sheet_of(k)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut uses = vec![];
    let mut used_by = vec![];
    for (from, refs) in formula::uses(s.doc(), s.doc().sheets()[page].root) {
        if refs.contains(&k) {
            used_by.push(id_of(s, from));
        }
        if from == k {
            uses.extend(refs.into_iter().map(|t| id_of(s, t)));
        }
    }
    Ok(json!({"uses":uses,"usedBy":used_by}))
}

/// 按属性名或值查找，传 replace 时一次替换。不动名字，以免公式和保存的条件失效。
pub(super) fn find(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    search(s, a, None)
}
pub(super) fn replace(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    search(s, a, text(a, "replace"))
}
fn search(s: &mut Session, a: &Args, replacement: Option<&str>) -> Result<Value, CommandError> {
    let page = sheet(s, a)?;
    let name = text(a, "name").map(str::trim).filter(|v| !v.is_empty());
    let query = text(a, "query").unwrap_or_default();
    if query.is_empty() && (replacement.is_some() || name.is_none()) {
        return Err(bad("请填写要查找的属性值"));
    }
    let doc = s.doc();
    let mut rows = Vec::new();
    let mut edits = Vec::new();
    let mut growth = 0usize;
    for key in doc.walk(doc.sheets()[page].root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let mut data = None;
        for (field, v) in fields::list(&topic.extra) {
            if name.is_some_and(|n| !same_name(n, field))
                || !matches!(v, Value::String(_) | Value::Number(_))
            {
                continue;
            }
            let value = fields::text(v);
            if !value.contains(query) {
                continue;
            }
            if rows.len() >= 100_000 {
                return Err(bad("匹配太多，请缩小查找范围"));
            }
            let mut result =
                json!({"topic":topic.id,"title":topic.title_str(),"name":field,"value":v});
            if let Some(replace) = replacement {
                let bytes = value.len().saturating_add(
                    value
                        .matches(query)
                        .count()
                        .saturating_mul(replace.len().saturating_sub(query.len())),
                );
                growth = growth.saturating_add(bytes);
                if bytes > 65536 || growth > 16 * 1024 * 1024 {
                    return Err(bad("替换结果太长，请缩小查找范围"));
                }
                let next = value.replace(query, replace);
                if next != value {
                    let next = if v.is_number() {
                        serde_json::from_str::<Value>(&next)
                            .ok()
                            .filter(Value::is_number)
                            .unwrap_or_else(|| json!(next))
                    } else {
                        json!(next)
                    };
                    if data.is_none() {
                        data = Some(read(s, Owner::Topic(key), FIELDS)?);
                    }
                    let list = data
                        .as_mut()
                        .and_then(|d| d["list"].as_array_mut())
                        .ok_or_else(|| unknown_shape(FIELDS))?;
                    let mut matches = list
                        .iter_mut()
                        .filter(|r| r["name"].as_str().is_some_and(|x| same_name(x, field)));
                    let row = matches.next().ok_or_else(|| unknown_shape(FIELDS))?;
                    if matches.next().is_some() {
                        return Err(unknown_shape(FIELDS));
                    }
                    row["value"] = next.clone();
                    result["newValue"] = next;
                }
            }
            rows.push(result);
        }
        if let Some(data) = data {
            edits.push((key, data));
        }
    }
    let count = edits.len();
    for (key, data) in edits {
        set_extension(s, Owner::Topic(key), FIELDS, Some(data))?;
    }
    Ok(json!({"matches":rows,"changedTopics":count}))
}
