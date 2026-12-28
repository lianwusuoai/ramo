//! 组合过滤、存常用条件、一次选中、批量改，和主题的创建修改时间。

use crate::*;
use std::sync::Arc;

/// 甲（标签「急」，下级：子、折叠着的孙），乙（负责人小林），丙。
fn map() -> (Session, [String; 5]) {
    let mut s = Session::blank_seeded(31);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲 风险");
    let child = add(&mut s, &a, "子");
    let deep = add(&mut s, &child, "孙 风险");
    let b = add(&mut s, &r, "乙 风险");
    let c = add(&mut s, &r, "丙");
    ok(&mut s, "insert.label", json!({"topic": a, "label": "急"}));
    ok(&mut s, "topic.setFolded", json!({"topic": child}));
    ok(&mut s, "insert.todo", json!({"topic": b}));
    ok(&mut s, "task.assignee", json!({"topic": b, "add": "小林"}));
    (s, [a, child, deep, b, c])
}

fn found(s: &mut Session, args: Value) -> Value {
    ok(s, "view.filter", args)["topics"].clone()
}

#[test]
fn conditions_combine_and_invert_and_reach_folded_branches() {
    let (mut s, [a, child, deep, b, c]) = map();
    let risk = json!({"when": "titleContains", "value": "风险"});
    let urgent = json!({"when": "label", "value": "急"});
    assert_eq!(found(&mut s, risk.clone()), json!([a, deep, b]));
    assert_eq!(
        found(&mut s, json!({"if": {"all": [risk, urgent]}})),
        json!([a])
    );
    assert_eq!(
        found(
            &mut s,
            json!({"if": {"any": [urgent, {"when": "assignee", "value": "小林"}]}})
        ),
        json!([a, b])
    );
    let r = root(&mut s, 0);
    assert_eq!(
        found(
            &mut s,
            json!({"when": "titleContains", "value": "风险", "not": true})
        ),
        json!([r, child, c])
    );

    // 新改出来的主题立刻进结果，不用重新过滤。
    ok(&mut s, "view.filter", risk.clone());
    let before = s.doc().clone();
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": c, "title": "风险三"}),
    );
    assert_eq!(found(&mut s, json!({})), json!([a, deep, b, c]));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before), "过滤不进撤销历史");

    let shown = s.filtered(0).unwrap();
    let key = |s: &Session, id: &str| s.doc().find(id).unwrap();
    assert!(shown.kept.contains(&key(&s, &child)), "上级留着，才连得上");
    assert!(shown.bridges.contains(&key(&s, &child)));
    assert!(!shown.kept.contains(&key(&s, &c)));
    let mut with = urgent.clone();
    with["descendants"] = json!(true);
    ok(&mut s, "view.filter", with);
    let shown = s.filtered(0).unwrap();
    assert!(
        [&a, &child, &deep]
            .iter()
            .all(|id| shown.kept.contains(&key(&s, id)))
    );
    // 没变就用算好的，改了文档才重算。
    assert!(Arc::ptr_eq(&shown, &s.filtered(0).unwrap()));
    ok(&mut s, "topic.addChild", json!({"parent": deep}));
    assert_eq!(s.filtered(0).unwrap().kept.len(), shown.kept.len() + 1);
    // 正在编辑的可以另外留下，连上它的上级。
    let more = shown.with(s.doc(), &[key(&s, &c)]);
    assert!(more.kept.contains(&key(&s, &c)));
    assert!(!more.bridges.contains(&key(&s, &c)));
    for bad in [
        json!({"mode": "blur"}),
        json!({"when": "leaf", "mode": "blur"}),
    ] {
        assert!(run(&mut s, "view.filter", bad).is_err());
    }
    ok(&mut s, "view.filter", json!({"clear": true}));
    assert!(s.filtered(0).is_none());

    let bad = json!({"if": {"all": []}});
    assert!(run(&mut s, "view.filter", bad).is_err());
    assert!(run(&mut s, "view.filter", json!({"when": "nope"})).is_err());
}

#[test]
fn a_filter_belongs_to_its_own_sheet() {
    let (mut s, _) = map();
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "view.filter", json!({"sheet": 1, "when": "leaf"}));
    assert!(s.filtered(0).is_none());
    assert!(s.filtered(1).is_some());
}

#[test]
fn saved_filters_come_back_by_name() {
    let (mut s, [a, _, deep, b, _]) = map();
    ok(
        &mut s,
        "filter.save",
        json!({"title": "风险项", "when": "titleContains", "value": "风险", "descendants": true}),
    );
    let on = ok(&mut s, "view.filter", json!({"saved": "风险项"}));
    assert_eq!(on["topics"], json!([a, deep, b]));
    assert_eq!(on["descendants"], true);
    // 不给条件时存的是正在用的，同名的换掉。
    ok(
        &mut s,
        "view.filter",
        json!({"when": "label", "value": "急", "mode": "dim"}),
    );
    let list = ok(&mut s, "filter.save", json!({"title": "风险项"}));
    assert_eq!(list["filters"].as_array().unwrap().len(), 1);
    assert_eq!(list["filters"][0]["mode"], "dim");
    // 存好的还能再叠一个条件。
    assert_eq!(
        found(
            &mut s,
            json!({"saved": "风险项", "when": "titleContains", "value": "子"})
        ),
        json!([])
    );
    ok(&mut s, "filter.remove", json!({"title": "风险项"}));
    assert_eq!(ok(&mut s, "filter.list", json!({}))["filters"], json!([]));
    assert!(run(&mut s, "view.filter", json!({"saved": "风险项"})).is_err());
}

#[test]
fn matching_topics_are_selected_and_changed_in_one_step() {
    let (mut s, [a, child, deep, b, _]) = map();
    let risk = json!({"when": "titleContains", "value": "风险"});
    let picked = ok(&mut s, "select.matching", risk.clone());
    assert_eq!(picked["topics"], json!([a, deep, b]), "折叠分支里的也选上");
    let selection = s.view().canvas_selection.clone().unwrap();
    assert_eq!(selection.topics, [a.clone(), deep.clone(), b.clone()]);
    let mut branch = risk.clone();
    branch["branch"] = json!(child);
    assert_eq!(
        ok(&mut s, "select.matching", branch)["topics"],
        json!([deep])
    );

    let before = s.doc().clone();
    for (command, args) in [
        ("style.fillColor", json!({"value": "#FF0000"})),
        ("insert.label", json!({"label": "已看"})),
        // 甲删掉时，折叠着的「孙」一起没了，不能因此报错。
        ("topic.delete", json!({})),
    ] {
        let mut all = risk.clone();
        all["command"] = json!(command);
        all["args"] = args;
        ok(&mut s, "edit.applyToMatching", all);
        assert!(!s.doc().content_eq(&before), "{command}");
        ok(&mut s, "edit.undo", json!({}));
        assert!(s.doc().content_eq(&before), "{command} 一次撤销");
    }
    for command in ["edit.undo", "file.save", "edit.batch", "没有这条"] {
        let mut bad = risk.clone();
        bad["command"] = json!(command);
        assert!(run(&mut s, "edit.applyToMatching", bad).is_err());
    }
}

fn times(s: &mut Session, id: &str) -> (Option<i64>, Option<i64>) {
    let at = ok(s, "topic.times", json!({"topic": id}));
    (at["created"].as_i64(), at["modified"].as_i64())
}

#[test]
fn times_follow_undo_and_stay_out_of_the_file() {
    let dir = TempDir::new("times");
    let prefs = dir.0.join("prefs.json");
    let path = dir.0.join("图.xmind");
    let mut s = Session::blank_seeded(32);
    s.load_preferences(prefs.clone()).unwrap();
    let r = root(&mut s, 0);
    assert_eq!(times(&mut s, &r), (None, None), "没改过就不知道");
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    let made = times(&mut s, &a);
    assert!(made.0.is_some() && made.0 == made.1);
    std::thread::sleep(std::time::Duration::from_millis(5));
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": a, "title": "甲改"}),
    );
    let changed = times(&mut s, &a);
    assert_eq!(changed.0, made.0);
    assert!(changed.1 > made.1);
    let recent = ok(&mut s, "topic.recent", json!({"days": 1}));
    assert_eq!(recent["topics"][0]["topic"], json!(a), "最近改的在最前");
    assert_eq!(recent["topics"][1]["topic"], json!(b));
    ok(&mut s, "topic.setFolded", json!({"topic": b}));
    assert_eq!(times(&mut s, &b).1, times(&mut s, &b).0, "折叠不算改");
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(times(&mut s, &a), made, "撤销后时间也退回去");
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(times(&mut s, &a), changed);

    ok(&mut s, "file.saveAs", json!({"path": path}));
    let mut again = Session::open(&path).unwrap();
    again.load_preferences(prefs.clone()).unwrap();
    assert_eq!(times(&mut again, &a), changed, "下次打开还在");
    assert_eq!(
        found(&mut again, json!({"when": "changedWithin", "value": 1})),
        json!([a, b])
    );
    // 连着存两次，后台写的是最后一次的；读之前会等它写完。
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": b, "title": "乙改"}),
    );
    ok(&mut s, "file.save", json!({}));
    std::thread::sleep(std::time::Duration::from_millis(5));
    ok(&mut s, "topic.setTitle", json!({"topic": b, "title": "乙"}));
    ok(&mut s, "file.save", json!({}));
    let last = times(&mut s, &b);
    drop(s);
    let mut third = Session::open(&path).unwrap();
    third.load_preferences(prefs.clone()).unwrap();
    assert_eq!(times(&mut third, &b), last);

    // 没改动再存，一个字节都不变；时间不在文件里。
    let bytes = std::fs::read(&path).unwrap();
    ok(
        &mut third,
        "file.saveAs",
        json!({"path": path, "overwrite": true}),
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(field(&again, &a, "extensions").is_none());
    // 本机没记过的文件，就是不知道。
    let other = dir.0.join("别处.xmind");
    std::fs::write(&other, &bytes).unwrap();
    let mut fresh = Session::open(&other).unwrap();
    fresh.load_preferences(prefs).unwrap();
    assert_eq!(times(&mut fresh, &a), (None, None));
}

/// 「仅对话」模式按外层命令名检查，所以 ai.* 不能混在别的命令里执行。
#[test]
fn ai_commands_cannot_hide_inside_a_bulk_change() {
    let (mut s, _) = map();
    let before = s.doc().clone();
    let ai: Vec<&str> = mm_session::commands::registry()
        .iter()
        .filter(|c| c.id.starts_with("ai.") && c.effect == mm_session::Effect::Edit)
        .filter(|c| c.params.iter().any(|p| p.name == "topic"))
        .map(|c| c.id)
        .collect();
    assert!(!ai.is_empty());
    for command in ai {
        let args = json!({"when": "leaf", "command": command});
        let error = run(&mut s, "edit.applyToMatching", args).unwrap_err();
        assert!(error.to_string().contains("单独执行"), "{command}：{error}");
    }
    assert!(s.doc().content_eq(&before));
}

/// 过滤画布：没留下的不占地方，留下的编号不变，外框和概要仍然框着原来的主题。
#[test]
fn a_filtered_layout_keeps_numbers_frames_and_summaries_on_their_topics() {
    let leaf = |id: &str| {
        json!({"id": id, "title": id, "extensions": [
            {"provider": "org.xmind.ui.numbering", "content": {"pattern": "numeral-arabic"}}]})
    };
    let branch = json!({
        "id": "枝", "title": "枝", "branch": "folded",
        "boundaries": [{"id": "框", "range": "(2,3)"}, {"id": "空", "range": "(1,1)"}],
        "summaries": [{"id": "概", "range": "(2,3)", "topicId": "说明"}],
        "children": {
            "attached": (["a", "b", "c", "d"].map(leaf)),
            "summary": [{"id": "说明", "title": "说明"}],
        },
    });
    let top = json!({
        "id": "r", "class": "topic", "title": "根",
        "structureClass": "org.xmind.ui.logic.right",
        "children": {"attached": [branch]},
    });
    let mut s = from_root(&top.to_string());
    let any = ["a", "d", "说明"].map(|t| json!({"when": "titleIs", "value": t}));
    ok(&mut s, "view.filter", json!({"if": {"any": any}}));
    let shown = s.filtered(0).unwrap();
    let only = mm_layout::Only {
        kept: &shown.kept,
        open: &shown.open,
    };
    let measurer = &mm_layout::EstimateMeasurer;
    let metrics = mm_layout::Metrics::default();
    let layout =
        mm_layout::layout_only(s.doc(), 0, None, measurer, &metrics, None, Some(only)).unwrap();
    assert_eq!(layout.nodes.len(), 5, "折叠的上级也展开给看");
    assert_eq!(layout.filtered_out, 2);
    let node = |id: &str| {
        let key = s.doc().find(id).unwrap();
        layout.nodes.iter().find(|n| n.topic == key).unwrap()
    };
    assert_eq!(node("d").numbering.as_ref().unwrap().text, "4.");
    assert_eq!(layout.boundaries.len(), 1, "框住的都藏起来了就不画");
    assert_eq!(layout.skipped_boundaries, 0);
    let frame = layout.boundaries[0].body;
    let (a, d) = (node("a").rect, node("d").rect);
    assert!(frame.y <= d.y && frame.bottom() >= d.bottom());
    assert!(frame.y > a.y, "没有把 a 框进去");
    let middle = node("说明").rect.center_y();
    assert!((middle - d.center_y()).abs() < 1.0, "概要对着 d");
}

#[test]
fn editing_a_title_reuses_the_filtered_tree_until_membership_changes() {
    let (mut s, [a, _, _, _, c]) = map();
    let cond = json!({"if":{"all":[{"when":"titleContains","value":"风险"},{"when":"label","value":"急"}]}});
    ok(&mut s, "view.filter", cond);
    let before = s.filtered(0).unwrap();
    for (key, title) in [(&a, "甲风险 2"), (&c, "风险没有标签")] {
        ok(&mut s, "topic.setTitle", json!({"topic":key,"title":title}));
        assert!(Arc::ptr_eq(&before, &s.filtered(0).unwrap()));
    }
    ok(&mut s, "topic.setTitle", json!({"topic":a,"title":"甲"}));
    assert!(s.filtered(0).unwrap().hits.is_empty());
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.filtered(0).unwrap().hits, before.hits);
}

/// 换过滤像翻页一样能退回去，和文档的撤销互不相干。
#[test]
fn earlier_filters_can_be_stepped_back_to_without_touching_undo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "苹果");
    add(&mut s, &r, "梨");
    let count = |s: &Session| s.filtered(0).map(|f| f.hits.len());
    let by = |text: &str| json!({"when": "textContains", "value": text});
    ok(&mut s, "view.filter", by("苹果"));
    ok(&mut s, "view.filter", by("没有这个"));
    // 设成一样的不算一步。
    ok(&mut s, "view.filter", by("没有这个"));
    ok(&mut s, "view.filter", json!({"clear": true}));
    let mut seen = Vec::new();
    for _ in 0..3 {
        ok(&mut s, "view.filter", json!({"step": "back"}));
        seen.push(count(&s));
    }
    assert_eq!(seen, [Some(0), Some(1), None]);
    assert!(run(&mut s, "view.filter", json!({"step": "back"})).is_err());
    ok(&mut s, "view.filter", json!({"step": "forward"}));
    assert_eq!(count(&s), Some(1));
    // 换了新的，原来的「下一个」就没有了。
    ok(&mut s, "view.filter", by("梨"));
    assert!(run(&mut s, "view.filter", json!({"step": "forward"})).is_err());
    // 撤销的是新建主题，过滤不动。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(count(&s), Some(0));
    assert_eq!(s.view().filter_steps(), (true, false));
}
