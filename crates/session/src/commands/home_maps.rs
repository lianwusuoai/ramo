//! 主页「我的导图」：钉住的常用导图在前，最近打开的在后。

use super::{Args, flag, text};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// 设置里的键，存一组文件路径。
const PINNED: &str = "home.pinned";
const MAX_PINNED: usize = 60;
/// 缩略图和它所在的文件太大就不看了，主页不能因此卡住。
const MAX_FILE: u64 = 64 << 20;
const MAX_PICTURE: u64 = 8 << 20;
/// 没有缩略图时，多大以内的文件现画一张。
const MAX_DRAWN: u64 = 2 << 20;

fn pinned(session: &Session) -> Vec<String> {
    let list = session.preference(PINNED).and_then(Value::as_array);
    let paths = list.into_iter().flatten().filter_map(Value::as_str);
    paths.map(str::to_string).collect()
}

/// `home.maps`：钉住的和最近的导图。
pub(super) fn list(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let pinned = pinned(session);
    let recent = session.recent.iter().filter(|p| !pinned.contains(p));
    let maps: Vec<Value> = pinned
        .iter()
        .map(|p| (p, true))
        .chain(recent.map(|p| (p, false)))
        .map(|(raw, pin)| {
            let path = Path::new(raw);
            let name = |p: Option<&std::ffi::OsStr>| p.map(|n| n.to_string_lossy().into_owned());
            let about = std::fs::metadata(path).ok().filter(|m| m.is_file());
            let modified = about
                .as_ref()
                .and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            json!({
                "path": raw,
                "title": name(path.file_stem()),
                "folder": name(path.parent().and_then(Path::file_name)),
                "pinned": pin,
                "missing": about.is_none(),
                "modified": modified,
            })
        })
        .collect();
    Ok(json!({ "maps": maps }))
}

/// `home.pin`：把一份导图钉在主页，或取下来。
pub(super) fn pin(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = match text(args, "path").filter(|p| !p.trim().is_empty()) {
        Some(path) => std::path::absolute(path)?,
        None => session
            .path()
            .ok_or_else(|| CommandError::BadArgs("当前导图还没保存成文件".into()))
            .and_then(|p| Ok(std::path::absolute(p)?))?,
    };
    let path = path
        .to_str()
        .ok_or_else(|| CommandError::BadArgs("文件路径无法显示".into()))?
        .to_string();
    let mut list = pinned(session);
    let on = flag(args, "enabled").unwrap_or(!list.contains(&path));
    list.retain(|p| *p != path);
    if on {
        if !Path::new(&path).is_file() {
            return Err(CommandError::BadArgs(format!("找不到文件 {path}")));
        }
        if list.len() >= MAX_PINNED {
            return Err(CommandError::BadArgs(format!(
                "主页最多钉 {MAX_PINNED} 份导图"
            )));
        }
        list.push(path.clone());
    }
    session.set_preference(PINNED, json!(list))?;
    Ok(json!({ "path": path, "pinned": on }))
}

/// 导图的样子：先用文件里自带的缩略图，没有的话现画一张。太大、加密或读不出来时
/// 返回 `None`。要读文件和排版，别放在画界面的线程里。
pub fn map_cover(path: &Path) -> Option<Vec<u8>> {
    let about = std::fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let own = mm_format_xmind::zip_part(&bytes, "Thumbnails/thumbnail.png", MAX_PICTURE);
    if let Some(picture) = own.ok()? {
        return Some(picture);
    }
    if about.len() > MAX_DRAWN {
        return None;
    }
    let opened = mm_format_xmind::open(bytes).ok()?;
    let doc = opened.document.filter(|d| d.live_count() <= 4096)?;
    let (layout, adornments) = super::export_helpers::layout_doc_with_adornments(&doc, 0).ok()?;
    let scene = mm_export::SceneInput {
        doc: &doc,
        layout: &layout,
        image: &|name| opened.package.entry_bytes(name).ok().flatten(),
        adornments: Some(&adornments),
        overlays: &mm_export::Overlays::default(),
    };
    Some(mm_export::preview_png(&scene, 480).ok()?.0)
}
