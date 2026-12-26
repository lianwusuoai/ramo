//! 跨导图搜索：在一批 `.xmind` 文件里按文字找主题。
//!
//! 只读文件，不占用打开的文档。读过的文件按修改时间和大小缓存抽出来的文字，
//! 再搜同一批时不用重新解包。窗口在后台线程里持有 [`Library`]，命令行和 Agent
//! 走 `home.searchContent`，两边用的是同一段查找。

use crate::map_link::{self, MapLink, same_file};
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
    pub parents: Vec<String>,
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
    parent: Option<usize>,
    sheet: String,
    topic: String,
    title: String,
    more: Vec<(&'static str, String)>,
    /// 链接到别的导图。
    to: Option<MapLink>,
}

/// 一条待办或任务。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    /// 空的表示就在打开的这份导图里。
    pub path: PathBuf,
    pub sheet: String,
    pub topic: String,
    pub title: String,
    /// 上级主题的标题。
    pub under: String,
    /// 截止日期，1970 年起第几天。
    pub due: Option<i64>,
    pub priority: Option<u64>,
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Todos {
    pub todos: Vec<Todo>,
    pub files: usize,
    pub unreadable: Vec<PathBuf>,
}

/// 有日期的在前，早的在前；同一天按优先级。
pub fn sort_todos(todos: &mut [Todo]) {
    todos.sort_by_key(|t| {
        (
            t.done,
            t.due.is_none(),
            t.due,
            t.priority.filter(|p| *p > 0).unwrap_or(u64::MAX),
        )
    });
}

/// 文档里的待办和任务。带下级任务的汇总任务不列，列它下面真正要做的。
pub(crate) fn todos(doc: &Document, done: bool) -> Vec<Todo> {
    let mut out = Vec::new();
    for sheet in doc.sheets() {
        for topic in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
            let Some(task) = mm_layout::numbers::extension(&topic.extra, "org.xmind.ui.task")
            else {
                continue;
            };
            let status = task.get("status").and_then(Value::as_str);
            let progress = task.get("progress").and_then(Value::as_f64);
            if status.is_none() && progress.is_none()
                || status == Some("cancelled")
                || task.get("summary").and_then(Value::as_bool) == Some(true)
            {
                continue;
            }
            let finished = status == Some("done") || progress.is_some_and(|p| p >= 1.0);
            if finished && !done {
                continue;
            }
            out.push(Todo {
                path: PathBuf::new(),
                sheet: sheet.title.clone().unwrap_or_default(),
                topic: topic.id.clone(),
                title: topic.title_str().to_owned(),
                under: topic
                    .parent()
                    .and_then(|p| doc.topic(p))
                    .map(|p| p.title_str().to_owned())
                    .unwrap_or_default(),
                due: task
                    .get("due")
                    .and_then(Value::as_i64)
                    .map(|ms| mm_layout::dates::civil_ms(ms).div_euclid(86_400_000)),
                priority: task.get("priority").and_then(Value::as_u64),
                done: finished,
            });
        }
    }
    out
}

type Stamp = (Option<SystemTime>, u64);

/// 一份文件里抽出来的东西。
struct Text {
    lines: Vec<Line>,
    todos: Vec<Todo>,
}

#[derive(Default)]
pub struct Library {
    /// 值为 `None` 表示这个版本的文件打不开。
    read: HashMap<PathBuf, (Stamp, Option<Text>)>,
}

/// 要找的文件：列出的文件，加上各文件夹里的 `.xmind`（含子文件夹）。
/// 返回的第二项为真表示没有列全。
pub fn collect(files: &[PathBuf], folders: &[PathBuf]) -> (Vec<PathBuf>, bool) {
    let mut out: Vec<PathBuf> = files.iter().filter(|p| p.is_file()).cloned().collect();
    let mut stack: Vec<(PathBuf, usize)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    let (mut seen, mut cut) = (0, false);
    while let Some((folder, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            cut = true;
            continue;
        };
        for entry in entries {
            seen += 1;
            if seen > MAX_SEEN {
                break;
            }
            let Ok(entry) = entry else {
                cut = true;
                continue;
            };
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            // 不跟随符号链接，免得绕圈。
            let Ok(kind) = entry.file_type() else {
                cut = true;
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

/// 只读地打开一份导图。加密、损坏、太大的打不开。
pub(crate) fn read_map(path: &Path) -> Option<Document> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    mm_format_xmind::open(std::fs::read(path).ok()?)
        .ok()?
        .document
}

fn lines(doc: &Document, folder: Option<&Path>) -> Vec<Line> {
    let mut out = Vec::new();
    let mut indices = HashMap::new();
    for sheet in doc.sheets() {
        for key in doc.walk(sheet.root) {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            let more = more_of(topic);
            let to = map_link::of(&topic.extra, folder);
            indices.insert(key, out.len());
            out.push(Line {
                parent: topic.parent().and_then(|k| indices.get(&k).copied()),
                sheet: sheet.title.clone().unwrap_or_default(),
                topic: topic.id.clone(),
                title: topic.title_str().to_owned(),
                more,
                to,
            });
        }
    }
    out
}

// 只给实际列出的结果生成路径，避免为深层树的每个节点重复存储整条路径。
fn parents(lines: &[Line], line: &Line) -> Vec<String> {
    let mut result = Vec::new();
    let mut p = line.parent;
    while let Some(parent) = p.and_then(|i| lines.get(i)) {
        if result.len() >= 32 {
            result.push("…".into());
            break;
        }
        result.push(parent.title.clone());
        p = parent.parent;
    }
    result.reverse();
    result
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
    fn load(&mut self, path: &Path) -> Option<&Text> {
        let meta = std::fs::metadata(path).ok()?;
        let stamp = (meta.modified().ok(), meta.len());
        if self.read.get(path).is_none_or(|(old, _)| *old != stamp) {
            let found = read_map(path).map(|doc| Text {
                lines: lines(&doc, path.parent()),
                todos: todos(&doc, true),
            });
            self.read.insert(path.to_owned(), (stamp, found));
        }
        self.read.get(path)?.1.as_ref()
    }

    /// 这些文件里的待办和任务。
    pub fn tasks(&mut self, files: &[PathBuf], done: bool, stop: &dyn Fn() -> bool) -> Todos {
        let mut out = Todos::default();
        for path in files {
            if stop() {
                break;
            }
            out.files += 1;
            let Some(text) = self.load(path) else {
                out.unreadable.push(path.clone());
                continue;
            };
            let wanted = text.todos.iter().filter(|t| done || !t.done);
            out.todos.extend(wanted.map(|t| Todo {
                path: path.clone(),
                ..t.clone()
            }));
        }
        out
    }

    /// 这些文件里有谁链接到了导图 `target`；给了主题 ID 就只要链接到那个主题的。
    pub fn mentions(
        &mut self,
        files: &[PathBuf],
        target: &Path,
        topic: Option<&str>,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> Found {
        let mut out = Found::default();
        // 文件名都不一样就不用去磁盘上比。
        let same_name = |p: &Path| {
            let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
            name(p) == name(target)
        };
        for path in files {
            if stop() {
                break;
            }
            if same_file(path, target) {
                continue;
            }
            out.files += 1;
            let Some(text) = self.load(path) else {
                out.unreadable.push(path.clone());
                continue;
            };
            for line in &text.lines {
                let Some(to) = &line.to else {
                    continue;
                };
                if (topic.is_some() && to.topic.as_deref() != topic)
                    || !same_name(&to.path)
                    || !same_file(&to.path, target)
                {
                    continue;
                }
                out.total += 1;
                if out.hits.len() < limit {
                    out.hits.push(Hit {
                        path: path.clone(),
                        sheet: line.sheet.clone(),
                        parents: parents(&text.lines, line),
                        topic: line.topic.clone(),
                        title: line.title.clone(),
                        excerpt: None,
                    });
                }
            }
        }
        out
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
            let Some(text) = self.load(path) else {
                out.unreadable.push(path.clone());
                continue;
            };
            for line in &text.lines {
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
                            parents: parents(&text.lines, line),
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

/// 当前画布所在文件用内存版本。其余导图只看已保存的版本，按目标文件合并读取请求。
pub fn check_maps(
    doc: &Document,
    own: Option<&Path>,
    folder: Option<&Path>,
    stop: &dyn Fn() -> bool,
) -> Value {
    use serde_json::json;
    const MAX_LINKS: usize = 20_000;
    const MAX_ROWS: usize = 500;
    let (files, mut cut) =
        folder.map_or_else(|| (Vec::new(), false), |p| collect(&[], &[p.into()]));
    let mut by_file: HashMap<PathBuf, Vec<(Value, Option<String>)>> = HashMap::new();
    let mut problems = Vec::new();
    let mut scanned = 0usize;
    let mut links = 0;
    let mut total = 0usize;
    let mut note = |mut row: Value, kind: &str| {
        total += 1;
        if problems.len() < MAX_ROWS {
            row["reason"] = json!(kind);
            problems.push(row);
        }
    };
    'files: for source in std::iter::once(None).chain(files.iter().map(Some)) {
        if stop() {
            cut = true;
            break;
        }
        let disk;
        let (map, path) = if let Some(file) = source {
            if own.is_some_and(|p| same_file(p, file)) {
                continue;
            }
            let Some(loaded) = read_map(file) else {
                note(json!({"source":file}), "unreadable");
                continue;
            };
            disk = loaded;
            (&disk, Some(file.as_path()))
        } else {
            (doc, own)
        };
        scanned += 1;
        for sheet in map.sheets() {
            for key in map.walk(sheet.root) {
                if stop() {
                    cut = true;
                    break 'files;
                }
                let Some(t) = map.topic(key) else { continue };
                let Some(target) = map_link::of(&t.extra, path.and_then(Path::parent)) else {
                    continue;
                };
                if links >= MAX_LINKS {
                    cut = true;
                    break 'files;
                }
                links += 1;
                let row = json!({"source":path,"current":source.is_none(),"sheet":sheet.title,"topic":t.id,"title":t.title_str(),"path":target.path,"target":target.topic,"targetTitle":target.title});
                by_file
                    .entry(target.path)
                    .or_default()
                    .push((row, target.topic));
            }
        }
    }
    let mut targets = by_file.into_iter().collect::<Vec<_>>();
    targets.sort_by(|a, b| a.0.cmp(&b.0));
    for (index, (path, rows)) in targets.into_iter().enumerate() {
        if stop() || index >= MAX_FILES {
            cut = true;
            break;
        }
        let disk;
        let target = if own.is_some_and(|p| same_file(p, &path)) {
            Some(doc)
        } else {
            disk = read_map(&path);
            disk.as_ref()
        };
        let missing = target.is_none() && matches!(path.try_exists(), Ok(false));
        for (row, id) in rows {
            match target {
                None => note(row, if missing { "missingFile" } else { "unreadable" }),
                Some(map) if id.is_some_and(|id| map.find(&id).is_none()) => {
                    note(row, "missingTopic")
                }
                _ => {}
            }
        }
    }
    json!({"files":scanned,"links":links,"total":total,"incomplete":cut||total>MAX_ROWS,"issues":problems})
}
