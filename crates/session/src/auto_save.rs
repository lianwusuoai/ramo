//! 自动存回原文件，以及原文件在别处被改之后的查看和重新载入。
//!
//! 自动存回默认关闭：它会直接改写用户的文件，要用户自己打开。写盘走和手动保存相同的
//! [`Session::save_to`]，所以同样先写出、读回、比较，原文件在别处被改过就拒绝覆盖。
use crate::{Args, CommandError, Session};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 磁盘上的原文件和打开时（或上次保存时）相比怎样了。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    Changed,
    Missing,
}

impl DiskState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Changed => "changed",
            Self::Missing => "missing",
        }
    }

    /// 读 `file.diskState` 返回的 `state`。
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Same, Self::Changed, Self::Missing]
            .into_iter()
            .find(|state| state.as_str() == text)
    }
}

/// 一次自动存回的结果。
#[derive(Default, Debug)]
pub struct AutoSaved {
    pub saved: usize,
    /// 没存成的文件和原因。一份存不成不影响别的。
    pub failed: Vec<(PathBuf, CommandError)>,
}

impl Session {
    /// 要不要自动存回原文件，默认不要。
    pub fn auto_save(&self) -> bool {
        self.preference("autoSave").and_then(Value::as_bool) == Some(true)
    }

    /// 还没问过用户要不要自动存回。没绑定偏好文件时记不住回答，就不问。
    pub fn auto_save_unasked(&self) -> bool {
        self.prefs_dir().is_some() && self.preference("autoSave").is_none()
    }

    /// 等着自动存回的内容。只要还在改，这个值就会变，用来判断用户停手没有。
    pub fn auto_save_key(&self) -> Vec<(usize, u64)> {
        self.tabs()
            .enumerate()
            .filter(|(_, t)| t.is_dirty() && t.path().is_some() && t.is_readable())
            .map(|(i, t)| (i, t.doc_state()))
            .collect()
    }

    /// 把有保存位置、有修改的标签页都存回各自的原文件。
    pub fn auto_save_now(&mut self) -> AutoSaved {
        let mut out = AutoSaved::default();
        for (index, _) in self.auto_save_key() {
            let Some(tab) = self.tab_mut(index) else {
                continue;
            };
            let Some(path) = tab.path().map(PathBuf::from) else {
                continue;
            };
            tab.quiet_save = true;
            let result = tab.save_to(&path, true);
            tab.quiet_save = false;
            match result {
                Ok(_) => out.saved += 1,
                Err(e) => out.failed.push((path, e)),
            }
        }
        out
    }

    /// 重新看一眼原文件。没有保存位置时返回 `None`。
    pub fn disk_state(&self) -> Option<DiskState> {
        let path = self.path()?;
        Some(match std::fs::read(path) {
            Ok(bytes) if Some(bytes.as_slice()) == self.package().source() => DiskState::Same,
            Ok(_) => DiskState::Changed,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DiskState::Missing,
            // 一时读不了（网盘掉线、权限变了）不等于被改过。
            Err(_) => DiskState::Same,
        })
    }
}

pub(crate) fn preference(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = args
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| !s.auto_save());
    s.set_preference("autoSave", json!(enabled))?;
    Ok(json!({"enabled": enabled}))
}

pub(crate) fn disk(s: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({
        "path": s.path().map(|p| p.display().to_string()),
        "state": s.disk_state().map(DiskState::as_str),
        "dirty": s.is_dirty(),
    }))
}

pub(crate) fn reload(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let Some(path) = s.path().map(PathBuf::from) else {
        return Err(CommandError::BadArgs(
            "文档还没有保存位置，不能重新载入".into(),
        ));
    };
    if s.is_dirty() && args.get("discardChanges").and_then(Value::as_bool) != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let fresh = match s.encryption_password.clone() {
        Some(password) => Session::open_with_password(&path, &password)?,
        None => Session::open(&path)?,
    };
    s.replace_with(fresh);
    s.remember_recent(&path);
    Ok(json!({"path": path.display().to_string(), "sheets": s.doc().sheets().len()}))
}
