//! 项目总览使用已打开的、明确勾选的导图。单向更新，不打开文件里写的路径。
//! 每个项目保留回源链接。只替换上次生成且没有被用户修改的统计项。
use super::{
    Args,
    fields::{Owner, extension, set_extension, unknown_shape},
    id_of, map_link, required_topic,
};
use crate::{CommandError, Session, day_text, library};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const NAME: &str = "ramo.overview";

struct Project {
    path: PathBuf,
    name: String,
    values: [String; 3],
}

impl Session {
    pub fn overview_source(&self) -> Option<&Path> {
        self.path().filter(|p| {
            p.is_absolute()
                && p.extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("xmind"))
                && self.password_record().is_none()
                && self.encryption_password().is_none()
        })
    }
}
fn bad() -> CommandError {
    CommandError::BadArgs("请先打开要汇总的已保存导图，不支持加密文件".into())
}

fn summary(tab: &Session, names: [&str; 3]) -> Result<Project, CommandError> {
    let path = tab.overview_source().ok_or_else(bad)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(bad)?
        .to_owned();
    let mut todos = tab.tasks_here(true);
    library::sort_todos(&mut todos);
    let today = mm_layout::dates::today() as i64;
    let done = todos.iter().filter(|t| t.done).count();
    let late = todos
        .iter()
        .filter(|t| !t.done && t.due.is_some_and(|d| d < today))
        .count();
    let next = todos.iter().find(|t| !t.done).map_or_else(
        || "—".to_owned(),
        |t| {
            let date = t
                .due
                .map(|d| format!("{} · ", day_text(d)))
                .unwrap_or_default();
            let title = t.title.chars().take(120).collect::<String>();
            format!("{date}{title}")
        },
    );
    Ok(Project {
        path: path.to_owned(),
        name,
        values: [
            format!("{} · {done}/{}", names[0], todos.len()),
            format!("{} · {late}", names[1]),
            format!("{} · {next}", names[2]),
        ],
    })
}

fn child(s: &mut Session, parent: TopicKey, title: String) -> Result<TopicKey, CommandError> {
    let index = s.doc().topic(parent).ok_or_else(bad)?.children().len();
    let (key, _) = s.new_topic(title)?;
    s.apply(Op::Attach {
        topic: key,
        parent,
        index,
    })?;
    Ok(key)
}

pub(super) fn build(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let root = required_topic(s, args, "topic")?;
    let defaults = ["进度", "逾期", "下一步"];
    let names = std::array::from_fn(|i| {
        args.get("labels")
            .and_then(|v| v.get(i))
            .and_then(Value::as_str)
            .unwrap_or(defaults[i])
    });
    let mut wanted = HashSet::new();
    for value in args
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
    {
        wanted.insert(Path::new(value.as_str().ok_or_else(bad)?));
    }
    if wanted.is_empty() {
        return Err(bad());
    }
    let mut projects = Vec::new();
    for (i, tab) in s.tabs().enumerate() {
        if i != s.tab_index()
            && let Some(path) = tab.overview_source()
            && wanted.remove(path)
        {
            projects.push(summary(tab, names)?);
        }
    }
    if !wanted.is_empty() {
        return Err(bad());
    }
    let mut existing = HashMap::new();
    for &key in s.doc().topic(root).ok_or_else(bad)?.children() {
        if let Some((_, info)) = extension(s, Owner::Topic(key), NAME)?
            && let Some(src) = info["source"].as_str()
        {
            existing.insert(PathBuf::from(src), (key, info));
        }
    }
    let folder = s.path().and_then(Path::parent).map(Path::to_path_buf);
    let (mut added, mut updated, mut preserved) = (0, 0, 0);
    let mut ids = Vec::new();
    for project in projects {
        if let Some((owner, mut info)) = existing.remove(&project.path) {
            let cells = info
                .get_mut("cells")
                .and_then(Value::as_array_mut)
                .filter(|v| v.len() == 3)
                .ok_or_else(|| unknown_shape(NAME))?;
            for (cell, title) in cells.iter_mut().zip(project.values) {
                let key = cell["id"]
                    .as_str()
                    .and_then(|id| s.doc().find(id))
                    .filter(|k| {
                        s.doc().topic(*k).is_some_and(|t| {
                            t.parent() == Some(owner)
                                && cell["last"] == t.title_str()
                                && !t.extra.contains_key("attributedTitle")
                        })
                    });
                let Some(key) = key else {
                    preserved += 1;
                    continue;
                };
                if cell["last"] != title {
                    cell["last"] = json!(title);
                    s.apply(Op::SetTitle {
                        topic: key,
                        title: Some(title),
                    })?;
                    updated += 1;
                }
            }
            set_extension(s, Owner::Topic(owner), NAME, Some(info))?;
            ids.push(id_of(s, owner));
        } else {
            let owner = child(s, root, project.name)?;
            map_link::point(s, owner, &project.path, None, folder.as_deref())?;
            let mut cells = Vec::new();
            for title in project.values {
                let key = child(s, owner, title.clone())?;
                cells.push(json!({"id":id_of(s,key),"last":title}));
            }
            let info = json!({"source":project.path,"cells":cells});
            set_extension(s, Owner::Topic(owner), NAME, Some(info))?;
            ids.push(id_of(s, owner));
            added += 1;
        }
    }
    Ok(json!({"projects":ids,"added":added,"updated":updated,"preserved":preserved}))
}
