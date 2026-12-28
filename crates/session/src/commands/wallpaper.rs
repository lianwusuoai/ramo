//! `map.backgroundImage`：用自己的图片或 SVG 当画布背景。
//!
//! 图片存进文件包，写法存在画布扩展 `ramo.background`，见 `mm_layout::Wallpaper`。
//! 只有千枝认识这个扩展，用 Xmind 打开时看不到背景图，文件里的数据不受影响。

use super::fields::{Owner, extension, set_extension, set_extension_with_refs, unknown_shape};
use super::{Args, flag, sheet, text};
use crate::{CommandError, Session};
use mm_layout::{Fit, WALLPAPER, WALLPAPER_OPACITY};
use serde_json::{Map, Value, json};
use std::path::Path;

pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let owner = Owner::Sheet(index);
    if flag(args, "clear") == Some(true) {
        if args.keys().any(|k| k != "clear" && k != "sheet") {
            return Err(CommandError::BadArgs("去掉背景图片时不能带别的设置".into()));
        }
        let changed = set_extension(session, owner, WALLPAPER, None)?;
        return Ok(json!({"sheetIndex": index, "changed": changed, "background": null}));
    }
    let mut content = match extension(session, owner, WALLPAPER)? {
        None => Map::new(),
        Some((_, Value::Object(map))) => map,
        Some(_) => return Err(unknown_shape(WALLPAPER)),
    };
    let path = text(args, "path").map(str::trim).filter(|p| !p.is_empty());
    let fit = text(args, "fit").filter(|f| !f.is_empty());
    let opacity = args.get("opacity").and_then(Value::as_f64);
    if path.is_none() && fit.is_none() && opacity.is_none() {
        return Err(CommandError::BadArgs(
            "path、fit、opacity、clear 至少提供一个".into(),
        ));
    }
    if path.is_none() && !content.contains_key("src") {
        return Err(CommandError::BadArgs(
            "这张画布还没有背景图片，请先选一张".into(),
        ));
    }
    if let Some(fit) = fit {
        if Fit::parse(fit).is_none() {
            return Err(CommandError::BadArgs(
                "fit 只能是 cover、contain 或 tile".into(),
            ));
        }
        content.insert("fit".into(), json!(fit));
    }
    if let Some(value) = opacity {
        if !(0.0..=1.0).contains(&value) {
            return Err(CommandError::BadArgs("opacity 必须在 0 到 1 之间".into()));
        }
        content.insert("opacity".into(), json!(value));
    }
    // 全部校验完再把图片放进文件包。
    if let Some(path) = path {
        let (bytes, tone) = read_picture(Path::new(path))?;
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        let (_, uri) = session.stage_resource(bytes, name.as_deref());
        content.insert("src".into(), json!(uri));
        content.insert("tone".into(), json!(tone));
        content.entry("fit").or_insert_with(|| json!("cover"));
        content
            .entry("opacity")
            .or_insert_with(|| json!((f64::from(WALLPAPER_OPACITY) * 100.0).round() / 100.0));
    }
    let refs = content
        .get("src")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .into_iter()
        .collect();
    let next = Value::Object(content);
    let changed = set_extension_with_refs(session, owner, WALLPAPER, next.clone(), refs)?;
    Ok(json!({"sheetIndex": index, "changed": changed, "background": next}))
}

/// 读图片并确认真能画出来，顺便算出它的平均颜色，挑文字颜色时用。
fn read_picture(path: &Path) -> Result<(Vec<u8>, String), CommandError> {
    let bytes = super::link_image::read_image_file(path)?;
    let entry = if super::link_image::image_format_of(&bytes) == Some("svg") {
        "a.svg"
    } else {
        "a"
    };
    let shown = super::display_image_bytes(entry, bytes.clone())?;
    let tone = mm_export::image_tone(&shown).map_err(CommandError::BadArgs)?;
    Ok((bytes, tone.to_hex()))
}
