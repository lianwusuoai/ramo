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

/// `bookmark.list`：整份导图的书签，按画布和书签栏的顺序。
pub(super) fn list(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({"bookmarks": session.bookmarks()}))
}

const ORDER: &str = "ramo.bookmarkOrder";

pub(super) fn bar(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled").unwrap_or(!s.view.bookmark_bar);
    s.view.bookmark_bar = enabled;
    Ok(json!({"enabled":enabled}))
}

fn ordered_ids(extra: &Extra) -> Option<&Vec<Value>> {
    let fields = extension(extra, ORDER)?.as_object()?;
    let ids = fields.get("topics")?.as_array()?;
    (fields.len() == 1 && ids.iter().all(Value::is_string)).then_some(ids)
}

impl Session {
    pub fn bookmarks(&self) -> Vec<Value> {
        (0..self.doc().sheets().len())
            .flat_map(|index| self.sheet_bookmarks(index))
            .collect()
    }

    pub fn sheet_bookmarks(&self, index: usize) -> Vec<Value> {
        let mut out = self.outline_marks(index);
        if let Some(ids) = self
            .doc()
            .sheets()
            .get(index)
            .and_then(|sheet| ordered_ids(&sheet.extra))
        {
            let rank: std::collections::HashMap<_, _> = ids
                .iter()
                .enumerate()
                .filter_map(|(i, id)| Some((id.as_str()?, i)))
                .collect();
            out.sort_by_cached_key(|m| {
                m["topic"]
                    .as_str()
                    .and_then(|id| rank.get(id).copied())
                    .unwrap_or(usize::MAX)
            });
        }
        out
    }

    fn outline_marks(&self, index: usize) -> Vec<Value> {
        let doc = self.doc();
        let Some(sheet) = doc.sheets().get(index) else {
            return vec![];
        };
        doc.walk(sheet.root)
            .filter_map(|key| {
                let topic = doc.topic(key)?;
                let content = extension(&topic.extra, BOOKMARK)?;
                let name = content.get("name").and_then(Value::as_str);
                Some(json!({
                    "topic":topic.id,"name":name.unwrap_or(topic.title_str()),
                    "sheetIndex":index,"sheet":sheet.title
                }))
            })
            .collect()
    }
}

/// 排序只记录仍有书签的主题 ID。新加的书签排在末尾，其间维持原来的大纲顺序。
pub(super) fn move_mark(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let topic = required_topic(s, args, "topic")?;
    let target = required_topic(s, args, "target")?;
    let invalid = || CommandError::BadArgs("请选同一张画布里的两个书签".into());
    let index = s.doc().sheet_of(topic).ok_or_else(invalid)?;
    let owner = Owner::Sheet(index);
    let mut found = false;
    for item in super::fields::array_field(s, owner, "extensions")? {
        if item["provider"] != ORDER {
            continue;
        }
        if found
            || item.as_object().is_none_or(|m| m.len() != 2)
            || ordered_ids(&s.doc().sheets()[index].extra).is_none()
        {
            return Err(super::fields::unknown_shape(ORDER));
        }
        found = true;
    }
    let topic = id_of(s, topic);
    let target = id_of(s, target);
    let mut ids: Vec<_> = s
        .sheet_bookmarks(index)
        .into_iter()
        .map(|mut m| m["topic"].take())
        .collect();
    let from = ids.iter().position(|m| m == &topic).ok_or_else(invalid)?;
    let at = ids.iter().position(|m| m == &target).ok_or_else(invalid)?;
    let to = at + usize::from(flag(args, "after").unwrap_or(false)) - usize::from(from < at);
    let changed = if from == at || from == to {
        false
    } else {
        let item = ids.remove(from);
        ids.insert(to, item);
        let natural = s
            .outline_marks(index)
            .iter()
            .map(|m| &m["topic"])
            .eq(ids.iter());
        set_extension(s, owner, ORDER, (!natural).then(|| json!({"topics":ids})))?
    };
    Ok(json!({"sheetIndex":index,"changed":changed}))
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
