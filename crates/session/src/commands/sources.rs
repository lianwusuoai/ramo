//! 从书签文件和本机目录导入一张新画布，全程只用标题和网页链接。
use super::import_ext::{insert_outline_sheet, read_bounded};
use super::{Args, CommandError, text};
use crate::Session;
use mm_import::{ImportError, MAX_DEPTH, Node, Outline};
use serde_json::Value;
use std::path::Path;

fn source(args: &Args) -> Result<&Path, CommandError> {
    text(args, "path")
        .filter(|p| !p.is_empty())
        .map(Path::new)
        .ok_or_else(|| CommandError::BadArgs("路径不能为空".into()))
}

pub(super) fn bookmarks(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = source(args)?;
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Bookmarks");
    let outline = mm_import::bookmarks(&read_bounded(path)?, title)?;
    insert_outline_sheet(s, &outline, title.to_string())
}

// 包括略过的隐藏项和符号链接，避免极广的目录耗尽内存或拖住窗口。
const MAX_ENTRIES: usize = 10_000;

pub(super) fn folder(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = source(args)?;
    if !path.symlink_metadata()?.is_dir() {
        return Err(CommandError::BadArgs(
            "请选择文件夹本身，不要选择链接".into(),
        ));
    }
    let path = std::path::absolute(path)?;
    let title = name(&path)?;
    let mut outline = Outline {
        title: Some(title.clone()),
        nodes: Vec::new(),
        relationships: Vec::new(),
        skipped: Default::default(),
        options: Default::default(),
    };
    let mut pending = vec![(path, true, None, 0usize)];
    let mut seen = 1;
    while let Some((path, dir, parent, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Err(ImportError::TooDeep { limit: MAX_DEPTH }.into());
        }
        let i = outline.nodes.len();
        outline.nodes.push(Node {
            title: name(&path)?,
            depth,
            parent,
            ..Node::default()
        });
        if !dir {
            continue;
        }
        let mut entries = Vec::new();
        for entry in path.read_dir()? {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err(CommandError::BadArgs(format!(
                    "目录超过 {MAX_ENTRIES} 项，请选择更小的文件夹"
                )));
            }
            let entry = entry?;
            let ty = entry.file_type()?;
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden || (!ty.is_dir() && !ty.is_file()) {
                *outline.skipped.entry("hiddenOrSpecial".into()).or_default() += 1;
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Windows 目录联接也不可跟随。
                if entry.metadata()?.file_attributes() & 0x400 != 0 {
                    *outline.skipped.entry("hiddenOrSpecial".into()).or_default() += 1;
                    continue;
                }
            }
            entries.push((entry.path(), ty.is_dir()));
        }
        entries.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (sub, is_dir) in entries.into_iter().rev() {
            pending.push((sub, is_dir, Some(i), depth + 1));
        }
    }
    insert_outline_sheet(s, &outline, title)
}

fn name(path: &Path) -> Result<String, CommandError> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or_else(|| CommandError::BadArgs("请选一个名称有效的子文件夹".into()))
}
