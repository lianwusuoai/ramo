//! 看板：把一张画布上的任务按状态、优先级、标签或标记分成几列，拖一下就改。
//!
//! 看板不存任何自己的数据，列是从任务和标签现算的，所以在 Xmind 里打开也是同一份任务。

use super::fields::{Owner, array_field, set_field};
use super::task::{commit_task_content, read_task_content};
use super::{Args, flag, id_of, required_topic, sheet, text, topic, topic_add_child};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

/// 没有优先级、没有标签的那一列。
const NONE: &str = "none";
const GROUPS: &[&str] = &["status", "priority", "label", "marker"];

fn group(session: &Session, args: &Args) -> Result<&'static str, CommandError> {
    let Some(by) = text(args, "by") else {
        return Ok(session.view.kanban.unwrap_or(GROUPS[0]));
    };
    GROUPS
        .iter()
        .copied()
        .find(|g| *g == by)
        .ok_or_else(|| CommandError::BadArgs(format!("by 只能是 {}", GROUPS.join("、"))))
}

fn status_of(task: &Map<String, Value>) -> &'static str {
    let progress = task.get("progress").and_then(Value::as_f64).unwrap_or(0.0);
    match task.get("status").and_then(Value::as_str) {
        Some("cancelled") => "cancelled",
        Some("done") => "done",
        _ if progress >= 1.0 => "done",
        _ if progress > 0.0 => "doing",
        _ => "todo",
    }
}

/// 按进展排先后：没开始、做了多少、做完、取消。
pub(super) fn status_rank(task: &Map<String, Value>) -> f64 {
    match status_of(task) {
        "todo" => 0.0,
        "doing" => task.get("progress").and_then(Value::as_f64).unwrap_or(0.5),
        "done" => 1.0,
        _ => 2.0,
    }
}

fn labels(session: &Session, key: TopicKey) -> Vec<String> {
    session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("labels")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn markers(session: &Session, key: TopicKey) -> Vec<String> {
    let topic = session.doc().topic(key);
    let list = topic.and_then(|t| t.extra.get("markers")?.as_array());
    let ids = list.into_iter().flatten().filter_map(|m| m.get("markerId"));
    ids.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// `kanban.open`：打开或关闭看板，返回各列和卡片。
pub(super) fn open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let by = group(session, args)?;
    let enabled = flag(args, "enabled").unwrap_or(session.view.kanban.is_none());
    session.view.kanban = enabled.then_some(by);
    let mut columns: Vec<(String, Vec<Value>)> = match by {
        "status" => ["todo", "doing", "done", "cancelled"]
            .map(|id| (id.to_owned(), Vec::new()))
            .into(),
        "priority" => ["1", "2", "3", NONE]
            .map(|id| (id.to_owned(), Vec::new()))
            .into(),
        _ => vec![(NONE.to_owned(), Vec::new())],
    };
    let doc = session.doc();
    let root = doc.sheets()[page].root;
    for key in doc.walk(root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        // 写法不认识的任务不显示，也就不会被改到。
        let task = read_task_content(session, key).ok().flatten();
        let own = match by {
            "marker" => markers(session, key),
            _ => labels(session, key),
        };
        if task.is_none() && (!matches!(by, "label" | "marker") || own.is_empty()) {
            continue;
        }
        let task = task.unwrap_or_default();
        let into: Vec<String> = match by {
            "status" => vec![status_of(&task).into()],
            "priority" => vec![
                task.get("priority")
                    .and_then(Value::as_u64)
                    .filter(|p| *p > 0)
                    .map_or(NONE.into(), |p| p.to_string()),
            ],
            _ if own.is_empty() => vec![NONE.into()],
            _ => own,
        };
        let card = json!({
            "topic": topic.id,
            "title": topic.title_str(),
            "parent": topic.parent().and_then(|p| doc.topic(p)).map(|p| p.title_str()),
            "status": status_of(&task),
            "progress": task.get("progress"),
            "priority": task.get("priority"),
            "due": task.get("due").and_then(Value::as_i64).map(|ms| {
                let day = mm_layout::dates::civil_ms(ms).div_euclid(86_400_000);
                let (y, m, d) = mm_export::gantt_civil_from_days(day);
                format!("{y}-{m:02}-{d:02}")
            }),
            // 汇总任务的进度由下级算出来，不能直接拖。
            "summary": task.get("summary").and_then(Value::as_bool) == Some(true),
        });
        for id in into {
            match columns.iter_mut().find(|(c, _)| *c == id) {
                Some((_, cards)) => cards.push(card.clone()),
                None => {
                    // 「没有」那一列一直放最后。
                    let at = columns
                        .iter()
                        .position(|(c, _)| c == NONE || (by == "priority" && *c > id))
                        .unwrap_or(columns.len());
                    columns.insert(at, (id, vec![card.clone()]));
                }
            }
        }
    }
    Ok(json!({
        "enabled": enabled,
        "by": by,
        "columns": columns
            .into_iter()
            .map(|(id, cards)| json!({"id": id, "cards": cards}))
            .collect::<Vec<_>>(),
    }))
}

/// 把主题放进某一列。`from` 是原来的标签，只在按标签或标记分列时用。
fn place(
    session: &mut Session,
    key: TopicKey,
    by: &str,
    column: &str,
    from: Option<&str>,
) -> Result<(), CommandError> {
    if by == "marker" {
        use super::elements::{drop_markers, put_marker};
        if let Some(from) = from {
            drop_markers(session, key, |id| id == from)?;
        } else if column == NONE {
            drop_markers(session, key, |_| true)?;
        }
        if column != NONE {
            put_marker(session, key, column)?;
        }
        return Ok(());
    }
    if by == "label" {
        let mut list = array_field(session, Owner::Topic(key), "labels")?;
        if let Some(from) = from {
            list.retain(|l| l.as_str() != Some(from));
        } else if column == NONE {
            list.clear();
        }
        if column != NONE && !list.iter().any(|l| l.as_str() == Some(column)) {
            list.push(json!(column));
        }
        let value = (!list.is_empty()).then_some(Value::Array(list));
        set_field(session, Owner::Topic(key), "labels", value)?;
        return Ok(());
    }
    let old = read_task_content(session, key)?;
    let mut task = old.clone().unwrap_or_default();
    if by == "priority" {
        match column {
            NONE => {
                task.remove("priority");
            }
            _ => {
                let level: u64 = column
                    .parse()
                    .ok()
                    .filter(|p| (1..=9).contains(p))
                    .ok_or_else(|| CommandError::BadArgs("优先级只能是 1 到 9".into()))?;
                task.insert("priority".into(), json!(level));
            }
        }
        if !task.contains_key("status") {
            task.insert("status".into(), json!("todo"));
        }
    } else {
        if task.get("summary").and_then(Value::as_bool) == Some(true) {
            return Err(CommandError::BadArgs(
                "汇总任务的进度由下级任务算出来，请移动它的下级".into(),
            ));
        }
        let progress = task.get("progress").and_then(Value::as_f64).unwrap_or(0.0);
        let (status, progress) = match column {
            "todo" => ("todo", 0.0),
            // 没有进度时先记一成，表示已经动手。
            "doing" if progress > 0.0 && progress < 1.0 => ("todo", progress),
            "doing" => ("todo", 0.1),
            "done" => ("done", 1.0),
            "cancelled" => ("cancelled", progress),
            _ => {
                return Err(CommandError::BadArgs(
                    "column 只能是 todo、doing、done、cancelled".into(),
                ));
            }
        };
        task.insert("status".into(), json!(status));
        // 普通待办没有进度，不无故加上。
        if column == "doing" || task.contains_key("progress") {
            task.insert("progress".into(), json!(progress));
        }
    }
    commit_task_content(session, key, old.as_ref(), Some(task))?;
    Ok(())
}

/// `kanban.move`：把一张卡片移到另一列。
pub(super) fn shift(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let by = group(session, args)?;
    let column = text(args, "column").unwrap_or_default();
    if column.is_empty() {
        return Err(CommandError::BadArgs("缺少 column".into()));
    }
    place(session, key, by, column, text(args, "from"))?;
    Ok(json!({"topic": id_of(session, key), "column": column}))
}

/// `kanban.add`：在某一列加一张卡片，也就是一个新的任务主题。
pub(super) fn add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let by = group(session, args)?;
    let title = text(args, "title").map(str::trim).unwrap_or_default();
    if title.is_empty() {
        return Err(CommandError::BadArgs("请填任务名称".into()));
    }
    let parent = match topic(session, args, "parent")? {
        Some(parent) => parent,
        None => session.doc().sheets()[page].root,
    };
    let column = text(args, "column").unwrap_or(NONE);
    let made = topic_add_child(
        session,
        &Args::from_iter([
            ("parent".to_owned(), json!(id_of(session, parent))),
            ("title".to_owned(), json!(title)),
        ]),
    )?;
    let key = made["id"]
        .as_str()
        .and_then(|id| session.doc().find(id))
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    commit_task_content(
        session,
        key,
        None,
        Some(Map::from_iter([("status".to_owned(), json!("todo"))])),
    )?;
    if column != NONE {
        place(session, key, by, column, None)?;
    }
    Ok(json!({"id": id_of(session, key), "column": column}))
}
