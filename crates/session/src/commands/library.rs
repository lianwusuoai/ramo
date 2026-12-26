//! `home.searchContent`：在所有导图里搜内容。

use super::{Args, index, text};
use crate::library::{self, Library};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 没指定文件夹时的范围：最近打开的文件，加上偏好里记住的文件夹。
pub(super) fn search_content(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Some(folder) = text(args, "remember") {
        let folder = folder.trim();
        if !folder.is_empty() && !PathBuf::from(folder).is_dir() {
            return Err(CommandError::BadArgs(format!("找不到文件夹 {folder}")));
        }
        session.set_preference("searchFolder", json!(folder))?;
    }
    let (files, folders) = match text(args, "folder") {
        Some(folder) => {
            let folder = PathBuf::from(folder);
            if !folder.is_dir() {
                return Err(CommandError::BadArgs(format!(
                    "找不到文件夹 {}",
                    folder.display()
                )));
            }
            (Vec::new(), vec![folder])
        }
        None => session.search_scope(),
    };
    let (files, incomplete) = library::collect(&files, &folders);
    let limit = index(args, "limit").unwrap_or(100);
    let found = Library::default().search(
        &files,
        text(args, "query").unwrap_or_default(),
        limit,
        &|| false,
    );
    Ok(json!({
        "hits": found.hits.iter().map(|h| json!({
            "path": h.path.display().to_string(),
            "sheet": h.sheet,"parents":h.parents,
            "topic": h.topic,
            "title": h.title,
            "in": h.excerpt.as_ref().map_or("title", |(kind, _)| *kind),
            "excerpt": h.excerpt.as_ref().map(|(_, text)| text),
        })).collect::<Vec<_>>(),
        "total": found.total,
        "files": found.files,
        "unreadable": found.unreadable.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "incomplete": incomplete,
    }))
}

impl Session {
    /// 跨导图搜索的范围：最近打开的文件和记住的文件夹。
    pub fn search_scope(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut files: Vec<PathBuf> = self
            .tabs()
            .filter_map(|t| t.path().map(PathBuf::from))
            .collect();
        files.extend(self.recent.iter().map(PathBuf::from));
        let folders = self
            .preference("searchFolder")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .into_iter()
            .collect();
        (files, folders)
    }
}
