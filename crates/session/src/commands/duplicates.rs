//! 找重复的主题，并成一个。

use super::fields::{Owner, field, set_field};
use super::{Args, id_of, removal, sheet};
use crate::{CommandError, Session};
use mm_layout::numbers::sync_group;
use mm_model::{Op, Slot, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// 普通模式只统一大小写、空白和分隔横线，保留 C++、C#、A/B 等。
fn plain(title: &str, loose: bool) -> String {
    let mut chars = title.chars().peekable();
    let mut result = String::new();
    let mut previous = false;
    while let Some(c) = chars.next() {
        let separator =
            c == '-' && previous && chars.peek().is_some_and(|next| next.is_alphanumeric());
        if if loose {
            c.is_alphanumeric()
        } else {
            !c.is_whitespace() && !separator
        } {
            result.extend(c.to_lowercase());
        }
        previous = c.is_alphanumeric();
    }
    result
}

/// `tools.duplicates`：标题一样的主题，一组一组列出来。
pub(super) fn find(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let doc = session.doc();
    let names = session.new_names();
    let loose = super::flag(args, "loose").unwrap_or(false);
    let boring = [names.summary, names.floating, names.callout].map(|s| plain(s, loose));
    let mut groups: HashMap<String, Vec<TopicKey>> = HashMap::new();
    let mut order = Vec::new();
    for key in doc.walk(doc.sheets()[page].root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let title = plain(topic.title_str(), loose);
        // 没改过的默认标题不算重复。
        if title.is_empty()
            || boring.contains(&title)
            || topic.extra.get("titleUnedited") == Some(&json!(true))
        {
            continue;
        }
        let group = groups.entry(title.clone()).or_default();
        if group.is_empty() {
            order.push(title);
        }
        group.push(key);
    }
    let mut out = Vec::new();
    for title in order {
        let group = &groups[&title];
        // 同步主题本来就是同一个主题放了几处。
        let distinct: HashSet<_> = group
            .iter()
            .map(|k| {
                doc.topic(*k)
                    .and_then(|t| sync_group(&t.extra))
                    .map_or_else(|| k.index().to_string(), |g| format!("s{g}"))
            })
            .collect();
        if distinct.len() < 2 {
            continue;
        }
        out.push(json!({
            "title": doc.topic(group[0]).map(|t| t.title_str()),
            "topics": group.iter().filter_map(|k| doc.topic(*k)).map(|t| json!({
                "topic": t.id, "title": t.title_str(),
                "under": t.parent().and_then(|p| doc.topic(p)).map(|p| p.title_str()),
                "children": t.children().len(),
            })).collect::<Vec<_>>(),
        }));
    }
    Ok(json!({"groups": out}))
}

/// `topic.merge`：把 `others` 并进 `topic`。
///
/// 子主题搬过来，标签标记合在一起，指着它们的线和链接改指留下的这个。两边都写了笔记、链接
/// 这类只能有一份的内容时，不替人选：被并的那个留作子主题，什么都不丢。
pub(super) fn merge(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keep = super::required_topic(session, args, "topic")?;
    let mut others = Vec::new();
    for id in args
        .get("others")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = id
            .as_str()
            .and_then(|id| session.doc().find(id))
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        if key != keep && !others.contains(&key) {
            others.push(key);
        }
    }
    if others.is_empty() {
        return Err(CommandError::BadArgs("请给出要并进来的主题".into()));
    }
    let (mut merged, mut kept) = (0, 0);
    for other in others {
        let doc = session.doc();
        let topic = doc.topic(other).ok_or(mm_model::ModelError::NoSuchTopic)?;
        if topic.parent().is_none() || topic.slot() != &Slot::Attached {
            return Err(CommandError::BadArgs(
                "中心主题、自由主题、概要和标注不能并进别的主题".into(),
            ));
        }
        if doc.walk(other).any(|k| k == keep) || doc.walk(keep).any(|k| k == other) {
            return Err(CommandError::BadArgs("一个在另一个下面，不能合并".into()));
        }
        if topic.order_locked || topic.has_ranges() || !topic.aux().is_empty() {
            return Err(CommandError::BadArgs(format!(
                "「{}」带着概要、外框或标注，合并会弄丢，先去掉",
                topic.title_str()
            )));
        }
        if absorb(session, keep, other)? {
            merged += 1;
        } else {
            kept += 1;
        }
    }
    Ok(json!({"topic": id_of(session, keep), "merged": merged, "keptAsChild": kept}))
}

/// 返回真表示完全并掉了；假表示有冲突，留作子主题。
fn absorb(session: &mut Session, keep: TopicKey, other: TopicKey) -> Result<bool, CommandError> {
    let end = |s: &Session| s.doc().topic(keep).map_or(0, |t| t.children().len());
    let children = session
        .doc()
        .topic(other)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    for child in children {
        let index = end(session);
        session.apply(Op::Move {
            topic: child,
            parent: keep,
            index,
        })?;
    }
    let extra = session
        .doc()
        .topic(other)
        .map(|t| t.extra.clone())
        .unwrap_or_default();
    let mut conflict = false;
    for (name, value) in &extra {
        let mine = field(session, Owner::Topic(keep), name).cloned();
        match (name.as_str(), mine) {
            // 样子听留下的那个。
            ("style" | "customWidth" | "position" | "titleUnedited", _) => {}
            (_, None) => {
                set_field(session, Owner::Topic(keep), name, Some(value.clone()))?;
            }
            (_, Some(mine)) if &mine == value => {}
            ("labels" | "markers", Some(Value::Array(mut mine))) => {
                for item in value.as_array().into_iter().flatten() {
                    if !mine.contains(item) {
                        mine.push(item.clone());
                    }
                }
                set_field(session, Owner::Topic(keep), name, Some(Value::Array(mine)))?;
            }
            ("extensions", Some(Value::Array(mut mine))) => {
                for item in value.as_array().into_iter().flatten() {
                    match mine.iter().find(|m| m["provider"] == item["provider"]) {
                        None => mine.push(item.clone()),
                        Some(same) if same == item => {}
                        Some(_) => conflict = true,
                    }
                }
                set_field(session, Owner::Topic(keep), name, Some(Value::Array(mine)))?;
            }
            _ => conflict = true,
        }
    }
    if conflict {
        let index = end(session);
        session.apply(Op::Move {
            topic: other,
            parent: keep,
            index,
        })?;
        return Ok(false);
    }
    redirect(session, &id_of(session, other), keep)?;
    removal::remove_topic(session, other)?;
    Ok(true)
}

/// 指着 `old` 的线、链接和专区成员改指 `keep`。
fn redirect(session: &mut Session, old: &str, keep: TopicKey) -> Result<(), CommandError> {
    let new = json!(id_of(session, keep));
    let mut used = false;
    for sheet in 0..session.doc().sheets().len() {
        let owner = Owner::Sheet(sheet);
        if let Some(Value::Array(mut lines)) = field(session, owner, "relationships").cloned() {
            let before = lines.clone();
            for line in &mut lines {
                for name in ["end1Id", "end2Id"] {
                    if line[name] == old {
                        line[name] = new.clone();
                        used = true;
                    }
                }
            }
            // 原来连着这两个的线，两头成了同一个，不留。
            lines.retain(|l| l["end1Id"] != l["end2Id"] || l["end1Id"] != new);
            if lines != before {
                session.apply(Op::SetRelationshipList {
                    sheet,
                    value: Some(Value::Array(lines)),
                })?;
            }
        }
        if let Some(Value::Array(mut zones)) = field(session, owner, "zones").cloned() {
            let before = zones.clone();
            for items in zones
                .iter_mut()
                .filter_map(|z| z.get_mut("items")?.as_array_mut())
            {
                let has = items.contains(&new);
                if has {
                    items.retain(|i| i != old);
                }
                for item in items.iter_mut().filter(|i| **i == old) {
                    *item = new.clone();
                    used = true;
                }
            }
            if zones != before {
                set_field(session, owner, "zones", Some(Value::Array(zones)))?;
            }
        }
    }
    let href = format!("xmind:#{old}");
    let from: Vec<TopicKey> = session
        .doc()
        .sheets()
        .iter()
        .flat_map(|s| session.doc().walk(s.root))
        .filter(|k| {
            field(session, Owner::Topic(*k), "href").and_then(Value::as_str) == Some(href.as_str())
        })
        .collect();
    for key in from {
        let to = (key != keep).then(|| json!(format!("xmind:#{}", id_of(session, keep))));
        used |= to.is_some();
        set_field(session, Owner::Topic(key), "href", to)?;
    }
    if used {
        super::variants::pin(session, &new)?;
    }
    Ok(())
}
