//! `edit.batch` 与 `doc.preview`：给脚本和 Agent 的整组事务与画面预览。

use super::*;

fn root(session: &mut Session) -> String {
    let outline = ok(session, "doc.outline", json!({}));
    outline[0]["id"].as_str().unwrap().to_string()
}

fn topic_count(session: &mut Session) -> usize {
    ok(session, "doc.outline", json!({}))
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn batch_refs_earlier_results_and_undoes_as_one_step() {
    let mut s = Session::blank();
    let parent = root(&mut s);
    let out = ok(
        &mut s,
        "edit.batch",
        json!({ "commands": [
            { "id": "topic.addChild", "args": { "parent": parent, "title": "阶段一" } },
            { "id": "topic.addChild", "args": { "parent": { "$ref": "0.id" }, "title": "任务 A" } },
            { "id": "topic.addChild", "args": { "parent": { "$ref": "0.id" }, "title": "任务 B" } },
            { "id": "doc.outline" },
        ]}),
    );
    assert_eq!(out["count"], 4);
    // 第 3 条只读查询看得到同一事务里前面的修改。
    assert_eq!(out["results"][3].as_array().unwrap().len(), 4);
    assert_eq!(topic_count(&mut s), 4);
    assert!(s.is_dirty());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(topic_count(&mut s), 1, "一次撤销整组还原");
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(topic_count(&mut s), 4);
}

#[test]
fn batch_failure_rolls_back_everything_and_names_the_step() {
    let mut s = Session::blank();
    let parent = root(&mut s);
    ok(
        &mut s,
        "topic.addChild",
        json!({ "parent": parent, "title": "人工" }),
    );
    let err = run(
        &mut s,
        "edit.batch",
        json!({ "commands": [
            { "id": "topic.addChild", "args": { "parent": parent, "title": "会被回滚" } },
            { "id": "topic.setTitle", "args": { "topic": "不存在", "title": "x" } },
        ]}),
    )
    .unwrap_err();
    assert_eq!(err.code(), "bad-args", "保留原错误代号");
    assert!(err.to_string().contains("第 1 条"), "{err}");
    assert_eq!(topic_count(&mut s), 2, "前一条成功的新增也被回滚");
    assert!(
        run(&mut s, "doc.search", json!({ "text": "会被回滚" }))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    // 历史只剩人工那一步：撤销一次回到空白。
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(topic_count(&mut s), 1);
    assert!(!s.can_undo());
}

#[test]
fn batch_refuses_file_history_and_nested_commands() {
    let mut s = Session::blank();
    for id in [
        "file.save",
        "edit.undo",
        "edit.batch",
        "export.png",
        "ai.explain",
    ] {
        let err = run(
            &mut s,
            "edit.batch",
            json!({ "commands": [{ "id": id, "args": {} }] }),
        )
        .unwrap_err();
        assert!(err.to_string().contains("第 0 条"), "{id}: {err}");
    }
    let bad_ref = run(
        &mut s,
        "edit.batch",
        json!({ "commands": [{ "id": "topic.addChild", "args": { "parent": { "$ref": "3.id" } } }] }),
    )
    .unwrap_err();
    assert!(bad_ref.to_string().contains("还没有执行"), "{bad_ref}");
    assert!(!s.can_undo());
}

#[test]
fn preview_returns_a_bounded_png() {
    let mut s = Session::blank();
    let parent = root(&mut s);
    for i in 0..30 {
        ok(
            &mut s,
            "topic.addChild",
            json!({ "parent": parent, "title": format!("分支 {i} 一段比较长的标题") }),
        );
    }
    let before = s.generation();
    let out = ok(&mut s, "doc.preview", json!({ "maxSide": 256 }));
    assert_eq!(out["mimeType"], "image/png");
    let (w, h) = (
        out["width"].as_u64().unwrap(),
        out["height"].as_u64().unwrap(),
    );
    assert!(w.max(h) <= 256 && w.min(h) > 0, "{w}×{h}");
    let data = out["data"].as_str().unwrap();
    // PNG 文件头的 base64 前缀。
    assert!(data.starts_with("iVBORw0KGgo"), "{}", &data[..16]);
    assert!(run(&mut s, "doc.preview", json!({ "maxSide": 10 })).is_err());
    assert_eq!(s.generation(), before, "预览不改文档");
}
