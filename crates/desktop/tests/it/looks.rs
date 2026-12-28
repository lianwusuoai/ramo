//! 骨架、贴纸、插画面板，新建导图的偏好，换风格后的询问，风格编辑器。
use super::*;
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let args = serde_json::from_value(args).unwrap();
    let result = h.state_mut().run_for_agent(id, &args).unwrap();
    h.run();
    result
}

fn root_id(h: &Harness<'_, App>) -> String {
    let doc = h.state().session().doc();
    doc.topic(doc.sheets()[0].root).unwrap().id.clone()
}

#[test]
fn a_skeleton_is_applied_from_the_panel() {
    let mut h = harness();
    call(
        &mut h,
        "view.formatPanel.skeleton",
        json!({"enabled": true}),
    );
    h.get_by_label("逻辑图·方框").click();
    h.run();
    let doc = h.state().session().doc();
    let theme = &doc.sheets()[0].extra["theme"];
    assert_eq!(theme["skeletonId"], "logic-boxes");
    assert!(h.state().session().can_undo());
}

#[test]
fn stickers_and_illustrations_are_inserted_from_the_panel() {
    for (command, label) in [
        ("view.stickerPanel", "动物·cat00"),
        ("view.illustrationPanel", "商务·meeting00"),
    ] {
        let mut h = harness();
        call(&mut h, command, json!({"enabled": true}));
        assert!(h.query_by_label("请单选一个主题").is_some(), "{command}");
        let id = root_id(&h);
        h.state_mut().select(Some(&id));
        h.run();
        h.get_by_label(label).click();
        h.run();
        let doc = h.state().session().doc();
        let root = doc.topic(doc.sheets()[0].root).unwrap();
        assert!(root.extra.contains_key("image"), "{command}");
    }
}

/// 换界面语言后，素材名里的分类跟着翻译，不露出简体中文。
#[test]
fn art_names_follow_the_interface_language() {
    let mut h = harness();
    let id = root_id(&h);
    h.state_mut().select(Some(&id));
    for (language, sticker, picture) in [
        ("en", "Animals·cat00", "Business·meeting00"),
        ("zh-TW", "動物·cat00", "商務·meeting00"),
    ] {
        call(&mut h, "pref.language", json!({"language": language}));
        for (command, label) in [
            ("view.stickerPanel", sticker),
            ("view.illustrationPanel", picture),
        ] {
            call(&mut h, command, json!({"enabled": true}));
            assert!(h.query_by_label(label).is_some(), "{language} {command}");
        }
    }
}

/// 设置成「每次询问」时先保留，点「改成新风格」才清掉。
#[test]
fn changing_colors_asks_what_to_do_with_own_formatting() {
    let mut h = harness();
    let id = root_id(&h);
    let own = json!({"topic": id, "value": "#123456"});
    call(&mut h, "style.fillColor", own);
    call(&mut h, "pref.themeChangeAction", json!({"action": "ask"}));
    h.state_mut().perform(Action::Preferences);
    h.run();
    h.get_by_label("完成设置").click();
    h.run();
    call(
        &mut h,
        "view.formatPanel.colorTheme",
        json!({"enabled": true}),
    );
    h.get_by_label("海湾").click();
    h.run();
    h.get_by_label("有 1 个主题的样式是单独改过的。");
    h.get_by_label("改成新风格").click();
    h.run();
    let doc = h.state().session().doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap();
    assert!(!root.extra.contains_key("style"), "{:?}", root.extra);
    assert!(h.query_by_label("改成新风格").is_none());
}

/// 配色页按深浅分组，点一张卡片就换上整套颜色，再打开时停在当前配色那一组并标出来。
#[test]
fn the_color_page_groups_palettes_and_marks_the_current_one() {
    let mut h = harness();
    call(
        &mut h,
        "view.formatPanel.colorTheme",
        json!({"enabled": true}),
    );
    assert!(h.query_by_label("靛蓝·深底").is_none());
    shot(&mut h, "palettes-picked");
    h.get_by_label("深底").click();
    h.run();
    h.get_by_label("靛蓝·深底").scroll_to_me();
    h.run();
    h.get_by_label("靛蓝·深底").click();
    h.run();
    let palette = mm_session::commands::PALETTES
        .iter()
        .find(|p| p.id == "indigo-dark")
        .unwrap();
    let paper = h.state().layout().unwrap().background.to_hex();
    assert_eq!(paper.to_lowercase(), palette.paper);
    shot(&mut h, "palettes-dark");
    let on = |h: &Harness<'_, App>, name: &str| {
        let node = h.get_by_label(name);
        node.accesskit_node().is_selected() == Some(true)
            || node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(on(&h, "靛蓝·深底") && !on(&h, "石墨·深底"));
}

#[test]
fn preferences_choose_the_look_of_new_maps() {
    let mut h = harness();
    h.state_mut().perform(Action::Preferences);
    h.run();
    h.get_by_label("沿用上次的风格").click();
    h.run();
    let pref = |h: &Harness<'_, App>, key: &str| h.state().session().preference_value(key).cloned();
    assert_eq!(pref(&h, "lastTheme"), Some(json!(true)));
    h.get_by_label("指定风格").click();
    h.run();
    assert_eq!(pref(&h, "lastTheme"), Some(json!(false)));
    assert_eq!(pref(&h, "defaultThemeForNew").unwrap()["enabled"], true);
}

#[test]
fn the_style_editor_saves_a_style_and_puts_it_on() {
    let mut h = harness();
    h.state_mut().perform(Action::StyleEditor);
    h.run();
    h.get_by_label("中心主题").click();
    h.run();
    h.get_by_label("填充颜色 #2E8B57").click();
    h.run();
    h.get_by_label("存为我的风格并使用").click();
    h.run();
    let theme = &h.state().session().doc().sheets()[0].extra["theme"];
    assert_eq!(theme["title"], "我的风格");
    assert_eq!(theme["centralTopic"]["properties"]["svg:fill"], "#2E8B57");
    assert!(h.query_by_label("风格编辑器").is_none());
}

/// 命名样式从菜单存、从菜单套；再存时名字已经填好，改完直接确定就处处更新。
#[test]
fn a_named_style_is_saved_applied_and_updated_from_the_menu() {
    let mut h = harness();
    let root = root_id(&h);
    let made = call(&mut h, "topic.addChild", json!({"parent": root}));
    let child = made["id"].as_str().unwrap().to_string();
    call(
        &mut h,
        "style.fillColor",
        json!({"topic": root, "value": "#FF0000"}),
    );
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::Run("style.named.save"));
    h.run();
    let name = h.get_by_label("名称");
    name.focus();
    name.type_text("重点");
    h.run();
    h.get_by_label("确定").click();
    h.run();
    call(
        &mut h,
        "style.named.apply",
        json!({"topic": child, "name": "重点"}),
    );
    call(
        &mut h,
        "style.fillColor",
        json!({"topic": root, "value": "#0000FF"}),
    );
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::Run("style.named.save"));
    h.run();
    assert_eq!(h.get_by_label("名称").value().as_deref(), Some("重点"));
    h.get_by_label("确定").click();
    h.run();
    let doc = h.state().session().doc();
    let topic = doc.topic(doc.find(&child).unwrap()).unwrap();
    assert_eq!(topic.extra["style"]["properties"]["svg:fill"], "#0000FF");
}

#[test]
fn dragging_a_tree_table_line_resizes_the_column_and_double_click_resets_it() {
    let mut h = harness();
    let root = root_id(&h);
    let add = |h: &mut Harness<'_, App>, parent: &str, title: &str| {
        call(
            h,
            "topic.addChild",
            json!({"parent": parent, "title": title}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let a = add(&mut h, &root, "第一列的标题写长一些");
    add(&mut h, &a, "第二列也写长一些");
    call(
        &mut h,
        "structure.treeTable",
        json!({"variant": "topTitle"}),
    );
    h.run_steps(4);
    let rect = |h: &Harness<'_, App>| h.state().topic_screen_rect(&a).unwrap();
    let width = |h: &Harness<'_, App>| {
        let doc = doc(h);
        let topic = doc.topic(doc.find(&a).unwrap()).unwrap();
        topic.extra.get("customWidth").and_then(|v| v.as_u64())
    };
    let line = rect(&h).right_center();
    h.drag_at(line);
    h.step();
    h.hover_at(line + egui::vec2(30.0, 0.0));
    h.step();
    h.hover_at(line + egui::vec2(80.0, 0.0));
    h.step();
    shot(&mut h, "column-drag");
    h.drop_at(line + egui::vec2(80.0, 0.0));
    h.run_steps(3);
    let grown = width(&h).expect("拖完写进宽度") as f32;
    assert!((grown - rect(&h).width()).abs() < 2.0);
    let line = rect(&h).right_center();
    for _ in 0..2 {
        h.drag_at(line);
        h.step();
        h.drop_at(line);
        h.step();
    }
    h.run_steps(2);
    assert_eq!(width(&h), None, "双击格线回到自动宽度");
    assert!(!h.state().is_editing(), "双击格线不进入改字");
}
