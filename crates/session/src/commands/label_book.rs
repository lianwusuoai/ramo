//! 每张画布各自的标签分类和颜色，写在千枝扩展 ramo.labels，未经原版确认。
//! 主题上的 labels 仍是普通文字数组。
use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::{Args, sheet, text};
use crate::{CommandError, Session};
use mm_layout::{
    Color,
    labels::{Book, LABELS},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
fn bad(msg: &str) -> CommandError {
    CommandError::BadArgs(msg.into())
}
fn invalid() -> CommandError {
    unknown_shape(LABELS)
}
pub(super) fn set(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(sheet(s, args)?);
    let mut data = match extension(s, owner, LABELS)? {
        None => json!({}),
        Some((_, v)) if v.is_object() => v,
        _ => return Err(invalid()),
    };
    let label = text(args, "label").unwrap_or_default().trim();
    let group = text(args, "group").map(str::trim);
    if let Some(order) = text(args, "order") {
        if !matches!(order, "name" | "count") {
            return Err(bad("排序请用 name 或 count"));
        }
        if data
            .get("order")
            .is_some_and(|v| !matches!(v.as_str(), Some("name" | "count")))
        {
            return Err(invalid());
        }
        data["order"] = json!(order);
    }
    if label.is_empty()
        && (!args.contains_key("order")
            || group.is_some()
            || args.contains_key("fill")
            || args.contains_key("text"))
    {
        return Err(bad("请填标签文字"));
    }
    if label.chars().count() > 256 {
        return Err(bad("标签最多 256 个字"));
    }
    if let Some(group) = group {
        if !group.is_empty()
            && (group.chars().count() > 128
                || group.split('/').any(|s| s.trim().is_empty())
                || group.split('/').count() > 16)
        {
            return Err(bad("分类路径最多 128 个字、16 层，层之间用 / 分隔"));
        }
        if data.get("groups").is_none() {
            data["groups"] = json!([])
        }
        let groups = data["groups"].as_array_mut().ok_or_else(invalid)?;
        let mut found = false;
        for row in groups.iter_mut() {
            let same = row["name"].as_str().ok_or_else(invalid)? == group;
            let labels = row["labels"].as_array_mut().ok_or_else(invalid)?;
            if !labels.iter().all(Value::is_string) {
                return Err(invalid());
            }
            if same {
                found = true;
                if !labels.iter().any(|v| v == label) {
                    labels.push(json!(label));
                }
            } else {
                labels.retain(|v| v != label)
            }
        }
        groups.retain(|row| {
            !row["labels"].as_array().is_some_and(Vec::is_empty)
                || row.as_object().is_some_and(|obj| obj.len() > 2)
        });
        if !found && !group.is_empty() {
            if groups.len() >= 512 {
                return Err(bad("一张画布最多 512 个分类"));
            }
            groups.push(json!({"name":group,"labels":[label]}));
        }
    }
    for key in ["fill", "text"] {
        if let Some(raw) = text(args, key) {
            let color = raw.trim();
            if data.get("styles").is_none() {
                data["styles"] = json!({});
            }
            let styles = data["styles"].as_object_mut().ok_or_else(invalid)?;
            let props = styles
                .entry(label)
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or_else(invalid)?;
            if props
                .get(key)
                .is_some_and(|v| v.as_str().and_then(Color::parse).is_none())
            {
                return Err(invalid());
            }
            if color.is_empty() {
                props.remove(key);
            } else {
                let c = Color::parse(color).ok_or_else(|| bad("颜色请用 #RRGGBB"))?;
                props.insert(key.into(), json!(c.to_hex()));
            }
            if props.is_empty() {
                styles.remove(label);
            }
        }
    }
    if !["order", "group", "fill", "text"]
        .iter()
        .any(|x| args.contains_key(*x))
    {
        return Err(bad("请选择标签分类、颜色或排序"));
    }
    Ok(json!({"changed":set_extension(s,owner,LABELS,Some(data))?}))
}

pub(super) fn report(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = &s.doc().sheets()[sheet(s, args)?];
    let book = Book::of(&page.extra);
    let mut counts = BTreeMap::new();
    for topic in s.doc().walk(page.root).filter_map(|k| s.doc().topic(k)) {
        for label in topic
            .extra
            .get("labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            *counts.entry(label).or_insert(0usize) += 1;
        }
    }
    let mut items = counts.into_iter().collect::<Vec<_>>();
    if book.by_count {
        items.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    }
    let mut groups = BTreeMap::new();
    let mut rows = Vec::with_capacity(items.len());
    for (label, count) in items {
        let group = book.group_of(label);
        let paint = book.paint(label);
        if let Some(path) = group {
            let mut ancestor = Some(path);
            while let Some(name) = ancestor {
                *groups.entry(name).or_insert(0usize) += count;
                ancestor = name.rsplit_once('/').map(|(top, _)| top);
            }
        }
        rows.push(json!({"label":label,"count":count,"group":group,"fill":paint.fill.map(|c|c.to_hex()),"text":paint.text.map(|c|c.to_hex())}));
    }
    let mut groups = groups.into_iter().collect::<Vec<_>>();
    if book.by_count {
        groups.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    }
    Ok(json!({"labels":rows,"groups":groups,"order":if book.by_count{"count"}else{"name"}}))
}

pub(super) fn rollup(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    const NAME: &str = "ramo.markerRollup";
    let owner = Owner::Sheet(sheet(s, args)?);
    let mut data = match extension(s, owner, NAME)? {
        None => json!({}),
        Some((_, v)) if v.is_object() && v.get("enabled").is_none_or(Value::is_boolean) => v,
        _ => return Err(unknown_shape(NAME)),
    };
    let enabled = super::flag(args, "enabled").unwrap_or(data["enabled"] != true);
    if enabled {
        data["enabled"] = json!(true);
    } else if let Some(props) = data.as_object_mut() {
        props.remove("enabled");
    }
    let empty = data.as_object().is_some_and(serde_json::Map::is_empty);
    let changed = set_extension(s, owner, NAME, (!empty).then_some(data))?;
    Ok(json!({"enabled":enabled,"changed":changed}))
}
