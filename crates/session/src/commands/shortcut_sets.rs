//! `pref.shortcutSets`：整套快捷键的切换、保存、导入和导出（F优71、F缺18）。
//!
//! 一套就是 `{命令: 键位}`，切换时整个换掉 `pref.shortcuts` 用的那份。默认键位本来就
//! 沿用 Xmind 的，所以「Xmind 习惯」就是默认这一套；另外两套只改习惯不同的几个键，
//! 依据是 Freeplane、MindManager 公开的快捷键说明，默认键（Tab、回车）照样有效。

use super::prefs_ext::{SHORTCUTS_KEY, canonical_shortcut};
use super::{Args, CommandError, flag, text, write_export};
use crate::Session;
use serde_json::{Map, Value, json};
use std::path::Path;

const SETS_KEY: &str = "shortcutSets";
/// 切换前没存过的那套自动留在这个名字下。
const KEPT: &str = "切换前的快捷键";
const MAX_SETS: usize = 50;

type Preset = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const PRESETS: &[Preset] = &[
    ("default", "默认（Xmind 习惯）", &[]),
    (
        "freeplane",
        "Freeplane、FreeMind 习惯",
        &[
            ("topic.addChild", "Insert"),
            ("topic.addParent", "Shift+Insert"),
            ("view.toggleFold", "Space"),
            ("topic.moveUp", "Cmd+Up"),
            ("topic.moveDown", "Cmd+Down"),
        ],
    ),
    (
        "mindmanager",
        "MindManager 习惯",
        &[
            ("topic.addChild", "Insert"),
            ("topic.addParent", "Cmd+Shift+Insert"),
        ],
    ),
];

fn object(session: &Session, key: &str) -> Map<String, Value> {
    let saved = session.preference(key).and_then(Value::as_object);
    saved.cloned().unwrap_or_default()
}

fn preset(id: &str) -> Option<Map<String, Value>> {
    let found = PRESETS.iter().find(|p| p.0 == id)?;
    Some(
        found
            .2
            .iter()
            .map(|(c, k)| ((*c).into(), json!(k)))
            .collect(),
    )
}

/// 现在用的是哪一套；改过又没存的返回空。
fn current(session: &Session) -> Option<String> {
    let now = object(session, SHORTCUTS_KEY);
    let built_in = PRESETS.iter().map(|p| p.0);
    let mut built_in = built_in.filter(|id| preset(id).as_ref() == Some(&now));
    if let Some(id) = built_in.next() {
        return Some(id.to_owned());
    }
    let sets = object(session, SETS_KEY);
    let own = sets.iter().find(|(_, set)| set.as_object() == Some(&now));
    own.map(|(name, _)| name.clone())
}

fn state(session: &Session) -> Value {
    let built_in = PRESETS.iter().map(|(id, title, keys)| {
        json!({ "id": id, "title": title, "builtIn": true, "changes": keys.len() })
    });
    let own = object(session, SETS_KEY);
    let own = own.iter().map(|(name, set)| {
        let changes = set.as_object().map_or(0, Map::len);
        json!({ "id": name, "title": name, "builtIn": false, "changes": changes })
    });
    json!({
        "current": current(session),
        "sets": built_in.chain(own).collect::<Vec<_>>(),
    })
}

fn save(session: &mut Session, name: &str, set: Map<String, Value>) -> Result<(), CommandError> {
    let mut sets = object(session, SETS_KEY);
    if sets.len() >= MAX_SETS && !sets.contains_key(name) {
        return Err(CommandError::BadArgs(format!(
            "最多保存 {MAX_SETS} 套快捷键"
        )));
    }
    sets.insert(name.into(), Value::Object(set));
    session.set_preference(SETS_KEY, Value::Object(sets))
}

/// 换上一套。原来那套没存过就先留下，免得改了半天的键位一换就没了。
fn switch(session: &mut Session, set: Map<String, Value>) -> Result<Option<String>, CommandError> {
    let mut kept = None;
    let mut sets = object(session, SETS_KEY);
    if current(session).is_none() {
        if sets.len() >= MAX_SETS {
            return Err(CommandError::BadArgs(format!(
                "最多保存 {MAX_SETS} 套快捷键"
            )));
        }
        let mut name = KEPT.to_string();
        let mut n = 1;
        while sets.contains_key(&name) {
            n += 1;
            name = format!("{KEPT} {n}");
        }
        sets.insert(name.clone(), Value::Object(object(session, SHORTCUTS_KEY)));
        kept = Some(name);
    }
    session.update_preferences(|prefs| {
        if kept.is_some() {
            prefs.insert(SETS_KEY.into(), Value::Object(sets));
        }
        prefs.insert(SHORTCUTS_KEY.into(), Value::Object(set));
    })?;
    Ok(kept)
}

fn new_name(args: &Args) -> Result<&str, CommandError> {
    let name = text(args, "name").map(str::trim).unwrap_or_default();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(CommandError::BadArgs(
            "请给这套快捷键起个名字，最多 60 字".into(),
        ));
    }
    if PRESETS.iter().any(|p| p.0 == name || p.1 == name) {
        return Err(CommandError::BadArgs("这个名字是自带的，请换一个".into()));
    }
    Ok(name)
}

fn file(args: &Args) -> Result<&Path, CommandError> {
    let path = text(args, "path").filter(|p| !p.is_empty());
    path.map(Path::new)
        .ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))
}

pub(super) fn shortcut_sets(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut extra = Map::new();
    match text(args, "action").unwrap_or("list") {
        "list" => {}
        "apply" => {
            let name = text(args, "name").unwrap_or_default();
            let own = || object(session, SETS_KEY).get(name)?.as_object().cloned();
            let set = preset(name)
                .or_else(own)
                .ok_or_else(|| CommandError::BadArgs(format!("没有叫「{name}」的快捷键方案")))?;
            if let Some(kept) = switch(session, set)? {
                extra.insert("keptAs".into(), json!(kept));
            }
        }
        "save" => {
            let name = new_name(args)?;
            let now = object(session, SHORTCUTS_KEY);
            save(session, name, now)?;
        }
        "delete" => {
            let name = text(args, "name").unwrap_or_default();
            let mut sets = object(session, SETS_KEY);
            if sets.shift_remove(name).is_none() {
                return Err(CommandError::BadArgs(format!(
                    "没有叫「{name}」的快捷键方案"
                )));
            }
            session.set_preference(SETS_KEY, Value::Object(sets))?;
        }
        "export" => {
            let path = file(args)?;
            let content = json!({ "ramoShortcuts": 1, "keys": object(session, SHORTCUTS_KEY) });
            let bytes = serde_json::to_vec_pretty(&content)
                .map_err(|e| CommandError::Internal(e.to_string()))?;
            write_export(path, &bytes, flag(args, "overwrite") == Some(true))?;
            extra.insert("path".into(), json!(path.display().to_string()));
        }
        "import" => {
            let (set, skipped) = read(file(args)?)?;
            if let Some(kept) = switch(session, set)? {
                extra.insert("keptAs".into(), json!(kept));
            }
            extra.insert("skipped".into(), json!(skipped));
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "未知动作 {other}，可用：list/apply/save/delete/export/import"
            )));
        }
    }
    let mut result = state(session);
    if let Some(map) = result.as_object_mut() {
        map.extend(extra);
    }
    Ok(result)
}

/// 读导出的文件。命令不认识、键位写错的跳过并列出来。
fn read(path: &Path) -> Result<(Map<String, Value>, Vec<String>), CommandError> {
    let bytes = super::import_ext::read_bounded(path)?;
    let bad = || CommandError::BadArgs("这不是千枝导出的快捷键文件".into());
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    if value["ramoShortcuts"] != 1 {
        return Err(bad());
    }
    let mut used = std::collections::HashSet::new();
    let keys = value.get("keys");
    let keys = keys.and_then(Value::as_object).ok_or_else(bad)?;
    let (mut set, mut skipped) = (Map::new(), Vec::new());
    for (command, key) in keys {
        let known = mm_catalog::items().iter().any(|i| i.id == command);
        if known && let Some(binding) = key.as_str().and_then(canonical_shortcut) {
            if !used.insert(binding) {
                return Err(bad());
            }
            set.insert(command.clone(), key.clone());
        } else {
            skipped.push(command.clone());
        }
    }
    if !keys.is_empty() && set.is_empty() {
        return Err(bad());
    }
    Ok((set, skipped))
}
