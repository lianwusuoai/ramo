//! 默认风格、沿用上次的风格、换风格时已改的样式。
use super::*;

fn theme_of(s: &Session, pointer: &str) -> Option<Value> {
    let theme = s.doc().sheets()[0].extra.get("theme")?;
    theme.pointer(pointer).cloned()
}

fn layout(s: &Session) -> mm_layout::SheetLayout {
    let metrics = mm_layout::Metrics::default();
    mm_layout::layout_sheet(s.doc(), 0, &mm_layout::EstimateMeasurer, &metrics).unwrap()
}

fn fill(s: &Session, index: usize) -> Option<mm_layout::Color> {
    layout(s).nodes[index].style.fill
}

#[test]
fn new_maps_wear_the_chosen_default_look() {
    let mut s = Session::blank_seeded(1);
    let args = json!({"enabled": true, "skeleton": "org-down", "colorTheme": "clay"});
    ok(&mut s, "theme.defaultForNew", args);
    ok(&mut s, "file.newTab", json!({}));
    let root = s.doc().sheets()[0].root;
    let structure = s.doc().topic(root).unwrap().structure.clone();
    assert_eq!(structure.as_deref(), Some("org.xmind.ui.org-chart.down"));
    let paper = theme_of(&s, "/map/properties/svg:fill");
    assert_eq!(paper, Some(json!("#faf3ef")));
    assert!(!s.is_dirty() && !s.can_undo(), "套默认风格不算修改");

    ok(&mut s, "theme.defaultForNew", json!({"enabled": false}));
    ok(&mut s, "file.new", json!({}));
    assert_eq!(sheet_field(&s, 0, "theme"), None);
}

#[test]
fn new_maps_can_repeat_the_last_look() {
    let mut s = Session::blank_seeded(2);
    ok(&mut s, "pref.lastTheme", json!({"enabled": true}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(sheet_field(&s, 0, "theme"), None, "还没用过别的风格");
    ok(&mut s, "theme.skeleton", json!({"skeleton": "logic-lines"}));
    ok(&mut s, "map.background", json!({"palette": "berry"}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(theme_of(&s, "/skeletonId"), Some(json!("logic-lines")));
    let paper = theme_of(&s, "/map/properties/svg:fill");
    assert_eq!(paper, Some(json!("#fdf4f8")));
}

#[test]
fn new_maps_use_the_default_cjk_font() {
    let mut s = Session::blank_seeded(3);
    ok(&mut s, "pref.cjkFont", json!({"font": "LXGW WenKai"}));
    let font = |s: &Session| layout(s).nodes[0].style.cjk_font.clone();
    assert_eq!(font(&s), None, "已经打开的导图不变");
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(font(&s).as_deref(), Some("LXGW WenKai"));
}

/// 设置写进文件后，下次启动的那张空白导图也要套上。
#[test]
fn the_map_shown_at_startup_wears_the_default_look() {
    let dir = TempDir::new("look");
    let prefs = PathBuf::from(dir.path("prefs.json"));
    let mut s = Session::blank_seeded(4);
    s.load_preferences(prefs.clone()).unwrap();
    let args = json!({"enabled": true, "colorTheme": "mist"});
    ok(&mut s, "theme.defaultForNew", args);
    let mut next = Session::blank_seeded(5);
    next.load_preferences(prefs).unwrap();
    let paper = theme_of(&next, "/map/properties/svg:fill");
    assert_eq!(paper, Some(json!("#f2f7f4")));
    assert!(!next.is_dirty());
}

#[test]
fn changing_colors_keeps_overwrites_or_asks_about_own_styles() {
    let mut s = Session::blank_seeded(6);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let red = mm_layout::Color::parse("#FF0000");
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic": a, "value": "#FF0000"}),
    );
    ok(
        &mut s,
        "style.shape",
        json!({"topic": a, "value": "ellipse"}),
    );

    let kept = ok(&mut s, "theme.colorTheme", json!({"id": "bay"}));
    assert_eq!(kept["ownStyles"]["action"], "kept");
    assert_eq!(fill(&s, 1), red, "默认保留自己改的颜色");

    ok(&mut s, "pref.themeChangeAction", json!({"action": "ask"}));
    let asked = ok(&mut s, "theme.colorTheme", json!({"id": "mist"}));
    assert_eq!(asked["ownStyles"]["asked"], true);
    assert_eq!(asked["ownStyles"]["topics"], 1);
    assert_eq!(fill(&s, 1), red, "问之前先不动");

    ok(
        &mut s,
        "pref.themeChangeAction",
        json!({"action": "overwrite"}),
    );
    ok(&mut s, "theme.colorTheme", json!({"id": "clay"}));
    assert_eq!(fill(&s, 1), mm_layout::Color::parse("#f6d9c8"));
    let own = field(&s, &a, "style").unwrap();
    let shape = json!({"shape-class": "org.xmind.topicShape.ellipse"});
    assert_eq!(own["properties"], shape, "换配色只清颜色");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(fill(&s, 1), red, "一步撤销");

    let args = json!({"id": "clay", "ownStyles": "keep"});
    ok(&mut s, "theme.colorTheme", args);
    assert_eq!(fill(&s, 1), red, "命令里写明的优先于设置");
    ok(&mut s, "theme.clearOwnStyles", json!({"scope": "all"}));
    assert_eq!(field(&s, &a, "style"), None);
}

#[test]
fn new_maps_carry_the_chosen_watermark() {
    let mut s = Session::blank();
    assert!(run(&mut s, "map.watermark", json!({"forNew": true})).is_err());
    ok(&mut s, "map.watermark", json!({"text": "内部资料"}));
    ok(&mut s, "map.watermark", json!({"forNew": true}));
    let mark = |s: &Session| s.doc().sheets()[0].extra.get("extensions").cloned();
    ok(&mut s, "file.new", json!({"discardChanges": true}));
    assert!(mark(&s).unwrap().to_string().contains("内部资料"));
    assert!(!s.is_dirty() && !s.can_undo(), "默认水印不算改动");
    ok(&mut s, "map.watermark", json!({"forNew": false}));
    ok(&mut s, "file.new", json!({"discardChanges": true}));
    assert!(!mark(&s).is_some_and(|m| m.to_string().contains("内部资料")));

    ok(
        &mut s,
        "map.watermark",
        json!({"kind": "image", "src": "xap:resources/a.png"}),
    );
    assert!(run(&mut s, "map.watermark", json!({"forNew": true})).is_err());
}
