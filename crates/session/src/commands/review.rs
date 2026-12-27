//! 复习模式：遮住主题上的字，想好了再揭开。只是看的方式，不改文档。

use super::{Args, flag, id_of, sheet, topic};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Value, json};
use std::collections::HashSet;

/// 一轮复习。
#[derive(Clone, Debug, Default)]
pub struct Review {
    pub sheet: String,
    /// 这一轮要想的主题，按大纲顺序。
    queue: Vec<TopicKey>,
    /// 正在想第几个。
    at: usize,
    /// 揭开看过答案的。
    shown: HashSet<TopicKey>,
    /// 没记住的，下一轮再来。
    missed: Vec<TopicKey>,
    spaced: bool,
}

impl Review {
    /// 这个主题现在要不要遮住。
    pub fn covers(&self, key: TopicKey) -> bool {
        !self.shown.contains(&key) && self.queue.contains(&key)
    }

    /// 遮住的全部主题，画布一次取走，不用逐个问。
    pub fn covered(&self) -> HashSet<TopicKey> {
        self.queue
            .iter()
            .filter(|k| !self.shown.contains(k))
            .copied()
            .collect()
    }

    pub fn current(&self) -> Option<TopicKey> {
        self.queue.get(self.at).copied()
    }

    pub fn progress(&self) -> (usize, usize, usize) {
        (self.at, self.queue.len(), self.missed.len())
    }
}

fn report(session: &Session) -> Value {
    let Some(review) = &session.view.review else {
        return json!({"active": false});
    };
    let current = review.current();
    let (done, total, missed) = review.progress();
    json!({
        "active": true,
        "spaced": review.spaced,
        "current": current.map(|k| id_of(session, k)),
        "answerShown": current.is_some_and(|k| !review.covers(k)),
        "done": done,
        "total": total,
        "missed": missed,
        "finished": current.is_none(),
    })
}

/// 折叠起来的主题在画布上看不到，不放进这一轮。
fn visible_below(session: &Session, start: TopicKey) -> Vec<TopicKey> {
    let doc = session.doc();
    let mut out = Vec::new();
    let mut stack = vec![start];
    while let Some(key) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        if key != start && !topic.title_str().trim().is_empty() {
            out.push(key);
        }
        if !topic.folded || key == start {
            stack.extend(topic.children().iter().rev());
        }
    }
    out
}

pub(super) fn start(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let missed_only = flag(args, "missedOnly") == Some(true);
    let review = if missed_only {
        let old = session
            .view
            .review
            .as_ref()
            .ok_or_else(|| CommandError::BadArgs("还没有开始复习".into()))?;
        let doc = session.doc();
        let queue: Vec<_> = old
            .missed
            .iter()
            .copied()
            .filter(|k| doc.is_live(*k))
            .collect();
        Review {
            sheet: old.sheet.clone(),
            spaced: old.spaced,
            queue,
            ..Review::default()
        }
    } else {
        let index = sheet(session, args)?;
        let top = topic(session, args, "topic")?;
        let index = top.and_then(|k| session.doc().sheet_of(k)).unwrap_or(index);
        let entry = &session.doc().sheets()[index];
        let mut queue = visible_below(session, top.unwrap_or(entry.root));
        let spaced = flag(args, "spaced") == Some(true);
        if spaced {
            let schedule = schedule_key(session, &entry.id);
            if let Some(dates) = session.preference(&schedule).and_then(Value::as_object) {
                let day = mm_layout::dates::today();
                queue.retain(|key| {
                    dates
                        .get(&id_of(session, *key))
                        .and_then(|v| v[0].as_u64())
                        .is_none_or(|due| due <= day)
                });
            }
        }
        Review {
            sheet: entry.id.clone(),
            queue,
            spaced,
            ..Review::default()
        }
    };
    if review.queue.is_empty() {
        return Err(CommandError::BadArgs(
            if missed_only {
                "没有要重来的主题"
            } else if review.spaced {
                "今天没有到期的复习主题"
            } else {
                "这里没有可以复习的下级主题"
            }
            .into(),
        ));
    }
    session.view.review = Some(review);
    Ok(report(session))
}

pub(super) fn reveal(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let chosen = topic(session, args, "topic")?;
    let review = session
        .view
        .review
        .as_mut()
        .ok_or_else(|| CommandError::BadArgs("还没有开始复习".into()))?;
    if let Some(key) = chosen.or_else(|| review.current()) {
        review.shown.insert(key);
    }
    Ok(report(session))
}

/// 只存本机，文档不增加字段。按文件路径和画布区分另存的副本。
fn schedule_key(s: &Session, sheet: &str) -> String {
    let path = s
        .path()
        .and_then(std::path::Path::to_str)
        .unwrap_or_default();
    format!("reviewDates/{}/{path}/{sheet}", path.len())
}

fn record(s: &mut Session, remembered: bool) -> Result<Option<u64>, CommandError> {
    let Some(review) = s.view.review.as_ref().filter(|v| v.spaced) else {
        return Ok(None);
    };
    let Some(key) = review.current() else {
        return Ok(None);
    };
    let name = schedule_key(s, &review.sheet);
    let mut dates = match s.preference(&name) {
        Some(Value::Object(table)) => table.clone(),
        None => Default::default(),
        _ => return Err(super::fields::unknown_shape("reviewDates")),
    };
    let id = id_of(s, key);
    // 记住后逐级延长，忘记后今天可继续练，下次从一天起步。
    let steps = [1, 3, 7, 14, 30, 60, 120];
    let step = dates
        .get(&id)
        .and_then(|v| v[1].as_u64())
        .unwrap_or(0)
        .min((steps.len() - 1) as u64) as usize;
    let wait = if remembered { steps[step] } else { 0 };
    dates.insert(
        id,
        json!([
            mm_layout::dates::today() + wait,
            if remembered { step + 1 } else { 0 }
        ]),
    );
    s.set_preference(&name, Value::Object(dates))?;
    Ok(Some(wait))
}

pub(super) fn grade(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let remembered = flag(args, "remembered") == Some(true);
    let interval = record(session, remembered)?;
    let review = session
        .view
        .review
        .as_mut()
        .ok_or_else(|| CommandError::BadArgs("还没有开始复习".into()))?;
    if let Some(key) = review.current() {
        review.shown.insert(key);
        if !remembered {
            review.missed.push(key);
        }
        review.at += 1;
    }
    let mut result = report(session);
    if let Some(days) = interval {
        result["nextInDays"] = json!(days);
    }
    Ok(result)
}

pub(super) fn stop(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    session.view.review = None;
    Ok(report(session))
}
