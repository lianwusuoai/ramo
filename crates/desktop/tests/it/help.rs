//! 查找功能、第一次使用的引导、报告问题、接入 AI 助手。

use super::*;
use mm_session::Launch;

fn plain() -> Harness<'static, App> {
    harness_with(App::new(
        Session::blank_seeded(9),
        Box::new(FakeDialogs {
            open: None,
            save: None,
        }),
    ))
}

#[test]
fn a_feature_is_found_by_pinyin_initials_and_runs_on_enter() {
    let mut h = plain();
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::K,
    );
    h.run();
    h.event(egui::Event::Text("gxsm".into()));
    h.run();
    assert!(h.query_by_label("报告问题…").is_none(), "对不上的不列");
    h.key_press(egui::Key::Enter);
    h.run();
    h.get_by_label("更新说明");
    h.get_by_label(mm_session::display_version());
    h.get_by_label("• 应用内支持检查更新并一键在线升级，下载后自动按 SHA-256 校验");
    h.get_by_label("知道了").click();
    h.run();
    assert!(h.query_by_label("知道了").is_none());

    // 查找时按回车只选功能，不会在画布上加主题。
    let topics = topic_count(&h);
    h.state_mut().perform(Action::FindCommand);
    h.run();
    h.event(egui::Event::Text("没有这种功能".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.key_press(egui::Key::Tab);
    h.run();
    assert_eq!(topic_count(&h), topics);
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("没有这个功能，或现在不能用").is_none());
}

#[test]
fn the_first_launch_offers_a_starter_map_and_updates_are_announced_once() {
    let dir = std::env::temp_dir().join(format!("mm-help-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let prefs = dir.join("preferences.json");
    let note = |version| {
        let mut s = Session::blank_seeded(1);
        s.load_preferences(prefs.clone()).unwrap();
        s.note_launch(version)
    };
    assert_eq!(note("0.16.0"), Launch::First);
    assert_eq!(note("0.16.0"), Launch::Same);
    assert_eq!(note("0.17.0"), Launch::Updated);
    assert_eq!(note("0.17.0"), Launch::Same);
    std::fs::remove_dir_all(&dir).unwrap();

    let mut h = plain();
    h.state_mut().perform(Action::OpenHome);
    h.state_mut().show_welcome_for_test();
    h.run();
    h.get_by_label("看入门导图").click();
    h.run();
    let doc = h.state().session().doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap();
    assert_eq!(root.title_str(), "千枝入门");
    assert!(h.query_by_label("看入门导图").is_none());
}

#[test]
fn a_problem_report_shows_what_would_be_shared_and_leaves_out_the_file() {
    let mut app = App::new(
        Session::blank_seeded(9),
        Box::new(FakeDialogs {
            open: None,
            save: None,
        }),
    );
    let log = std::env::temp_dir().join(format!("mm-crash-{}.log", std::process::id()));
    std::fs::write(&log, "0.17 · canvas.rs:12\n越界\n").unwrap();
    app.greet(Some(log.clone()));
    let mut h = harness_with(app);
    h.state_mut().perform(Action::ReportProblem);
    h.run();
    let shown = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .value()
        .unwrap_or_default();
    std::fs::remove_file(&log).unwrap();
    assert!(shown.contains("canvas.rs:12"), "{shown}");
    assert!(shown.contains(mm_session::display_version()));
    assert!(!shown.contains("中心主题"), "导图内容不能进报告");
}

pub(crate) fn topic_count(h: &Harness<'_, App>) -> usize {
    let doc = h.state().session().doc();
    doc.walk(doc.sheets()[0].root).count()
}

/// 设置文件坏了：恢复默认、说清楚原文件在哪，之后的设置要能存住。
#[test]
fn a_damaged_settings_file_is_set_aside_and_settings_work_again() {
    let dir = std::env::temp_dir().join(format!("ramo-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prefs = dir.join("preferences.json");
    std::fs::write(&prefs, "{\"appearance\":\"da").unwrap();
    let mut h = plain();
    let app = h.state_mut();
    app.load_preferences(prefs.clone());
    let told = app.status().unwrap_or_default().to_owned();
    assert!(told.contains("damaged-1.json"), "{told}");
    let kept = std::fs::read_to_string(dir.join("preferences.damaged-1.json")).unwrap();
    assert_eq!(kept, "{\"appearance\":\"da");
    let mut s = Session::blank();
    s.load_preferences(prefs.clone()).unwrap();
    let args = serde_json::json!({"mode": "dark"});
    s.run("pref.appearance", args.as_object().unwrap()).unwrap();
    app.load_preferences(prefs);
    assert_eq!(app.session().appearance(), "dark");
    std::fs::remove_dir_all(&dir).unwrap();
}
