//! 从别的导图拿样子：画布风格和命名样式。可以只拿一次，也可以一直跟着那份导图。

use super::fields::{Owner, set_extension, set_field};
use super::outside::{locate, open_other, origin, path_arg};
use super::{Args, flag, palette, sheet, text};
use crate::{CommandError, Session};
use mm_layout::numbers::extension;
use serde_json::{Value, json};

/// 跟着哪份导图的样子：`{"path", "near"}`。
const FOLLOW: &str = "ramo.followLook";

/// 把 `from` 里 `own` 没有的键补进去；两边都是对象时往里比。
fn fill(own: &mut Value, from: &Value) {
    let mut todo = vec![(own, from)];
    while let Some((own, from)) = todo.pop() {
        let (Value::Object(own), Value::Object(from)) = (own, from) else {
            continue;
        };
        for (key, value) in from {
            if !own.contains_key(key) {
                own.insert(key.clone(), value.clone());
            }
        }
        for (key, value) in own.iter_mut() {
            if let Some(from) = from.get(key) {
                todo.push((value, from));
            }
        }
    }
}

/// 把另一份导图第一张画布的风格和全部命名样式拿过来。`keep` 时自己有的都不动。
fn take(
    session: &mut Session,
    page: usize,
    other: &Session,
    keep: bool,
) -> Result<Value, CommandError> {
    let owner = Owner::Sheet(page);
    let theirs = palette::load_theme(other, Owner::Sheet(0))?;
    let theme = if keep {
        let mut mine = palette::load_theme(session, owner)?;
        fill(&mut mine, &theirs);
        mine
    } else {
        theirs
    };
    let restyled = set_field(session, owner, "theme", Some(theme))?;
    let styles = super::named_style::adopt(session, page, other, keep)?;
    Ok(json!({"theme": restyled, "styles": styles}))
}

/// `look.fromMap`：拿一次。
pub(super) fn from_map(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let other = open_other(session, &path_arg(args))?;
    take(session, page, &other, flag(args, "keepOwn") == Some(true))
}

/// `look.follow`：跟着那份导图，马上更新一次，以后每次打开再更新；`enabled:false` 不再跟。
pub(super) fn follow(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let owner = Owner::Sheet(page);
    if flag(args, "enabled") == Some(false) {
        let changed = set_extension(session, owner, FOLLOW, None)?;
        return Ok(json!({"following": null, "changed": changed}));
    }
    let known = session.doc().sheets().get(page);
    let known = known.and_then(|s| extension(&s.extra, FOLLOW)).cloned();
    let path = match text(args, "path") {
        Some(_) => path_arg(args),
        None => known
            .and_then(|k| locate(session, &k))
            .ok_or_else(|| CommandError::BadArgs("没有在跟随，或者那份导图不在了".into()))?,
    };
    let other = open_other(session, &path)?;
    let from = Value::Object(origin(session, &path));
    set_extension(session, owner, FOLLOW, Some(from))?;
    let mut done = take(session, page, &other, false)?;
    done["following"] = json!(path.display().to_string());
    Ok(done)
}

/// 刚打开的导图照着它跟随的那份更新样子。不进撤销历史，也不算修改过；来源不在就保持原样。
pub(crate) fn refresh_opened(session: &mut Session) {
    if !matches!(session.access(), mm_format_xmind::Access::Editable) {
        return;
    }
    let sheets = session.doc().sheets().iter().enumerate();
    let following: Vec<(usize, Value)> = sheets
        .filter_map(|(i, s)| Some((i, extension(&s.extra, FOLLOW)?.clone())))
        .collect();
    for (page, from) in following {
        let Some(path) = locate(session, &from) else {
            continue;
        };
        let Ok(other) = open_other(session, &path) else {
            continue;
        };
        let before = session.txn.replace(Default::default());
        let _ = take(session, page, &other, false);
        session.txn = before;
    }
}
