//! `home.quickNote`：把一段话记进快速记录本，不碰正在编辑的导图。
//!
//! 记录本就是一份普通的 `.xmind`，中心主题下面按日期分，一行一个主题。

use super::{Args, text};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

/// 记录本的文件名和中心主题，跟着界面语言。
fn names(session: &Session) -> (&'static str, &'static str) {
    match session.new_names().template_column {
        0 => ("千枝快速记录.xmind", "快速记录"),
        1 => ("千枝快速記錄.xmind", "快速記錄"),
        _ => ("Ramo Quick Notes.xmind", "Quick Notes"),
    }
}

impl Session {
    /// 快速记录本放在哪：偏好里指定的，否则在「文稿」文件夹里。
    pub fn quick_note_file(&self) -> Option<PathBuf> {
        if let Some(path) = self.preference("quickNoteFile").and_then(Value::as_str) {
            return Some(PathBuf::from(path));
        }
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        let home = PathBuf::from(home);
        let documents = home.join("Documents");
        Some(if documents.is_dir() { documents } else { home }.join(names(self).0))
    }
}

pub(super) fn quick_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let lines: Vec<&str> = text(args, "text")
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let path = match text(args, "path") {
        Some(path) => {
            let path = PathBuf::from(path);
            if !path.is_absolute() || path.extension().is_none_or(|e| e != "xmind") {
                return Err(CommandError::BadArgs(
                    "记录本要写成完整路径，以 .xmind 结尾".into(),
                ));
            }
            session.set_preference("quickNoteFile", json!(path.display().to_string()))?;
            path
        }
        None => session
            .quick_note_file()
            .ok_or_else(|| CommandError::BadArgs("找不到存放记录本的文件夹".into()))?,
    };
    if lines.is_empty() {
        return Err(CommandError::BadArgs("快捷输入内容不能为空".into()));
    }
    // 别的窗口可能刚好也在写，被拦下来时重新读一遍再试。
    let title = names(session).1;
    let mut result = write(&path, title, &lines);
    for _ in 0..2 {
        if result.is_ok() || !path.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        result = write(&path, title, &lines);
    }
    result?;
    // 记住第一次用的位置，以后换了界面语言也还是同一本。
    if session.preference("quickNoteFile").is_none() {
        session.set_preference("quickNoteFile", json!(path.display().to_string()))?;
    }
    Ok(json!({"path": path.display().to_string(), "count": lines.len()}))
}

fn write(path: &Path, title: &str, lines: &[&str]) -> Result<(), CommandError> {
    let args = |v: Value| v.as_object().cloned().unwrap_or_default();
    let fresh = !path.exists();
    let mut book = if fresh {
        Session::blank()
    } else {
        Session::open(path)?
    };
    let doc = book.doc();
    let root = doc.sheets()[0].root;
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let day = format!(
        "{}-{:02}-{:02}",
        now.year(),
        u8::from(now.month()),
        now.day()
    );
    let root_topic = doc.topic(root);
    let root_id = root_topic.map(|t| t.id.clone()).unwrap_or_default();
    let today = root_topic
        .into_iter()
        .flat_map(|t| t.children())
        .filter_map(|k| doc.topic(*k))
        .find(|t| t.title_str() == day)
        .map(|t| t.id.clone());
    if fresh {
        book.run(
            "topic.setTitle",
            &args(json!({"topic": root_id, "title": title})),
        )?;
    }
    let today = match today {
        Some(id) => id,
        None => book.run(
            "topic.addChild",
            &args(json!({"parent": root_id, "title": day})),
        )?["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    book.run(
        "tools.quickEntry",
        &args(json!({"text": lines.join("\n"), "parent": today})),
    )?;
    if fresh {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        book.run(
            "file.saveAs",
            &args(json!({"path": path.display().to_string()})),
        )?;
    } else {
        book.run("file.save", &args(json!({})))?;
    }
    Ok(())
}
