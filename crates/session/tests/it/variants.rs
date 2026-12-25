//! 平行方案。

use crate::*;

/// 「旅行」下面两个主题，带外框、关系线和从别处来的链接。
fn trip() -> Session {
    from_content(
        r##"[{"id":"s","class":"sheet","title":"画布","rootTopic":{"id":"r","title":"根","children":{"attached":[
        {"id":"t","title":"旅行","boundaries":[{"id":"box","range":"(0,1)","title":"路上"}],"children":{"attached":[
            {"id":"a","title":"坐火车","href":"xmind:#b","mystery":{"x":1}},
            {"id":"b","title":"住民宿","children":{"attached":[{"id":"b1","title":"早饭"}]}}]}},
        {"id":"o","title":"别处","href":"xmind:#b1"}]}},
        "relationships":[{"id":"line","end1Id":"o","end2Id":"a","title":"有关"}]}]"##,
    )
}

fn sheets(s: &Session) -> String {
    let bytes = s.package().write(s.doc()).unwrap();
    let again = Session::from_bytes(bytes).unwrap();
    assert!(again.doc().content_eq(s.doc()));
    format!(
        "{:?}",
        again
            .doc()
            .sheets()
            .iter()
            .map(|x| &x.extra)
            .collect::<Vec<_>>()
    )
}

#[test]
fn switching_away_and_back_keeps_lines_links_and_frames() {
    let mut s = trip();
    let before = tree(&mut s, 0);
    let lines = sheet_field(&s, 0, "relationships");
    let frames = field(&s, "t", "boundaries");

    let made = ok(
        &mut s,
        "variant.add",
        json!({"topic": "t", "name": "省钱", "empty": true}),
    );
    assert_eq!(made["active"], "省钱");
    assert_eq!(tree(&mut s, 0), "根\n  旅行\n  别处");
    // 指向收起来的内容的东西先拿掉，不留断链。
    assert_eq!(field(&s, "o", "href"), None);
    add(&mut s, "t", "坐大巴");

    ok(
        &mut s,
        "variant.switch",
        json!({"topic": "t", "variant": "A"}),
    );
    assert_eq!(tree(&mut s, 0), before);
    assert_eq!(sheet_field(&s, 0, "relationships"), lines);
    assert_eq!(field(&s, "t", "boundaries"), frames);
    assert_eq!(field(&s, "a", "href"), Some(json!("xmind:#b")));
    assert_eq!(field(&s, "a", "mystery"), Some(json!({"x": 1})));
    assert_eq!(field(&s, "o", "href"), Some(json!("xmind:#b1")));

    // 每一步都能撤销、重做。
    for _ in 0..3 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(tree(&mut s, 0), before);
    assert_eq!(field(&s, "t", "extensions"), None);
    for _ in 0..3 {
        ok(&mut s, "edit.redo", json!({}));
    }
    assert_eq!(tree(&mut s, 0), before);
    sheets(&s);
}

#[test]
fn a_shelved_version_survives_saving_and_comes_back_with_the_same_ids() {
    let mut s = trip();
    let before = tree(&mut s, 0);
    let lines = sheet_field(&s, 0, "relationships");
    ok(&mut s, "variant.add", json!({"topic": "t", "empty": true}));
    add(&mut s, "t", "坐大巴");

    let mut s = Session::from_bytes(s.package().write(s.doc()).unwrap()).unwrap();
    assert_eq!(tree(&mut s, 0), "根\n  旅行\n    坐大巴\n  别处");
    ok(
        &mut s,
        "variant.switch",
        json!({"topic": "t", "variant": "A"}),
    );
    assert_eq!(tree(&mut s, 0), before);
    assert_eq!(sheet_field(&s, 0, "relationships"), lines);
    assert_eq!(field(&s, "o", "href"), Some(json!("xmind:#b1")));
    sheets(&s);
    // 放回来以后，被连着的主题照样受保护：删掉时线一起走。
    ok(&mut s, "topic.delete", json!({"topic": "a"}));
    assert_eq!(sheet_field(&s, 0, "relationships"), Some(json!([])));
}

#[test]
fn a_copied_topic_unpacks_with_new_ids_and_its_inner_links_follow() {
    let mut s = trip();
    ok(&mut s, "variant.add", json!({"topic": "t", "empty": true}));
    ok(&mut s, "edit.duplicate", json!({"topic": "t"}));
    let copy = s.doc().sheets()[0].root;
    let copy = s.doc().topic(copy).unwrap().children()[1];
    let copy = s.doc().topic(copy).unwrap().id.clone();
    ok(
        &mut s,
        "variant.switch",
        json!({"topic": "t", "variant": "A"}),
    );
    ok(
        &mut s,
        "variant.switch",
        json!({"topic": copy, "variant": "A"}),
    );
    let key = s.doc().find(&copy).unwrap();
    let kids = s.doc().topic(key).unwrap().children().to_vec();
    let link = s.doc().topic(kids[0]).unwrap().extra["href"].clone();
    let target = &s.doc().topic(kids[1]).unwrap().id;
    assert_ne!(target, "b");
    assert_eq!(link, json!(format!("xmind:#{target}")));
    sheets(&s);
}

#[test]
fn versions_are_compared_and_one_is_settled() {
    let mut s = trip();
    ok(
        &mut s,
        "numbers.set",
        json!({"topic": "a", "cost": 500, "hours": 4}),
    );
    ok(&mut s, "variant.add", json!({"topic": "t"}));
    let bus = {
        let key = s.doc().find("t").unwrap();
        let first = s.doc().topic(key).unwrap().children()[0];
        s.doc().topic(first).unwrap().id.clone()
    };
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": bus, "title": "坐大巴"}),
    );
    ok(&mut s, "numbers.set", json!({"topic": bus, "cost": 120}));

    // 拷出来的一版也有外框、关系线，链接指向自己这一版里的主题。
    assert_eq!(field(&s, "t", "boundaries").unwrap()[0]["title"], "路上");
    assert_eq!(
        sheet_field(&s, 0, "relationships").unwrap()[0]["end2Id"],
        json!(bus)
    );
    assert_ne!(field(&s, &bus, "href"), Some(json!("xmind:#b")));
    sheets(&s);

    let report = ok(&mut s, "variant.compare", json!({"topic": "t"}));
    let [a, b] = [&report["variants"][0], &report["variants"][1]];
    assert_eq!(
        (&a["name"], &a["cost"], &a["topics"]),
        (&json!("A"), &json!(500.0), &json!(3))
    );
    assert_eq!(
        (&b["name"], &b["cost"], &b["active"]),
        (&json!("B"), &json!(120.0), &json!(true))
    );
    assert_eq!(
        a["outline"][0],
        json!({"title": "坐火车", "depth": 0, "onlyHere": true})
    );
    assert_eq!(
        a["outline"][2],
        json!({"title": "早饭", "depth": 1, "onlyHere": false})
    );

    let line = |s: &Session| {
        let key = s.doc().find("t").unwrap();
        mm_layout::variants::line(&s.doc().topic(key).unwrap().extra)
    };
    assert_eq!(line(&s).as_deref(), Some("B (2/2)"));
    ok(
        &mut s,
        "variant.switch",
        json!({"topic": "t", "variant": "A", "settle": true}),
    );
    assert_eq!(line(&s), None);
    // 选定以后另一版还找得回来。
    ok(
        &mut s,
        "variant.rename",
        json!({"topic": "t", "variant": "B", "name": "大巴"}),
    );
    ok(
        &mut s,
        "variant.switch",
        json!({"topic": "t", "variant": "大巴"}),
    );
    assert_eq!(line(&s).as_deref(), Some("大巴 (2/2)"));
    assert!(tree(&mut s, 0).contains("坐大巴"));

    assert!(
        run(
            &mut s,
            "variant.remove",
            json!({"topic": "t", "variant": "大巴"})
        )
        .is_err()
    );
    ok(
        &mut s,
        "variant.remove",
        json!({"topic": "t", "variant": "A"}),
    );
    assert_eq!(field(&s, "t", "extensions"), None);
}

#[test]
fn places_that_cannot_hold_versions_refuse_and_change_nothing() {
    let mut s = trip();
    let before = tree(&mut s, 0);
    ok(&mut s, "topic.addSummary", json!({"topic": "t"}));
    assert!(run(&mut s, "variant.add", json!({"topic": "t"})).is_err());
    ok(&mut s, "edit.undo", json!({}));
    assert!(run(&mut s, "variant.add", json!({"topic": "a"})).is_err());
    assert!(run(&mut s, "variant.compare", json!({"topic": "t"})).is_err());
    assert_eq!(tree(&mut s, 0), before);
}
