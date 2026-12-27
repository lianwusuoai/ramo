use crate::*;

#[test]
fn groups_sort_and_filter_by_ancestor_and_keep_labels() {
    let mut s = Session::blank_seeded(95);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    for (topic, label) in [(&a, "A"), (&a, "C"), (&b, "C"), (&b, "B")] {
        ok(&mut s, "insert.label", json!({"topic":topic,"label":label}));
    }
    let before = s.doc().clone();
    ok(
        &mut s,
        "label.configure",
        json!({"label":"A","group":"Alpha"}),
    );
    ok(
        &mut s,
        "label.configure",
        json!({"label":"C","group":"Zulu/Design","fill":"#000000","order":"count"}),
    );
    let rows = ok(&mut s, "label.report", json!({}));
    assert_eq!(
        rows["groups"],
        json!([["Zulu", 2], ["Zulu/Design", 2], ["Alpha", 1]])
    );
    assert_eq!(rows["labels"][0]["label"], "C");
    assert_eq!(
        ok(
            &mut s,
            "view.filter",
            json!({"when":"labelIn","value":"Zulu"})
        )["topics"],
        json!([a, b])
    );
    ok(
        &mut s,
        "label.configure",
        json!({"label":"C","group":"Alpha","order":"name","text":"#FFF1CC"}),
    );
    let report = ok(&mut s, "label.report", json!({}));
    assert_eq!(report["groups"], json!([["Alpha", 3]]));
    assert_eq!(report["labels"][0]["label"], "A");
    let at = |s: &Session| {
        let map = mm_layout::layout_only(
            s.doc(),
            0,
            None,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
            None,
            None,
        )
        .unwrap();
        mm_layout::Backdrop::new(&map, map.background).label("C", (0., 0.))
    };
    assert_eq!(at(&s).0, mm_layout::Color::parse("#000000"));
    assert_eq!(Some(at(&s).1), mm_layout::Color::parse("#FFF1CC"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(at(&s).1, mm_layout::Color::WHITE);
    for _ in 0..2 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert!(s.doc().content_eq(&before));
}

#[test]
fn marker_rollup_toggle_never_writes_to_parent_topics() {
    let mut s = Session::blank_seeded(90);
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "子主题");
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":child,"marker":"flag-red"}),
    );
    let before = s.doc().clone();
    assert_eq!(ok(&mut s, "marker.rollup", json!({}))["enabled"], true);
    assert!(field(&s, &r, "markers").is_none());
    assert_eq!(
        ok(&mut s, "marker.rollup", json!({"enabled":true}))["changed"],
        false
    );
    assert_eq!(ok(&mut s, "marker.rollup", json!({}))["enabled"], false);
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
}

#[test]
fn recorded_steps_retarget_and_undo_as_a_group_without_recording_titles() {
    let mut s = Session::blank_seeded(88);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "源");
    let b = add(&mut s, &r, "目标");
    ok(&mut s, "edit.recordSteps", json!({"enabled":true}));
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":a,"marker":"priority-1"}),
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":a,"title":"私有内容"}),
    );
    ok(&mut s, "insert.label", json!({"topic":a,"label":"标签"}));
    assert_eq!(
        ok(&mut s, "edit.recordSteps", json!({"enabled":false}))["count"],
        2
    );
    let saved = s.preference_value("recordedSteps").unwrap().to_string();
    assert!(!saved.contains("私有内容"));
    assert!(!saved.contains(&a));
    let before = s.doc().clone();
    ok(&mut s, "edit.runSteps", json!({"topic":b}));
    assert_eq!(field(&s, &b, "labels"), Some(json!(["标签"])));
    assert_eq!(field(&s, &a, "markers"), field(&s, &b, "markers"));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.runSteps", json!({"topic":b,"last":true}));
    assert_eq!(field(&s, &b, "labels"), Some(json!(["标签"])));
    assert!(field(&s, &b, "markers").is_none());
    ok(&mut s, "edit.recordSteps", json!({}));
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":b,"marker":"flag-blue"}),
    );
    ok(&mut s, "edit.recordSteps", json!({"discard":true}));
    assert_eq!(
        s.preference_value("recordedSteps").unwrap().to_string(),
        saved
    );
}

#[test]
fn recorded_failure_rolls_back_earlier_steps() {
    let mut s = Session::blank_seeded(89);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "源");
    ok(&mut s, "insert.task", json!({"topic":a}));
    ok(&mut s, "edit.recordSteps", json!({}));
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":a,"marker":"priority-1"}),
    );
    ok(&mut s, "task.priority", json!({"topic":a,"priority":2}));
    ok(&mut s, "edit.recordSteps", json!({}));
    let before = s.doc().clone();
    assert!(run(&mut s, "edit.runSteps", json!({"topic":r})).is_err());
    assert!(s.doc().content_eq(&before));
}
