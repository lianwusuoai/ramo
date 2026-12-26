//! `bookmark.*`：给主题做个书签，图再大也能一下跳回去。
//!
//! 存在主题扩展 `ramo.bookmark`：`{"name": "…"}`，名字可以没有，没有时用主题标题。

use super::fields::{Owner, set_extension};
use super::{Args, flag, id_of, required_topic, text};
use crate::{CommandError, Session};
use mm_layout::numbers::extension;
use mm_model::Extra;
use serde_json::{Value, json};

pub const BOOKMARK: &str = "ramo.bookmark";

/// 主题上有没有书签。
pub fn has_bookmark(extra: &Extra) -> bool {
    extension(extra, BOOKMARK).is_some()
}

/// `bookmark.set`：加书签、改名字或去掉。
pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let has = session
        .doc()
        .topic(key)
        .is_some_and(|t| has_bookmark(&t.extra));
    let name = text(args, "name").map(str::trim).filter(|n| !n.is_empty());
    let on = flag(args, "on").unwrap_or(!has || name.is_some());
    let content = on.then(|| match name {
        Some(name) => json!({"name": name.chars().take(100).collect::<String>()}),
        None => json!({}),
    });
    let changed = set_extension(session, Owner::Topic(key), BOOKMARK, content)?;
    Ok(json!({"topic": id_of(session, key), "on": on, "changed": changed}))
}

/// `bookmark.list`：整份导图的书签，按画布和大纲顺序。
pub(super) fn list(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({"bookmarks": session.bookmarks()}))
}

impl Session {
    pub fn bookmarks(&self) -> Vec<Value> {
        let doc = self.doc();
        let mut out = Vec::new();
        for (index, sheet) in doc.sheets().iter().enumerate() {
            for topic in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
                if let Some(content) = extension(&topic.extra, BOOKMARK) {
                    let name = content.get("name").and_then(Value::as_str);
                    out.push(json!({
                        "topic": topic.id, "name": name.unwrap_or(topic.title_str()),
                        "sheetIndex": index, "sheet": sheet.title,
                    }));
                }
            }
        }
        out
    }
}
