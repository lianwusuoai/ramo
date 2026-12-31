use super::*;

#[test]
fn window_management_and_quick_entry_commands() {
    let mut s = Session::blank_seeded(91);

    let tile = ok(&mut s, "window.tile", json!({ "mode": "left" }));
    assert_eq!(tile["mode"], "left");
    assert_eq!(tile["fullScreen"], false);
    assert!(run(&mut s, "window.tile", json!({ "mode": "diagonal" })).is_err());

    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(s.tabs().count(), 3);

    let sw = ok(&mut s, "window.switch", json!({ "index": 1 }));
    assert_eq!(sw["active"], 1);
    let sw_next = ok(&mut s, "window.switch", json!({ "direction": "next" }));
    assert_eq!(sw_next["active"], 2);
    assert!(run(&mut s, "window.switch", json!({ "index": 99 })).is_err());

    let detach = ok(
        &mut s,
        "window.tabMenu",
        json!({ "action": "moveToNewWindow" }),
    );
    assert_eq!(detach["windowRequested"], true);

    let closed_others = ok(
        &mut s,
        "window.tabMenu",
        json!({ "action": "closeOthers", "index": 1 }),
    );
    assert_eq!(closed_others["closedCount"], 2);
    assert_eq!(s.tabs().count(), 1);

    let qe = ok(
        &mut s,
        "app.openQuickEntry",
        json!({ "enabled": true, "draft": "灵感记录" }),
    );
    assert_eq!(qe["open"], true);
    assert_eq!(qe["draft"], "灵感记录");
    let qe_off = ok(&mut s, "app.openQuickEntry", json!({}));
    assert_eq!(qe_off["open"], false);
    assert!(!s.is_dirty());
}

#[test]
fn general_preferences_validate_and_persist() {
    let mut s = Session::blank_seeded(92);

    assert_eq!(
        ok(&mut s, "pref.toolbarEffect", json!({ "effect": "blur" }))["effect"],
        "blur"
    );
    assert!(run(&mut s, "pref.toolbarEffect", json!({ "effect": "neon" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.language", json!({ "language": "zh-CN" }))["language"],
        "zh-CN"
    );
    assert!(run(&mut s, "pref.language", json!({ "language": "klingon" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.weekStart", json!({ "day": "monday" }))["day"],
        "monday"
    );
    assert!(run(&mut s, "pref.weekStart", json!({ "day": "funday" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.autoOpenAgent", json!({ "enabled": true }))["enabled"],
        true
    );
    assert_eq!(
        ok(&mut s, "pref.autoOpenAgent", json!({}))["enabled"],
        false
    );

    assert_eq!(
        ok(&mut s, "pref.spellCheck", json!({ "enabled": false }))["enabled"],
        false
    );
    assert_eq!(ok(&mut s, "pref.spellCheck", json!({}))["enabled"], true);
    assert!(!s.is_dirty());
}

#[test]
fn language_only_names_new_content_and_respects_explicit_titles() {
    let mut s = Session::blank_seeded(55);
    let before = s.doc().revision();
    ok(&mut s, "pref.language", json!({"language":"en"}));
    assert_eq!(s.doc().revision(), before);
    let root_title = |s: &Session| {
        s.doc()
            .topic(s.doc().sheets()[0].root)
            .unwrap()
            .title_str()
            .to_owned()
    };
    assert_eq!(root_title(&s), "中心主题");
    ok(&mut s, "file.new", json!({}));
    assert_eq!(root_title(&s), "Central Topic");
    assert_eq!(s.doc().sheets()[0].title.as_deref(), Some("Sheet 1"));
    assert!(!s.is_dirty());
    let id = root(&mut s, 0);
    ok(&mut s, "topic.addChild", json!({"parent":id}));
    ok(
        &mut s,
        "topic.addChild",
        json!({"parent":id,"title":"文件"}),
    );
    let topics = |s: &Session| {
        s.doc()
            .walk(s.doc().sheets()[0].root)
            .map(|key| s.doc().topic(key).unwrap().title_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(topics(&s), ["Central Topic", "Main Topic 1", "文件"]);
    ok(&mut s, "pref.language", json!({"language":"ja"}));
    assert_eq!(topics(&s), ["Central Topic", "Main Topic 1", "文件"]);
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(root_title(&s), "中心トピック");
    ok(&mut s, "file.newFromTemplate", json!({"template":"blank"}));
    assert_eq!(
        topics(&s),
        ["中心トピック", "メイントピック 1", "メイントピック 2"]
    );
}

#[test]
fn tab_bar_close_right_checks_only_the_affected_tabs_before_closing_any() {
    let mut s = Session::blank_seeded(97);
    let left = root(&mut s, 0);
    add(&mut s, &left, "保留左边");
    ok(&mut s, "file.newTab", json!({}));
    let keep = root(&mut s, 0);
    ok(&mut s, "file.newTab", json!({}));
    let right = root(&mut s, 0);
    add(&mut s, &right, "右边未保存");
    ok(&mut s, "file.newTab", json!({}));
    let args = json!({"action":"closeRight","index":1});
    let result = ok(&mut s, "window.tabMenu", args.clone());
    assert_eq!(result["needsConfirmation"], true);
    assert_eq!(s.tabs().count(), 4);
    let result = ok(
        &mut s,
        "window.tabMenu",
        json!({"action":"closeRight","index":1,"discardChanges":true}),
    );
    assert_eq!(result["closedCount"], 2);
    assert_eq!(s.tabs().count(), 2);
    assert_eq!(root(&mut s, 0), keep);
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(ok(&mut s, "window.tabMenu", args)["closedCount"], 1);
    ok(&mut s, "window.prevTab", json!({}));
    assert_eq!(root(&mut s, 0), left);
    assert!(s.is_dirty());
}
