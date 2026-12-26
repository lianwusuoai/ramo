//! 删除主题或画布前，清掉别处指向它们的引用，不留断链。
//!
//! 清理和删除在同一个事务里，一步撤销全部还原。处理这几种引用：
//! 关系线（端点没了，线一起删）、专区成员、层序数组、主题上的 `xmind:#` 链接。
//! 其余看不懂的引用不动，由模型拒绝删除并说明原因。

use super::Args;
use super::clipboard::extra_strings;
use super::fields::{Owner, field, set_field};
use crate::{CommandError, Session};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::collections::HashSet;

/// 删除时一并清掉的引用数量。
#[derive(Clone, Copy, Default)]
pub(super) struct Released {
    pub relationships: usize,
    pub links: usize,
}

impl Released {
    /// 写进命令结果，没有清掉东西时不添字段。
    pub fn report(self, result: &mut Value) {
        if self.relationships > 0 {
            result["removedRelationships"] = json!(self.relationships);
        }
        if self.links > 0 {
            result["clearedLinks"] = json!(self.links);
        }
    }
}

/// 删除主题连同子树。失去全部覆盖对象的概要、外框也随之删除。
pub(super) fn remove_topic(
    session: &mut Session,
    key: TopicKey,
) -> Result<(usize, Released), CommandError> {
    let mut removal = session.doc().removal_of(key)?;
    let gone: Vec<TopicKey> = removal
        .roots
        .iter()
        .flat_map(|&root| session.doc().walk(root))
        .collect();
    removal.boundaries.extend(boundary_ids(session, &gone));
    let released = release(session, &gone, removal.boundaries, None)?;
    session.apply(Op::Detach { topic: key })?;
    Ok((gone.len(), released))
}

/// 删除一个主题的全部普通下级。引用一次清完，下级之间互相的链接不动。
pub(super) fn remove_children(
    session: &mut Session,
    key: TopicKey,
) -> Result<Released, CommandError> {
    let roots: Vec<TopicKey> = session
        .doc()
        .topic(key)
        .map_or(Vec::new(), |t| t.children().to_vec());
    let mut gone = Vec::new();
    let mut boundaries = Vec::new();
    for &root in &roots {
        gone.extend(session.doc().walk(root));
    }
    // 下级全没了，按范围框住它们的外框也就没了；围住整棵子树的还在。
    let own = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("boundaries")?.as_array());
    boundaries.extend(
        own.into_iter()
            .flatten()
            .filter(|b| b.get("range").and_then(Value::as_str) != Some("master"))
            .filter_map(|b| b.get("id")?.as_str().map(str::to_owned)),
    );
    boundaries.extend(boundary_ids(session, &gone));
    let released = release(session, &gone, boundaries, None)?;
    for topic in roots {
        session.apply(Op::Detach { topic })?;
    }
    Ok(released)
}

/// 删除一条联系。两端的主题不动。
pub(super) fn relationship(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = super::sheet(session, args)?;
    let id = super::text(args, "relationship")
        .ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?;
    let Some(Value::Array(lines)) = field(session, Owner::Sheet(sheet), "relationships") else {
        return Err(CommandError::BadArgs("画布没有联系".into()));
    };
    let is_it = |v: &Value| v.get("id").and_then(Value::as_str) == Some(id);
    let kept: Vec<Value> = lines.iter().filter(|v| !is_it(v)).cloned().collect();
    if kept.len() == lines.len() {
        return Err(CommandError::BadArgs(format!("找不到联系 {id}")));
    }
    session.apply(Op::SetRelationshipList {
        sheet,
        value: Some(Value::Array(kept)),
    })?;
    Ok(json!({ "deleted": id }))
}

/// 删除一个外框。框住的主题不动；连在外框上的联系没了端点，一起删掉。
pub(super) fn boundary(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = super::required_topic(session, args, "topic")?;
    let id =
        super::text(args, "boundary").ok_or_else(|| CommandError::BadArgs("缺少外框 ID".into()))?;
    let Some(Value::Array(items)) = field(session, Owner::Topic(owner), "boundaries") else {
        return Err(CommandError::BadArgs("这个主题没有外框".into()));
    };
    let is_it = |v: &Value| v.get("id").and_then(Value::as_str) == Some(id);
    let kept: Vec<Value> = items.iter().filter(|v| !is_it(v)).cloned().collect();
    if kept.len() == items.len() {
        return Err(CommandError::BadArgs(format!("找不到外框 {id}")));
    }
    let released = release(session, &[], vec![id.to_owned()], None)?;
    session.apply(Op::SetBoundaryList {
        topic: owner,
        value: (!kept.is_empty()).then_some(Value::Array(kept)),
    })?;
    let mut result = json!({ "deleted": id });
    released.report(&mut result);
    Ok(result)
}

/// 只删这一个主题，子主题上移到它的位置。
pub(super) fn dissolve_topic(
    session: &mut Session,
    key: TopicKey,
) -> Result<Released, CommandError> {
    if session
        .doc()
        .topic(key)
        .is_none_or(|t| t.children().is_empty())
    {
        return remove_topic(session, key).map(|(_, released)| released);
    }
    let gone = session.doc().dissolved_with(key);
    // 围住子主题的外框会跟着上移，只有围住整棵子树的 `master` 外框消失。
    let master = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("boundaries")?.as_array())
        .into_iter()
        .flatten()
        .filter(|b| b.get("range").and_then(Value::as_str) == Some("master"))
        .filter_map(|b| b.get("id")?.as_str().map(str::to_owned))
        .collect();
    let released = release(session, &gone, master, None)?;
    session.apply(Op::Dissolve { topic: key })?;
    Ok(released)
}

/// 这些主题自己带着的外框。关系线也可以连在外框上。
fn boundary_ids(session: &Session, keys: &[TopicKey]) -> Vec<String> {
    keys.iter()
        .filter_map(|&k| session.doc().topic(k)?.extra.get("boundaries")?.as_array())
        .flatten()
        .filter_map(|b| b.get("id")?.as_str().map(str::to_owned))
        .collect()
}

pub(super) fn remove_sheet(session: &mut Session, index: usize) -> Result<Released, CommandError> {
    let root = session
        .doc()
        .sheets()
        .get(index)
        .ok_or(mm_model::ModelError::NoSuchSheet)?
        .root;
    // 最后一张画布不能删，别先动引用。
    if session.doc().sheets().len() <= 1 {
        return Err(mm_model::ModelError::LastSheet.into());
    }
    let gone: Vec<TopicKey> = session.doc().walk(root).collect();
    let released = release(session, &gone, boundary_ids(session, &gone), Some(index))?;
    session.apply(Op::RemoveSheet { index })?;
    Ok(released)
}

fn target(text: &str) -> &str {
    text.strip_prefix("xmind:#").unwrap_or(text)
}

fn release(
    session: &mut Session,
    gone: &[TopicKey],
    boundaries: Vec<String>,
    gone_sheet: Option<usize>,
) -> Result<Released, CommandError> {
    let keys: HashSet<TopicKey> = gone.iter().copied().collect();
    let mut ids: HashSet<String> = boundaries.into_iter().collect();
    for topic in gone.iter().filter_map(|&k| session.doc().topic(k)) {
        ids.insert(topic.id.clone());
    }
    let hit = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .is_some_and(|s| ids.contains(target(s)))
    };

    let mut released = Released::default();
    for sheet in (0..session.doc().sheets().len()).filter(|&i| Some(i) != gone_sheet) {
        let owner = Owner::Sheet(sheet);
        if let Some(Value::Array(lines)) = field(session, owner, "relationships") {
            let kept: Vec<Value> = lines
                .iter()
                .filter(|r| !hit(r.get("end1Id")) && !hit(r.get("end2Id")))
                .cloned()
                .collect();
            let dropped = lines.len() - kept.len();
            if dropped > 0 {
                released.relationships += dropped;
                session.apply(Op::SetRelationshipList {
                    sheet,
                    value: Some(Value::Array(kept)),
                })?;
            }
        }
        if let Some(Value::Array(order)) = field(session, owner, "arrangeableLayerOrder") {
            let kept = order.iter().filter(|v| !hit(Some(v))).cloned().collect();
            set_field(
                session,
                owner,
                "arrangeableLayerOrder",
                Some(Value::Array(kept)),
            )?;
        }
        if let Some(Value::Array(zones)) = field(session, owner, "zones") {
            let mut zones = zones.clone();
            for items in zones
                .iter_mut()
                .filter_map(|z| z.get_mut("items")?.as_array_mut())
            {
                items.retain(|v| !hit(Some(v)));
            }
            set_field(session, owner, "zones", Some(Value::Array(zones)))?;
        }
    }

    let linked: Vec<TopicKey> = all_topics(session)
        .filter(|k| !keys.contains(k))
        .filter(|&k| {
            let href = session.doc().topic(k).and_then(|t| t.extra.get("href"));
            href.and_then(Value::as_str)
                .is_some_and(|s| s.starts_with("xmind:#") && ids.contains(target(s)))
        })
        .collect();
    released.links = linked.len();
    for key in linked {
        set_field(session, Owner::Topic(key), "href", None)?;
    }

    // 还剩看不懂的引用时保留标记，让模型拒绝删除。
    let doc = session.doc();
    let pinned: Vec<TopicKey> = gone
        .iter()
        .copied()
        .filter(|&k| doc.topic(k).is_some_and(|t| t.pinned))
        .collect();
    if pinned.is_empty() {
        return Ok(released);
    }
    let mut still: HashSet<&str> = HashSet::new();
    let sheets = doc.sheets().iter().enumerate();
    for (_, sheet) in sheets.filter(|(i, _)| Some(*i) != gone_sheet) {
        still.extend(
            extra_strings(&sheet.extra)
                .map(target)
                .filter(|s| ids.contains(*s)),
        );
    }
    for topic in all_topics(session)
        .filter(|k| !keys.contains(k))
        .filter_map(|k| doc.topic(k))
    {
        // 父主题记着自己的概要，随删除一起清掉，不算外部引用。
        let own = topic
            .extra
            .iter()
            .filter(|(k, _)| *k != "summaries" && *k != "boundaries");
        for (_, value) in own {
            still.extend(
                value_strings(value)
                    .map(target)
                    .filter(|s| ids.contains(*s)),
            );
        }
    }
    let clear: Vec<TopicKey> = pinned
        .into_iter()
        .filter(|&k| doc.topic(k).is_some_and(|t| !still.contains(t.id.as_str())))
        .collect();
    for topic in clear {
        session.apply(Op::SetPinned {
            topic,
            pinned: false,
        })?;
    }
    Ok(released)
}

fn all_topics(session: &Session) -> impl Iterator<Item = TopicKey> + '_ {
    let doc = session.doc();
    doc.sheets().iter().flat_map(|s| doc.walk(s.root))
}

fn value_strings(value: &Value) -> impl Iterator<Item = &str> {
    super::clipboard::strings_from(vec![value])
}
