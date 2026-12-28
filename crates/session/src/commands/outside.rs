//! 用别的导图里的内容：公式引用那边的数，把那边的一支嵌进来。
//!
//! 两样都是把当时的内容存进这份导图，带上来源，所以那份文件不在时照样能看，
//! 要新的内容时再点更新。来源记完整路径和相对路径，整个文件夹挪了地方还找得到。

use super::fields::{Owner, set_extension, set_field};
use super::{Args, clipboard, id_of, required_topic, sheet, text};
use crate::map_link::{relative, same_file};
use crate::{CommandError, Session};
use mm_layout::LOCKED;
use mm_layout::fields::Worth;
use mm_layout::formula::{self, OUTSIDE};
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 嵌进来的一支从哪来：`{"path", "near", "topic"}`。
pub const EMBEDDED: &str = "ramo.embedded";
/// 读别的导图时，超过这么大的不碰。
const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn folder(session: &Session) -> Option<PathBuf> {
    session.path().and_then(Path::parent).map(Path::to_path_buf)
}

/// 记下来源文件在哪。
pub(super) fn origin(session: &Session, path: &Path) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("path".into(), json!(path.display().to_string()));
    if let Some(near) = folder(session).and_then(|from| relative(&from, path)) {
        out.insert("near".into(), json!(near));
    }
    out
}

/// 来源文件现在在哪：先看完整路径，没有了再看相对路径。
pub(super) fn locate(session: &Session, from: &Value) -> Option<PathBuf> {
    let part = |key: &str| from.get(key).and_then(Value::as_str).map(PathBuf::from);
    let own = part("path").filter(|p| allowed(p) && p.is_file());
    own.or_else(|| {
        let near = part("near").filter(|p| p.is_relative())?;
        Some(folder(session)?.join(near)).filter(|p| allowed(p) && p.is_file())
    })
}

/// 只读本机的 .xmind。网络共享路径会把系统登录信息发给对方，不碰。
fn allowed(path: &Path) -> bool {
    let shown = path.to_string_lossy();
    path.is_absolute()
        && !shown.starts_with("\\\\")
        && !shown.starts_with("//")
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xmind"))
}

pub(super) fn open_other(session: &Session, path: &Path) -> Result<Session, CommandError> {
    if !allowed(path) {
        return Err(CommandError::BadArgs(
            "请给出另一份 .xmind 导图的完整路径".into(),
        ));
    }
    if session.path().is_some_and(|own| same_file(own, path)) {
        return Err(CommandError::BadArgs("这就是当前的导图".into()));
    }
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(CommandError::BadArgs("那份导图太大，读不了".into()));
    }
    let other = Session::open(path)?;
    if !other.is_readable() {
        return Err(CommandError::BadArgs("那份导图加了密码，读不了".into()));
    }
    Ok(other)
}

pub(super) fn path_arg(args: &Args) -> PathBuf {
    PathBuf::from(text(args, "path").unwrap_or_default().trim())
}

/// `formula.outsideNames`：别的导图里有哪些能引用的数。
pub(super) fn names(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let other = open_other(session, &path_arg(args))?;
    let rows: Vec<Value> = formula::offers(other.doc(), 500)
        .into_iter()
        .map(|(name, worth)| json!({"name": name, "value": worth.text()}))
        .collect();
    Ok(json!({ "names": rows }))
}

fn entry(name: &str, item: &str, from: Map<String, Value>, worth: Worth) -> Value {
    let mut out = from;
    out.insert("name".into(), json!(name));
    out.insert("item".into(), json!(item));
    let (kind, value) = match worth {
        Worth::Number(v) => ("number", v),
        Worth::Day(d) => ("day", d),
    };
    out.insert(kind.into(), json!(value));
    Value::Object(out)
}

fn listed(session: &Session, page: usize) -> Vec<Value> {
    let sheet = session.doc().sheets().get(page);
    let content = sheet.and_then(|s| mm_layout::numbers::extension(&s.extra, OUTSIDE));
    let values = content
        .and_then(|c| c.get("values"))
        .and_then(Value::as_array);
    values.cloned().unwrap_or_default()
}

fn store(session: &mut Session, page: usize, values: Vec<Value>) -> Result<bool, CommandError> {
    let content = (!values.is_empty()).then(|| json!({ "values": values }));
    set_extension(session, Owner::Sheet(page), OUTSIDE, content)
}

/// `formula.outside`：把别的导图里的一个数记进这张画布，返回算式里的写法。
pub(super) fn refer(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let path = path_arg(args);
    let item = text(args, "name").unwrap_or_default().trim().to_owned();
    let other = open_other(session, &path)?;
    let worth = formula::look_up(other.doc(), &item)
        .ok_or_else(|| CommandError::BadArgs(format!("那份导图里没有叫「{item}」的数")))?
        .map_err(|f| CommandError::BadArgs(super::formula::explain(&f)))?;
    let mut values = listed(session, page);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    // 方括号和感叹号在算式里有别的意思。
    let stem = stem
        .unwrap_or_default()
        .replace(['[', ']', '【', '】', '!', '！'], " ");
    let same = |v: &Value| {
        locate(session, v).is_some_and(|p| same_file(&p, &path))
            && v["item"].as_str() == Some(item.as_str())
    };
    let known = values.iter().position(same);
    let name = match known.and_then(|i| values[i]["name"].as_str()) {
        Some(name) => name.to_owned(),
        None => {
            let taken = |n: &str| {
                let is =
                    |v: &Value| v["name"].as_str().map(str::to_lowercase) == Some(n.to_lowercase());
                values.iter().any(is)
            };
            // 不同文件夹里可以有同名的文件。
            let mut name = format!("{}!{item}", stem.trim());
            let mut n = 2;
            while taken(&name) {
                name = format!("{} {n}!{item}", stem.trim());
                n += 1;
            }
            name
        }
    };
    let row = entry(&name, &item, origin(session, &path), worth);
    match known {
        Some(i) => values[i] = row,
        None => values.push(row),
    }
    store(session, page, values)?;
    let (topic, field) = split_field(&name);
    let reference = match field {
        Some(field) => format!("[{topic}]@[{field}]"),
        None => format!("[{topic}]"),
    };
    Ok(json!({"name": name, "reference": reference, "value": worth.text()}))
}

fn split_field(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('@') {
        Some((topic, field)) => (topic, Some(field)),
        None => (name, None),
    }
}

/// `formula.refresh`：重新读一遍来源文件。读不到的保留原来的数。
pub(super) fn refresh(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let mut values = listed(session, page);
    let mut opened: HashMap<PathBuf, Option<Session>> = HashMap::new();
    let (mut changed, mut missing) = (Vec::new(), Vec::new());
    for row in &mut values {
        let name = row["name"].as_str().unwrap_or_default().to_owned();
        let item = row["item"].as_str().unwrap_or_default().to_owned();
        let found = locate(session, row).and_then(|path| {
            let other = opened
                .entry(path.clone())
                .or_insert_with(|| open_other(session, &path).ok());
            let worth = formula::look_up(other.as_ref()?.doc(), &item)?.ok()?;
            Some((path, worth))
        });
        let Some((path, worth)) = found else {
            missing.push(name);
            continue;
        };
        let next = entry(&name, &item, origin(session, &path), worth);
        if (&next["number"], &next["day"]) != (&row["number"], &row["day"]) {
            changed.push(name);
        }
        *row = next;
    }
    let total = values.len();
    store(session, page, values)?;
    Ok(json!({"total": total, "changed": changed, "missing": missing}))
}

/// `insert.mapBranch`：把别的导图里的一支嵌进来。
pub(super) fn embed(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = required_topic(session, args, "topic")?;
    let path = path_arg(args);
    let other = open_other(session, &path)?;
    let source = match text(args, "target") {
        Some(id) => other.doc().find(id),
        None => other.doc().sheets().first().map(|s| s.root),
    };
    let source = source
        .ok_or_else(|| CommandError::BadArgs("那份导图里没有这个主题，刚加的要先保存".into()))?;
    let key = clipboard::bring(session, &other, source, parent, None, false)?;
    let mut from = origin(session, &path);
    from.insert("topic".into(), json!(id_of(&other, source)));
    set_extension(
        session,
        Owner::Topic(key),
        EMBEDDED,
        Some(Value::Object(from)),
    )?;
    let topics = session.doc().walk(key).count();
    Ok(json!({"id": id_of(session, key), "topics": topics}))
}

/// `branch.refreshEmbedded`：嵌进来的分支换成来源现在的样子。不给主题就更新整份导图里的。
pub(super) fn refresh_embedded(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let only = super::topic(session, args, "topic")?;
    let doc = session.doc();
    let all: Vec<(TopicKey, Value)> = doc
        .sheets()
        .iter()
        .flat_map(|s| doc.walk(s.root))
        .filter(|k| only.is_none_or(|o| o == *k))
        .filter_map(|k| {
            let from = mm_layout::numbers::extension(&doc.topic(k)?.extra, EMBEDDED)?;
            Some((k, from.clone()))
        })
        .collect();
    if all.is_empty() {
        return Err(CommandError::BadArgs("没有从别的导图嵌进来的分支".into()));
    }
    let (mut updated, mut missing) = (Vec::new(), Vec::new());
    for (key, from) in all {
        // 外面那一支更新时，里面嵌的已经一起换掉了。
        if !session.doc().is_live(key) {
            continue;
        }
        let title = session.doc().topic(key).map(|t| t.title_str().to_owned());
        let found = locate(session, &from).and_then(|path| {
            let other = open_other(session, &path).ok()?;
            let source = other.doc().find(from["topic"].as_str()?)?;
            Some((path, other, source))
        });
        let place = session.doc().topic(key).and_then(|t| {
            let parent = t.parent()?;
            let siblings = session.doc().topic(parent)?.children();
            Some((parent, siblings.iter().position(|k| *k == key)?))
        });
        let (Some((path, other, source)), Some((parent, index))) = (found, place) else {
            missing.push(title);
            continue;
        };
        let folded = session.doc().topic(key).is_some_and(|t| t.folded);
        let next = clipboard::bring(session, &other, source, parent, Some(index), false)?;
        super::removal::remove_topic(session, key)?;
        session.apply(Op::SetFolded {
            topic: next,
            folded,
        })?;
        let mut now = origin(session, &path);
        now.insert("topic".into(), from["topic"].clone());
        set_extension(
            session,
            Owner::Topic(next),
            EMBEDDED,
            Some(Value::Object(now)),
        )?;
        updated.push(id_of(session, next));
    }
    Ok(json!({"updated": updated, "missing": missing}))
}

/// 一支里用到的包内文件，只记名字的摘要：原来的文件名本身也可能说出内容。
fn files_of(session: &Session, key: TopicKey) -> Vec<String> {
    let doc = session.doc();
    let written: Vec<String> = doc
        .walk(key)
        .filter_map(|k| serde_json::to_string(&doc.topic(k)?.extra).ok())
        .collect();
    let package = session.package();
    let names = package.entries().iter().map(|e| e.name.as_str());
    let names: std::collections::BTreeSet<&str> = names.chain(package.staged_names()).collect();
    names
        .into_iter()
        .filter(|n| n.starts_with("resources/"))
        .filter(|n| {
            let quoted = Value::from(format!("xap:{n}")).to_string();
            written.iter().any(|w| w.contains(&quoted))
        })
        .map(|n| mm_format_xmind::sha256_hex(n.as_bytes()))
        .collect()
}

/// `topic.lock`：把这一支加密收起来，只留标题。扩展里存
/// `{"data": 加密的整份 .xmind，base64, "topics": 几个主题, "hint": 提示}`。
pub(super) fn lock(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let password = text(args, "password").unwrap_or_default().to_owned();
    if password.is_empty() {
        return Err(CommandError::BadArgs("请先填密码".into()));
    }
    let topic = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if mm_layout::numbers::extension(&topic.extra, LOCKED).is_some() {
        return Err(CommandError::BadArgs("这一支已经加密了".into()));
    }
    let title = topic.title_str().to_owned();
    let style = topic.extra.get("style").cloned();
    let hidden = files_of(session, key);
    let (parent, index) = place_of(session, key)?;
    let mut inner = Session::blank();
    let root = inner.doc().sheets()[0].root;
    inner
        .run_in_txn(|inner| clipboard::bring(inner, session, key, root, None, true).map(|_| ()))?;
    let bytes = inner.sealed(&password)?;
    let topics = session.doc().walk(key).count();
    let (stub, id) = session.new_topic(title)?;
    session.apply(Op::Attach {
        topic: stub,
        parent,
        index,
    })?;
    if let Some(style) = style {
        set_field(session, Owner::Topic(stub), "style", Some(style))?;
    }
    let mut content = json!({
        "data": super::agent_ops::base64(&bytes),
        "topics": topics,
        "hidden": hidden,
    });
    if let Some(hint) = text(args, "hint").filter(|h| !h.trim().is_empty()) {
        content["hint"] = json!(hint.trim());
    }
    set_extension(session, Owner::Topic(stub), LOCKED, Some(content))?;
    super::removal::remove_topic(session, key)?;
    Ok(json!({"id": id, "topics": topics}))
}

/// `topic.unlock`：输对密码，把加密的一支放回来。
pub(super) fn unlock(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let extra = session.doc().topic(key).map(|t| &t.extra);
    let content = extra
        .and_then(|e| mm_layout::numbers::extension(e, LOCKED))
        .ok_or_else(|| CommandError::BadArgs("这个主题没有单独加密".into()))?;
    let bytes = content["data"]
        .as_str()
        .and_then(super::import_ext::decode_base64)
        .ok_or_else(|| CommandError::BadArgs("加密的内容坏了，解不开".into()))?;
    let password = text(args, "password").unwrap_or_default();
    let inner = Session::from_bytes_with_password(bytes, password)?;
    let source = inner.doc().sheets().first().map(|s| s.root);
    let source = source
        .and_then(|r| inner.doc().topic(r)?.children().last().copied())
        .ok_or_else(|| CommandError::BadArgs("加密的内容坏了，解不开".into()))?;
    let (parent, index) = place_of(session, key)?;
    let back = clipboard::bring(session, &inner, source, parent, Some(index), true)?;
    super::removal::remove_topic(session, key)?;
    let topics = session.doc().walk(back).count();
    Ok(json!({"id": id_of(session, back), "topics": topics}))
}

fn place_of(session: &Session, key: TopicKey) -> Result<(TopicKey, usize), CommandError> {
    let doc = session.doc();
    let find = || {
        let parent = doc.topic(key)?.parent()?;
        let at = doc
            .topic(parent)?
            .children()
            .iter()
            .position(|k| *k == key)?;
        Some((parent, at))
    };
    find().ok_or_else(|| {
        CommandError::BadArgs("只有普通主题能单独加密，中心主题请用整份文件的密码".into())
    })
}

/// 主题的一支是不是加密着。
pub fn is_locked(session: &Session, key: TopicKey) -> bool {
    let topic = session.doc().topic(key);
    topic.is_some_and(|t| mm_layout::numbers::extension(&t.extra, LOCKED).is_some())
}

/// 文档里有没有单独加密的分支。
pub(crate) fn any_locked(doc: &mm_model::Document) -> bool {
    let mut all = doc.sheets().iter().flat_map(|s| doc.walk(s.root));
    all.any(|k| {
        let topic = doc.topic(k);
        topic.is_some_and(|t| mm_layout::numbers::extension(&t.extra, LOCKED).is_some())
    })
}

/// `file.openUrl`：从网址打开。
pub(super) fn open_url(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let url = text(args, "url").unwrap_or_default().trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(CommandError::BadArgs(
            "网址要以 http:// 或 https:// 开头".into(),
        ));
    }
    let got = super::link_fetch::http_get_up_to(url, 20_000, MAX_BYTES as usize)?;
    if !(200..300).contains(&got.status) {
        let text = format!("网站返回 {}，没有下载到文件", got.status);
        return Err(CommandError::BadArgs(text));
    }
    if got.body.len() as u64 > MAX_BYTES {
        return Err(CommandError::BadArgs("那份文件太大，打不开".into()));
    }
    let opened = Session::from_bytes(got.body).map_err(|_| {
        CommandError::BadArgs("这个网址给的不是 .xmind 文件。请用能直接下载文件的网址".into())
    })?;
    if opened.package().is_encrypted() {
        return Err(CommandError::BadArgs(
            "这份导图加了密码，请先下载再打开".into(),
        ));
    }
    // 手上的导图留着，另开一个标签页；空白的就直接用它。
    if session.is_untouched_blank() {
        session.replace_with(opened);
    } else {
        session.push_tab(opened);
    }
    super::doc_stats(session, &Args::new())
}
