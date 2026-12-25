//! `variant.*`：平行方案。存法见 `mm_style::variants`。
//!
//! 换方案就是把现在的下级收成一段文字，再把另一版放回来。收的时候连同指着这些主题的
//! 关系线、链接、专区成员一起记下，放回来时接上；主题 ID 不变，别处的链接还认得。

use super::branch::{build, flatten};
use super::fields::{Owner, extension, field, set_extension, set_field};
use super::{Args, flag, id_of, removal, required_topic, text};
use crate::{CommandError, Session};
use mm_layout::numbers::{self, sync_group};
use mm_layout::variants::VARIANTS;
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

const MAX_VARIANTS: usize = 12;
const MAX_NAME: usize = 30;
/// 一个方案最多多少主题。
const MAX_TOPICS: usize = 5000;
/// 对比时每个方案最多列多少行。
const LISTED: usize = 200;

pub(super) fn ruined() -> CommandError {
    CommandError::BadArgs("这个主题上的方案数据看不懂，为免损坏不修改它".into())
}

/// 主题上的方案数据，不认识的字段原样留着。
struct Shelf {
    rest: Map<String, Value>,
    active: String,
    list: Vec<Map<String, Value>>,
}

impl Shelf {
    fn read(session: &Session, key: TopicKey) -> Result<Option<Shelf>, CommandError> {
        let Some((_, content)) = extension(session, Owner::Topic(key), VARIANTS)? else {
            return Ok(None);
        };
        let Value::Object(mut rest) = content else {
            return Err(ruined());
        };
        let active = match rest.shift_remove("active") {
            Some(Value::String(id)) => id,
            _ => return Err(ruined()),
        };
        let Some(Value::Array(items)) = rest.shift_remove("list") else {
            return Err(ruined());
        };
        let list: Vec<Map<String, Value>> = items
            .into_iter()
            .map(|item| match item {
                Value::Object(map) if map.get("id").is_some_and(Value::is_string) => Ok(map),
                _ => Err(ruined()),
            })
            .collect::<Result<_, _>>()?;
        if !list.iter().any(|v| id(v) == active) {
            return Err(ruined());
        }
        Ok(Some(Shelf { rest, active, list }))
    }

    fn need(session: &Session, key: TopicKey) -> Result<Shelf, CommandError> {
        Shelf::read(session, key)?
            .ok_or_else(|| CommandError::BadArgs("这个主题还没有别的方案".into()))
    }

    fn write(self, session: &mut Session, key: TopicKey) -> Result<(), CommandError> {
        let mut content = self.rest;
        content.insert("active".into(), json!(self.active));
        content.insert("list".into(), json!(self.list));
        set_extension(
            session,
            Owner::Topic(key),
            VARIANTS,
            Some(Value::Object(content)),
        )?;
        Ok(())
    }

    /// 按名字或 ID 找。
    fn at(&self, wanted: &str) -> Result<usize, CommandError> {
        self.list
            .iter()
            .position(|v| name(v) == wanted)
            .or_else(|| self.list.iter().position(|v| id(v) == wanted))
            .ok_or_else(|| CommandError::BadArgs(format!("没有叫「{wanted}」的方案")))
    }

    fn active(&self) -> usize {
        self.list
            .iter()
            .position(|v| id(v) == self.active)
            .unwrap_or(0)
    }

    fn check_name(&self, new: &str, except: Option<usize>) -> Result<(), CommandError> {
        if new.is_empty() || new.chars().count() > MAX_NAME || new.chars().any(char::is_control) {
            return Err(CommandError::BadArgs(format!(
                "方案的名字要有 1 到 {MAX_NAME} 个字，不能换行"
            )));
        }
        let taken = self
            .list
            .iter()
            .enumerate()
            .any(|(i, v)| Some(i) != except && name(v) == new);
        if taken {
            return Err(CommandError::BadArgs(format!("已经有叫「{new}」的方案了")));
        }
        Ok(())
    }

    /// 没用过的 A、B、C……
    fn free_name(&self) -> String {
        ('A'..='Z')
            .map(String::from)
            .find(|n| self.list.iter().all(|v| name(v) != n))
            .unwrap_or_else(|| format!("{}", self.list.len() + 1))
    }

    fn free_id(&self) -> String {
        (1..)
            .map(|n| format!("v{n}"))
            .find(|n| self.list.iter().all(|v| id(v) != n))
            .unwrap_or_default()
    }
}

fn id(variant: &Map<String, Value>) -> &str {
    variant.get("id").and_then(Value::as_str).unwrap_or("")
}

fn name(variant: &Map<String, Value>) -> &str {
    variant.get("name").and_then(Value::as_str).unwrap_or("")
}

/// 收起来的方案里的内容。
fn unpack(variant: &Map<String, Value>) -> Result<Value, CommandError> {
    variant
        .get("data")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str(text).ok())
        .filter(|data: &Value| data["children"].is_array())
        .ok_or_else(ruined)
}

/// 收起来的几棵子树变回主题，换过的 ID 记进 `renamed`。
///
/// 同一次打开期间收起来的，直接用原来那棵，ID 不变；ID 已经被别的主题占了的才换新的。
/// `copy` 表示另做一份，全部用新 ID。
fn unfold(
    session: &mut Session,
    trees: &[Value],
    copy: bool,
    renamed: &mut HashMap<String, String>,
) -> Result<Vec<TopicKey>, CommandError> {
    let mut found: Vec<(&[Value], Option<TopicKey>)> = Vec::with_capacity(trees.len());
    let mut fresh: HashSet<String> = HashSet::new();
    for tree in trees {
        let flat = tree.as_array().map(Vec::as_slice).ok_or_else(ruined)?;
        let root = flat
            .first()
            .and_then(|t| t["id"].as_str())
            .ok_or_else(ruined)?;
        let old = session
            .doc()
            .find_detached(root)
            .filter(|&k| !copy && flatten(session, k).is_ok_and(|now| now == flat));
        if old.is_none() {
            for item in flat {
                let id = item["id"].as_str().ok_or_else(ruined)?;
                if copy || session.doc().knows_id(id) {
                    let new = std::iter::repeat_with(|| session.fresh_id())
                        .find(|new| !fresh.contains(new))
                        .ok_or_else(ruined)?;
                    fresh.insert(new.clone());
                    renamed.insert(id.to_owned(), new);
                }
            }
        }
        found.push((flat, old));
    }
    let mut roots = Vec::with_capacity(found.len());
    for (flat, old) in found {
        roots.push(match old {
            Some(key) => key,
            None => build(session, flat, renamed)?,
        });
    }
    Ok(roots)
}

fn children(session: &Session, key: TopicKey) -> Vec<TopicKey> {
    session
        .doc()
        .topic(key)
        .map_or(Vec::new(), |t| t.children().to_vec())
}

fn is_master(boundary: &Value) -> bool {
    boundary["range"] == "master"
}

fn boundaries(session: &Session, key: TopicKey) -> Vec<Value> {
    field(session, Owner::Topic(key), "boundaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// 能不能在这个主题下面换方案。
fn check(session: &Session, key: TopicKey) -> Result<(), CommandError> {
    let topic = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if topic.order_locked {
        return Err(CommandError::BadArgs(
            "这个主题下面有看不懂的数据，不能做平行方案".into(),
        ));
    }
    if sync_group(&topic.extra).is_some() {
        return Err(CommandError::BadArgs(
            "同步主题的下级要几处一样，不能做平行方案；先取消同步".into(),
        ));
    }
    if topic
        .extra
        .get("summaries")
        .and_then(Value::as_array)
        .is_some_and(|s| !s.is_empty())
    {
        return Err(CommandError::BadArgs(
            "这个主题的下级上有概要，先去掉概要再做平行方案".into(),
        ));
    }
    Ok(())
}

/// 把现在的下级收成文字，并从导图里拿掉。
fn pack(session: &mut Session, key: TopicKey) -> Result<String, CommandError> {
    let roots = children(session, key);
    let mut ids: HashSet<String> = HashSet::new();
    let mut total = 0;
    let mut flat = Vec::with_capacity(roots.len());
    for &root in &roots {
        let tree = flatten(session, root)?;
        total += tree.len();
        for item in &tree {
            ids.extend(item["id"].as_str().map(str::to_owned));
            for boundary in item["extra"]["boundaries"].as_array().into_iter().flatten() {
                ids.extend(boundary["id"].as_str().map(str::to_owned));
            }
        }
        flat.push(tree);
    }
    if total > MAX_TOPICS {
        return Err(CommandError::BadArgs(format!(
            "一个方案最多 {MAX_TOPICS} 个主题"
        )));
    }
    let ranged: Vec<Value> = boundaries(session, key)
        .into_iter()
        .filter(|b| !is_master(b))
        .collect();
    ids.extend(
        ranged
            .iter()
            .filter_map(|b| b["id"].as_str().map(str::to_owned)),
    );
    let hit = |v: &Value| v.as_str().is_some_and(|s| ids.contains(s));

    let mut relationships = Vec::new();
    let mut zones = Vec::new();
    let mut links = Vec::new();
    let doc = session.doc();
    for sheet in doc.sheets() {
        for line in sheet
            .extra
            .get("relationships")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| hit(&r["end1Id"]) || hit(&r["end2Id"]))
        {
            relationships.push(json!({"sheet": sheet.id, "line": line}));
        }
        for zone in sheet
            .extra
            .get("zones")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for item in zone["items"].as_array().into_iter().flatten() {
                if hit(item) {
                    zones.push(json!({"sheet": sheet.id, "zone": zone["id"], "item": item}));
                }
            }
        }
        for topic in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
            if !ids.contains(&topic.id)
                && let Some(href) = topic.extra.get("href").and_then(Value::as_str)
                && href
                    .strip_prefix("xmind:#")
                    .is_some_and(|i| ids.contains(i))
            {
                links.push(json!({"topic": topic.id, "href": href}));
            }
        }
    }
    let data = json!({
        "children": flat, "boundaries": ranged, "relationships": relationships,
        "zones": zones, "links": links,
    });
    removal::remove_children(session, key)?;
    Ok(data.to_string())
}

fn renamed_id(renamed: &HashMap<String, String>, value: &Value) -> Value {
    value
        .as_str()
        .and_then(|old| renamed.get(old))
        .map_or_else(|| value.clone(), |new| json!(new))
}

/// 把收起来的内容放回导图。另一头已经不在的关系线和链接就不接了。
fn unpack_into(
    session: &mut Session,
    key: TopicKey,
    data: &Value,
    copy: bool,
) -> Result<(), CommandError> {
    let mut renamed = HashMap::new();
    let trees = data["children"].as_array().ok_or_else(ruined)?;
    for (index, topic) in unfold(session, trees, copy, &mut renamed)?
        .into_iter()
        .enumerate()
    {
        session.apply(Op::Attach {
            topic,
            parent: key,
            index,
        })?;
    }
    let mut edges: HashSet<String> = HashSet::new();
    for sheet in session.doc().sheets() {
        for topic in session
            .doc()
            .walk(sheet.root)
            .filter_map(|k| session.doc().topic(k))
        {
            let own = topic.extra.get("boundaries").and_then(Value::as_array);
            for b in own.into_iter().flatten() {
                edges.extend(b["id"].as_str().map(str::to_owned));
            }
        }
    }
    let mut ranged = data["boundaries"].as_array().cloned().unwrap_or_default();
    if !ranged.is_empty() {
        for boundary in &mut ranged {
            let Some(old) = boundary["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let id = if copy || edges.contains(&old) {
                let new = session.fresh_id();
                boundary["id"] = json!(new);
                renamed.insert(old, new.clone());
                new
            } else {
                old
            };
            edges.insert(id);
        }
        let mut all = boundaries(session, key);
        all.extend(ranged);
        session.apply(Op::SetBoundaryList {
            topic: key,
            value: Some(Value::Array(all)),
        })?;
    }
    let sheet_at = |session: &Session, id: &Value| {
        session
            .doc()
            .sheets()
            .iter()
            .position(|s| Some(s.id.as_str()) == id.as_str())
    };
    for entry in data["relationships"].as_array().into_iter().flatten() {
        let Some(sheet) = sheet_at(session, &entry["sheet"]) else {
            continue;
        };
        let mut line = entry["line"].clone();
        let mut present = true;
        for end in ["end1Id", "end2Id"] {
            let id = renamed_id(&renamed, &line[end]);
            present &= id
                .as_str()
                .is_some_and(|i| edges.contains(i) || session.doc().find(i).is_some());
            line[end] = id;
        }
        if !present {
            continue;
        }
        let mut lines = field(session, Owner::Sheet(sheet), "relationships")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if copy || lines.iter().any(|l| l["id"] == line["id"]) {
            line["id"] = json!(session.fresh_id());
        }
        pin(session, &line["end1Id"])?;
        pin(session, &line["end2Id"])?;
        lines.push(line);
        session.apply(Op::SetRelationshipList {
            sheet,
            value: Some(Value::Array(lines)),
        })?;
    }
    for entry in data["zones"].as_array().into_iter().flatten() {
        let Some(sheet) = sheet_at(session, &entry["sheet"]) else {
            continue;
        };
        let owner = Owner::Sheet(sheet);
        let Some(Value::Array(mut zones)) = field(session, owner, "zones").cloned() else {
            continue;
        };
        let item = renamed_id(&renamed, &entry["item"]);
        for zone in zones.iter_mut().filter(|z| z["id"] == entry["zone"]) {
            if let Some(items) = zone.get_mut("items").and_then(Value::as_array_mut) {
                items.push(item.clone());
            }
        }
        pin(session, &item)?;
        set_field(session, owner, "zones", Some(Value::Array(zones)))?;
    }
    for entry in data["links"].as_array().into_iter().flatten() {
        let (Some(from), Some(old)) = (
            entry["topic"].as_str().and_then(|t| session.doc().find(t)),
            entry["href"]
                .as_str()
                .and_then(|h| h.strip_prefix("xmind:#")),
        ) else {
            continue;
        };
        // 收起来这段时间换了别的链接，就听新的。
        if field(session, Owner::Topic(from), "href").is_some() {
            continue;
        }
        let to = renamed.get(old).map_or(old, String::as_str).to_owned();
        set_field(
            session,
            Owner::Topic(from),
            "href",
            Some(json!(format!("xmind:#{to}"))),
        )?;
        pin(session, &json!(to))?;
    }
    // 放回来的主题里也有指向别处的链接。
    let targets: Vec<String> = children(session, key)
        .into_iter()
        .flat_map(|root| session.doc().walk(root))
        .filter_map(|k| session.doc().topic(k)?.extra.get("href")?.as_str())
        .filter_map(|h| h.strip_prefix("xmind:#").map(str::to_owned))
        .collect();
    for target in targets {
        pin(session, &json!(target))?;
    }
    Ok(())
}

pub(super) fn pin(session: &mut Session, id: &Value) -> Result<(), CommandError> {
    let found = id.as_str().and_then(|i| session.doc().find(i));
    if let Some(topic) = found.filter(|k| session.doc().topic(*k).is_some_and(|t| !t.pinned)) {
        session.apply(Op::SetPinned {
            topic,
            pinned: true,
        })?;
    }
    Ok(())
}

/// 这些主题里有几个同步主题：收起来再放回来，它们会变成独立的。
fn synced(session: &Session, key: TopicKey) -> usize {
    children(session, key)
        .into_iter()
        .flat_map(|k| session.doc().walk(k))
        .filter(|k| {
            session
                .doc()
                .topic(*k)
                .is_some_and(|t| sync_group(&t.extra).is_some())
        })
        .count()
}

fn outcome(session: &Session, key: TopicKey, shelf_name: &str, unsynced: usize) -> Value {
    let mut out = json!({"topic": id_of(session, key), "active": shelf_name});
    if unsynced > 0 {
        // 说清楚代价：收起来的那一版里，同步主题不再跟着别处变。
        out["unsyncedTopics"] = json!(unsynced);
    }
    out
}

/// `variant.add`：现在的内容留作一个方案，再开一个新的。
pub(super) fn add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    check(session, key)?;
    let blank = flag(args, "empty") == Some(true);
    let mut shelf = Shelf::read(session, key)?.unwrap_or_else(|| Shelf {
        rest: Map::new(),
        active: "v1".into(),
        list: vec![Map::from_iter([
            ("id".to_owned(), json!("v1")),
            ("name".to_owned(), json!("A")),
        ])],
    });
    if children(session, key).is_empty() && shelf.list.len() == 1 {
        return Err(CommandError::BadArgs(
            "这个主题下面还没有内容，先写第一个方案".into(),
        ));
    }
    if shelf.list.len() >= MAX_VARIANTS {
        return Err(CommandError::BadArgs(format!(
            "一个主题最多 {MAX_VARIANTS} 个方案"
        )));
    }
    let new_name = match text(args, "name").map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => shelf.free_name(),
    };
    shelf.check_name(&new_name, None)?;
    let unsynced = synced(session, key);
    let data = pack(session, key)?;
    if !blank {
        // 新的一版是完整的拷贝，连线、外框都有，主题用新 ID。
        let copy = serde_json::from_str(&data).map_err(|_| ruined())?;
        unpack_into(session, key, &copy, true)?;
    }
    let at = shelf.active();
    shelf.list[at].insert("data".into(), json!(data));
    let new_id = shelf.free_id();
    shelf.list.push(Map::from_iter([
        ("id".to_owned(), json!(new_id)),
        ("name".to_owned(), json!(new_name)),
    ]));
    shelf.active = new_id;
    shelf.rest.shift_remove("settled");
    shelf.write(session, key)?;
    Ok(outcome(session, key, &new_name, unsynced))
}

fn wanted(args: &Args) -> Result<&str, CommandError> {
    text(args, "variant")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| CommandError::BadArgs("请写上是哪个方案".into()))
}

/// `variant.switch`：换成另一个方案；`settle` 表示就用它了。
pub(super) fn switch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut shelf = Shelf::need(session, key)?;
    let to = shelf.at(wanted(args)?)?;
    let from = shelf.active();
    let mut unsynced = 0;
    if to != from {
        check(session, key)?;
        let data = unpack(&shelf.list[to])?;
        unsynced = synced(session, key);
        let packed = pack(session, key)?;
        shelf.list[from].insert("data".into(), json!(packed));
        shelf.list[to].shift_remove("data");
        unpack_into(session, key, &data, false)?;
        shelf.active = id(&shelf.list[to]).to_owned();
    }
    match flag(args, "settle") {
        Some(true) => {
            shelf.rest.insert("settled".into(), json!(true));
        }
        Some(false) => {
            shelf.rest.shift_remove("settled");
        }
        // 又换来换去，就是还没定。
        None if to != from => {
            shelf.rest.shift_remove("settled");
        }
        None => {}
    }
    let now = name(&shelf.list[to]).to_owned();
    shelf.write(session, key)?;
    Ok(outcome(session, key, &now, unsynced))
}

/// `variant.rename`。
pub(super) fn rename(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut shelf = Shelf::need(session, key)?;
    let at = shelf.at(wanted(args)?)?;
    let new = text(args, "name").unwrap_or_default().trim().to_owned();
    shelf.check_name(&new, Some(at))?;
    shelf.list[at].insert("name".into(), json!(new));
    shelf.write(session, key)?;
    Ok(json!({"name": new}))
}

/// `variant.remove`：扔掉一个收起来的方案。只剩一个时不再是平行方案。
pub(super) fn remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut shelf = Shelf::need(session, key)?;
    let at = shelf.at(wanted(args)?)?;
    if at == shelf.active() {
        return Err(CommandError::BadArgs(
            "正在用的方案不能删，先换到别的方案".into(),
        ));
    }
    shelf.list.remove(at);
    let left = shelf.list.len();
    if left > 1 {
        shelf.write(session, key)?;
    } else {
        set_extension(session, Owner::Topic(key), VARIANTS, None)?;
    }
    Ok(json!({"left": left}))
}

/// 一版的主题数、合计，和每个主题的层数、标题。
type Column = (usize, numbers::Numbers, Vec<(usize, String)>);

/// `variant.compare`：各个方案并排：多少主题、花费、工时、内容，哪些是只有它有的。
pub(super) fn compare(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let shelf = Shelf::need(session, key)?;
    let active = shelf.active();
    let mut columns: Vec<Column> = Vec::new();
    for (i, variant) in shelf.list.iter().enumerate() {
        let trees: Vec<Vec<Value>> = if i == active {
            children(session, key)
                .into_iter()
                .map(|k| flatten(session, k))
                .collect::<Result<_, _>>()?
        } else {
            unpack(variant)?["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|t| t.as_array().cloned().ok_or_else(ruined))
                .collect::<Result<_, _>>()?
        };
        let mut sum = numbers::Numbers::default();
        let mut lines = Vec::new();
        for tree in &trees {
            let mut depths: Vec<usize> = Vec::with_capacity(tree.len());
            for item in tree {
                let depth = item["parent"]
                    .as_u64()
                    .and_then(|p| depths.get(p as usize))
                    .map_or(0, |d| d + 1);
                depths.push(depth);
                if let Some(extra) = item["extra"].as_object() {
                    sum.add(numbers::own(extra));
                }
                lines.push((depth, item["title"].as_str().unwrap_or_default().to_owned()));
            }
        }
        columns.push((lines.len(), sum, lines));
    }
    let report: Vec<Value> = columns
        .iter()
        .enumerate()
        .map(|(i, (topics, sum, lines))| {
            let elsewhere: HashSet<&str> = columns
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .flat_map(|(_, c)| c.2.iter().map(|(_, title)| title.as_str()))
                .collect();
            json!({
                "id": id(&shelf.list[i]), "name": name(&shelf.list[i]), "active": i == active,
                "topics": topics, "cost": sum.cost, "hours": sum.hours,
                "outline": lines.iter().take(LISTED).map(|(depth, title)| json!({
                    "title": title, "depth": depth,
                    "onlyHere": !elsewhere.contains(title.as_str()),
                })).collect::<Vec<_>>(),
                "more": topics.saturating_sub(LISTED),
            })
        })
        .collect();
    Ok(json!({
        "topic": id_of(session, key),
        "settled": shelf.rest.get("settled") == Some(&json!(true)),
        "variants": report,
    }))
}
