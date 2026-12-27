use mm_model::{Document, Extra, Sheet, Slot, Topic};
use mm_style::conditions::{Condition, Facts};
use serde_json::{Value, json};

fn hits(doc: &Document, condition: Value) -> Vec<String> {
    let condition = Condition::parse(&condition).unwrap();
    let facts = Facts::of(doc, 0, &[&condition]).unwrap();
    let hits = condition.hits(&facts, doc.sheets()[0].root);
    hits.iter()
        .map(|k| doc.topic(*k).unwrap().title_str().to_owned())
        .collect()
}

fn sample() -> Document {
    let mut doc = Document::new();
    let mut add = |id: &str, extra: Value| {
        let mut topic = Topic::new(id, Some(id.to_owned()));
        topic.folded = id == "甲";
        topic.extra = extra.as_object().cloned().unwrap_or_default();
        doc.alloc(topic).unwrap()
    };
    let ext = |provider: &str, content: Value| json!([{"provider": provider, "content": content}]);
    let root = add("根", json!({}));
    let a = add("甲", json!({"labels": ["急"]}));
    let task = json!({"status": "done", "assignees": ["张三"]});
    let b = add(
        "乙 Café",
        json!({"extensions": ext("org.xmind.ui.task", task)}),
    );
    let task =
        json!({"status": "todo", "assignees": [{"name": "李四"}], "due": 1_798_329_600_000i64});
    let deep = add(
        "甲一",
        json!({"labels": ["急", "钱"], "extensions": ext("org.xmind.ui.task", task)}),
    );
    let list =
        json!({"list": [{"name": "单价", "value": 12}, {"name": "交货", "value": "2026-12-27"}]});
    let priced = add("丙", json!({"extensions": ext("ramo.fields", list)}));
    for (parent, child) in [(root, a), (root, b), (a, deep), (root, priced)] {
        doc.link(parent, Slot::Attached, child).unwrap();
    }
    let groups = json!({"groups": [{"name": "项目/阶段", "labels": ["钱"]}]});
    let extra = json!({"extensions": ext("ramo.labels", groups)});
    let sheet = Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: extra.as_object().cloned().unwrap_or_else(Extra::new),
    };
    doc.push_sheet(sheet).unwrap();
    doc
}

#[test]
fn conditions_combine_and_reach_into_folded_branches() {
    let doc = sample();
    let urgent = json!({"when": "label", "value": "急"});
    let done = json!({"when": "done"});
    for (condition, want) in [
        (urgent.clone(), vec!["甲", "甲一"]),
        (
            json!({"any": [urgent, done]}),
            vec!["甲", "甲一", "乙 Café"],
        ),
        (json!([urgent, {"when": "hasTask"}]), vec!["甲一"]),
        // 文字条件连标签一起找。
        (json!({"when": "textContains", "value": "钱"}), vec!["甲一"]),
        (
            json!({"not": {"any": [urgent, {"all": [done]}]}}),
            vec!["根", "丙"],
        ),
        (
            json!({"when": "label", "value": "急", "not": true}),
            vec!["根", "乙 Café", "丙"],
        ),
        (json!({"when": "assignee", "value": "李四"}), vec!["甲一"]),
        (json!({"when": "titleContains", "value": "cafe"}), vec![]),
        (
            json!({"when": "titleContains", "value": "cafe", "loose": true}),
            vec!["乙 Café"],
        ),
        // 分类条件连下级分类一起算。
        (json!({"when": "labelIn", "value": "项目"}), vec!["甲一"]),
        (json!({"when": "labelIn", "value": "项"}), vec![]),
        (
            json!({"when": "fieldOver", "name": "单价", "value": 10}),
            vec!["丙"],
        ),
        (
            json!({"when": "fieldBefore", "name": "交货", "value": "2026-12-28"}),
            vec!["丙"],
        ),
        (
            json!({"when": "fieldAfter", "name": "到期", "value": "2026-12-26"}),
            vec!["甲一"],
        ),
        (json!({"when": "dueBefore", "value": "2026-12-27"}), vec![]),
    ] {
        assert_eq!(hits(&doc, condition.clone()), want, "{condition}");
    }
}

#[test]
fn mistakes_are_explained_instead_of_matching_everything() {
    let many: Vec<Value> = (0..300).map(|_| json!({"when": "done"})).collect();
    let mut deep = json!({"when": "done"});
    for _ in 0..60 {
        deep = json!({"not": deep});
    }
    assert!(Condition::parse(&deep).is_ok());
    for bad in [
        json!({}),
        json!([]),
        json!("done"),
        json!({"when": "nope"}),
        json!({"when": "label"}),
        json!({"when": "level", "value": "一"}),
        json!({"when": "fieldOver", "value": 3}),
        json!({"when": "dueBefore", "value": "明年"}),
        json!({"when": "dueBefore", "value": "-9223372036854775808"}),
        json!({"all": [], "any": []}),
        json!({"any": many}),
    ] {
        assert!(Condition::parse(&bad).is_err(), "{bad}");
    }
}
