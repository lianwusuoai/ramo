//! 按主题设提醒。每张画布单独保存时间表，查询只看设置过提醒的主题。
use super::{
    Args,
    fields::{Owner, extension, set_extension, unknown_shape},
    id_of, required_topic,
};
use crate::{CommandError, Session};
use serde_json::{Value, json};

const NAME: &str = "ramo.reminders";

pub(super) fn set(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let id = id_of(s, key);
    let index = s
        .doc()
        .sheet_of(key)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let owner = Owner::Sheet(index);
    let mut data = match extension(s, owner, NAME)? {
        None => json!({}),
        Some((_, v)) if v.is_object() => v,
        _ => return Err(unknown_shape(NAME)),
    };
    let clear = super::flag(args, "clear") == Some(true);
    let at = args.get("at").and_then(Value::as_u64);
    let delay = args.get("minutes").and_then(Value::as_u64);
    if usize::from(clear) + usize::from(at.is_some()) + usize::from(delay.is_some()) != 1 {
        return Err(CommandError::BadArgs(
            "提醒时间、分钟数和清除只能选一项".into(),
        ));
    }
    let at = if clear {
        None
    } else {
        let value = at.or_else(|| {
            delay?
                .checked_mul(60000)?
                .checked_add(Session::reminder_time())
        });
        Some(
            value
                .filter(|v| *v <= super::task_calc::LAST_MS)
                .ok_or_else(|| CommandError::BadArgs("提醒时间超出范围".into()))?,
        )
    };
    let obj = data.as_object_mut().ok_or_else(|| unknown_shape(NAME))?;
    let entries = obj
        .entry("items")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| unknown_shape(NAME))?;
    if entries.get(&id).is_some_and(|v| !v.is_u64()) {
        return Err(unknown_shape(NAME));
    }
    if let Some(ms) = at {
        entries.insert(id.clone(), json!(ms));
    } else {
        entries.remove(&id);
    }
    if entries.is_empty() {
        obj.remove("items");
    }
    let empty = obj.is_empty();
    let changed = set_extension(s, owner, NAME, (!empty).then_some(data))?;
    Ok(json!({"topic":id,"at":at,"changed":changed}))
}

impl Session {
    pub fn reminder_time() -> u64 {
        crate::stamps::now_ms().max(0) as u64
    }

    /// 按时刻排序。失效的主题 ID 只跳过，不改文件里的记录。
    pub fn reminders(&self) -> Vec<(String, String, u64)> {
        let doc = self.doc();
        let mut rows = Vec::new();
        for (i, sheet) in doc.sheets().iter().enumerate() {
            let Some(all) = mm_layout::numbers::extension(&sheet.extra, NAME)
                .and_then(|v| v["items"].as_object())
            else {
                continue;
            };
            for (id, at) in all {
                if let Some(ms) = at.as_u64()
                    && let Some(key) = doc.find(id)
                    && doc.sheet_of(key) == Some(i)
                    && let Some(node) = doc.topic(key)
                {
                    rows.push((id.clone(), node.title_str().to_owned(), ms));
                }
            }
        }
        rows.sort_by_key(|r| r.2);
        rows
    }
}

pub(super) fn list(s: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let now = Session::reminder_time();
    let items = s
        .reminders()
        .into_iter()
        .map(|(topic, title, at)| json!({"topic":topic,"title":title,"at":at,"due":at<=now}))
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"now":now}))
}
