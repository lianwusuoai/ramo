//! `style.named.*`：给一套主题样式起名字，改一次，用它的主题全部跟着变。
//!
//! 画布扩展 `ramo.styles` 存这张画布用到的样式和新主题的默认样式：
//! `{"list": [{"name": "重点", "properties": {…}}], "new": "重点"}`；
//! 主题扩展 `ramo.style` 记它用的是哪一个：`{"name": "重点"}`。
//!
//! 样式同时写进主题自己的 `style.properties`，所以 Xmind 打开时外观一样，只是不会跟着改。
//! 存过的样式也放进本机设置，别的导图可以直接选用。

use super::fields::{Owner, field, set_extension, set_field, unknown_shape};
use super::style::{COPY_STYLE_PROPS as NAMED_PROPS, copyable as named_props};
use super::topic_edit::targets;
use super::{Args, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_layout::numbers::extension;
use mm_model::{Op, Slot, TopicKey};
use serde_json::{Map, Value, json};

const STYLES: &str = "ramo.styles";
const STYLE: &str = "ramo.style";
const LIBRARY: &str = "namedStyles";
/// 本机最多记这么多个，满了丢最早的。
const LIBRARY_LIMIT: usize = 100;

type Props = Map<String, Value>;

fn listed(content: Option<&Value>) -> impl Iterator<Item = (&str, &Props)> {
    let list = content
        .and_then(|c| c.get("list"))
        .and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|s| Some((s.get("name")?.as_str()?, s.get("properties")?.as_object()?)))
}

fn lookup(content: Option<&Value>, name: &str) -> Option<Props> {
    let mut all = listed(content);
    all.find(|(n, _)| *n == name).map(|(_, p)| p.clone())
}

fn on_sheet(session: &Session, index: usize) -> Option<&Value> {
    extension(&session.doc().sheets().get(index)?.extra, STYLES)
}

fn sheets(session: &Session) -> std::ops::Range<usize> {
    0..session.doc().sheets().len()
}

/// 主题用的命名样式。
fn used(session: &Session, key: TopicKey) -> Option<&str> {
    extension(&session.doc().topic(key)?.extra, STYLE)?
        .get("name")?
        .as_str()
}

fn users(session: &Session, index: usize, name: &str) -> Vec<TopicKey> {
    let doc = session.doc();
    let root = doc.sheets().get(index).map(|s| s.root);
    let all = root.into_iter().flat_map(|root| doc.walk(root));
    all.filter(|&k| used(session, k) == Some(name)).collect()
}

/// 按名字找：先当前画布，再这份导图的其他画布、别的打开着的导图，最后是本机存过的。
fn find(session: &Session, index: usize, name: &str) -> Option<Props> {
    let own = std::iter::once(index).chain(sheets(session));
    let open = session.tabs().flat_map(|t| sheets(t).map(move |i| (t, i)));
    own.map(|i| (session, i))
        .chain(open)
        .find_map(|(s, i)| lookup(on_sheet(s, i), name))
        .or_else(|| lookup(session.preference(LIBRARY), name))
}

fn name_of(args: &Args) -> Result<String, CommandError> {
    let name = text(args, "name").map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(CommandError::BadArgs("请给样式起个名字".into()));
    }
    Ok(name.chars().take(40).collect())
}

fn missing(name: &str) -> CommandError {
    CommandError::BadArgs(format!("没有叫「{name}」的样式"))
}

/// 把列表里的一项换掉、去掉或加上。
fn with_entry(content: Option<&Value>, name: &str, props: Option<&Props>) -> Vec<Value> {
    let list = content
        .and_then(|c| c.get("list"))
        .and_then(Value::as_array);
    let mut out: Vec<Value> = list.cloned().unwrap_or_default();
    let entry = props.map(|p| json!({"name": name, "properties": p}));
    let at = out.iter().position(|s| s["name"] == name);
    match (at, entry) {
        (Some(i), Some(entry)) => out[i] = entry,
        (Some(i), None) => {
            out.remove(i);
        }
        (None, Some(entry)) => out.push(entry),
        (None, None) => {}
    }
    out
}

/// 新主题用的样式。
fn for_new(session: &Session, index: usize) -> Option<String> {
    let name = on_sheet(session, index)?.get("new")?.as_str()?;
    Some(name.to_string())
}

/// 写画布上的样式表；空了就把扩展整个去掉。
fn write_sheet(
    session: &mut Session,
    index: usize,
    list: Vec<Value>,
    fresh: Option<&str>,
) -> Result<bool, CommandError> {
    let old = on_sheet(session, index).and_then(Value::as_object);
    let mut content = old.cloned().unwrap_or_default();
    let empty = fresh.is_none() && list.is_empty();
    content.insert("list".into(), Value::Array(list));
    match fresh {
        Some(name) => content.insert("new".into(), json!(name)),
        None => content.shift_remove("new"),
    };
    let content = (!empty).then_some(Value::Object(content));
    set_extension(session, Owner::Sheet(index), STYLES, content)
}

/// 主题样式里原来按 `old` 来的键改成 `new`；用户另外改过的键不动。
fn restyle(
    session: &mut Session,
    key: TopicKey,
    old: &Props,
    new: &Props,
) -> Result<bool, CommandError> {
    let owner = Owner::Topic(key);
    let topic = session.doc().topic(key);
    let callout = topic.is_some_and(|t| matches!(t.slot(), Slot::Aux(k) if k == "callout"));
    // 标注和普通主题的形状互不通用。
    let foreign = match callout {
        true => "shape-class",
        false => "callout-shape-class",
    };
    let mut style = match field(session, owner, "style") {
        None => Map::new(),
        Some(Value::Object(style)) => style.clone(),
        Some(_) => return Err(unknown_shape("style")),
    };
    let mut props = match style.get("properties") {
        None => Map::new(),
        Some(Value::Object(props)) => props.clone(),
        Some(_) => return Err(unknown_shape("style.properties")),
    };
    for prop in NAMED_PROPS.iter().copied().filter(|p| *p != foreign) {
        if props.get(prop) != old.get(prop) {
            continue;
        }
        match new.get(prop) {
            Some(value) => props.insert(prop.into(), value.clone()),
            None => props.shift_remove(prop),
        };
    }
    if props.is_empty() && style.keys().all(|k| k == "id" || k == "properties") {
        return set_field(session, owner, "style", None);
    }
    if !style.contains_key("id") {
        style.insert("id".into(), Value::String(session.fresh_id()));
    }
    style.insert("properties".into(), Value::Object(props));
    set_field(session, owner, "style", Some(Value::Object(style)))
}

/// 整套换上：命名样式管的键，主题原来是什么都换掉。
fn put_on(
    session: &mut Session,
    key: TopicKey,
    name: &str,
    props: &Props,
) -> Result<bool, CommandError> {
    let own = named_props(session, key)?;
    let styled = restyle(session, key, &own, props)?;
    let mark = Some(json!({ "name": name }));
    Ok(set_extension(session, Owner::Topic(key), STYLE, mark)? || styled)
}

fn sheet_of(session: &Session, key: TopicKey) -> Result<usize, CommandError> {
    let index = session.doc().sheet_of(key);
    index.ok_or_else(|| mm_model::ModelError::NoSuchTopic.into())
}

/// `style.named.save`：把主题现在的样式存成这个名字。名字已有时改掉它，
/// 这份导图里用它的主题一起变。
pub(super) fn save(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = name_of(args)?;
    let props = named_props(session, key)?;
    if props.is_empty() {
        return Err(CommandError::BadArgs(
            "这个主题没有自己的样式，先改好颜色、字体或形状再存".into(),
        ));
    }
    let home = sheet_of(session, key)?;
    let mut topics = 0;
    for index in sheets(session) {
        let old = lookup(on_sheet(session, index), &name);
        if old.is_none() && index != home {
            continue;
        }
        for user in users(session, index, &name) {
            let before = old.as_ref().unwrap_or(&props);
            if user != key && restyle(session, user, before, &props)? {
                topics += 1;
            }
        }
        let list = with_entry(on_sheet(session, index), &name, Some(&props));
        let fresh = for_new(session, index);
        write_sheet(session, index, list, fresh.as_deref())?;
    }
    put_on(session, key, &name, &props)?;
    let mut list = with_entry(session.preference(LIBRARY), &name, Some(&props));
    let extra = list.len().saturating_sub(LIBRARY_LIMIT);
    list.drain(..extra);
    session.set_preference(LIBRARY, json!({ "list": list }))?;
    Ok(json!({"name": name, "properties": props, "updatedTopics": topics}))
}

/// 这张画布还没有这个样式时，从别处抄一份进来。
fn bring(session: &mut Session, index: usize, name: &str) -> Result<Props, CommandError> {
    if let Some(props) = lookup(on_sheet(session, index), name) {
        return Ok(props);
    }
    let props = find(session, index, name).ok_or_else(|| missing(name))?;
    let list = with_entry(on_sheet(session, index), name, Some(&props));
    let fresh = for_new(session, index);
    write_sheet(session, index, list, fresh.as_deref())?;
    Ok(props)
}

/// 把另一份导图里的命名样式都拿过来，用着同名样式的主题一起变；`keep` 时同名的不动。
/// 返回新拿的和改了的名字。
pub(super) fn adopt(
    session: &mut Session,
    index: usize,
    other: &Session,
    keep: bool,
) -> Result<Vec<String>, CommandError> {
    let mut theirs: Vec<(String, Props)> = Vec::new();
    for page in sheets(other) {
        for (name, props) in listed(on_sheet(other, page)) {
            if !theirs.iter().any(|(n, _)| n == name) {
                theirs.push((name.to_owned(), props.clone()));
            }
        }
    }
    let mut taken = Vec::new();
    for (name, props) in theirs {
        let old = lookup(on_sheet(session, index), &name);
        if old.as_ref() == Some(&props) || (keep && old.is_some()) {
            continue;
        }
        if let Some(old) = old {
            for user in users(session, index, &name) {
                restyle(session, user, &old, &props)?;
            }
        }
        let list = with_entry(on_sheet(session, index), &name, Some(&props));
        let fresh = for_new(session, index);
        write_sheet(session, index, list, fresh.as_deref())?;
        taken.push(name);
    }
    Ok(taken)
}

/// `style.named.apply`：套上一个命名样式；不给名字就解除，外观留着。
pub(super) fn apply(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let mut changed = 0;
    if text(args, "name").is_none_or(|n| n.trim().is_empty()) {
        for key in keys {
            changed += usize::from(set_extension(session, Owner::Topic(key), STYLE, None)?);
        }
        return Ok(json!({"name": null, "changed": changed}));
    }
    let name = name_of(args)?;
    for key in keys {
        let index = sheet_of(session, key)?;
        let props = bring(session, index, &name)?;
        changed += usize::from(put_on(session, key, &name, &props)?);
    }
    Ok(json!({"name": name, "changed": changed}))
}

/// `style.named.forNew`：以后新加的主题直接用这个样式，不给名字就取消。
pub(super) fn set_for_new(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let name = text(args, "name").map(str::trim).filter(|n| !n.is_empty());
    if let Some(name) = name {
        bring(session, index, name)?;
    }
    let list = with_entry(on_sheet(session, index), "", None);
    let changed = write_sheet(session, index, list, name)?;
    Ok(json!({"sheetIndex": index, "name": name, "changed": changed}))
}

/// `style.named.delete`：从这份导图和本机都去掉。用过它的主题外观不变，不再跟着改。
pub(super) fn delete(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let name = name_of(args)?;
    let mut topics = 0;
    let mut found = false;
    for index in sheets(session) {
        for key in users(session, index, &name) {
            topics += usize::from(set_extension(session, Owner::Topic(key), STYLE, None)?);
        }
        if lookup(on_sheet(session, index), &name).is_some() {
            found = true;
            let list = with_entry(on_sheet(session, index), &name, None);
            let fresh = for_new(session, index).filter(|n| *n != name);
            write_sheet(session, index, list, fresh.as_deref())?;
        }
    }
    let library = session.preference(LIBRARY);
    if lookup(library, &name).is_some() {
        found = true;
        let list = with_entry(library, &name, None);
        session.set_preference(LIBRARY, json!({ "list": list }))?;
    }
    if !found {
        return Err(missing(&name));
    }
    Ok(json!({"name": name, "topics": topics}))
}

/// `style.named.list`：能用的全部命名样式。`from` 说明从哪来：
/// `map` 这份导图、`openMap` 别的打开着的导图、`computer` 本机存过的。
pub(super) fn list(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let mut styles: Vec<Value> = Vec::new();
    let mut add = |name: &str, props: &Props, from: &str, topics: usize| {
        if !styles.iter().any(|s| s["name"] == name) {
            styles.push(json!({
                "id": name, "name": name, "from": from, "topics": topics, "properties": props,
            }));
        }
    };
    for i in std::iter::once(index).chain(sheets(session)) {
        for (name, props) in listed(on_sheet(session, i)) {
            let count = sheets(session).map(|n| users(session, n, name).len());
            add(name, props, "map", count.sum());
        }
    }
    for tab in session.tabs() {
        for i in sheets(tab) {
            for (name, props) in listed(on_sheet(tab, i)) {
                add(name, props, "openMap", 0);
            }
        }
    }
    for (name, props) in listed(session.preference(LIBRARY)) {
        add(name, props, "computer", 0);
    }
    let fresh = for_new(session, index);
    Ok(json!({"sheetIndex": index, "styles": styles, "forNew": fresh}))
}

impl Session {
    /// 主题用的命名样式的名字。
    pub fn named_style_of(&self, topic: TopicKey) -> Option<String> {
        used(self, topic).map(str::to_string)
    }
}

/// 键盘和菜单新加的主题套上画布指定的样式。粘贴、复制、导入进来的保留原样。
pub(crate) fn dress_new(session: &mut Session, command: &str) -> Result<(), CommandError> {
    const ADDS: &[&str] = &[
        "topic.addByButton",
        "topic.addChild",
        "topic.addSibling",
        "topic.addParent",
        "topic.addFloating",
        "outline.createTopic",
    ];
    let Some(txn) = session.txn.as_ref().filter(|_| ADDS.contains(&command)) else {
        return Ok(());
    };
    let mut fresh = super::sync::new_roots(txn);
    fresh.extend(txn.forward.iter().filter_map(|op| match op {
        Op::InsertParent { new, .. } => Some(*new),
        _ => None,
    }));
    for key in fresh {
        let Some(index) = session.doc().sheet_of(key) else {
            continue;
        };
        let bare = field(session, Owner::Topic(key), "style").is_none();
        if let Some(name) = for_new(session, index).filter(|_| bare)
            && let Some(props) = lookup(on_sheet(session, index), &name)
        {
            put_on(session, key, &name, &props)?;
        }
    }
    Ok(())
}
