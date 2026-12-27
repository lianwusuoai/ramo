//! 同步主题、花费工时合计、按条件变样式。

use crate::*;

fn titles(s: &Session, parent: &str) -> Vec<String> {
    let doc = s.doc();
    doc.topic(doc.find(parent).unwrap())
        .unwrap()
        .children()
        .iter()
        .map(|k| doc.topic(*k).unwrap().title_str().to_owned())
        .collect()
}

fn child(s: &Session, parent: &str, at: usize) -> String {
    let doc = s.doc();
    let key = doc.topic(doc.find(parent).unwrap()).unwrap().children()[at];
    doc.topic(key).unwrap().id.clone()
}

fn synced(s: &Session, id: &str) -> bool {
    let doc = s.doc();
    let topic = doc.topic(doc.find(id).unwrap()).unwrap();
    mm_layout::numbers::sync_group(&topic.extra).is_some()
}

/// 甲（下级：一、二）和它在「别处」下面的同步副本。
fn pair() -> (Session, String, String, String) {
    let mut s = Session::blank_seeded(4);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "一");
    add(&mut s, &a, "二");
    let place = add(&mut s, &r, "别处");
    ok(&mut s, "edit.copy", json!({"topic": a}));
    let b = ok(&mut s, "sync.clone", json!({"parent": place}))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (s, a, b, r)
}

#[test]
fn editing_any_copy_changes_the_others_and_undoes_in_one_step() {
    let (mut s, a, b, _) = pair();
    assert_eq!(titles(&s, &b), ["一", "二"]);
    let places = ok(&mut s, "sync.places", json!({"topic": b}));
    assert_eq!(places["topics"].as_array().unwrap().len(), 2);
    assert_eq!(places["next"], json!(a));
    ok(&mut s, "topic.setTitle", json!({"topic": b, "title": "乙"}));
    ok(&mut s, "insert.note", json!({"topic": a, "text": "备注"}));
    assert_eq!(field(&s, &b, "notes"), field(&s, &a, "notes"));
    let doc = s.doc();
    assert_eq!(doc.topic(doc.find(&a).unwrap()).unwrap().title_str(), "乙");

    // 样式各管各的。
    ok(&mut s, "text.bold", json!({"topic": a, "enabled": true}));
    assert!(field(&s, &b, "style").is_none());

    let added = add(&mut s, &b, "三");
    assert_eq!(titles(&s, &a), ["一", "二", "三"]);
    // 新加的下级也继续同步。
    let twin = child(&s, &a, 2);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": twin, "title": "三三"}),
    );
    assert_eq!(titles(&s, &b), ["一", "二", "三三"]);
    ok(&mut s, "topic.moveUp", json!({"topic": added}));
    assert_eq!(titles(&s, &a), ["一", "三三", "二"]);
    let first = child(&s, &a, 0);
    ok(&mut s, "topic.delete", json!({"topic": first}));
    assert_eq!(titles(&s, &b), ["三三", "二"]);
    s.doc().check().unwrap();
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(titles(&s, &a), ["一", "三三", "二"]);
    assert_eq!(titles(&s, &b), ["一", "三三", "二"]);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(titles(&s, &a), titles(&s, &b));
    s.doc().check().unwrap();
}

#[test]
fn plain_copies_and_unlinked_copies_do_not_follow() {
    let (mut s, a, b, r) = pair();
    let copy = ok(&mut s, "edit.duplicate", json!({"topic": a}));
    let copy = copy["id"].as_str().unwrap().to_owned();
    ok(&mut s, "topic.setTitle", json!({"topic": a, "title": "新"}));
    let doc = s.doc();
    assert_eq!(
        doc.topic(doc.find(&copy).unwrap()).unwrap().title_str(),
        "甲"
    );
    ok(&mut s, "sheet.duplicate", json!({"sheet": 0}));
    ok(&mut s, "sync.unlink", json!({"topic": b}));
    assert!(!synced(&s, &a), "落单的不再算同步");
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": b, "title": "自己的"}),
    );
    let doc = s.doc();
    assert_eq!(doc.topic(doc.find(&a).unwrap()).unwrap().title_str(), "新");
    assert_eq!(titles(&s, &r).len(), 3);
}

#[test]
fn deleting_one_copy_keeps_the_other_and_nesting_is_refused() {
    let (mut s, a, b, _) = pair();
    let before = s.doc().revision();
    let args = json!({"topic": b, "parent": child(&s, &a, 0)});
    let refused = s.run("topic.move", args.as_object().unwrap());
    assert!(refused.unwrap_err().to_string().contains("自己的下级"));
    assert_eq!(titles(&s, &a), ["一", "二"]);
    assert!(s.doc().revision() >= before);
    ok(&mut s, "topic.delete", json!({"topic": b}));
    assert_eq!(titles(&s, &a), ["一", "二"]);
    assert!(!synced(&s, &a));
}

#[test]
fn moving_a_child_between_two_copies_loses_nothing() {
    let (mut s, a, b, _) = pair();
    let one = child(&s, &a, 0);
    ok(&mut s, "topic.move", json!({"topic": one, "parent": b}));
    for id in [&a, &b] {
        let have = titles(&s, id);
        assert!(have.contains(&"一".into()) && have.contains(&"二".into()));
    }
    assert_eq!(titles(&s, &a), titles(&s, &b));
}

#[test]
fn synced_topics_survive_saving() {
    let (mut s, a, b, _) = pair();
    let path = std::env::temp_dir().join(format!("mm-sync-{}.xmind", std::process::id()));
    ok(
        &mut s,
        "file.saveAs",
        json!({"path": path.to_str(), "overwrite": true}),
    );
    let mut s = Session::open(&path).unwrap();
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": a, "title": "重开后改的"}),
    );
    let doc = s.doc();
    assert_eq!(
        doc.topic(doc.find(&b).unwrap()).unwrap().title_str(),
        "重开后改的"
    );
    std::fs::remove_file(path).unwrap();
}

fn drawn(s: &Session, id: &str) -> mm_layout::Placed {
    let key = s.doc().find(id).unwrap();
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_export::FontMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    layout.nodes.into_iter().find(|n| n.topic == key).unwrap()
}

fn line(s: &Session, id: &str) -> Option<String> {
    drawn(s, id).task.map(|t| t.text)
}

#[test]
fn costs_add_up_and_a_synced_topic_counts_once() {
    let (mut s, a, b, r) = pair();
    let one = child(&s, &a, 0);
    ok(
        &mut s,
        "numbers.set",
        json!({"topic": one, "cost": 1200, "hours": 2.5}),
    );
    ok(&mut s, "numbers.set", json!({"topic": a, "cost": 0.5}));
    assert_eq!(line(&s, &one).unwrap(), "¥1,200 · 2.5h");
    assert_eq!(line(&s, &a).unwrap(), "Σ ¥1,200.5 · 2.5h");
    assert_eq!(line(&s, &b).unwrap(), "Σ ¥1,200.5 · 2.5h", "副本也有");
    assert_eq!(line(&s, &r).unwrap(), "Σ ¥1,200.5 · 2.5h", "两份只算一次");
    let report = ok(&mut s, "numbers.report", json!({}));
    assert_eq!(report["totalCost"], 1200.5);

    ok(
        &mut s,
        "numbers.display",
        json!({"currency": "$", "enabled": true}),
    );
    assert!(line(&s, &one).unwrap().starts_with("$1,200"));
    ok(&mut s, "numbers.display", json!({"enabled": false}));
    assert_eq!(line(&s, &one), None);
    ok(&mut s, "numbers.set", json!({"topic": one, "clear": true}));
    let report = ok(&mut s, "numbers.report", json!({}));
    assert_eq!(report["totalCost"], 0.5);
    assert!(
        s.run(
            "numbers.set",
            json!({"topic": one, "hours": -1}).as_object().unwrap()
        )
        .is_err()
    );
}

/// 改一个数，上级的合计要跟着变，不能沿用上一次的排版。
#[test]
fn reused_layout_matches_a_fresh_one_when_numbers_or_rules_exist() {
    let mut s = Session::blank_seeded(4);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &a, "乙");
    let c = add(&mut s, &b, "丙");
    ok(&mut s, "numbers.set", json!({"topic": c, "cost": 5}));
    ok(
        &mut s,
        "rules.add",
        json!({"when": "titleContains", "value": "急", "fill": "#FF0000"}),
    );
    let fresh = |s: &Session| {
        mm_layout::layout_sheet(
            s.doc(),
            0,
            &mm_export::FontMeasurer,
            &mm_layout::Metrics::default(),
        )
        .unwrap()
    };
    let mut kept = fresh(&s);
    for (id, args) in [
        ("topic.setTitle", json!({"topic": b, "title": "急"})),
        ("topic.delete", json!({"topic": c})),
    ] {
        let before = s.doc().revision();
        ok(&mut s, id, args);
        if kept
            .refresh_edit(s.doc(), 0, before, &mm_export::FontMeasurer)
            .is_none()
        {
            kept = fresh(&s);
        }
        assert_eq!(kept.nodes, fresh(&s).nodes);
    }
}

#[test]
fn rules_color_matching_topics_and_let_go_when_they_stop_matching() {
    let mut s = Session::blank_seeded(4);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "供应风险");
    let b = add(&mut s, &r, "普通");
    ok(
        &mut s,
        "rules.add",
        json!({"when": "titleContains", "value": "风险", "fill": "#902020"}),
    );
    ok(
        &mut s,
        "rules.add",
        json!({"when": "overdue", "borderColor": "#0000FF"}),
    );
    let red = mm_layout::Color::parse("#902020");
    assert_eq!(drawn(&s, &a).style.fill, red);
    assert_eq!(
        drawn(&s, &a).style.text_color,
        mm_layout::Color::parse("#FFFFFF").unwrap()
    );
    assert_ne!(drawn(&s, &b).style.fill, red);
    assert!(field(&s, &a, "style").is_none(), "不写进主题自己的样式");

    ok(&mut s, "insert.task", json!({"topic": b}));
    ok(
        &mut s,
        "gantt.edit",
        json!({"topic": b, "start": 86_400_000u64, "due": 2 * 86_400_000u64}),
    );
    let blue = mm_layout::Color::parse("#0000FF");
    assert_eq!(drawn(&s, &b).style.border_color, blue);
    let list = ok(&mut s, "rules.list", json!({}));
    assert_eq!(list["rules"][1]["topics"], json!([b]));
    ok(
        &mut s,
        "task.progress",
        json!({"topic": b, "progress": 100}),
    );
    assert_ne!(drawn(&s, &b).style.border_color, blue, "做完就不算逾期");

    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": a, "title": "已解决"}),
    );
    assert_ne!(drawn(&s, &a).style.fill, red);
    ok(&mut s, "rules.remove", json!({}));
    assert_eq!(ok(&mut s, "rules.list", json!({}))["rules"], json!([]));
    for bad in [
        json!({"when": "nope", "fill": "#FF0000"}),
        json!({"when": "dueWithin", "value": "很快", "fill": "#FF0000"}),
        json!({"when": "done"}),
        json!({"when": "done", "fill": "red;"}),
    ] {
        assert!(s.run("rules.add", bad.as_object().unwrap()).is_err());
    }
}

/// 规则不只变颜色：组合条件对上以后加粗、换形状、换线条、带标记，对不上就全部变回来。
#[test]
fn rules_change_shape_weight_lines_and_markers_with_combined_conditions() {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "供应风险");
    let b = add(&mut s, &r, "风险很小");
    ok(
        &mut s,
        "insert.label",
        json!({"topic": b, "label": "已处理"}),
    );
    let plain = drawn(&s, &a).style.clone();
    ok(
        &mut s,
        "rules.add",
        json!({
            "if": {"all": [
                {"when": "titleContains", "value": "风险"},
                {"not": {"when": "label", "value": "已处理"}},
            ]},
            "bold": true, "italic": true, "shape": "diamond", "borderWidth": 4,
            "borderColor": "#112233", "borderPattern": "dash", "marker": "flag-red",
        }),
    );
    let changed = drawn(&s, &a).style.clone();
    assert!(changed.bold && changed.italic);
    assert_eq!(changed.shape, mm_layout::Shape::Diamond);
    assert_eq!(changed.border_width, 4.0);
    assert_eq!(changed.border_pattern, mm_layout::LinePattern::Dash);
    assert_eq!(changed.extra_markers, ["flag-red"]);
    assert_eq!(drawn(&s, &a).markers.len(), 1, "标记画了出来");
    assert_ne!(drawn(&s, &b).style.shape, mm_layout::Shape::Diamond);
    assert!(field(&s, &a, "style").is_none(), "不写进主题自己的样式");
    assert!(field(&s, &a, "markers").is_none(), "也不写进主题自己的标记");

    ok(&mut s, "topic.setTitle", json!({"topic": a, "title": "好"}));
    assert_eq!(drawn(&s, &a).style, plain);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(drawn(&s, &a).style, changed);
    for bad in [
        json!({"when": "done", "shape": "没有这种"}),
        json!({"when": "done", "linePattern": "wavy"}),
        json!({"when": "done", "borderWidth": 99}),
        json!({"if": {"all": [{"when": "nope"}]}, "bold": true}),
        json!({"when": "fieldIs", "value": "x", "bold": true}),
    ] {
        assert!(s.run("rules.add", bad.as_object().unwrap()).is_err());
    }
}
