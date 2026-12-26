//! 帮我选的窗口。

use super::*;
use serde_json::json;

fn choosing() -> (Harness<'static, App>, String) {
    let mut h = harness();
    let root = root_id(&h);
    let run = |h: &mut Harness<'static, App>, id: &str, args: serde_json::Value| {
        h.state_mut()
            .run_for_agent(id, args.as_object().unwrap())
            .unwrap()
    };
    let car = run(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "买哪辆车"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let options: Vec<String> = ["小轿车", "面包车"]
        .into_iter()
        .map(|title| {
            run(
                &mut h,
                "topic.addChild",
                json!({"parent": car, "title": title}),
            )["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    for (name, scores) in [("价格", [5, 2]), ("空间", [2, 5])] {
        run(
            &mut h,
            "decide.criterion",
            json!({"topic": car, "criterion": name}),
        );
        for (option, score) in options.iter().zip(scores) {
            run(
                &mut h,
                "decide.score",
                json!({"topic": option, "criterion": name, "score": score}),
            );
        }
    }
    // 选中的是候选，打开的也是整次选择。
    h.state_mut().select(Some(&options[0]));
    h.run();
    (h, car)
}

#[test]
fn dragging_a_weight_ranks_live_and_is_one_undo_step() {
    let (mut h, car) = choosing();
    h.state_mut().perform(Action::Decide);
    h.run();
    h.get_by_label("几个候选打平了");

    let slider = h
        .get_by_role_and_label(egui::accesskit::Role::SpinButton, "空间")
        .rect();
    let at = |x: f32| egui::pos2(slider.left() + slider.width() * x, slider.center().y);
    let revision = doc(&h).revision();
    h.event(egui::Event::PointerMoved(at(0.5)));
    h.step();
    pointer(&mut h, at(0.5), true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(at(0.5 + 0.05 * i as f32)));
        h.step();
    }
    h.get_by_label("现在是「面包车」领先");
    assert_eq!(doc(&h).revision(), revision, "没松手不记进导图");
    pointer(&mut h, at(0.9), false);
    h.run();
    let weight = |h: &Harness<'_, App>| {
        let doc = doc(h);
        let d = mm_layout::decide::Decision::of(doc, doc.find(&car).unwrap()).unwrap();
        d.criteria[1].weight
    };
    assert!(weight(&h) > 5.0);
    shot(&mut h, "decide");
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(weight(&h), 5.0, "拖一次只要撤销一次");
}

#[test]
fn a_new_criterion_is_typed_scored_by_click_and_cleared() {
    let (mut h, car) = choosing();
    h.state_mut().perform(Action::Decide);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run();
    h.event(egui::Event::Text("省油".into()));
    h.run();
    h.get_by_label("加一条").click();
    h.run();
    h.get_by_label("还有 2 格没打分，先按 0 分算");
    h.get_by_label("小轿车 · 省油").click();
    h.run();
    h.get_by_label("现在是「小轿车」领先");
    h.get_by_label("不选了，清掉打分").click();
    h.run();
    let doc = doc(&h);
    let key = doc.find(&car).unwrap();
    assert!(mm_layout::decide::Decision::of(doc, key).is_none());
    assert_eq!(doc.topic(key).unwrap().children().len(), 2);
}
