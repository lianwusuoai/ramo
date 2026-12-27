//! 联系线两端的字、交叉处的跳线，以及画布上显示哪些联系线。

use super::fields::{Owner, set_extension};
use super::{Args, flag, relationship, sheet, text};
use crate::{CommandError, Session};
use mm_layout::{REL_ENDS, REL_JUMPS, end_texts};
use mm_model::Op;
use serde_json::{Value, json};

/// 一端最多写多少字。
const MAX_END: usize = 60;

/// `rel.endTexts`：没给的一端不变，给空文字就去掉。
pub(super) fn set_end_texts(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(session, args)?;
    let id = text(args, "relationship")
        .ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?
        .to_string();
    let item = relationship(session, sheet, &id)?;
    let [start, end] = end_texts(item).map(str::to_string);
    let next = |name: &str, old: String| match text(args, name) {
        Some(t) if t.chars().count() > MAX_END => Err(CommandError::BadArgs(format!(
            "两端的文字最多 {MAX_END} 个字"
        ))),
        Some(t) => Ok(t.trim().to_string()),
        None => Ok(old),
    };
    let (start, end) = (next("startText", start)?, next("endText", end)?);
    let mut content = serde_json::Map::new();
    for (key, value) in [("start", &start), ("end", &end)] {
        if !value.is_empty() {
            content.insert(key.into(), json!(value));
        }
    }
    let list = session.doc().sheets()[sheet].extra.get("relationships");
    let mut list = list.and_then(Value::as_array).cloned().unwrap_or_default();
    let Some(Value::Object(rel)) = list.iter_mut().find(|r| r["id"] == id.as_str()) else {
        return Err(CommandError::BadArgs(format!("找不到联系 {id}")));
    };
    let before = rel.clone();
    let mut extensions = match rel.get("extensions") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(super::fields::unknown_shape("extensions")),
    };
    extensions.retain(|e| e.get("provider").and_then(Value::as_str) != Some(REL_ENDS));
    if !content.is_empty() {
        extensions.push(json!({"provider": REL_ENDS, "content": content}));
    }
    if extensions.is_empty() {
        rel.shift_remove("extensions");
    } else {
        rel.insert("extensions".into(), Value::Array(extensions));
    }
    let changed = *rel != before;
    if changed {
        let value = Some(Value::Array(list));
        session.apply(Op::SetRelationshipList { sheet, value })?;
    }
    Ok(json!({"relationship": id, "start": start, "end": end, "changed": changed}))
}

/// `rel.jumps`：交叉处画弧、断开，或者照常叠着。
pub(super) fn jumps(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(session, args)?;
    let style = text(args, "style").unwrap_or("arc");
    let content = match style {
        "none" => None,
        "arc" | "gap" => Some(json!({ "style": style })),
        other => {
            return Err(CommandError::BadArgs(format!(
                "跳线样式没有 {other}，可用：arc、gap、none"
            )));
        }
    };
    let changed = set_extension(session, Owner::Sheet(sheet), REL_JUMPS, content)?;
    Ok(json!({"sheetIndex": sheet, "style": style, "changed": changed}))
}

/// `view.relationships`：只影响画布上看到什么，不改文件，导出仍是全部。
pub(super) fn view(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let wanted = text(args, "show").unwrap_or("all");
    let Some(show) = ["all", "selected", "in", "out"]
        .into_iter()
        .find(|s| *s == wanted)
    else {
        return Err(CommandError::BadArgs(format!(
            "没有 {wanted} 这种显示方式，可用：all、selected、in、out"
        )));
    };
    session.view.rel_view = show;
    Ok(json!({ "show": show }))
}

/// `view.highlightPath`：加粗选中主题到中心的那条路。
pub(super) fn highlight_path(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled").unwrap_or(!session.view.path_highlight);
    session.view.path_highlight = enabled;
    Ok(json!({ "enabled": enabled }))
}
