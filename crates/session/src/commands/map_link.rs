//! `insert.mapLink`、`link.mentions`：导图互联。存法见 [`crate::map_link`]。

use super::fields::{Owner, set_extension};
use super::link_image::{insert_file_link, refuse_attachment};
use super::{Args, id_of, index, required_topic, text, topic};
use crate::library::{self, Hit, Library};
use crate::map_link::{MAP_LINK, relative, same_file};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// `insert.mapLink`：链接到另一份导图里的主题。
pub(super) fn insert(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    refuse_attachment(session, key)?;
    let path = PathBuf::from(text(args, "path").unwrap_or_default().trim());
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xmind"))
    {
        return Err(CommandError::BadArgs(
            "请给出另一份 .xmind 导图的完整路径".into(),
        ));
    }
    if session.path().is_some_and(|own| same_file(own, &path)) {
        return Err(CommandError::BadArgs(
            "这就是当前的导图，导图里的链接用 insert.topicLink".into(),
        ));
    }
    let other = library::read_map(&path)
        .ok_or_else(|| CommandError::BadArgs(format!("打不开 {}", path.display())))?;
    let wanted = text(args, "target")
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let title = match wanted {
        Some(id) => Some(
            other
                .find(id)
                .and_then(|k| other.topic(k))
                .map(|t| t.title_str().to_owned())
                .ok_or_else(|| {
                    CommandError::BadArgs("那份导图里没有这个主题，刚加的要先保存".into())
                })?,
        ),
        None => None,
    };
    let folder = session.path().and_then(Path::parent).map(Path::to_path_buf);
    let before = session.doc().revision();
    let place = wanted.zip(title.as_deref());
    point(session, key, &path, place, folder.as_deref())?;
    let mut out = json!({
        "topic": id_of(session, key),
        "href": super::fields::field(session, Owner::Topic(key), "href"),
        "changed": session.doc().revision() != before,
    });
    out["target"] = json!(wanted);
    out["title"] = json!(title);
    Ok(out)
}

/// 让主题链接到 `path` 里的主题。`folder` 是主题自己的文件所在的文件夹。
pub(super) fn point(
    session: &mut Session,
    key: TopicKey,
    path: &Path,
    target: Option<(&str, &str)>,
    folder: Option<&Path>,
) -> Result<(), CommandError> {
    let mut link = Args::new();
    link.insert("topic".into(), json!(id_of(session, key)));
    link.insert("path".into(), json!(path.display().to_string()));
    let out = insert_file_link(session, &link)?;
    let mut note = json!({"href": out["href"]});
    if let Some((id, title)) = target {
        note["topic"] = json!(id);
        note["title"] = json!(title);
    }
    if let Some(near) = folder.and_then(|from| relative(from, path)) {
        note["near"] = json!(near);
    }
    set_extension(session, Owner::Topic(key), MAP_LINK, Some(note))?;
    Ok(())
}

/// `link.mentions`：谁链接到了这个主题（没给主题就是这整份导图）。
pub(super) fn mentions(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = topic(session, args, "topic")?;
    let here = session.mentions_here(key);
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
    let limit = index(args, "limit").unwrap_or(100);
    // 没保存过的导图，别的文件不可能链接到它。
    let (found, incomplete) = match session.path().map(Path::to_path_buf) {
        Some(own) => {
            let (files, cut) = library::collect(&files, &folders);
            let id = key.map(|k| id_of(session, k));
            let found = Library::default().mentions(&files, &own, id.as_deref(), limit, &|| false);
            (found, cut)
        }
        None => Default::default(),
    };
    let total = here.len() + found.total;
    let hits: Vec<Value> = here
        .iter()
        .chain(&found.hits)
        .take(limit)
        .map(|h| {
            json!({
                "path": (!h.path.as_os_str().is_empty()).then(|| h.path.display().to_string()),
                "sheet": h.sheet, "topic": h.topic, "title": h.title,
            })
        })
        .collect();
    Ok(json!({
        "hits": hits,
        "total": total,
        "files": found.files,
        "unreadable": found.unreadable.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "incomplete": incomplete,
    }))
}

impl Session {
    /// 本导图里链接到 `target` 的主题，没给时是全部主题链接。结果里的文件路径是空的。
    pub fn mentions_here(&self, target: Option<TopicKey>) -> Vec<Hit> {
        let doc = self.doc();
        let mut out = Vec::new();
        for sheet in doc.sheets() {
            for topic in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
                let to = topic
                    .extra
                    .get("href")
                    .and_then(Value::as_str)
                    .and_then(|h| doc.find(h.strip_prefix("xmind:#")?));
                if to.is_some() && (target.is_none() || to == target) {
                    out.push(Hit {
                        path: PathBuf::new(),
                        sheet: sheet.title.clone().unwrap_or_default(),
                        topic: topic.id.clone(),
                        title: topic.title_str().to_owned(),
                        excerpt: None,
                        parents: Vec::new(),
                    });
                }
            }
        }
        out
    }
}
