//! 骨架、风格预览、灵活自由主题。
use super::*;

fn theme_of(s: &Session, pointer: &str) -> Option<Value> {
    let theme = s.doc().sheets()[0].extra.get("theme")?;
    theme.pointer(pointer).cloned()
}

fn layout(s: &Session) -> mm_layout::SheetLayout {
    let metrics = mm_layout::Metrics::default();
    mm_layout::layout_sheet(s.doc(), 0, &mm_layout::EstimateMeasurer, &metrics).unwrap()
}

/// 换配色只换颜色：换骨架得到的形状要留着，反过来也一样。
#[test]
fn skeleton_and_colors_do_not_undo_each_other() {
    let mut s = Session::blank_seeded(7);
    ok(&mut s, "theme.skeleton", json!({"skeleton": "org-boxes"}));
    ok(&mut s, "theme.colorTheme", json!({"id": "bay"}));
    let shape = theme_of(&s, "/mainTopic/properties/shape-class");
    assert_eq!(shape, Some(json!("org.xmind.topicShape.rect")));
    ok(
        &mut s,
        "theme.skeleton",
        json!({"skeleton": "mindMap-pills"}),
    );
    let paper = theme_of(&s, "/map/properties/svg:fill");
    assert_eq!(paper, Some(json!("#f0f5fa")));
}

#[test]
fn every_skeleton_uses_a_structure_and_shapes_we_can_draw() {
    let mut s = Session::blank_seeded(9);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "乙");
    for skeleton in mm_session::commands::SKELETONS {
        ok(&mut s, "theme.skeleton", json!({"skeleton": skeleton.id}));
        let layout = layout(&s);
        assert_eq!(layout.unsupported_structure, None, "{}", skeleton.id);
        for node in &layout.nodes {
            let style = &node.style;
            assert_ne!(style.shape, mm_layout::Shape::Other, "{}", skeleton.id);
            assert_eq!(style.line_sketch, skeleton.hand_drawn, "{}", skeleton.id);
        }
    }
}

#[test]
fn the_preview_is_a_picture_and_leaves_the_map_alone() {
    let mut s = Session::blank_seeded(8);
    let plain = ok(&mut s, "theme.themeEditor.preview", json!({}));
    assert!(plain["data"].as_str().unwrap().len() > 1000);
    let props = json!({"mainTopic": {"svg:fill": "#00FF00"}});
    let args = json!({"properties": props});
    let changed = ok(&mut s, "theme.themeEditor.preview", args);
    assert_ne!(plain["data"], changed["data"]);
    let main = &changed["theme"]["mainTopic"]["properties"];
    assert_eq!(main["svg:fill"], "#00FF00");
    let flat = json!({"category": "boundary", "properties": {"line-color": "#FF0000"}});
    let flat = ok(&mut s, "theme.themeEditor.preview", flat);
    assert_ne!(plain["data"], flat["data"], "外框也在样图里");
    assert!(!s.is_dirty());
    assert_eq!(sheet_field(&s, 0, "theme"), None);
    let wrong = json!({"properties": {"nothing": {"a": "b"}}});
    assert!(run(&mut s, "theme.themeEditor.preview", wrong).is_err());

    ok(
        &mut s,
        "theme.customTheme",
        json!({"name": "绿", "properties": props}),
    );
    let fill = theme_of(&s, "/mainTopic/properties/svg:fill");
    assert_eq!(fill, Some(json!("#00FF00")), "试好的样式能存下来");
}

/// 灵活自由主题：带下级的自由主题放在哪就是哪，不会被推到主树外面。
#[test]
fn flexible_floating_topics_stay_where_they_are_put() {
    let mut s = from_root(
        r#"{"id":"r","title":"中心","children":{"attached":[{"id":"a","title":"甲"}],
        "detached":[{"id":"f","title":"自由","position":{"x":20,"y":10},
        "children":{"attached":[{"id":"g","title":"下级"}]}}]}}"#,
    );
    let off = |s: &Session| {
        let layout = layout(s);
        let find = |n: &&mm_layout::Placed| Some(n.topic) == s.doc().find("f");
        let r = layout.nodes.iter().find(find).unwrap().rect;
        (r.x + r.w / 2.0 - 20.0).hypot(r.center_y() - 10.0)
    };
    assert!(off(&s) > 20.0, "平时会被推开");
    ok(&mut s, "map.flexibleFloating", json!({"enabled": true}));
    assert!(off(&s) < 0.5, "{}", off(&s));
    ok(&mut s, "edit.undo", json!({}));
    assert!(off(&s) > 20.0);
}
