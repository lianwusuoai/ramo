//! 带概要、外框、标注、自由主题和各种引用的导图，也能正常增删移、保存、撤销。

use super::*;

fn rich() -> Session {
    from_content(
        r##"[{"id":"s","title":"一","rootTopic":{"id":"r","title":"根","children":{
              "attached":[
                {"id":"p","title":"父","children":{"attached":[
                    {"id":"a","title":"甲","children":{"callout":[{"id":"n","title":"标注"}]}},
                    {"id":"b","title":"乙"},{"id":"c","title":"丙"}],
                  "summary":[{"id":"sum","title":"概要","children":{"attached":[{"id":"s1","title":"细节"}]}}]},
                 "summaries":[{"id":"e","range":"(1,2)","topicId":"sum"}],
                 "boundaries":[{"id":"box","range":"(2,2)","title":"框"}]},
                {"id":"q","title":"旁","href":"xmind:#s1"}],
              "detached":[{"id":"f","title":"自由","position":{"x":300,"y":-80}}]}},
            "relationships":[
              {"id":"l1","end1Id":"q","end2Id":"box"},
              {"id":"l2","end1Id":"q","end2Id":"p"},
              {"id":"l3","end1Id":"f","end2Id":"q"}],
            "arrangeableLayerOrder":["r","f"],
            "zones":[{"id":"z","items":["f"]}]},
          {"id":"t","title":"二","rootTopic":{"id":"r2","title":"根二","children":{"attached":[
              {"id":"far","title":"远","href":"xmind:#f"}]}}}]"##,
    )
}

fn sheet(s: &Session, key: &str) -> Value {
    s.doc().sheets()[0].extra[key].clone()
}

/// 撤销还原、重做一致，保存重开后内容相同且可以继续编辑。
fn survives(s: &mut Session, before: &mm_model::Document) {
    let after = s.doc().clone();
    ok(s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(before));
    ok(s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
    // 几个测试并行调用这里，各用各的目录。
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let turn = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = TempDir::new(&format!("structure-edits-{turn}"));
    let path = dir.path("a.xmind");
    ok(s, "file.saveAs", json!({ "path": path, "overwrite": true }));
    let again = Session::open(std::path::Path::new(&path)).unwrap();
    assert!(again.doc().content_eq(&after));
    assert!(matches!(again.package().access(), Access::Editable));
}

#[test]
fn deleting_the_covered_topics_removes_the_summary_and_everything_that_points_at_it() {
    let mut s = rich();
    ok(&mut s, "topic.delete", json!({ "topic": "b" }));
    assert_eq!(field(&s, "p", "summaries").unwrap()[0]["range"], "(1,1)");
    let before = s.doc().clone();
    let result = ok(&mut s, "topic.delete", json!({ "topic": "c" }));
    // 丙、概要、细节一起删；连到外框的线、指向「细节」的链接一起清。
    assert_eq!(result["removed"], 3);
    assert_eq!(result["removedRelationships"], 1);
    assert_eq!(result["clearedLinks"], 1);
    assert_eq!(field(&s, "p", "summaries"), None);
    assert_eq!(field(&s, "p", "boundaries"), None);
    assert_eq!(field(&s, "q", "href"), None);
    assert_eq!(sheet(&s, "relationships").as_array().unwrap().len(), 2);
    survives(&mut s, &before);
}

#[test]
fn summary_callout_and_floating_topics_can_be_deleted() {
    for topic in ["sum", "n", "f"] {
        let mut s = rich();
        let before = s.doc().clone();
        ok(&mut s, "topic.delete", json!({ "topic": topic }));
        assert_eq!(s.doc().find(topic), None);
        if topic == "f" {
            assert_eq!(sheet(&s, "arrangeableLayerOrder"), json!(["r"]));
            assert_eq!(sheet(&s, "zones")[0]["items"], json!([]));
            assert_eq!(field(&s, "far", "href"), None, "别的画布上的链接也要清");
        }
        survives(&mut s, &before);
    }
}

#[test]
fn a_floating_topic_joins_a_branch_without_its_old_position() {
    let mut s = rich();
    let before = s.doc().clone();
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": "f", "parent": "p", "index": 2 }),
    );
    assert_eq!(field(&s, "f", "position"), None);
    assert_eq!(field(&s, "p", "summaries").unwrap()[0]["range"], "(1,3)");
    assert_eq!(field(&s, "far", "href"), Some(json!("xmind:#f")));
    survives(&mut s, &before);
}

#[test]
fn cutting_and_pasting_a_branch_brings_its_summary_and_boundary() {
    let mut s = rich();
    ok(&mut s, "edit.copy", json!({ "topic": "p" }));
    let pasted = ok(&mut s, "edit.paste", json!({ "topic": "q" }));
    let copy = pasted["ids"][0].as_str().unwrap();
    assert_eq!(field(&s, copy, "summaries").unwrap()[0]["range"], "(1,2)");
    assert_ne!(field(&s, copy, "boundaries").unwrap()[0]["id"], "box");
    let before = s.doc().clone();
    let ids = json!(["a", "b", "c"]);
    ok(&mut s, "edit.cut", json!({ "topic": ids }));
    assert_eq!(s.doc().find("sum"), None);
    survives(&mut s, &before);
}

#[test]
fn a_sheet_with_relationships_can_be_removed() {
    let mut s = rich();
    let before = s.doc().clone();
    let result = ok(&mut s, "sheet.remove", json!({ "sheet": "s" }));
    assert_eq!(result["clearedLinks"], 1);
    assert_eq!(s.doc().sheets().len(), 1);
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "sheet.remove", json!({ "sheet": "t" }));
    let last = run(&mut s, "sheet.remove", json!({ "sheet": "s" })).unwrap_err();
    assert!(last.to_string().contains("至少"));
}

#[test]
fn deleting_only_the_parent_lifts_its_children_with_summary_and_boundary() {
    let mut s = rich();
    let before = s.doc().clone();
    let result = ok(&mut s, "edit.deleteSingleTopic", json!({ "topic": "p" }));
    assert_eq!(result["liftedChildren"], 3);
    let root = s.doc().find("r").unwrap();
    let titles: Vec<&str> = s
        .doc()
        .topic(root)
        .unwrap()
        .children()
        .iter()
        .map(|&k| s.doc().topic(k).unwrap().title_str())
        .collect();
    assert_eq!(titles, ["甲", "乙", "丙", "旁"]);
    assert_eq!(field(&s, "r", "summaries").unwrap()[0]["range"], "(1,2)");
    assert_eq!(field(&s, "r", "boundaries").unwrap()[0]["range"], "(2,2)");
    // 连到外框的线还在，连到「父」的线没了。
    let lines = sheet(&s, "relationships");
    let ids: Vec<&Value> = lines.as_array().unwrap().iter().map(|l| &l["id"]).collect();
    assert_eq!(ids, ["l1", "l3"]);
    survives(&mut s, &before);
}

#[test]
fn tree_table_columns_can_be_widened_narrowed_and_reset_in_one_step() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "第一列");
    let b = add(&mut s, &r, "同一列的另一格");
    let deep = add(&mut s, &a, "第二列");
    let wide = add(
        &mut s,
        &r,
        "这一格没有下级，横跨两列，写得很长很长，会把整张表撑得很宽",
    );
    add(&mut s, &b, "细节");
    assert!(
        run(
            &mut s,
            "structure.treeTable.columnWidth",
            json!({"topic": a, "width": 200})
        )
        .is_err(),
        "不是树型表格时拒绝"
    );
    ok(
        &mut s,
        "structure.treeTable",
        json!({"variant": "topTitle"}),
    );
    let cell = |s: &Session, id: &str| {
        let l = mm_layout::layout_sheet(
            s.doc(),
            0,
            &mm_export::FontMeasurer,
            &mm_layout::Metrics::default(),
        )
        .unwrap();
        let key = s.doc().find(id).unwrap();
        let node = l.nodes.iter().position(|n| n.topic == key).unwrap();
        let cell = l.table_cells.iter().find(|c| c.node == Some(node)).unwrap();
        cell.rect
    };
    // 标题行只有标题那么高，不把下面整棵树算进来（docs/format/05 §10 的数值例子）。
    assert!(cell(&s, &r).h < 90.0, "{:?}", cell(&s, &r));
    let before = (cell(&s, &a), cell(&s, &deep), cell(&s, &wide));
    ok(
        &mut s,
        "structure.treeTable.columnWidth",
        json!({"topic": a, "width": 60}),
    );
    ok(
        &mut s,
        "structure.treeTable.columnWidth",
        json!({"topic": deep, "width": 90}),
    );
    // 横跨的长格子跟着折行，不会把列又撑回去。
    assert!((cell(&s, &a).w - 60.0).abs() < 1.5, "{:?}", cell(&s, &a));
    assert!((cell(&s, &b).w - 60.0).abs() < 1.5);
    assert!(
        (cell(&s, &deep).w - 90.0).abs() < 1.5,
        "{:?}",
        cell(&s, &deep)
    );
    assert!(cell(&s, &wide).h > before.2.h, "变窄后折成更多行");
    ok(
        &mut s,
        "structure.treeTable.columnWidth",
        json!({"topic": b, "width": 260}),
    );
    assert!((cell(&s, &a).w - 260.0).abs() < 1.5);
    assert!(
        run(
            &mut s,
            "structure.treeTable.columnWidth",
            json!({"topic": wide, "width": 200})
        )
        .is_err()
    );
    for _ in 0..3 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(
        before,
        (cell(&s, &a), cell(&s, &deep), cell(&s, &wide)),
        "每次改列宽撤销一步"
    );
    ok(&mut s, "edit.redo", json!({}));
    ok(
        &mut s,
        "structure.treeTable.columnWidth",
        json!({"topic": b}),
    );
    assert_eq!(field(&s, &a, "customWidth"), None);
}
