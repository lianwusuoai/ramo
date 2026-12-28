//! 分步教程、笔记样式、引用别的导图、按标记分列的看板。
use super::*;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let args = serde_json::from_value(args).unwrap();
    let result = h.state_mut().run_for_agent(id, &args).unwrap();
    h.run();
    result
}

#[test]
fn the_tutorial_moves_on_when_each_step_is_really_done() {
    let mut h = harness();
    let root = root_id(&h);
    call(&mut h, "app.tutorial", json!({"enabled": true}));
    h.run();
    h.get_by_label("第 1 步，共 7 步");
    let a = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "甲"}),
    );
    h.run();
    h.get_by_label("第 2 步，共 7 步");
    call(
        &mut h,
        "topic.setTitle",
        json!({"topic": a["id"], "title": "我的"}),
    );
    h.run();
    h.get_by_label("第 3 步，共 7 步");
    shot(&mut h, "tutorial");
    // 改别的不算做到了这一步。
    call(
        &mut h,
        "topic.setTitle",
        json!({"topic": a["id"], "title": "再改"}),
    );
    h.run();
    h.get_by_label("第 3 步，共 7 步");
    for step in 4..=7 {
        h.get_by_label("跳过这一步").click();
        h.run();
        h.run();
        h.get_by_label(&format!("第 {step} 步，共 7 步"));
    }
    let dir = std::env::temp_dir().join(format!("ramo-tutorial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    call(&mut h, "file.saveAs", json!({"path": dir.join("a.xmind")}));
    h.run();
    h.get_by_label("完成").click();
    h.run();
    h.run();
    assert!(!h.state().session().view().tutorial);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_note_has_paper_and_line_styles() {
    let mut h = harness();
    let root = root_id(&h);
    call(
        &mut h,
        "insert.note",
        json!({"topic": root, "text": "开头\n正文"}),
    );
    call(
        &mut h,
        "note.background",
        json!({"topic": root, "value": "#FFF2CC"}),
    );
    call(
        &mut h,
        "topic.floatingToolbar",
        json!({"topic": root, "action": "note"}),
    );
    h.run();
    h.run();
    h.get_by_label("大标题").click();
    h.run();
    h.run();
    shot(&mut h, "note-style");
    h.get_by_label("保存笔记").click();
    h.run();
    let doc = h.state().session().doc();
    let topic = doc.topic(doc.sheets()[0].root).unwrap();
    let text = topic.extra["notes"]["plain"]["content"].as_str().unwrap();
    assert!(text.contains("# "), "{text}");
}

#[test]
fn a_locked_branch_and_the_marker_board_are_drawn() {
    let mut h = harness();
    let root = root_id(&h);
    let a = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "工资"}),
    );
    call(
        &mut h,
        "topic.addChild",
        json!({"parent": a["id"], "title": "九千"}),
    );
    let b = call(
        &mut h,
        "topic.addChild",
        json!({"parent": root, "title": "转化"}),
    );
    for title in ["访问：1000", "注册：400", "付款：120"] {
        call(
            &mut h,
            "topic.addChild",
            json!({"parent": b["id"], "title": title}),
        );
    }
    call(
        &mut h,
        "insert.diagram",
        json!({"topic": b["id"], "kind": "funnel"}),
    );
    call(
        &mut h,
        "insert.marker",
        json!({"topic": b["id"], "marker": "star-red"}),
    );
    call(
        &mut h,
        "topic.lock",
        json!({"topic": a["id"], "password": "1234"}),
    );
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(30));
        h.run();
    }
    assert!(h.query_by_label("九千").is_none());
    shot(&mut h, "locked");
    call(
        &mut h,
        "kanban.open",
        json!({"enabled": true, "by": "marker"}),
    );
    h.run();
    shot(&mut h, "marker-board");
}
