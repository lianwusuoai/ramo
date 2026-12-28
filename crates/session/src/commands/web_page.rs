//! `export.webPage`：导出成一个能展开折叠的网页文件；`export.embedCode`：把它放进别的网页。

use super::{Args, flag, index, sheet, text, write_export};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn export(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let (page, sheets) = page(session, args)?;
    write_export(
        path,
        page.html.as_bytes(),
        flag(args, "overwrite") == Some(true),
    )?;
    Ok(json!({
        "path": path.display().to_string(),
        "bytes": page.html.len(),
        "sheets": sheets,
        "topics": page.topics,
        "images": page.images,
        // 不为零时有内容没带进网页。
        "skippedImages": page.skipped_images,
        "skippedAttachments": page.skipped_attachments,
        "note": "网页统一用向右展开的排法，不复刻原来的结构；外框和专区只在画布里有",
    }))
}

fn page(session: &Session, args: &Args) -> Result<(mm_export::WebPage, usize), CommandError> {
    let sheets: Vec<usize> = match text(args, "scope").unwrap_or("allSheets") {
        "allSheets" => (0..session.doc().sheets().len()).collect(),
        "currentSheet" => vec![sheet(session, args)?],
        other => {
            return Err(CommandError::BadArgs(format!(
                "scope 只能是 allSheets 或 currentSheet，不能是 {other}"
            )));
        }
    };
    let package = session.package();
    let page = mm_export::web_page(
        session.doc(),
        &sheets,
        flag(args, "includeNotes") != Some(false),
        &|entry| package.entry_bytes(entry).ok().flatten(),
    );
    Ok((page, sheets.len()))
}

/// 一段能贴进任何网页的代码。给了网址就引用那个网址，没给就把整张导图写在代码里。
pub(super) fn embed(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let height = index(args, "height").unwrap_or(600);
    if !(100..=5000).contains(&height) {
        return Err(CommandError::BadArgs("高度要在 100 到 5000 之间".into()));
    }
    let quote = |s: &str| {
        s.replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
    };
    let doc = session.doc();
    let root = doc.sheets().get(sheet(session, args)?).map(|s| s.root);
    let title = root.and_then(|key| doc.topic(key)).map(|t| t.title_str());
    let title = quote(&title.unwrap_or_default().replace(['\r', '\n'], " "));
    let url = text(args, "url").map(str::trim).filter(|u| !u.is_empty());
    let source = match url {
        Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
            format!("src=\"{}\"", quote(url))
        }
        Some(_) => {
            return Err(CommandError::BadArgs(
                "网址要以 http:// 或 https:// 开头".into(),
            ));
        }
        None => format!(
            "sandbox=\"allow-scripts allow-popups\" srcdoc=\"{}\"",
            quote(&page(session, args)?.0.html)
        ),
    };
    let code = format!(
        "<iframe {source} title=\"{title}\" style=\"width:100%;height:{height}px;border:0\" loading=\"lazy\"></iframe>"
    );
    Ok(json!({"text": code, "bytes": code.len(), "selfContained": url.is_none()}))
}
