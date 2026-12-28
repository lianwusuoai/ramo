//! `style.level`：给某一层预设样式。存在画布扩展 `ramo.levels` 里，主题自己设过的优先。

use super::fields::{Owner, extension, set_extension};
use super::{Args, flag, index, required_topic};
use crate::{CommandError, Session};
use mm_layout::levels::LEVELS;
use mm_model::Slot;
use serde_json::{Map, Value, json};

const DEEPEST: usize = 100;

pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let doc = session.doc();
    let topic = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
    if topic.slot() != &Slot::Attached {
        return Err(CommandError::BadArgs(
            "自由主题、概要、标注不分层，请选普通主题".into(),
        ));
    }
    let level = index(args, "level").unwrap_or_else(|| doc.depth(key));
    if level > DEEPEST {
        return Err(CommandError::BadArgs(format!("最多到第 {DEEPEST} 层")));
    }
    let look = topic
        .extra
        .get("style")
        .and_then(|s| s.get("properties"))
        .and_then(Value::as_object)
        .filter(|p| !p.is_empty())
        .cloned();
    let owner = Owner::Sheet(doc.sheet_of(key).ok_or(mm_model::ModelError::NoSuchSheet)?);
    let mut levels = match extension(session, owner, LEVELS)? {
        Some((_, Value::Object(map))) => map,
        None => Map::new(),
        Some(_) => return Err(CommandError::BadArgs("这张画布的分层样式看不懂".into())),
    };
    let name = level.to_string();
    if flag(args, "clear") == Some(true) {
        levels.shift_remove(&name);
    } else {
        let look = look.ok_or_else(|| {
            CommandError::BadArgs("这个主题还没单独设过样式，先把它改成想要的样子".into())
        })?;
        let deeper = flag(args, "deeper") == Some(true);
        levels.insert(name, json!({ "properties": look, "deeper": deeper }));
    }
    let left: Vec<&String> = levels.keys().collect();
    let left = json!(left);
    let content = (!levels.is_empty()).then_some(Value::Object(levels));
    let changed = set_extension(session, owner, LEVELS, content)?;
    Ok(json!({ "level": level, "levels": left, "changed": changed }))
}
