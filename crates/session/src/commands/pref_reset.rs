//! `pref.reset`：一项设置恢复默认，或者全部恢复（F优73）。
//!
//! 只管「偏好设置」里的开关和选项；快捷键、日历、自建风格、学过的词是用户做出来的
//! 内容，不在这里清掉。

use super::{Args, CommandError, flag, text};
use crate::Session;
use serde_json::{Value, json};

/// 命令、存储键、默认值（写成 JSON，没有存就是默认）。
const SETTINGS: &[(&str, &str, &str)] = &[
    ("pref.language", "language", "\"auto\""),
    ("pref.appearance", "appearance", "\"auto\""),
    ("pref.floatingToolbar", "floatingToolbar", "\"always\""),
    ("pref.defaultZoom", "defaultZoom", "100"),
    ("pref.guideline", "guideline", "false"),
    ("pref.addTopicButton", "addTopicButton", "true"),
    ("pref.autoSave", "autoSave", "false"),
    ("pref.updateReminder", "updateReminder", "true"),
    ("pref.lastTheme", super::look::LAST_THEME, "false"),
    (
        "pref.themeChangeAction",
        "themeChangeAction",
        "\"keepCustom\"",
    ),
    ("pref.cjkFont", "cjkFont", "null"),
    ("pref.markdownTitles", "markdownTitles", "false"),
    ("pref.spellCheck", "spellCheck", "true"),
    ("pref.quickEntryAtLogin", "quickEntryAtLogin", "false"),
    ("pref.quickHotkey", "quickHotkey", "false"),
];

impl Session {
    /// 这项设置是不是改过，不是默认值了。
    pub fn setting_changed(&self, command: &str) -> bool {
        // 「沿用上次」和「指定风格」是同一个三选一控件，恢复默认须同时关掉。
        if command == "pref.lastTheme"
            && self
                .preference(super::look::DEFAULT_FOR_NEW)
                .is_some_and(|v| v["enabled"] == true)
        {
            return true;
        }
        let found = SETTINGS.iter().find(|s| s.0 == command);
        found.is_some_and(|(_, key, default)| {
            let now = self.preference(key).filter(|v| !v.is_null());
            now.is_some_and(|now| match now {
                Value::String(s) => s != default.trim_matches('"'),
                Value::Bool(b) => *b != (*default == "true"),
                Value::Number(n) => n.as_u64() != default.parse().ok(),
                _ => true,
            })
        })
    }
}

pub(super) fn reset(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let wanted = text(args, "setting");
    let all = flag(args, "all") == Some(true);
    if wanted.is_some() && all {
        return Err(CommandError::BadArgs("setting 和 all 只能给一个".into()));
    }
    if let Some(id) = wanted
        && !SETTINGS.iter().any(|s| s.0 == id)
    {
        let known: Vec<&str> = SETTINGS.iter().map(|s| s.0).collect();
        return Err(CommandError::BadArgs(format!(
            "没有这项设置：{id}。可用：{}",
            known.join("、")
        )));
    }
    let mut done = Vec::new();
    let mut keys = Vec::new();
    for (id, key, _) in SETTINGS {
        if (all || wanted == Some(*id)) && session.setting_changed(id) {
            keys.push(*key);
            if *id == "pref.lastTheme" {
                keys.push(super::look::DEFAULT_FOR_NEW);
            }
            done.push(*id);
        }
    }
    if !keys.is_empty() {
        session.update_preferences(|prefs| {
            for key in keys {
                prefs.shift_remove(key);
            }
        })?;
    }
    let changed: Vec<&str> = SETTINGS
        .iter()
        .map(|s| s.0)
        .filter(|id| session.setting_changed(id))
        .collect();
    Ok(json!({ "reset": done, "changed": changed }))
}
