//! 画布过滤：留下哪些主题，藏起来的不能被选中或删掉。

use super::*;
use serde_json::{Value, json};

fn run(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let out = h
        .state_mut()
        .run_for_agent(id, args.as_object().unwrap())
        .unwrap();
    h.run();
    out
}

/// 根下面：甲（急；下级 a1、a2 急），乙（下级 b1），丙。甲折叠着。
fn map() -> (Harness<'static, App>, impl Fn(&str) -> String) {
    let mut session = Session::blank_seeded(9);
    let top = session.doc().sheets()[0].root;
    let top = session.doc().topic(top).unwrap().id.clone();
    let mut ids = std::collections::HashMap::from([("根", top)]);
    for (parent, title, urgent) in [
        ("根", "甲", true),
        ("根", "乙", false),
        ("根", "丙", false),
        ("甲", "a1", false),
        ("甲", "a2", true),
        ("乙", "b1", false),
    ] {
        let mut run = |id: &str, args: Value| session.run(id, args.as_object().unwrap()).unwrap();
        let args = json!({"parent": ids[parent], "title": title});
        let id = run("topic.addChild", args)["id"]
            .as_str()
            .unwrap()
            .to_owned();
        if urgent {
            run("insert.label", json!({"topic": id, "label": "急"}));
        }
        ids.insert(title, id);
    }
    let args = json!({"topic": ids["甲"], "folded": true});
    session
        .run("topic.setFolded", args.as_object().unwrap())
        .unwrap();
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    h.run();
    (h, move |title| ids[title].clone())
}

/// 画布上有哪些主题。
fn seen(h: &Harness<'_, App>) -> Vec<String> {
    let app = h.state();
    let doc = app.session().doc();
    let nodes = &app.layout().unwrap().nodes;
    nodes
        .iter()
        .map(|n| doc.topic(n.topic).unwrap().title_str().to_owned())
        .collect()
}

const URGENT: &str = r#"{"when": "label", "value": "急"}"#;

fn urgent(h: &mut Harness<'_, App>) {
    run(h, "view.filter", serde_json::from_str(URGENT).unwrap());
}

#[test]
fn filtered_canvas_keeps_what_is_being_worked_on() {
    let (mut h, id) = map();
    let top = h.state().session().doc().sheets()[0].root;
    let top = h
        .state()
        .session()
        .doc()
        .topic(top)
        .unwrap()
        .title_str()
        .to_owned();
    h.state_mut().select(Some(&id("丙")));
    urgent(&mut h);
    assert_eq!(
        seen(&h),
        [&top, "甲", "a2", "丙"],
        "选中的留着，折叠的展开给看"
    );
    h.state_mut().select(None);
    h.run();
    assert_eq!(seen(&h), [&top, "甲", "a2"]);

    // 正在编辑的改得不符合条件，也不会当场消失。
    h.state_mut().select(Some(&id("a2")));
    let args = json!({"topic": id("a2")});
    run(&mut h, "edit.removeLabel", args);
    assert!(seen(&h).contains(&"a2".to_owned()));

    // 新建的主题不符合条件，写完再点别处也还在，换了条件才走。
    h.state_mut().select(Some(&id("甲")));
    h.state_mut().perform(Action::AddChild);
    h.run();
    h.event(egui::Event::Text("新的".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.state_mut().select(None);
    h.run();
    assert!(seen(&h).contains(&"新的".to_owned()));
    run(
        &mut h,
        "view.filter",
        json!({"when": "titleIs", "value": "乙"}),
    );
    assert_eq!(seen(&h), [&top, "乙"]);
    run(&mut h, "view.filter", json!({"clear": true}));
    assert!(seen(&h).contains(&"b1".to_owned()));
}

#[test]
fn hidden_topics_are_neither_selected_nor_deleted() {
    let (mut h, id) = map();
    urgent(&mut h);
    h.state_mut().perform(Action::SelectAll);
    h.run();
    assert_eq!(h.state().selection_count(), 3, "只选看得见的");
    assert!(!seen(&h).contains(&"丙".to_owned()), "没有因为全选露出来");
    // 往下找不到看不见的乙、丙。
    let args = json!({"topic": id("甲"), "direction": "down"});
    assert_eq!(run(&mut h, "select.navigate", args)["focus"], id("甲"));

    let before = h.state().session().doc().clone();
    h.state_mut().select(Some(&id("甲")));
    h.run();
    for action in [Action::Delete, Action::Cut] {
        h.state_mut().perform(action);
        h.run();
        assert!(h.state().session().doc().content_eq(&before));
        assert!(h.state().status().unwrap().contains("1 个主题被过滤藏起来"));
    }
    // 下级都看得见就能删，删完选中的是看得见的邻居。
    h.state_mut().select(Some(&id("a2")));
    h.state_mut().perform(Action::Delete);
    h.run();
    assert!(h.state().session().doc().find(&id("a2")).is_none());
    assert_eq!(h.state().selected(), Some(id("甲").as_str()));

    // 过滤之前多选的，藏起来以后不再算选中。
    run(&mut h, "view.filter", json!({"clear": true}));
    h.state_mut().perform(Action::SelectAll);
    h.run();
    urgent(&mut h);
    assert_eq!(h.state().selection_count(), 2);
}

#[test]
fn the_panel_filters_by_clicking_and_remembers_what_is_collapsed() {
    let (mut h, _) = map();
    run(&mut h, "view.navPanel.filter", json!({"enabled": true}));
    h.get_by_label("急 2").click();
    h.run();
    h.run();
    h.get_by_label("匹配 2 个主题");
    assert_eq!(seen(&h).len(), 3);
    h.get_by_label("其余变淡").click();
    h.run();
    h.run();
    assert!(seen(&h).contains(&"丙".to_owned()), "变淡时都还在");
    h.get_by_label("全部选中").click();
    h.run();
    assert_eq!(h.state().selection_count(), 2);
    h.get_by_label("标签").click();
    h.run();
    h.run();
    let kept = run(&mut h, "view.navPanel.filter", json!({"enabled": true}));
    assert_eq!(kept["closed"], json!(["labels"]));
    h.get_by_label("清除过滤").click();
    h.run();
    assert!(h.state().session().view().filter.is_none());
}

#[test]
fn recent_changes_are_listed_and_the_status_bar_tells_when() {
    let (mut h, id) = map();
    run(&mut h, "view.navPanel.filter", json!({"enabled": true}));
    h.get_by_label("过去 24 小时内改过");
    h.get_by_label("7 天内改过");
    h.get_by_label("b1").click();
    h.run();
    h.run();
    assert_eq!(h.state().selected(), Some(id("b1").as_str()));
    h.get_by_label("创建时间 刚刚 · 修改时间 刚刚");
}
