//! 外框、关系线、概要和中心连线：样式来自画布主题，几何按 docs/format/05、06。

use mm_layout::{Color, EstimateMeasurer, LinePattern, Metrics, SheetLayout, layout_sheet};
use serde_json::json;

fn doc_of(root: serde_json::Value, extra: serde_json::Value) -> mm_model::Document {
    let mut sheet = extra;
    sheet["id"] = "s".into();
    sheet["rootTopic"] = root;
    crate::from_content(&json!([sheet]).to_string())
        .doc()
        .clone()
}

fn layout_of(root: serde_json::Value, extra: serde_json::Value) -> SheetLayout {
    let doc = doc_of(root, extra);
    layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap()
}

fn theme() -> serde_json::Value {
    json!({"theme": {
        "map": {"properties": {"svg:fill": "#043742"}},
        "centralTopic": {"properties": {"svg:fill": "none"}},
        "boundary": {"properties": {
            "line-color": "#007C74", "svg:fill": "#007C74", "line-width": "3pt", "line-pattern": "dot"
        }},
        "relationship": {"properties": {
            "line-color": "#112233", "line-pattern": "solid",
            "arrow-begin-class": "org.xmind.arrowShape.dot"
        }},
    }})
}

fn kids(n: usize) -> serde_json::Value {
    (0..n)
        .map(|i| json!({"id": format!("k{i}"), "title": format!("子{i}")}))
        .collect()
}

#[test]
fn boundaries_take_their_look_from_the_theme_even_under_floating_topics() {
    let l = layout_of(
        json!({"id": "r", "title": "中心", "children": {"detached": [{
            "id": "f", "title": "自由", "position": {"x": 0, "y": 200},
            "structureClass": "org.xmind.ui.logic.right",
            "boundaries": [{"id": "b", "title": "一组", "range": "(0,1)"}],
            "children": {"attached": kids(3)},
        }]}}),
        theme(),
    );
    let b = &l.boundaries[0];
    assert_eq!(b.stroke, Color::rgb(0, 0x7c, 0x74));
    assert_eq!((b.width, b.pattern), (3.0, LinePattern::Dot));
    assert_eq!(b.fill, Some((Color::rgb(0, 0x7c, 0x74), 0.2)));
    assert_eq!(b.title.as_ref().unwrap().color, Color::WHITE);
    // 框和标题都不压到没被框住的兄弟和父主题。
    for n in &l.nodes {
        let covered = b.body.x < n.rect.x && n.rect.bottom() < b.body.bottom();
        assert!(covered || !b.bounds().intersects(&n.rect), "{:?}", n.rect);
    }
}

#[test]
fn siblings_make_room_for_a_boundary() {
    let gap = |boundaries: serde_json::Value| {
        let l = layout_of(
            json!({"id": "r", "title": "中心", "structureClass": "org.xmind.ui.logic.right",
                "boundaries": boundaries, "children": {"attached": kids(3)}}),
            theme(),
        );
        l.nodes[2].rect.y - l.nodes[1].rect.bottom()
    };
    // 第二个主题被框住：上方多出 9 + 线宽。
    let framed = gap(json!([{"id": "b", "range": "(1,1)"}]));
    assert!((framed - gap(json!([])) - 12.0).abs() < 0.01);
}

#[test]
fn relationships_follow_the_theme_and_can_end_on_a_boundary() {
    let mut extra = theme();
    extra["relationships"] = json!([{"id": "x", "end1Id": "k2", "end2Id": "b"}]);
    let l = layout_of(
        json!({"id": "r", "title": "中心", "boundaries": [{"id": "b", "range": "(0,0)"}],
            "children": {"attached": kids(3)}}),
        extra,
    );
    let r = &l.relationships[0];
    assert_eq!(r.stroke, Color::rgb(0x11, 0x22, 0x33));
    assert_eq!(r.pattern, LinePattern::Solid);
    assert_eq!(r.arrows.len(), 2, "起点圆点、终点默认三角");
}

#[test]
fn lines_leave_a_hollow_centre_from_its_border() {
    let l = layout_of(
        json!({"id": "r", "title": "一个很宽的中心主题", "children": {"attached": kids(6)}}),
        theme(),
    );
    let root = l.nodes[0].rect;
    let starts: Vec<(f32, f32)> = l.links.iter().map(|k| k.shape.flatten()[0][0]).collect();
    for (x, y) in &starts {
        let inside = *x > root.x + 0.1
            && *x < root.right() - 0.1
            && *y > root.y + 0.1
            && *y < root.bottom() - 0.1;
        assert!(!inside, "线头露在标题上 {x} {y}");
    }
    // 远处的分支从上下边出线，不全挤在左右两侧的中点。
    assert!(
        starts
            .iter()
            .any(|(x, _)| *x > root.x + 1.0 && *x < root.right() - 1.0)
    );
}

#[test]
fn an_underlined_child_sits_on_the_level_of_its_connector() {
    let l = layout_of(
        json!({"id": "r", "title": "中心", "structureClass": "org.xmind.ui.logic.right",
            "children": {"attached": [{"id": "m", "title": "分支",
                "children": {"attached": [{"id": "s", "title": "只有一个子主题"}]}}]}}),
        theme(),
    );
    let (main, sub) = (&l.nodes[1], &l.nodes[2]);
    assert!(
        (main.rect.center_y() - sub.rect.bottom()).abs() < 0.01,
        "连线应该是直的"
    );
}

#[test]
fn special_shapes_dashes_and_sketches_reach_the_export() {
    let look = |shape: &str, extra: serde_json::Value| {
        let mut p = json!({"shape-class": format!("org.xmind.topicShape.{shape}"),
            "svg:fill": "#FFEEAA", "border-line-color": "#112233", "border-line-width": "2pt"});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        json!({"properties": p})
    };
    let l = layout_of(
        json!({"id": "r", "title": "中心", "children": {"attached": [
            {"id": "a", "title": "云", "style": look("simpleCloud", json!({}))},
            {"id": "b", "title": "虚线框", "style": look("roundedRect", json!({"border-line-pattern": "dash"}))},
            {"id": "c", "title": "斜线", "style": look("roundedRect", json!({"fill-pattern": "hachure"}))},
            {"id": "d", "title": "手绘", "style": look("rect", json!({"border-line-pattern": "handdrawn-solid"}))},
            {"id": "e", "title": "普通", "style": look("roundedRect", json!({}))},
        ]}}),
        theme(),
    );
    let figure = |i: usize| mm_layout::figure(&l.nodes[i].style, l.nodes[i].rect);
    assert!(figure(1).unwrap().faces[0].len() > 20);
    assert!(figure(2).is_some());
    assert!(!figure(3).unwrap().hatch.is_empty());
    let sketch = figure(4).unwrap();
    assert!(!sketch.stroke_faces && sketch.lines.len() == 2);
    assert!(figure(5).is_none(), "普通矩形走快速画法");
    assert_eq!(l.nodes[2].style.border_pattern, LinePattern::Dash);
}

#[test]
fn a_web_card_shows_the_preview_picture_kept_in_the_file() {
    let picture = |url: &str| {
        let mut doc = doc_of(
            json!({"id": "r", "title": "网页", "extensions": [
                {"provider": "org.xmind.ui.linkPreview", "content":
                    {"mode": "preview", "imageUrl": url, "embedMediaKind": "video"}}]}),
            theme(),
        );
        doc.set_image_size("xap:resources/p.png".into(), (400.0, 100.0));
        layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default())
            .unwrap()
            .nodes[0]
            .image
            .clone()
    };
    let shown = picture("xap:resources/p.png").unwrap();
    assert!(shown.video);
    assert_eq!((shown.rect.w, shown.rect.h), (200.0, 50.0), "按原图比例");
    assert!(picture("https://example.com/a.png").is_none());
}
