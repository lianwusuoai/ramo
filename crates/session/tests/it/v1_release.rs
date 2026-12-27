//! 第一版发布范围（docs/release-v1-scope.md）：档位表与注册表一致、桌面入口只用正式命令，
//! 以及为了让桌面「线样式」控件名副其实而补上的分支线样式（style.branchPattern）。

use super::*;
use mm_session::tiers::{self, Tier};

#[test]
fn v1_tier_table_names_only_registered_commands() {
    assert_eq!(
        tiers::unknown_entries(),
        Vec::<&str>::new(),
        "档位表里的 ID 或前缀必须对得上注册表，否则改名后档位会悄悄失效"
    );
    // 审阅并撤回 Agent 改动是 Agent 控制的安全阀，虽在 ai. 前缀下也必须是正式档。
    assert_eq!(tiers::classify("ai.agent.review").0, Tier::Stable);
    assert_eq!(tiers::classify("ai.agent").0, Tier::Hidden);
}

/// 界面上写明「试用」的命令：文件菜单的「更多导入/导出（试用）」，以及联系、外框、专区、
/// 概要括号的样式面板，画布菜单的「画面效果（试用）」，文件菜单的「隐私打码（试用）」，文件打不开时
/// 提示里的「修复打开（试用）」。加进来之前先确认界面上标了「试用」。
const TRIAL: &[&str] = &[
    "export.customTheme",
    "export.excel",
    "export.powerpoint",
    "export.taskCalendar",
    "export.taskExcel",
    "export.word",
    "file.repairOpen",
    "import.customTheme",
    "import.otherMindMap",
    "import.template",
    "import.word",
    "map.autoColorFloating",
    "map.compact",
    "map.freeBranch",
    "map.handDrawn",
    "map.relLineFollowTopic",
    "map.showBoundaryTitle",
    "map.showRelTitle",
    "map.taperedLine",
    "map.texture",
    "map.topicOverlap",
    "map.uniformLength",
    "map.watermark",
    "style.boundary.border",
    "style.boundary.fill",
    "style.boundary.shape",
    "style.boundary.text",
    "style.matrix.borders",
    "style.rel.arrows",
    "style.rel.line",
    "style.rel.shape",
    "style.rel.text",
    "style.summary.line",
    "style.summary.shape",
    "style.zone.border",
    "style.zone.fill",
    "tools.dataMasking",
    "tools.mergeFiles",
];

/// 桌面菜单、工具栏、面板直接引用的命令都必须是正式档，或者是写明「试用」的实验档：
/// 界面上出现的功能必须真的能用，没验证到位的必须说清楚。
#[test]
fn v1_desktop_entries_use_only_stable_commands() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../desktop/src");
    let mut offenders = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for command in commands::registry() {
            let (tier, _) = tiers::classify(command.id);
            let trial = tier == Tier::Experimental && TRIAL.contains(&command.id);
            if tier != Tier::Stable && !trial && source.contains(&format!("\"{}\"", command.id)) {
                offenders.push(format!(
                    "{} 引用了 {}（{}）",
                    path.file_name().unwrap().to_string_lossy(),
                    command.id,
                    tier.as_str()
                ));
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:#?}");
}

fn layout0(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

fn link_pattern(s: &Session, topic: &str) -> mm_layout::LinePattern {
    let layout = layout0(s);
    let key = s.doc().find(topic).unwrap();
    let node = layout.nodes.iter().position(|n| n.topic == key).unwrap();
    layout
        .links
        .iter()
        .find(|l| l.node == node)
        .unwrap_or_else(|| panic!("{topic} 应有一条连进来的分支线"))
        .pattern
}

fn svg(s: &mut Session, dir: &TempDir, name: &str) -> String {
    let path = dir.path(name);
    ok(s, "file.export.svg", json!({ "path": path }));
    std::fs::read_to_string(&path).unwrap()
}

/// SVG 里分支线的 `<path … fill="none" stroke=… stroke-linejoin=…/>` 元素。
fn branch_paths(svg: &str) -> Vec<&str> {
    svg.match_indices("<path d=\"")
        .map(|(i, _)| &svg[i..i + svg[i..].find("/>").unwrap()])
        .filter(|el| el.contains("stroke-linejoin"))
        .collect()
}

#[test]
fn v1_branch_pattern_reaches_layout_export_and_undoes() {
    use mm_layout::LinePattern;
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    let a1 = add(&mut s, &a, "A1");
    let b = add(&mut s, &r, "B");
    assert_eq!(link_pattern(&s, &a), LinePattern::Solid, "默认实线");

    ok(
        &mut s,
        "style.branchPattern",
        json!({ "topic": a, "value": "dash" }),
    );
    assert_eq!(link_pattern(&s, &a), LinePattern::Dash);
    assert_eq!(
        link_pattern(&s, &a1),
        LinePattern::Dash,
        "子分支沿用上级的线样式"
    );
    assert_eq!(link_pattern(&s, &b), LinePattern::Solid, "别的分支不受影响");

    let dir = TempDir::new("v1-branch-pattern");
    let drawn = svg(&mut s, &dir, "dash.svg");
    let dashed = branch_paths(&drawn)
        .into_iter()
        .filter(|p| p.contains("stroke-dasharray"))
        .count();
    assert_eq!(dashed, 2, "A 和 A1 两条线画成虚线：{drawn}");

    // 不画线：这条线从导出里消失，其余照画。
    let before = branch_paths(&drawn).len();
    ok(
        &mut s,
        "style.branchPattern",
        json!({ "topic": b, "value": "none" }),
    );
    assert_eq!(link_pattern(&s, &b), LinePattern::None);
    let hidden = svg(&mut s, &dir, "none.svg");
    assert_eq!(branch_paths(&hidden).len(), before - 1);

    // 手绘虚线暂按虚线画；子主题自己设置的优先于上级。
    ok(
        &mut s,
        "style.branchPattern",
        json!({ "topic": a1, "value": "handdrawn-dash" }),
    );
    assert_eq!(link_pattern(&s, &a1), LinePattern::Dash);
    ok(
        &mut s,
        "style.branchPattern",
        json!({ "topic": a1, "value": "dot" }),
    );
    assert_eq!(link_pattern(&s, &a1), LinePattern::Dot);

    for _ in 0..4 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(link_pattern(&s, &a), LinePattern::Solid, "撤销后回到实线");
    assert_eq!(link_pattern(&s, &b), LinePattern::Solid);
}

#[test]
fn v1_line_pattern_dash_lengths_scale_with_width() {
    use mm_layout::LinePattern;
    assert!(LinePattern::Solid.dashes(2.0).is_empty());
    assert!(LinePattern::None.dashes(2.0).is_empty());
    let thin = LinePattern::DashDot.dashes(1.0);
    let thick = LinePattern::DashDot.dashes(3.0);
    assert_eq!(thin.len() % 2, 0, "画、空成对出现");
    assert!(
        thin.iter()
            .zip(&thick)
            .all(|(a, b)| (b - a * 3.0).abs() < 1e-4),
        "线越粗，虚线的段和空隙按比例变长：{thin:?} {thick:?}"
    );
}

/// 遗留问题：marker.legend 曾把统计出的 `entries` 写进文件的 legend 对象。
/// 格式规范（docs/format/02-content-json.md §9）里 legend 只有 visibility、position、markers；
/// 条目随使用情况实时计算，只在返回值里给出。早先版本写进去的 entries 也一并清掉。
#[test]
fn v1_marker_legend_writes_only_format_fields() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A");
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": a, "marker": "priority-1" }),
    );
    let reply = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "marker": "priority-1", "description": "最急", "x": 10, "y": 20 }),
    );
    assert_eq!(
        reply["entries"].as_array().unwrap().len(),
        1,
        "返回值照常给出条目"
    );

    let legend = s.doc().sheets()[0].extra.get("legend").unwrap().clone();
    let mut keys: Vec<&str> = legend
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["markers", "position", "visibility"], "{legend}");
}

/// 每条正式命令在桌面上都要有入口（菜单、工具栏、右键菜单、面板或主页），
/// 不能只有 Agent 和命令行能用。入口真的调用命令由桌面端的界面测试守住。
#[test]
fn v1_every_stable_command_has_a_desktop_entry() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../desktop/src");
    let mut sources = String::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            sources.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
    let missing: Vec<&str> = commands::registry()
        .iter()
        .filter(|c| tiers::classify(c.id).0 == Tier::Stable)
        .filter(|c| !sources.contains(&format!("\"{}\"", c.id)))
        .map(|c| c.id)
        .collect();
    assert!(
        missing.is_empty(),
        "这些正式命令在桌面上没有入口：{missing:#?}"
    );
}

fn sports() -> Session {
    Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind"),
    )
    .unwrap()
}

#[test]
fn review_note_and_marker_must_leave_room_for_title() {
    let s = sports();
    for node in layout0(&s).nodes {
        for m in node.markers {
            // 标记在标题左边，笔记等信息图标在标题右边（docs/format/06 §1.1 前缀与后缀）。
            if mm_layout::info_art(&m.id, mm_layout::Color::rgb(0, 0, 0)).is_some() {
                assert!(m.x >= node.text.right(), "{} 压住标题右边缘", m.id);
                assert!(m.x + m.size <= node.rect.w, "{} 越过盒子右边缘", m.id);
            } else {
                assert!(m.x + m.size <= node.text.x, "{} 越过标题左边缘", m.id);
            }
        }
    }
}

#[test]
fn review_labels_and_arrows_survive_export() {
    let mut s = sports();
    let dir = TempDir::new("sports-export");
    let out = svg(&mut s, &dir, "sports.svg");
    assert!(out.contains("Healthy Living") && out.contains("Full-body"));
    assert_eq!(out.matches("class=\"rel-arrow\"").count(), 2);
    assert!(out.contains("Team Sport"));
}

#[test]
fn review_wrap_and_note_bounds() {
    let s = from_root(
        r#"{"id":"r","title":"第一行第二行第三行第四行","customWidth":100,"notes":{"plain":{"content":"宽笔记测试内容不会被裁剪"}},"notesDisplay":"block"}"#,
    );
    let l = layout0(&s);
    let n = &l.nodes[0];
    let note = n.absolute(n.note.as_ref().unwrap().rect);
    assert!(l.bounds.bottom() >= note.bottom() && l.bounds.right() >= note.right());
    let out = mm_export::svg(s.doc(), &l);
    assert!(out.matches("<tspan ").count() > 1);
}

#[test]
fn review_empty_layer_order_keeps_floating_topics() {
    let s = from_content(
        r#"[{"id":"s","arrangeableLayerOrder":[],"rootTopic":{"id":"r","title":"根","children":{"detached":[{"id":"f","title":"浮动","position":{"x":300,"y":200}}]}}}]"#,
    );
    assert_eq!(layout0(&s).nodes.len(), 2);
}

#[test]
fn review_relationships_keep_clear_of_nodes_and_parent_links() {
    let s = sports();
    let l = layout0(&s);
    assert_eq!(l.relationships.len(), 2);
    for r in &l.relationships {
        let (name, rect) = r.title.as_ref().unwrap();
        for n in &l.nodes {
            assert!(!n.occupied().intersects(rect));
            for i in 1..64 {
                let (x, y) = mm_layout::cubic_point(r.points, i as f32 / 64.);
                assert!(
                    !(x > n.rect.x && x < n.rect.right() && y > n.rect.y && y < n.rect.bottom())
                );
            }
        }
        if name == "Team Sport" {
            assert!(
                rect.y > l.nodes[0].rect.bottom(),
                "回到根主题的联系应绕过主分支"
            );
        }
    }
}

#[test]
fn edited_map_refreshes_existing_preview_only_on_save() {
    let dir = TempDir::new("edited-preview");
    let mut s = sports();
    let name = "Thumbnails/thumbnail.png";
    let before = s.package().entry_bytes(name).unwrap().unwrap();
    let topic = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":topic, "title":"预览已更新"}),
    );
    let path = dir.path("preview.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let after = s.package().entry_bytes(name).unwrap().unwrap();
    assert!(after != before, "保存后仍显示原版旧缩略图");
    let png = image::load_from_memory(&after).unwrap();
    assert!(png.width().max(png.height()) <= 1024);
}

/// 格式层的往返测试之外，走用户真正用到的会话、事务与另存命令。
#[test]
fn real_corpus_two_edit_sessions_and_unchanged_copy() {
    let dir = TempDir::new("interop");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(corpus.join("manifest.json")).unwrap()).unwrap();
    for (i, item) in manifest["files"].as_array().unwrap().iter().enumerate() {
        if item["origin"] != "xmind-app" {
            continue;
        }
        let source = corpus.join(item["path"].as_str().unwrap());
        let mut session = Session::open(&source).unwrap();
        let copy = dir.path(&format!("{i}-copy.xmind"));
        ok(&mut session, "file.saveAs", json!({"path":copy}));
        assert!(
            std::fs::read(&source).unwrap() == std::fs::read(&copy).unwrap(),
            "{source:?}"
        );
        if item["expect"] == "readonly" {
            assert!(matches!(session.package().access(), Access::ReadOnly(_)));
            continue;
        }

        let before = session.doc().clone();
        let parent = root(&mut session, 0);
        let title = "跨版本回读·第一轮";
        ok(
            &mut session,
            "topic.setTitle",
            json!({"topic":parent,"title":title}),
        );
        ok(&mut session, "edit.undo", json!({}));
        assert!(session.doc().content_eq(&before), "{source:?}");
        ok(&mut session, "edit.redo", json!({}));
        let first = dir.path(&format!("{i}-first.xmind"));
        ok(&mut session, "file.saveAs", json!({"path":first}));
        let mut next = Session::open(std::path::Path::new(&first)).unwrap();
        assert_eq!(id(&mut next, title), parent);
        let extra = "回读后新增的子主题";
        let child = add(&mut next, &parent, extra);
        let second = dir.path(&format!("{i}-second.xmind"));
        ok(&mut next, "file.saveAs", json!({"path":second}));
        let mut last = Session::open(std::path::Path::new(&second)).unwrap();
        assert_eq!(id(&mut last, extra), child);
        assert!(last.doc().content_eq(next.doc()), "{source:?}");
        let original = Session::open(&source).unwrap();
        for entry in original.package().entries() {
            if entry.name != "content.json" && entry.name != "Thumbnails/thumbnail.png" {
                assert!(
                    original.package().entry_bytes(&entry.name).unwrap()
                        == last.package().entry_bytes(&entry.name).unwrap(),
                    "{source:?} {}",
                    entry.name
                );
            }
        }
    }
}

/// 在每张真实画布上检查主题盒，以及展平后分支、标注与关系线的内部采样点。
#[test]
fn real_sheets_keep_topics_and_connectors_clear() {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(corpus.join("manifest.json")).unwrap()).unwrap();
    let mut failures = Vec::new();
    for item in manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["origin"] == "xmind-app" && f["expect"] == "roundtrip")
    {
        let file = item["path"].as_str().unwrap();
        let session = Session::open(&corpus.join(file)).unwrap();
        for i in 0..session.doc().sheets().len() {
            let layout = mm_layout::layout_sheet(
                session.doc(),
                i,
                &mm_layout::EstimateMeasurer,
                &mm_layout::Metrics::default(),
            )
            .unwrap();
            let segments: Vec<_> = layout
                .links
                .iter()
                .flat_map(|link| link.shape.flatten())
                .collect();
            for (j, node) in layout.nodes.iter().enumerate() {
                let a = node.occupied();
                if layout.nodes[..j]
                    .iter()
                    .any(|other| a.intersects(&other.occupied()))
                {
                    failures.push(format!("{file} 画布 {i} 主题 {j} 遮挡"));
                }
                let inside = |(x, y): (f32, f32)| {
                    x > a.x + 1. && x < a.right() - 1. && y > a.y + 1. && y < a.bottom() - 1.
                };
                if segments.iter().any(|path| {
                    path.windows(2).any(|pair| {
                        (0..=10).any(|step| {
                            let [(x, y), (u, v)] = [pair[0], pair[1]];
                            let t = step as f32 / 10.;
                            inside((x + (u - x) * t, y + (v - y) * t))
                        })
                    })
                }) || layout.relationships.iter().any(|r| {
                    (1..100)
                        .any(|step| inside(mm_layout::cubic_point(r.points, step as f32 / 100.)))
                        || r.title
                            .as_ref()
                            .is_some_and(|(_, caption)| caption.intersects(&a))
                }) {
                    failures.push(format!("{file} 画布 {i} 主题 {j} 穿线或标题遮挡"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn legacy_upgrade_keeps_nested_floating_topics_visible() {
    let s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
      {"id":"a","title":"第一分支","children":{"detached":[
        {"id":"d","title":"嵌套浮动","position":{"x":10,"y":78}}]}},
      {"id":"b","title":"第二分支"}]}}"#,
    );
    let l = layout0(&s);
    assert_eq!(l.nodes.len(), 4);
    assert_eq!(l.skipped_aux, 0);
    assert!(mm_export::svg(s.doc(), &l).contains("嵌套浮动"));
}

#[test]
fn imported_floating_topic_avoids_an_attached_topic_without_rewriting_position() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "主题");
    let b = layout0(&s).nodes[1].rect;
    let x = b.x + b.w / 2.;
    let y = b.center_y();
    ok(
        &mut s,
        "topic.addFloating",
        json!({"x":x,"y":y,"title":"自由"}),
    );
    let l = layout0(&s);
    assert!(
        l.nodes
            .iter()
            .all(|n| n.topic == s.doc().find(&a).unwrap() || !n.occupied().intersects(&b))
    );
}

#[test]
fn polar_relationship_avoids_intervening_topic() {
    let s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","title":"中间障碍","children":{
     "detached":[{"id":"a","title":"左","position":{"x":-250,"y":0}},{"id":"b","title":"右","position":{"x":250,"y":0}}]}},
     "relationships":[{"id":"line","end1Id":"a","end2Id":"b","controlPoints":{"0":{"amount":0.3,"angle":0},"1":{"amount":0.3,"angle":0}}}]}]"#,
    );
    let l = layout0(&s);
    let a = l.nodes[0].rect;
    for i in 1..100 {
        let (x, y) = mm_layout::cubic_point(l.relationships[0].points, i as f32 / 100.);
        assert!(!(x > a.x && x < a.right() && y > a.y && y < a.bottom()));
    }
}

#[test]
fn imported_floating_labels_clear_root_unless_overlap_is_explicit() {
    let s = from_root(
        r#"{"id":"r","title":"中心标题","children":{"detached":[{"id":"a","title":"导入浮动甲","position":{"x":1,"y":2}},{"id":"b","title":"导入浮动乙","position":{"x":3,"y":4}}]}}"#,
    );
    let l = layout0(&s);
    assert_eq!(l.nodes.len(), 3);
    for (i, n) in l.nodes.iter().enumerate() {
        assert!(l.nodes[..i].iter().all(|p| !p.rect.intersects(&n.rect)))
    }
    assert_eq!(
        s.doc().topic(s.doc().find("a").unwrap()).unwrap().extra["position"]["x"],
        1
    );
    let s = from_content(
        r#"[{"id":"s","topicOverlapping":"overlap","rootTopic":{"id":"r","title":"中心","children":{"detached":[{"id":"a","title":"手工层叠","position":{"x":1,"y":2}}]}}}]"#,
    );
    let l = layout0(&s);
    assert!(l.nodes[0].rect.intersects(&l.nodes[1].rect));
}

#[test]
fn floating_paragraphs_wrap_at_their_saved_anchors() {
    // Issue #1：长段落不能因按一整行测量、碰到左右分支而被挪到主树以外。
    let paragraph = "这是一段说明文字".repeat(8);
    let s = from_root(&json!({
        "id":"r","title":"中心主题读书笔记","children":{
            "attached": (0..4).map(|i|json!({"id":format!("b{i}"),"title":"分支",
                "children":{"attached":(0..6).map(|j|json!({"id":format!("s{i}-{j}"),"title":"条目"})).collect::<Vec<_>>()}})).collect::<Vec<_>>(),
            "detached":[
                {"id":"top","title":paragraph,"position":{"x":13,"y":-134}},
                {"id":"bottom","title":format!("{paragraph}\n第二段"),"position":{"x":2,"y":133}}
            ]
        }
    }).to_string());
    let layout = layout0(&s);
    for (id, x, y) in [("top", 13., -134.), ("bottom", 2., 133.)] {
        let key = s.doc().find(id).unwrap();
        let n = layout.nodes.iter().find(|n| n.topic == key).unwrap();
        assert!((n.rect.center_y() - y).abs() < 0.01, "{id}: {:?}", n.rect);
        assert!((n.rect.x + n.rect.w / 2. - x).abs() < 0.01);
        let wrapped = n.wrapped_title.as_deref().unwrap();
        assert!(wrapped.contains('\n'));
        assert_eq!(
            wrapped.replace('\n', ""),
            s.doc().topic(key).unwrap().title_str().replace('\n', "")
        );
        assert!(
            layout
                .nodes
                .iter()
                .all(|other| other.topic == key || !other.occupied().intersects(&n.occupied()))
        );
    }
}

#[test]
fn nested_floating_label_avoids_its_owner_without_following_distant_notes() {
    let s = from_root(
        r#"{"id":"r","title":"中心","children":{
        "attached":[{"id":"a","title":"分支","children":{"detached":[
            {"id":"d","title":"说明","position":{"x":0,"y":1}}]}}],
        "detached":[{"id":"t","title":"上","position":{"x":-500,"y":-900}},
                    {"id":"b","title":"下","position":{"x":-500,"y":900}}]}}"#,
    );
    let layout = layout0(&s);
    let rect = |id| {
        layout
            .nodes
            .iter()
            .find(|n| s.doc().find(id) == Some(n.topic))
            .unwrap()
            .rect
    };
    assert!(!rect("a").intersects(&rect("d")));
    assert!((rect("d").center_y() - rect("a").center_y()).abs() < 100.);
}
