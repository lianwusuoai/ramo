//! 长标题只显示几行、缩成小点、标记放上方、下级对齐。
use super::*;
use serde_json::json;

fn placed(s: &Session, id: &str) -> mm_layout::Placed {
    let layout = mm_layout::layout_sheet(s.doc(), 0, &mm_export::FontMeasurer, &Default::default());
    let key = s.doc().find(id).unwrap();
    let mut nodes = layout.unwrap().nodes.into_iter();
    nodes.find(|n| n.topic == key).unwrap()
}

#[test]
fn a_clamped_title_shows_fewer_lines_but_keeps_every_word() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let long = "这个主题写了很长很长的一段话".repeat(12);
    let a = add(&mut s, &r, &long);
    let full = placed(&s, &a).rect;
    ok(&mut s, "topic.clamp", json!({"topic": [a], "lines": 2}));
    let short = placed(&s, &a);
    let shown = short.wrapped_title.unwrap();
    assert_eq!(shown.split('\n').count(), 2);
    assert!(shown.ends_with('…') && short.rect.h < full.h / 2.0);
    assert!(short.rect.w <= full.w + 1.0, "省略号不能把盒子撑宽");
    let key = s.doc().find(&a).unwrap();
    assert_eq!(s.doc().topic(key).unwrap().title_str(), long);
    // 富文本标题同样收短。
    ok(
        &mut s,
        "text.part",
        json!({"topic": a, "format": "color", "toChar": 2, "value": "#FF0000"}),
    );
    let rich = placed(&s, &a);
    let spans = rich.spans.unwrap();
    assert!(spans.last().unwrap().text.ends_with('…'));
    assert!((rich.rect.h - short.rect.h).abs() < 2.0);
    // 不填行数是来回切换；短标题不受影响。
    ok(&mut s, "topic.clamp", json!({"topic": a}));
    assert!(placed(&s, &a).rect.h > full.h - 2.0);
    let b = add(&mut s, &r, "短");
    ok(&mut s, "topic.clamp", json!({"topic": b}));
    assert_eq!(placed(&s, &b).wrapped_title, None);
    ok(&mut s, "edit.undo", json!({}));
    assert!(run(&mut s, "topic.clamp", json!({"topic": b, "lines": 101})).is_err());
}

#[test]
fn a_dot_hides_its_own_content_and_keeps_the_branch() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲的标题");
    let b = add(&mut s, &a, "乙");
    ok(&mut s, "insert.label", json!({"topic": a, "label": "急"}));
    ok(&mut s, "topic.dot", json!({"topic": a}));
    let dot = placed(&s, &a);
    assert!(dot.rect.w == dot.rect.h && dot.rect.w < 20.0 && dot.labels.is_empty());
    assert!(placed(&s, &b).rect.w > 20.0);
    let dir = TempDir::new("dot");
    let path = dir.path("a.svg");
    ok(&mut s, "file.export.svg", json!({"path": path}));
    let svg = std::fs::read_to_string(path).unwrap();
    assert!(svg.contains("乙") && !svg.contains("甲的标题") && !svg.contains('急'));
    assert!(run(&mut s, "topic.dot", json!({"topic": r})).is_err());
    ok(&mut s, "topic.dot", json!({"topic": a}));
    assert_eq!(placed(&s, &a).labels.len(), 1);
}

#[test]
fn markers_can_sit_above_the_title() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let (a, b) = (add(&mut s, &r, "甲"), add(&mut s, &r, "乙"));
    for id in [&a, &b] {
        for marker in ["priority-1", "star-red"] {
            ok(
                &mut s,
                "insert.marker",
                json!({"topic": id, "marker": marker}),
            );
        }
    }
    let above = |s: &Session, id: &str| {
        let n = placed(s, id);
        let clear = n.markers.iter().all(|m| m.y + m.size <= n.text.y + 0.1);
        let inside = n
            .markers
            .iter()
            .all(|m| m.x >= 0.0 && m.x + m.size <= n.rect.w);
        assert_eq!(n.markers.len(), 2);
        clear && inside
    };
    assert!(!above(&s, &a));
    ok(&mut s, "map.markerPlace", json!({"at": "above"}));
    ok(
        &mut s,
        "topic.markerPlace",
        json!({"topic": b, "at": "beside"}),
    );
    assert!(above(&s, &a) && !above(&s, &b));
    ok(
        &mut s,
        "topic.markerPlace",
        json!({"topic": b, "at": "auto"}),
    );
    assert!(above(&s, &b));
    ok(&mut s, "map.markerPlace", json!({"at": "beside"}));
    assert!(!above(&s, &a) && !above(&s, &b));
    assert!(run(&mut s, "map.markerPlace", json!({"at": "below"})).is_err());
}

#[test]
fn a_topic_lines_up_with_the_chosen_child_on_both_sides() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    // 两支分在左右两侧，左侧的列是倒着排的。
    let branches = [add(&mut s, &r, "右"), add(&mut s, &r, "左")];
    for branch in &branches {
        let kids: Vec<String> = (0..4)
            .map(|i| add(&mut s, branch, &format!("{i}")))
            .collect();
        let line = |s: &Session, id: &str| placed(s, id).anchor_y();
        let gap = |s: &Session, kid: &str| (line(s, branch) - line(s, kid)).abs();
        let heights: Vec<f32> = kids.iter().map(|k| line(&s, k)).collect();
        let top = if heights[0] < heights[3] { 0 } else { 3 };
        ok(
            &mut s,
            "topic.childAlign",
            json!({"topic": branch, "at": "first"}),
        );
        assert!(gap(&s, &kids[top]) < 0.5);
        ok(
            &mut s,
            "topic.childAlign",
            json!({"topic": branch, "at": "last"}),
        );
        assert!(gap(&s, &kids[3 - top]) < 0.5);
        ok(
            &mut s,
            "topic.childAlign",
            json!({"topic": branch, "at": "middle"}),
        );
        assert!(gap(&s, &kids[0]) > 20.0 && gap(&s, &kids[3]) > 20.0);
    }
}

#[test]
fn folded_children_are_shown_one_at_a_time() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let kids: Vec<String> = ["一", "二", "三"].map(|t| add(&mut s, &a, t)).into();
    let under = add(&mut s, &kids[1], "二下面");
    assert!(run(&mut s, "topic.showNext", json!({"topic": a})).is_err());
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    let before = s.doc().revision();
    assert!(s.hiding(0).is_none());
    ok(&mut s, "topic.showNext", json!({"topic": a}));
    let on = |s: &Session, id: &str| {
        let shown = s.hiding(0).unwrap();
        let layout = mm_layout::layout_only(
            s.doc(),
            0,
            None,
            &mm_export::FontMeasurer,
            &Default::default(),
            None,
            Some(mm_layout::Only {
                kept: &shown.kept,
                open: &shown.open,
            }),
        );
        let key = s.doc().find(id).unwrap();
        layout.unwrap().nodes.iter().any(|n| n.topic == key)
    };
    assert!(on(&s, &kids[0]) && !on(&s, &kids[1]) && !on(&s, &under));
    let r2 = ok(&mut s, "topic.showNext", json!({"topic": a}));
    assert_eq!(r2, json!({"shown": 2, "total": 3}));
    assert!(on(&s, &kids[1]) && on(&s, &under) && !on(&s, &kids[2]));
    assert_eq!(s.doc().revision(), before, "没露完时不改文件");
    ok(&mut s, "topic.showNext", json!({"topic": a}));
    assert!(s.hiding(0).is_none());
    let key = s.doc().find(&a).unwrap();
    assert!(!s.doc().topic(key).unwrap().folded);
}

#[test]
fn an_svg_outline_becomes_the_topic_shape() {
    let dir = std::env::temp_dir().join(format!("ramo-shape-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.svg");
    std::fs::write(
        &path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M5 0L10 10H0Z"/></svg>"#,
    )
    .unwrap();
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let plain = placed(&s, &a).rect;
    ok(&mut s, "style.shapeSvg", json!({"topic": a, "path": path}));
    let node = placed(&s, &a);
    assert!(
        node.rect.w > plain.w && node.rect.h > plain.h,
        "要给字留地方"
    );
    let figure = mm_layout::figure(&node.style, node.rect).unwrap();
    assert_eq!(figure.faces[0].len(), 3);
    // 存盘再打开还在，导出的图里也画得出来。
    let file = dir.join("a.xmind");
    ok(&mut s, "file.saveAs", json!({"path": file}));
    let back = Session::open(&file).unwrap();
    assert!(mm_layout::figure(&placed(&back, &a).style, node.rect).is_some());
    let bad = json!({"topic": a, "value": "ramo.svg:1"});
    assert!(run(&mut s, "style.shape", bad).is_err());
    for shape in ["ramo.merge", "ramo.gatewayParallel", "ramo.comment"] {
        ok(&mut s, "style.shape", json!({"topic": a, "value": shape}));
        let node = placed(&s, &a);
        assert!(
            mm_layout::figure(&node.style, node.rect).is_some(),
            "{shape}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
