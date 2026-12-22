//! `export.webPage`：导出成一个能展开折叠的网页文件。

use super::{Args, flag, sheet, text, write_export};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn export(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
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
    write_export(
        path,
        page.html.as_bytes(),
        flag(args, "overwrite") == Some(true),
    )?;
    Ok(json!({
        "path": path.display().to_string(),
        "bytes": page.html.len(),
        "sheets": sheets.len(),
        "topics": page.topics,
        "images": page.images,
        // 不为零时有内容没带进网页。
        "skippedImages": page.skipped_images,
        "skippedAttachments": page.skipped_attachments,
        "note": "网页统一用向右展开的排法，不复刻原来的结构；外框和专区只在画布里有",
    }))
}
