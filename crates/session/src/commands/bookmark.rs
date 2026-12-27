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

/// 每张画布一个主页，平移量相对窗口中心，单位为逻辑像素。
const HOME: &str = "ramo.homeView";

fn coords(args: &Args) -> Option<(f32, f32, f32)> {
    let x = args.get("panX")?.as_f64()? as f32;
    let y = args.get("panY")?.as_f64()? as f32;
    let z = args.get("zoom")?.as_f64()? as f32;
    (x.abs() <= 1e8 && y.abs() <= 1e8 && (0.1..=4.).contains(&z)).then_some((x, y, z))
}

impl Session {
    pub fn home_view(&self, sheet: usize) -> Option<(f32, f32, f32)> {
        let extra = &self.doc().sheets().get(sheet)?.extra;
        coords(extension(extra, HOME)?.as_object()?)
    }
}

pub(super) fn set_home(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = super::sheet(s, args)?;
    let owner = Owner::Sheet(sheet);
    // 不覆盖新版本可能使用的字段，也不覆盖重复或无法理解的扩展。
    let mut found = false;
    for item in super::fields::array_field(s, owner, "extensions")? {
        if item["provider"] != HOME {
            continue;
        }
        if found
            || item.as_object().is_none_or(|m| m.len() != 2)
            || item["content"]
                .as_object()
                .is_none_or(|m| m.len() != 3 || coords(m).is_none())
        {
            return Err(super::fields::unknown_shape(HOME));
        }
        found = true;
    }
    let clear = flag(args, "clear").unwrap_or(false);
    let content = if clear {
        None
    } else {
        let (x, y, z) = coords(args)
            .ok_or_else(|| CommandError::BadArgs("请提供有效的画布位置和缩放比例".into()))?;
        Some(json!({"panX":x,"panY":y,"zoom":z}))
    };
    let changed = set_extension(s, owner, HOME, content)?;
    Ok(json!({"sheetIndex":sheet,"changed":changed,"set":!clear}))
}

pub(super) fn go_home(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = super::sheet(s, args)?;
    let (x, y, z) = s
        .home_view(sheet)
        .ok_or_else(|| CommandError::BadArgs("这张画布还没有主页视图".into()))?;
    s.sync_zoom(z);
    Ok(json!({"sheetIndex":sheet,"panX":x,"panY":y,"zoom":z}))
}
