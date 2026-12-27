//! 标题的局部格式：改字不丢格式、Markdown 往返、高亮和局部链接。
use crate::field_render::{layout0, svg};
use crate::*;

fn markdown(s: &Session, topic: &str) -> String {
    s.title_markdown(s.doc().find(topic).unwrap())
}

fn title(s: &Session, topic: &str) -> String {
    let doc = s.doc();
    doc.topic(doc.find(topic).unwrap())
        .unwrap()
        .title_str()
        .to_string()
}

/// 以前改了标题，画面上还是旧的分段文字。
#[test]
fn editing_a_rich_title_changes_what_is_drawn_and_keeps_the_formatting() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let runs = json!([{"text": "红色", "fo:color": "#FF0000"}, {"text": "黑色"}]);
    ok(&mut s, "topic.richText", json!({"topic": r, "runs": runs}));
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "红字色黑色"}),
    );
    let runs = field(&s, &r, "attributedTitle").unwrap();
    assert_eq!(
        runs,
        json!([{"text": "红字色", "fo:color": "#FF0000"}, {"text": "黑色"}])
    );
    let shown: String = layout0(&s).nodes[0]
        .spans
        .iter()
        .flatten()
        .map(|p| p.text.clone())
        .collect();
    assert_eq!(shown, "红字色黑色");
    // 有格式的字全删掉后，不留空的分段。
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "黑色"}),
    );
    assert!(field(&s, &r, "attributedTitle").is_none());
}

#[test]
fn markdown_titles_survive_a_round_trip() {
    let mut s = Session::blank_seeded(2);
    let r = root(&mut s, 0);
    for (source, plain) in [
        ("**重要**事项", "重要事项"),
        ("先 *看* 再 ~~删~~ 改", "先 看 再 删 改"),
        ("==高亮==和`let x = 1`", "高亮和let x = 1"),
        ("去[官网](<https://example.com/a?b=1>)看", "去官网看"),
        ("2 * 3 * 4 = 24", "2 * 3 * 4 = 24"),
        ("***又粗又斜***", "又粗又斜"),
        ("第一行\n**第二行**", "第一行\n第二行"),
    ] {
        let out = ok(
            &mut s,
            "topic.markdown",
            json!({"topic": r, "markdown": source}),
        );
        assert_eq!(out["title"], plain, "{source}");
        assert_eq!(title(&s, &r), plain);
        let written = markdown(&s, &r);
        let again = ok(
            &mut s,
            "topic.markdown",
            json!({"topic": r, "markdown": written}),
        );
        assert_eq!(
            (&again["changed"], &again["title"]),
            (&json!(false), &json!(plain)),
            "{written}"
        );
    }
    // 本来就带星号的普通标题，编辑框里看到的写法读回来还是原样。
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "**不是粗体**"}),
    );
    let written = markdown(&s, &r);
    ok(
        &mut s,
        "topic.markdown",
        json!({"topic": r, "markdown": written}),
    );
    assert_eq!(title(&s, &r), "**不是粗体**");
    assert!(field(&s, &r, "attributedTitle").is_none());
}

#[test]
fn part_of_a_title_can_be_highlighted_and_linked() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "请看官网说明"}),
    );
    let before = s.doc().clone();
    let part = |format: &str, value: Value| json!({"topic": r, "fromChar": 2, "toChar": 4, "format": format, "value": value});
    ok(&mut s, "text.part", part("highlight", json!("#FFF176")));
    ok(
        &mut s,
        "text.part",
        part("link", json!("https://example.com")),
    );
    let runs = field(&s, &r, "attributedTitle").unwrap();
    assert_eq!(
        runs[1],
        json!({"text": "官网", "fo:background-color": "#FFF176"})
    );
    let layout = layout0(&s);
    let spans = layout.nodes[0].spans.clone().unwrap();
    let linked: Vec<_> = spans.iter().filter(|p| p.link.is_some()).collect();
    assert_eq!((linked.len(), linked[0].text.as_str()), (1, "官网"));
    assert!(linked[0].underline && linked[0].mark.is_some());
    let image = svg(&mut s, 0);
    assert_eq!(image.matches("title-mark").count(), 1);
    // 白字压在浅黄底上看不清，换成看得清的。
    assert!(linked[0].ink(mm_layout::Color::WHITE) != mm_layout::Color::WHITE);
    // 前面加字，链接跟着文字走。
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "大家请看官网说明"}),
    );
    let spans = layout0(&s).nodes[0].spans.clone().unwrap();
    let linked: String = spans
        .iter()
        .filter(|p| p.link.is_some())
        .map(|p| p.text.clone())
        .collect();
    assert_eq!(linked, "官网");
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "请看官网说明"}),
    );
    ok(&mut s, "text.part", json!({"topic": r, "format": "clear"}));
    assert!(s.doc().content_eq(&before), "清掉后和没用过一样");
    for url in ["javascript:alert(1)", "官网", "file:///etc/passwd"] {
        assert!(
            run(&mut s, "text.part", part("link", json!(url))).is_err(),
            "{url}"
        );
    }
    assert!(
        run(
            &mut s,
            "text.part",
            json!({"topic": r, "format": "bold", "fromChar": 4, "toChar": 9})
        )
        .is_err()
    );
}

#[test]
fn markdown_reports_plain_text_changes() {
    let mut s = Session::blank_seeded(228);
    let r = root(&mut s, 0);
    let args = json!({"topic":r, "markdown":"a plain title"});
    assert_eq!(ok(&mut s, "topic.markdown", args.clone())["changed"], true);
    assert_eq!(ok(&mut s, "topic.markdown", args)["changed"], false);
}

#[test]
fn details_wrap_below_title_and_can_be_hidden_independently_of_notes() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"目录","notes":{"plain":{"content":"笔记"}}}"#,
    );
    let before = s.doc().clone();
    let rect = layout0(&s).nodes[0].rect;
    let text = format!("计划 & 说明\n{}", "先买票".repeat(30));
    ok(&mut s, "topic.details", json!({"topic":"r","text":text}));
    let l = layout0(&s);
    let n = &l.nodes[0];
    let d = n.details.as_ref().unwrap();
    assert!(d.y >= n.text.bottom());
    assert!(d.text.lines().count() > 2);
    assert!(d.y + d.line_height * d.text.lines().count() as f32 <= n.rect.h);
    assert!(svg(&mut s, 0).contains("计划 &amp; 说明"));
    ok(&mut s, "topic.toggleDetails", json!({"topic":"r"}));
    assert_eq!(layout0(&s).nodes[0].rect, rect);
    assert!(!svg(&mut s, 0).contains("topic-details"));
    assert_eq!(field(&s, "r", "notes").unwrap()["plain"]["content"], "笔记");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(layout0(&s).nodes[0].details, n.details);
    ok(&mut s, "topic.details", json!({"topic":"r","text":""}));
    assert!(s.doc().content_eq(&before));
    let mut newer = from_root(
        r#"{"id":"r","class":"topic","title":"目录","extensions":[{"provider":"ramo.details","content":{"text":["复杂结构"]}}]}"#,
    );
    let before = newer.doc().clone();
    assert!(
        run(
            &mut newer,
            "topic.details",
            json!({"topic":"r","text":"test"})
        )
        .is_err()
    );
    assert!(newer.doc().content_eq(&before));
}

#[test]
fn details_follow_expanded_matrix_title_and_row() {
    let mut s = Session::blank_seeded(211);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "A");
    let row = add(&mut s, &t, "B");
    add(
        &mut s,
        &row,
        "Long cell content that makes the title stretch",
    );
    for topic in [&t, &row] {
        ok(
            &mut s,
            "topic.details",
            json!({"topic":topic,"text":"Details wider than label"}),
        );
    }
    ok(
        &mut s,
        "structure.matrix",
        json!({"topic":t,"variant":"row"}),
    );
    let l = layout0(&s);
    assert!(!l.table_cells.is_empty());
    for id in [&t, &row] {
        let n = l
            .nodes
            .iter()
            .find(|n| n.topic == s.doc().find(id).unwrap())
            .unwrap();
        let d = n.details.as_ref().unwrap();
        let width =
            mm_layout::TextMeasurer::measure(&mm_layout::EstimateMeasurer, &d.text, d.size).w;
        assert!(
            d.y >= n.text.bottom() && d.x >= 0. && d.x + width <= n.rect.w + 0.1,
            "{d:?} {:?}",
            n.rect
        );
        assert!(
            (d.x + width / 2.0 - n.rect.w / 2.0).abs() < 0.1,
            "{d:?} {:?}",
            n.rect
        );
    }
}

fn check_table_contents(cmd: &str, variant: &str) {
    let mut s = from_root(
        r#"{"id":"r","title":"表","labels":["1","2","3"],"children":{"attached":[{"id":"a","title":"图","labels":["上","中","下"],"image":{"src":"xap:resources/sample.png","width":50,"height":50}},{"id":"b","title":"另一个主题"},{"id":"c","title":"最后一行"}]}}"#,
    );
    ok(&mut s, cmd, json!({"topic":"r","variant":variant}));
    let l = layout0(&s);
    assert_eq!(l.table_cells.len(), 4);
    assert!(l.nodes[1].image.is_some());
    for cell in &l.table_cells {
        let node = &l.nodes[cell.node.unwrap()];
        let area = cell.rect;
        let inside = |r: mm_layout::Rect| {
            assert!(
                area.x <= r.x + 0.1
                    && area.y <= r.y + 0.1
                    && area.right() + 0.1 >= r.right()
                    && area.bottom() + 0.1 >= r.bottom(),
                "{cmd}/{variant}: {r:?} outside {area:?}"
            );
        };
        inside(node.rect);
        if let Some(image) = &node.image {
            inside(node.absolute(image.rect));
        }
        for (_, label) in &node.labels {
            let bounds = node.absolute(*label);
            inside(bounds);
            if cmd == "structure.grid" && node.image.is_some() {
                assert!(
                    area.bottom() - bounds.bottom() >= 15.9,
                    "网格标签也要留出 16 的下边距，实际为 {}",
                    area.bottom() - bounds.bottom()
                );
            }
        }
    }
}
#[test]
fn labels_fit_grid_cells() {
    check_table_contents("structure.grid", "standard");
    check_table_contents("structure.grid", "brainstorming");
}
#[test]
fn labels_fit_tree_table_cells() {
    check_table_contents("structure.treeTable", "topTitle");
    check_table_contents("structure.treeTable", "leftTitle");
}

#[test]
fn markdown_and_title_tags_use_one_undo_step() {
    let mut s = Session::blank_seeded(9127);
    let r = root(&mut s, 0);
    let before = s.doc().clone();
    ok(
        &mut s,
        "topic.markdown",
        json!({"topic":r,"markdown":"**预算** [附件](https://example.org) @李 #财务","parseTags":true}),
    );
    assert_eq!(title(&s, &r), "预算 附件");
    assert!(markdown(&s, &r).contains("**预算**"));
    assert!(markdown(&s, &r).contains("https://example.org"));
    assert_eq!(field(&s, &r, "labels"), Some(json!(["财务"])));
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
}

#[test]
fn large_map_retains_topic_positions_after_saving_and_reopening() {
    let dir = TempDir::new("positions-reopen");
    let path = dir.path("map.xmind");
    let branches:Vec<_>=(0..100).map(|i|{
        let leaves:Vec<_>=(0..100).map(|j|{
            json!({"id":format!("leaf-{i}-{j}"),"title":format!("记录 {i} / {j}")})
        }).collect();
        json!({"id":format!("branch-{i}"),"title":format!("分支 {i}"),"children":{"attached":leaves}})
    }).collect();
    let mut s = from_root(
        &json!({"id":"root","title":"大图","children":{"attached":branches}}).to_string(),
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":"leaf-93-16","title":"编辑后的多行\n标题"}),
    );
    assert!(s.is_dirty());
    let before = layout0(&s);
    assert_eq!(before.nodes.len(), 10101);
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    let after = layout0(&reopened);
    let positions: std::collections::HashMap<_, _> = after
        .nodes
        .iter()
        .map(|n| (&reopened.doc().topic(n.topic).unwrap().id, n.rect))
        .collect();
    assert_eq!(positions.len(), before.nodes.len());
    for n in &before.nodes {
        let id = &s.doc().topic(n.topic).unwrap().id;
        assert_eq!(positions[id], n.rect, "{id}");
    }
}

#[test]
fn imported_multiline_title_has_styled_emoji_and_markers_on_first_draw() {
    let mut s = from_root(
        r##"{"id":"r","title":"图","children":{"attached":[{"id":"a","title":"第一行\n✨ 重点","attributedTitle":[{"text":"第一行\n"},{"text":"✨ 重点","fo:color":"#223344"}],"markers":[{"markerId":"priority-2"},{"markerId":"flag-red"}]}]}}"##,
    );
    let l = layout0(&s);
    let n = &l.nodes[1];
    let rows = n.span_rows();
    assert_eq!(rows.len(), 2);
    let second = &rows[1].0[0];
    assert_eq!(second.text, "✨ 重点");
    assert_eq!(n.markers.len(), 2);
    assert!(n.markers.iter().all(|m| m.x + m.size <= n.text.x));
    let out = svg(&mut s, 0);
    assert!(out.contains("第一行"));
    assert!(out.contains("✨ 重点"));
    assert!(out.to_lowercase().contains("#223344"));
}

#[test]
fn grid_title_excludes_other_rows_and_empty_cells_hold_their_place() {
    let mut s = Session::blank_seeded(31);
    let r = root(&mut s, 0);
    let zh = "地点\n城市灯光照不到的地方，先找好路再出门。".repeat(3);
    let en = "When can we see the brightest stars tonight?\nCheck the sky.".repeat(3);
    for title in [&zh[..], &en[..], "", "物品\n清单"] {
        add(&mut s, &r, title);
    }
    for variant in ["standard", "brainstorming"] {
        ok(
            &mut s,
            "structure.grid",
            json!({"topic":r,"variant":variant}),
        );
        let l = layout0(&s);
        let cells = &l.table_cells;
        assert_eq!(cells.len(), 5);
        let root = &l.nodes[0];
        let first = cells.iter().find(|c| c.node == Some(0)).unwrap();
        let occupied = root.occupied();
        assert!(
            (first.rect.h - occupied.h - 16.).abs() < 0.1,
            "{variant}: {:?} {occupied:?}",
            first.rect
        );
        if variant == "standard" {
            assert!((first.rect.y - occupied.y).abs() < 0.1);
        } else {
            assert!(
                (first.rect.center_y() - occupied.center_y()).abs() < 0.1,
                "头脑风暴标题上下留白相等"
            );
        }
        for cell in cells.iter().filter(|c| c.node != Some(0)) {
            let n = &l.nodes[cell.node.unwrap()];
            assert!(n.rect.w > 0. && n.rect.h > 0.);
            assert!(n.rect.y >= cell.rect.y + 15.9 && n.rect.bottom() <= cell.rect.bottom() - 15.9);
            assert!(n.rect.x >= cell.rect.x + 21.9 && n.rect.right() <= cell.rect.right() - 21.9);
        }
    }
}
