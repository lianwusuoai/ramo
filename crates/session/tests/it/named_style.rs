//! 命名样式：改一次处处更新、在打开的导图间共用、新主题直接用。
use crate::*;

fn prop(s: &Session, topic: &str, key: &str) -> Option<Value> {
    let style = field(s, topic, "style")?;
    style["properties"].get(key).cloned()
}

fn paint(s: &mut Session, topic: &str, fill: &str) {
    ok(s, "style.fillColor", json!({"topic": topic, "value": fill}));
}

#[test]
fn changing_a_named_style_updates_every_topic_that_uses_it() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let (a, b, c) = (
        add(&mut s, &r, "甲"),
        add(&mut s, &r, "乙"),
        add(&mut s, &r, "丙"),
    );
    paint(&mut s, &a, "#FF0000");
    ok(&mut s, "text.bold", json!({"topic": a}));
    ok(
        &mut s,
        "style.named.save",
        json!({"topic": a, "name": "重点"}),
    );
    ok(
        &mut s,
        "style.named.apply",
        json!({"topic": [b, c], "name": "重点"}),
    );
    assert_eq!(prop(&s, &b, "svg:fill"), Some(json!("#FF0000")));
    assert_eq!(
        prop(&s, &b, "fo:font-weight"),
        prop(&s, &a, "fo:font-weight")
    );
    // 丙自己改过填充色：跟着改别的，填充色留着。
    paint(&mut s, &c, "#00FF00");
    let before = s.doc().clone();
    paint(&mut s, &a, "#0000FF");
    ok(
        &mut s,
        "text.fontSize",
        json!({"topic": a, "value": "20pt"}),
    );
    let out = ok(
        &mut s,
        "style.named.save",
        json!({"topic": a, "name": "重点"}),
    );
    assert_eq!(out["updatedTopics"], 2);
    assert_eq!(prop(&s, &b, "svg:fill"), Some(json!("#0000FF")));
    assert_eq!(prop(&s, &c, "svg:fill"), Some(json!("#00FF00")));
    assert_eq!(prop(&s, &c, "fo:font-size"), Some(json!("20pt")));
    // 一次撤销就全部回去。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(prop(&s, &b, "svg:fill"), Some(json!("#FF0000")));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    // 解除后外观留着，不再跟着改；删掉样式后文件里不留东西。
    ok(&mut s, "style.named.apply", json!({"topic": b}));
    paint(&mut s, &a, "#123456");
    ok(
        &mut s,
        "style.named.save",
        json!({"topic": a, "name": "重点"}),
    );
    assert_eq!(prop(&s, &b, "svg:fill"), Some(json!("#FF0000")));
    ok(&mut s, "style.named.delete", json!({"name": "重点"}));
    assert!(field(&s, &a, "extensions").is_none());
    assert!(sheet_field(&s, 0, "extensions").is_none());
    assert_eq!(prop(&s, &a, "svg:fill"), Some(json!("#123456")));
    assert!(
        run(
            &mut s,
            "style.named.apply",
            json!({"topic": b, "name": "重点"})
        )
        .is_err()
    );
}

#[test]
fn named_styles_are_shared_with_other_open_maps() {
    let mut s = Session::blank_seeded(2);
    let r = root(&mut s, 0);
    paint(&mut s, &r, "#FF0000");
    ok(
        &mut s,
        "style.named.save",
        json!({"topic": r, "name": "警告"}),
    );
    ok(&mut s, "file.newTab", json!({}));
    let list = ok(&mut s, "style.named.list", json!({}));
    assert_eq!(
        (&list["styles"][0]["name"], &list["styles"][0]["from"]),
        (&json!("警告"), &json!("openMap"))
    );
    let other = root(&mut s, 0);
    ok(
        &mut s,
        "style.named.apply",
        json!({"topic": other, "name": "警告"}),
    );
    assert_eq!(prop(&s, &other, "svg:fill"), Some(json!("#FF0000")));
    // 用了才抄进这份导图。
    let list = ok(&mut s, "style.named.list", json!({}));
    assert_eq!(
        (&list["styles"][0]["from"], &list["styles"][0]["topics"]),
        (&json!("map"), &json!(1))
    );
}

#[test]
fn new_topics_start_with_the_chosen_style_and_pasted_ones_do_not() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let plain = add(&mut s, &r, "原样");
    ok(&mut s, "edit.copy", json!({"topic": plain}));
    paint(&mut s, &a, "#FF0000");
    ok(
        &mut s,
        "style.named.save",
        json!({"topic": a, "name": "重点"}),
    );
    ok(&mut s, "style.named.forNew", json!({"name": "重点"}));
    let red = Some(json!("#FF0000"));
    let made = [
        ok(&mut s, "topic.addChild", json!({"parent": r}))["id"].clone(),
        ok(&mut s, "topic.addSibling", json!({"topic": a}))["id"].clone(),
        ok(&mut s, "topic.addParent", json!({"topic": plain}))["id"].clone(),
        ok(&mut s, "topic.addFloating", json!({"x": 300, "y": 300}))["id"].clone(),
    ];
    for id in &made {
        assert_eq!(prop(&s, id.as_str().unwrap(), "svg:fill"), red);
    }
    let count = |s: &Session| s.doc().live_count();
    let before = count(&s);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(count(&s), before - 1, "加主题和上样式是一步");
    let pasted = ok(&mut s, "edit.paste", json!({"topic": r}));
    let pasted = pasted["ids"][0].as_str().unwrap().to_string();
    assert_eq!(prop(&s, &pasted, "svg:fill"), None);
    ok(&mut s, "style.named.forNew", json!({}));
    let last = ok(&mut s, "topic.addChild", json!({"parent": r}));
    assert_eq!(prop(&s, last["id"].as_str().unwrap(), "svg:fill"), None);
}
