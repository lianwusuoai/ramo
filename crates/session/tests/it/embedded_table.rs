//! 嵌在导图分支里的矩阵（`org.xmind.ui.spreadsheet`）：排成真正的行列网格，
//! 不和别的分支重叠，命令照常可用，不动文件里的扩展。
//! 用例的数据形状取自公开样本（列登记、缺格、同格多个、无标签），内容是自编的。

use super::*;
use mm_layout::{CellKind, Rect, SheetLayout, TableCell};

const MATRIX: &str = "org.xmind.ui.spreadsheet";
const BY_COLUMN: &str = "org.xmind.ui.spreadsheet.column";

fn layout(s: &Session) -> SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

fn at(s: &Session, l: &SheetLayout, id: &str) -> usize {
    let key = s.doc().find(id).unwrap();
    l.nodes.iter().position(|n| n.topic == key).unwrap()
}

fn rect(s: &Session, l: &SheetLayout, id: &str) -> Rect {
    l.nodes[at(s, l, id)].rect
}

fn cells<'a>(s: &Session, l: &'a SheetLayout, table: &str) -> Vec<&'a TableCell> {
    let table = at(s, l, table);
    l.table_cells.iter().filter(|c| c.table == table).collect()
}

fn headers(s: &Session, l: &SheetLayout, table: &str) -> Vec<String> {
    cells(s, l, table)
        .iter()
        .filter_map(|c| c.text.clone())
        .collect()
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        w: a.right().max(b.right()) - x,
        h: a.bottom().max(b.bottom()) - y,
    }
}

fn outer(s: &Session, l: &SheetLayout, table: &str) -> Rect {
    let cells = cells(s, l, table);
    assert!(!cells.is_empty(), "{table} 没有画成表格");
    cells.iter().map(|c| c.rect).reduce(union).unwrap()
}

/// 格线占的一点宽度不算重叠。
fn inset(r: Rect, by: f32) -> Rect {
    Rect {
        x: r.x + by,
        y: r.y + by,
        w: r.w - by * 2.0,
        h: r.h - by * 2.0,
    }
}

fn holds(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - 0.1
        && inner.y >= outer.y - 0.1
        && inner.right() <= outer.right() + 0.1
        && inner.bottom() <= outer.bottom() + 0.1
}

fn below(l: &SheetLayout, mut node: usize, ancestor: usize) -> bool {
    loop {
        if node == ancestor {
            return true;
        }
        match l.nodes[node].parent {
            Some(p) => node = p,
            None => return false,
        }
    }
}

/// 任何内嵌表格都该满足的几何：主题互不重叠、格子互不重叠、主题在自己的格子里、
/// 表格以外的主题不压到表格上、表格内部没有连线。
fn assert_sound(s: &Session, l: &SheetLayout, what: &str) {
    let name = |i: usize| s.doc().topic(l.nodes[i].topic).unwrap().id.clone();
    for (i, a) in l.nodes.iter().enumerate() {
        for (j, b) in l.nodes.iter().enumerate().skip(i + 1) {
            // 单元格自己是表格时，里层标题占着外层的格子，但主题盒之间仍不相交。
            assert!(
                !inset(a.occupied(), 0.1).intersects(&inset(b.occupied(), 0.1)),
                "{what}：主题 {} 和 {} 重叠 {:?} {:?}",
                name(i),
                name(j),
                a.rect,
                b.rect
            );
        }
    }
    let mut tables: Vec<usize> = l.table_cells.iter().map(|c| c.table).collect();
    tables.dedup();
    for table in tables {
        let mine: Vec<&TableCell> = l.table_cells.iter().filter(|c| c.table == table).collect();
        for (i, a) in mine.iter().enumerate() {
            for b in &mine[i + 1..] {
                assert!(
                    !inset(a.rect, 1.0).intersects(&inset(b.rect, 1.0)),
                    "{what}：格子重叠 {a:?} {b:?}"
                );
            }
            if let Some(node) = a.node {
                assert!(
                    holds(a.rect, l.nodes[node].occupied()),
                    "{what}：主题 {} 超出格子 {:?} {:?}",
                    name(node),
                    l.nodes[node].rect,
                    a.rect
                );
            }
        }
        let whole = mine.iter().map(|c| c.rect).reduce(union).unwrap();
        for i in 0..l.nodes.len() {
            let r = l.nodes[i].occupied();
            if below(l, i, table) {
                assert!(holds(whole, r), "{what}：表格里的 {} 跑出表格", name(i));
            } else {
                assert!(
                    !inset(r, 0.1).intersects(&inset(whole, 1.0)),
                    "{what}：{} 压在表格上",
                    name(i)
                );
            }
        }
        for link in &l.links {
            let inside = mine.iter().any(|c| c.node == Some(link.node));
            assert!(
                !inside || link.node == table,
                "{what}：表格里不该有连到 {} 的线",
                name(link.node)
            );
        }
    }
}

/// 列登记在表格主题自己的 `columns` 里，单元格在文件里的顺序和列顺序不同。
/// `p` 是标识前缀，便于一张图里放几个表格。
fn table(p: &str, class: &str) -> Value {
    json!({
        "id": p, "title": "对照表", "structureClass": class,
        "extensions": [{"provider": MATRIX, "content": [
            {"name": "columns", "content": [
                {"name": "column", "content": "防守", "attrs": {}},
                {"name": "column", "content": "支持", "attrs": {}},
                {"name": "column", "attrs": {}}
            ]}
        ]}],
        "children": {"attached": [
            {"id": format!("{p}-r1"), "title": " ", "children": {"attached": [
                {"id": format!("{p}-s1"), "title": "描述", "labels": ["支持"]},
                {"id": format!("{p}-d1"), "title": "评价\n第二行", "labels": ["防守"]},
                {"id": format!("{p}-d1b"), "title": "同一格的第二个", "labels": ["防守"]}
            ]}},
            {"id": format!("{p}-r2"), "children": {"attached": [
                {"id": format!("{p}-n2"), "title": "没有标签的单元格"},
                {"id": format!("{p}-s2"), "title": "带下级", "labels": ["支持"],
                 "children": {"attached": [
                    {"id": format!("{p}-s2a"), "title": "下级一"},
                    {"id": format!("{p}-s2b"), "title": "下级二"},
                    {"id": format!("{p}-s2c"), "title": "下级三"}
                 ]}}
            ]}}
        ]}
    })
}

fn plain(id: &str) -> Value {
    json!({"id": id, "title": format!("分支{id}"), "children": {"attached": [
        {"id": format!("{id}1"), "title": "条目"}, {"id": format!("{id}2"), "title": "条目"}
    ]}})
}

fn map_with(structure: &str, branches: Vec<Value>) -> Session {
    from_root(
        &json!({"id": "root", "title": "主图", "structureClass": structure,
                "children": {"attached": branches}})
        .to_string(),
    )
}

#[test]
fn embedded_cells_follow_registered_columns_not_file_order() {
    let s = map_with(
        "org.xmind.ui.logic.right",
        vec![
            plain("a"),
            json!({"id": "p", "title": "父", "children": {"attached": [table("t", MATRIX)]}}),
            plain("b"),
        ],
    );
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None);
    assert_sound(&s, &l, "逻辑图");
    assert_eq!(headers(&s, &l, "t"), [" ", "防守", "支持", " "]);
    let r = |id: &str| rect(&s, &l, id);
    // 同列左对齐，列的先后按登记顺序；同一行顶端对齐。
    assert!((r("t-d1").x - r("t-d1b").x).abs() < 0.01);
    assert!((r("t-s1").x - r("t-s2").x).abs() < 0.01);
    assert!(r("t-d1").right() < r("t-s1").x && r("t-s2").right() < r("t-n2").x);
    assert!((r("t-d1").y - r("t-s1").y).abs() < 0.01);
    assert!(r("t-d1").bottom() < r("t-d1b").y, "同格的两个上下排开");
    // 表头和它那一列对齐。
    let head = |text: &str| {
        cells(&s, &l, "t")
            .into_iter()
            .find(|c| c.text.as_deref() == Some(text))
            .unwrap()
            .rect
    };
    assert!(head("防守").x <= r("t-d1").x && r("t-d1").right() <= head("防守").right());
    assert!(head("支持").x <= r("t-s1").x && r("t-s1").right() <= head("支持").right());
    // 标题横跨整个表格，行标题撑满自己那一行。
    let whole = outer(&s, &l, "t");
    assert!(r("t").x - whole.x <= 1.5 && whole.right() - r("t").right() <= 1.5);
    assert!(r("t-r1").bottom() >= r("t-d1b").bottom());
    // 列名已经写在表头，单元格上不再挂标签。
    assert!(l.nodes[at(&s, &l, "t-s1")].labels.is_empty());
    // 每行三列都有格子，第一行的无标题列和第二行的「防守」是空格。
    let blank = cells(&s, &l, "t")
        .iter()
        .filter(|c| c.kind == CellKind::Content && c.node.is_none())
        .count();
    assert_eq!(blank, 2);
}

/// 没有任何列登记时，列只能从单元格标签推出：短的在前，没有标签的最后。
#[test]
fn embedded_table_without_extensions_takes_columns_from_labels() {
    let s = map_with(
        "org.xmind.ui.map",
        vec![
            json!({"id": "t", "title": "表", "structureClass": MATRIX, "children": {"attached": [
                {"id": "r1", "title": "行一", "children": {"attached": [
                    {"id": "n", "title": "无标签"},
                    {"id": "l", "title": "长", "labels": ["比较长的列"]},
                    {"id": "c", "title": "短", "labels": ["短列"]}
                ]}},
                {"id": "r2", "title": "空行"}
            ]}}),
        ],
    );
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None);
    assert_sound(&s, &l, "无扩展");
    assert_eq!(headers(&s, &l, "t"), [" ", "短列", "比较长的列", " "]);
    let x = |id: &str| rect(&s, &l, id).x;
    assert!(x("r1") < x("c") && x("c") < x("l") && x("l") < x("n"));
    assert!(rect(&s, &l, "r1").bottom() <= rect(&s, &l, "r2").y);

    let bare = map_with(
        "org.xmind.ui.map",
        vec![
            json!({"id": "t", "title": "表", "structureClass": MATRIX, "children": {"attached": [
                {"id": "r1", "title": " ", "children": {"attached": [
                    {"id": "a", "title": "甲"}, {"id": "b", "title": "乙"}
                ]}}
            ]}}),
        ],
    );
    let l = layout(&bare);
    assert_sound(&bare, &l, "只有无标题列");
    assert_eq!(headers(&bare, &l, "t"), [" ", " "]);
    assert!(rect(&bare, &l, "a").bottom() < rect(&bare, &l, "b").y);
}

/// 两种列存法：`matrixData` 与 `columns`，后者一列可以有多个标签（逗号分隔）、
/// 还能登记引导表头。中心主题自己是表格时也要认 `columns`。
#[test]
fn both_ways_of_storing_columns_work_in_root_and_embedded_tables() {
    let columns = json!([{"name": "columns", "content": [
        {"name": "column", "content": "乙,甲"},
        {"name": "column", "content": "空列"},
        {"name": "leading-column", "content": "项目"}
    ]}]);
    let data = json!([{"name": "matrixData", "content": {
        "secondaryColumns": [{"labels": ["乙", "甲"]}, {"labels": ["空列"]}],
        "leadingColumn": {"labels": ["项目"]}
    }}]);
    for (way, content) in [("columns", columns), ("matrixData", data)] {
        let t = json!({"id": "t", "title": "表", "structureClass": MATRIX,
            "extensions": [{"provider": MATRIX, "content": content}],
            "children": {"attached": [{"id": "r1", "title": "行", "children": {"attached": [
                {"id": "x", "title": "丙格", "labels": ["丙"]},
                {"id": "y", "title": "空列里的", "labels": ["空列"]}
            ]}}]}});
        let embedded = map_with("org.xmind.ui.org-chart.down", vec![t.clone()]);
        let as_root = from_root(&t.to_string());
        for (place, s) in [("内嵌", embedded), ("中心", as_root)] {
            let l = layout(&s);
            assert_eq!(l.unsupported_structure, None);
            let got = headers(&s, &l, "t");
            assert_eq!(got.len(), 4, "{way} {place} {got:?}");
            assert_eq!(got[0], "项目", "{way} {place}");
            assert!(got[1].contains('乙') && got[1].contains('甲'), "{got:?}");
            assert_eq!(got[2..], ["空列", "丙"], "{way} {place}");
            assert!(
                rect(&s, &l, "y").right() < rect(&s, &l, "x").x,
                "{way} {place}"
            );
        }
    }
}

/// 左侧分支整支镜像，但表格的列仍然从左往右读。
#[test]
fn table_on_the_left_side_keeps_columns_left_to_right() {
    let s = from_root(
        &json!({"id": "root", "title": "主图", "structureClass": "org.xmind.ui.map.unbalanced",
            "extensions": [{"provider": "org.xmind.ui.map.unbalanced",
                "content": [{"name": "right-number", "content": "1"}]}],
            "children": {"attached": [
                plain("a"),
                {"id": "p", "title": "左支",
                 "children": {"attached": [table("t", MATRIX), plain("c")]}},
                plain("b")
            ]}})
        .to_string(),
    );
    let l = layout(&s);
    assert_sound(&s, &l, "左侧");
    let whole = outer(&s, &l, "t");
    let r = |id: &str| rect(&s, &l, id);
    assert!(whole.right() < r("p").x, "表格在父主题左边");
    assert!(r("t-r1").x < r("t-d1").x && r("t-d1").x < r("t-s1").x);
    assert!(
        r("t-s2").right() < r("t-s2a").x,
        "格内的下级仍向右长"
    );
    // 从父主题来的线接到表格靠近它的那条边。
    let link = l
        .links
        .iter()
        .find(|k| k.node == at(&s, &l, "t"))
        .unwrap();
    let near = link
        .shape
        .flatten()
        .concat()
        .iter()
        .map(|p| p.0)
        .fold(f32::MAX, f32::min);
    assert!((near - whole.right()).abs() < 3.0, "{near} {whole:?}");
}

/// 父分支和各种结构都按表格的整体尺寸留位。
#[test]
fn tables_reserve_their_whole_size_in_every_parent_structure() {
    for class in [MATRIX, BY_COLUMN] {
        for structure in [
            "map",
            "map.anticlockwise",
            "logic.right",
            "logic.left",
            "brace.right",
            "brace.left",
            "org-chart.down",
            "org-chart.up",
            "tree.right",
            "tree.left",
            "tree.right.btt",
            "tree.branch-aligned.right",
            "timeline.vertical",
            "timeline.vertical.btt",
        ] {
            let wrapped = |id: &str, t: &str| {
                json!({"id": id, "title": "父", "children": {"attached": [
                    table(t, class), plain(&format!("{id}x"))
                ]}})
            };
            // 几个表格直接并列，也有隔一层的。
            let s = map_with(
                &format!("org.xmind.ui.{structure}"),
                vec![
                    table("t1", class),
                    wrapped("p", "t2"),
                    table("t3", class),
                    plain("z"),
                    wrapped("q", "t4"),
                ],
            );
            let l = layout(&s);
            let what = format!("{class} 在 {structure} 里");
            assert_eq!(l.unsupported_structure, None, "{what}");
            for t in ["t1", "t2", "t3", "t4"] {
                outer(&s, &l, t);
            }
            assert_sound(&s, &l, &what);
        }
    }
}

/// 时间轴、鱼骨图强制规定直接子主题的排法（docs/format/05 §0.4），表格放在更深处。
/// 这几种结构下半边会上下翻转，表格不能跟着倒过来。
#[test]
fn tables_stay_upright_in_flipped_structures() {
    for class in [MATRIX, BY_COLUMN] {
        for structure in [
            "timeline.horizontal",
            "timeline.through.vertical",
            "timeline.through.vertical.btt",
            "fishbone.leftHeaded",
            "fishbone.rightHeaded",
        ] {
            let bone = |id: &str| {
                json!({"id": id, "title": "节点", "children": {"attached": [
                    table(&format!("{id}t"), class), plain(&format!("{id}x"))
                ]}})
            };
            let s = map_with(
                &format!("org.xmind.ui.{structure}"),
                vec![bone("a"), bone("b"), bone("c"), bone("d")],
            );
            let l = layout(&s);
            assert_eq!(l.unsupported_structure, None, "{structure}");
            for t in ["at", "bt", "ct", "dt"] {
                outer(&s, &l, t);
                assert!(
                    rect(&s, &l, t).bottom() < rect(&s, &l, &format!("{t}-r1")).y,
                    "{structure} 里表格标题在最上面"
                );
            }
            assert_sound(&s, &l, &format!("{class} 在 {structure} 里"));
        }
    }
}

/// 按列的矩阵：行标题横着排在上面，标签在左边一列。
#[test]
fn embedded_matrix_by_column_is_transposed() {
    let s = map_with("org.xmind.ui.logic.right", vec![table("t", BY_COLUMN)]);
    let l = layout(&s);
    let r = |id: &str| rect(&s, &l, id);
    assert!(r("t-r1").right() < r("t-r2").x);
    assert!(r("t-r1").bottom() < r("t-d1").y && r("t-d1").bottom() < r("t-s1").y);
    assert!((r("t-s2").x - r("t-n2").x).abs() < 0.01);
}

/// 单元格自己也可以是表格；独立主题也可以是表格；左侧概要的下级里也可以有。
#[test]
fn tables_inside_cells_floating_topics_and_mirrored_summaries() {
    let mut outer_table = table("t", MATRIX);
    let mut inner = table("i", MATRIX);
    inner["labels"] = json!(["支持"]);
    outer_table["children"]["attached"][0]["children"]["attached"][0] = inner;
    let mut floating = table("f", MATRIX);
    floating["position"] = json!({"x": -60, "y": 40});
    let s = from_root(
        &json!({"id": "root", "title": "主图", "structureClass": "org.xmind.ui.logic.left",
            "children": {
                "attached": [plain("a"), outer_table, plain("b"), plain("c")],
                "detached": [floating],
                "summary": [{"id": "sum", "title": "概要",
                             "children": {"attached": [table("u", MATRIX)]}}]
            },
            "summaries": [{"id": "se", "range": "(2,3)", "topicId": "sum"}]})
        .to_string(),
    );
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None);
    assert_sound(&s, &l, "嵌套与独立");
    let r = |id: &str| rect(&s, &l, id);
    for t in ["i", "f", "u"] {
        outer(&s, &l, t);
        assert!(
            r(&format!("{t}-r1")).x < r(&format!("{t}-d1")).x
                && r(&format!("{t}-d1")).x < r(&format!("{t}-s1")).x,
            "{t} 的列从左到右"
        );
    }
    assert!(r("sum").right() < r("b1").x, "概要在左侧");
    assert!(outer(&s, &l, "u").right() <= r("sum").x);
}

/// 折叠的表格只剩标题，展开后恢复；标题和行标题撑大后文字仍在盒子里。
#[test]
fn folding_hides_the_grid_and_unfolding_restores_it() {
    let mut s = map_with(
        "org.xmind.ui.map",
        vec![plain("a"), table("t", MATRIX), plain("b")],
    );
    let open = layout(&s);
    for id in ["t", "t-r1", "t-r2"] {
        let n = &open.nodes[at(&s, &open, id)];
        assert!(
            n.text.x >= 0.0
                && n.text.y >= 0.0
                && n.text.right() <= n.rect.w
                && n.text.bottom() <= n.rect.h,
            "{id} 的文字跑出盒子"
        );
    }
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": "t", "folded": true}),
    );
    let l = layout(&s);
    assert!(l.table_cells.is_empty());
    assert_eq!(l.unsupported_structure, None, "折叠不是降级");
    assert_eq!(l.nodes[at(&s, &l, "t")].hidden, 10);
    assert_sound(&s, &l, "折叠");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(layout(&s), open);
}

/// 现有命令在内嵌表格上照常执行：加行、加单元格、改名、移动、删除，全部撤销后和原来
/// 一样；表格主题的扩展一个字都不变。
#[test]
fn commands_work_inside_embedded_tables_and_keep_extensions() {
    let mut s = map_with(
        "org.xmind.ui.map",
        vec![plain("a"), table("t", MATRIX), plain("b")],
    );
    let before = layout(&s);
    let extension = field(&s, "t", "extensions");
    let steps = [
        ("topic.addChild", json!({"parent": "t", "title": "新行"})),
        (
            "topic.addChild",
            json!({"parent": "t-r1", "title": "新单元格"}),
        ),
        (
            "topic.setTitle",
            json!({"topic": "t-d1", "title": "改得很长很长很长很长很长的单元格"}),
        ),
        (
            "topic.move",
            json!({"topic": "t-s1", "parent": "t-r2", "index": 0}),
        ),
        (
            "topic.move",
            json!({"topic": "t-r2", "parent": "t", "index": 0}),
        ),
        ("topic.move", json!({"topic": "a1", "parent": "t-r1"})),
        ("topic.move", json!({"topic": "t-n2", "parent": "a"})),
        ("topic.delete", json!({"topic": "t-d1b"})),
    ];
    let count = steps.len();
    for (id, args) in steps {
        ok(&mut s, id, args);
        let l = layout(&s);
        assert_eq!(l.unsupported_structure, None, "{id}");
        assert_sound(&s, &l, id);
        outer(&s, &l, "t");
        assert_eq!(field(&s, "t", "extensions"), extension, "{id}");
    }
    for _ in 0..count {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(layout(&s), before);
}

/// 改一处之后的局部重排必须和整张重算一致，不论改的是表格里还是表格外。
#[test]
fn incremental_layout_matches_full_layout_around_tables() {
    let mut s = map_with(
        "org.xmind.ui.map",
        vec![
            plain("a"),
            json!({"id": "p", "title": "父",
                   "children": {"attached": [table("t", MATRIX), plain("c")]}}),
            table("u", BY_COLUMN),
            plain("b"),
        ],
    );
    let mut live = layout(&s);
    let steps = [
        (
            "topic.setTitle",
            json!({"topic": "b1", "title": "变高\n变宽变宽变宽"}),
        ),
        (
            "topic.setTitle",
            json!({"topic": "t-d1", "title": "表格里\n改\n成三行"}),
        ),
        (
            "topic.addChild",
            json!({"parent": "c1", "title": "表格旁边加一个"}),
        ),
        (
            "topic.setTitle",
            json!({"topic": "p", "title": "父主题改名"}),
        ),
        (
            "topic.addChild",
            json!({"parent": "t-r2", "title": "加单元格"}),
        ),
        ("topic.delete", json!({"topic": "t"})),
        ("edit.undo", json!({})),
        ("topic.move", json!({"topic": "t", "parent": "b1"})),
        ("topic.setTitle", json!({"topic": "a2", "title": "x"})),
    ];
    for (id, args) in steps {
        let revision = s.doc().revision();
        ok(&mut s, id, args);
        let measurer = &mm_layout::EstimateMeasurer;
        if live
            .refresh_edit(s.doc(), 0, revision, measurer)
            .is_none()
        {
            live = layout(&s);
        }
        assert_eq!(live, layout(&s), "{id}");
    }
}

/// 导出和画布用同一份几何：内嵌表格的每个格子、表头文字都画出来。
#[test]
fn export_draws_embedded_grid_and_headers() {
    let s = map_with(
        "org.xmind.ui.map",
        vec![plain("a"), table("t", MATRIX), table("u", BY_COLUMN)],
    );
    let l = layout(&s);
    let svg = mm_export::svg(s.doc(), &l);
    assert_eq!(
        svg.matches(r#"class="table-cell""#).count(),
        l.table_cells.len()
    );
    for head in ["防守", "支持"] {
        assert_eq!(svg.matches(&format!(">{head}</text>")).count(), 2, "{head}");
    }
}

/// 还没做的表格族（树型表格、网格）嵌在分支里时仍如实报告，内容照分支展开。
#[test]
fn other_embedded_table_families_still_report_the_downgrade() {
    for class in [
        "org.xmind.ui.treetable",
        "org.xmind.ui.treetable.toptitle",
        "org.xmind.ui.grid",
    ] {
        let s = map_with(
            "org.xmind.ui.map",
            vec![plain("a"), table("t", MATRIX), table("g", class)],
        );
        let l = layout(&s);
        assert_eq!(l.unsupported_structure.as_deref(), Some(class));
        assert!(cells(&s, &l, "g").is_empty());
        assert_sound(&s, &l, class);
    }
    // 时间轴直接规定了子主题的排法，表格排不成网格，也要说出来。
    let s = map_with("org.xmind.ui.timeline.horizontal", vec![table("t", MATRIX)]);
    assert_eq!(layout(&s).unsupported_structure.as_deref(), Some(MATRIX));
}
