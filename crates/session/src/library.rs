//! 跨导图搜索：在一批 `.xmind` 文件里按文字找主题。
//!
//! 只读文件，不占用打开的文档。读过的文件按修改时间和大小缓存抽出来的文字，
//! 再搜同一批时不用重新解包。窗口在后台线程里持有 [`Library`]，命令行和 Agent
//! 走 `home.searchContent`，两边用的是同一段查找。

use crate::pinyin;
use mm_model::{Document, Topic};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 一次最多看多少个文件、单个文件最大多少字节。超出的数量会报出来。
pub const MAX_FILES: usize = 2_000;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// 往下找几层文件夹。
const MAX_DEPTH: usize = 6;
/// 找文件时最多看多少个文件夹条目，防止误选整个硬盘。
const MAX_SEEN: usize = 100_000;

/// 一处匹配。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub sheet: String,
    pub topic: String,
    pub title: String,
    /// 命中的不是标题时，是哪一种内容和它的片段。
    pub excerpt: Option<(&'static str, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// 看过的文件数。
    pub files: usize,
    /// 匹配的主题总数，可能多于 `hits`。
    pub total: usize,
    /// 打不开的文件：加密、损坏、太大。
    pub unreadable: Vec<PathBuf>,
}

struct Line {
    sheet: String,
    topic: String,
    title: String,
    more: Vec<(&'static str, String)>,
}

type Stamp = (Option<SystemTime>, u64);

#[derive(Default)]
pub struct Library {
    /// 值为 `None` 表示这个版本的文件打不开。
    read: HashMap<PathBuf, (Stamp, Option<Vec<Line>>)>,
}

/// 要找的文件：列出的文件，加上各文件夹里的 `.xmind`（含子文件夹）。
/// 返回的第二项为真表示没有列全。
pub fn collect(files: &[PathBuf], folders: &[PathBuf]) -> (Vec<PathBuf>, bool) {
    let mut out: Vec<PathBuf> = files.iter().filter(|p| p.is_file()).cloned().collect();
    let mut stack: Vec<(PathBuf, usize)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    let (mut seen, mut cut) = (0, false);
    while let Some((folder, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            // 不跟随符号链接，免得绕圈。
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if hidden {
                continue;
            } else if kind.is_dir() {
                if depth + 1 < MAX_DEPTH {
                    stack.push((path, depth + 1));
                } else {
                    cut = true;
                }
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("xmind"))
            {
                out.push(path);
            }
        }
        if seen > MAX_SEEN {
            cut = true;
            break;
        }
    }
    let mut known = std::collections::HashSet::new();
    out.retain(|p| known.insert(p.clone()));
    cut |= out.len() > MAX_FILES;
    out.truncate(MAX_FILES);
    (out, cut)
}

fn more_of(topic: &Topic) -> Vec<(&'static str, String)> {
    let mut more = Vec::new();
    if let Some(note) = topic
        .extra
        .get("notes")
        .and_then(|n| n.pointer("/plain/content"))
        .and_then(Value::as_str)
    {
        more.push(("note", note.to_owned()));
    }
    for label in topic
        .extra
        .get("labels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        more.push(("label", label.to_owned()));
    }
    if let Some(href) = topic
        .extra
        .get("href")
        .and_then(Value::as_str)
        .filter(|h| h.starts_with("http"))
    {
        more.push(("link", href.to_owned()));
    }
    more
}

fn lines(doc: &Document) -> Vec<Line> {
    let mut out = Vec::new();
    for sheet in doc.sheets() {
        for key in doc.walk(sheet.root) {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            let more = more_of(topic);
            if topic.title_str().is_empty() && more.is_empty() {
                continue;
            }
            out.push(Line {
                sheet: sheet.title.clone().unwrap_or_default(),
                topic: topic.id.clone(),
                title: topic.title_str().to_owned(),
                more,
            });
        }
    }
    out
}

/// 命中位置前后各留一小段。
fn excerpt(text: &str, needle: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let at = lower.find(needle)?;
    let before = lower[..at].chars().count();
    let start = before.saturating_sub(16);
    let part: String = text
        .chars()
        .skip(start)
        .take(needle.chars().count() + 48)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let more = start + part.chars().count() < text.chars().count();
    Some(format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        part.trim(),
        if more { "…" } else { "" }
    ))
}

impl Library {
    fn load(&mut self, path: &Path) -> Option<&[Line]> {
        let meta = std::fs::metadata(path).ok()?;
        let stamp = (meta.modified().ok(), meta.len());
        if self.read.get(path).is_none_or(|(old, _)| *old != stamp) {
            let found = (stamp.1 <= MAX_BYTES)
                .then(|| std::fs::read(path).ok())
                .flatten()
                .and_then(|bytes| mm_format_xmind::open(bytes).ok())
                .and_then(|opened| opened.document)
                .map(|doc| lines(&doc));
            self.read.insert(path.to_owned(), (stamp, found));
        }
        self.read.get(path)?.1.as_deref()
    }

    /// 在这些文件里找。空格隔开的几个词要在同一个主题里都出现；标题也认拼音首字母。
    /// `stop` 返回真时提前结束，窗口用它放弃已经过时的查找。
    pub fn search(
        &mut self,
        files: &[PathBuf],
        query: &str,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> Found {
        let words: Vec<String> = query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut out = Found::default();
        if words.is_empty() {
            return out;
        }
        for path in files {
            if stop() {
                break;
            }
            out.files += 1;
            let Some(lines) = self.load(path) else {
                out.unreadable.push(path.clone());
                continue;
            };
            for line in lines {
                let mut shown = None;
                let all = words.iter().all(|word| {
                    if pinyin::matches(&line.title, word) {
                        return true;
                    }
                    let hit = line
                        .more
                        .iter()
                        .find_map(|(kind, text)| Some((*kind, excerpt(text, word)?)));
                    let found = hit.is_some();
                    shown = shown.take().or(hit);
                    found
                });
                if all {
                    out.total += 1;
                    if out.hits.len() < limit {
                        out.hits.push(Hit {
                            path: path.clone(),
                            sheet: line.sheet.clone(),
                            topic: line.topic.clone(),
                            title: line.title.clone(),
                            excerpt: shown,
                        });
                    }
                }
            }
        }
        out
    }
}
