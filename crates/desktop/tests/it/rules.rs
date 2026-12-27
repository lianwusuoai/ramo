//! 同步主题、按条件变样式、花费工时的窗口入口。

use super::*;
use serde_json::json;

fn run(h: &mut Harness<'_, App>, id: &str, args: serde_json::Value) -> serde_json::Value {
    let out = h
        .state_mut()
        .run_for_agent(id, args.as_object().unwrap())
        .unwrap();
    h.run();
    out
}

fn blank() -> (Harness<'static, App>, String, String) {
    let mut h = harness_with(App::new(
        Session::blank_seeded(9),
        Box::new(FakeDialogs::default()),
    ));
    let root = root_id(&h);
    let mut ids = ["供应风险", "普通"].map(|title| {
        run(
            &mut h,
            "topic.addChild",
            json!({"parent": root, "title": title}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let b = std::mem::take(&mut ids[1]);
    (h, std::mem::take(&mut ids[0]), b)
}

#[test]
fn a_rule_added_in_the_window_colors_topics_and_can_be_deleted() {
    let (mut h, _, _) = blank();
    h.state_mut().perform(Action::ColorRules);
    h.run();
    h.get_by_label("添加规则").click();
    h.run();
    h.get_by_label_contains("请填这个条件要比的文字");
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run();
    h.event(egui::Event::Text("风险".into()));
    h.run();
    h.get_by_label("添加规则").click();
    h.run();
    h.get_by_label("标题包含 风险");
    h.get_by_label("1 个主题");
    assert_eq!(
        run(&mut h, "rules.list", json!({}))["rules"][0]["topics"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    h.get_by_label("删除 标题包含 风险").click();
    h.run();
    assert!(h.query_by_label("标题包含 风险").is_none());
    h.get_by_label("关闭").click();
    h.run();
    assert!(h.query_by_label("添加规则").is_none());
}

#[test]
fn a_copied_topic_pastes_as_synced_and_the_menu_jumps_between_places() {
    let (mut h, a, b) = blank();
    run(&mut h, "edit.copy", json!({"topic": a}));
    let twin = run(&mut h, "sync.clone", json!({"parent": b}))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run(&mut h, "numbers.set", json!({"topic": &twin, "cost": 30}));
    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::NextPlace);
    h.run();
    assert_eq!(h.state().selected(), Some(twin.as_str()));
    h.state_mut().perform(Action::Totals);
    h.run();
    h.get_by_label("花费和工时汇总");
    assert_eq!(
        h.get_all_by_label("30").count(),
        6,
        "两份各一行，中心主题只算一次"
    );
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("花费和工时汇总").is_none());
}

#[test]
fn topic_attributes_can_be_hidden_traced_and_removed_from_the_window() {
    let (mut h, a, b) = blank();
    run(
        &mut h,
        "fields.set",
        json!({"topic":a,"name":"单价","value":17}),
    );
    run(&mut h, "formula.alias", json!({"topic":a,"name":"报价"}));
    run(
        &mut h,
        "formula.set",
        json!({"topic":b,"expr":"[报价]@单价 * 2"}),
    );
    h.state_mut().select(Some(&a));
    h.state_mut().perform(Action::Properties);
    h.run();
    h.run();
    h.get_by_label("单价   17");
    h.get_by_label("追踪公式引用").click();
    h.run();
    h.run();
    h.get_by_label("被引用 (1)");
    shot(&mut h, "properties");
    h.get_by_label("隐藏").click();
    h.run();
    h.run();
    assert!(run(&mut h, "fields.list", json!({"topic":a}))["line"].is_null());
    h.get_by_label("全部显示").click();
    h.run();
    h.run();
    assert_eq!(
        run(&mut h, "fields.list", json!({"topic":a}))["line"],
        "单价 17"
    );
    h.get_by_label("删除").click();
    h.run();
    h.run();
    assert_eq!(
        run(&mut h, "fields.list", json!({"topic":a}))["fields"],
        json!([])
    );
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(
        run(&mut h, "fields.list", json!({"topic":a}))["line"],
        "单价 17"
    );
}

#[test]
fn label_book_lists_groups_and_filters_by_parent() {
    let (mut h, a, _) = blank();
    run(&mut h, "insert.label", json!({"topic":a,"label":"设计"}));
    run(
        &mut h,
        "label.configure",
        json!({"label":"设计","group":"项目/阶段","fill":"#487ECC"}),
    );
    h.state_mut().perform(Action::LabelBook);
    h.run();
    h.run();
    h.get_by_label("项目/阶段 · 1");
    assert!(
        h.get_by_label("保存").rect().bottom()
            < h.get_by_label("分类路径，用 / 分层，留空移出分类")
                .rect()
                .bottom()
    );
    shot(&mut h, "label-book");
    h.get_by_label("项目 · 1").click();
    h.run();
    h.run();
    assert!(h.state().session().view().filter.is_some());
    assert_eq!(h.state().layout().unwrap().nodes.len(), 2);
}

#[test]
fn replay_a_marker_on_another_selected_topic() {
    let (mut h, a, b) = blank();
    h.state_mut().select(Some(&a));
    h.state_mut().perform(Action::RecordSteps);
    h.state_mut().perform(Action::MarkerPanel);
    h.run_steps(3);
    h.get_by_label("priority-1").click();
    h.run_steps(3);
    h.state_mut().perform(Action::RecordSteps);
    h.state_mut().select(Some(&b));
    h.state_mut().perform(Action::RunSteps);
    h.run_steps(4);
    let marker = |h: &Harness<'_, App>| {
        let d = h.state().session().doc();
        d.topic(d.find(&b).unwrap())
            .unwrap()
            .extra
            .get("markers")
            .cloned()
    };
    assert_eq!(marker(&h), Some(json!([{"markerId":"priority-1"}])));
    shot(&mut h, "repeat-steps");
    h.state_mut().perform(Action::Undo);
    h.run_steps(3);
    assert!(marker(&h).is_none());
    h.state_mut().select(Some(&b));
    h.state_mut().perform(Action::RepeatStep);
    h.run_steps(3);
    assert_eq!(marker(&h), Some(json!([{"markerId":"priority-1"}])));
}
