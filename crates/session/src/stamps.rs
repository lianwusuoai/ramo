//! 主题的创建和修改时间。
//!
//! 文件格式里没有这两个时间，写进去会让「没改动就保存」多出内容，所以不写进文件：
//! 这次打开以后的改动由撤销历史推算，撤销一步时间也跟着退回去；保存时把时间另存在本机
//! （偏好文件旁边的 `topic-times`），下次在这台电脑上打开接着用。换一台电脑、
//! 或者文件是别的软件改的，就只有「不知道」，不拿文件时间充数。

use crate::history::Txn;
use crate::{Session, store};
use mm_format_xmind::sha256_hex;
use mm_layout::conditions::Times;
use mm_model::{Document, Op, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

/// 本机最多替多少个文件记着时间，超过后先丢最久没存过的。
const FILES: usize = 400;
/// 一份记录最大多少字节，再大就不读了。
const LIMIT: u64 = 32 * 1024 * 1024;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

/// 一次改动碰到了哪些主题。
#[derive(Default)]
pub(crate) struct Touched {
    pub at: i64,
    /// 第二项是不是这次新建的。
    topics: Vec<(TopicKey, bool)>,
}

/// 打开文件时本机记着的时间，按主题 ID。
pub(crate) type Known = HashMap<String, (i64, i64)>;

impl Touched {
    /// 提交时算。折叠、展开和单纯调整画布不算改了主题。
    pub fn of(doc: &Document, txn: &Txn) -> Self {
        let mut seen: HashMap<TopicKey, bool> = HashMap::new();
        let mut order = Vec::new();
        let mut removed: HashSet<TopicKey> = HashSet::new();
        let mut moving = false;
        let mut mark = |key: TopicKey, new: bool| {
            if let std::collections::hash_map::Entry::Vacant(slot) = seen.entry(key) {
                slot.insert(new);
                order.push((key, new));
            }
        };
        for op in &txn.forward {
            match op {
                Op::Detach { topic }
                | Op::DetachFloating { topic }
                | Op::DetachCallout { topic }
                | Op::DetachSummary { topic, .. } => {
                    removed.insert(*topic);
                }
                Op::Attach { topic, .. }
                | Op::AttachFloating { topic, .. }
                | Op::AttachCallout { topic, .. }
                | Op::AttachSummary { topic, .. } => {
                    if removed.contains(topic) {
                        mark(*topic, false);
                    } else {
                        doc.walk(*topic).for_each(|key| mark(key, true));
                    }
                }
                Op::InsertParent { new, .. } => mark(*new, true),
                Op::RemoveSheet { .. } => moving = true,
                // 先拿走再放回是调整画布顺序。
                Op::InsertSheet { .. } if moving => {}
                Op::InsertSheet { sheet, .. } => {
                    doc.walk(sheet.root).for_each(|key| mark(key, true));
                }
                Op::SetFolded { .. } => {}
                other => {
                    if let Some(key) = changed(other) {
                        mark(key, false);
                    }
                }
            }
        }
        Self {
            at: now_ms(),
            topics: order,
        }
    }
}

/// 改了哪个主题自己的内容或位置。
fn changed(op: &Op) -> Option<TopicKey> {
    match op {
        Op::SetTitle { topic, .. }
        | Op::SetTopicField { topic, .. }
        | Op::SetStructure { topic, .. }
        | Op::SetBoundaryList { topic, .. }
        | Op::SetBoundaryField { topic, .. }
        | Op::SetSummaryField { topic, .. }
        | Op::SetSummaryRange { topic, .. }
        | Op::Move { topic, .. }
        | Op::Float { topic } => Some(*topic),
        _ => None,
    }
}

fn file_of(prefs: &Path, path: &Path) -> PathBuf {
    let path = crate::canonical_target_key(path);
    let name = sha256_hex(path.as_os_str().as_encoded_bytes());
    prefs.join("topic-times").join(format!("{name}.json"))
}

fn read(file: &Path) -> Option<Known> {
    if std::fs::metadata(file).ok()?.len() > LIMIT {
        return None;
    }
    let value: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let topics = value.get("topics")?.as_object()?;
    Some(
        topics
            .iter()
            .filter_map(|(id, pair)| {
                Some((id.clone(), (pair.get(0)?.as_i64()?, pair.get(1)?.as_i64()?)))
            })
            .collect(),
    )
}

/// 只留最近存过的那些。
fn trim(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    for (_, path) in files.into_iter().skip(FILES) {
        let _ = std::fs::remove_file(path);
    }
}

impl Session {
    /// 每个主题的创建和修改时间。不知道的不列；只知道改过、不知道何时建的，创建时间是 0。
    pub fn topic_times(&self) -> Times {
        let mut times = Times::new();
        let doc = self.doc();
        for sheet in doc.sheets() {
            for key in doc.walk(sheet.root) {
                let known = doc.topic(key).and_then(|t| self.known_times().get(&t.id));
                if let Some(pair) = known {
                    times.insert(key, *pair);
                }
            }
        }
        for entry in &self.history.undo {
            for (key, new) in &entry.txn.touched.topics {
                let at = entry.txn.touched.at;
                let slot = times.entry(*key).or_insert((0, at));
                *slot = (if *new { at } else { slot.0 }, at);
            }
        }
        times.retain(|key, _| doc.sheet_of(*key).is_some());
        times
    }

    /// 打开时本机记着的时间，用到时才读。
    fn known_times(&self) -> &Known {
        self.stamps.get_or_init(|| {
            let (Some(prefs), Some(path)) = (self.prefs_dir(), self.path()) else {
                return Known::new();
            };
            let file = file_of(&prefs, path);
            finish(Some(&file));
            read(&file).unwrap_or_default()
        })
    }

    /// 存盘成功后把时间记在本机。记不下来不影响保存，只是下次不知道这些时间。
    /// 这里只拍一份快照，拼内容和写盘在后台做，大图保存不会因此变慢。
    pub(crate) fn keep_times(&mut self, path: &Path) {
        let Some(prefs) = self.prefs_dir() else {
            return;
        };
        let file = file_of(&prefs, path);
        let now = (self.history.state(), file.clone());
        if self.times_kept.last.as_ref() == Some(&now) {
            return;
        }
        let snapshot = self.times_snapshot();
        if snapshot.rows.is_empty() {
            return;
        }
        // 同一份的上一次先写完，后写的才不会被先写的盖掉。
        finish(Some(&file));
        let target = file.clone();
        let writing = std::thread::Builder::new()
            .name("topic-times".into())
            .spawn(move || snapshot.write(&target));
        if let Ok(writing) = writing {
            pending().push((file, writing));
            self.times_kept.last = Some(now);
        }
    }

    fn times_snapshot(&self) -> Snapshot {
        let doc = self.doc();
        let times = self.topic_times();
        let mut out = Snapshot {
            ids: String::with_capacity(times.len() * 40),
            rows: Vec::with_capacity(times.len()),
        };
        for (key, (made, changed)) in times {
            if let Some(topic) = doc.topic(key) {
                out.ids.push_str(&topic.id);
                out.rows.push((out.ids.len(), made, changed));
            }
        }
        out
    }
}

/// 要写的时间。主题 ID 首尾相接放在一起，`rows` 记每个 ID 到哪里为止。
struct Snapshot {
    ids: String,
    rows: Vec<(usize, i64, i64)>,
}

impl Snapshot {
    fn write(self, file: &Path) {
        let mut from = 0;
        let mut topics = Map::new();
        for (to, made, changed) in self.rows {
            if let Some(id) = self.ids.get(from..to) {
                topics.insert(id.to_owned(), json!([made, changed]));
            }
            from = to;
        }
        let Some(dir) = file.parent() else {
            return;
        };
        let content = json!({"topics": topics}).to_string();
        if std::fs::create_dir_all(dir).is_ok()
            && store::write_atomic(file, content.as_bytes()).is_ok()
        {
            trim(dir);
        }
    }
}

type Writing = (PathBuf, JoinHandle<()>);

/// 还在后台写的。各个标签页共用，换个标签页打开同一份文件也读得到最新的。
fn pending() -> MutexGuard<'static, Vec<Writing>> {
    static PENDING: Mutex<Vec<Writing>> = Mutex::new(Vec::new());
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 等后台写完；`None` 等全部。
fn finish(file: Option<&Path>) {
    let mut list = pending();
    let (wait, rest): (Vec<Writing>, Vec<Writing>) = std::mem::take(&mut *list)
        .into_iter()
        .partition(|(f, _)| file.is_none_or(|want| want == f));
    *list = rest;
    drop(list);
    for (_, writing) in wait {
        // 写的时候出错也不影响文档。
        let _ = writing.join();
    }
}

/// 上次记到哪一步。会话结束时等后台写完，退出程序也就不会丢。
#[derive(Default)]
pub(crate) struct Kept {
    last: Option<(u64, PathBuf)>,
}

impl Drop for Kept {
    fn drop(&mut self) {
        if self.last.is_some() {
            finish(None);
        }
    }
}

/// 程序马上要退出：等本机的时间记录写完。
pub fn finish_writing() {
    finish(None);
}
