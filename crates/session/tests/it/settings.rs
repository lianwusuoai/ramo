//! 设置恢复默认、整套快捷键（F优71 F优73 F缺18）。

use super::*;

fn keys(s: &mut Session, command: &str) -> Value {
    let all = ok(s, "pref.shortcuts", json!({}));
    let items = all["items"].as_array().unwrap();
    let found = items.iter().find(|i| i["command"] == command);
    found.map_or(Value::Null, |i| i["shortcut"].clone())
}

#[test]
fn one_setting_or_all_of_them_go_back_to_default() {
    let dir = TempDir::new("pref-reset");
    let path = PathBuf::from(dir.path("preferences.json"));
    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    ok(&mut s, "pref.appearance", json!({ "mode": "dark" }));
    ok(&mut s, "pref.defaultZoom", json!({ "percent": 150 }));
    ok(&mut s, "pref.addTopicButton", json!({ "enabled": true }));
    ok(&mut s, "edit.learnWord", json!({ "word": "ramo" }));
    let seen = ok(&mut s, "pref.reset", json!({}));
    let changed = json!(["pref.appearance", "pref.defaultZoom"]);
    assert_eq!(seen["changed"], changed, "和默认值一样的不算改过");
    let one = json!({ "setting": "pref.appearance" });
    ok(&mut s, "pref.reset", one);
    assert_eq!((s.appearance(), s.default_zoom()), ("auto", 150));
    ok(&mut s, "pref.reset", json!({ "all": true }));
    let mut again = Session::blank();
    again.load_preferences(path).unwrap();
    assert_eq!(again.default_zoom(), 100);
    assert_eq!(again.learned_words(), ["ramo"], "教过的词不清掉");
    assert!(run(&mut s, "pref.reset", json!({ "setting": "没有" })).is_err());
}

#[test]
fn whole_sets_of_shortcuts_can_be_switched_saved_and_shared() {
    let dir = TempDir::new("key-sets");
    let mut s = Session::blank();
    let act = |s: &mut Session, args: Value| ok(s, "pref.shortcutSets", args);
    assert_eq!(act(&mut s, json!({}))["current"], json!("default"));
    act(&mut s, json!({ "action": "apply", "name": "freeplane" }));
    assert_eq!(keys(&mut s, "topic.addChild"), json!("Insert"));

    // 自己改过又没存的，切换时留一份，还能换回来。
    let mine = json!({ "action": "set", "command": "insert.todo", "shortcut": "F4" });
    ok(&mut s, "pref.shortcuts", mine);
    let done = act(&mut s, json!({ "action": "apply", "name": "default" }));
    assert_eq!(keys(&mut s, "topic.addChild"), json!("Tab"));
    act(&mut s, json!({ "action": "apply", "name": done["keptAs"] }));
    assert_eq!(keys(&mut s, "insert.todo"), json!("F4"));

    act(&mut s, json!({ "action": "save", "name": "我的" }));
    let file = dir.path("keys.json");
    act(&mut s, json!({ "action": "export", "path": file }));
    let mut other = Session::blank();
    act(&mut other, json!({ "action": "import", "path": file }));
    assert_eq!(keys(&mut other, "insert.todo"), json!("F4"));
    assert_eq!(act(&mut other, json!({}))["current"], json!(null));

    // 写错的跳过并说明，不是快捷键文件的拒绝。
    let mixed = json!({ "ramoShortcuts": 1, "keys": {
        "edit.undo": "乱", "no.such": "F5", "edit.redo": "F6" } });
    std::fs::write(&file, mixed.to_string()).unwrap();
    let done = act(&mut other, json!({ "action": "import", "path": file }));
    assert_eq!(done["skipped"], json!(["edit.undo", "no.such"]));
    std::fs::write(&file, "{}").unwrap();
    for bad in [
        json!({ "action": "import", "path": file }),
        json!({ "action": "save", "name": "default" }),
        json!({ "action": "apply", "name": "没有" }),
        json!({ "action": "delete", "name": "default" }),
    ] {
        assert!(run(&mut other, "pref.shortcutSets", bad).is_err());
    }
}

#[test]
fn invalid_set_versions_and_duplicate_keys_cannot_replace_user_bindings() {
    let dir = TempDir::new("key-import");
    let file = dir.path("keys.json");
    let mut s = Session::blank();
    ok(
        &mut s,
        "pref.shortcuts",
        json!({"action":"set","command":"insert.todo","shortcut":"F4"}),
    );
    for bad in [
        json!({"ramoShortcuts":2,"keys":{}}),
        json!({"ramoShortcuts":1,"keys":{"edit.undo":"F3","edit.redo":"f3"}}),
        json!({"ramoShortcuts":1,"keys":{"unknown":"F5"}}),
    ] {
        std::fs::write(&file, bad.to_string()).unwrap();
        assert!(
            run(
                &mut s,
                "pref.shortcutSets",
                json!({"action":"import","path":file})
            )
            .is_err()
        );
        assert_eq!(keys(&mut s, "insert.todo"), json!("F4"));
    }
}

#[test]
fn resetting_new_map_style_preserves_title_and_font_preferences() {
    let mut s = Session::blank_seeded(93);
    ok(&mut s, "theme.defaultForNew", json!({"enabled":true}));
    ok(&mut s, "pref.cjkFont", json!({"font":"Example"}));
    ok(&mut s, "pref.markdownTitles", json!({"enabled":true}));
    assert!(s.setting_changed("pref.lastTheme"));
    ok(&mut s, "pref.reset", json!({"setting":"pref.lastTheme"}));
    assert!(!s.setting_changed("pref.lastTheme"));
    assert!(s.setting_changed("pref.cjkFont") && s.markdown_titles());
    ok(&mut s, "pref.reset", json!({"all":true}));
    assert!(!s.setting_changed("pref.cjkFont") && !s.markdown_titles());
}

#[test]
fn export_choices_persist_independently_without_paths_or_overwrite_flags() {
    let dir = TempDir::new("export-choices");
    let path = PathBuf::from(dir.path("settings.json"));
    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    let cmd = "pref.exportChoices";
    ok(
        &mut s,
        cmd,
        json!({"command":"export.pdf","choice":"outline"}),
    );
    ok(
        &mut s,
        cmd,
        json!({"command":"export.branch","choice":"markdown"}),
    );
    assert!(
        run(
            &mut s,
            cmd,
            json!({"command":"export.zone","choice":"some/path"})
        )
        .is_err()
    );
    assert!(run(&mut s, cmd, json!({"command":"file.save","choice":"true"})).is_err());
    let mut again = Session::blank();
    again.load_preferences(path).unwrap();
    assert_eq!(
        ok(&mut again, cmd, json!({})),
        json!({"export.pdf":"outline","export.branch":"markdown"})
    );
    assert_eq!(
        ok(&mut again, cmd, json!({"command":"export.pdf","choice":""})),
        json!({"export.branch":"markdown"})
    );
}
