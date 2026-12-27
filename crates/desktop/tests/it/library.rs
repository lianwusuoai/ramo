//! 跨导图搜索窗口和复习模式。

use super::*;
use crate::help::topic_count;
use serde_json::json;

fn args(v: serde_json::Value) -> mm_session::commands::Args {
    v.as_object().cloned().unwrap()
}

fn plain() -> Harness<'static, App> {
    harness_with(App::new(
        Session::blank_seeded(9),
        Box::new(FakeDialogs {
            open: None,
            save: None,
        }),
    ))
}

/// 搜索在后台线程里，等结果回来。
fn wait_for(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..500 {
        h.step();
        if h.query_by_label(label).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("没有等到 {label}");
}

#[test]
fn a_hit_in_another_file_opens_it_and_selects_the_topic_even_inside_a_folded_branch() {
    let dir = std::env::temp_dir().join(format!("mm-search-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut other = Session::blank_seeded(3);
    let root = other
        .doc()
        .topic(other.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    let mut add = |parent: &str, title: &str| {
        other
            .run(
                "topic.addChild",
                &args(json!({"parent": parent, "title": title})),
            )
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let branch = add(&root, "分支");
    let deep = add(&branch, "藏起来的结论");
    other
        .run(
            "topic.setFolded",
            &args(json!({"topic": branch, "folded": true})),
        )
        .unwrap();
    let path = dir.join("别的.xmind");
    other
        .run("file.saveAs", &args(json!({"path": path.to_str()})))
        .unwrap();

    let mut h = plain();
    h.state_mut()
        .run_for_agent(
            "home.searchContent",
            &args(json!({"query": "", "remember": dir.to_str()})),
        )
        .unwrap();
    let topics = topic_count(&h);
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::F,
    );
    h.run_steps(3);
    h.event(egui::Event::Text("结论".into()));
    wait_for(&mut h, "藏起来的结论");
    assert_eq!(topic_count(&h), topics, "打字只进搜索框");
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    assert_eq!(h.state().selected(), Some(deep.as_str()));
    let doc = doc(&h);
    assert!(!doc.topic(doc.find(&branch).unwrap()).unwrap().folded);
}

#[test]
fn review_covers_titles_until_space_and_keys_never_edit_the_map() {
    let mut h = plain();
    let root = root_id(&h);
    for title in ["光合作用", "呼吸作用"] {
        h.state_mut()
            .run_for_agent(
                "topic.addChild",
                &args(json!({"parent": root, "title": title})),
            )
            .unwrap();
    }
    h.run();
    let revision = doc(&h).revision();
    h.state_mut().perform(Action::StartReview);
    h.run();
    h.get_by_label("复习 1/2");
    assert!(
        h.query_by_label("记住了（回车）").is_none(),
        "没看答案不能打分"
    );
    h.key_press(egui::Key::Space);
    h.run();
    h.get_by_label("记住了（回车）");
    h.key_press(egui::Key::Enter);
    h.run();
    h.get_by_label("复习 2/2");
    h.key_press(egui::Key::Tab);
    h.key_press(egui::Key::Delete);
    h.run();
    h.key_press(egui::Key::Space);
    h.run();
    h.key_press(egui::Key::Backspace);
    h.run();
    h.get_by_label("复习完了：2 个里有 1 个没记住");
    h.get_by_label("重来没记住的").click();
    h.run();
    h.get_by_label("复习 1/1");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("结束复习").is_none());
    assert_eq!(doc(&h).revision(), revision, "复习不改导图");
}

/// 从一份导图挑另一份里的主题连上，点链接跳过去，再从那边找回来。
#[test]
fn a_topic_is_linked_to_another_map_followed_and_found_from_the_other_side() {
    let dir = std::env::temp_dir().join(format!("mm-desktop-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    let run = |h: &mut Harness<'static, App>, id: &str, args: serde_json::Value| {
        h.state_mut()
            .run_for_agent(id, args.as_object().unwrap())
            .unwrap()
    };
    let save = |h: &mut Harness<'static, App>, name: &str| {
        run(h, "file.saveAs", json!({"path": dir.join(name).to_str()}));
    };
    let root = root_id(&h);
    let hotel = run(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "海边酒店"}),
    );
    let hotel = hotel["id"].as_str().unwrap().to_owned();
    run(
        &mut h,
        "topic.setFolded",
        json!({"topic": root, "folded": true}),
    );
    save(&mut h, "预算.xmind");
    h.state_mut().perform(Action::New);
    h.run_steps(4);
    let root = root_id(&h);
    let stay = run(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "住哪儿"}),
    );
    let stay = stay["id"].as_str().unwrap().to_owned();
    save(&mut h, "计划.xmind");

    h.state_mut().select(Some(&stay));
    h.state_mut().perform(Action::LinkMap);
    h.run_steps(4);
    type_text(&mut h, "海边");
    wait_for(&mut h, "海边酒店");
    shot(&mut h, "link-pick");
    press(&mut h, Key::Enter);
    h.run_steps(4);
    save(&mut h, "计划.xmind");

    h.state_mut().perform(Action::OpenLink);
    h.run_steps(6);
    assert!(
        titles(&h).contains(&"海边酒店".to_owned()),
        "没有切到那份导图"
    );
    assert_eq!(h.state().selected(), Some(hotel.as_str()));

    h.state_mut().perform(Action::Mentions);
    wait_for(&mut h, "住哪儿");
    // 结果出来后窗口变高、重新居中，等它停稳再点。
    h.run_steps(3);
    shot(&mut h, "mentions");
    let row = h.get_by_label("住哪儿").rect().center();
    click_at(&mut h, row);
    h.run_steps(6);
    assert_eq!(h.state().selected(), Some(stay.as_str()));
}

#[test]
fn link_check_locates_a_missing_link_without_saving() {
    let dir = std::env::temp_dir().join(format!("ramo-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("map.xmind");
    let mut other = Session::blank_seeded(33);
    other
        .run("file.saveAs", &args(json!({"path":path})))
        .unwrap();
    let mut h = plain();
    let root = root_id(&h);
    h.state_mut()
        .run_for_agent("insert.mapLink", &args(json!({"topic":root,"path":path})))
        .unwrap();
    std::fs::rename(&path, dir.join("moved.xmind")).unwrap();
    h.state_mut().perform(Action::CheckMapLinks);
    wait_for(&mut h, "文件找不到");
    h.get_by_label("定位").click();
    h.run();
    assert_eq!(h.state().selected(), Some(root.as_str()));
    assert!(h.state().session().is_dirty());
}

#[test]
fn copied_topic_address_can_be_linked_in_both_directions_without_saving_other_tabs() {
    let dir = std::env::temp_dir().join(format!("mm-double-links-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = plain();
    let run = |h: &mut Harness<'static, App>, id: &str, v: serde_json::Value| {
        h.state_mut()
            .run_for_agent(id, v.as_object().unwrap())
            .unwrap()
    };
    let original = root_id(&h);
    let a = dir.join("甲.xmind");
    let b = dir.join("乙.xmind");
    run(&mut h, "file.saveAs", json!({"path":a}));
    let address = run(&mut h, "topic.address", json!({"topic":original}))["address"].clone();
    h.state_mut().perform(Action::NewTab);
    h.run_steps(4);
    let start = root_id(&h);
    run(&mut h, "file.saveAs", json!({"path":b}));
    run(
        &mut h,
        "insert.topicAddress",
        json!({"topic":start,"address":address}),
    );
    h.state_mut().select(Some(&start));
    h.state_mut().perform(Action::AddMapBacklink);
    h.run_steps(6);
    assert_eq!(h.state().session().path(), Some(a.as_path()));
    assert_eq!(h.state().selected(), Some(original.as_str()));
    let disk = Session::open(&a).unwrap();
    assert!(
        !disk
            .doc()
            .topic(disk.doc().find(&original).unwrap())
            .unwrap()
            .extra
            .contains_key("href")
    );
    assert!(h.state().session().is_dirty());
    h.state_mut().perform(Action::OpenLink);
    h.run_steps(4);
    assert_eq!(h.state().session().path(), Some(b.as_path()));
    assert_eq!(h.state().selected(), Some(start.as_str()));
    assert!(h.state().session().is_dirty());
    h.state_mut().perform(Action::OpenLink);
    h.run_steps(4);
    h.state_mut().perform(Action::Undo);
    h.run_steps(3);
    assert!(!h.state().session().is_dirty());
}
