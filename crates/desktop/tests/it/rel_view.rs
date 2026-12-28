//! 只显示选中主题的联系线，标出到中心的路线，联系线两端写字的入口。
use super::*;
use egui::accesskit::Role;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let args = serde_json::from_value(args).unwrap();
    let result = h.state_mut().run_for_agent(id, &args).unwrap();
    h.run();
    result
}

fn child(h: &mut Harness<'_, App>, parent: &str, title: &str) -> String {
    let made = call(
        h,
        "topic.addChild",
        json!({"parent": parent, "title": title}),
    );
    made["id"].as_str().unwrap().to_string()
}

/// 画布上一条线的颜色有没有出现：给联系线设一种别处不用的颜色，数像素。
fn pixels(h: &mut Harness<'_, App>, rgb: [u8; 3]) -> usize {
    let image = h.render().unwrap();
    let close = |p: &image::Rgba<u8>| (0..3).all(|i| p.0[i].abs_diff(rgb[i]) < 30);
    image.pixels().filter(|p| close(p)).count()
}

/// 只截画布，不含工具栏上「AI Agent 执行了…」的提示。
fn canvas(h: &mut Harness<'_, App>) -> image::RgbaImage {
    let image = h.render().unwrap();
    let r = h.state().canvas_rect().shrink(2.0);
    let [x, y, w, d] = [r.left(), r.top(), r.width(), r.height()].map(|v| v as u32);
    image::imageops::crop_imm(&image, x, y, w, d).to_image()
}

#[test]
fn only_the_lines_of_the_selected_topic_are_drawn_and_clickable() {
    let mut h = harness();
    let root = root_id(&h);
    let (a, b) = (child(&mut h, &root, "甲"), child(&mut h, &root, "乙"));
    let c = child(&mut h, &root, "丙");
    let made = call(&mut h, "rel.add", json!({"topic": [a, b]}));
    let line = json!({"relationship": made["id"], "color": "#FF00FF", "pattern": "solid"});
    call(&mut h, "style.rel.line", line);
    let ink = [255, 0, 255];
    let drawn = |h: &mut Harness<'_, App>, show: &str, topic: &str| {
        call(h, "view.relationships", json!({"show": show}));
        h.state_mut().select(Some(topic));
        h.run();
        pixels(h, ink) > 30
    };
    for (show, on_a, on_b, on_c) in [
        ("all", true, true, true),
        ("selected", true, true, false),
        ("in", false, true, false),
        ("out", true, false, false),
    ] {
        assert_eq!(drawn(&mut h, show, &a), on_a, "{show} 起点");
        assert_eq!(drawn(&mut h, show, &b), on_b, "{show} 终点");
        assert_eq!(drawn(&mut h, show, &c), on_c, "{show} 无关的主题");
    }
    assert!(
        !h.state().session().doc().sheets()[0]
            .extra
            .contains_key("extensions")
    );
}

#[test]
fn the_way_to_the_center_is_marked_for_the_selected_topic_only() {
    let mut h = harness();
    let root = root_id(&h);
    let a = child(&mut h, &root, "甲");
    let deep = child(&mut h, &a, "甲一");
    child(&mut h, &root, "乙");
    h.state_mut().select(Some(&root));
    h.run();
    let plain = canvas(&mut h);
    call(&mut h, "view.highlightPath", json!({"enabled": true}));
    assert!(canvas(&mut h) == plain, "选中中心主题时没有路可标");
    h.state_mut().select(Some(&deep));
    h.run();
    let marked = canvas(&mut h);
    shot(&mut h, "path");
    call(&mut h, "view.highlightPath", json!({"enabled": false}));
    assert!(canvas(&mut h) != marked);
}

#[test]
fn end_texts_are_typed_in_a_form_that_shows_the_current_ones() {
    let mut h = harness();
    let root = root_id(&h);
    let (a, b) = (child(&mut h, &root, "甲"), child(&mut h, &root, "乙"));
    let made = call(&mut h, "rel.add", json!({"topic": [a, b]}));
    let args = json!({"relationship": made["id"], "startText": "一"});
    call(&mut h, "rel.endTexts", args);
    h.state_mut().perform(Action::SelectRelationships);
    h.run();
    h.state_mut().perform(Action::Run("rel.endTexts"));
    h.run();
    assert_eq!(h.state().form_command(), Some("rel.endTexts"));
    assert_eq!(h.get_by_label("起点文字").value().as_deref(), Some("一"));
    let field = h.get_by_label("终点文字");
    field.focus();
    field.type_text("多");
    h.run();
    h.get_by_label("确定").click();
    h.run();
    let rel = &h.state().session().doc().sheets()[0].extra["relationships"][0];
    assert_eq!(
        rel["extensions"][0]["content"],
        json!({"start": "一", "end": "多"})
    );
    shot(&mut h, "rel-ends");
}

/// 藏起来的联系不该让看得见的线拱起；全部显示时照常跳过去，导出一直按全部算。
#[test]
fn hidden_lines_do_not_bend_the_visible_ones() {
    let mut h = harness();
    // 浮动工具栏会盖住交叉点。
    call(&mut h, "pref.floatingToolbar", json!({"mode": "never"}));
    // 自由主题排成方阵，两条对角线在空白处交叉。
    let t: Vec<String> = [(120, 120), (120, 230), (300, 230), (300, 120)]
        .map(|(x, y)| {
            let made = call(
                &mut h,
                "topic.addFloating",
                json!({"x": x, "y": y, "title": "点"}),
            );
            made["id"].as_str().unwrap().to_string()
        })
        .to_vec();
    for (a, b, color) in [(0, 2, "#00B050"), (1, 3, "#FF00FF")] {
        let made = call(&mut h, "rel.add", json!({"topic": [t[a], t[b]]}));
        let id = &made["id"];
        let shape = "org.xmind.relationshipShape.straight";
        call(
            &mut h,
            "style.rel.shape",
            json!({"relationship": id, "value": shape}),
        );
        let line = json!({"relationship": id, "color": color, "pattern": "solid"});
        call(&mut h, "style.rel.line", line);
    }
    let ink = |h: &mut Harness<'_, App>, jumps: &str, show: &str| {
        call(h, "rel.jumps", json!({"style": jumps}));
        call(h, "view.relationships", json!({"show": show}));
        h.state_mut().select(Some(&t[1]));
        h.run();
        pixels(h, [255, 0, 255])
    };
    let whole = ink(&mut h, "none", "selected");
    assert!(ink(&mut h, "gap", "all") < whole, "全部显示时断开");
    assert_eq!(ink(&mut h, "gap", "selected"), whole, "另一条藏着，不断开");
    assert!(ink(&mut h, "gap", "all") < whole, "再全部显示又断开");
    let cut = |h: &Harness<'_, App>| h.state().layout().unwrap().relationships[1].pieces.len();
    ink(&mut h, "gap", "selected");
    assert_eq!(cut(&h), 2, "布局和导出仍按全部联系算");
}

/// 联系线从主题下面穿过，和导出一样；选中时提到上面来，好看清、好拖。
#[test]
fn lines_run_under_topics_like_in_the_export() {
    let mut h = harness();
    let root = root_id(&h);
    let t: Vec<String> = ["甲", "乙", "丙", "丁"]
        .map(|n| child(&mut h, &root, n))
        .to_vec();
    let made = call(&mut h, "rel.add", json!({"topic": [t[0], t[2]]}));
    let id = &made["id"];
    let shape = "org.xmind.relationshipShape.straight";
    call(
        &mut h,
        "style.rel.shape",
        json!({"relationship": id, "value": shape}),
    );
    let line = json!({"relationship": id, "color": "#FF00FF", "pattern": "solid", "width": "6"});
    call(&mut h, "style.rel.line", line);
    let center = |h: &mut Harness<'_, App>| {
        let image = h.render().unwrap();
        let box_ = h.state().topic_screen_rect(&root).unwrap().shrink(3.0);
        let mut seen = 0;
        for y in box_.top() as u32..box_.bottom() as u32 {
            for x in box_.left() as u32..box_.right() as u32 {
                let p = image.get_pixel(x, y).0;
                seen += usize::from(p[0] > 200 && p[1] < 60 && p[2] > 200);
            }
        }
        seen
    };
    h.state_mut().select(None);
    h.run();
    assert!(pixels(&mut h, [255, 0, 255]) > 100, "主题外面看得见");
    assert_eq!(center(&mut h), 0, "不压在中心主题上");
    h.state_mut().perform(Action::SelectRelationships);
    h.run();
    assert!(center(&mut h) > 100, "选中后提到上面");
}

/// 按文字和颜色挑联系线，几样都要符合；面板里点一下就行，「显示全部」一次还原。
#[test]
fn lines_are_picked_by_text_and_color_in_the_filter_panel() {
    let mut h = harness();
    let root = root_id(&h);
    let (a, b) = (child(&mut h, &root, "甲"), child(&mut h, &root, "乙"));
    let c = child(&mut h, &root, "丙");
    for (ends, title, color) in [
        ([&a, &b], "Blocks", "#FF00FF"),
        ([&b, &c], "参考", "#00C800"),
    ] {
        let made = call(&mut h, "rel.add", json!({"topic": ends}));
        let rel = &made["id"];
        call(
            &mut h,
            "rel.editTitle",
            json!({"relationship": rel, "title": title}),
        );
        let line = json!({"relationship": rel, "color": color, "pattern": "solid"});
        call(&mut h, "style.rel.line", line);
    }
    h.state_mut().select(Some(&c));
    call(&mut h, "view.navPanel.filter", json!({"enabled": true}));
    let canvas_ink = |h: &mut Harness<'_, App>| {
        let image = canvas(h);
        [[255, 0, 255], [0, 200, 0]].map(|rgb: [u8; 3]| {
            let close = |p: &image::Rgba<u8>| (0..3).all(|i| p.0[i].abs_diff(rgb[i]) < 30);
            image.pixels().filter(|p| close(p)).count() > 30
        })
    };
    assert_eq!(canvas_ink(&mut h), [true, true]);
    shot(&mut h, "filter-lines");
    h.get_by_label("Blocks").click();
    h.run();
    assert_eq!(canvas_ink(&mut h), [true, false]);
    // 文字和颜色都要符合。
    call(&mut h, "view.relationships", json!({"color": "#00C800"}));
    assert_eq!(canvas_ink(&mut h), [false, false]);
    call(&mut h, "view.relationships", json!({"text": ""}));
    assert_eq!(canvas_ink(&mut h), [false, true]);
    h.get_by_label("显示全部联系线").click();
    h.run();
    assert_eq!(canvas_ink(&mut h), [true, true]);
}

/// 选中联系线，从菜单写笔记；鼠标停在线上就看得到。清空后确定就是去掉。
#[test]
fn a_note_is_written_on_a_line_and_shown_on_hover() {
    let mut h = harness();
    let root = root_id(&h);
    let (a, b) = (child(&mut h, &root, "甲"), child(&mut h, &root, "乙"));
    let made = call(&mut h, "rel.add", json!({"topic": [a, b]}));
    let write = |h: &mut Harness<'_, App>, text: &str| {
        h.state_mut().select(None);
        call(h, "select.relationships", json!({}));
        h.state_mut().perform(Action::Run("rel.note"));
        h.run();
        let field = h.get_all_by_role(Role::MultilineTextInput).last().unwrap();
        field.focus();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.key_press(Key::Delete);
        h.event(egui::Event::Text(text.into()));
        h.run();
        h.get_by_label("确定").click();
        h.run();
        call(h, "rel.note", json!({"relationship": made["id"]}))["text"].clone()
    };
    assert_eq!(write(&mut h, "先做甲"), "先做甲");
    let layout = h.state().layout().unwrap();
    let (_, (x, y)) = layout.relationships[0].note.clone().unwrap();
    let node = layout.nodes[0].rect;
    let screen = h.state().topic_screen_rect(&root).unwrap();
    let zoom = h.state().view().zoom;
    let at = screen.min + egui::vec2(x - node.x, y - node.y) * zoom;
    h.hover_at(at);
    h.run_steps(60);
    shot(&mut h, "rel-note");
    assert!(
        h.query_all_by_label("先做甲").count() > 0,
        "停在线上看得到笔记"
    );
    assert_eq!(write(&mut h, ""), Value::Null);
}
