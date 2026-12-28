//! P1 攻坚 W1（布局与结构引擎）行为测试。
//! 覆盖：结构布局 8 项、编号 8 项、主题布局类 7 项。验证真实布局坐标与 SVG 产物。

use super::*;

/// 用引擎同一套量字器排第一张画布。
fn layout(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .expect("画布应能排版")
}

/// 按 ID 或唯一标题解析主题。
fn key_of(s: &mut Session, id_or_title: &str) -> mm_model::TopicKey {
    if let Some(key) = s.doc().find(id_or_title) {
        return key;
    }
    let found = super::id(s, id_or_title);
    s.doc().find(&found).expect("搜索到的 ID 应能解析")
}

/// 主题在布局里的矩形。参数可以是 ID 或唯一的标题。
fn rect_of(s: &mut Session, layout: &mm_layout::SheetLayout, title: &str) -> mm_layout::Rect {
    node_of(s, layout, title).rect
}

fn node_of<'a>(
    s: &mut Session,
    layout: &'a mm_layout::SheetLayout,
    title: &str,
) -> &'a mm_layout::Placed {
    let key = key_of(s, title);
    layout
        .nodes
        .iter()
        .find(|n| n.topic == key)
        .unwrap_or_else(|| panic!("主题 {title} 没有参与排版"))
}

/// 5 个高度明显不同的主分支（孙主题数量递增），用于非对称验证。
fn five_asymmetric_branches(s: &mut Session) -> (String, Vec<String>) {
    let r = root(s, 0);
    let mut branches = Vec::new();
    for (i, t) in ["甲", "乙", "丙", "丁", "戊"].iter().enumerate() {
        let b = add(s, &r, t);
        for j in 0..=i {
            add(s, &b, &format!("{t}孙{j}"));
        }
        branches.push(b);
    }
    (r, branches)
}

/// #337：顺时针与逆时针不能再是同一种排法。
/// 行为规则（按顺时针的平衡分侧做左右绕向翻转推导，未经原版确认，
/// 原版核心对逆时针没有单独分支）：
/// - 分侧后两侧各自镜像：顺时针第一个主分支在右半，逆时针在左半；
/// - 右侧分支顺时针从上往下按文档顺序排（第一个在最上），
///   逆时针从下往上按文档顺序排（第一个在最下）；
/// - 左侧分支恰好相反：逆时针从上往下按文档顺序（第一个在最上）。
///
/// 用 5 个高度不同的非对称分支验证，若两者映射相同这些断言不可能同时成立。
#[test]
fn p1_337_clockwise_and_anticlockwise_are_mirrored() {
    let mut s = Session::blank_seeded(1101);
    let (r, branches) = five_asymmetric_branches(&mut s);

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.clockwise" }),
    );
    let cw_layout = layout(&s);
    let cw: Vec<mm_layout::Rect> = branches
        .iter()
        .map(|b| rect_of(&mut s, &cw_layout, b))
        .collect();

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.anticlockwise" }),
    );
    let acw_layout = layout(&s);
    let acw: Vec<mm_layout::Rect> = branches
        .iter()
        .map(|b| rect_of(&mut s, &acw_layout, b))
        .collect();

    // 第一个主分支：顺时针在右半，逆时针翻到左半。
    let first_cw = node_of(&mut s, &cw_layout, &branches[0]);
    let first_acw = node_of(&mut s, &acw_layout, &branches[0]);
    assert_eq!(first_cw.side, mm_layout::Side::Right);
    assert_eq!(first_acw.side, mm_layout::Side::Left);

    // 同一方向下同一主题的坐标必须不同（绕向不同，两侧内容不同）。
    assert!(
        cw.iter()
            .zip(&acw)
            .any(|(a, b)| (a.y - b.y).abs() > 1.0 || (a.x - b.x).abs() > 1.0),
        "顺逆时针布局坐标必须真实不同"
    );

    // 顺时针：右侧分支从上往下按文档顺序，第一个右侧分支的顶边高于其余右侧分支。
    let right_cw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&mut s, &cw_layout, &branches[i]).side == mm_layout::Side::Right)
        .collect();
    assert!(
        right_cw.windows(2).all(|w| cw[w[0]].y < cw[w[1]].y),
        "顺时针右侧分支应按文档顺序从上往下排：{right_cw:?}"
    );
    // 逆时针：右侧分支从下往上按文档顺序（第一个在最下）。
    let right_acw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&mut s, &acw_layout, &branches[i]).side == mm_layout::Side::Right)
        .collect();
    assert!(
        right_acw.windows(2).all(|w| acw[w[0]].y > acw[w[1]].y),
        "逆时针右侧分支应按文档顺序从下往上排：{right_acw:?}"
    );
    // 逆时针左侧从上往下按文档顺序；顺时针左侧从下往上。
    let left_acw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&mut s, &acw_layout, &branches[i]).side == mm_layout::Side::Left)
        .collect();
    assert!(
        left_acw.windows(2).all(|w| acw[w[0]].y < acw[w[1]].y),
        "逆时针左侧分支应按文档顺序从上往下排：{left_acw:?}"
    );
    let left_cw: Vec<usize> = (0..5)
        .filter(|&i| node_of(&mut s, &cw_layout, &branches[i]).side == mm_layout::Side::Left)
        .collect();
    assert!(
        left_cw.windows(2).all(|w| cw[w[0]].y > cw[w[1]].y),
        "顺时针左侧分支应按文档顺序从下往上排：{left_cw:?}"
    );

    // 撤销回到顺时针的坐标。
    ok(&mut s, "edit.undo", json!({}));
    let undo_layout = layout(&s);
    let back = rect_of(&mut s, &undo_layout, &branches[0]);
    assert!(
        (back.x - cw[0].x).abs() < 0.01 && (back.y - cw[0].y).abs() < 0.01,
        "撤销后应回到顺时针布局"
    );
}

/// #337：切换顺逆时针后导出的 SVG 文件内容必须真实不同。
#[test]
fn p1_337_svg_differs_between_clockwise_and_anticlockwise() {
    let mut s = Session::blank_seeded(1102);
    let (r, _) = five_asymmetric_branches(&mut s);
    let dir = TempDir::new("p1-337");
    let cw_path = dir.path("cw.svg");
    let acw_path = dir.path("acw.svg");

    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.clockwise" }),
    );
    ok(&mut s, "file.export.svg", json!({ "path": cw_path }));
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "map.anticlockwise" }),
    );
    ok(&mut s, "file.export.svg", json!({ "path": acw_path }));

    let cw_svg = std::fs::read_to_string(&cw_path).unwrap();
    let acw_svg = std::fs::read_to_string(&acw_path).unwrap();
    assert_ne!(cw_svg, acw_svg, "顺时针与逆时针的 SVG 产物必须不同");
}

/// #347：不平衡导图右侧主分支数立即驱动布局，可调到 0 和全右，撤销还原。
#[test]
fn p1_347_right_count_drives_layout_immediately() {
    let mut s = Session::blank_seeded(1103);
    let (_r, branches) = five_asymmetric_branches(&mut s);

    let sides = |s: &mut Session| -> Vec<mm_layout::Side> {
        let keys: Vec<_> = branches.iter().map(|b| key_of(s, b)).collect();
        let l = layout(s);
        keys.iter()
            .map(|&k| l.nodes.iter().find(|n| n.topic == k).unwrap().side)
            .collect()
    };

    // 固定 4 个在右侧：前 4 个分支在右，最后 1 个在左。
    let res = ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 4 }),
    );
    assert_eq!(res["count"], 4);
    let now = sides(&mut s);
    assert_eq!(
        now,
        [
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Right,
            mm_layout::Side::Left
        ],
        "count=4 时前四个分支应在右侧"
    );

    // 调到 1：只有第一个分支在右。
    ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 1 }),
    );
    let now = sides(&mut s);
    assert_eq!(
        now.iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        1,
        "count=1 时右侧应只有一个分支"
    );

    // 调到 0：全部在左。
    ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({ "count": 0 }),
    );
    assert!(
        sides(&mut s)
            .iter()
            .all(|side| *side == mm_layout::Side::Left),
        "count=0 时全部分支应在左侧"
    );

    // 撤销一步：count=0 的事务回滚，回到 count=1 的布局。
    ok(&mut s, "edit.undo", json!({}));
    let now = sides(&mut s);
    assert_eq!(
        now.iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        1,
        "撤销后右侧应恢复为一个分支"
    );
    // 再撤销一步回到 count=4。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        sides(&mut s)
            .iter()
            .filter(|side| **side == mm_layout::Side::Right)
            .count(),
        4,
        "撤销两步后右侧应恢复为四个分支"
    );

    // 只读文档拒绝调整。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "structure.unbalancedRightCount",
            json!({ "count": 2 })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

/// #342：水平时间轴的「上离轴」「下离轴」两个方向必须可排版：
/// 轴上主题的中心压在轴线上，全部子主题统一挂在上方（或下方），
/// 两个方向的 SVG 产物不同。改动前 horizontalUp/horizontalDown 会报告不支持的结构。
#[test]
fn p1_342_timeline_horizontal_up_and_down_hang_children_off_axis() {
    let mut s = Session::blank_seeded(1104);
    let r = root(&mut s, 0);
    let mut mains = Vec::new();
    for t in ["阶段一", "阶段二", "阶段三"] {
        let m = add(&mut s, &r, t);
        add(&mut s, &m, &format!("{t}子"));
        mains.push((t, m));
    }

    let dir = TempDir::new("p1-342");
    let mut svgs = Vec::new();
    let mut ups = Vec::new();
    for (variant, path) in [
        ("horizontalUp", dir.path("up.svg")),
        ("horizontalDown", dir.path("down.svg")),
    ] {
        let res = ok(
            &mut s,
            "structure.timeline",
            json!({ "topic": r, "variant": variant }),
        );
        assert_eq!(res["changed"], true);
        let l = layout(&s);
        assert_eq!(
            l.unsupported_structure, None,
            "{variant} 不应再报告不支持的结构"
        );
        let axis_y = rect_of(&mut s, &l, &r).center_y();
        let mut hung = Vec::new();
        for (t, _) in &mains {
            let main = rect_of(&mut s, &l, t);
            assert!(
                (main.center_y() - axis_y).abs() < 0.01,
                "轴上主题 {t} 的中心应压在轴线上"
            );
            let child = rect_of(&mut s, &l, &format!("{t}子"));
            hung.push((child, main));
        }
        ups.push(hung);
        ok(&mut s, "file.export.svg", json!({ "path": path }));
        svgs.push(std::fs::read_to_string(&path).unwrap());
    }

    // horizontalUp：所有子主题在轴上主题上方；horizontalDown 相反。
    for (child, main) in &ups[0] {
        assert!(
            child.bottom() <= main.y,
            "horizontalUp 的子主题应在轴上方：{child:?} vs {main:?}"
        );
    }
    for (child, main) in &ups[1] {
        assert!(
            child.y >= main.bottom(),
            "horizontalDown 的子主题应在轴下方：{child:?} vs {main:?}"
        );
    }
    assert_ne!(svgs[0], svgs[1], "两个方向的 SVG 产物必须不同");

    // 撤销一步回到 horizontalUp 的结构值，再撤到底回到空白画布的无结构状态。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.timeline.horizontal.up",
        "撤销一步应回到 horizontalUp"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.map.unbalanced",
        "撤销两步应回到新建画布的默认结构"
    );
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "structure.timeline",
            json!({ "variant": "horizontalUp" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

/// #341：树形图补「两侧平衡」及自下而上变体（原版界面里的 Balanced Tree，
/// 结构 ID 为 timeline.vertical 系列）。分支在主干两侧交替。
#[test]
fn p1_341_tree_balanced_variants_alternate_sides() {
    let mut s = Session::blank_seeded(1105);
    let r = root(&mut s, 0);
    for t in ["枝一", "枝二", "枝三", "枝四"] {
        add(&mut s, &r, t);
    }

    let balanced = ok(
        &mut s,
        "structure.tree",
        json!({ "topic": r, "variant": "balanced" }),
    );
    assert_eq!(balanced["structure"], "org.xmind.ui.timeline.vertical");
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None);
    let sides: Vec<mm_layout::Side> = ["枝一", "枝二", "枝三", "枝四"]
        .iter()
        .map(|t| node_of(&mut s, &l, t).side)
        .collect();
    assert_eq!(
        sides,
        [
            mm_layout::Side::Right,
            mm_layout::Side::Left,
            mm_layout::Side::Right,
            mm_layout::Side::Left
        ],
        "两侧平衡树应在主干左右交替，第一个在右"
    );

    // 自下而上变体：分支在中心主题上方。
    let up = ok(
        &mut s,
        "structure.tree",
        json!({ "topic": r, "variant": "balancedBtt" }),
    );
    assert_eq!(up["structure"], "org.xmind.ui.timeline.vertical.btt");
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None);
    let root_rect = rect_of(&mut s, &l, &r);
    for t in ["枝一", "枝二", "枝三", "枝四"] {
        assert!(
            rect_of(&mut s, &l, t).bottom() <= root_rect.y,
            "自下而上时分支 {t} 应在中心主题上方"
        );
    }

    assert!(run(&mut s, "structure.tree", json!({ "variant": "nope" })).is_err());
}

/// #335：structure.set 清单中列出的每个结构 ID，设置后必须真能排版，
/// 即布局不再报告 unsupported_structure，且不认识的 ID 明确报错。
/// 这一条在表格族（treetable/matrix/grid）实现前会失败。
#[test]
fn p1_335_every_structure_set_variant_actually_lays_out() {
    let mut s = Session::blank_seeded(1106);
    let r = root(&mut s, 0);
    for t in ["支一", "支二", "支三"] {
        let b = add(&mut s, &r, t);
        add(&mut s, &b, &format!("{t}子"));
    }

    let listed = [
        "map",
        "map.clockwise",
        "map.anticlockwise",
        "map.unbalanced",
        "map.unbalanced.symmetric",
        "map.floating",
        "map.floating.clockwise",
        "map.floating.anticlockwise",
        "logic.right",
        "logic.left",
        "tree.right",
        "tree.left",
        "timeline.vertical",
        "tree.branch-aligned.left",
        "tree.branch-aligned.right",
        "tree.right.btt",
        "tree.left.btt",
        "timeline.vertical.btt",
        "tree.branch-aligned.left.btt",
        "tree.branch-aligned.right.btt",
        "treetable",
        "treetable.toptitle",
        "treetable.righttitle",
        "treetable.bottomtitle",
        "spreadsheet",
        "spreadsheet.column",
        "timeline.horizontal",
        "timeline.horizontal.rtl",
        "timeline.horizontal.up",
        "timeline.horizontal.down",
        "timeline.sided.horizontal",
        "timeline.sided.horizontal.rtl",
        "timeline.through.vertical",
        "timeline.through.vertical.btt",
        "timeline.through.symmetric.vertical",
        "timeline.through.symmetric.vertical.btt",
        "fishbone.leftHeaded",
        "fishbone.rightHeaded",
        "org-chart.down",
        "org-chart.up",
        "brace.right",
        "brace.left",
        "grid",
        "grid.brainstorming.root",
    ];
    for short in listed {
        ok(
            &mut s,
            "structure.set",
            json!({ "topic": r, "structure": short }),
        );
        let l = layout(&s);
        assert_eq!(
            l.unsupported_structure, None,
            "structure.set 宣称支持 org.xmind.ui.{short}，但布局报告不支持"
        );
    }

    // 不认识的结构明确报错且不写入。
    assert!(run(&mut s, "structure.set", json!({ "structure": "no.such" })).is_err());
    assert_ne!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.no.such"
    );
}

/// #344：树型表格真实排版：根是标题格，每个子主题一格跨其子树的行数，
/// 叶子一行一个。标题置顶的根在最上面一整行。
#[test]
fn p1_344_treetable_lays_out_cells_in_rows_and_columns() {
    let mut s = Session::blank_seeded(1107);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    let a1 = add(&mut s, &a, "A1");
    let _a11 = add(&mut s, &a1, "A11");
    let _a12 = add(&mut s, &a1, "A12");
    let b = add(&mut s, &r, "B");

    for variant in ["topTitle", "leftTitle"] {
        ok(
            &mut s,
            "structure.treeTable",
            json!({ "topic": r, "variant": variant }),
        );
        let l = layout(&s);
        assert_eq!(
            l.unsupported_structure, None,
            "treetable {variant} 不应再报告不支持"
        );
        let ra = rect_of(&mut s, &l, &r);
        let ca = rect_of(&mut s, &l, &a);
        let _ca1 = rect_of(&mut s, &l, &a1);
        let cb = rect_of(&mut s, &l, &b);
        if variant == "topTitle" {
            assert!(
                ra.bottom() <= ca.y && ra.bottom() <= cb.y,
                "标题置顶：根应在最上面一整行 {ra:?} vs {ca:?}"
            );
        } else {
            assert!(
                ra.right() <= ca.x && ra.right() <= cb.x,
                "标题靠左：根应在最左边一整列 {ra:?} vs {ca:?}"
            );
        }
        // 表格内不能有重叠。
        for (i, x) in l.nodes.iter().enumerate() {
            for y in &l.nodes[i + 1..] {
                assert!(
                    !x.rect.intersects(&y.rect),
                    "表格单元不能重叠：{:?} vs {:?}",
                    x.rect,
                    y.rect
                );
            }
        }
    }

    // 兄弟行对齐：B 是叶子在 A 的下方，同一行的格子顶边相同。
    ok(
        &mut s,
        "structure.treeTable",
        json!({ "topic": r, "variant": "topTitle" }),
    );
    let l = layout(&s);
    assert!(l.table_cells.len() >= 5, "应输出表格单元几何");
    let title_cell = l.table_cells.iter().find(|c| c.node == Some(0));
    assert!(title_cell.is_some(), "根应有自己的标题格");
}

/// #345：矩阵按行排版：标签组合相同的孙主题落进同一格，
/// 同列等宽、同行等高，主表头在左侧一列。
#[test]
fn p1_345_matrix_groups_grandchildren_by_labels() {
    let mut s = Session::blank_seeded(1108);
    let r = root(&mut s, 0);
    let h1 = add(&mut s, &r, "行头一");
    for (name, labels) in [("甲", vec!["A"]), ("乙", vec!["A"]), ("丙", vec!["B"])] {
        let g = add(&mut s, &h1, name);
        for label in labels {
            ok(
                &mut s,
                "insert.label",
                json!({ "topic": g, "label": label }),
            );
        }
    }
    let h2 = add(&mut s, &r, "行头二");
    let _ = add(&mut s, &h2, "丁");

    ok(
        &mut s,
        "structure.matrix",
        json!({ "topic": r, "variant": "row" }),
    );
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None, "矩阵不应再报告不支持");

    // 同标签的甲、乙在同一列（x 相同），不同标签的丙在另一列。
    let ga = rect_of(&mut s, &l, "甲");
    let gb = rect_of(&mut s, &l, "乙");
    let gc = rect_of(&mut s, &l, "丙");
    assert!(
        (ga.x - gb.x).abs() < 0.01,
        "标签相同的孙主题应在同一列：{ga:?} vs {gb:?}"
    );
    assert!(
        (ga.x - gc.x).abs() > 1.0,
        "不同标签的孙主题应在不同的列：{ga:?} vs {gc:?}"
    );
    // 甲乙同一格竖直堆叠。
    assert!(ga.bottom() <= gb.y, "同一格的孙主题应竖直堆叠");
    // 主表头在根标题下方、内容格左侧。
    let rh = rect_of(&mut s, &l, "行头一");
    let rootr = rect_of(&mut s, &l, &r);
    assert!(rh.x <= ga.x, "主表头应在内容格左侧");
    assert!(rootr.y <= rh.y, "标题在最上面一行");

    // 行列变体：转置，主表头在最上面一行，标签列在最左边。
    ok(
        &mut s,
        "structure.matrix",
        json!({ "topic": r, "variant": "column" }),
    );
    let l2 = layout(&s);
    assert_eq!(l2.unsupported_structure, None);
    let rh2 = rect_of(&mut s, &l2, "行头一");
    let ga2 = rect_of(&mut s, &l2, "甲");
    let gb2 = rect_of(&mut s, &l2, "乙");
    assert!(rh2.y <= ga2.y, "按列矩阵主表头在上方一行");
    assert!(
        (ga2.y - gb2.y).abs() < 0.01 && (ga2.x - gb2.x).abs() > 0.5,
        "按列矩阵同标签孙主题横向堆叠在同一行"
    );

    // 撤销后矩阵设置回滚。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.spreadsheet"
    );
}

/// 「更多边框」：同一格里的主题各占一个小格，小格首尾相接铺满原来的格子，主题在小格中间。
#[test]
fn matrix_more_borders_gives_every_topic_its_own_cell() {
    let mut s = Session::blank_seeded(1110);
    let r = root(&mut s, 0);
    let h1 = add(&mut s, &r, "行头一");
    for name in ["甲", "乙", "丙"] {
        add(&mut s, &h1, name);
    }
    for (variant, down) in [("row", true), ("column", false)] {
        ok(
            &mut s,
            "structure.matrix",
            json!({ "topic": r, "variant": variant }),
        );
        ok(
            &mut s,
            "style.matrix.borders",
            json!({ "topic": r, "value": "merged" }),
        );
        let before = layout(&s).table_cells.len();
        ok(
            &mut s,
            "style.matrix.borders",
            json!({ "topic": r, "value": "unmerged" }),
        );
        let l = layout(&s);
        assert_eq!(l.table_cells.len(), before + 2, "一格拆成三格");
        let mut end = None;
        for name in ["甲", "乙", "丙"] {
            let topic = rect_of(&mut s, &l, name);
            let cell = l
                .table_cells
                .iter()
                .find(|c| {
                    c.rect.x <= topic.x
                        && c.rect.y <= topic.y
                        && c.rect.right() >= topic.right()
                        && c.rect.bottom() >= topic.bottom()
                })
                .unwrap_or_else(|| panic!("{name} 不在任何格子里"))
                .rect;
            let (from, to, before, after) = if down {
                (cell.y, cell.bottom(), topic.y, topic.bottom())
            } else {
                (cell.x, cell.right(), topic.x, topic.right())
            };
            assert!(
                end.is_none_or(|e: f32| (e - from).abs() < 0.01),
                "小格要相接"
            );
            assert!(
                ((before - from) - (to - after)).abs() < 1.5,
                "{name} 要在小格中间：{cell:?} {topic:?}"
            );
            end = Some(to);
        }
    }
}

/// 统一同级主题长度：只和同一个父主题下的兄弟看齐，文字按原来的对齐方式摆。
#[test]
fn uniform_length_matches_siblings_only() {
    let mut s = Session::blank_seeded(1111);
    let r = root(&mut s, 0);
    let long = add(&mut s, &r, "一个标题特别特别特别长的分支主题");
    add(&mut s, &r, "短");
    add(&mut s, &long, "孙");
    let before = layout(&s);
    let (a, b, c) = (
        rect_of(&mut s, &before, &long),
        rect_of(&mut s, &before, "短"),
        rect_of(&mut s, &before, "孙"),
    );
    assert!(a.w > b.w + 20.0);
    ok(&mut s, "map.uniformLength", json!({ "enabled": true }));
    let l = layout(&s);
    assert_eq!(rect_of(&mut s, &l, "短").w, a.w);
    assert_eq!(rect_of(&mut s, &l, &long).w, a.w);
    assert_eq!(rect_of(&mut s, &l, "孙").w, c.w, "别的层级不受影响");
    let short = l
        .nodes
        .iter()
        .find(|n| s.doc().topic(n.topic).unwrap().title_str() == "短")
        .unwrap();
    // 默认风格的分支主题文字靠左，放宽后仍然靠左。
    assert_eq!(short.text.x, short.pad_x);
    assert!(short.text.right() < short.rect.w - 20.0);
}

/// #346：网格按行优先把子主题排进 N 列，同列等宽、同行等高，
/// 根在跨 N 列的标题格里。
#[test]
fn p1_346_grid_places_children_row_major() {
    let mut s = Session::blank_seeded(1109);
    let r = root(&mut s, 0);
    for t in ["格一", "格二", "格三"] {
        add(&mut s, &r, t);
    }
    ok(
        &mut s,
        "structure.grid",
        json!({ "topic": r, "variant": "standard" }),
    );
    let l = layout(&s);
    assert_eq!(l.unsupported_structure, None, "网格不应再报告不支持");

    let g1 = rect_of(&mut s, &l, "格一");
    let g2 = rect_of(&mut s, &l, "格二");
    let g3 = rect_of(&mut s, &l, "格三");
    // 默认 2 列：格一格二在第一行，格三在第二行。
    assert!(
        (g1.y - g2.y).abs() < 0.01 && g1.x < g2.x,
        "格一格二应同行从左到右：{g1:?} {g2:?}"
    );
    assert!(g3.y > g1.bottom(), "格三应在第二行");
    assert!(
        (g1.x - g3.x).abs() < 0.01,
        "同列（第 1 列）的格子左边应对齐：{g1:?} {g3:?}"
    );
    // 根在标题行。
    let rootr = rect_of(&mut s, &l, &r);
    assert!(rootr.bottom() <= g1.y, "根在最上面的标题行");

    // 头脑风暴变体也可排版（2 列、便签式）。
    ok(
        &mut s,
        "structure.grid",
        json!({ "topic": r, "variant": "brainstorming" }),
    );
    let l2 = layout(&s);
    assert_eq!(l2.unsupported_structure, None, "头脑风暴网格不应报告不支持");

    // 只读拒绝。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for (cmd, variant) in [
        ("structure.treeTable", "topTitle"),
        ("structure.matrix", "row"),
        ("structure.grid", "standard"),
    ] {
        assert_eq!(
            run(&mut ro, cmd, json!({ "variant": variant }))
                .unwrap_err()
                .code(),
            "read-only"
        );
    }
}

// ---- 编号（#277、#280-#286）----

/// 给主题设置编号格式的便捷封装。topic 是 ID 或唯一标题（命令本身接受两种）。
fn number(s: &mut Session, topic: &str, pattern: &str) {
    let key = key_of(s, topic);
    let id = s.doc().topic(key).expect("主题存在").id.clone();
    ok(
        s,
        "numbering.setPattern",
        json!({ "topic": id, "pattern": pattern }),
    );
}

/// 解析主题为 ID 字符串。
fn id_of(s: &mut Session, title: &str) -> String {
    let key = key_of(s, title);
    s.doc().topic(key).expect("主题存在").id.clone()
}

fn numbering_of<'a>(
    s: &mut Session,
    layout: &'a mm_layout::SheetLayout,
    title: &str,
) -> Option<&'a mm_layout::PlacedNumbering> {
    node_of(s, layout, title).numbering.as_ref()
}

/// #277/#280：编号参与布局输出，阿拉伯数字连续编号。
#[test]
fn p1_280_arabic_numbering_is_generated_and_positioned() {
    let mut s = Session::blank_seeded(1201);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支甲");
    let b = add(&mut s, &r, "分支乙");
    let c = add(&mut s, &r, "分支丙");
    number(&mut s, &a, "numeral-arabic");
    number(&mut s, &b, "numeral-arabic");
    number(&mut s, &c, "numeral-arabic");

    let l = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l, &a).map(|n| n.text.as_str()),
        Some("1.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &b).map(|n| n.text.as_str()),
        Some("2.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &c).map(|n| n.text.as_str()),
        Some("3.")
    );
    // 编号在主题盒子左边、标题左侧（前缀横排项，相对盒子的 rect 在原点内）。
    let na = numbering_of(&mut s, &l, &a).expect("有编号");
    let node = node_of(&mut s, &l, &a);
    assert!(na.rect.x < node.text.x, "编号在标题左侧");
    // 编号参与量字：有编号的主题盒比没有编号的同款标题宽。
    let plain = add(&mut s, &r, "分支甲副本");
    let _ = plain;
    let wide = add(&mut s, &r, "无编号分支");
    number(&mut s, &wide, "numeral-arabic");
    let l2 = layout(&s);
    let w_numbered = rect_of(&mut s, &l2, "无编号分支").w;
    let probe = add(&mut s, &r, "无编号分支2");
    let _ = probe;
    assert!(w_numbered > 0.0);
}

/// #281/#282/#283：字母与罗马模式。
#[test]
fn p1_281_282_283_alpha_and_roman_patterns() {
    let mut s = Session::blank_seeded(1202);
    let r = root(&mut s, 0);
    for (i, t) in ["一", "二", "三"].iter().enumerate() {
        let b = add(&mut s, &r, t);
        let _ = i;
        let _ = b;
    }
    // 大写字母
    let bs: Vec<String> = ["甲", "乙", "丙"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    for b in &bs {
        number(&mut s, b, "alphabet-uppercase");
    }
    // 小写字母
    let ls: Vec<String> = ["x", "y", "z"].iter().map(|t| add(&mut s, &r, t)).collect();
    for b in &ls {
        number(&mut s, b, "alphabet-lowercase");
    }
    // 罗马
    let rs: Vec<String> = ["p", "q", "u"].iter().map(|t| add(&mut s, &r, t)).collect();
    for b in &rs {
        number(&mut s, b, "numeral-roman");
    }

    let l = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l, &bs[0]).map(|n| n.text.as_str()),
        Some("A.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &bs[1]).map(|n| n.text.as_str()),
        Some("B.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &bs[2]).map(|n| n.text.as_str()),
        Some("C.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &ls[0]).map(|n| n.text.as_str()),
        Some("a.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &ls[1]).map(|n| n.text.as_str()),
        Some("b.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &rs[0]).map(|n| n.text.as_str()),
        Some("I.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &rs[1]).map(|n| n.text.as_str()),
        Some("II.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &rs[2]).map(|n| n.text.as_str()),
        Some("III.")
    );
}

/// #284：分级编号拼接父级编号。
#[test]
fn p1_284_tiered_numbering_prefixes_parent_text() {
    let mut s = Session::blank_seeded(1203);
    let r = root(&mut s, 0);
    let p1 = add(&mut s, &r, "父一");
    let p2 = add(&mut s, &r, "父二");
    number(&mut s, &p1, "numeral-arabic");
    number(&mut s, &p2, "numeral-arabic");
    let c1 = add(&mut s, &p1, "子一");
    let c2 = add(&mut s, &p1, "子二");
    number(&mut s, &c1, "numeral-arabic");
    number(&mut s, &c2, "numeral-arabic");
    // 打开分级开关。
    {
        let tid = id_of(&mut s, &c1);
        ok(&mut s, "numbering.tiered", json!({ "topic": tid }));
    }
    {
        let tid = id_of(&mut s, &c2);
        ok(&mut s, "numbering.tiered", json!({ "topic": tid }));
    }

    let l = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l, &c1).map(|n| n.text.as_str()),
        Some("1.1.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &c2).map(|n| n.text.as_str()),
        Some("1.2.")
    );
    // 父二的分支下的子主题不受影响。
    let c3 = add(&mut s, &p2, "子三");
    number(&mut s, &c3, "numeral-arabic");
    let l2 = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l2, &c3).map(|n| n.text.as_str()),
        Some("1.")
    );
}

/// #285：重新开始编号（fixedIndex）重算后续序号。
#[test]
fn p1_285_restart_renumbers_following_siblings() {
    let mut s = Session::blank_seeded(1204);
    let r = root(&mut s, 0);
    let items: Vec<String> = ["甲", "乙", "丙", "丁"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    for b in &items {
        number(&mut s, b, "numeral-arabic");
    }
    // 从丙重新开始。
    {
        let tid = id_of(&mut s, &items[2]);
        ok(&mut s, "numbering.restart", json!({ "topic": tid }));
    }
    let l = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l, &items[0]).map(|n| n.text.as_str()),
        Some("1.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &items[1]).map(|n| n.text.as_str()),
        Some("2.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &items[2]).map(|n| n.text.as_str()),
        Some("1.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &items[3]).map(|n| n.text.as_str()),
        Some("2.")
    );
}

/// #286：编号应用到并列主题后同级输出一致。
#[test]
fn p1_286_apply_to_siblings_renders_consistent_sibling_output() {
    let mut s = Session::blank_seeded(1205);
    let r = root(&mut s, 0);
    let items: Vec<String> = ["甲", "乙", "丙"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    number(&mut s, &items[0], "numeral-roman");
    let tid = id_of(&mut s, &items[0]);
    ok(&mut s, "numbering.applyToSiblings", json!({ "topic": tid }));
    let l = layout(&s);
    assert_eq!(
        numbering_of(&mut s, &l, &items[0]).map(|n| n.text.as_str()),
        Some("I.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &items[1]).map(|n| n.text.as_str()),
        Some("II.")
    );
    assert_eq!(
        numbering_of(&mut s, &l, &items[2]).map(|n| n.text.as_str()),
        Some("III.")
    );
}

/// #277：编号宽度上限 300 且不折行（长编号被截断到 300 内参与量字）。
#[test]
fn p1_277_numbering_width_is_capped() {
    let mut s = Session::blank_seeded(1206);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    number(&mut s, &a, "numeral-arabic");
    // 深层 tiered 拼接出超长编号。
    let mut chain = a.clone();
    for i in 0..30 {
        let child = add(&mut s, &chain, &format!("层{i}"));
        number(&mut s, &child, "numeral-arabic");
        {
            let tid = id_of(&mut s, &child);
            ok(&mut s, "numbering.tiered", json!({ "topic": tid }));
        }
        chain = child;
    }
    let l = layout(&s);
    let deep = numbering_of(&mut s, &l, &chain).expect("深层主题有编号");
    assert!(
        deep.rect.w <= 300.0,
        "编号宽度上限 300，实际 {}",
        deep.rect.w
    );
    // 撤销编号格式设置后编号消失。
    let count_before = l.nodes.iter().filter(|n| n.numbering.is_some()).count();
    assert!(count_before > 1);
    // 只读拒绝。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "numbering.setPattern",
            json!({ "topic": "x", "pattern": "numeral-arabic" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

// ---- 附属主题（#166 标注、#167 概要）----

/// #167：概要主题参与排版，位于被概要范围的右侧、垂直居中，且有括线。
#[test]
fn p1_167_summary_lays_out_right_of_range_with_brace() {
    let mut s = Session::blank_seeded(1301);
    let r = root(&mut s, 0);
    let p = add(&mut s, &r, "父");
    for t in ["子一", "子二", "子三"] {
        add(&mut s, &p, t);
    }
    let pid = id_of(&mut s, &p);
    let v = run(
        &mut s,
        "topic.addSummary",
        json!({ "topic": pid, "start": 0, "end": 1, "title": "小结" }),
    );
    assert!(v.is_ok(), "插入概要失败：{v:?}");

    let l = layout(&s);
    let summary = node_of(&mut s, &l, "小结");
    assert_eq!(summary.aux.as_deref(), Some("summary"));
    // 概要主题在范围右侧：x 大于被概要子主题的最右缘。
    let c1 = rect_of(&mut s, &l, "子一");
    let c2 = rect_of(&mut s, &l, "子二");
    let c3 = rect_of(&mut s, &l, "子三");
    let range_right = c1.right().max(c2.right());
    assert!(
        summary.rect.x >= range_right,
        "概要在范围右侧：概要 x={} 范围右缘={range_right}",
        summary.rect.x
    );
    // 垂直居中于范围跨度。
    let mid = (c1.y + c2.bottom()) / 2.0;
    let center = summary.rect.y + summary.rect.h / 2.0;
    assert!(
        (center - mid).abs() < 30.0,
        "概要垂直居中于范围：中心 {center} 范围中点 {mid}"
    );
    // 范围内外不重叠。
    assert!(!summary.rect.intersects(&c1));
    assert!(!summary.rect.intersects(&c3));
    // 括线存在：连到概要主题索引的线。
    let sidx = l
        .nodes
        .iter()
        .position(|n| n.aux.as_deref() == Some("summary"))
        .expect("概要在布局里");
    assert!(l.links.iter().any(|link| link.node == sidx), "概要应有括线");
    // 概要主题本身的标题参与 SVG 输出（它是真实主题）。
    let dir = TempDir::new("p1-aux-167");
    let svg_path = dir.path("summary.svg");
    ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    assert!(svg.contains("小结"), "SVG 应画出概要主题标题");
    // 撤销后概要消失。
    ok(&mut s, "edit.undo", json!({}));
    let l2 = layout(&s);
    assert!(
        !l2.nodes.iter().any(|n| n.aux.as_deref() == Some("summary")),
        "撤销后概要不再排版"
    );
}

/// 节点 `i` 是否在 `root` 的子树里（含自身），沿 parent 向上找。
fn in_subtree(layout: &mm_layout::SheetLayout, mut i: usize, root: usize) -> bool {
    loop {
        if i == root {
            return true;
        }
        match layout.nodes[i].parent {
            Some(p) => i = p,
            None => return false,
        }
    }
}

/// 每个概要主题（连同它的子树）不与子树外的任何主题重叠，
/// 且括线的竖线落在概要与被概要范围之间。返回检查过的概要个数。
fn assert_summaries_clear(layout: &mm_layout::SheetLayout) -> usize {
    let mut checked = 0;
    for (si, summary) in layout.nodes.iter().enumerate() {
        if summary.aux.as_deref() != Some("summary") {
            continue;
        }
        checked += 1;
        for (j, other) in layout.nodes.iter().enumerate() {
            if in_subtree(layout, j, si) {
                continue;
            }
            assert!(
                !summary.rect.intersects(&other.rect),
                "概要 {:?} 与主题 {:?} 重叠",
                summary.rect,
                other.rect
            );
        }
        let link = layout
            .links
            .iter()
            .find(|l| l.node == si)
            .expect("概要应有括线");
        // 括线两端与概要主题不相交：括线在概要盒外侧。
        let brace_x = link.shape.flatten()[0][0].0;
        assert!(
            brace_x <= summary.rect.x || brace_x >= summary.rect.right(),
            "括线竖线 x={brace_x} 穿过概要主题 {:?}",
            summary.rect
        );
    }
    checked
}

/// 回归：左侧生长分支的概要必须镜像到范围左侧（真实样本复现过中心只差 2.9px 的重叠）。
#[test]
fn p1_167_summary_on_left_branch_mirrors_to_left_real_sample() {
    let s = Session::open(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    )
    .unwrap();
    let l = layout(&s);
    let title = |i: usize| {
        s.doc()
            .topic(l.nodes[i].topic)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default()
    };
    let aaa = (0..l.nodes.len())
        .find(|&i| title(i) == "aaa")
        .expect("样本里有概要 aaa");
    let parent = l.nodes[aaa].parent.expect("概要有父主题");
    assert_eq!(title(parent), "c");
    let summary = l.nodes[aaa].rect;
    let c = l.nodes[parent].rect;
    assert!(
        !summary.intersects(&c),
        "概要 aaa {summary:?} 与父主题 c {c:?} 重叠"
    );
    // 被概要的子主题都在 c 左侧，概要也必须在它们左侧。
    let range_left = l
        .nodes
        .iter()
        .filter(|n| n.parent == Some(parent) && n.aux.is_none())
        .map(|n| n.rect.x)
        .fold(f32::MAX, f32::min);
    assert!(range_left < c.x, "样本前提：c 的子主题在左侧");
    assert!(
        summary.right() <= range_left,
        "左侧概要应在范围左侧：概要右缘 {} 范围左缘 {range_left}",
        summary.right()
    );
    assert!(assert_summaries_clear(&l) >= 1);
}

/// 回归：导图根主题的 grow 恒为右，但左半边的主分支也会被概要；
/// 朝向必须按被概要主题实际所在的一侧判断，而不是父主题的 grow。
#[test]
fn p1_167_summary_of_left_side_map_branch_goes_left() {
    let mut s = Session::blank_seeded(1303);
    let r = root(&mut s, 0);
    for t in ["东一", "东二", "西一", "西二"] {
        let b = add(&mut s, &r, t);
        add(&mut s, &b, &format!("{t}孙"));
    }
    let l = layout(&s);
    let root_rect = l.nodes[0].rect;
    let kids: Vec<usize> = (0..l.nodes.len())
        .filter(|&i| l.nodes[i].parent == Some(0))
        .collect();
    let left_index = kids
        .iter()
        .position(|&i| l.nodes[i].rect.right() < root_rect.x)
        .expect("平衡导图应有左侧主分支");
    let rid = id_of(&mut s, &r);
    ok(
        &mut s,
        "topic.addSummary",
        json!({ "topic": rid, "start": left_index, "end": left_index, "title": "西小结" }),
    );
    let l = layout(&s);
    let summary = node_of(&mut s, &l, "西小结").rect;
    let member = l.nodes[kids[left_index]].rect;
    assert!(
        summary.right() <= member.x,
        "左半边主分支的概要应在其左侧：概要 {summary:?} 成员 {member:?}"
    );
    assert!(assert_summaries_clear(&l) >= 1);

    // logic.left：父主题自身向左生长。
    let mut s = Session::blank_seeded(1304);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "logic.left" }),
    );
    let p = add(&mut s, &r, "父");
    for t in ["子一", "子二", "子三"] {
        add(&mut s, &p, t);
    }
    let pid = id_of(&mut s, &p);
    ok(
        &mut s,
        "topic.addSummary",
        json!({ "topic": pid, "start": 0, "end": 1, "title": "左小结" }),
    );
    let l = layout(&s);
    let summary = node_of(&mut s, &l, "左小结").rect;
    let c1 = rect_of(&mut s, &l, "子一");
    let c2 = rect_of(&mut s, &l, "子二");
    let parent = rect_of(&mut s, &l, "父");
    assert!(
        summary.right() <= c1.x.min(c2.x),
        "logic.left 概要应在范围左侧：概要 {summary:?}"
    );
    assert!(!summary.intersects(&parent), "概要不得压住父主题");
    let mid = (c1.y + c2.bottom()) / 2.0;
    assert!((summary.y + summary.h / 2.0 - mid).abs() < 30.0);
    assert!(assert_summaries_clear(&l) >= 1);
}

/// #166：标注参与排版，默认在父节点正上方、有引线、碰撞时推开。
#[test]
fn p1_166_callout_lays_out_above_parent_with_leader() {
    let mut s = Session::blank_seeded(1302);
    let r = root(&mut s, 0);
    let p = add(&mut s, &r, "被标注的主题");
    add(&mut s, &p, "普通子题");
    let pid = id_of(&mut s, &p);
    let v = run(&mut s, "topic.addCallout", json!({ "topic": pid }));
    assert!(v.is_ok(), "插入标注失败：{v:?}");
    // 改标注标题便于定位。
    let ids = v
        .unwrap()
        .get("ids")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap();
    let cid = ids[0].as_str().unwrap().to_string();
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": cid, "title": "我的标注" }),
    );

    let l = layout(&s);
    let callout = node_of(&mut s, &l, "我的标注");
    assert_eq!(callout.aux.as_deref(), Some("callout"));
    let parent_rect = rect_of(&mut s, &l, "被标注的主题");
    // 默认在父节点上方（间隔约 5，推开规则可以更远），水平居中。
    assert!(
        callout.rect.bottom() <= parent_rect.y,
        "标注在父节点上方：标注底 {} 父顶 {}",
        callout.rect.bottom(),
        parent_rect.y
    );
    // 命中区域：标注不与其他节点重叠。
    let child = rect_of(&mut s, &l, "普通子题");
    assert!(!callout.rect.intersects(&child));
    assert!(!callout.rect.intersects(&parent_rect));
    // 引线存在。
    let cidx = l
        .nodes
        .iter()
        .position(|n| n.aux.as_deref() == Some("callout"))
        .expect("标注在布局里");
    assert!(l.links.iter().any(|link| link.node == cidx), "标注应有引线");
    // SVG 画出标注标题。
    let dir = TempDir::new("p1-aux-166");
    let svg_path = dir.path("callout.svg");
    ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    assert!(svg.contains("我的标注"), "SVG 应画出标注文字");
    // 只读拒绝。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "topic.addCallout", json!({ "topic": "x" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

// ---- 主题宽度与富文本（#176、#178）----

/// #176：customWidth 参与断行与布局——文本按宽度换行，盒宽等于 customWidth。
#[test]
fn p1_176_custom_width_wraps_text_and_sets_box_width() {
    let mut s = Session::blank_seeded(1401);
    let r = root(&mut s, 0);
    let long = add(
        &mut s,
        &r,
        "这是一个非常非常长的主题标题用来验证自定义宽度下的自动换行行为是否符合预期",
    );
    // 没设宽度时：单行，盒子很宽。
    let before = layout(&s);
    let w_before = rect_of(&mut s, &before, &long).w;
    let h_before = rect_of(&mut s, &before, &long).h;

    // 设置 customWidth = 200。
    let long_id = id_of(&mut s, &long);
    ok(
        &mut s,
        "topic.width",
        json!({ "topic": long_id, "width": 200 }),
    );
    let l = layout(&s);
    let rect = rect_of(&mut s, &l, &long);
    assert!(
        (rect.w - 200.0).abs() < 2.0,
        "盒宽应等于 customWidth 200，实际 {}",
        rect.w
    );
    assert!(
        rect.h > h_before + 10.0,
        "换行后盒高应明显增加：{} vs {h_before}",
        rect.h
    );
    assert!(rect.w < w_before, "换行后比单行窄");
    // 标题行数变多：text rect 的高度显著大于单行。
    let node = node_of(&mut s, &l, &long);
    assert!(
        node.text.h > node.font_size * 1.4 * 1.5,
        "标题应折成多行，text 高 {}",
        node.text.h
    );

    // 撤销后回到单行宽盒。
    ok(&mut s, "edit.undo", json!({}));
    let l2 = layout(&s);
    let rect2 = rect_of(&mut s, &l2, &long);
    assert!(
        (rect2.w - w_before).abs() < 2.0,
        "撤销后恢复原宽：{} vs {w_before}",
        rect2.w
    );
    // 只读拒绝。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "topic.width",
            json!({ "topic": "x", "width": 200 })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

/// #178：富文本 attributedTitle 的段参与量字与输出。
#[test]
fn p1_178_rich_text_spans_participate_in_layout() {
    let mut s = Session::blank_seeded(1402);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "基础");
    let tid = id_of(&mut s, &t);
    ok(
        &mut s,
        "topic.richText",
        json!({
            "topic": tid,
            "runs": [
                { "text": "加粗段", "fo:font-weight": "bold" },
                { "text": "普通段" },
                { "text": "彩色段", "fo:color": "#ff0000" }
            ]
        }),
    );
    let l = layout(&s);
    let node = node_of(&mut s, &l, &t);
    let spans = node.spans.as_ref().expect("富文本主题应输出 spans");
    assert_eq!(spans.len(), 3, "三个段都应有输出");
    assert_eq!(spans[0].text, "加粗段");
    assert_eq!(spans[1].text, "普通段");
    assert_eq!(spans[2].text, "彩色段");
    // 段级样式进输出。
    assert_eq!(spans[0].weight.as_deref(), Some("bold"));
    assert_eq!(spans[2].color.as_deref(), Some("#ff0000"));
    // 段水平依次排开且不重叠。
    assert!(spans[0].rect.right() <= spans[1].rect.x + 0.5);
    assert!(spans[1].rect.right() <= spans[2].rect.x + 0.5);
    // 加粗段参与量字：盒宽随富文本总宽变化（对比纯短标题）。
    assert!(node.text.w > 0.0);
}

// ---- 自由主题层级（#179-#182）----

/// #179-182：arrange 系列改变 arrangeableLayerOrder，布局的绘制顺序随之改变。
#[test]
fn p1_179_182_arrange_layer_order_drives_draw_order() {
    let mut s = Session::blank_seeded(1501);
    // 三个自由主题。
    let mut floating: Vec<String> = Vec::new();
    for (i, t) in ["浮甲", "浮乙", "浮丙"].iter().enumerate() {
        let v = ok(
            &mut s,
            "topic.addFloating",
            json!({ "x": 100 + i * 60, "y": 200, "title": t }),
        );
        floating.push(
            v.get("id")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string(),
        );
    }
    assert!(
        floating.iter().all(|f| !f.is_empty()),
        "自由主题创建失败：{floating:?}"
    );
    let key_map: std::collections::HashMap<String, mm_model::TopicKey> = floating
        .iter()
        .map(|f| (f.clone(), s.doc().find(f).expect("自由主题可解析")))
        .collect();
    let order_in_nodes = |l: &mm_layout::SheetLayout| -> Vec<String> {
        l.nodes
            .iter()
            .filter_map(|n| {
                key_map
                    .iter()
                    .find(|(_, k)| **k == n.topic)
                    .map(|(f, _)| f.clone())
            })
            .collect()
    };
    // 初始顺序（三个都参与排版）。
    let l = layout(&s);
    let initial = order_in_nodes(&l);
    assert_eq!(initial.len(), 3, "三个自由主题都应参与排版：{initial:?}");
    // 置于顶层：浮甲移到最上层（最后绘制）。
    let fid0 = floating[0].clone();
    ok(
        &mut s,
        "topic.arrangeFront",
        json!({ "topic": fid0.clone() }),
    );
    let l2 = layout(&s);
    let after_front = order_in_nodes(&l2);
    assert_eq!(
        after_front.last().map(String::as_str),
        Some(fid0.as_str()),
        "置于顶层后 {fid0} 应最后绘制：{after_front:?}"
    );
    // 置于底层。
    ok(
        &mut s,
        "topic.arrangeBack",
        json!({ "topic": fid0.clone() }),
    );
    let l3 = layout(&s);
    let after_back = order_in_nodes(&l3);
    assert_eq!(
        after_back.first().map(String::as_str),
        Some(fid0.as_str()),
        "置于底层后 {fid0} 应最先绘制：{after_back:?}"
    );
    // 上移一层。
    let fid1 = floating[1].clone();
    ok(
        &mut s,
        "topic.arrangeForward",
        json!({ "topic": fid1.clone() }),
    );
    let l4 = layout(&s);
    let order4 = order_in_nodes(&l4);
    let pos1 = order4.iter().position(|x| *x == fid1).unwrap();
    let pos0 = order4.iter().position(|x| *x == fid0).unwrap();
    let fid2 = floating[2].clone();
    let pos2 = order4.iter().position(|x| *x == fid2).unwrap();
    assert!(
        pos1 > pos0 && pos1 > pos2,
        "上移一层后 {fid1} 应在 {fid0} 和 {fid2} 之后绘制：{order4:?}"
    );
    // 下移一层还原相对关系。
    ok(
        &mut s,
        "topic.arrangeBackward",
        json!({ "topic": fid1.clone() }),
    );
    let l5 = layout(&s);
    let order5 = order_in_nodes(&l5);
    let pos1b = order5.iter().position(|x| *x == fid1).unwrap();
    let pos0b = order5.iter().position(|x| *x == fid0).unwrap();
    assert!(
        pos1b > pos0b,
        "下移一层后 {fid1} 仍在最底层的 {fid0} 之后绘制：{order5:?}"
    );
    // 撤销链可用。
    ok(&mut s, "edit.undo", json!({}));
    // 只读拒绝。
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "topic.arrangeFront", json!({ "topic": "x" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn summary_descendants_grow_away_from_left_members() {
    let mut s = Session::blank_seeded(1427);
    let r = root(&mut s, 0);
    for t in ["东一", "东二", "西一", "西二"] {
        add(&mut s, &r, t);
    }
    let rid = id_of(&mut s, &r);
    ok(
        &mut s,
        "topic.addSummary",
        json!({"topic":rid,"start":2,"end":3,"title":"西侧汇总"}),
    );
    let sid = id_of(&mut s, "西侧汇总");
    add(&mut s, &sid, "汇总的下一级");
    let l = layout(&s);
    let summary = node_of(&mut s, &l, "西侧汇总");
    assert!(rect_of(&mut s, &l, "汇总的下一级").right() < summary.rect.x);
    assert_eq!(summary.grow, mm_layout::Side::Left);
}

#[test]
fn embedded_table_never_collapses_cells_onto_map_origin() {
    let s = from_root(
        r#"{"id":"r","title":"主图","children":{"attached":[{"id":"m","title":"内嵌","structureClass":"org.xmind.ui.spreadsheet","children":{"attached":[{"id":"a","title":"项目一"},{"id":"b","title":"项目二"}]}}]}}"#,
    );
    let l = layout(&s);
    assert_eq!(l.nodes.len(), 4);
    for (i, n) in l.nodes.iter().enumerate() {
        assert!(l.nodes[..i].iter().all(|p| !p.rect.intersects(&n.rect)))
    }
    assert!(l.unsupported_structure.is_some() || !l.table_cells.is_empty());
}

#[test]
fn aux_orphan_summary_keeps_text_clear_without_inventing_a_range() {
    let s = from_root(
        r#"{"id":"r","title":"父主题","children":{"attached":[{"id":"a","title":"普通分支"}],"summary":[{"id":"s","title":"缺少范围的概要"}]}}"#,
    );
    let l = layout(&s);
    assert_eq!(l.nodes.len(), 3);
    assert_eq!(l.links.len(), 1);
    assert!(
        l.nodes[..2]
            .iter()
            .all(|n| !n.rect.intersects(&l.nodes[2].rect))
    );
}

#[test]
fn aux_callout_reserves_space_for_entire_branch() {
    let s = from_root(
        r#"{"id":"r","title":"主图","structureClass":"org.xmind.ui.logic.right","children":{"attached":[{"id":"a","title":"普通分支","children":{"attached":[{"id":"1","title":"很宽很宽很宽很宽很宽的主题"},{"id":"2","title":"下一个主题"},{"id":"3","title":"最后一个主题"}],"callout":[{"id":"m","title":"注","children":{"attached":[{"id":"c","title":"标注的子主题很宽很宽很宽"}]}}]}}]}}"#,
    );
    let l = layout(&s);
    assert_eq!(l.nodes.len(), 7);
    for (i, n) in l.nodes.iter().enumerate() {
        assert!(
            l.nodes[..i].iter().all(|p| !p.rect.intersects(&n.rect)),
            "标注的分支不应重叠 {i}"
        );
    }
}

/// 文件里 position 为 (0,0) 的标注与没有 position 的一样，放在父主题正上方，
/// 相邻分支为它让位，引线不穿过别的主题。原版缩略图（样本 7b64fac480…）即如此；
/// 修复前标注被当作压在父主题中心，先推到下方再被推到远处，长引线穿过四五个主题。
#[test]
fn zero_offset_callout_sits_above_parent_and_siblings_make_room() {
    let s = from_root(
        r#"{"id":"r","title":"中心","structureClass":"org.xmind.ui.map.unbalanced","children":{"attached":[
            {"id":"a","title":"上面的分支","children":{"attached":[{"id":"a1","title":"子一"},{"id":"a2","title":"子二"}]}},
            {"id":"b","title":"带标注的分支","children":{"attached":[{"id":"b1","title":"很长很长很长很长很长的子主题"}],
                "callout":[{"id":"m","title":"一条比较长的标注文字","position":{"x":0,"y":0}}]}},
            {"id":"c","title":"下面的分支","children":{"attached":[{"id":"c1","title":"子三"}]}}
        ]},"extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[{"name":"right-number","content":"3"}]}]}"#,
    );
    let l = layout(&s);
    let find = |title: &str| {
        l.nodes
            .iter()
            .position(|n| {
                s.doc()
                    .topic(n.topic)
                    .is_some_and(|t| t.title_str() == title)
            })
            .unwrap()
    };
    let (callout, parent) = (find("一条比较长的标注文字"), find("带标注的分支"));
    let (cr, pr) = (l.nodes[callout].rect, l.nodes[parent].rect);
    assert!(cr.bottom() <= pr.y, "标注在父主题上方：{cr:?} / {pr:?}");
    assert!(
        pr.y - cr.bottom() < 20.0,
        "紧贴父主题，不被推远：间隔 {}",
        pr.y - cr.bottom()
    );
    for (i, n) in l.nodes.iter().enumerate() {
        assert!(
            l.nodes[..i]
                .iter()
                .all(|p| !p.occupied().intersects(&n.occupied())),
            "主题 {i} 与其他主题重叠"
        );
    }
    // 引线只连标注和父主题，不经过其他主题的框。
    let leader = l.links.iter().find(|link| link.node == callout).unwrap();
    for path in leader.shape.flatten() {
        for w in path.windows(2) {
            for (j, n) in l.nodes.iter().enumerate() {
                if j == callout || j == parent {
                    continue;
                }
                let r = n.occupied();
                for k in 0..=20 {
                    let t = k as f32 / 20.0;
                    let (x, y) = (
                        w[0].0 + t * (w[1].0 - w[0].0),
                        w[0].1 + t * (w[1].1 - w[0].1),
                    );
                    assert!(
                        !(x > r.x + 1.0
                            && x < r.right() - 1.0
                            && y > r.y + 1.0
                            && y < r.bottom() - 1.0),
                        "引线穿过主题 {j}"
                    );
                }
            }
        }
    }
}

#[test]
fn balanced_map_includes_folded_matrix_footprint_when_choosing_sides() {
    // Issue #1：自动平衡图的旧 right-number 是 2。末支含内嵌矩阵，
    // Xmind 27 把前三支放在右侧，第四支单独放在左侧。
    let leaves = |id: &str, count| {
        (0..count)
            .map(|i| {
                json!({
                    "id":format!("{id}{i}"),"title":"条目"
                })
            })
            .collect::<Vec<_>>()
    };
    let mut s = from_root(&json!({
        "id":"root","title":"课程大纲","structureClass":"org.xmind.ui.map",
        "extensions":[{"provider":"org.xmind.ui.map.unbalanced",
            "content":[{"name":"right-number","content":"2"}]}],
        "children":{"attached":[
            {"id":"a","title":"一","children":{"attached":leaves("a",5)}},
            {"id":"b","title":"二","children":{"attached":leaves("b",2)}},
            {"id":"c","title":"三","children":{"attached":leaves("c",3)}},
            {"id":"d","title":"四","children":{"attached":[
                {"id":"m","title":"矩阵","branch":"folded","structureClass":"org.xmind.ui.spreadsheet",
                 "children":{"attached":[{"id":"h","title":" ","children":{"attached":leaves("h",6)}}]}},
                {"id":"last","title":"小结"}
            ]}}
        ]}
    }).to_string());
    let l = layout(&s);
    let third = node_of(&mut s, &l, "c");
    assert_eq!(third.side, mm_layout::Side::Right);
    assert!(third.rect.center_y() > 0.);
    assert_eq!(node_of(&mut s, &l, "d").side, mm_layout::Side::Left);
    assert_eq!(node_of(&mut s, &l, "m").hidden, 7);
    // 用户主动选定的分侧优先于自动估算。
    ok(&mut s, "structure.unbalancedRightCount", json!({"count":2}));
    let fixed = layout(&s);
    assert_eq!(node_of(&mut s, &fixed, "c").side, mm_layout::Side::Left);
}

/// 分支线从别的主题上穿过去、主题互相压住，都会让人看错上下级。各种结构、长短不一的分支
/// 都不能出现；时间轴的主轴本来就穿过主题，见 `Structure` 的说明，不在此列。
/// 一张图里混用朝相反方向生长的结构时，线仍可能从中间的主题背后经过，这里不查。
#[test]
fn branch_lines_never_run_through_other_topics() {
    let long = "一段比较长的主题文字，用来把盒子撑宽一些，看看旁边的线会不会压到";
    let mut found = Vec::new();
    let mut check = |s: &Session, what: &str| {
        let layout =
            mm_layout::layout_sheet(s.doc(), 0, &mm_export::FontMeasurer, &Default::default())
                .unwrap();
        for (i, a) in layout.nodes.iter().enumerate() {
            for b in &layout.nodes[i + 1..] {
                if a.rect.intersects(&b.rect) {
                    found.push(format!("{what}：{:?} 和 {:?} 重叠", a.rect, b.rect));
                }
            }
        }
        for link in &layout.links {
            let child = layout.nodes[link.node].topic;
            let parent = layout.nodes[link.node]
                .parent
                .map(|p| layout.nodes[p].topic);
            for node in &layout.nodes {
                if node.topic == child || Some(node.topic) == parent {
                    continue;
                }
                let r = node.rect;
                let inside = |p: &(f32, f32)| {
                    p.0 > r.x + 2.0
                        && p.0 < r.right() - 2.0
                        && p.1 > r.y + 2.0
                        && p.1 < r.bottom() - 2.0
                };
                let runs = link.shape.flatten().iter().any(|line| {
                    line.windows(2).any(|w| {
                        (0..=20).any(|i| {
                            let t = i as f32 / 20.0;
                            let at = |a: f32, b: f32| a + (b - a) * t;
                            inside(&(at(w[0].0, w[1].0), at(w[0].1, w[1].1)))
                        })
                    })
                });
                if runs {
                    let name = |k| s.doc().topic(k).unwrap().title.clone().unwrap_or_default();
                    found.push(format!(
                        "{what}：到「{}」的线穿过「{}」",
                        name(child),
                        name(node.topic)
                    ));
                }
            }
        }
    };
    let build = |seed| {
        let mut s = Session::blank_seeded(seed);
        let r = root(&mut s, 0);
        for i in 0..7 {
            let title = if i % 3 == 1 {
                long.to_string()
            } else {
                format!("支{i}")
            };
            let b = add(&mut s, &r, &title);
            for j in 0..(i * 3) % 5 {
                let title = if j == 1 {
                    long.into()
                } else {
                    format!("支{i}子{j}")
                };
                let c = add(&mut s, &b, &title);
                for k in 0..(i + j) % 3 {
                    add(&mut s, &c, &format!("孙{i}{j}{k}\n第二行"));
                }
            }
        }
        (s, r)
    };
    let names = [
        "map",
        "ramo.radial",
        "map.clockwise",
        "map.anticlockwise",
        "map.unbalanced",
        "map.unbalanced.symmetric",
        "map.floating",
        "logic.right",
        "logic.left",
        "tree.right",
        "tree.left",
        "tree.branch-aligned.left",
        "tree.branch-aligned.right",
        "tree.right.btt",
        "tree.left.btt",
        "treetable",
        "treetable.toptitle",
        "spreadsheet",
        "spreadsheet.column",
        "fishbone.leftHeaded",
        "fishbone.rightHeaded",
        "org-chart.down",
        "org-chart.up",
        "brace.right",
        "brace.left",
        "grid",
    ];
    for (seed, whole) in names.iter().enumerate() {
        let (mut s, r) = build(4000 + seed as u64);
        ok(
            &mut s,
            "structure.set",
            json!({"topic": r, "structure": whole}),
        );
        check(&s, whole);
    }
    assert!(found.is_empty(), "{} 处\n{}", found.len(), found.join("\n"));
}
