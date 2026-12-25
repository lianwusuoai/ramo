//! 平行方案的窗口。

use super::*;
use egui::accesskit::Role;
use serde_json::json;

fn press_button(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

#[test]
fn a_second_version_is_made_edited_switched_and_chosen() {
    let mut h = harness();
    let root = root_id(&h);
    let mut run = |id: &str, args: serde_json::Value| {
        h.state_mut()
            .run_for_agent(id, args.as_object().unwrap())
            .unwrap()
    };
    let trip = run(
        "topic.addChild",
        json!({"parent": root, "title": "周末旅行"}),
    )["id"]
        .clone();
    for (title, cost) in [("坐高铁", 800), ("住海边民宿", 1200)] {
        let id = run("topic.addChild", json!({"parent": trip, "title": title}))["id"].clone();
        run("numbers.set", json!({"topic": id, "cost": cost}));
    }
    h.state_mut().select(trip.as_str());
    h.state_mut().perform(Action::Variants);
    h.run_steps(4);
    press_button(&mut h, "照现在的再做一版");
    let before = children_of(&h, "周末旅行");
    assert_eq!(before, ["坐高铁", "住海边民宿"]);

    let train = id_by_title(&h, "坐高铁");
    h.state_mut()
        .run_for_agent(
            "topic.setTitle",
            json!({"topic": train, "title": "自己开车"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    // 选中的是方案里的内容，换掉以后窗口还在，选中退回这个主题。
    h.state_mut().select(Some(&train));
    h.run_steps(4);
    shot(&mut h, "variants");
    press_button(&mut h, "A · 换成这版");
    assert_eq!(children_of(&h, "周末旅行"), ["坐高铁", "住海边民宿"]);
    assert_eq!(h.state().selected(), trip.as_str());
    press_button(&mut h, "B · 换成这版");
    assert_eq!(children_of(&h, "周末旅行"), ["自己开车", "住海边民宿"]);

    press_button(&mut h, "B · 改名");
    type_text(&mut h, "开车");
    press(&mut h, Key::Enter);
    h.run_steps(4);
    press_button(&mut h, "B开车 · 就用这版");
    h.get_by_label("已选定");
    shot(&mut h, "variants-chosen");
    press_button(&mut h, "A · 扔掉");
    h.get_by_label("现在的内容会留作方案 A，再开一版 B 来改，随时能换回");
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "A · 换成这版");
}
