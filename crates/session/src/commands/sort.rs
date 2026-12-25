//! `topic.sort`：一下子把子主题排好。

use super::kanban::status_rank;
use super::task::read_task_content;
use super::{Args, flag, id_of, required_topic, text};
use crate::pinyin::{Piece, sort_key};
use crate::{CommandError, Session};
use mm_layout::numbers;
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::cmp::Ordering;

const BY: &[&str] = &[
    "title", "priority", "progress", "due", "cost", "hours", "size",
];

enum Key {
    Text(Vec<Piece>),
    Number(f64),
}

fn compare(a: &Key, b: &Key) -> Ordering {
    match (a, b) {
        (Key::Text(a), Key::Text(b)) => a.cmp(b),
        (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
        _ => Ordering::Equal,
    }
}

pub(super) fn run(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let top = required_topic(session, args, "topic")?;
    let by = text(args, "by").unwrap_or("title");
    if !BY.contains(&by) {
        return Err(CommandError::BadArgs(format!(
            "by 只能是 {}",
            BY.join("、")
        )));
    }
    let descending = flag(args, "descending") == Some(true);
    let parents = if flag(args, "deep") == Some(true) {
        session.doc().walk(top).collect()
    } else {
        vec![top]
    };
    let totals = numbers::totals(session.doc(), top);
    let (mut moved, mut skipped) = (0, 0);
    for parent in parents {
        let Some(topic) = session.doc().topic(parent) else {
            continue;
        };
        if topic.children().len() < 2 {
            continue;
        }
        // 概要和外框按第几个到第几个框，换了顺序框住的就不是原来那些了。
        let ranged = topic.order_locked
            || topic
                .extra
                .iter()
                .filter(|(k, _)| *k == "boundaries" || *k == "summaries")
                .filter_map(|(_, v)| v.as_array())
                .flatten()
                .any(|b| b["range"] != "master");
        if ranged {
            if parent == top {
                return Err(CommandError::BadArgs(
                    "子主题上有概要或外框，排序会框错内容，先去掉再排".into(),
                ));
            }
            skipped += 1;
            continue;
        }
        let now = topic.children().to_vec();
        let mut order: Vec<(TopicKey, Option<Key>)> = now
            .iter()
            .map(|&k| (k, key_of(session, k, by, &totals)))
            .collect();
        // 没填的一直排最后，倒过来排也一样。
        order.sort_by(|(_, a), (_, b)| match (a, b) {
            (Some(a), Some(b)) if descending => compare(b, a),
            (Some(a), Some(b)) => compare(a, b),
            (a, b) => b.is_some().cmp(&a.is_some()),
        });
        for (index, (topic, _)) in order.into_iter().enumerate() {
            let at = session
                .doc()
                .topic(parent)
                .and_then(|t| t.children().get(index).copied());
            if at != Some(topic) {
                session.apply(Op::Move {
                    topic,
                    parent,
                    index,
                })?;
                moved += 1;
            }
        }
    }
    let mut out = json!({"topic": id_of(session, top), "by": by, "moved": moved});
    if skipped > 0 {
        out["skipped"] = json!(skipped);
    }
    Ok(out)
}

fn key_of(
    session: &Session,
    key: TopicKey,
    by: &str,
    totals: &std::collections::HashMap<TopicKey, numbers::Numbers>,
) -> Option<Key> {
    let doc = session.doc();
    if by == "title" {
        return Some(Key::Text(sort_key(doc.topic(key)?.title_str())));
    }
    let number = match by {
        "cost" => totals.get(&key)?.cost?,
        "hours" => totals.get(&key)?.hours?,
        "size" => doc.walk(key).count() as f64,
        _ => {
            let task = read_task_content(session, key).ok().flatten();
            match by {
                "priority" => {
                    let task = task.as_ref().and_then(|t| t.get("priority")?.as_f64());
                    task.filter(|p| *p > 0.0)
                        .or_else(|| marker(doc.topic(key)?))?
                }
                "due" => task?.get("due")?.as_f64()?,
                _ => status_rank(&task?),
            }
        }
    };
    Some(Key::Number(number))
}

/// 没有任务时看优先级标记 `priority-1` 到 `priority-9`。
fn marker(topic: &mm_model::Topic) -> Option<f64> {
    let markers = topic.extra.get("markers")?.as_array()?;
    markers
        .iter()
        .filter_map(|m| {
            m["markerId"]
                .as_str()?
                .strip_prefix("priority-")?
                .parse()
                .ok()
        })
        .next()
}
