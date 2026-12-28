#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_layout::{EstimateMeasurer, Metrics, Side, Structure, TextMeasurer, layout_sheet};
use mm_model::{Document, Op, Sheet, Slot, Topic, TopicKey};

fn build(structure: Option<&str>, branches: &[(&str, &[&str])]) -> (Document, TopicKey) {
    let mut doc = Document::new();
    let mut root_topic = Topic::new("root", Some("中心主题".into()));
    root_topic.structure = structure.map(str::to_string);
    let root = doc.alloc(root_topic).unwrap();
    for (name, leaves) in branches {
        let branch = doc.alloc(Topic::new(*name, Some((*name).into()))).unwrap();
        doc.link(root, Slot::Attached, branch).unwrap();
        for leaf in *leaves {
            let key = doc.alloc(Topic::new(*leaf, Some((*leaf).into()))).unwrap();
            doc.link(branch, Slot::Attached, key).unwrap();
        }
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    (doc, root)
}

const BRANCHES: &[(&str, &[&str])] = &[
    ("市场调研", &["竞品分析", "用户访谈\n第二行", "定价"]),
    ("开发计划", &[]),
    ("A very long English branch title", &["x", "y"]),
    ("发布", &["预热", "上线"]),
];

fn assert_no_overlap(doc: &Document, layout: &mm_layout::SheetLayout) {
    for (i, a) in layout.nodes.iter().enumerate() {
        for b in &layout.nodes[i + 1..] {
            assert!(
                !a.rect.intersects(&b.rect),
                "{} 和 {} 重叠",
                doc.topic(a.topic).unwrap().id,
                doc.topic(b.topic).unwrap().id
            );
        }
    }
}

#[test]
fn logic_right_places_children_to_the_right_without_overlap() {
    let (doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::LogicRight);
    assert_eq!(
        format!("structure.{}", layout.structure.name()),
        "structure.logic.right"
    );
    assert_eq!(layout.nodes.len(), doc.live_count());
    assert_no_overlap(&doc, &layout);
    for node in &layout.nodes[1..] {
        let parent = &layout.nodes[node.parent.unwrap()];
        assert!(node.rect.x >= parent.rect.right(), "子主题应在父主题右侧");
        assert_eq!(node.side, Side::Right);
    }
}

#[test]
fn siblings_keep_document_order_from_top_to_bottom() {
    let (doc, root) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    let y_of = |key: TopicKey| layout.nodes.iter().find(|n| n.topic == key).unwrap().rect.y;
    let ys: Vec<f32> = doc
        .topic(root)
        .unwrap()
        .children()
        .iter()
        .map(|&k| y_of(k))
        .collect();
    assert!(
        ys.windows(2).all(|w| w[0] < w[1]),
        "一级分支的上下顺序应与文档一致：{ys:?}"
    );
}

#[test]
fn mind_map_splits_branches_to_both_sides() {
    let (doc, _) = build(None, BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_eq!(
        format!("structure.{}", layout.structure.name()),
        "structure.mindMap"
    );
    assert_no_overlap(&doc, &layout);
    let root = &layout.nodes[0];
    let (mut left, mut right) = (0, 0);
    for node in &layout.nodes[1..] {
        match node.side {
            Side::Left => {
                left += 1;
                assert!(node.rect.right() <= root.rect.x);
            }
            Side::Right => {
                right += 1;
                assert!(node.rect.x >= root.rect.right());
            }
            other => panic!("导图的分支只在左右两侧：{other:?}"),
        }
    }
    assert!(left > 0 && right > 0);
}

#[test]
fn folded_branch_hides_descendants_and_frees_their_space() {
    let (mut doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let open = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    let branch = doc.find("市场调研").unwrap();
    doc.apply(Op::SetFolded {
        topic: branch,
        folded: true,
    })
    .unwrap();
    let folded = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();

    assert_eq!(folded.nodes.len(), open.nodes.len() - 3);
    assert_eq!(
        folded
            .nodes
            .iter()
            .find(|n| n.topic == branch)
            .unwrap()
            .hidden,
        3
    );
    assert!(
        folded.bounds.h < open.bounds.h,
        "折叠后应收回子树占用的高度"
    );
}

#[test]
fn unknown_structure_falls_back_and_says_so() {
    // ice-cream-pancake 是演示模块的扩展 ID，不是布局结构（docs/format/05 §0.3），
    // 用它当样本保证回退路径长期有效。spreadsheet 已实现，不能再当未知结构的样本。
    let (doc, _) = build(Some("org.xmind.ui.ice-cream-pancake"), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_eq!(
        layout.unsupported_structure.as_deref(),
        Some("org.xmind.ui.ice-cream-pancake")
    );
}

#[test]
fn layout_depends_only_on_the_measurer() {
    struct Fixed;
    impl TextMeasurer for Fixed {
        fn measure(&self, _: &str, _: f32) -> mm_layout::Size {
            mm_layout::Size { w: 50.0, h: 20.0 }
        }
    }
    let (doc, _) = build(Some("org.xmind.ui.logic.right"), BRANCHES);
    let metrics = Metrics::default();
    let layout = layout_sheet(&doc, 0, &Fixed, &metrics).unwrap();
    for node in &layout.nodes {
        assert_eq!(node.rect.w, 50.0 + metrics.pad_x * 2.0);
        assert_eq!(node.rect.h, 20.0 + metrics.pad_y * 2.0);
    }
}

#[test]
fn deep_chain_does_not_overflow_the_stack() {
    let mut doc = Document::new();
    let root = doc.alloc(Topic::new("0", Some("0".into()))).unwrap();
    let mut parent = root;
    for i in 1..50_000 {
        let child = doc
            .alloc(Topic::new(i.to_string(), Some("节点".into())))
            .unwrap();
        doc.link(parent, Slot::Attached, child).unwrap();
        parent = child;
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.nodes.len(), 50_000);
}

fn layout_of(structure: &str) -> (Document, mm_layout::SheetLayout) {
    let (doc, _) = build(Some(structure), BRANCHES);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(
        layout.unsupported_structure, None,
        "{structure} 应该已经实现"
    );
    assert_eq!(layout.nodes.len(), doc.live_count());
    assert_no_overlap(&doc, &layout);
    (doc, layout)
}

#[test]
fn every_implemented_structure_is_reachable_from_a_file_name() {
    let names = [
        ("org.xmind.ui.map.clockwise", Structure::MindMap),
        ("org.xmind.ui.map.unbalanced", Structure::MindMapUnbalanced),
        ("org.xmind.ui.logic.right", Structure::LogicRight),
        ("org.xmind.ui.logic.left", Structure::LogicLeft),
        ("org.xmind.ui.brace.right", Structure::BraceRight),
        ("org.xmind.ui.brace.left", Structure::BraceLeft),
        ("org.xmind.ui.org-chart.down", Structure::OrgDown),
        ("org.xmind.ui.org-chart.up", Structure::OrgUp),
        ("org.xmind.ui.tree.right", Structure::TreeRight),
        ("org.xmind.ui.tree.left", Structure::TreeLeft),
        ("org.xmind.ui.tree.right.btt", Structure::TreeRightUp),
        ("org.xmind.ui.tree.left.btt", Structure::TreeLeftUp),
        (
            "org.xmind.ui.tree.branch-aligned.left",
            Structure::TreeAlignedLeft,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.right",
            Structure::TreeAlignedRight,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.left.btt",
            Structure::TreeAlignedLeftUp,
        ),
        (
            "org.xmind.ui.tree.branch-aligned.right.btt",
            Structure::TreeAlignedRightUp,
        ),
        (
            "org.xmind.ui.timeline.vertical",
            Structure::TimelineVertical,
        ),
        (
            "org.xmind.ui.timeline.vertical.btt",
            Structure::TimelineVerticalUp,
        ),
        (
            "org.xmind.ui.timeline.horizontal",
            Structure::TimelineHorizontal,
        ),
        (
            "org.xmind.ui.timeline.horizontal.rtl",
            Structure::TimelineHorizontalRtl,
        ),
        (
            "org.xmind.ui.timeline.horizontal.up",
            Structure::TimelineHorizontalUp,
        ),
        (
            "org.xmind.ui.timeline.horizontal.down",
            Structure::TimelineHorizontalDown,
        ),
        (
            "org.xmind.ui.timeline.through.vertical",
            Structure::TimelineThrough,
        ),
        (
            "org.xmind.ui.timeline.through.vertical.btt",
            Structure::TimelineThroughUp,
        ),
        (
            "org.xmind.ui.timeline.through.symmetric.vertical",
            Structure::TimelineSymmetric,
        ),
        (
            "org.xmind.ui.timeline.through.symmetric.vertical.btt",
            Structure::TimelineSymmetricUp,
        ),
        (
            "org.xmind.ui.timeline.sided.horizontal",
            Structure::TimelineSided,
        ),
        (
            "org.xmind.ui.timeline.sided.horizontal.rtl",
            Structure::TimelineSidedRtl,
        ),
        (
            "org.xmind.ui.fishbone.leftHeaded",
            Structure::FishboneLeftHeaded,
        ),
        (
            "org.xmind.ui.fishbone.rightHeaded",
            Structure::FishboneRightHeaded,
        ),
        ("org.xmind.ui.spreadsheet", Structure::Matrix),
        ("org.xmind.ui.spreadsheet.column", Structure::MatrixColumn),
        ("org.xmind.ui.treetable", Structure::TreeTable),
        ("org.xmind.ui.treetable.toptitle", Structure::TreeTableTop),
        (
            "org.xmind.ui.treetable.righttitle",
            Structure::TreeTableRight,
        ),
        (
            "org.xmind.ui.treetable.bottomtitle",
            Structure::TreeTableBottom,
        ),
        ("org.xmind.ui.grid", Structure::Grid),
        (
            "org.xmind.ui.grid.brainstorming.root",
            Structure::GridBrainstorming,
        ),
    ];
    let mut seen = Vec::new();
    for (class, expected) in names {
        let (_, layout) = layout_of(class);
        assert_eq!(layout.structure, expected, "{class}");
        seen.push(expected);
    }
    for structure in Structure::ALL {
        assert!(
            seen.contains(&structure),
            "{structure:?} 没有对应的文件名称"
        );
    }
}

#[test]
fn logic_left_mirrors_logic_right() {
    let (_, right) = layout_of("org.xmind.ui.logic.right");
    let (_, left) = layout_of("org.xmind.ui.logic.left");
    for (a, b) in right.nodes.iter().zip(&left.nodes) {
        assert!((a.rect.x + b.rect.right()).abs() < 0.01, "左右应当镜像");
        assert_eq!(a.rect.y, b.rect.y);
    }
    assert!(left.nodes[1..].iter().all(|n| n.side == Side::Left));
}

#[test]
fn org_chart_puts_children_in_a_row_below_or_above() {
    for (class, below) in [
        ("org.xmind.ui.org-chart.down", true),
        ("org.xmind.ui.org-chart.up", false),
    ] {
        let (doc, layout) = layout_of(class);
        let root = &layout.nodes[0];
        let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
        assert_eq!(mains.len(), doc.topic(root.topic).unwrap().children().len());
        for pair in mains.windows(2) {
            assert!(pair[0].rect.right() <= pair[1].rect.x, "主分支从左到右排");
        }
        for node in &layout.nodes[1..] {
            let parent = &layout.nodes[node.parent.unwrap()];
            if below {
                assert!(node.rect.y >= parent.rect.bottom());
            } else {
                assert!(node.rect.bottom() <= parent.rect.y);
            }
        }
    }
}

#[test]
fn tree_chart_stacks_children_downwards_with_an_indent() {
    let (_, layout) = layout_of("org.xmind.ui.tree.right");
    let root = &layout.nodes[0];
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for node in &mains {
        assert!(node.rect.y >= root.rect.bottom(), "子主题在父主题下方");
        assert!(
            node.rect.x > root.rect.x + root.rect.w / 2.0,
            "子主题在主干右侧"
        );
        assert_eq!(node.rect.x, mains[0].rect.x, "子主题靠主干的一边对齐");
    }
    for pair in mains.windows(2) {
        assert!(pair[0].rect.bottom() <= pair[1].rect.y);
    }

    let (_, up) = layout_of("org.xmind.ui.tree.left.btt");
    let root = &up.nodes[0];
    for node in up.nodes.iter().filter(|n| n.depth == 1) {
        assert!(node.rect.bottom() <= root.rect.y, "自下而上时子主题在上方");
        assert!(node.rect.right() < root.rect.x + root.rect.w / 2.0);
    }
}

#[test]
fn vertical_timeline_alternates_sides() {
    let (_, layout) = layout_of("org.xmind.ui.timeline.vertical");
    let sides: Vec<Side> = layout
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .map(|n| n.side)
        .collect();
    assert_eq!(
        sides,
        [Side::Right, Side::Left, Side::Right, Side::Left],
        "第一个在右，之后左右交替"
    );
}

#[test]
fn brace_map_draws_one_brace_per_parent() {
    let (doc, layout) = layout_of("org.xmind.ui.brace.right");
    // 每个有子主题的父主题画上下两段括号，中间的子主题没有自己的线。
    let parents = layout
        .nodes
        .iter()
        .filter(|n| !doc.topic(n.topic).unwrap().children().is_empty())
        .count();
    let halves: usize = layout
        .links
        .iter()
        .map(|link| match &link.shape {
            mm_layout::Connector::Path(segments) => segments
                .iter()
                .filter(|s| matches!(s, mm_layout::Seg::Move(_)))
                .count(),
            other => panic!("括号图的线应该是路径：{other:?}"),
        })
        .sum();
    assert_eq!(halves, parents * 2);
}

#[test]
fn a_branch_can_use_its_own_structure() {
    let (mut doc, _) = build(None, BRANCHES);
    let branch = doc.find("市场调研").unwrap();
    doc.apply(Op::SetStructure {
        topic: branch,
        structure: Some("org.xmind.ui.org-chart.down".into()),
    })
    .unwrap();
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert_eq!(layout.structure, Structure::MindMap);
    assert_no_overlap(&doc, &layout);
    let parent = layout.nodes.iter().find(|n| n.topic == branch).unwrap();
    assert_eq!(parent.grow, Side::Down);
    for &child in doc.topic(branch).unwrap().children() {
        let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
        assert!(node.rect.y >= parent.rect.bottom(), "这一支按组织结构图排");
    }
}

#[test]
fn every_visible_child_is_connected() {
    let (_, layout) = layout_of("org.xmind.ui.tree.right");
    assert_eq!(layout.links.len(), layout.nodes.len() - 1);
    let (_, layout) = layout_of("org.xmind.ui.map");
    assert_eq!(layout.links.len(), layout.nodes.len() - 1);
}

#[test]
fn horizontal_timeline_keeps_topics_on_the_axis_and_hangs_children_above_and_below() {
    let (doc, layout) = layout_of("org.xmind.ui.timeline.horizontal");
    let root = &layout.nodes[0];
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for pair in mains.windows(2) {
        assert!(
            pair[0].rect.right() < pair[1].rect.x,
            "轴上的主题从左到右排"
        );
    }
    for (i, main) in mains.iter().enumerate() {
        assert_eq!(main.rect.center_y(), root.rect.center_y(), "中心压在轴线上");
        for &child in doc.topic(main.topic).unwrap().children() {
            let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
            if i % 2 == 0 {
                assert!(node.rect.bottom() <= main.rect.y, "第一个的子主题在上方");
            } else {
                assert!(node.rect.y >= main.rect.bottom());
            }
        }
    }
}

#[test]
fn fishbone_alternates_bones_above_and_below_the_spine() {
    let (doc, layout) = layout_of("org.xmind.ui.fishbone.leftHeaded");
    let spine = layout.nodes[0].rect.center_y();
    let mains: Vec<_> = layout.nodes.iter().filter(|n| n.depth == 1).collect();
    for (i, main) in mains.iter().enumerate() {
        let above = i % 2 == 0;
        assert_eq!(
            main.rect.bottom() <= spine,
            above,
            "大骨上下交替，第一根在上"
        );
        assert!(main.rect.x >= layout.nodes[0].rect.right(), "鱼头在左");
        // 小骨上的主题在大骨主题和脊线之间。
        for &child in doc.topic(main.topic).unwrap().children() {
            let node = layout.nodes.iter().find(|n| n.topic == child).unwrap();
            if above {
                assert!(node.rect.y >= main.rect.bottom() && node.rect.bottom() <= spine);
            } else {
                assert!(node.rect.bottom() <= main.rect.y && node.rect.y >= spine);
            }
        }
    }
    let (_, mirrored) = layout_of("org.xmind.ui.fishbone.rightHeaded");
    for (a, b) in layout.nodes.iter().zip(&mirrored.nodes) {
        assert!(
            (a.rect.x + b.rect.right()).abs() < 0.01,
            "鱼头在右是整体镜像"
        );
    }
}

/// 只改一支时沿用上一次排位结果（SheetLayout::refresh_edit）必须和整张重排完全一样。
/// 随机建图、随机增删移改标题，各种结构都走一遍。
#[test]
fn incremental_relayout_matches_a_full_layout_after_random_edits() {
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }
    fn title(rng: &mut Rng, i: usize) -> String {
        let words = [
            "计划",
            "A long English title",
            "第二行\n换行",
            "x",
            "预算与排期",
            "Q",
        ];
        let mut t = format!("{i}");
        for _ in 0..rng.next(3) {
            t.push_str(words[rng.next(words.len())]);
        }
        // 长到要折行的。
        if rng.next(5) == 0 {
            t.push_str(&"很长的标题要折成几行".repeat(4));
        }
        t
    }
    fn live(doc: &Document, root: TopicKey) -> Vec<(TopicKey, usize)> {
        let mut out = Vec::new();
        let mut stack = vec![(root, 0)];
        while let Some((k, d)) = stack.pop() {
            out.push((k, d));
            for &c in doc.topic(k).unwrap().children() {
                stack.push((c, d + 1));
            }
        }
        out
    }
    fn inside(doc: &Document, key: TopicKey, ancestor: TopicKey) -> bool {
        let mut at = Some(key);
        while let Some(k) = at {
            if k == ancestor {
                return true;
            }
            at = doc.topic(k).unwrap().parent();
        }
        false
    }
    let roots = [
        None,
        Some("org.xmind.ui.map.unbalanced"),
        Some("org.xmind.ui.map.clockwise"),
        Some("org.xmind.ui.logic.right"),
        Some("org.xmind.ui.logic.left"),
        Some("org.xmind.ui.org-chart.down"),
        Some("org.xmind.ui.brace.right"),
        Some("org.xmind.ui.tree.branch-aligned.left"),
        Some("org.xmind.ui.timeline.horizontal"),
        Some("org.xmind.ui.timeline.sided.horizontal"),
        Some("org.xmind.ui.timeline.vertical"),
        Some("org.xmind.ui.fishbone.leftHeaded"),
    ];
    let branch_structures = [
        Some("org.xmind.ui.org-chart.up"),
        Some("org.xmind.ui.logic.left"),
        Some("org.xmind.ui.brace.right"),
        Some("org.xmind.ui.tree.branch-aligned.left"),
    ];
    let m = EstimateMeasurer;
    let metrics = Metrics::default();
    let mut incremental = 0;
    // 改标题：走了增量的、一共的。
    let mut retitled = (0, 0);
    for (case, structure) in roots.iter().enumerate() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ ((case as u64 + 1) * 0x1234_5678));
        let mut doc = Document::new();
        let mut root_topic = Topic::new("root", Some("中心主题".into()));
        root_topic.structure = structure.map(str::to_string);
        let root = doc.alloc(root_topic).unwrap();
        let mut next = 0;
        // 随机长出一棵四层左右的树。
        let mut grown = vec![(root, 0usize)];
        while grown.len() < 120 {
            let (parent, depth) = grown[rng.next(grown.len())];
            if depth >= 4 {
                continue;
            }
            next += 1;
            let mut t = Topic::new(format!("t{next}"), Some(title(&mut rng, next)));
            // 一半的主题带着别的内容，改标题时只重排它自己。
            let extras = [
                r##"{"labels": ["急", "一个比较长的标签"]}"##,
                r##"{"markers": [{"markerId": "priority-1"}, {"markerId": "star-red"}]}"##,
                r##"{"notes": {"plain": {"content": "笔记\n两行"}}}"##,
                r##"{"notes": {"plain": {"content": "展开的笔记"}}, "notesDisplay": "block"}"##,
                r##"{"customWidth": 180}"##,
                r##"{"href": "https://example.com", "style": {"id": "s", "properties": {"fo:font-size": "20pt"}}}"##,
                r##"{"extensions": [{"provider": "ramo.table", "content": {"rows": [["甲", "12"], ["乙", ""]]}}]}"##,
                r##"{"extensions": [{"provider": "ramo.widthRange", "content": {"min": 90, "max": 140}}]}"##,
                r##"{"extensions": [{"provider": "ramo.clamp", "content": {"lines": 1}}, {"provider": "ramo.childAlign", "content": {"at": "first"}}]}"##,
                r##"{"extensions": [{"provider": "ramo.dot", "content": {"enabled": true}}]}"##,
                r##"{"markers": [{"markerId": "star-red"}], "extensions": [{"provider": "ramo.markerPlace", "content": {"at": "above"}}, {"provider": "ramo.childAlign", "content": {"at": "last"}}]}"##,
            ];
            if let Some(extra) = extras.get(rng.next(extras.len() * 2)) {
                let extra: mm_style::Json = extra.parse().unwrap();
                t.extra = extra.as_object().unwrap().clone();
            }
            if depth == 1 && rng.next(4) == 0 {
                t.structure =
                    branch_structures[rng.next(branch_structures.len())].map(str::to_string);
            }
            let key = doc.alloc(t).unwrap();
            doc.link(parent, Slot::Attached, key).unwrap();
            grown.push((key, depth + 1));
        }
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let mut layout = layout_sheet(&doc, 0, &m, &metrics).unwrap();
        for _ in 0..150 {
            let topics = live(&doc, root);
            let before = doc.revision();
            let (key, depth) = topics[rng.next(topics.len())];
            let op = match rng.next(5) {
                0 => {
                    next += 1;
                    let t = doc
                        .create(Topic::new(format!("t{next}"), Some(title(&mut rng, next))))
                        .unwrap();
                    let index = rng.next(doc.topic(key).unwrap().children().len() + 1);
                    Op::Attach {
                        topic: t,
                        parent: key,
                        index,
                    }
                }
                1 if depth >= 2 => Op::Detach { topic: key },
                2 if depth >= 2 => {
                    let (parent, _) = topics[rng.next(topics.len())];
                    if inside(&doc, parent, key) {
                        continue;
                    }
                    let mut index = rng.next(doc.topic(parent).unwrap().children().len() + 1);
                    if doc.topic(key).unwrap().parent() == Some(parent) {
                        index = index.min(doc.topic(parent).unwrap().children().len() - 1);
                    }
                    Op::Move {
                        topic: key,
                        parent,
                        index,
                    }
                }
                3 => {
                    let fields = [
                        ("labels", r##"["新标签"]"##),
                        ("markers", r##"[{"markerId": "flag-red"}]"##),
                        ("notes", r##"{"plain": {"content": "新笔记"}}"##),
                        ("customWidth", "120"),
                    ];
                    let (field, value) = fields[rng.next(fields.len())];
                    Op::SetTopicField {
                        topic: key,
                        key: field.into(),
                        value: (rng.next(3) > 0).then(|| value.parse().unwrap()),
                        position: None,
                    }
                }
                _ => Op::SetTitle {
                    topic: key,
                    title: Some(title(&mut rng, next + 1000)),
                },
            };
            if doc.apply(op).is_err() {
                continue;
            }
            let full = layout_sheet(&doc, 0, &m, &metrics).unwrap();
            let renamed = usize::from(doc.single_title_since(before).is_some());
            retitled.1 += renamed;
            if layout.refresh_edit(&doc, 0, before, &m).is_some() {
                retitled.0 += renamed;
                incremental += 1;
                for (i, (a, b)) in layout.nodes.iter().zip(&full.nodes).enumerate() {
                    assert_eq!(a, b, "结构 {structure:?}：第 {i} 个主题和整张重排不同");
                }
                assert_eq!(layout.nodes.len(), full.nodes.len(), "结构 {structure:?}");
                assert_eq!(layout.links, full.links, "结构 {structure:?}：连线不同");
                assert!(layout == full, "结构 {structure:?}：布局不同");
            }
            layout = full_or_keep(layout, full);
        }
    }
    // 大部分编辑应当走增量路径，否则这个测试什么也没守住。
    assert!(incremental > 600, "只有 {incremental} 次走了增量重排");
    assert!(
        retitled.0 * 10 >= retitled.1 * 9,
        "改标题有 {} 次，只有 {} 次走了增量重排",
        retitled.1,
        retitled.0
    );

    /// 增量结果已和整张重排比过；继续用增量结果，让沿用的缓存跨多次编辑累积。
    fn full_or_keep(
        layout: mm_layout::SheetLayout,
        full: mm_layout::SheetLayout,
    ) -> mm_layout::SheetLayout {
        if layout.nodes.len() == full.nodes.len() && layout == full {
            layout
        } else {
            full
        }
    }
}
