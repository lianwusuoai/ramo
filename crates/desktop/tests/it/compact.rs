//! 主页的「我的导图」，紧凑显示和标记放上方的画面。
use super::*;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let args = serde_json::from_value(args).unwrap();
    let result = h.state_mut().run_for_agent(id, &args).unwrap();
    h.run();
    result
}

#[test]
fn a_map_is_pinned_and_opened_from_the_home_page() {
    let dir = std::env::temp_dir().join(format!("ramo-home-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("常用.xmind");
    let mut h = harness();
    let root = root_id(&h);
    for i in 0..5 {
        call(
            &mut h,
            "topic.addChild",
            json!({"parent": root, "title": format!("分支 {i}")}),
        );
    }
    call(&mut h, "file.saveAs", json!({"path": path}));
    call(&mut h, "file.new", json!({}));
    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.get_by_label("我的导图").click();
    h.run();
    h.get_by_label("钉住 常用").click();
    h.run();
    h.run();
    assert_eq!(
        call(&mut h, "home.maps", json!({}))["maps"][0]["pinned"],
        true
    );
    // 缩略图在后台画，等它出来：卡片里要有中心主题的深蓝色。
    let start = std::time::Instant::now();
    let drawn = |h: &mut Harness<'_, App>| {
        let image = h.render().unwrap();
        let ink = |p: &&image::Rgba<u8>| p.0[0] < 40 && p.0[1] < 55 && (60..90).contains(&p.0[2]);
        image.pixels().filter(ink).count() > 50
    };
    while !drawn(&mut h) {
        assert!(start.elapsed().as_secs() < 20, "缩略图一直没出来");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.run();
    }
    shot(&mut h, "home-maps");
    h.get_by_label("我的导图·常用").click();
    h.run();
    h.run();
    let shown = h.state().session().path().map(std::path::Path::to_path_buf);
    assert_eq!(shown.as_deref(), Some(path.as_path()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn compact_choices_are_in_the_menus_and_draw() {
    let mut h = harness();
    let root = root_id(&h);
    let mut add = |title: &str, parent: &str| {
        let made = call(
            &mut h,
            "topic.addChild",
            json!({"parent": parent, "title": title}),
        );
        made["id"].as_str().unwrap().to_string()
    };
    let long = add(&"很长很长的标题要折成好几行才放得下".repeat(6), &root);
    let dot = add("看不见的标题", &root);
    let under = add("小点的下级", &dot);
    let top = add("标记在上", &root);
    for i in 0..3 {
        add(&format!("对齐 {i}"), &top);
    }
    call(
        &mut h,
        "insert.marker",
        json!({"topic": top, "marker": "star-red"}),
    );
    call(
        &mut h,
        "insert.marker",
        json!({"topic": top, "marker": "priority-1"}),
    );
    let choose = |h: &mut Harness<'_, App>, topic: &str, id: &'static str, preset: &'static str| {
        h.state_mut().select(Some(topic));
        h.run();
        h.state_mut().perform(Action::RunWith(id, preset));
        h.run();
    };
    choose(&mut h, &long, "topic.clamp", r#"{"lines":3}"#);
    choose(&mut h, &dot, "topic.dot", "{}");
    choose(&mut h, &top, "topic.markerPlace", r#"{"at":"above"}"#);
    choose(&mut h, &top, "topic.childAlign", r#"{"at":"first"}"#);
    choose(&mut h, &under, "map.markerPlace", r#"{"at":"above"}"#);
    shot(&mut h, "compact");
    let layout = h.state().layout().unwrap();
    let node = |id: &str| {
        let key = doc(&h).find(id).unwrap();
        layout.nodes.iter().find(|n| n.topic == key).unwrap()
    };
    assert_eq!(
        node(&long).wrapped_title.as_ref().unwrap().lines().count(),
        3
    );
    assert!(node(&dot).rect.w < 20.0 && node(&under).rect.w > 20.0);
    assert!(node(&top).markers.iter().all(|m| m.y < node(&top).text.y));
}

#[test]
fn toolbar_and_context_menu_follow_the_choices() {
    let mut h = harness();
    h.state_mut().perform(Action::MyMenus);
    h.run();
    let search = h.get_by_role(egui::accesskit::Role::TextInput);
    search.focus();
    h.run();
    type_text(&mut h, "方格背景");
    h.get_by_label("方格背景 · 工具栏").click();
    h.run();
    shot(&mut h, "my-menus");
    h.get_by_label("关闭").click();
    h.run();
    assert!(h.query_by_label("工具栏·概要").is_some());
    call(
        &mut h,
        "pref.menus",
        json!({"place": "toolbar", "item": "topic.addSummary", "change": "hide"}),
    );
    assert!(h.query_by_label("工具栏·概要").is_none());
    shot(&mut h, "my-toolbar");
    let before = h.state().session().doc().revision();
    h.get_by_label("方格背景").click();
    h.run();
    assert!(h.state().session().doc().revision() > before);
}

#[test]
fn a_click_on_the_canvas_fills_in_the_formula() {
    let mut h = harness();
    let root = root_id(&h);
    let price = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "单价：12"}),
    );
    let price = price["id"].as_str().unwrap().to_owned();
    call(
        &mut h,
        "fields.set",
        json!({"topic": price, "name": "税", "value": 3}),
    );
    let total = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "合计"}),
    );
    let total = total["id"].as_str().unwrap().to_owned();
    let at = center_of(&h, "合计");
    click_at(&mut h, at);
    h.state_mut().perform(Action::Formula);
    h.run();
    let at = center_of(&h, "单价：12");
    click_at(&mut h, at);
    shot(&mut h, "formula-pick");
    h.get_by_label("@税").click();
    h.run();
    h.get_by_label("算出来").click();
    h.run();
    let formulas = call(&mut h, "formula.list", json!({}))["formulas"].clone();
    assert_eq!(formulas[0]["expr"], "[单价]@税");
    assert_eq!(formulas[0]["value"], 3.0);
    assert_eq!(
        h.state().selected(),
        Some(total.as_str()),
        "选中的还是原来那个"
    );
}

#[test]
fn property_names_are_managed_in_a_window() {
    let mut h = harness();
    let root = root_id(&h);
    call(
        &mut h,
        "fields.set",
        json!({"topic": root, "name": "状态", "value": "进行中"}),
    );
    h.state_mut().perform(Action::FieldNames);
    h.run();
    let row = h.get_by_label_contains("状态   ");
    row.click();
    h.run();
    h.get_by_label("用现有的值").click();
    h.run();
    h.get_by_label("保存可选值").click();
    h.run();
    shot(&mut h, "field-names");
    let names = call(&mut h, "fields.names", json!({}))["names"].clone();
    assert_eq!(names[0]["options"], json!(["进行中"]));
}

#[test]
fn a_command_link_opens_the_feature() {
    let mut h = harness();
    let root = root_id(&h);
    call(
        &mut h,
        "insert.commandLink",
        json!({"topic": root, "command": "view.outliner"}),
    );
    let at = center_of(&h, "中心主题");
    click_at(&mut h, at);
    h.state_mut().perform(Action::OpenLink);
    h.run();
    assert!(h.state().session().view().outliner);
}

#[test]
fn a_label_is_dragged_from_its_window_onto_a_topic() {
    let mut h = harness();
    let root = root_id(&h);
    let made = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "放这里"}),
    );
    let target = made["id"].as_str().unwrap().to_owned();
    call(
        &mut h,
        "insert.label",
        json!({"topic": root, "label": "重要"}),
    );
    h.state_mut().perform(Action::LabelBook);
    h.run();
    let from = h.get_by_label("重要 · 1   ").rect().center();
    let to = center_of(&h, "放这里");
    let press = |h: &mut Harness<'_, App>, pos, pressed| {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
    };
    h.hover_at(from);
    h.run();
    press(&mut h, from, true);
    for at in [from + egui::vec2(20.0, 0.0), to, to] {
        h.hover_at(at);
        h.run();
    }
    shot(&mut h, "label-drag");
    press(&mut h, to, false);
    let doc = h.state().session().doc();
    let topic = doc.topic(doc.find(&target).unwrap()).unwrap();
    assert_eq!(topic.extra["labels"], json!(["重要"]));
}
