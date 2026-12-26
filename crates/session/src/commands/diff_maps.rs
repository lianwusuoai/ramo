//! 两份导图对比，挑着采用对方的改动。
//!
//! 先按主题 ID 配对（同一份文件的两个副本），配不上的再按「同一个上级下面同样的标题」配对，
//! 所以各自重新做的两份也能比。

use super::branch::{connect, transplant};
use super::fields::{Owner, set_field};
use super::tools_ext::migrate_xap_resources;
use super::{Args, removal, text};
use crate::{CommandError, Session};
use mm_model::{Document, Op, Slot, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const LISTED: usize = 500;
/// 这些字段靠下标或坐标记事，跟着结构走，不单独比。
const SKIPPED: &[&str] = &["summaries", "boundaries", "position", "titleUnedited"];

struct Pairs {
    /// 对方的主题 → 这边的。
    here: HashMap<TopicKey, TopicKey>,
    there: HashMap<TopicKey, TopicKey>,
}

fn pair(here: &Document, there: &Document) -> Pairs {
    let mut out = Pairs {
        here: HashMap::new(),
        there: HashMap::new(),
    };
    let put = |theirs: TopicKey, ours: TopicKey, out: &mut Pairs| {
        if out.here.contains_key(&theirs) || out.there.contains_key(&ours) {
            return;
        }
        out.here.insert(theirs, ours);
        out.there.insert(ours, theirs);
    };
    for sheet in there.sheets() {
        for key in there.walk(sheet.root) {
            if let Some(ours) = there.topic(key).and_then(|t| here.find(&t.id)) {
                put(key, ours, &mut out);
            }
        }
    }
    for (a, b) in there.sheets().iter().zip(here.sheets()) {
        put(a.root, b.root, &mut out);
    }
    for sheet in there.sheets() {
        // 先序走，上级配好了才轮到下级。
        for key in there.walk(sheet.root) {
            let Some(ours) = out.here.get(&key).copied() else {
                continue;
            };
            let (Some(a), Some(b)) = (there.topic(key), here.topic(ours)) else {
                continue;
            };
            for &child in a.children() {
                if out.here.contains_key(&child) {
                    continue;
                }
                let title = there.topic(child).map(|t| t.title_str().trim().to_owned());
                let same = b.children().iter().copied().find(|c| {
                    !out.there.contains_key(c)
                        && here.topic(*c).map(|t| t.title_str().trim().to_owned()) == title
                });
                if let Some(same) = same {
                    put(child, same, &mut out);
                }
            }
        }
    }
    out
}

// 每个包内条目只解压并计算一次摘要。即使主题本身是新增项也要核对其附件。
type Resources = std::collections::BTreeMap<String, Option<String>>;
fn resources(source: &Session) -> Resources {
    let mut entries = Resources::new();
    let doc = source.doc();
    for sheet in doc.sheets() {
        for t in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
            let mut stack = t.extra.values().collect::<Vec<_>>();
            while let Some(value) = stack.pop() {
                match value {
                    Value::Object(m) => stack.extend(m.values()),
                    Value::Array(items) => stack.extend(items),
                    Value::String(uri) if uri.starts_with("xap:resources/") => {
                        let path = &uri[4..];
                        entries.entry(path.to_owned()).or_insert_with(|| {
                            source
                                .package()
                                .entry_bytes(path)
                                .ok()
                                .flatten()
                                .map(|data| mm_format_xmind::sha256_hex(&data))
                        });
                    }
                    _ => {}
                }
            }
        }
    }
    entries
}
struct Attachments {
    here: Resources,
    there: Resources,
}

/// 两边的值一样吗。包内附件名字不同、内容相同也算一样。
fn same(a: &Value, b: &Value, files: &Attachments) -> bool {
    let mut stack = vec![(a, b)];
    while let Some((a, b)) = stack.pop() {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                // 样式的 ID 每拷一次都会换，不算改动。
                let keys =
                    |m: &serde_json::Map<String, Value>| m.keys().filter(|k| *k != "id").count();
                if keys(x) != keys(y) {
                    return false;
                }
                for (k, v) in x.iter().filter(|(k, _)| *k != "id") {
                    match y.get(k) {
                        Some(w) => stack.push((v, w)),
                        None => return false,
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                stack.extend(x.iter().zip(y));
            }
            (Value::String(x), Value::String(y)) if x != y || x.starts_with("xap:resources/") => {
                let (Some(p), Some(q)) = (x.strip_prefix("xap:"), y.strip_prefix("xap:")) else {
                    return false;
                };
                let one = files.there.get(p).and_then(Option::as_ref);
                let two = files.here.get(q).and_then(Option::as_ref);
                if one.is_none() || one != two {
                    return false;
                }
            }
            _ if a == b => {}
            _ => return false,
        }
    }
    true
}

fn open(args: &Args) -> Result<Session, CommandError> {
    let path = PathBuf::from(text(args, "path").unwrap_or_default().trim());
    let other = Session::open(&path)?;
    if !other.is_readable() {
        return Err(CommandError::BadArgs(format!("打不开 {}", path.display())));
    }
    Ok(other)
}

/// 指向主题的链接，两边 ID 不同时换成这边的再比。
fn local_href(value: &Value, there: &Document, here: &Document, pairs: &Pairs) -> Value {
    let to = value
        .as_str()
        .and_then(|h| there.find(h.strip_prefix("xmind:#")?))
        .and_then(|k| here.topic(*pairs.here.get(&k)?));
    to.map_or_else(|| value.clone(), |t| json!(format!("xmind:#{}", t.id)))
}

/// `tools.compareMaps`：和另一份导图比，列出不一样的地方。
pub(super) fn compare(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    session.last_comparison = None;
    let other = open(args)?;
    let (report, _) = build_report(session, &other);
    session.last_comparison = report["preview"].as_str().map(str::to_owned);
    Ok(report)
}

// 只比较两边共有且仍在原上级的主题。插入或删除一项不应让后面所有主题报换序。
fn reordered(here: &Document, there: &Document, pairs: &Pairs) -> HashSet<TopicKey> {
    let mut result = HashSet::new();
    for (&remote, &local) in &pairs.here {
        let (Some(a), Some(b)) = (there.topic(remote), here.topic(local)) else {
            continue;
        };
        let left = a.children().iter().copied().filter(|k| {
            pairs
                .here
                .get(k)
                .and_then(|v| here.topic(*v))
                .and_then(|t| t.parent())
                == Some(local)
        });
        let right = b
            .children()
            .iter()
            .filter_map(|k| pairs.there.get(k).copied())
            .filter(|k| there.topic(*k).and_then(|t| t.parent()) == Some(remote));
        for (x, y) in left.zip(right) {
            if x != y {
                result.insert(x);
            }
        }
    }
    result
}

fn build_report(session: &Session, other: &Session) -> (Value, Attachments) {
    let files = Attachments {
        here: resources(session),
        there: resources(other),
    };
    let mut unreadable = Vec::new();
    for (side, entries) in [("here", &files.here), ("there", &files.there)] {
        for (path, hash) in entries {
            if hash.is_none() && unreadable.len() < LISTED {
                unreadable.push(json!({"side":side,"path":path}));
            }
        }
    }
    let (here, there) = (session.doc(), other.doc());
    let pairs = pair(here, there);
    let order = reordered(here, there, &pairs);
    let mut out = Vec::new();
    let mut total = 0;
    let mut note = |row: Value| {
        total += 1;
        if out.len() < LISTED {
            out.push(row);
        }
    };
    let title = |doc: &Document, key: Option<TopicKey>| {
        key.and_then(|k| doc.topic(k))
            .map(|t| t.title_str().to_owned())
    };
    for sheet in there.sheets() {
        for key in there.walk(sheet.root) {
            let Some(a) = there.topic(key) else {
                continue;
            };
            let Some(b) = pairs.here.get(&key).and_then(|k| here.topic(*k)) else {
                // 整支都是新的，只列最上面那个。
                if a.parent().is_none_or(|p| pairs.here.contains_key(&p)) {
                    note(json!({
                        "kind": "onlyThere", "id": a.id, "there": a.title_str(),
                        "under": title(there, a.parent()), "topics": there.walk(key).count(),
                    }));
                }
                continue;
            };
            let mut kinds = Vec::new();
            if a.title_str() != b.title_str() {
                kinds.push("title");
            }
            if a.parent().and_then(|p| pairs.here.get(&p).copied()) != b.parent()
                || a.slot() != b.slot()
            {
                kinds.push("place");
            } else if order.contains(&key) {
                kinds.push("order");
            }
            let empty = Value::Null;
            let names: HashSet<&String> = a.extra.keys().chain(b.extra.keys()).collect();
            let differs = names.into_iter().any(|name| {
                let theirs = a.extra.get(name).unwrap_or(&empty);
                let theirs = if name == "href" {
                    local_href(theirs, there, here, &pairs)
                } else {
                    theirs.clone()
                };
                !SKIPPED.contains(&name.as_str())
                    && !same(&theirs, b.extra.get(name).unwrap_or(&empty), &files)
            });
            if differs || a.structure != b.structure {
                kinds.push("content");
            }
            if !kinds.is_empty() {
                note(json!({
                    "kind": "changed", "id": a.id, "topic": b.id, "changes": kinds,
                    "here": b.title_str(), "there": a.title_str(),
                    "under": title(here, b.parent()), "movedTo": title(there, a.parent()),
                }));
            }
        }
    }
    for sheet in here.sheets() {
        for key in here.walk(sheet.root) {
            let Some(b) = here.topic(key).filter(|_| !pairs.there.contains_key(&key)) else {
                continue;
            };
            if b.parent().is_none_or(|p| pairs.there.contains_key(&p)) {
                note(json!({
                    "kind": "onlyHere", "id": b.id, "topic": b.id, "here": b.title_str(),
                    "under": title(here, b.parent()), "topics": here.walk(key).count(),
                }));
            }
        }
    }
    // 指纹绑定本地版本、源文件内容和具体预览。采用时复用刚核对过的内存副本。
    let mut report = json!({"changes": out, "total": total,"unreadable":unreadable});
    let digest = mm_format_xmind::sha256_hex;
    let stamp = json!([
        session.path(),
        here.revision(),
        digest(session.package().source().unwrap_or_default()),
        other.path(),
        digest(other.package().source().unwrap_or_default()),
        report
    ]);
    report["preview"] = json!(digest(stamp.to_string().as_bytes()));
    (report, files)
}

/// `tools.takeChanges`：采用对方的几处改动。`ids` 是 `tools.compareMaps` 给的。
pub(super) fn take(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let other = open(args)?;
    let wanted: Vec<&str> = args
        .get("ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if wanted.is_empty() {
        return Err(CommandError::BadArgs("请给出要采用哪几处".into()));
    }
    let expected = text(args, "preview").or(session.last_comparison.as_deref());
    let (report, files) = build_report(session, &other);
    if report["unreadable"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
    {
        return Err(CommandError::BadArgs("附件无法核对，已暂停采用".into()));
    }
    if expected != report["preview"].as_str() {
        return Err(CommandError::BadArgs(
            "导图已变化或没有对应预览，请重新对比并选择".into(),
        ));
    }
    let rows = report["changes"]
        .as_array()
        .ok_or(CommandError::Internal("缺少对比结果".into()))?;
    let selected: HashSet<_> = wanted.iter().copied().collect();
    if selected.len() != wanted.len()
        || wanted.len() != args["ids"].as_array().map_or(0, Vec::len)
        || selected
            .iter()
            .any(|id| !rows.iter().any(|r| r["id"] == *id))
    {
        return Err(CommandError::BadArgs("请只选择这次对比列出的改动".into()));
    }
    let mut done = 0;
    for row in rows
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|id| selected.contains(id)))
    {
        let id = row["id"].as_str().ok_or_else(odd_place)?;
        // 每采用一处，配对都可能变，重新配。
        let pairs = pair(session.doc(), other.doc());
        match other.doc().find(id) {
            Some(theirs) => match pairs.here.get(&theirs).copied() {
                Some(ours)
                    if row["kind"] == "changed"
                        && session
                            .doc()
                            .topic(ours)
                            .is_some_and(|t| row["topic"] == t.id) =>
                {
                    update(
                        session,
                        &other,
                        theirs,
                        ours,
                        &pairs,
                        &files,
                        row["changes"]
                            .as_array()
                            .is_some_and(|v| v.iter().any(|c| c == "order")),
                    )?
                }
                Some(_) => return Err(odd_place()),
                None if row["kind"] == "onlyThere" => add(session, &other, theirs, &pairs)?,
                None => return Err(odd_place()),
            },
            None => {
                // 对方没有的，采用对方的意思就是这边也删掉。
                let ours = session
                    .doc()
                    .find(id)
                    .filter(|k| !pairs.there.contains_key(k))
                    .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {id}")))?;
                removal::remove_topic(session, ours)?;
            }
        }
        done += 1;
    }
    Ok(json!({"taken": done}))
}

/// 放在对方那边排它前面、这边也有的主题后面。
fn place(
    session: &Session,
    other: &Session,
    theirs: TopicKey,
    pairs: &Pairs,
) -> Option<(TopicKey, usize)> {
    let there = other.doc();
    let above = there.topic(theirs)?.parent()?;
    let parent = *pairs.here.get(&above)?;
    let siblings = session.doc().topic(parent)?.children();
    let mut index = 0;
    for child in there.topic(above)?.children() {
        if *child == theirs {
            break;
        }
        if let Some(at) = pairs
            .here
            .get(child)
            .and_then(|k| siblings.iter().position(|s| s == k))
        {
            index = at + 1;
        }
    }
    if let Some(me) = pairs.here.get(&theirs)
        && siblings[..index].contains(me)
    {
        index -= 1;
    }
    Some((parent, index))
}

fn odd_place() -> CommandError {
    CommandError::BadArgs("自由主题、概要、标注和整张画布不能单独采用，请打开那份导图拷过来".into())
}

fn add(
    session: &mut Session,
    other: &Session,
    theirs: TopicKey,
    pairs: &Pairs,
) -> Result<(), CommandError> {
    if other.doc().topic(theirs).map(|t| t.slot()) != Some(&Slot::Attached) {
        return Err(odd_place());
    }
    let (parent, index) = place(session, other, theirs, pairs).ok_or_else(odd_place)?;
    let (topic, lines) = transplant(other, theirs, session)?;
    session.apply(Op::Attach {
        topic,
        parent,
        index,
    })?;
    let sheet = session.doc().sheet_of(parent).unwrap_or(0);
    connect(session, sheet, topic, lines)
}

fn update(
    session: &mut Session,
    other: &Session,
    theirs: TopicKey,
    ours: TopicKey,
    pairs: &Pairs,
    files: &Attachments,
    reorder: bool,
) -> Result<(), CommandError> {
    let there = other.doc();
    let a = there
        .topic(theirs)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let b = session
        .doc()
        .topic(ours)
        .cloned()
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if reorder
        || a.parent().and_then(|p| pairs.here.get(&p).copied()) != b.parent()
        || a.slot() != b.slot()
    {
        if a.slot() != &Slot::Attached || b.slot() != &Slot::Attached {
            return Err(odd_place());
        }
        let (parent, index) = place(session, other, theirs, pairs).ok_or_else(|| {
            CommandError::BadArgs(format!(
                "「{}」要挪到的上级这边还没有，先采用那一处",
                b.title_str()
            ))
        })?;
        session.apply(Op::Move {
            topic: ours,
            parent,
            index,
        })?;
    }
    if a.title != b.title {
        session.apply(Op::SetTitle {
            topic: ours,
            title: a.title.clone(),
        })?;
    }
    if a.structure != b.structure {
        session.apply(Op::SetStructure {
            topic: ours,
            structure: a.structure.clone(),
        })?;
    }
    let names: Vec<String> = a.extra.keys().chain(b.extra.keys()).cloned().collect();
    let mut seen = HashSet::new();
    let mut resources = HashMap::new();
    for name in names {
        if SKIPPED.contains(&name.as_str()) || !seen.insert(name.clone()) {
            continue;
        }
        let mut value = a.extra.get(&name).cloned();
        if name == "href" {
            value = value.map(|v| local_href(&v, there, session.doc(), pairs));
        }
        let mine = b.extra.get(&name);
        if let (Some(value), Some(mine)) = (&value, mine)
            && same(value, mine, files)
        {
            continue;
        }
        if let Some(value) = &mut value {
            migrate_xap_resources(session, other, value, &mut resources);
        }
        set_field(session, Owner::Topic(ours), &name, value)?;
    }
    if let Some(target) = session
        .doc()
        .topic(ours)
        .and_then(|t| t.extra.get("href")?.as_str()?.strip_prefix("xmind:#"))
        .map(str::to_owned)
    {
        super::variants::pin(session, &json!(target))?;
    }
    Ok(())
}
