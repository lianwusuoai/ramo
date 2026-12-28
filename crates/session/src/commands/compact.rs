//! 主题怎么收起来、怎么排：长标题只显示几行、缩成小点、标记放上方、下级靠哪头对齐。

use super::fields::{Owner, set_extension};
use super::topic_edit::targets;
use super::{Args, flag, index, sheet, text};
use crate::{CommandError, Session};
use mm_layout::compact::{CHILD_ALIGN, CLAMP, DOT, MARKER_PLACE, clamp, is_dot};
use mm_model::{Extra, TopicKey};
use serde_json::{Value, json};

/// 选中的主题都写上同一个扩展，返回改了几个。
fn set_all(
    session: &mut Session,
    keys: &[TopicKey],
    provider: &str,
    content: Option<Value>,
) -> Result<usize, CommandError> {
    let mut changed = 0;
    for &key in keys {
        if set_extension(session, Owner::Topic(key), provider, content.clone())? {
            changed += 1;
        }
    }
    Ok(changed)
}

/// 选中的主题是不是都已经这样。
fn all(session: &Session, keys: &[TopicKey], test: impl Fn(&Extra) -> bool) -> bool {
    let mut topics = keys.iter().filter_map(|&k| session.doc().topic(k));
    topics.all(|t| test(&t.extra))
}

/// `topic.clamp`：标题只显示前几行。
pub(super) fn set_clamp(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let lines = match index(args, "lines") {
        Some(n) if n <= 100 => n,
        Some(_) => return Err(CommandError::BadArgs("行数最多 100".into())),
        None if all(session, &keys, |e| clamp(e).is_some()) => 0,
        None => 1,
    };
    let content = (lines > 0).then(|| json!({ "lines": lines }));
    let changed = set_all(session, &keys, CLAMP, content)?;
    Ok(json!({ "lines": lines, "changed": changed }))
}

/// `topic.dot`：缩成一个小点。
pub(super) fn set_dot(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let on = flag(args, "enabled").unwrap_or_else(|| !all(session, &keys, is_dot));
    let root = |&k: &TopicKey| session.doc().topic(k).is_some_and(|t| t.parent().is_none());
    if on && keys.iter().any(root) {
        return Err(CommandError::BadArgs("中心主题不能缩成小点".into()));
    }
    let changed = set_all(session, &keys, DOT, on.then(|| json!({ "enabled": true })))?;
    Ok(json!({ "enabled": on, "changed": changed }))
}

/// `topic.markerPlace`：标记放在标题左边还是上方。
pub(super) fn marker_place(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let at = text(args, "at").unwrap_or_default();
    let content = match at {
        "above" | "beside" => Some(json!({ "at": at })),
        "auto" => None,
        _ => {
            return Err(CommandError::BadArgs(
                "at 只能是 above、beside 或 auto".into(),
            ));
        }
    };
    let changed = set_all(session, &keys, MARKER_PLACE, content)?;
    Ok(json!({ "at": at, "changed": changed }))
}

/// `map.markerPlace`：整张画布的标记放哪里。
pub(super) fn sheet_marker_place(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let at = text(args, "at").unwrap_or_default();
    let content = match at {
        "above" => Some(json!({ "at": at })),
        "beside" => None,
        _ => return Err(CommandError::BadArgs("at 只能是 above 或 beside".into())),
    };
    let changed = set_extension(session, Owner::Sheet(page), MARKER_PLACE, content)?;
    Ok(json!({ "at": at, "changed": changed }))
}

/// `topic.childAlign`：主题对着第一个、最后一个下级，还是正中间。
pub(super) fn child_align(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let at = text(args, "at").unwrap_or_default();
    let content = match at {
        "first" | "last" => Some(json!({ "at": at })),
        "middle" => None,
        _ => {
            return Err(CommandError::BadArgs(
                "at 只能是 first、middle 或 last".into(),
            ));
        }
    };
    let changed = set_all(session, &keys, CHILD_ALIGN, content)?;
    Ok(json!({ "at": at, "changed": changed }))
}
