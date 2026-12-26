//! 整支搬动：把一个主题连同下级搬到另一份导图。
//!
//! `topic.splitToMap` 把大图里的一支拆成新文件，两边互相链接；`branch.*` 是常用分支，存成
//! 普通的 `.xmind` 文件，放在设置目录的「常用分支」文件夹里，也能单独打开。

use super::fields::{Owner, field};
use super::link_image::refuse_attachment;
use super::tools_ext::migrate_xap_resources;
use super::variants::{pin, ruined};
use super::{Args, flag, id_of, required_topic, text};
use crate::{CommandError, Session, copy_properties, rename_references};
use mm_layout::numbers::SYNC;
use mm_model::{Op, Sheet, Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// 一棵子树排成一列，先序，每个主题记着上级在第几个。不嵌套，再深也不怕。
pub(super) fn flatten(session: &Session, root: TopicKey) -> Result<Vec<Value>, CommandError> {
    let doc = session.doc();
    let mut out: Vec<Value> = Vec::new();
    let mut at: HashMap<TopicKey, usize> = HashMap::new();
    for key in doc.walk(root) {
        let topic = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
        if topic.order_locked {
            return Err(CommandError::BadArgs(format!(
                "主题「{}」下面有看不懂的数据，不能搬动",
                topic.title_str()
            )));
        }
        let mut item = json!({"id": topic.id, "extra": topic.extra});
        if let Some(title) = &topic.title {
            item["title"] = json!(title);
        }
        if topic.folded {
            item["folded"] = json!(true);
        }
        if let Some(structure) = &topic.structure {
            item["structure"] = json!(structure);
        }
        if let Some(groups) = &topic.empty_child_groups {
            item["emptyGroups"] = json!(groups);
        }
        if key != root {
            item["parent"] = json!(topic.parent().and_then(|p| at.get(&p)));
            if let Slot::Aux(kind) = topic.slot() {
                item["slot"] = json!(kind);
            }
        }
        at.insert(key, out.len());
        out.push(item);
    }
    Ok(out)
}

/// 把一列重新搭成一棵树，不接入文档。`renamed` 里有的 ID 换成新的。
pub(super) fn build(
    session: &mut Session,
    flat: &[Value],
    renamed: &mut HashMap<String, String>,
) -> Result<TopicKey, CommandError> {
    let mut keys: Vec<TopicKey> = Vec::with_capacity(flat.len());
    for item in flat {
        let old = item["id"].as_str().ok_or_else(ruined)?;
        let mut topic = Topic::new(
            renamed.get(old).map_or(old, String::as_str),
            item["title"].as_str().map(str::to_owned),
        );
        topic.folded = item["folded"] == true;
        topic.structure = item["structure"].as_str().map(str::to_owned);
        topic.extra = item["extra"].as_object().cloned().ok_or_else(ruined)?;
        topic.empty_child_groups = item["emptyGroups"].as_array().map(|groups| {
            groups
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        });
        if renamed.contains_key(old) {
            // 主题换了 ID 就是一份拷贝，它身上的外框、概要、样式的 ID 也跟着换。
            let source = topic.clone();
            let aux = copy_properties(&source, &mut topic, renamed, &mut session.ids, &session.doc);
            renamed.extend(aux);
        } else {
            rename_references(&mut topic.extra, renamed);
        }
        let key = session.doc.create(topic)?;
        if !keys.is_empty() {
            let parent = item["parent"]
                .as_u64()
                .and_then(|p| keys.get(p as usize))
                .copied()
                .ok_or_else(ruined)?;
            let slot = match item["slot"].as_str() {
                Some(kind) => Slot::Aux(kind.to_owned()),
                None => Slot::Attached,
            };
            session.doc.link(parent, slot, key)?;
        }
        keys.push(key);
    }
    keys.first().copied().ok_or_else(ruined)
}

/// 把 `from` 里的一支拷进 `to`（还没接入文档），图片附件一起带走，主题用新 ID。
/// 同时给出两头都在这一支里的联系。
pub(super) fn transplant(
    from: &Session,
    key: TopicKey,
    to: &mut Session,
) -> Result<(TopicKey, Vec<Value>), CommandError> {
    let mut flat = flatten(from, key)?;
    let mut resources = HashMap::new();
    let mut renamed = HashMap::new();
    let mut fresh = HashSet::new();
    for (i, item) in flat.iter_mut().enumerate() {
        let old = item["id"].as_str().ok_or_else(ruined)?.to_owned();
        let new = std::iter::repeat_with(|| to.fresh_id())
            .find(|new| !fresh.contains(new))
            .ok_or_else(ruined)?;
        fresh.insert(new.clone());
        renamed.insert(old, new);
        if i == 0
            && let Some(extra) = item["extra"].as_object_mut()
        {
            extra.shift_remove("position");
        }
        // 搬到别的文件就是独立的一份，不再和原来的同步。
        if let Some(Value::Array(all)) = item["extra"].get_mut("extensions") {
            all.retain(|e| e["provider"] != SYNC);
        }
        migrate_xap_resources(to, from, &mut item["extra"], &mut resources);
    }
    let root = build(to, &flat, &mut renamed)?;
    let mut lines = Vec::new();
    let sheet = from.doc().sheet_of(key).unwrap_or(0);
    let all = field(from, Owner::Sheet(sheet), "relationships").and_then(Value::as_array);
    for line in all.into_iter().flatten() {
        let end = |name: &str| renamed.get(line[name].as_str()?).cloned();
        if let (Some(a), Some(b)) = (end("end1Id"), end("end2Id")) {
            let mut line = line.clone();
            line["id"] = json!(to.fresh_id());
            line["end1Id"] = json!(a);
            line["end2Id"] = json!(b);
            lines.push(line);
        }
    }
    Ok((root, lines))
}

/// 接上搬过来的联系，并保护被指着的主题。
pub(super) fn connect(
    session: &mut Session,
    sheet: usize,
    root: TopicKey,
    lines: Vec<Value>,
) -> Result<(), CommandError> {
    if !lines.is_empty() {
        for line in &lines {
            pin(session, &line["end1Id"])?;
            pin(session, &line["end2Id"])?;
        }
        let mut all = field(session, Owner::Sheet(sheet), "relationships")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        all.extend(lines);
        session.apply(Op::SetRelationshipList {
            sheet,
            value: Some(Value::Array(all)),
        })?;
    }
    let targets: Vec<String> = session
        .doc()
        .walk(root)
        .filter_map(|k| session.doc().topic(k)?.extra.get("href")?.as_str())
        .filter_map(|h| h.strip_prefix("xmind:#").map(str::to_owned))
        .collect();
    for target in targets {
        pin(session, &json!(target))?;
    }
    Ok(())
}

/// 只装着这一支的新文档，中心主题就是它。配色跟原来的画布一样。
fn as_new_map(from: &Session, key: TopicKey) -> Result<Session, CommandError> {
    let mut to = from.new_blank();
    let title = from
        .doc()
        .topic(key)
        .map(|t| t.title_str().to_owned())
        .unwrap_or_default();
    let mut extra = mm_format_xmind::sheet_extra();
    let page = from.doc().sheet_of(key).unwrap_or(0);
    if let Some(theme) = field(from, Owner::Sheet(page), "theme") {
        extra.insert("theme".into(), theme.clone());
    }
    to.run_in_txn(|to| {
        let (root, lines) = transplant(from, key, to)?;
        let id = to.fresh_id();
        to.apply(Op::InsertSheet {
            index: 0,
            sheet: Box::new(Sheet {
                id,
                title: Some(title),
                root,
                extra,
            }),
        })?;
        to.apply(Op::RemoveSheet { index: 1 })?;
        connect(to, 0, root, lines)
    })?;
    Ok(to)
}

/// `topic.splitToMap`：把这一支拆成新的导图，这里只留一个链接过去的主题。
pub(super) fn split(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let topic = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if topic.parent().is_none() || topic.children().is_empty() {
        return Err(CommandError::BadArgs(
            "要拆出去的得是带子主题的分支，不能是中心主题".into(),
        ));
    }
    if topic.order_locked {
        return Err(mm_model::ModelError::OrderLocked(topic.id.clone()).into());
    }
    refuse_attachment(session, key)?;
    let path = PathBuf::from(text(args, "path").unwrap_or_default().trim());
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xmind"))
    {
        return Err(CommandError::BadArgs(
            "请给出新导图的完整路径，以 .xmind 结尾".into(),
        ));
    }
    if session
        .path()
        .is_some_and(|p| crate::map_link::same_file(p, &path))
    {
        return Err(CommandError::BadArgs("不能拆到当前文件里".into()));
    }
    let title = topic.title_str().to_owned();
    let mut map = as_new_map(session, key)?;
    let root = map.doc().sheets()[0].root;
    let moved = map.doc().walk(root).count();
    // 新导图的中心主题连回原来的位置；它自己带着链接时不抢。
    if let Some(own) = session.path().map(Path::to_path_buf)
        && field(&map, Owner::Topic(root), "href").is_none()
    {
        let id = id_of(session, key);
        map.run_in_txn(|map| {
            super::map_link::point(map, root, &own, Some((&id, &title)), path.parent())
        })?;
    }
    let existed = path.exists();
    map.save_to(&path, flag(args, "overwrite") == Some(true))?;
    let root_id = id_of(&map, root);
    let shrink = |session: &mut Session| -> Result<super::removal::Released, CommandError> {
        let released = super::removal::remove_children(session, key)?;
        let from = session.path().and_then(Path::parent).map(Path::to_path_buf);
        super::map_link::point(
            session,
            key,
            &path,
            Some((&root_id, &title)),
            from.as_deref(),
        )?;
        Ok(released)
    };
    match shrink(session) {
        Ok(released) => {
            let mut out = json!({
                "topic": id_of(session, key), "path": path.display().to_string(),
                "topics": moved, "root": root_id,
            });
            released.report(&mut out);
            Ok(out)
        }
        Err(error) => {
            // 原来的导图没改成，刚写的新文件也不留。
            if !existed {
                let _ = std::fs::remove_file(&path);
            }
            Err(error)
        }
    }
}

impl Session {
    /// 常用分支放在哪个文件夹。没有设置目录时没有。
    pub fn branch_folder(&self) -> Option<PathBuf> {
        Some(self.prefs.folder()?.join("branches"))
    }

    /// 存着的常用分支，按名字排。
    pub fn saved_branches(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .branch_folder()
            .and_then(|f| std::fs::read_dir(f).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "xmind"))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_owned()))
            .collect();
        names.sort_by_cached_key(|n| crate::pinyin::sort_key(n));
        names
    }
}

fn stored(session: &Session, args: &Args) -> Result<(String, PathBuf), CommandError> {
    let folder = session
        .branch_folder()
        .ok_or_else(|| CommandError::BadArgs("没有设置目录，存不了常用分支".into()))?;
    let name = text(args, "name").unwrap_or_default().trim().to_owned();
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    if name.is_empty() || name.chars().count() > 60 || name.contains(bad) || name.starts_with('.') {
        return Err(CommandError::BadArgs(
            "名字要有 1 到 60 个字，不能有 / \\ : * ? \" < > |，也不能以点开头".into(),
        ));
    }
    let path = folder.join(format!("{name}.xmind"));
    Ok((name, path))
}

/// `branch.save`：把一支存成常用分支。
pub(super) fn save(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut args = args.clone();
    if text(&args, "name").is_none_or(|n| n.trim().is_empty()) {
        let title: String = session
            .doc()
            .topic(key)
            .map(|t| t.title_str())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                    ' '
                } else {
                    c
                }
            })
            .take(60)
            .collect();
        args.insert("name".into(), json!(title.trim()));
    }
    let (name, path) = stored(session, &args)?;
    if path.exists() && flag(&args, "overwrite") != Some(true) {
        return Err(CommandError::BadArgs(format!(
            "已经有叫「{name}」的常用分支了"
        )));
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| CommandError::Io(e.to_string()))?;
    }
    let mut map = as_new_map(session, key)?;
    let topics = map.doc().walk(map.doc().sheets()[0].root).count();
    map.save_to(&path, true)?;
    Ok(json!({"name": name, "topics": topics, "path": path.display().to_string()}))
}

/// `branch.list`。
pub(super) fn list(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({"branches": session.saved_branches()}))
}

/// `branch.insert`：把存着的一支加到主题下面。
pub(super) fn insert(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = required_topic(session, args, "topic")?;
    let (name, path) = stored(session, args)?;
    if !path.exists() {
        return Err(CommandError::BadArgs(format!("没有叫「{name}」的常用分支")));
    }
    let from = Session::open(&path)?;
    let source = from
        .doc()
        .sheets()
        .first()
        .map(|s| s.root)
        .ok_or_else(ruined)?;
    let sheet = session
        .doc()
        .sheet_of(parent)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let (root, lines) = transplant(&from, source, session)?;
    let index = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    session.apply(Op::Attach {
        topic: root,
        parent,
        index,
    })?;
    // 存着时是中心主题，中心主题专用的结构放到分支上就不要了。
    connect(session, sheet, root, lines)?;
    let topics = session.doc().walk(root).count();
    Ok(json!({"id": id_of(session, root), "topics": topics}))
}

/// `branch.remove`：删掉一个存着的常用分支，已经用在导图里的不受影响。
pub(super) fn remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (name, path) = stored(session, args)?;
    if !path.exists() {
        return Err(CommandError::BadArgs(format!("没有叫「{name}」的常用分支")));
    }
    std::fs::remove_file(&path).map_err(|e| CommandError::Io(e.to_string()))?;
    Ok(json!({"removed": name}))
}
