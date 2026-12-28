use crate::*;

#[test]
fn fields_follow_undo_visibility_and_conditions() {
    let mut s = Session::blank_seeded(84);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    let before = s.doc().clone();
    ok(
        &mut s,
        "fields.set",
        json!({"topic":[a,b],"name":" Cost ","value":7}),
    );
    ok(
        &mut s,
        "fields.set",
        json!({"topic":b,"name":"cost","value":8}),
    );
    ok(
        &mut s,
        "fields.set",
        json!({"topic":b,"name":"日期","value":""}),
    );
    let read = |s: &mut Session| ok(s, "fields.list", json!({"topic":b}));
    assert_eq!(read(&mut s)["line"], "Cost 8");
    assert_eq!(read(&mut s)["fields"].as_array().unwrap().len(), 2);
    ok(
        &mut s,
        "fields.display",
        json!({"show":["日期"],"empty":true}),
    );
    assert_eq!(read(&mut s)["line"], "日期 –");
    ok(&mut s, "fields.display", json!({"show":"none"}));
    assert!(read(&mut s)["line"].is_null());
    assert_eq!(
        ok(
            &mut s,
            "view.filter",
            json!({"when":"fieldOver","name":"COST","value":7})
        )["topics"],
        json!([b])
    );
    ok(
        &mut s,
        "fields.set",
        json!({"topic":b,"name":"cost","remove":true}),
    );
    assert_eq!(read(&mut s)["fields"].as_array().unwrap().len(), 1);
    for _ in 0..6 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert!(s.doc().content_eq(&before));
}

#[test]
fn formula_alias_dates_and_dependencies_survive_renaming() {
    let mut s = Session::blank_seeded(85);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    ok(
        &mut s,
        "fields.set",
        json!({"topic":a,"name":"交货","value":"2026-12-27"}),
    );
    ok(&mut s, "formula.alias", json!({"topic":a,"name":"Plan"}));
    let duplicate = json!({"topic":b,"name":" plan "});
    assert!(
        s.run("formula.alias", duplicate.as_object().unwrap())
            .is_err()
    );
    assert_eq!(
        ok(
            &mut s,
            "formula.set",
            json!({"topic":b,"expr":"[Plan]@交货 + 7"})
        )["value"],
        "2027-01-03"
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":a,"title":"改名字"}),
    );
    assert_eq!(
        ok(&mut s, "formula.list", json!({}))["formulas"][0]["value"],
        "2027-01-03"
    );
    assert_eq!(
        ok(&mut s, "formula.trace", json!({"topic":a}))["usedBy"],
        json!([b])
    );
    assert_eq!(
        ok(&mut s, "formula.trace", json!({"topic":b}))["uses"],
        json!([a])
    );
}

#[test]
fn replacing_fields_respects_names_and_is_one_undo() {
    let mut s = Session::blank_seeded(88);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &a, "乙");
    ok(
        &mut s,
        "fields.set",
        json!({"topic":[a,b],"name":"品种","value":"茶叶"}),
    );
    ok(
        &mut s,
        "fields.set",
        json!({"topic":b,"name":"地点","value":"茶山"}),
    );
    ok(&mut s, "topic.setFolded", json!({"topic":a}));
    let before = s.doc().clone();
    let hits = ok(&mut s, "fields.find", json!({"name":"品种","query":"茶"}));
    assert_eq!(hits["matches"].as_array().unwrap().len(), 2);
    assert_eq!(
        ok(
            &mut s,
            "fields.replace",
            json!({"name":"品种","query":"茶","replace":"菜"})
        )["changedTopics"],
        2
    );
    let read = ok(&mut s, "fields.list", json!({"topic":b}));
    assert_eq!(read["line"], "品种 菜叶 · 地点 茶山");
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
}

#[test]
fn circular_formulas_leave_relationships_visible() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","title":"示例","rootTopic":{"id":"r","title":"项目","children":{"attached":[{"id":"a","title":"甲"},{"id":"b","title":"乙"}]}},"relationships":[{"id":"link","end1Id":"a","end2Id":"b"}]}]"#,
    );
    let lines = |s: &Session| {
        mm_layout::layout_only(
            s.doc(),
            0,
            None,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
            None,
            None,
        )
        .unwrap()
        .relationships
        .len()
    };
    assert_eq!(lines(&s), 1);
    ok(&mut s, "formula.set", json!({"topic":"a","expr":"[乙]+1"}));
    let result = ok(&mut s, "formula.set", json!({"topic":"b","expr":"[甲]+1"}));
    assert!(result["problem"].as_str().unwrap().contains("互相"));
    assert_eq!(lines(&s), 1);
    assert_eq!(
        ok(&mut s, "formula.trace", json!({"topic":"a"})),
        json!({"uses":["b"],"usedBy":["b"]})
    );
}

#[test]
fn unknown_properties_are_preserved_and_one_bad_target_aborts_the_change() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","title":"示例","rootTopic":{"id":"r","title":"根","children":{"attached":[{"id":"a","title":"甲","extensions":[{"provider":"ramo.fields","content":{"list":[{"name":"数量","value":3,"extra":true}],"other":1}}]},{"id":"b","title":"乙","extensions":[{"provider":"ramo.fields","content":{"list":42}}]}]}}}]"#,
    );
    let before = s.doc().clone();
    assert!(
        run(
            &mut s,
            "fields.set",
            json!({"topic":["a","b"],"name":"数量","value":4})
        )
        .is_err()
    );
    assert!(s.doc().content_eq(&before));
    assert!(
        run(
            &mut s,
            "fields.set",
            json!({"topic":"a","name":"数量","remove":true})
        )
        .is_err()
    );
    ok(
        &mut s,
        "fields.set",
        json!({"topic":"a","name":"数量","value":4}),
    );
    let dir = TempDir::new("properties");
    let path = dir.path("attributes.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(
        field(&reopened, "a", "extensions").unwrap()[0]["content"],
        json!({"list":[{"name":"数量","value":4,"extra":true}],"other":1})
    );
}

#[test]
fn property_names_and_values_are_managed_for_the_whole_sheet() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    for (topic, value) in [(&a, "进行中"), (&b, "做了一半")] {
        ok(
            &mut s,
            "fields.set",
            json!({"topic": topic, "name": "状态", "value": value}),
        );
    }
    ok(
        &mut s,
        "fields.set",
        json!({"topic": a, "name": "单价", "value": 3}),
    );
    ok(
        &mut s,
        "formula.set",
        json!({"topic": b, "expr": "[甲]@单价 * 2 + 0 * [甲]@[单价]"}),
    );
    ok(&mut s, "fields.display", json!({"show": ["单价"]}));
    ok(
        &mut s,
        "rules.add",
        json!({"when": "fieldIs", "name": "单价", "value": "3", "fill": "#FF0000"}),
    );

    // 规定可选值：以后只能填里面的，早先填的列出来。
    ok(
        &mut s,
        "fields.options",
        json!({"name": "状态", "values": "未开始\n进行中\n\n进行中"}),
    );
    let names = ok(&mut s, "fields.names", json!({}))["names"].clone();
    assert_eq!(names[0]["name"], "状态");
    assert_eq!(names[0]["options"], json!(["未开始", "进行中"]));
    assert_eq!(names[0]["outside"], 1);
    let refused = run(
        &mut s,
        "fields.set",
        json!({"topic": a, "name": "状态", "value": "别的"}),
    );
    assert!(refused.unwrap_err().to_string().contains("未开始、进行中"));
    ok(
        &mut s,
        "fields.set",
        json!({"topic": b, "name": "状态", "value": "未开始"}),
    );

    // 改名：公式、显示设置、条件样式一起改，得数不变，一次撤销。
    let done = ok(
        &mut s,
        "fields.rename",
        json!({"name": "单价", "to": "含税 价"}),
    );
    assert_eq!((&done["topics"], &done["formulas"]), (&json!(1), &json!(1)));
    let formulas = ok(&mut s, "formula.list", json!({}))["formulas"].clone();
    assert_eq!(formulas[0]["value"], 6.0);
    assert_eq!(
        formulas[0]["expr"],
        "[甲]@[含税 价] * 2 + 0 * [甲]@[含税 价]"
    );
    let sheet = serde_json::to_string(&s.doc().sheets()[0].extra).unwrap();
    assert!(!sheet.contains("单价"), "{sheet}");
    assert_eq!(sheet.matches("含税 价").count(), 2);
    assert!(
        run(
            &mut s,
            "fields.rename",
            json!({"name": "含税 价", "to": "状态"})
        )
        .is_err()
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "fields.list", json!({"topic": a}))["fields"][1]["name"],
        "单价"
    );

    ok(
        &mut s,
        "fields.rename",
        json!({"name": "状态", "remove": true}),
    );
    let left = ok(&mut s, "fields.names", json!({}))["names"].clone();
    assert_eq!(left.as_array().unwrap().len(), 1);
}
