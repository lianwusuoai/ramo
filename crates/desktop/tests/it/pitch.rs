use super::*;

#[test]
fn test_pitch_window() {
    let mut h = harness();
    build_small_tree(&mut h);
    let expected = titles(&h);
    // 树结构：根/A/A1/B 先序

    h.state_mut().perform(Action::PitchPresent);
    h.run();

    let pitch = h.state().session().view().pitch.as_ref().unwrap();
    assert_eq!(pitch.slides.len(), 4);
    assert!(pitch.full_screen);

    let titles: Vec<&str> = pitch.slides.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, expected);

    // 渲染窗口并点击退出按钮
    h.get_by_label("退出演说").click();
    h.run();

    assert!(h.state().session().view().pitch.is_none());
}

#[test]
fn test_pitch_windowed_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::PitchWindowed);
    h.run();
    let pitch = h.state().session().view().pitch.as_ref().unwrap();
    assert!(!pitch.full_screen);
    assert_eq!(pitch.slides.len(), 4);
    h.get_by_label("退出演说").click();
    h.run();
    assert!(h.state().session().view().pitch.is_none());
}

#[test]
fn test_pitch_desktop_navigation() {
    let mut h = harness();
    build_small_tree(&mut h);

    // 触发演说动作并执行
    h.state_mut().perform(Action::PitchPresent);
    h.run();

    // 初始先序根/A/A1/B，下标 0
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 0);

    // ArrowRight 前进到 1
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 1);

    // Space 前进到 2
    press(&mut h, Key::Space);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 2);

    // ArrowDown 前进到 3
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 3);

    // 末页（3）再按 ArrowRight，停住不动
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 3);

    // 带 SHIFT 的 ArrowRight 不匹配普通导航，index 不变
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 3);
}

#[test]
fn test_desktop_pitch() {
    let mut h = harness();
    build_small_tree(&mut h);

    // 启动演说，先序根/A/A1/B，下标 0
    h.state_mut().perform(Action::PitchPresent);
    h.run();

    // 右键两次：0→1→2
    press(&mut h, egui::Key::ArrowRight);
    press(&mut h, egui::Key::ArrowRight);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 2);

    // 左方向键一次（pitch.prev）：2→1
    press(&mut h, egui::Key::ArrowLeft);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 1);

    // ArrowUp 一次（pitch.prev）：1→0
    press(&mut h, egui::Key::ArrowUp);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 0);

    // ArrowLeft 一次（pitch.prev）：首页停留 0
    press(&mut h, egui::Key::ArrowLeft);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 0);
}

#[test]
fn test_pitch_exit_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::PitchPresent);
    h.run();
    assert!(h.state().session().view().pitch.is_some());
    press(&mut h, Key::Escape);
    assert!(h.state().session().view().pitch.is_none());
    h.state_mut().perform(Action::PitchWindowed);
    h.run();
    assert!(h.state().session().view().pitch.is_some());
    press(&mut h, Key::Q);
    assert!(h.state().session().view().pitch.is_none());
}

#[test]
fn pitch_shortcuts_via_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::PitchWindowed);
    h.run();

    // Shift+/ 切换快捷键显示为真
    press_with(&mut h, Modifiers::SHIFT, Key::Slash);
    assert!(h.state().session().view().pitch.as_ref().unwrap().shortcuts);

    // ? 再次切换为假
    press(&mut h, Key::Questionmark);
    assert!(!h.state().session().view().pitch.as_ref().unwrap().shortcuts);
}

#[test]
fn test_pitch_skip_branch_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::PitchPresent);
    h.run();
    press(&mut h, Key::ArrowRight);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 3);
}

#[test]
fn test_pitch_back_parent_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::PitchWindowed);
    h.run();
    press(&mut h, Key::ArrowRight);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    // 验证当前 index 为 3
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 3);
    // 按 Shift+ArrowLeft 返回父页，验证回根 0
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    assert_eq!(h.state().session().view().pitch.as_ref().unwrap().index, 0);
}

#[test]
fn test_pitch_toggle_animation_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::PitchWindowed);
    h.run();
    press(&mut h, Key::A);
    assert!(h.state().session().view().pitch.as_ref().unwrap().animation);
    press(&mut h, Key::A);
    assert!(!h.state().session().view().pitch.as_ref().unwrap().animation);
}

/// 选了「逐条出现」，画面上只有已经出现的条目；版式和落款从面板里设。
#[test]
fn slides_show_revealed_items_and_panel_choices_apply() {
    let mut session = Session::blank_seeded(6);
    let root = session
        .doc()
        .topic(session.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    for title in ["第一条", "第二条"] {
        let args = serde_json::json!({"parent": root, "title": title});
        session
            .run("topic.addChild", args.as_object().unwrap())
            .unwrap();
    }
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    let run = |h: &mut Harness<'_, App>, id: &str, args: serde_json::Value| {
        h.state_mut()
            .run_for_agent(id, args.as_object().unwrap())
            .unwrap();
        h.run();
    };
    run(
        &mut h,
        "view.formatPanel.pitch",
        serde_json::json!({"enabled": true}),
    );
    h.get_by_label("整场演说");
    h.get_by_label("选中一个主题，可以单独设置它那一页");
    h.get_by_label("结尾总结页").click();
    h.run();
    assert!(h.state().session().view().pitch_options.summary_slide);
    run(
        &mut h,
        "pitch.delivery",
        serde_json::json!({"mode": "byBranch"}),
    );
    run(
        &mut h,
        "pitch.branding",
        serde_json::json!({"text": "某某公司"}),
    );
    run(&mut h, "pitch.presentWindowed", serde_json::json!({}));
    h.get_by_label("某某公司");
    assert!(h.query_by_label("第一条").is_none());
    h.key_press(egui::Key::Space);
    h.run();
    h.get_by_label("第一条");
    assert!(h.query_by_label("第二条").is_none());
    h.key_press(egui::Key::Space);
    h.run();
    h.get_by_label("第二条");
}
