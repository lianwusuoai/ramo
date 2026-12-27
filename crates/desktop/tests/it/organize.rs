//! 书签和后退、常用分支、查重、公式、拆图、对比、待办和月历的窗口。

use super::*;
use egui::accesskit::Role;
use serde_json::json;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-organize-ui-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn opened(session: Session, open: Option<PathBuf>, save: Option<PathBuf>) -> Harness<'static, App> {
    harness_with(App::new(session, Box::new(FakeDialogs { open, save })))
}

fn run(h: &mut Harness<'_, App>, id: &str, args: serde_json::Value) -> serde_json::Value {
    let out = h.state_mut().run_for_agent(id, args.as_object().unwrap());
    out.unwrap()
}

fn add(h: &mut Harness<'_, App>, parent: &str, title: &str) -> String {
    run(
        h,
        "topic.addChild",
        json!({"parent": parent, "title": title}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn open(h: &mut Harness<'_, App>, action: Action) {
    h.state_mut().perform(action);
    // 窗口第一帧还在量尺寸，稳定了再点。
    h.run_steps(5);
}

fn press_button(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(5);
}

#[test]
fn bookmarks_jump_and_back_returns_even_across_maps() {
    let dir = folder("bookmark");
    let mut h = harness();
    let root = root_id(&h);
    let a = add(&mut h, &root, "开头");
    let b = add(&mut h, &root, "结论");
    h.state_mut().select(Some(&b));
    h.state_mut()
        .perform(Action::RunWith("bookmark.set", r#"{"topic":"$selected"}"#));
    h.state_mut().select(Some(&a));
    open(&mut h, Action::Bookmarks);
    shot(&mut h, "bookmarks");
    press_button(&mut h, "给选中的主题加书签");
    press_button(&mut h, "结论");
    assert_eq!(h.state().selected(), Some(b.as_str()));
    h.state_mut().perform(Action::GoBack);
    assert_eq!(h.state().selected(), Some(a.as_str()));
    h.state_mut().perform(Action::GoForward);
    assert_eq!(h.state().selected(), Some(b.as_str()));
    press_button(&mut h, "开头 · 去掉");
    assert_eq!(h.state().session().bookmarks().len(), 1);

    // 从没保存过的导图跳到另一个文件，再退回来。
    let other = dir.join("另一份.xmind");
    Session::blank_seeded(5)
        .run("file.saveAs", json!({"path": other}).as_object().unwrap())
        .unwrap();
    run(&mut h, "insert.mapLink", json!({"topic": b, "path": other}));
    h.state_mut().select(Some(&b));
    h.state_mut().perform(Action::OpenLink);
    h.run_steps(5);
    assert_eq!(h.state().session().path(), Some(other.as_path()));
    h.state_mut().perform(Action::GoBack);
    h.run_steps(5);
    assert_eq!(h.state().session().path(), None);
    assert_eq!(h.state().selected(), Some(b.as_str()));
}

#[test]
fn a_branch_is_sorted_saved_reused_and_split_into_its_own_map() {
    let dir = folder("branch");
    let mut session = Session::blank_seeded(7);
    session.load_preferences(dir.join("prefs.json")).unwrap();
    let path = dir.join("拆出去.xmind");
    let mut h = opened(session, None, Some(path.clone()));
    let root = root_id(&h);
    let list = add(&mut h, &root, "清单");
    for title in ["第10步", "第2步", "第1步"] {
        add(&mut h, &list, title);
    }
    h.state_mut().select(Some(&list));
    let sort = h
        .state()
        .menus()
        .iter()
        .flat_map(|m| m.entries().cloned().collect::<Vec<_>>())
        .find(|e| e.label == "按名称")
        .unwrap();
    assert!(sort.enabled);
    h.state_mut().perform(sort.action);
    assert_eq!(children_of(&h, "清单"), ["第1步", "第2步", "第10步"]);

    open(&mut h, Action::Branches);
    press_button(&mut h, "把选中的这支存起来");
    h.state_mut().select(Some(&root));
    h.run_steps(5);
    shot(&mut h, "branches");
    press_button(&mut h, "清单 · 加进来");
    assert_eq!(children_of(&h, "中心主题"), ["清单", "清单"]);
    press_button(&mut h, "清单 · 删掉");
    assert!(h.query_by_label("清单 · 加进来").is_none());

    h.state_mut().select(Some(&list));
    open(&mut h, Action::SplitMap);
    assert!(path.exists());
    assert_eq!(h.state().session().doc().live_count(), 1 + 1 + 4);
    h.state_mut().perform(Action::OpenLink);
    h.run_steps(5);
    assert_eq!(h.state().session().path(), Some(path.as_path()));
}

#[test]
fn duplicates_merge_into_the_chosen_one_and_a_formula_shows_its_answer() {
    let mut h = harness();
    let root = root_id(&h);
    let first = add(&mut h, &root, "预算");
    let plan = add(&mut h, &root, "计划");
    let second = add(&mut h, &plan, "预算");
    add(&mut h, &first, "单价：30");
    add(&mut h, &second, "数量：4");
    open(&mut h, Action::Duplicates);
    shot(&mut h, "duplicates");
    h.get_by_role_and_label(Role::RadioButton, "在「计划」下面 · 1 个子主题")
        .click();
    h.run_steps(5);
    press_button(&mut h, "预算 · 并成一个");
    assert_eq!(children_of(&h, "中心主题"), ["计划"]);
    assert_eq!(children_of(&h, "预算"), ["数量：4", "单价：30"]);
    h.get_by_label("这张画布上没有标题一样的主题");

    h.state_mut().select(Some(&second));
    open(&mut h, Action::Formula);
    press_button(&mut h, "单价");
    press_button(&mut h, "*");
    press_button(&mut h, "数量");
    press_button(&mut h, "算出来");
    h.get_by_label("= 120");
    shot(&mut h, "formula");
    let list = run(&mut h, "formula.list", json!({}));
    assert_eq!(list["formulas"][0]["value"], 120.0);
    press_button(&mut h, "(");
    press_button(&mut h, "算出来");
    assert!(h.query_by_label("= 120").is_none());
    h.get_by_label_contains("算式写得不对");

    // 别的主题上的公式也列出来，点了就去改那一条。
    let plan = id_by_title(&h, "计划");
    h.state_mut().select(Some(&plan));
    open(&mut h, Action::Formula);
    press_button(&mut h, "预算  = 120");
    assert_eq!(h.state().selected(), Some(second.as_str()));
    h.get_by_role_and_label(Role::Button, "去掉公式");
}

#[test]
fn changes_from_the_other_map_are_ticked_and_taken() {
    let dir = folder("compare");
    let other = dir.join("同事改过的.xmind");
    let mut h = opened(Session::blank_seeded(7), Some(other.clone()), None);
    let root = root_id(&h);
    let a = add(&mut h, &root, "开场");
    let mine = add(&mut h, &root, "我刚加的");
    run(&mut h, "file.saveAs", json!({"path": other}));
    let mut theirs = Session::open(&other).unwrap();
    for (id, args) in [
        ("topic.setTitle", json!({"topic": a, "title": "开场白"})),
        ("topic.addChild", json!({"parent": a, "title": "问好"})),
        ("topic.delete", json!({"topic": mine})),
    ] {
        theirs.run(id, args.as_object().unwrap()).unwrap();
    }
    theirs.run("file.save", &Default::default()).unwrap();

    open(&mut h, Action::CompareMaps);
    shot(&mut h, "compare");
    for label in ["开场 → 开场白", "问好"] {
        h.get_by_role_and_label(Role::CheckBox, label).click();
        h.run_steps(3);
    }
    press_button(&mut h, "采用选中的 2 处");
    assert_eq!(children_of(&h, "中心主题"), ["开场白", "我刚加的"]);
    assert_eq!(children_of(&h, "开场白"), ["问好"]);
    press_button(&mut h, "全选");
    press_button(&mut h, "采用选中的 1 处");
    h.get_by_label("内容一样");
}

#[test]
fn tasks_of_every_map_are_ticked_off_and_dragged_on_the_calendar() {
    let dir = folder("todo");
    let day = |n: i64| mm_layout::dates::today() as i64 + n;
    let ms = |n: i64| day(n) * 86_400_000;
    let mut other = Session::blank_seeded(5);
    let doc = other.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap().id.clone();
    let mut call =
        |id: &str, args: serde_json::Value| other.run(id, args.as_object().unwrap()).unwrap();
    let far = call("topic.addChild", json!({"parent": root, "title": "交房租"}))["id"].clone();
    call("insert.task", json!({"topic": far, "due": ms(-1)}));
    let path = dir.join("家里.xmind");
    call("file.saveAs", json!({"path": path}));

    let mut h = harness();
    run(
        &mut h,
        "home.searchContent",
        json!({"query": "", "remember": dir}),
    );
    let root = root_id(&h);
    let write = add(&mut h, &root, "写周报");
    run(&mut h, "insert.task", json!({"topic": write, "due": ms(0)}));
    let loose = add(&mut h, &root, "买菜");
    run(&mut h, "insert.todo", json!({"topic": loose}));
    open(&mut h, Action::AllTodos);
    for _ in 0..500 {
        if h.query_by_label("过期了  1").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    h.run_steps(5);
    h.get_by_label("过期了  1");
    shot(&mut h, "todo-list");
    h.get_by_role_and_label(Role::CheckBox, "买菜").click();
    h.run_steps(5);
    assert!(h.query_by_role_and_label(Role::CheckBox, "买菜").is_none());

    // 把今天的任务拖到旁边一格。
    h.get_by_label("月历").click();
    h.run_steps(5);
    shot(&mut h, "todo-calendar");
    let from = h
        .get_all_by_label("写周报")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap()
        .left_center()
        + egui::vec2(8.0, 0.0);
    // 周日往左拖，别的往右拖，不出这一行。
    let by: i64 = if (day(0) + 3).rem_euclid(7) == 6 {
        -1
    } else {
        1
    };
    let to = from + egui::vec2(100.0 * by as f32, 0.0);
    pointer(&mut h, from, true);
    for i in 1..=5 {
        h.hover_at(from + (to - from) * (i as f32 / 5.0));
        h.step();
    }
    pointer(&mut h, to, false);
    h.run_steps(5);
    let due = h
        .state()
        .session()
        .tasks_here(false)
        .iter()
        .find(|t| t.title == "写周报")
        .unwrap()
        .due;
    assert_eq!(due, Some(day(by)));

    h.get_by_label("清单").click();
    h.run_steps(5);
    h.get_by_role_and_label(Role::Button, "交房租").click();
    h.run_steps(5);
    assert_eq!(h.state().session().path(), Some(path.as_path()));
    assert_eq!(h.state().selected(), far.as_str());
}
#[test]
fn preview_must_not_turn_rename_into_delete() {
    let dir = folder("preview");
    let other = dir.join("other.xmind");
    let mut h = opened(Session::blank_seeded(7), Some(other.clone()), None);
    let root = root_id(&h);
    let a = add(&mut h, &root, "开场");
    add(&mut h, &a, "要保留的备注");
    run(
        &mut h,
        "file.saveAs",
        json!({"path":dir.join("mine.xmind")}),
    );
    std::fs::copy(dir.join("mine.xmind"), &other).unwrap();
    let mut theirs = Session::open(&other).unwrap();
    theirs
        .run(
            "topic.setTitle",
            json!({"topic":a,"title":"开场白"}).as_object().unwrap(),
        )
        .unwrap();
    theirs.run("file.save", &Default::default()).unwrap();
    open(&mut h, Action::CompareMaps);
    h.get_by_role_and_label(Role::CheckBox, "开场 → 开场白")
        .click();
    h.run_steps(3);
    theirs
        .run("topic.delete", json!({"topic":a}).as_object().unwrap())
        .unwrap();
    theirs.run("file.save", &Default::default()).unwrap();
    press_button(&mut h, "采用选中的 1 处");
    assert_eq!(children_of(&h, "开场"), ["要保留的备注"]);
    assert!(titles(&h).iter().any(|s| s == "要保留的备注"));
}

#[test]
fn focus_branch_keeps_ancestors_and_restores_the_view() {
    let mut h = harness();
    let root = root_id(&h);
    let a = add(&mut h, &root, "分支");
    let b = add(&mut h, &a, "下层");
    let c = add(&mut h, &root, "相邻");
    h.run();
    h.state_mut().select(Some(&a));
    let before = h.state().view();
    h.state_mut().perform(Action::FocusBranch);
    h.run();
    h.get_by_label("退出聚焦");
    h.get_by_label("适应选中分支").click();
    h.run();
    assert_ne!(h.state().view(), before);
    h.state_mut().perform(Action::ZoomOut);
    h.run();
    let out = run(&mut h, "view.focusBranch", json!({"topic":b}));
    let keys = out["topics"].as_array().unwrap();
    assert!(keys.contains(&json!(a)) && keys.contains(&json!(root)) && !keys.contains(&json!(c)));
    h.state_mut().select(Some(&b));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().selected(), Some(a.as_str()));
    assert_eq!(h.state().view(), before);
    let revision = h.state().session().doc().revision();
    for _ in 0..20 {
        run(&mut h, "view.focusBranch", json!({"topic":a}));
        run(&mut h, "view.fitMap", json!({"topic":a}));
        run(&mut h, "view.focusBranch", json!({}));
        assert_eq!(h.state().view(), before);
        assert_eq!(h.state().selected(), Some(a.as_str()));
    }
    assert_eq!(h.state().session().doc().revision(), revision);
    h.state_mut().perform(Action::FocusBranch);
    h.run();
    run(&mut h, "topic.delete", json!({"topic":a}));
    h.run();
    assert!(h.query_by_label("退出聚焦").is_none());
}

#[test]
fn title_affixes_preview_cancel_apply_undo_and_copy_path() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "甲");
    add(&mut h, &r, "乙");
    h.run();
    h.state_mut().select(Some(&a));
    h.state_mut().perform(Action::CopyTopicPath);
    h.step();
    assert!(
        h.output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t.ends_with("中心主题 › 甲")))
    );
    run(&mut h, "select.siblings", json!({"topic":a}));
    assert_eq!(h.state().selection_count(), 2);
    open(&mut h, Action::TitleAffixes);
    type_text(&mut h, "[任务] ");
    h.get_by_label("甲 → [任务] 甲");
    assert_eq!(children_of(&h, "中心主题"), ["甲", "乙"]);
    press_button(&mut h, "取消");
    assert_eq!(children_of(&h, "中心主题"), ["甲", "乙"]);
    open(&mut h, Action::TitleAffixes);
    type_text(&mut h, "执行 ");
    h.get_by_label("乙 → 执行 乙");
    press_button(&mut h, "应用修改");
    assert_eq!(children_of(&h, "中心主题"), ["执行 甲", "执行 乙"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["甲", "乙"]);
}

#[test]
fn branch_collaboration_from_canvas_to_agent_and_back() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "研发");
    h.state_mut().select(Some(&a));
    h.run();
    assert_eq!(
        run(&mut h, "assist.selection", json!({}))["topics"],
        json!([a])
    );
    h.state_mut().perform(Action::Workspace("assist.context"));
    h.step();
    assert!(
        h.output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t.contains("研发")))
    );
    open(&mut h, Action::Workspace("assist.scope"));
    press_button(&mut h, "只允许修改选中分支");
    assert_eq!(h.state().session().agent_scope(), Some(a.as_str()));
    run(
        &mut h,
        "assist.propose",
        json!({"items":[{"kind":"add","topic":a,"title":"先测试"}]}),
    );
    open(&mut h, Action::Workspace("assist.pending"));
    press_button(&mut h, "全选");
    press_button(&mut h, "采用选中建议");
    assert_eq!(children_of(&h, "研发"), ["先测试"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(children_of(&h, "研发").is_empty());
}

#[test]
fn knowledge_link_picker_connects_both_ways_without_renaming() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "甲");
    let b = add(&mut h, &r, "乙");
    h.run();
    h.state_mut().select(Some(&a));
    type_text(&mut h, "[[");
    h.run_steps(4);
    h.get_by_label("双链搜索…");
    type_text(&mut h, "乙");
    press_button(&mut h, "乙");
    let doc = h.state().session().doc();
    for (id, target) in [(&a, &b), (&b, &a)] {
        assert_eq!(
            doc.topic(doc.find(id).unwrap()).unwrap().extra["href"],
            format!("xmind:#{target}")
        );
    }
    assert_eq!(children_of(&h, "中心主题"), ["甲", "乙"]);
    open(&mut h, Action::Workspace("knowledge.orphans"));
    h.get_by_label("没有匹配结果");
}

#[test]
fn project_workbench_to_repeat_report_and_read() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "复习");
    h.run();
    h.state_mut().select(Some(&a));
    open(&mut h, Action::Workspace("project.repeat"));
    press_button(&mut h, "每日");
    open(&mut h, Action::Workspace("project.today"));
    press_button(&mut h, "标记完成");
    assert_eq!(h.state().session().tasks_here(true).len(), 2);
    open(&mut h, Action::Workspace("project.week"));
    press_button(&mut h, "复制周报");
    h.state_mut().select(Some(&a));
    open(&mut h, Action::Workspace("project.views"));
    press_button(&mut h, "保存阅读位置");
    h.state_mut().select(Some(&r));
    press_button(&mut h, "复习");
    assert_eq!(h.state().selected(), Some(a.as_str()));
    open(&mut h, Action::Workspace("project.split"));
    h.get_by_label("打开对照导图…");
    press_button(&mut h, "关闭对照");
    open(&mut h, Action::Workspace("project.window"));
    h.get_by_label("适应分支");
}

#[test]
fn upgrade_copy_delta_requires_new_consent_after_note_toggle() {
    use egui_kittest::kittest::NodeT;
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "待分享");
    run(&mut h, "insert.note", json!({"topic":a,"text":"不外发"}));
    h.state_mut().select(Some(&a));
    h.run();
    open(&mut h, Action::Workspace("assist.selection"));
    press_button(&mut h, "复制 AI 上下文");
    assert!(
        !h.get_by_label("复制上次分支的变化")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(Role::CheckBox, "包含纯文本备注")
        .click();
    h.run_steps(4);
    assert!(
        h.get_by_label("复制上次分支的变化")
            .accesskit_node()
            .is_disabled()
    );
    press_button(&mut h, "复制 AI 上下文");
    assert!(
        !h.get_by_label("复制上次分支的变化")
            .accesskit_node()
            .is_disabled()
    );
    h.state_mut().select(Some(&r));
    h.run_steps(4);
    assert!(
        h.get_by_label("复制上次分支的变化")
            .accesskit_node()
            .is_disabled()
    );
    open(&mut h, Action::Workspace("assist.scope"));
    press_button(&mut h, "仅分享分支标题并审阅建议");
    assert!(
        h.state_mut()
            .run_for_agent("doc.outline", &Default::default())
            .is_err()
    );
}

#[test]
fn upgrade_synced_zoom_and_finder_alias() {
    let mut h = harness();
    let r = root_id(&h);
    add(&mut h, &r, "一号任务");
    h.state_mut().select(Some(&r));
    h.run();
    open(&mut h, Action::FindCommand);
    type_text(&mut h, "并排");
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    h.get_by_role_and_label(Role::CheckBox, "同步缩放").click();
    h.run_steps(4);
    let old = h.state().view().zoom;
    if old >= 4.0 {
        press_button(&mut h, "−");
    } else {
        press_button(&mut h, "+");
    }
    assert_ne!(old, h.state().view().zoom);
    press_button(&mut h, "关闭对照");
    open(&mut h, Action::FindCommand);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    h.get_by_label("关闭对照");
}
#[test]
fn upgrade_lookup_by_notes_label_and_return_link() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "报告");
    let b = add(&mut h, &r, "选题");
    run(&mut h, "insert.note", json!({"topic":a,"text":"明天整理"}));
    run(&mut h, "insert.label", json!({"topic":a,"label":"会议"}));
    run(&mut h, "insert.topicLink", json!({"topic":a,"target":b}));
    h.state_mut().select(Some(&b));
    open(&mut h, Action::Workspace("knowledge.index"));
    type_text(&mut h, "明天");
    h.get_by_label("会议 · 1").click();
    h.run_steps(3);
    h.get_by_label("仅显示指向选中主题的链接").click();
    h.run_steps(3);
    press_button(&mut h, "报告");
    assert_eq!(h.state().selected(), Some(a.as_str()));
}

#[test]
fn upgrade_pasted_answer_cites_selection() {
    let mut h = harness();
    let r = root_id(&h);
    let id = add(&mut h, &r, "项目排期");
    h.state_mut().select(Some(&r));
    h.run();
    open(&mut h, Action::Workspace("assist.question"));
    h.get_by_label("向已连接的助手提问").click();
    h.run_steps(3);
    type_text(&mut h, "何时交付");
    press_button(&mut h, "提交分支问题");
    h.state_mut().select(Some(&id));
    h.run_steps(3);
    h.get_by_label("或在此粘贴回答").click();
    h.run_steps(3);
    type_text(&mut h, "周五");
    press_button(&mut h, "引用当前选中主题并提交回答");
    let q = run(&mut h, "assist.question", json!({}));
    assert_eq!(q["answer"]["text"], "周五");
    assert_eq!(q["answer"]["sources"][0]["topic"], id);
}

#[test]
fn upgrade_question_and_source_jump() {
    let mut h = harness();
    let r = root_id(&h);
    let id = add(&mut h, &r, "交付计划");
    h.state_mut().select(Some(&r));
    h.run();
    open(&mut h, Action::Workspace("assist.question"));
    h.get_by_label("向已连接的助手提问").click();
    h.run_steps(3);
    type_text(&mut h, "项目进展");
    press_button(&mut h, "提交分支问题");
    let q = run(&mut h, "assist.question", json!({}));
    assert_eq!(q["instruction"], "项目进展");
    run(
        &mut h,
        "assist.answer",
        json!({"request":q["request"],"text":"待确认","sources":[id]}),
    );
    h.run_steps(4);
    press_button(&mut h, "交付计划");
    assert_eq!(h.state().selected(), Some(id.as_str()));
    press_button(&mut h, "清除问答");
    assert_eq!(run(&mut h, "assist.question", json!({})), json!({}));
}

#[test]
fn upgrade_preview_nested_children_selects_parent_only_as_needed() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "原主题");
    run(
        &mut h,
        "assist.propose",
        json!({"items":[{"kind":"add","topic":a,"title":"提案"},{"kind":"add","parentIndex":0,"title":"补充"},{"kind":"rename","topic":a,"title":"新名字"}]}),
    );
    open(&mut h, Action::Workspace("assist.pending"));
    h.get_by_role_and_label(Role::CheckBox, "2  提案 ＋ 补充")
        .click();
    h.run_steps(4);
    h.get_by_label("已选 2 项，涉及 1 个原主题");
    assert!(children_of(&h, "原主题").is_empty());
    press_button(&mut h, "采用选中建议");
    assert_eq!(children_of(&h, "原主题"), ["提案"]);
    assert_eq!(children_of(&h, "提案"), ["补充"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(children_of(&h, "原主题").is_empty());
}

fn wait_native(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..300 {
        h.step();
        if h.query_by_label(label).is_some() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("找不到 {label}");
}

#[test]
fn native_ai_edit_then_document_from_canvas() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "产品");
    h.state_mut().select(Some(&a));
    h.run();
    open(&mut h, Action::Workspace("assist.intent"));
    h.get_by_label("希望怎样调整这条分支？").click();
    h.run_steps(3);
    type_text(&mut h, "新增设计、开发");
    press_button(&mut h, "离线生成建议");
    assert!(children_of(&h, "产品").is_empty());
    press_button(&mut h, "全选");
    press_button(&mut h, "采用选中建议");
    assert_eq!(children_of(&h, "产品"), ["设计", "开发"]);
    h.state_mut().perform(Action::Undo);
    h.state_mut().select(Some(&a));
    open(&mut h, Action::Workspace("assist.document"));
    h.get_by_label("粘贴正文或 Markdown").click();
    h.run_steps(3);
    type_text(&mut h, "# 周会\n## 结论\n- 周五发布");
    press_button(&mut h, "离线生成建议");
    press_button(&mut h, "全选");
    press_button(&mut h, "采用选中建议");
    assert_eq!(children_of(&h, "结论"), ["周五发布"]);
    h.state_mut().perform(Action::Undo);
    assert!(children_of(&h, "产品").is_empty());
}

#[test]
fn native_ai_search_jump_and_link_recommendation() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "控制成本");
    let b = add(&mut h, &r, "经费上限");
    h.state_mut().select(Some(&r));
    h.run();
    open(&mut h, Action::Workspace("knowledge.semantic"));
    type_text(&mut h, "预算");
    press_button(&mut h, "查找相关主题");
    wait_native(&mut h, "控制成本");
    press_button(&mut h, "控制成本");
    assert_eq!(h.state().selected(), Some(a.as_str()));
    open(&mut h, Action::Workspace("knowledge.recommend"));
    wait_native(&mut h, "建立双链");
    press_button(&mut h, "建立双链");
    let doc = h.state().session().doc();
    for (id, target) in [(&a, &b), (&b, &a)] {
        assert_eq!(
            doc.topic(doc.find(id).unwrap()).unwrap().extra["href"],
            format!("xmind:#{target}")
        );
    }
    h.state_mut().perform(Action::Undo);
    let doc = h.state().session().doc();
    assert!(
        !doc.topic(doc.find(&a).unwrap())
            .unwrap()
            .extra
            .contains_key("href")
    );
}

#[test]
fn native_ai_complex_request_is_not_an_edit() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    h.run();
    open(&mut h, Action::Workspace("assist.intent"));
    h.get_by_label("希望怎样调整这条分支？").click();
    h.run_steps(3);
    type_text(&mut h, "把这个主题拆成三周的交付计划");
    press_button(&mut h, "交给助手整理");
    let q = run(&mut h, "assist.question", json!({}));
    assert_eq!(q["purpose"], "edit");
    run(
        &mut h,
        "assist.propose",
        json!({"request":q["request"],"items":[{"kind":"add","topic":r,"title":"第一周"}]}),
    );
    h.run_steps(5);
    h.get_by_label("采用选中建议");
    assert!(children_of(&h, "中心主题").is_empty());
    press_button(&mut h, "全选");
    press_button(&mut h, "采用选中建议");
    assert_eq!(children_of(&h, "中心主题"), ["第一周"]);
}

#[test]
fn week_start_reorders_the_calendar_and_days_left_appear_in_list() {
    let mut h = harness();
    let root = root_id(&h);
    let report = add(&mut h, &root, "发报告");
    let due = (mm_layout::dates::today() as i64 + 2) * 86_400_000;
    run(&mut h, "insert.task", json!({"topic":report,"due":due}));
    run(&mut h, "pref.weekStart", json!({"day":"sunday"}));
    open(&mut h, Action::TaskCalendar);
    assert!(h.get_by_label("周日").rect().left() < h.get_by_label("周一").rect().left());
    shot(&mut h, "tasks-sunday");
    h.get_by_label("清单").click();
    h.run_steps(5);
    h.get_by_label("剩余天数 2");
    shot(&mut h, "tasks-remaining");
}

#[test]
fn alt_enter_converts_trailing_tags_while_enter_preserves_them() {
    let mut h = harness();
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    press(&mut h, Key::Tab);
    type_text(&mut h, "会议 @小张 #准备");
    press(&mut h, Key::Enter);
    assert_eq!(children_of(&h, "中心主题"), ["会议 @小张 #准备"]);
    press(&mut h, Key::Enter);
    type_text(&mut h, "报告 @小张 #起草");
    h.run_steps(3);
    shot(&mut h, "tag-entry");
    press_with(&mut h, Modifiers::ALT, Key::Enter);
    assert_eq!(children_of(&h, "中心主题"), ["会议 @小张 #准备", "报告"]);
    let id = id_by_title(&h, "报告");
    let doc = h.state().session().doc();
    assert_eq!(
        doc.topic(doc.find(&id).unwrap()).unwrap().extra["labels"],
        json!(["起草"])
    );
}

#[test]
fn critical_items_navigate_to_the_critical_task() {
    let mut h = harness();
    let root = root_id(&h);
    let task = add(&mut h, &root, "设计评审");
    run(&mut h, "insert.task", json!({"topic":task}));
    run(
        &mut h,
        "task.duration",
        json!({"topic":task,"duration":172_800_000_u64}),
    );
    open(&mut h, Action::Workspace("project.criticalPath"));
    h.get_by_label("0.00 → 2.00");
    shot(&mut h, "critical-work");
    press_button(&mut h, "设计评审");
    assert_eq!(h.state().selected(), Some(task.as_str()));
}

#[test]
fn marker_rollup_includes_folded_branches_once_and_chinese_formula_titles_wrap() {
    let mut h = harness();
    let root = root_id(&h);
    let a = add(&mut h, &root, &"本轮预算与实际交付情况".repeat(10));
    let b = add(&mut h, &a, "乙");
    let c = add(&mut h, &a, "丙");
    for id in [&b, &c] {
        run(
            &mut h,
            "insert.marker",
            json!({"topic":id,"marker":"flag-red"}),
        );
    }
    run(&mut h, "formula.set", json!({"topic":a,"expr":"1+2"}));
    run(&mut h, "topic.setFolded", json!({"topic":a,"folded":true}));
    h.run_steps(4);
    let layout = h.state().layout().unwrap();
    assert!(layout.nodes[0].markers.is_empty());
    assert!(
        layout.nodes[1]
            .wrapped_title
            .as_ref()
            .is_some_and(|t| t.contains('\n'))
    );
    assert!(layout.nodes[1].task.is_some());
    h.state_mut().perform(Action::RollupMarkers);
    h.run_steps(4);
    let layout = h.state().layout().unwrap();
    for n in &layout.nodes[..2] {
        assert_eq!(n.markers.len(), 1);
        assert_eq!(n.markers[0].id, "flag-red");
    }
    shot(&mut h, "marker-rollup");
    h.state_mut().perform(Action::Undo);
    h.run_steps(3);
    assert!(h.state().layout().unwrap().nodes[0].markers.is_empty());
}

#[test]
fn home_view_buttons_and_agent_restore_the_same_view() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::ZoomIn);
    h.run();
    let center = h.state().canvas_rect().center();
    drag_canvas(
        &mut h,
        center + egui::vec2(-85., -145.),
        center + egui::vec2(5., -110.),
        Modifiers::NONE,
    );
    let home = h.state().view();
    assert_ne!(home.pan, egui::Vec2::ZERO);
    open(&mut h, Action::Bookmarks);
    press_button(&mut h, "设为主页视图");
    shot(&mut h, "home-view");
    assert_eq!(
        h.state().session().home_view(0),
        Some((home.pan.x, home.pan.y, home.zoom))
    );
    h.state_mut().perform(Action::ZoomOut);
    h.run();
    assert_ne!(h.state().view(), home);
    press_button(&mut h, "回到主页视图");
    assert_eq!(h.state().view(), home);

    h.state_mut().perform(Action::AddSheet);
    h.run();
    assert_eq!(h.state().sheet(), 1);
    run(&mut h, "bookmark.goHome", json!({"sheet":0}));
    h.run();
    assert_eq!(h.state().sheet(), 0);
    assert_eq!(h.state().view(), home);
    press_button(&mut h, "清除主页视图");
    assert!(h.state().session().home_view(0).is_none());
}

#[test]
fn a_past_reminder_appears_and_can_be_dismissed() {
    let mut h = harness();
    let root = root_id(&h);
    let id = add(&mut h, &root, "交报告");
    run(&mut h, "task.reminder", json!({"topic":id,"at":1000}));
    h.run_steps(4);
    h.get_by_label("已到提醒时间");
    shot(&mut h, "missed-reminder");
    press_button(&mut h, "移除");
    assert!(h.state().session().reminders().is_empty());
    h.run_steps(2);
    assert!(h.query_by_label("已到提醒时间").is_none());
}

#[test]
fn reminders_for_the_selected_topic_label_the_delay() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    h.state_mut().perform(Action::Reminders);
    h.run();
    assert!(h.query_all_by_label("延迟分钟数").count() >= 1);
}
#[test]
fn overview_chooses_projects_and_inserts_a_dashboard() {
    let mut h = harness();
    let dir = folder("overview");
    run(&mut h, "file.saveAs", json!({"path":dir.join("甲.xmind")}));
    run(&mut h, "file.newTab", json!({}));
    h.run_steps(4);
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    open(&mut h, Action::Overview);
    h.get_by_role_and_label(Role::CheckBox, "甲.xmind").click();
    h.run_steps(4);
    shot(&mut h, "overview");
    press_button(&mut h, "生成或更新");
    assert_eq!(children_of(&h, "中心主题"), ["甲"]);
    assert_eq!(
        children_of(&h, "甲"),
        ["进度 · 0/0", "逾期任务数 · 0", "下一步 · —"]
    );
    shot(&mut h, "overview-map");
}

#[test]
fn bookmark_bar_click_drag_and_undo() {
    let mut h = harness();
    let r = root_id(&h);
    let a = add(&mut h, &r, "前言");
    let b = add(&mut h, &r, "调查结果");
    for (id, name) in [(&a, "第一部分"), (&b, "第二部分")] {
        run(&mut h, "bookmark.set", json!({"topic":id,"name":name}));
    }
    open(&mut h, Action::Bookmarks);
    h.get_by_label("常驻书签栏").click();
    h.run_steps(5);
    shot(&mut h, "bar-before");
    press_button(&mut h, "第一部分");
    assert_eq!(h.state().selected(), Some(a.as_str()));
    let from = h
        .get_by_role_and_label(Role::Button, "第二部分")
        .rect()
        .center();
    let to = h
        .get_by_role_and_label(Role::Button, "第一部分")
        .rect()
        .center()
        - egui::vec2(10., 0.);
    drag_canvas(&mut h, from, to, Modifiers::NONE);
    h.run_steps(5);
    assert_eq!(h.state().session().bookmarks()[0]["topic"], b);
    assert!(
        h.get_by_role_and_label(Role::Button, "第一部分")
            .rect()
            .center()
            .x
            > from.x - 5.
    );
    shot(&mut h, "bookmarks-bar");
    run(&mut h, "edit.undo", json!({}));
    h.run_steps(5);
    assert_eq!(h.state().session().bookmarks()[0]["topic"], a);
    assert!(
        h.get_by_role_and_label(Role::Button, "第一部分")
            .rect()
            .center()
            .x
            < from.x - 5.
    );
    run(&mut h, "bookmark.bar", json!({"enabled":false}));
    h.run_steps(5);
    assert!(
        h.query_by_role_and_label(Role::Button, "第一部分")
            .is_none()
    );
}
