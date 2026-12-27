//! 「修复打开」的主要做法：只改坏掉的地方，改完按正常文件重新打开。
//!
//! 这样自由主题、概要、外框和不认识的字段都原样留下。改不好时才由
//! `file_ops::repair_open` 退回到只重建主题树的老办法。

use crate::{CommandError, Session};
use mm_format_xmind::{Access, Generation, pack_entries, read_damaged_json, salvage_zip_entries};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const CONTENT: &str = "content.json";
/// 深树的拆解和写出都会逐层递归，放在大栈线程里做。
const STACK: usize = 256 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Fixer {
    pub(super) names: HashSet<String>,
    pub(super) ids: HashSet<String>,
    fresh: usize,
    pub(super) actions: Vec<String>,
    pub(super) losses: Vec<String>,
}

/// 修好就换上新文档并返回报告；修不好返回 `None`，当前文档不变。
pub(super) fn open_fixed(
    session: &mut Session,
    raw: &[u8],
    path: &str,
) -> Result<Option<Value>, CommandError> {
    let mut fixer = Fixer::default();
    let mut entries = BTreeMap::new();
    match salvage_zip_entries(raw) {
        Ok(found) => {
            entries = found.entries;
            let mut failed = found.failed;
            if let Some(part) = found.partial.get(CONTENT) {
                entries.insert(CONTENT.into(), part.clone());
                failed.retain(|f| !f.starts_with(CONTENT));
            }
            for entry in failed {
                fixer.losses.push(format!("损坏条目无法读取：{entry}"));
            }
        }
        Err(_) if raw.trim_ascii_start().starts_with(b"[") => {
            entries.insert(CONTENT.into(), raw.to_vec());
            fixer
                .actions
                .push("内容没有装在文件包里，已重新打包".into());
        }
        Err(_) => return Ok(None),
    }
    // 只缺目录的包，重新装好就能正常打开。
    let whole = Session::from_bytes(pack_entries(&entries)?)?;
    if whole.package().is_encrypted() {
        return Err(CommandError::BadArgs(
            "文件有密码保护，请用密码打开，不能直接修复".into(),
        ));
    }
    let usable = matches!(whole.access(), Access::Editable)
        || whole.generation() == Generation::LegacyXml && whole.is_readable();
    let fixed = if usable {
        fixer.actions.push("文件包的目录损坏，已重建".into());
        whole
    } else {
        let Some(content) = entries.get(CONTENT) else {
            return Ok(None);
        };
        fixer.names = entries.keys().cloned().collect();
        let Some(bytes) = fixer.run(content)? else {
            return Ok(None);
        };
        entries.insert(CONTENT.into(), bytes);
        let fixed = Session::from_bytes(pack_entries(&entries)?)?;
        if !matches!(fixed.access(), Access::Editable) {
            return Ok(None);
        }
        fixed
    };
    session.replace_with(fixed);
    session.mark_recovered(Path::new(path));
    Ok(Some(json!({
        "path": path,
        "repaired": true,
        "recoveredTopics": session.doc().live_count(),
        "recoveredSheets": session.doc().sheets().len(),
        "recoveredResources": entries.keys().filter(|n| n.starts_with("resources/")).count(),
        "issues": ["文件有损坏，已修好坏掉的地方，其余内容原样保留。原文件没有改动，请另存一份"],
        "repairActions": fixer.actions,
        "losses": fixer.losses,
    })))
}

impl Fixer {
    fn run(&mut self, content: &[u8]) -> Result<Option<Vec<u8>>, CommandError> {
        std::thread::scope(|scope| {
            let work = std::thread::Builder::new().stack_size(STACK);
            let worker = work.spawn_scoped(scope, || self.content(content))?;
            worker
                .join()
                .map_err(|_| CommandError::Internal("修复线程异常退出".into()))
        })
    }

    fn content(&mut self, content: &[u8]) -> Option<Vec<u8>> {
        let (value, upto) = read_damaged_json(content)?;
        if upto < content.len() {
            let percent = upto * 100 / content.len();
            self.losses.push(format!(
                "内容从约 {percent}% 处开始损坏，之后的主题没能找回"
            ));
        }
        let sheets = match value {
            Value::Array(sheets) => sheets,
            Value::Object(one) if one.contains_key("rootTopic") => vec![Value::Object(one)],
            _ => return None,
        };
        let mut kept = Vec::new();
        for (i, sheet) in sheets.into_iter().enumerate() {
            match sheet {
                Value::Object(mut map) if map.get("rootTopic").is_some_and(Value::is_object) => {
                    self.sheet(&mut map);
                    kept.push(Value::Object(map));
                }
                _ => self
                    .losses
                    .push(format!("丢弃缺少 rootTopic 的第 {} 张画布", i + 1)),
            }
        }
        if kept.is_empty() {
            return None;
        }
        for sheet in kept.iter_mut().filter_map(Value::as_object_mut) {
            self.references(sheet);
        }
        serde_json::to_vec(&Value::Array(kept)).ok()
    }

    /// 编号重复或缺失就换一个新的。
    pub(super) fn id(&mut self, map: &mut Map<String, Value>, what: &str) {
        let old = map.get("id").and_then(Value::as_str).unwrap_or_default();
        if !old.is_empty() && self.ids.insert(old.to_owned()) {
            return;
        }
        let old = old.to_owned();
        let new = loop {
            self.fresh += 1;
            let candidate = format!("ramo-repair-{}", self.fresh);
            if self.ids.insert(candidate.clone()) {
                break candidate;
            }
        };
        self.actions.push(match old.is_empty() {
            true => format!("检测到缺失 ID 的{what}，已生成新 ID {new}"),
            false => format!("检测到重复{what} ID {old}，已重新分配唯一 ID {new}"),
        });
        map.insert("id".into(), Value::String(new));
    }
}
