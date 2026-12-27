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
