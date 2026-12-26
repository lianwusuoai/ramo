//! 生长回放：播放条、按键、只看不改。

use super::*;
use serde_json::json;

fn playing(save: Option<PathBuf>) -> Harness<'static, App> {
    let mut session = Session::blank_seeded(9);
    let root = session.doc().topic(session.doc().sheets()[0].root).unwrap();
    let root = root.id.clone();
    for title in ["甲", "乙", "丙", "丁", "戊", "己"] {
        session
            .run(
                "topic.addChild",
                json!({"parent": root, "title": title}).as_object().unwrap(),
            )
            .unwrap();
    }
    let mut h = harness_with(App::new(
        session,
        Box::new(FakeDialogs { open: None, save }),
    ));
    h.state_mut().perform(Action::PlayGrowth);
    h.run_steps(3);
    h
}

fn shown(h: &Harness<'_, App>) -> usize {
    h.state().layout().unwrap().nodes.len()
}

#[test]
fn replay_grows_topic_by_topic_and_leaves_the_map_and_view_as_they_were() {
    let mut h = playing(None);
    let revision = doc(&h).revision();
    assert!(shown(&h) < 3, "一开始只有中心主题");
    h.run_steps(100);
    let middle = shown(&h);
    assert!(middle > 1 && middle < 7);
    shot(&mut h, "growth");

    // 暂停后停在原处，误按删除、回车不改导图。
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    let paused = shown(&h);
    h.key_press(egui::Key::Delete);
    h.key_press(egui::Key::Tab);
    h.run_steps(60);
    assert_eq!(shown(&h), paused);
    for _ in 0..10 {
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(1);
    }
    assert_eq!(shown(&h), 7);
    h.get_by_label("重播");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("退出回放").is_none());
    assert_eq!(shown(&h), 7);
    assert_eq!(doc(&h).revision(), revision);
}

#[test]
fn editing_during_replay_ends_it_and_shows_the_new_map() {
    let mut h = playing(None);
    let root = root_id(&h);
    h.state_mut()
        .run_for_agent(
            "topic.addChild",
            json!({"parent": root, "title": "新来的"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.run();
    assert!(h.query_by_label("退出回放").is_none());
    assert_eq!(shown(&h), 8);
}

#[test]
fn replay_can_be_exported_and_stopped_from_the_bar() {
    let path = std::env::temp_dir().join(format!("mm-growth-ui-{}.gif", std::process::id()));
    let mut h = playing(Some(path.clone()));
    h.get_by_label("导出动图…").click();
    h.run_steps(2);
    h.get_by_label("停止导出").click();
    for _ in 0..1500 {
        h.step();
        if h.query_by_label("导出动图…").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.get_by_label("导出动图…");
    assert!(!path.exists(), "停下的导出不留半个文件");
}
