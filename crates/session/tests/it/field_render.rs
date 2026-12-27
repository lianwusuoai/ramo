//! 原来「只写字段」的样式命令：写进文件的值要真的画出来。
//! 每个测试守住一种渲染：改动读取或画法时，字段写进去了却不再生效就会失败。

use super::*;

pub(crate) fn layout0(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

fn layout_of(s: &Session, sheet: usize) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        sheet,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

pub(crate) fn svg(s: &mut Session, sheet: usize) -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = TempDir::new(&format!("field-render-{n}"));
    let path = dir.path("out.svg");
    ok(
        s,
        "file.export.svg",
        json!({ "path": path, "sheet": sheet }),
    );
    std::fs::read_to_string(&path).unwrap()
}

fn node<'a>(layout: &'a mm_layout::SheetLayout, s: &Session, id: &str) -> &'a mm_layout::Placed {
    let key = s.doc().find(id).unwrap();
    layout.nodes.iter().find(|n| n.topic == key).unwrap()
}

/// 中心主题下两个主分支，A 有三个子主题。
fn sample() -> (Session, String, String, String, [String; 3]) {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支甲");
    let b = add(&mut s, &r, "分支乙");
    let kids = [
        add(&mut s, &a, "子一"),
        add(&mut s, &a, "子二"),
        add(&mut s, &a, "mixed case words"),
    ];
    (s, r, a, b, kids)
}

#[test]
fn boundary_style_uses_the_keys_original_files_write() {
    // 原版文件里外框标题色写作 fo:color（公开样本 44 次），命令写 line-color 等短横线键。
    let mut s = from_root(
        r##"{"id":"r","title":"中心","children":{"attached":[{"id":"a","title":"甲","children":{"attached":[{"id":"a1","title":"一"},{"id":"a2","title":"二"}]},
            "boundaries":[{"id":"b","range":"(0,1)","title":"框题","style":{"id":"bs","properties":{"fo:color":"#123456","fo:font-size":"22pt","line-color":"#AB0000","line-width":"5","shape-class":"org.xmind.boundaryShape.rect"}}}]}]}}"##,
    );
    let out = svg(&mut s, 0);
    assert!(
        out.contains(r##"font-size="22.0" fill="#123456">框题"##),
        "{out}"
    );
    assert!(
        out.contains(r##"rx="0.0""##) && out.contains(r##"stroke="#AB0000" stroke-width="5.0""##)
    );

    let mut hidden = from_content(
        &json!([{"id":"s","class":"sheet","title":"画布","showBoundaryTitle":false,
            "rootTopic": serde_json::from_str::<Value>(
                r##"{"id":"r","title":"中心","children":{"attached":[{"id":"a","title":"甲","children":{"attached":[{"id":"a1","title":"一"}]},"boundaries":[{"id":"b","range":"(0,0)","title":"框题"}]}]}}"##
            ).unwrap()}])
        .to_string(),
    );
    assert!(!svg(&mut hidden, 0).contains("框题"));
}

#[test]
fn relationship_shape_and_title_style_render() {
    let (mut s, _r, a, b, _) = sample();
    let rel = ok(&mut s, "rel.add", json!({ "topic": [a, b] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "rel.editTitle",
        json!({ "relationship": rel, "title": "联系题" }),
    );
    ok(
        &mut s,
        "style.rel.shape",
        json!({ "relationship": rel, "value": "org.xmind.relationshipShape.straight" }),
    );
    ok(
        &mut s,
        "style.rel.text",
        json!({ "relationship": rel, "color": "#FF0000", "fontSize": "24pt" }),
    );
    let l = layout0(&s);
    let r = &l.relationships[0];
    // 直线：两个控制点都在端点连线上。
    let [p, u, v, q] = r.points;
    let cross = |m: (f32, f32)| ((q.0 - p.0) * (m.1 - p.1) - (q.1 - p.1) * (m.0 - p.0)).abs();
    assert!(cross(u) < 1.0 && cross(v) < 1.0, "{:?}", r.points);
    assert_eq!(r.title_size, 24.0);
    let out = svg(&mut s, 0);
    assert!(
        out.contains(r##"font-size="24.0" fill="#FF0000">联系题"##),
        "{out}"
    );
}

#[test]
fn summary_entry_style_sets_bracket_shape_color_and_pattern() {
    let (mut s, _r, a, _b, _) = sample();
    ok(
        &mut s,
        "topic.addSummary",
        json!({ "topic": a, "start": 0, "end": 1 }),
    );
    let outline = ok(&mut s, "doc.outline", json!({}));
    let summary = outline
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["kind"] == "summary")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "style.summary.shape",
        json!({ "topic": summary, "value": "square" }),
    );
    ok(
        &mut s,
        "style.summary.line",
        json!({ "topic": summary, "color": "#E53935", "width": "3pt", "pattern": "dash" }),
    );
    let l = layout0(&s);
    let key = s.doc().find(&summary).unwrap();
    let index = l.nodes.iter().position(|n| n.topic == key).unwrap();
    let link = l.links.iter().find(|k| k.node == index).unwrap();
    assert_eq!(link.color, mm_layout::Color::parse("#E53935").unwrap());
    assert_eq!(link.width, 3.0);
    assert_eq!(link.pattern, mm_layout::LinePattern::Dash);
    assert!(matches!(link.shape, mm_layout::Connector::Path(_)));
}

#[test]
fn text_case_and_alignment_change_the_drawn_title() {
    let (mut s, _r, _a, _b, kids) = sample();
    ok(
        &mut s,
        "text.transform",
        json!({ "topic": kids[2], "value": "uppercase" }),
    );
    let l = layout0(&s);
    assert_eq!(
        node(&l, &s, &kids[2]).wrapped_title.as_deref(),
        Some("MIXED CASE WORDS")
    );
    // 只改显示，标题本身不变。
    let key = s.doc().find(&kids[2]).unwrap();
    assert_eq!(s.doc().topic(key).unwrap().title_str(), "mixed case words");

    ok(
        &mut s,
        "text.align",
        json!({ "topic": kids[2], "value": "right" }),
    );
    let out = svg(&mut s, 0);
    assert!(out.contains(r#"text-anchor="end""#), "{out}");
}

#[test]
fn sheet_wide_line_width_and_font_reach_every_topic() {
    let (mut s, _r, a, _b, kids) = sample();
    ok(&mut s, "map.branchLineWidth", json!({ "value": "6pt" }));
    ok(&mut s, "map.globalFont", json!({ "value": "Courier New" }));
    let l = layout0(&s);
    assert_eq!(node(&l, &s, &a).style.line_width, 6.0);
    assert_eq!(node(&l, &s, &kids[0]).style.line_width, 6.0);
    assert_eq!(
        node(&l, &s, &kids[0]).style.font_family.as_deref(),
        Some("Courier New")
    );
    assert!(svg(&mut s, 0).contains("font-family=\"'Courier New', "));
}

#[test]
fn tapered_lines_and_branch_end_arrows_are_drawn() {
    let (mut s, _r, a, _b, _) = sample();
    ok(&mut s, "map.taperedLine", json!({ "enabled": true }));
    ok(
        &mut s,
        "style.branchEndArrow",
        json!({ "topic": a, "value": "org.xmind.arrowShape.triangle" }),
    );
    let l = layout0(&s);
    let tapered = l
        .links
        .iter()
        .filter(|k| k.taper_outline(&l.nodes).is_some())
        .count();
    assert_eq!(tapered, 2, "中心主题发出的两条主分支线渐细");
    let arrows = l
        .links
        .iter()
        .filter(|k| k.end_arrow(&l.nodes).is_some())
        .count();
    // 分支甲自己的线（渐细，不另画箭头）不计；它的三个子主题沿用 arrow-end-class。
    assert!(arrows >= 3, "{arrows}");
    let out = svg(&mut s, 0);
    assert!(out.contains(r#"class="tapered""#) && out.contains(r#"class="branch-arrow""#));
}

#[test]
fn branch_palette_on_a_topic_colors_its_child_branches() {
    let (mut s, r, a, b, _) = sample();
    ok(
        &mut s,
        "style.branchColored",
        json!({ "topic": r, "value": "clay" }),
    );
    let l = layout0(&s);
    let (ca, cb) = (
        node(&l, &s, &a).style.line_color,
        node(&l, &s, &b).style.line_color,
    );
    assert_ne!(ca, cb, "两个主分支分到配色里不同的颜色");
}

#[test]
fn grid_reads_extended_style_columns_cells_and_alignment() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "org.xmind.ui.grid" }),
    );
    for t in ["格一", "格二", "格三"] {
        add(&mut s, &r, t);
    }
    let rows = |l: &mm_layout::SheetLayout| {
        let mut ys: Vec<i32> = l
            .table_cells
            .iter()
            .filter(|c| c.kind == mm_layout::CellKind::Content)
            .map(|c| c.rect.y as i32)
            .collect();
        ys.dedup();
        ys.len()
    };
    assert_eq!(rows(&layout0(&s)), 2, "默认两列，三个子主题两行");
    ok(
        &mut s,
        "style.grid.columns",
        json!({ "topic": r, "columns": 1 }),
    );
    ok(
        &mut s,
        "style.grid.cellFill",
        json!({ "topic": r, "color": "#FFCC00" }),
    );
    ok(
        &mut s,
        "style.grid.cellBorder",
        json!({ "topic": r, "color": "#FF00FF", "width": "3pt" }),
    );
    let l = layout0(&s);
    assert_eq!(rows(&l), 3);
    let cell = l
        .table_cells
        .iter()
        .find(|c| c.kind == mm_layout::CellKind::Content)
        .unwrap();
    let look = cell.style.as_ref().unwrap();
    assert_eq!(look.fill.map(|f| f.0), mm_layout::Color::parse("#FFCC00"));
    assert_eq!(look.stroke, mm_layout::Color::parse("#FF00FF"));
    assert_eq!(look.stroke_width, 3.0);
    // 默认左上对齐：子主题离格左边 22、上边 16。
    let n = &l.nodes[cell.node.unwrap()];
    assert!(
        (n.rect.x - cell.rect.x - 22.0).abs() < 0.5,
        "{:?} {:?}",
        n.rect,
        cell.rect
    );
    ok(
        &mut s,
        "style.grid.cellAlign",
        json!({ "topic": r, "align": "center" }),
    );
    let l = layout0(&s);
    let cell = &l
        .table_cells
        .iter()
        .find(|c| c.kind == mm_layout::CellKind::Content)
        .unwrap();
    let n = &l.nodes[cell.node.unwrap()];
    assert!(((n.rect.x + n.rect.w / 2.0) - (cell.rect.x + cell.rect.w / 2.0)).abs() < 0.5);
}

#[test]
fn compact_mode_tightens_spacing() {
    let (mut s, _r, a, _b, kids) = sample();
    let gap = |s: &Session| {
        let l = layout0(s);
        node(&l, s, &kids[0]).rect.x - node(&l, s, &a).rect.right()
    };
    let before = gap(&s);
    ok(&mut s, "map.compact", json!({ "enabled": true }));
    assert!(gap(&s) < before, "紧凑模式父子间距变小");
}

#[test]
fn background_texture_is_drawn() {
    let (mut s, ..) = sample();
    ok(
        &mut s,
        "map.texture",
        json!({ "style": "dots", "density": "dense" }),
    );
    let l = layout0(&s);
    let t = l.texture.as_ref().unwrap();
    assert!(t.dots);
    assert_eq!(t.spacing, 9.0);
    assert!(svg(&mut s, 0).contains(r#"class="texture""#));
}

#[test]
fn free_positioning_moves_main_branches_by_their_position() {
    let (mut s, r, a, _b, _) = sample();
    // 不开自由定位时主分支不能按位移移动。
    assert!(
        run(
            &mut s,
            "topic.move",
            json!({ "topic": a, "dx": 10, "dy": 10 })
        )
        .is_err()
    );
    ok(&mut s, "map.freeBranch", json!({ "enabled": true }));
    let before = layout0(&s);
    let at = |l: &mm_layout::SheetLayout, s: &Session, id: &str| {
        let n = node(l, s, id);
        (n.rect.x, n.rect.y)
    };
    let (x0, y0) = at(&before, &s, &a);
    ok(
        &mut s,
        "topic.move",
        json!({ "topic": a, "dx": -300, "dy": 120 }),
    );
    let after = layout0(&s);
    let (x1, y1) = at(&after, &s, &a);
    assert!((x1 - x0 + 300.0).abs() < 1.0 && (y1 - y0 - 120.0).abs() < 1.0);
    // 关掉自由定位后 position 被忽略，回到自动排位。
    ok(&mut s, "map.freeBranch", json!({ "enabled": false }));
    let (x2, _) = at(&layout0(&s), &s, &a);
    assert!((x2 - x0).abs() < 1.0);
    let _ = r;
}

#[test]
fn relationships_and_floating_topics_follow_colors_when_asked() {
    let (mut s, _r, a, b, kids) = sample();
    ok(&mut s, "map.coloredBranch", json!({ "value": "bay" }));
    ok(&mut s, "rel.add", json!({ "topic": [kids[0], b] }));
    let target = node(&layout0(&s), &s, &b).style.line_color;
    assert_ne!(layout0(&s).relationships[0].stroke, target);
    ok(&mut s, "map.relLineFollowTopic", json!({ "enabled": true }));
    assert_eq!(layout0(&s).relationships[0].stroke, target);

    let f = ok(
        &mut s,
        "topic.addFloating",
        json!({ "x": 400, "y": -300, "title": "自由" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let fill = |s: &Session| node(&layout0(s), s, &f).style.fill;
    let before = fill(&s);
    ok(&mut s, "map.autoColorFloating", json!({ "enabled": true }));
    assert_ne!(fill(&s), before);
    let _ = a;
}

#[test]
fn callout_shape_is_read_back_from_callout_shape_class() {
    let (mut s, _r, _a, b, _) = sample();
    ok(&mut s, "topic.addCallout", json!({ "topic": b }));
    let outline = ok(&mut s, "doc.outline", json!({}));
    let callout = outline
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["kind"] == "callout")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(
        &mut s,
        "style.callout.shape",
        json!({ "topic": callout, "value": "ellipse" }),
    );
    let l = layout_of(&s, 0);
    assert_eq!(
        node(&l, &s, &callout).style.shape,
        mm_layout::Shape::Ellipse
    );
}
