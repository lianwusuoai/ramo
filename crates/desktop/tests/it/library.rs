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
