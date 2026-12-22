//! 看板：列从任务和标签现算，移动卡片就是改任务。

use crate::*;

fn cards(v: &Value, column: &str) -> Vec<String> {
    v["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == column)
        .map(|c| c["cards"].as_array().unwrap().clone())
        .unwrap_or_default()
        .iter()
        .map(|c| c["title"].as_str().unwrap().to_owned())
        .collect()
}

fn board(s: &mut Session, by: &str) -> Value {
    ok(s, "kanban.open", json!({"enabled": true, "by": by}))
}

#[test]
fn moving_a_card_changes_the_task_and_undoes() {
    let mut s = Session::blank_seeded(8);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "写稿");
    add(&mut s, &r, "不是任务");
    ok(&mut s, "insert.todo", json!({"topic": a}));
    assert_eq!(cards(&board(&mut s, "status"), "todo"), ["写稿"]);
    for (column, done) in [("doing", false), ("done", true), ("cancelled", false)] {
        ok(
            &mut s,
            "kanban.move",
            json!({"topic": a, "column": column, "by": "status"}),
        );
        let v = board(&mut s, "status");
        assert_eq!(cards(&v, column), ["写稿"], "{column}");
        let task = &field(&s, &a, "extensions").unwrap()[0]["content"];
        assert_eq!(task["status"] == "done", done);
    }
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(cards(&board(&mut s, "status"), "done"), ["写稿"]);

    ok(
        &mut s,
        "kanban.move",
        json!({"topic": a, "column": "5", "by": "priority"}),
    );
    let v = board(&mut s, "priority");
    let order: Vec<&str> = v["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["1", "2", "3", "5", "none"]);
    let made = ok(
        &mut s,
        "kanban.add",
        json!({"title": "校对", "column": "2", "by": "priority"}),
    );
    assert_eq!(cards(&board(&mut s, "priority"), "2"), ["校对"]);
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        s.doc().find(made["id"].as_str().unwrap()).is_none(),
        "一步撤销"
    );
    let bad = json!({"topic": a, "column": "以后", "by": "status"});
    assert!(s.run("kanban.move", bad.as_object().unwrap()).is_err());
}

#[test]
fn a_topic_with_two_labels_keeps_the_other_one_when_moved() {
    let mut s = Session::blank_seeded(8);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "首页");
    ok(&mut s, "insert.label", json!({"topic": a, "label": "设计"}));
    ok(&mut s, "insert.label", json!({"topic": a, "label": "急"}));
    let v = board(&mut s, "label");
    assert_eq!(cards(&v, "设计"), ["首页"]);
    assert_eq!(cards(&v, "急"), ["首页"]);
    ok(
        &mut s,
        "kanban.move",
        json!({"topic": a, "column": "开发", "from": "设计"}),
    );
    let mut labels: Vec<String> = field(&s, &a, "labels")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_owned())
        .collect();
    labels.sort();
    assert_eq!(labels, ["开发", "急"]);
}
