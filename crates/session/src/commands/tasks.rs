//! 所有导图里的待办和任务汇到一处，以及在日历上改日期。

use super::task::{commit_task_content, read_task_content};
use super::{Args, flag, id_of, required_topic, text};
use crate::library::{self, Library, Todo};
use crate::map_link::same_file;
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::PathBuf;

const DAY_MS: i64 = 86_400_000;

/// 天数写成 `2026-12-23`。
pub fn day_text(day: i64) -> String {
    let (y, m, d) = mm_export::gantt_civil_from_days(day);
    format!("{y}-{m:02}-{d:02}")
}

/// `2026-12-23` 是 1970 年起第几天。
pub fn parse_day(text: &str) -> Option<i64> {
    let mut parts = text.trim().split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // 公历换算（从三月算起，闰日落在年末）。
    let (yy, mm) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let day = 365 * yy + yy / 4 - yy / 100 + yy / 400 + (153 * mm + 2) / 5 + d - 1 - 719_468;
    (day_text(day) == format!("{y}-{m:02}-{d:02}")).then_some(day)
}

/// `home.tasks`：所有导图里还没做完的待办和任务，按日期排。
pub(super) fn all(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let (mut files, incomplete) = library::collect(&files, &folders);
    let own = session.path().map(PathBuf::from);
    files.retain(|f| own.as_ref().is_none_or(|own| !same_file(own, f)));
    let done = flag(args, "done") == Some(true);
    let mut found = Library::default().tasks(&files, done, &|| false);
    let mut todos = session.tasks_here(done);
    todos.append(&mut found.todos);
    library::sort_todos(&mut todos);
    let today = mm_layout::dates::today() as i64;
    let list: Vec<Value> = todos
        .iter()
        .map(|t| {
            json!({
                "path": (!t.path.as_os_str().is_empty()).then(|| t.path.display().to_string()),
                "sheet": t.sheet, "topic": t.topic, "title": t.title, "under": t.under,
                "due": t.due.map(day_text), "daysLeft": t.due.map(|d| d - today),
                "priority": t.priority, "done": t.done,
            })
        })
        .collect();
    Ok(json!({
        "today": day_text(today), "tasks": list, "files": found.files + 1,
        "unreadable": found.unreadable.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "incomplete": incomplete,
    }))
}

impl Session {
    /// 打开着的这份导图里的待办，没保存的改动也算。文件路径是空的。
    pub fn tasks_here(&self, done: bool) -> Vec<Todo> {
        library::todos(self.doc(), done)
    }
}

/// `task.setDue`：改截止日期。有开始日期的，整段一起挪，时长不变。
pub(super) fn set_due(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let day = text(args, "date")
        .and_then(parse_day)
        .ok_or_else(|| CommandError::BadArgs("日期要写成 2026-12-23 这样".into()))?;
    let old = read_task_content(session, key)?
        .ok_or_else(|| CommandError::BadArgs("主题上没有待办或任务".into()))?;
    if old.get("summary") == Some(&json!(true)) {
        return Err(CommandError::BadArgs(
            "汇总任务的日期由下级算出来，改下级就行".into(),
        ));
    }
    let mut next = old.clone();
    let due = old.get("due").and_then(Value::as_i64);
    match due {
        Some(due) => {
            let shift = (day - mm_layout::dates::civil_ms(due).div_euclid(DAY_MS)) * DAY_MS;
            for name in ["start", "due"] {
                if let Some(at) = old.get(name).and_then(Value::as_i64) {
                    let moved = u64::try_from(at + shift)
                        .map_err(|_| CommandError::BadArgs("日期超出范围".into()))
                        .and_then(super::task::within_calendar)?;
                    next.insert(name.into(), json!(moved));
                }
            }
        }
        None => {
            next.insert("due".into(), json!(day * DAY_MS));
        }
    }
    let changed = commit_task_content(session, key, Some(&old), Some(next))?;
    Ok(json!({"topic": id_of(session, key), "due": day_text(day), "changed": changed}))
}
