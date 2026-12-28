//! 主题里的小表格。
use super::*;
use serde_json::json;

fn grid(s: &Session, id: &str) -> Option<mm_layout::Grid> {
    mm_session::commands::topic_grid(s, s.doc().find(id).unwrap())
}

#[test]
fn a_topic_table_is_set_read_edited_and_undone() {
    let mut s = Session::blank();
    let id = root(&mut s, 0);
    let before = s
        .doc()
        .topic(s.doc().find(&id).unwrap())
        .unwrap()
        .extra
        .clone();
    let set = ok(
        &mut s,
        "topic.table",
        json!({"topic": id, "rows": [["项目", "数量"], ["苹果", 3], ["梨"]]}),
    );
    assert_eq!(
        set["rows"],
        json!([["项目", "数量"], ["苹果", "3"], ["梨", ""]])
    );
    assert_eq!(set["header"], true);
    let cell = json!({"topic": id, "row": 2, "column": 1, "text": "5"});
    ok(&mut s, "topic.table.cell", cell);
    assert_eq!(grid(&s, &id).unwrap().rows[2], ["梨", "5"]);

    // 只看不改；改表头不动格子。
    let state = s.doc().revision();
    let seen = ok(&mut s, "topic.table", json!({"topic": id}));
    assert_eq!(seen["rows"][2][1], "5");
    assert_eq!(s.doc().revision(), state);
    ok(&mut s, "topic.table", json!({"topic": id, "header": false}));
    assert!(!grid(&s, &id).unwrap().header);

    // 存盘再开还在。
    let dir = TempDir::new("topic-table");
    let path = dir.path("表格.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let again = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(grid(&again, &id), grid(&s, &id));

    for _ in 0..3 {
        ok(&mut s, "edit.undo", json!({}));
    }
    let topic = s.doc().topic(s.doc().find(&id).unwrap()).unwrap();
    assert_eq!(topic.extra, before);

    // 从 Excel 拷来的文字：带引号的格子里可以有换行。
    let text = "名称\t备注\nA\t\"第一行\n第二行\"";
    ok(&mut s, "topic.table", json!({"topic": id, "text": text}));
    assert_eq!(grid(&s, &id).unwrap().rows[1][1], "第一行\n第二行");
    ok(&mut s, "topic.table", json!({"topic": id, "clear": true}));
    assert!(grid(&s, &id).is_none());
}

#[test]
fn a_topic_table_refuses_bad_input_and_shapes_it_does_not_know() {
    let mut s = Session::blank();
    let id = root(&mut s, 0);
    let wide = vec!["格"; 21];
    for rows in [
        json!([]),
        json!([[]]),
        json!([wide]),
        json!(["一行"]),
        json!([[["套"]]]),
    ] {
        assert!(run(&mut s, "topic.table", json!({"topic": id, "rows": rows})).is_err());
    }
    assert!(run(&mut s, "topic.table", json!({"topic": id, "header": true})).is_err());
    assert!(!s.is_dirty());
    ok(
        &mut s,
        "topic.table",
        json!({"topic": id, "rows": [["一"]]}),
    );
    let far = json!({"topic": id, "row": 1, "column": 0, "text": "二"});
    assert!(run(&mut s, "topic.table.cell", far).is_err());

    // 以后的版本换了写法：不画、不改、不删，原样留着。
    let later = json!([{"provider": "ramo.table", "content": {"rows": [[{"formula": "=1"}]]}}]);
    let content = json!([{"id": "sheet", "class": "sheet", "title": "画布", "rootTopic":
        {"id": "r", "class": "topic", "title": "根", "extensions": later}}]);
    let mut s = from_content(&content.to_string());
    for args in [json!({"clear": true}), json!({"rows": [["新"]]})] {
        let mut args = args;
        args["topic"] = json!("r");
        assert!(run(&mut s, "topic.table", args).is_err());
    }
    assert!(!s.is_dirty());
}

#[test]
fn a_topic_table_takes_room_and_reaches_every_export_and_the_filter() {
    let mut s = Session::blank();
    let id = root(&mut s, 0);
    let a = add(&mut s, &id, "采购");
    add(&mut s, &id, "别的");
    let height = |s: &Session, id: &str| {
        let doc = s.doc();
        let all = mm_layout::layout_sheet(doc, 0, &mm_export::FontMeasurer, &Default::default());
        let key = doc.find(id).unwrap();
        let node = all.unwrap().nodes.into_iter().find(|n| n.topic == key);
        node.unwrap()
    };
    let before = height(&s, &a).rect;
    let rows = json!([["品名", "单价"], ["砂纸|细", "¥1,200"], ["<胶水>", "8"]]);
    ok(&mut s, "topic.table", json!({"topic": a, "rows": rows}));
    let node = height(&s, &a);
    let grid = node.grid.as_ref().unwrap();
    assert!(node.rect.h > before.h + 3.0 * grid.size);
    let (all, title) = (grid.rect(), node.text);
    assert!(all.y >= title.bottom() && all.bottom() <= node.rect.h);
    assert!(all.x >= 0.0 && all.right() <= node.rect.w);
    // 价格靠右，品名靠左，每行字都在自己的格子里。
    for line in grid.lines() {
        assert_eq!(line.right, matches!(line.text, "¥1,200" | "8"), "{line:?}");
        let inside = if line.right {
            line.x - 1.0
        } else {
            line.x + 1.0
        };
        assert!(grid.cell_at(inside, line.top + 1.0).is_some());
    }
    assert_eq!(
        grid.cell_at(all.right() - 2.0, all.bottom() - 2.0),
        Some((2, 1))
    );
    assert_eq!(grid.cell_at(all.x - 1.0, all.y + 1.0), None);

    let dir = TempDir::new("topic-table-export");
    let layout = mm_layout::layout_sheet(s.doc(), 0, &mm_export::FontMeasurer, &Default::default());
    let svg = mm_export::svg(s.doc(), &layout.unwrap());
    assert!(svg.contains("¥1,200") && svg.contains("&lt;胶水&gt;"));
    let md = dir.path("图.md");
    ok(&mut s, "export.markdown", json!({ "path": md }));
    let md = std::fs::read_to_string(md).unwrap();
    let table = "| 品名 | 单价 |\n| --- | --- |\n| 砂纸\\|细 | ¥1,200 |\n";
    assert!(md.contains(table), "{md}");

    let found = ok(
        &mut s,
        "view.filter",
        json!({"when": "textContains", "value": "胶水"}),
    );
    let page = s.shown(0).unwrap();
    assert_eq!(page.hits, [s.doc().find(&a).unwrap()], "{found}");
}
