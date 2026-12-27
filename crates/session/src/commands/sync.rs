//! 同步主题：同一个主题放在几处，改一处，别处跟着变。
//!
//! 每一份都是完整的主题，带扩展 `ramo.sync`：`{"group": "<组>"}`，同组的内容一致。原版打开
//! 时就是几个普通主题，内容齐全，只是不再互相跟随（未经原版确认）。
//!
//! 同步的是内容：标题、笔记、标签、标记、链接、图片、任务，以及下级主题的增删和顺序。
//! 样式、折叠、外框、概要各管各的。每条编辑命令做完后由 [`follow`] 在同一个事务里补上
//! 别处的改动，所以一次撤销全部还原。

use super::fields::{Owner, array_field, set_extension, set_field};
use super::{Args, id_of, removal, required_topic, topic};
use crate::{CommandError, Session, Txn};
use mm_layout::numbers::{SYNC, sync_group};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// 跟着同步的字段。扩展单独处理。
const FIELDS: &[&str] = &[
    "attributedTitle",
    "notes",
    "labels",
    "markers",
    "href",
    "image",
];
/// 一条命令最多替别处补多少个主题，防止互相套着的同步越滚越大。
const MAX_COPIES: usize = 20_000;

/// 命令执行中留给 [`follow`] 的话。
#[derive(Default)]
pub(crate) struct Notes {
    /// 特意做成同步副本的新主题，别当成普通拷贝去掉同步。
    keep: Vec<TopicKey>,
    /// 有主题脱开了，看看还有没有落单的。
    recheck: bool,
}

fn group_of(session: &Session, key: TopicKey) -> Option<String> {
    sync_group(&session.doc().topic(key)?.extra).map(str::to_owned)
}

fn join(session: &mut Session, key: TopicKey, group: &str) -> Result<(), CommandError> {
    set_extension(
        session,
        Owner::Topic(key),
        SYNC,
        Some(json!({"group": group})),
    )?;
    Ok(())
}

/// `root` 和它的普通下级都分到组；已经有组的不动。
fn join_all(session: &mut Session, root: TopicKey) -> Result<(), CommandError> {
    for key in super::selection::descendant_keys(session, root)
        .into_iter()
        .chain([root])
    {
        if group_of(session, key).is_none() {
            let group = session.fresh_id();
            join(session, key, &group)?;
        }
    }
    Ok(())
}

fn members(session: &Session) -> HashMap<String, Vec<TopicKey>> {
    let doc = session.doc();
    let mut out: HashMap<String, Vec<TopicKey>> = HashMap::new();
    for sheet in doc.sheets() {
        for key in doc.walk(sheet.root) {
            if let Some(group) = doc.topic(key).and_then(|t| sync_group(&t.extra)) {
                out.entry(group.to_owned()).or_default().push(key);
            }
        }
    }
    out
}

/// `sync.clone`：把一个主题再放一份到 `parent` 下面。
pub(super) fn clone(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let source = match topic(session, args, "topic")? {
        Some(key) => key,
        None => session.copied_topic().ok_or_else(|| {
            CommandError::BadArgs("请先拷贝这份导图里的一个主题，再选要放到哪个主题下面".into())
        })?,
    };
    let parent = required_topic(session, args, "parent")?;
    let doc = session.doc();
    if doc.sheets().iter().any(|s| s.root == source) {
        return Err(CommandError::BadArgs("中心主题不能放多份".into()));
    }
    if doc.topic(parent).is_some_and(|t| t.order_locked) {
        return Err(CommandError::BadArgs(
            "目标主题的子主题里有无法识别的数据，无法粘贴".into(),
        ));
    }
    join_all(session, source)?;
    let copy = session.copy_subtree(source)?;
    let index = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    session.apply(Op::Attach {
        topic: copy,
        parent,
        index,
    })?;
    session.sync.keep.push(copy);
    Ok(json!({"id": id_of(session, copy)}))
}

/// `sync.unlink`：这一份不再跟随别处，内容留着。
pub(super) fn unlink(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if group_of(session, key).is_none() {
        return Err(CommandError::BadArgs("这个主题没有同步的副本".into()));
    }
    // 上级还在同步的话，下级单独脱开会对不上，要从最上面那一份脱开。
    let mut top = key;
    while let Some(parent) = session.doc().topic(top).and_then(|t| t.parent()) {
        if group_of(session, parent).is_none() {
            break;
        }
        top = parent;
    }
    let mut below = super::selection::descendant_keys(session, top);
    below.push(top);
    for key in &below {
        if group_of(session, *key).is_some() {
            set_extension(session, Owner::Topic(*key), SYNC, None)?;
        }
    }
    session.sync.recheck = true;
    Ok(json!({"topic": id_of(session, top), "unlinked": below.len()}))
}

/// `sync.places`：这个主题还放在哪几处。
pub(super) fn places(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let Some(group) = group_of(session, key) else {
        return Ok(json!({"topics": []}));
    };
    let keys = members(session).remove(&group).unwrap_or_default();
    let next = keys
        .iter()
        .position(|k| *k == key)
        .and_then(|at| keys.get((at + 1) % keys.len()));
    Ok(json!({
        "topics": keys.iter().map(|k| id_of(session, *k)).collect::<Vec<_>>(),
        "next": next.map(|k| id_of(session, *k)),
    }))
}

/// 一步操作碰到的主题：内容变了的，或者下级变了的。
fn touched(op: &Op, out: &mut Vec<TopicKey>) {
    match op {
        Op::SetTitle { topic, .. } | Op::SetTopicField { topic, .. } => out.push(*topic),
        Op::Attach { parent, .. } => out.push(*parent),
        Op::Move { parent, .. } => out.push(*parent),
        Op::InsertParent { topic, new } => out.extend([*topic, *new]),
        Op::Rearrange(parts) => {
            for part in parts {
                out.extend(part.members());
            }
        }
        _ => {}
    }
}

/// 命令做完后让同组的其他主题跟上。没有碰到同步主题时只看一遍这次的操作。
pub(crate) fn follow(session: &mut Session) -> Result<(), CommandError> {
    let Some(txn) = session.txn.as_ref() else {
        return Ok(());
    };
    let fresh = new_roots(txn);
    // 越靠前越优先：同一组改了几份时，以最后做的为准；东西移进来的那一份优先于移走的，
    // 不然移进同组的另一份会被当成多余的删掉。
    let mut keys = Vec::new();
    let mut gone = Vec::new();
    for op in txn.forward.iter().rev().chain(txn.backward.iter().rev()) {
        touched(op, &mut keys);
        if let Op::Detach { topic } | Op::DetachFloating { topic } = op {
            gone.push(*topic);
        }
    }
    // 碰到的主题的上级也看一眼：插入父主题、提升子主题改的是上级的下级列表。
    let doc = session.doc();
    let parents: Vec<TopicKey> = keys
        .iter()
        .filter_map(|k| doc.topic(*k)?.parent())
        .collect();
    keys.extend(parents);
    let notes = std::mem::take(&mut session.sync);
    // 普通的拷贝、复制画布得到的是独立的主题，不加入同步。
    for key in fresh {
        if !notes.keep.contains(&key) {
            let copies: Vec<TopicKey> = session
                .doc()
                .walk(key)
                .filter(|k| group_of(session, *k).is_some())
                .collect();
            for copy in copies {
                set_extension(session, Owner::Topic(copy), SYNC, None)?;
            }
        }
    }
    let mut seen = HashSet::new();
    let sources: Vec<(TopicKey, String)> = keys
        .iter()
        .filter(|k| session.doc().is_live(**k))
        .filter_map(|k| Some((*k, group_of(session, *k)?)))
        .filter(|(_, group)| seen.insert(group.clone()))
        .collect();
    let lost = notes.recheck
        || gone.iter().any(|root| {
            !session.doc().is_live(*root)
                && session
                    .doc()
                    .walk(*root)
                    .any(|k| group_of(session, k).is_some())
        });
    if sources.is_empty() && !lost {
        return Ok(());
    }

    let mut groups = members(session);
    for (source, group) in &sources {
        for member in groups.get(group).into_iter().flatten() {
            let mut at = session.doc().topic(*member).and_then(|t| t.parent());
            while let Some(up) = at {
                if group_of(session, up).as_ref() == Some(group) {
                    return Err(CommandError::BadArgs(
                        "同步主题不能放进它自己的下级，会没完没了".into(),
                    ));
                }
                at = session.doc().topic(up).and_then(|t| t.parent());
            }
        }
        for target in groups.get(group).cloned().unwrap_or_default() {
            if target != *source {
                copy_content(session, *source, target)?;
            }
        }
    }
    let mut budget = MAX_COPIES;
    for (source, group) in &sources {
        if !session.doc().is_live(*source) {
            continue;
        }
        let mut changed = false;
        for target in groups.get(group).cloned().unwrap_or_default() {
            if target != *source && session.doc().is_live(target) {
                changed |= copy_children(session, *source, target, &mut budget)?;
            }
        }
        if changed {
            groups = members(session);
        }
    }
    // 只剩一份的不用再同步。
    let alone: Vec<TopicKey> = members(session)
        .into_values()
        .filter(|keys| keys.len() == 1)
        .flatten()
        .collect();
    for key in alone {
        set_extension(session, Owner::Topic(key), SYNC, None)?;
    }
    Ok(())
}

/// 这次新接进文档的主题。原来就在文档里、只是摘下来又接回去的不算。
pub(super) fn new_roots(txn: &Txn) -> Vec<TopicKey> {
    let mut moved = HashSet::new();
    let mut out = Vec::new();
    for op in &txn.forward {
        match op {
            Op::Detach { topic } | Op::DetachFloating { topic } => {
                if !out.contains(topic) {
                    moved.insert(*topic);
                }
            }
            Op::Attach { topic, .. }
            | Op::AttachFloating { topic, .. }
            | Op::AttachCallout { topic, .. }
            | Op::AttachSummary { topic, .. }
                if !moved.contains(topic) =>
            {
                out.push(*topic);
            }
            Op::InsertSheet { sheet, .. } => out.push(sheet.root),
            _ => {}
        }
    }
    out
}

fn copy_content(
    session: &mut Session,
    source: TopicKey,
    target: TopicKey,
) -> Result<(), CommandError> {
    let doc = session.doc();
    let (Some(from), Some(to)) = (doc.topic(source), doc.topic(target)) else {
        return Ok(());
    };
    if from.title != to.title {
        let title = from.title.clone();
        session.apply(Op::SetTitle {
            topic: target,
            title,
        })?;
    }
    for name in FIELDS {
        let value = session
            .doc()
            .topic(source)
            .and_then(|t| t.extra.get(*name))
            .cloned();
        set_field(session, Owner::Topic(target), name, value)?;
    }
    let is_sync = |v: &Value| v.get("provider").and_then(Value::as_str) == Some(SYNC);
    let mut extensions = array_field(session, Owner::Topic(source), "extensions")?;
    let old = array_field(session, Owner::Topic(target), "extensions")?;
    extensions.retain(|v| !is_sync(v));
    let own: Vec<Value> = old.iter().filter(|v| is_sync(v)).cloned().collect();
    let rest: Vec<&Value> = old.iter().filter(|v| !is_sync(v)).collect();
    if !rest.iter().copied().eq(extensions.iter()) {
        extensions.extend(own);
        set_field(
            session,
            Owner::Topic(target),
            "extensions",
            Some(Value::Array(extensions)),
        )?;
    }
    Ok(())
}

fn children(session: &Session, key: TopicKey) -> Vec<TopicKey> {
    session
        .doc()
        .topic(key)
        .map(|t| t.children().to_vec())
        .unwrap_or_default()
}

/// 让 `target` 的下级和 `source` 的一样。返回有没有改动。
fn copy_children(
    session: &mut Session,
    source: TopicKey,
    target: TopicKey,
    budget: &mut usize,
) -> Result<bool, CommandError> {
    let wanted = children(session, source);
    // 新加的下级先分组，两边才对得上。
    for &child in &wanted {
        if group_of(session, child).is_none() {
            join_all(session, child)?;
        }
    }
    let names: Vec<Option<String>> = wanted.iter().map(|k| group_of(session, *k)).collect();
    let mut have: Vec<(TopicKey, Option<String>)> = children(session, target)
        .into_iter()
        .map(|k| (k, group_of(session, k)))
        .collect();
    if have.iter().map(|(_, g)| g).eq(names.iter()) {
        return Ok(false);
    }
    // 先配对，多出来的删掉，再按顺序补上缺的。
    let mut plan: Vec<Option<TopicKey>> = Vec::with_capacity(names.len());
    for name in &names {
        let at = have.iter().position(|(_, g)| g == name);
        plan.push(at.map(|i| have.remove(i).0));
    }
    for (extra, _) in have {
        removal::remove_topic(session, extra)?;
    }
    for (index, (child, kept)) in wanted.iter().zip(plan).enumerate() {
        match kept {
            Some(key) => {
                if children(session, target).get(index) != Some(&key) {
                    session.apply(Op::Move {
                        topic: key,
                        parent: target,
                        index,
                    })?;
                }
            }
            None => {
                let size = session.doc().walk(*child).count();
                *budget = budget.checked_sub(size).ok_or_else(|| {
                    CommandError::BadArgs("要同步的主题太多，这次修改没有执行".into())
                })?;
                let copy = session.copy_subtree(*child)?;
                session.apply(Op::Attach {
                    topic: copy,
                    parent: target,
                    index,
                })?;
            }
        }
    }
    Ok(true)
}
