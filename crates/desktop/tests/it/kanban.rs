//! 看板窗口：拖卡片换列、在列里加任务。

use super::*;
use serde_json::json;

#[test]
fn dragging_a_card_to_another_column_and_adding_one_in_place() {
    let mut session = Session::blank_seeded(7);
    let root = session
        .doc()
        .topic(session.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    let mut run =
        |id: &str, args: serde_json::Value| session.run(id, args.as_object().unwrap()).unwrap();
    let id = run("topic.addChild", json!({"parent": root, "title": "写稿"}))["id"].clone();
    run("insert.todo", json!({"topic": id}));
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    h.state_mut().perform(Action::Kanban);
    h.run();
    let from = h.get_by_label("卡片 写稿").rect().center();
    let to = h.get_by_label("在「进行中」里加任务").rect().center() + egui::vec2(-60.0, 60.0);
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(12.0, 6.0));
    h.run();
    h.hover_at(to);
    h.run();
    h.drop_at(to);
    h.run();
    let column = |h: &mut Harness<'_, App>, id: &str| {
        let v = h
            .state_mut()
            .run_for_agent("kanban.open", json!({"enabled": true}).as_object().unwrap())
            .unwrap();
        v["columns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()["cards"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(column(&mut h, "doing"), 1);
    h.get_by_label("在「已完成」里加任务").click();
    h.run();
    h.run();
    h.event(egui::Event::Text("交稿".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(column(&mut h, "done"), 1);
    h.get_by_label("卡片 交稿");
    h.state_mut().perform(Action::Kanban);
    h.run();
    assert!(h.query_by_label("卡片 写稿").is_none());
}
