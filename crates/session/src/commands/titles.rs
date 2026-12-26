//! 标题路径与批量前后缀。命令返回纯数据，系统剪贴板由桌面端按用户操作写入。
use super::fields::{Owner, set_field};
use super::{Args, required_topic, text, topic_edit};
use crate::{CommandError, Session};
use mm_layout::numbers::sync_group;
use mm_model::{ModelError, Op, TopicKey};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn path(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let doc = s.doc();
    let index = doc.sheet_of(key).ok_or(ModelError::NoSuchSheet)?;
    let sheet = &doc.sheets()[index];
    let mut current = Some(key);
    let mut segments = Vec::new();
    let mut titles = Vec::new();
    while let Some(k) = current {
        let t = doc.topic(k).ok_or(ModelError::NoSuchTopic)?;
        segments.push(json!({"id":t.id,"title":t.title_str()}));
        titles.push(t.title_str());
        current = t.parent();
    }
    if let Some(name) = sheet.title.as_deref().filter(|name| !name.is_empty()) {
        titles.push(name);
    }
    titles.reverse();
    segments.reverse();
    Ok(
        json!({"sheetId":sheet.id,"sheet":sheet.title,"sheetIndex":index,
        "segments":segments,"text":titles.join(" › ")}),
    )
}

struct Change {
    key: TopicKey,
    title: String,
    runs: Option<Vec<Value>>,
    placeholder: bool,
}

struct Plan {
    report: Value,
    edits: Vec<Change>,
}

fn plan(s: &Session, args: &Args) -> Result<Plan, CommandError> {
    let prefix = text(args, "prefix").unwrap_or_default();
    let suffix = text(args, "suffix").unwrap_or_default();
    if prefix.is_empty() && suffix.is_empty() {
        return Err(CommandError::BadArgs("请填写前缀或后缀".into()));
    }
    let mut keys = topic_edit::targets(s, args)?;
    if keys.is_empty() {
        return Err(CommandError::BadArgs("请先选择主题".into()));
    }
    let selected = keys.len();
    let doc = s.doc();
    let groups = keys
        .iter()
        .filter_map(|k| sync_group(&doc.topic(*k)?.extra))
        .collect::<HashSet<_>>();
    if !groups.is_empty() {
        let mut seen = keys.iter().copied().collect::<HashSet<_>>();
        // 同步副本也会受影响。按文档顺序补齐，保证预览稳定。
        for page in doc.sheets() {
            for k in doc.walk(page.root) {
                if doc
                    .topic(k)
                    .and_then(|t| sync_group(&t.extra))
                    .is_some_and(|group| groups.contains(group))
                    && seen.insert(k)
                {
                    keys.push(k);
                }
            }
        }
    }
    let mut edits = Vec::new();
    let mut rows = Vec::new();
    let mut total = 0usize;
    for (i, key) in keys.into_iter().enumerate() {
        let t = doc.topic(key).ok_or(ModelError::NoSuchTopic)?;
        let before = t.title_str();
        total = total.saturating_add(prefix.len() + suffix.len() + before.len());
        if total > 4 * 1024 * 1024 {
            return Err(CommandError::BadArgs("标题总量过大，请分批修改".into()));
        }
        let title = format!("{prefix}{before}{suffix}");
        let rich_error = || CommandError::BadArgs("富文本与标题不一致，请先检查该主题".into());
        let runs = match t.extra.get("attributedTitle") {
            None | Some(Value::Null) => None,
            Some(Value::Array(runs)) if runs.is_empty() => None,
            Some(Value::Array(runs)) => {
                let mut rest = before;
                for run in runs {
                    let part = run
                        .get("text")
                        .and_then(Value::as_str)
                        .ok_or_else(rich_error)?;
                    rest = rest.strip_prefix(part).ok_or_else(rich_error)?;
                }
                if !rest.is_empty() {
                    return Err(rich_error());
                }
                let mut next = Vec::with_capacity(runs.len() + 2);
                if !prefix.is_empty() {
                    next.push(json!({"text":prefix}));
                }
                next.extend_from_slice(runs);
                if !suffix.is_empty() {
                    next.push(json!({"text":suffix}));
                }
                Some(next)
            }
            _ => return Err(rich_error()),
        };
        let sheet = doc.sheet_of(key).ok_or(ModelError::NoSuchSheet)?;
        rows.push(json!({"topic":t.id,"before":before,"after":title,"sheetIndex":sheet,
            "sheet":doc.sheets()[sheet].title,"parent":t.parent().and_then(|p|doc.topic(p)).map(|p|&p.id),
            "synced":i>=selected}));
        edits.push(Change {
            key,
            title,
            runs,
            placeholder: t.extra.get("titleUnedited") == Some(&Value::Bool(true)),
        });
    }
    let stamp = json!([s.path(), doc.revision(), prefix, suffix, rows]);
    let preview = mm_format_xmind::sha256_hex(stamp.to_string().as_bytes());
    Ok(Plan {
        report: json!({"preview":preview,"selected":selected,"total":rows.len(),"changes":rows}),
        edits,
    })
}

pub(super) fn preview(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    Ok(plan(s, args)?.report)
}

pub(super) fn apply(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let plan = plan(s, args)?;
    if text(args, "preview") != plan.report["preview"].as_str() {
        return Err(CommandError::BadArgs("标题或选区已变化，请重新预览".into()));
    }
    for edit in plan.edits {
        let owner = Owner::Topic(edit.key);
        s.apply(Op::SetTitle {
            topic: edit.key,
            title: Some(edit.title),
        })?;
        if let Some(runs) = edit.runs {
            set_field(s, owner, "attributedTitle", Some(Value::Array(runs)))?;
        }
        if edit.placeholder {
            set_field(s, owner, "titleUnedited", None)?;
        }
    }
    Ok(json!({"changed":plan.report["total"]}))
}
