//! 第二批补齐的界面入口（格式、结构、编号、任务、专区、文件、主页、标记面板）和
//! 与原版一致的默认快捷键。断言落在文档、撤销历史和界面状态上。
use super::*;
use egui::accesskit::Role;
use serde_json::{Value, json};

fn select_title(h: &mut Harness<'_, App>, title: &str) {
    let id = id_by_title(h, title);
    h.state_mut().select(Some(&id));
    h.run();
}

fn open_form(h: &mut Harness<'_, App>, action: Action) {
    h.state_mut().perform(action);
    // 表单窗口第一帧只量尺寸，第二帧才画出内容。
    h.run();
    h.run();
}

fn extension(h: &Harness<'_, App>, title: &str, provider: &str) -> Option<Value> {
    let doc = doc(h);
    let key = doc.find(&id_by_title(h, title)).unwrap();
    doc.topic(key)
        .unwrap()
        .extra
        .get("extensions")?
        .as_array()?
        .iter()
        .find(|e| e["provider"] == provider)
        .map(|e| e["content"].clone())
}

fn markers(h: &Harness<'_, App>, title: &str) -> Vec<String> {
    let doc = doc(h);
    let key = doc.find(&id_by_title(h, title)).unwrap();
    doc.topic(key)
        .unwrap()
        .extra
        .get("markers")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|m| m["markerId"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// 菜单上的快捷键与原版的默认键位一致（docs/inventory/01 §3），习惯不用改。
#[test]
fn default_shortcuts_follow_the_original_keymap() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    let menus = h.state().menus();
    let key_of = |command: &str| {
        menus
            .iter()
            .flat_map(|m| m.entries())
            .find(|e| e.action.command() == Some(command) && e.shortcut.is_some())
            .and_then(|e| e.shortcut)
            .map(|s| (s.modifiers, s.key))
    };
    let cmd = Modifiers::COMMAND;
    let alt_cmd = Modifiers::COMMAND | Modifiers::ALT;
    for (command, expected) in [
        ("rel.add", (cmd | Modifiers::SHIFT, Key::R)),
        ("boundary.add", (cmd | Modifiers::SHIFT, Key::B)),
        ("insert.label", (cmd | Modifiers::SHIFT, Key::L)),
        ("insert.localImage", (cmd | Modifiers::SHIFT, Key::I)),
        ("insert.webLink", (cmd, Key::K)),
        ("insert.todo", (alt_cmd, Key::T)),
        ("zone.fromSelection", (alt_cmd, Key::Z)),
        ("topic.floatingToolbar", (cmd | Modifiers::SHIFT, Key::N)),
        ("marker.priorityByNumber", (cmd, Key::Num1)),
        ("view.foldToLevel", (alt_cmd, Key::Num1)),
        (
            "style.preset",
            (Modifiers::ALT | Modifiers::SHIFT, Key::Num1),
        ),
        ("topic.moveToFirst", (alt_cmd, Key::ArrowUp)),
        ("topic.moveToLast", (alt_cmd, Key::ArrowDown)),
        ("app.closeAllWindows", (cmd | Modifiers::SHIFT, Key::W)),
    ] {
        let (mods, key) = key_of(command).unwrap_or_else(|| panic!("{command} 没有快捷键"));
        assert_eq!((mods, key), expected, "{command} 的快捷键和原版不同");
    }
}

#[test]
fn number_keys_set_priority_and_option_arrows_reorder() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    press_with(&mut h, Modifiers::COMMAND, Key::Num3);
    assert_eq!(markers(&h, "A"), ["priority-3"], "⌘3 标记优先级 3");
    press_with(&mut h, Modifiers::COMMAND, Key::Num1);
    assert_eq!(markers(&h, "A"), ["priority-1"], "同组标记互相替换");

    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    select_title(&mut h, "A");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::ArrowDown);
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"], "⌥⌘↓ 移到同级最后");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::ArrowUp);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"], "⌥⌘↑ 移到同级最前");
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"]);
}

#[test]
fn quick_style_keys_apply_and_undo() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "B");
    let snapshot = |h: &Harness<'_, App>| {
        let doc = doc(h);
        format!(
            "{:?}",
            doc.topic(doc.find(&id_by_title(h, "B")).unwrap()).unwrap()
        )
    };
    let before = snapshot(&h);
    press_with(&mut h, Modifiers::ALT | Modifiers::SHIFT, Key::Num3);
    assert_ne!(snapshot(&h), before, "⇧⌥3 套用「删去」快速样式");
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(snapshot(&h), before, "撤销后样式还原");
}

#[test]
fn tab_indents_in_the_outliner() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    select_title(&mut h, "B");
    press(&mut h, Key::Tab);
    assert_eq!(
        children_of(&h, "A"),
        ["A1", "B"],
        "Tab 把 B 缩进到上一个同级主题 A 下"
    );
    select_title(&mut h, "B");
    press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"], "⇧Tab 减少缩进");
}

#[test]
fn numbering_menu_sets_the_pattern() {
    let mut h = harness();
    build_small_tree(&mut h);
    // 编号设在普通子主题上（中心主题不能编号，引擎会拒绝）。
    select_title(&mut h, "A");
    h.state_mut().perform(Action::RunWith(
        "numbering.setPattern",
        r#"{"pattern":"alphabet-uppercase"}"#,
    ));
    h.run();
    assert_eq!(
        extension(&h, "A", "org.xmind.ui.numbering"),
        Some(json!({"pattern": "alphabet-uppercase"}))
    );
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(extension(&h, "A", "org.xmind.ui.numbering"), None);
}

#[test]
fn structure_form_offers_directions() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "中心主题");
    open_form(&mut h, Action::Run("structure.matrix"));
    h.get_by_label("按列").click();
    h.run();
    h.get_by_label("确定").click();
    h.run();
    let root = doc(&h).sheets()[0].root;
    assert_eq!(
        doc(&h).topic(root).unwrap().structure.as_deref(),
        Some("org.xmind.ui.spreadsheet.column")
    );
    assert!(h.state().form_command().is_none(), "成功后表单关闭");
}

#[test]
fn task_dates_are_entered_as_calendar_dates() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    h.state_mut().perform(Action::Run("insert.task"));
    h.run();
    open_form(&mut h, Action::Run("task.dates"));
    let input = h.get_by_role_and_label(Role::TextInput, "开始日期");
    input.click();
    h.run();
    type_text(&mut h, "2027-03-01");
    h.get_by_label("确定").click();
    h.run();
    let task = extension(&h, "A", "org.xmind.ui.task").unwrap();
    assert_eq!(task["start"], 1_803_859_200_000_u64, "按 UTC 零点换成毫秒");

    // 写错格式时不执行，原因留在表单上。
    open_form(&mut h, Action::Run("task.dates"));
    let input = h.get_by_role_and_label(Role::TextInput, "截止日期");
    input.click();
    h.run();
    type_text(&mut h, "下周");
    h.get_by_label("确定").click();
    h.run();
    h.run();
    assert_eq!(h.state().form_command(), Some("task.dates"));
    assert!(h.query_by_label_contains("2027-03-01 这样的格式").is_some());
}

#[test]
fn query_commands_show_their_result() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Run("file.properties"));
    h.run();
    h.run();
    assert!(
        h.query_by_label_contains("主题数：4").is_some(),
        "结果窗口列出主题数"
    );
    h.get_by_label("关闭结果").click();
    h.run();
    assert!(h.query_by_label_contains("主题数：").is_none());
}

#[test]
fn zone_entries_fill_in_the_only_zone() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::Z);
    let zones = |h: &Harness<'_, App>| {
        doc(h).sheets()[0]
            .extra
            .get("zones")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(zones(&h).len(), 1, "⌥⌘Z 用所选主题创建专区");
    h.state_mut().perform(Action::Run("zone.fold"));
    h.run();
    assert_eq!(zones(&h)[0]["folded"], true, "唯一的专区自动作为目标");
    h.state_mut().perform(Action::Run("zone.duplicate"));
    h.run();
    assert_eq!(zones(&h).len(), 2);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(zones(&h).len(), 1);
}

#[test]
fn home_page_creates_from_a_template_in_a_new_tab() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.run();
    h.get_by_label("模板·项目计划").click();
    h.run();
    h.run();
    assert_eq!(
        h.state().session().tabs().count(),
        2,
        "当前导图有修改，模板在新标签页里打开"
    );
    let root = doc(&h).sheets()[0].root;
    assert_eq!(
        doc(&h).topic(root).unwrap().structure.as_deref(),
        Some("org.xmind.ui.logic.right"),
        "项目计划模板是逻辑图"
    );
    assert!(h.query_by_label("本地主页").is_none(), "新建后离开主页");

    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.get_by_label("图库").click();
    h.run();
    h.run();
    assert!(h.query_by_label("图库·决策评估树").is_some());
}

#[test]
fn marker_panel_shows_icons_for_every_group() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    h.state_mut().perform(Action::MarkerPanel);
    h.run();
    for id in [
        "smiley-smile",
        "arrow-up",
        "symbol-idea",
        "week-mon",
        "half-star-red",
    ] {
        assert!(h.query_by_label(id).is_some(), "标记面板里有 {id}");
    }
    h.get_by_label("smiley-smile").click();
    h.run();
    assert_eq!(markers(&h, "A"), ["smiley-smile"]);
}

#[test]
fn custom_shortcuts_replace_the_default_key() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut()
        .run_for_agent(
            "pref.shortcuts",
            json!({"action": "set", "command": "insert.todo", "shortcut": "⇧⌘J"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    select_title(&mut h, "A");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::T);
    assert_eq!(
        extension(&h, "A", "org.xmind.ui.task"),
        None,
        "原来的 ⌥⌘T 不再生效"
    );
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::J);
    assert!(
        extension(&h, "A", "org.xmind.ui.task").is_some(),
        "自定义的 ⇧⌘J 插入待办"
    );
}

#[test]
fn close_other_tabs_keeps_the_current_one() {
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.run();
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert_eq!(h.state().session().tabs().count(), 3);
    h.state_mut().perform(Action::RunWith(
        "window.tabMenu",
        r#"{"action":"closeOthers"}"#,
    ));
    h.run();
    assert_eq!(h.state().session().tabs().count(), 1);
}

#[test]
fn close_file_asks_before_dropping_changes() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Run("file.closeFile"));
    h.run();
    assert!(
        h.query_by_label("有未保存的修改").is_some(),
        "先问要不要保存"
    );
    assert_eq!(titles(&h).len(), 4, "确认前文档不变");
}

#[test]
fn callouts_are_drawn_without_a_warning() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "B");
    h.state_mut().perform(Action::Run("topic.addCallout"));
    h.run();
    let layout = h.state().layout().unwrap();
    assert!(
        layout
            .nodes
            .iter()
            .any(|n| n.aux.as_deref() == Some("callout")),
        "标注在画布上有位置"
    );
    assert!(
        h.state().status().is_none_or(|s| !s.contains("暂不显示")),
        "不再提示画布不显示标注"
    );
}

/// 右键菜单按原版的分组：插入 ▸、标记 ▸ 放在最前，再有编号、快速样式、结构、排列。
#[test]
fn topic_context_menu_groups_like_the_original() {
    let mut h = harness();
    build_small_tree(&mut h);
    let titles = ["插入", "标记", "编号", "快速样式", "结构", "排列"];
    let counts = |h: &Harness<'_, App>| titles.map(|t| h.query_all_by_label(t).count());
    let before = counts(&h);
    let b = center_of(&h, "B");
    h.hover_at(b);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: b,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run();
    }
    let after = counts(&h);
    for (i, title) in titles.iter().enumerate() {
        assert_eq!(after[i], before[i] + 1, "右键菜单里有「{title}」二级菜单");
    }
}

#[test]
fn review_small_window_keeps_home_actions_reachable() {
    let mut h = harness();
    h.set_size(egui::vec2(480., 320.));
    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.run();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480., 320.));
    for label in ["新建导图", "打开文件…", "最近文件", "返回编辑"] {
        let r = h.get_by_label(label).rect();
        assert!(area.contains_rect(r), "{label} 在窗口外 {r:?}");
    }
}

#[test]
fn review_shortcut_updates_native_menu_source() {
    let mut h = harness();
    h.state_mut().use_native_menu(true);
    h.state_mut()
        .run_for_agent(
            "pref.shortcuts",
            json!({"action":"set","command":"insert.todo","shortcut":"⇧⌘J"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    let menus = h.state().menus();
    let s = menus
        .iter()
        .flat_map(|m| m.entries())
        .find(|e| e.action.command() == Some("insert.todo"))
        .unwrap()
        .shortcut
        .unwrap();
    assert_eq!(s.key, Key::J);
    assert_eq!(s.modifiers, Modifiers::SHIFT | Modifiers::COMMAND);
}

#[test]
fn review_template_centers_the_complete_map() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.run();
    h.get_by_label("模板·项目计划").click();
    h.run();
    h.run();
    let app = h.state();
    let b = app.layout_ref().unwrap().bounds;
    let mid = egui::vec2(b.x + b.w / 2., b.center_y()) * app.view().zoom + app.view().pan;
    assert!(mid.length() < 2., "导图中心偏移 {mid:?}");
}
