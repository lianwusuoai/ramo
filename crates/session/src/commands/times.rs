//! 看主题的创建和修改时间，按最近改动找主题。时间怎么记的见 `stamps.rs`。

use super::{Args, id_of, index, required_topic, sheet};
use crate::{CommandError, Session, stamps};
use mm_model::TopicKey;
use serde_json::{Value, json};
use std::cmp::Reverse;

const DAY_MS: i64 = 86_400_000;

/// 时间按 1970 年起的毫秒数返回，不知道时是 `null`。
fn known(at: i64) -> Value {
    if at > 0 { json!(at) } else { Value::Null }
}

/// `topic.times`：一个主题什么时候建的、最后什么时候改的。
pub(super) fn one(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (created, modified) = session.topic_times().get(&key).copied().unwrap_or_default();
    Ok(json!({
        "topic": id_of(session, key),
        "created": known(created),
        "modified": known(modified),
    }))
}

/// `topic.recent`：最近改过的主题，新的在前。
pub(super) fn recent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let only = args
        .contains_key("sheet")
        .then(|| sheet(session, args))
        .transpose()?;
    let limit = index(args, "limit").unwrap_or(100).min(1000);
    let since = match args.get("days").and_then(Value::as_f64) {
        Some(days) if days > 0.0 && days < 100_000.0 => {
            stamps::now_ms().saturating_sub((days * DAY_MS as f64) as i64)
        }
        Some(_) => return Err(CommandError::BadArgs("days 要大于 0".into())),
        None => 1,
    };
    let times = session.topic_times();
    let doc = session.doc();
    let mut rows: Vec<(i64, usize, TopicKey, usize)> = Vec::new();
    for (page, entry) in doc.sheets().iter().enumerate() {
        if only.is_some_and(|o| o != page) {
            continue;
        }
        for (order, key) in doc.walk(entry.root).enumerate() {
            if let Some((_, at)) = times.get(&key).filter(|(_, at)| *at >= since) {
                rows.push((*at, page, key, order));
            }
        }
    }
    // 同一次改到的，按大纲顺序排。
    rows.sort_by_key(|(at, page, _, order)| (Reverse(*at), *page, *order));
    let total = rows.len();
    let topics: Vec<Value> = rows
        .into_iter()
        .take(limit)
        .filter_map(|(at, page, key, _)| {
            let topic = doc.topic(key)?;
            let created = times.get(&key).map_or(0, |t| t.0);
            Some(json!({
                "topic": topic.id,
                "title": topic.title_str(),
                "sheet": doc.sheets().get(page)?.id,
                "sheetIndex": page,
                "created": known(created),
                "modified": at,
                "new": created == at,
            }))
        })
        .collect();
    Ok(json!({"count": total, "topics": topics}))
}
