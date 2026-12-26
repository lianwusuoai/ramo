//! 帮我选。

use crate::*;

/// 买车：甲、乙两个候选，看价格和空间。
fn cars() -> (Session, String, String, String) {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    let car = add(&mut s, &r, "买哪辆车");
    let a = add(&mut s, &car, "甲");
    let b = add(&mut s, &car, "乙");
    for (name, weight) in [("价格", 4), ("空间", 6)] {
        ok(
            &mut s,
            "decide.criterion",
            json!({"topic": car, "criterion": name, "weight": weight}),
        );
    }
    for (option, price, room) in [(&a, 5, 2), (&b, 2, 5)] {
        for (name, score) in [("价格", price), ("空间", room)] {
            ok(
                &mut s,
                "decide.score",
                json!({"topic": option, "criterion": name, "score": score}),
            );
        }
    }
    (s, car, a, b)
}

fn drawn_as(s: &Session, id: &str) -> (Option<String>, Option<mm_layout::Color>) {
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    let key = s.doc().find(id).unwrap();
    let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
    (node.task.as_ref().map(|t| t.text.clone()), node.style.fill)
}

#[test]
fn the_winner_lights_up_and_moves_when_a_weight_changes() {
    let (mut s, car, a, b) = cars();
    let report = ok(&mut s, "decide.report", json!({"topic": car}));
    assert_eq!(report["ranking"][0]["title"], "乙");
    assert_eq!(report["ranking"][0]["best"], true);
    assert_eq!(report["missingScores"], 0);
    assert_eq!(report["flips"][0]["criterion"], "价格");
    assert_eq!(report["flips"][0]["to"], 7.0);
    assert_eq!(report["flips"][0]["winner"], "甲");
    assert_eq!(drawn_as(&s, &b).0.as_deref(), Some("★ 3.8 / 5"));
    assert_eq!(drawn_as(&s, &a).0.as_deref(), Some("3.2 / 5"));
    let (gold, plain) = (drawn_as(&s, &b).1, drawn_as(&s, &a).1);
    assert_ne!(gold, plain);

    // 照提示改到 7，赢家真的换了。
    ok(
        &mut s,
        "decide.criterion",
        json!({"topic": car, "criterion": "价格", "weight": 7}),
    );
    assert_eq!(drawn_as(&s, &a).1, gold);
    assert_eq!(drawn_as(&s, &b).1, plain);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(drawn_as(&s, &b).1, gold);
}

#[test]
fn removing_a_criterion_or_clearing_takes_the_scores_with_it() {
    let (mut s, car, a, b) = cars();
    let before = drawn_as(&s, &a);
    ok(
        &mut s,
        "decide.criterion",
        json!({"topic": car, "criterion": "空间", "remove": true}),
    );
    assert_eq!(drawn_as(&s, &a).0.as_deref(), Some("★ 5.0 / 5"));
    ok(&mut s, "decide.clear", json!({"topic": car}));
    for id in [&car, &a, &b] {
        assert!(field(&s, id, "extensions").is_none(), "不留残余");
    }
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(drawn_as(&s, &a), before);
}

#[test]
fn bad_input_and_data_from_elsewhere_are_refused_not_overwritten() {
    let (mut s, car, a, _) = cars();
    for (id, bad) in [
        ("decide.criterion", json!({"topic": a, "criterion": "价格"})),
        ("decide.criterion", json!({"topic": car, "criterion": " "})),
        (
            "decide.criterion",
            json!({"topic": car, "criterion": "价格", "weight": 11}),
        ),
        (
            "decide.criterion",
            json!({"topic": car, "criterion": "价格", "rename": "空间"}),
        ),
        (
            "decide.score",
            json!({"topic": a, "criterion": "颜色", "score": 3}),
        ),
        (
            "decide.score",
            json!({"topic": a, "criterion": "价格", "score": -1}),
        ),
        ("decide.report", json!({"topic": a})),
    ] {
        assert!(run(&mut s, id, bad.clone()).is_err(), "{id} {bad}");
    }
}
