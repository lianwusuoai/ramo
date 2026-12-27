use crate::field_render::{layout0, svg};
use crate::*;

#[test]
fn rel_add_creates_relationship_and_pins_endpoints() {
    let mut s = Session::blank_seeded(21);
    let root = root(&mut s, 0);
    let a = add(&mut s, &root, "甲");
    let b = add(&mut s, &root, "乙");
    let before = s.doc().clone();
    let out = ok(&mut s, "rel.add", json!({ "topic": [a, b] }));
    let id = out["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty());

    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0]["id"], json!(id));
    assert_eq!(rels[0]["end1Id"], json!(a));
    assert_eq!(rels[0]["end2Id"], json!(b));

    let key_a = s.doc().find(&a).unwrap();
    assert!(s.doc().topic(key_a).unwrap().pinned);
    let connected = s.doc().clone();
    let result = ok(&mut s, "topic.delete", json!({ "topic": a }));
    assert_eq!(result["removedRelationships"], 1);
    assert_eq!(s.doc().sheets()[0].extra["relationships"], json!([]));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&connected));

    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    let key_a = s.doc().find(&a).unwrap();
    assert!(!s.doc().topic(key_a).unwrap().pinned);
    assert!(s.doc().sheets()[0].extra.get("relationships").is_none());
}

#[test]
fn rel_add_needs_two_distinct_topics_on_the_same_sheet() {
    let mut s = Session::blank_seeded(22);
    let root_id = root(&mut s, 0);
    let a = add(&mut s, &root_id, "甲");
    let b = add(&mut s, &root_id, "乙");
    let before = s.doc().clone();
    for topic in [json!(a), json!([a]), json!([a, a]), json!([a, b, a])] {
        let err = run(&mut s, "rel.add", json!({ "topic": topic })).unwrap_err();
        assert!(err.to_string().contains("两个主题") || err.to_string().contains("同一个"));
    }
    assert!(s.doc().content_eq(&before));
    // 另一张画布上的主题不能连。
    ok(&mut s, "sheet.add", json!({}));
    let other_root = root(&mut s, 1);
    let other = add(&mut s, &other_root, "丙");
    let err = run(&mut s, "rel.add", json!({ "topic": [a, other] })).unwrap_err();
    assert!(err.to_string().contains("同一张画布"));
    ok(&mut s, "rel.add", json!({ "topic": [a, b] }));
    assert_eq!(
        s.doc().sheets()[0].extra["relationships"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn rel_drag_control_point_updates_points_undoes_and_rejects_unknown_shapes() {
    let mut s = Session::blank_seeded(23);
    let root_id = root(&mut s, 0);
    let a = add(&mut s, &root_id, "甲");
    let b = add(&mut s, &root_id, "乙");
    let id = ok(&mut s, "rel.add", json!({ "topic": [a, b] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let after_add = s.doc().clone();

    // 拖动控制点 0
    let r0 = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "0", "x": 12.5, "y": -24.0 }),
    );
    assert_eq!(r0["changed"], true);
    assert_eq!(
        r0["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 } })
    );

    // 拖动控制点 1，保留控制点 0
    let r1 = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "1", "x": -30.0, "y": 40.5 }),
    );
    assert_eq!(r1["changed"], true);
    assert_eq!(
        r1["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 }, "1": { "x": -30.0, "y": 40.5 } })
    );

    // 幂等重复拖动：changed 为 false
    let r_same = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "1", "x": -30.0, "y": 40.5 }),
    );
    assert_eq!(r_same["changed"], false);

    // 撤销两步回到刚添加联系时的状态
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        s.doc().sheets()[0].extra["relationships"][0]["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 } })
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&after_add));

    // 重做并配合 rel.resetPoints 清空
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "rel.resetPoints", json!({ "relationship": id }))["changed"],
        true
    );
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_none()
    );

    // 非法参数拒绝
    for bad in [
        json!({ "relationship": id, "point": "2", "x": 0.0, "y": 0.0 }),
        json!({ "relationship": id, "point": "0", "x": 1e8, "y": 0.0 }),
        json!({ "relationship": "missing", "point": "0", "x": 0.0, "y": 0.0 }),
    ] {
        assert!(run(&mut s, "rel.dragControlPoint", bad).is_err());
    }

    // 含极坐标或未知键的 controlPoints 拒绝静默覆写
    let mut polar = from_content(
        r#"[{"id":"p","rootTopic":{"id":"r"},"relationships":[{"id":"rel1","controlPoints":{"0":{"angle":0.5,"amount":0.33}}}]}]"#,
    );
    let before_polar = polar.doc().clone();
    assert!(
        run(
            &mut polar,
            "rel.dragControlPoint",
            json!({ "relationship": "rel1", "point": "1", "x": 10.0, "y": 20.0 })
        )
        .is_err()
    );
    assert!(polar.doc().content_eq(&before_polar));
    assert!(!polar.is_dirty());
}

/// 四个主分支两两对角连直线，一定在中间交叉。返回两条联系的 ID。
fn crossing_lines(s: &mut Session) -> [String; 2] {
    let r = root(s, 0);
    let t: Vec<String> = ["甲", "乙", "丙", "丁"].map(|n| add(s, &r, n)).to_vec();
    [(0, 2), (1, 3)].map(|(a, b)| {
        let made = ok(s, "rel.add", json!({"topic": [t[a], t[b]]}));
        let id = made["id"].as_str().unwrap().to_string();
        let shape = "org.xmind.relationshipShape.straight";
        ok(
            s,
            "style.rel.shape",
            json!({"relationship": id, "value": shape}),
        );
        id
    })
}

/// 两端的字写进扩展、画进导出，靠近各自的端点又不压住主题；清空后文件里不留东西。
#[test]
fn both_ends_of_a_relationship_carry_their_own_text() {
    let mut s = Session::blank_seeded(23);
    let [id, _] = crossing_lines(&mut s);
    let before = s.doc().clone();
    let args = json!({"relationship": id, "startText": "一", "endText": "多"});
    assert_eq!(ok(&mut s, "rel.endTexts", args.clone())["changed"], true);
    assert_eq!(ok(&mut s, "rel.endTexts", args)["changed"], false);
    let layout = layout0(&s);
    let line = &layout.relationships[0];
    let words: Vec<_> = line.end_texts.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(words, ["一", "多"]);
    for (i, end) in [line.points[0], line.points[3]].into_iter().enumerate() {
        let near = |r: &mm_layout::Rect| (r.x + r.w / 2.0 - end.0).hypot(r.center_y() - end.1);
        let [own, other] = [&line.end_texts[i].1, &line.end_texts[1 - i].1];
        assert!(near(own) < near(other));
        assert!(!layout.nodes.iter().any(|n| n.rect.intersects(own)));
    }
    assert_eq!(svg(&mut s, 0).matches("rel-end").count(), 2);

    // 只改一端，另一端不变。
    let out = ok(
        &mut s,
        "rel.endTexts",
        json!({"relationship": id, "startText": ""}),
    );
    assert_eq!((&out["start"], &out["end"]), (&json!(""), &json!("多")));
    ok(
        &mut s,
        "rel.endTexts",
        json!({"relationship": id, "endText": ""}),
    );
    assert!(s.doc().content_eq(&before), "清空后和没用过一样");
}

/// 交叉处：默认叠着；`arc` 只有后面的线拱起；`gap` 断开；关掉后和没设过一样。
#[test]
fn crossing_relationships_jump_over_each_other() {
    let mut s = Session::blank_seeded(24);
    crossing_lines(&mut s);
    let before = s.doc().clone();
    let jumps = |s: &Session| {
        let lines = layout0(s).relationships;
        [0, 1].map(|i| {
            let jumped = lines[i].pieces.iter().filter(|p| p.jump).count();
            (lines[i].pieces.len(), jumped)
        })
    };
    assert_eq!(jumps(&s), [(0, 0), (0, 0)]);
    ok(&mut s, "rel.jumps", json!({"style": "arc"}));
    assert_eq!(jumps(&s), [(0, 0), (3, 1)]);
    assert_eq!(svg(&mut s, 0).matches("rel-jump").count(), 1);
    ok(&mut s, "rel.jumps", json!({"style": "gap"}));
    assert_eq!(jumps(&s), [(0, 0), (2, 0)]);
    ok(&mut s, "rel.jumps", json!({"style": "none"}));
    assert!(s.doc().content_eq(&before));
}

/// 直线联系没有手动控制点时，两端落在两个主题中心的连线上，不绕到背面；
/// 拖过控制点的照拖的方向来。
#[test]
fn a_straight_relationship_leaves_and_arrives_on_the_facing_sides() {
    let mut s = Session::blank_seeded(25);
    let ids = crossing_lines(&mut s);
    let line = |s: &Session, i: usize| layout0(s).relationships[i].clone();
    for i in [0, 1] {
        let r = line(&s, i);
        let [(ax, ay), (bx, by)] = r.centers;
        for (x, y) in [r.points[0], r.points[3]] {
            let off = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
            assert!(
                off.abs() / (bx - ax).hypot(by - ay) < 0.1,
                "端点偏离连线：{r:?}"
            );
            assert!(
                x > ax.min(bx) && x < ax.max(bx),
                "端点在两个中心之间：{r:?}"
            );
        }
    }
    let drag = json!({"relationship": ids[0], "point": "0", "x": 0.0, "y": 300.0});
    ok(&mut s, "rel.dragControlPoint", drag);
    let r = line(&s, 0);
    assert!((r.points[0].0 - r.centers[0].0).abs() < 0.1 && r.points[0].1 > r.centers[0].1);
}
