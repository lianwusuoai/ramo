//! 公式、书签、查重合并、跨文件待办、两份导图对比。

use crate::*;

const DAY: i64 = 86_400_000;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-organize-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn formulas_follow_the_topics_they_use_and_say_why_they_fail() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "A 方案");
    let price = add(&mut s, &a, "单价：12.5 元");
    add(&mut s, &a, "数量：4");
    let total = add(&mut s, &a, "小计");
    let b = add(&mut s, &r, "B 方案");
    add(&mut s, &b, "单价：100");
    let far = add(&mut s, &b, "核对");
    let mut set =
        |id: &str, expr: &str| ok(&mut s, "formula.set", json!({"topic": id, "expr": expr}));
    assert_eq!(set(&total, "[单价] * [数量]")["value"], 50.0);
    // 同名时用离得近的那个。
    assert_eq!(set(&far, "[单价]")["value"], 100.0);
    // 不写参数时算子主题：12.5 + 4 + 小计自己的得数。
    assert_eq!(set(&a, "合计()")["value"], 66.5);
    assert!(
        set(&far, "[没有的]")["problem"]
            .as_str()
            .unwrap()
            .contains("没有的")
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": price, "title": "单价：20"}),
    );
    let list = ok(&mut s, "formula.list", json!({}));
    let value = |id: &str| {
        let rows = list["formulas"].as_array().unwrap();
        rows.iter().find(|f| f["topic"] == id).unwrap()["value"].clone()
    };
    assert_eq!((value(&total), value(&a)), (json!(80.0), json!(104.0)));

    // 互相用到：都算不出来，但不会卡死，也不影响别的。
    ok(
        &mut s,
        "formula.set",
        json!({"topic": total, "expr": "[A 方案] + 1"}),
    );
    let list = ok(&mut s, "formula.list", json!({}));
    for f in list["formulas"].as_array().unwrap() {
        assert!(f["value"].is_null() && f["problem"].is_string(), "{f}");
    }
    let before = s.doc().revision();
    assert!(
        run(
            &mut s,
            "formula.set",
            json!({"topic": total, "expr": "1 +"})
        )
        .is_err()
    );
    assert_eq!(s.doc().revision(), before);
    ok(&mut s, "formula.set", json!({"topic": total, "expr": ""}));
    assert_eq!(field(&s, &total, "extensions"), None);
}

#[test]
fn bookmarks_are_saved_with_the_map() {
    let dir = folder("bookmark");
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let (a, b) = (add(&mut s, &r, "甲"), add(&mut s, &r, "乙"));
    ok(&mut s, "bookmark.set", json!({"topic": b, "name": "要紧"}));
    assert_eq!(ok(&mut s, "bookmark.set", json!({"topic": a}))["on"], true);
    let path = dir.join("a.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let mut s = Session::open(&path).unwrap();
    let names = |s: &mut Session| -> Vec<Value> {
        ok(s, "bookmark.list", json!({}))["bookmarks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["name"].clone())
            .collect()
    };
    assert_eq!(names(&mut s), ["甲", "要紧"]);
    assert_eq!(ok(&mut s, "bookmark.set", json!({"topic": a}))["on"], false);
    assert_eq!(names(&mut s), ["要紧"]);
}

#[test]
fn duplicates_are_merged_without_losing_anything() {
    let mut s = from_content(
        r##"[{"id":"s","class":"sheet","title":"画布","rootTopic":{"id":"r","title":"根","children":{"attached":[
        {"id":"a","title":"Budget 2026","labels":["钱"],"children":{"attached":[{"id":"a1","title":"房租"}]}},
        {"id":"b","title":"budget-2026","labels":["钱","急"],"notes":{"plain":{"content":"记得问"}},
         "children":{"attached":[{"id":"b1","title":"水电"}]}},
        {"id":"c","title":"BUDGET 2026","notes":{"plain":{"content":"另一段"}}},
        {"id":"d","title":"别的","href":"xmind:#b"}]}},
        "relationships":[{"id":"x","end1Id":"d","end2Id":"b"},{"id":"y","end1Id":"a","end2Id":"b"}],
        "zones":[{"id":"z","items":["a","b"]}]}]"##,
    );
    let before = tree(&mut s, 0);
    let found = ok(&mut s, "tools.duplicates", json!({}));
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["topics"].as_array().unwrap().len(), 3);

    let out = ok(
        &mut s,
        "topic.merge",
        json!({"topic": "a", "others": ["b", "c"]}),
    );
    // 两段笔记只能放一段，第三个留作子主题。
    assert_eq!(
        (&out["merged"], &out["keptAsChild"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(
        tree(&mut s, 0),
        "根\n  Budget 2026\n    房租\n    水电\n    BUDGET 2026\n  别的"
    );
    assert_eq!(field(&s, "a", "labels"), Some(json!(["钱", "急"])));
    assert_eq!(
        field(&s, "a", "notes").unwrap()["plain"]["content"],
        "记得问"
    );
    assert_eq!(
        field(&s, "c", "notes").unwrap()["plain"]["content"],
        "另一段"
    );
    assert_eq!(field(&s, "d", "href"), Some(json!("xmind:#a")));
    let lines = sheet_field(&s, 0, "relationships").unwrap();
    assert_eq!(lines.as_array().unwrap().len(), 1, "两头并成一个的线不留");
    assert_eq!(lines[0]["end2Id"], "a");
    assert_eq!(
        sheet_field(&s, 0, "zones").unwrap()[0]["items"],
        json!(["a"])
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), before);

    for (keep, other) in [("a", "r"), ("r", "a"), ("a1", "a")] {
        assert!(
            run(
                &mut s,
                "topic.merge",
                json!({"topic": keep, "others": [other]})
            )
            .is_err()
        );
    }
    assert_eq!(tree(&mut s, 0), before);
}

#[test]
fn tasks_of_all_maps_are_listed_by_date_and_moving_one_keeps_its_length() {
    let dir = folder("tasks");
    let today = mm_layout::dates::today() as i64;
    let mut a = Session::blank_seeded(1);
    let r = root(&mut a, 0);
    let late = add(&mut a, &r, "过期的");
    ok(
        &mut a,
        "insert.task",
        json!({"topic": late, "due": (today - 2) * DAY}),
    );
    let done = add(&mut a, &r, "做完的");
    ok(&mut a, "insert.todo", json!({"topic": done}));
    ok(&mut a, "todo.check", json!({"topic": done}));
    ok(&mut a, "file.saveAs", json!({"path": dir.join("a.xmind")}));
    std::fs::write(dir.join("坏.xmind"), b"x").unwrap();

    let mut s = Session::blank_seeded(2);
    let r = root(&mut s, 0);
    let bare = add(&mut s, &r, "没日期");
    ok(&mut s, "insert.todo", json!({"topic": bare}));
    let soon = add(&mut s, &r, "三天的活");
    ok(
        &mut s,
        "insert.task",
        json!({"topic": soon, "start": today * DAY, "due": (today + 2) * DAY}),
    );
    let mut all = |done: bool| ok(&mut s, "home.tasks", json!({"folder": dir, "done": done}));
    let got = all(false);
    let row = |v: &Value| {
        (
            v["title"].as_str().unwrap().to_owned(),
            v["daysLeft"].as_i64(),
        )
    };
    let rows: Vec<_> = got["tasks"].as_array().unwrap().iter().map(row).collect();
    assert_eq!(
        rows,
        [
            ("过期的".into(), Some(-2)),
            ("三天的活".into(), Some(2)),
            ("没日期".into(), None)
        ]
    );
    assert_eq!(got["unreadable"].as_array().unwrap().len(), 1);
    assert_eq!(all(true)["tasks"].as_array().unwrap().len(), 4);

    let to = mm_session::day_text(today + 9);
    ok(&mut s, "task.setDue", json!({"topic": soon, "date": to}));
    let task = field(&s, &soon, "extensions").unwrap()[0]["content"].clone();
    assert_eq!(
        (task["start"].as_i64(), task["due"].as_i64()),
        (Some((today + 7) * DAY), Some((today + 9) * DAY))
    );
    ok(
        &mut s,
        "task.setDue",
        json!({"topic": bare, "date": "2028-02-29"}),
    );
    for bad in ["2027-02-29", "明天", "2027-13-01", "1969-12-31"] {
        assert!(run(&mut s, "task.setDue", json!({"topic": bare, "date": bad})).is_err());
    }
    assert!(run(&mut s, "task.setDue", json!({"topic": r, "date": to})).is_err());
}

#[test]
fn two_maps_are_compared_and_chosen_changes_are_taken() {
    let dir = folder("compare");
    let theirs = dir.join("对方.xmind");
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "开场");
    let b = add(&mut s, &r, "演示");
    let c = add(&mut s, &b, "登录");
    let mine = add(&mut s, &r, "只有我有");
    ok(&mut s, "file.saveAs", json!({"path": theirs}));
    let compare = |s: &mut Session| ok(s, "tools.compareMaps", json!({"path": theirs}));
    assert_eq!(compare(&mut s)["total"], 0);

    let mut o = Session::open(&theirs).unwrap();
    ok(
        &mut o,
        "topic.setTitle",
        json!({"topic": a, "title": "开场白"}),
    );
    ok(&mut o, "insert.note", json!({"topic": b, "text": "先登录"}));
    let new = add(&mut o, &a, "问好");
    add(&mut o, &new, "说名字");
    ok(
        &mut o,
        "topic.move",
        json!({"topic": c, "parent": a, "index": 0}),
    );
    ok(&mut o, "topic.delete", json!({"topic": mine}));
    ok(&mut o, "file.save", json!({}));

    let before = tree(&mut s, 0);
    let got = compare(&mut s);
    let rows = got["changes"].as_array().unwrap();
    let kind = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap().clone();
    assert_eq!(rows.len(), 5, "{got}");
    assert_eq!(kind(&a)["changes"], json!(["title"]));
    assert_eq!(kind(&b)["changes"], json!(["content"]));
    assert_eq!(kind(&c)["changes"], json!(["place"]));
    assert_eq!(
        (&kind(&new)["kind"], &kind(&new)["topics"]),
        (&json!("onlyThere"), &json!(2))
    );
    assert_eq!(kind(&mine)["kind"], "onlyHere");

    // 只挑两处。
    ok(
        &mut s,
        "tools.takeChanges",
        json!({"path": theirs, "ids": [a, new]}),
    );
    assert_eq!(compare(&mut s)["total"], 3);
    ok(
        &mut s,
        "tools.takeChanges",
        json!({"path": theirs, "ids": [b, c, mine]}),
    );
    assert_eq!(compare(&mut s)["total"], 0);
    assert_eq!(tree(&mut s, 0), tree(&mut o, 0));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), before);

    // 各自新建的两份 ID 全不同，按标题配。
    let mut other = Session::blank_seeded(9);
    let r = root(&mut other, 0);
    for t in ["开场", "演示"] {
        add(&mut other, &r, t);
    }
    let got = compare(&mut other);
    let rows: Vec<_> = got["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["kind"].clone(), c["topics"].clone()))
        .collect();
    assert_eq!(
        rows,
        [
            (json!("onlyThere"), json!(4)),
            (json!("changed"), Value::Null),
            (json!("onlyHere"), json!(1)),
        ]
    );
}

#[test]
fn reviewed_changes_must_not_change_meaning() {
    let file = folder("revision").join("peer.xmind");
    let mut local = Session::blank_seeded(1);
    let r = root(&mut local, 0);
    let a = add(&mut local, &r, "原文");
    add(&mut local, &a, "子主题");
    ok(&mut local, "file.saveAs", json!({"path":file}));
    let mut peer = Session::open(&file).unwrap();
    ok(
        &mut peer,
        "topic.setTitle",
        json!({"topic":a,"title":"修改"}),
    );
    ok(&mut peer, "file.save", json!({}));
    let preview = ok(&mut local, "tools.compareMaps", json!({"path":file}));
    assert_eq!(preview["changes"][0]["changes"], json!(["title"]));
    ok(&mut peer, "topic.delete", json!({"topic":a}));
    ok(&mut peer, "file.save", json!({}));
    let before = tree(&mut local, 0);
    assert!(
        run(
            &mut local,
            "tools.takeChanges",
            json!({"path":file,"ids":[a]})
        )
        .is_err()
    );
    assert_eq!(tree(&mut local, 0), before);
    ok(&mut local, "tools.compareMaps", json!({"path":file}));
    add(&mut local, &a, "刚编辑");
    assert!(
        run(
            &mut local,
            "tools.takeChanges",
            json!({"path":file,"ids":[a]})
        )
        .is_err()
    );
}

#[test]
fn reviewed_attachment_compares_actual_bytes_and_undo() {
    let bytes = |data: &[u8]| {
        stored_zip(&[("content.json",br#"[{"id":"s","rootTopic":{"id":"r","href":"xap:resources/data.bin"}}]"#),("metadata.json",b"{}"),("manifest.json",br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/data.bin":{}}}"#),("resources/data.bin",data)])
    };
    let dir = folder("binary");
    let file = dir.join("new.xmind");
    let mut s = Session::from_bytes(bytes(b"old")).unwrap();
    std::fs::write(&file, bytes(b"new")).unwrap();
    let report = ok(&mut s, "tools.compareMaps", json!({"path":file}));
    assert_eq!(report["total"], 1);
    ok(
        &mut s,
        "tools.takeChanges",
        json!({"path":file,"ids":["r"]}),
    );
    assert_eq!(
        ok(&mut s, "tools.compareMaps", json!({"path":file}))["total"],
        0
    );
    let dest = dir.join("saved.xmind");
    ok(&mut s, "file.saveAs", json!({"path":dest}));
    let mut reopened = Session::open(&dest).unwrap();
    assert_eq!(
        ok(&mut reopened, "tools.compareMaps", json!({"path":file}))["total"],
        0
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "tools.compareMaps", json!({"path":file}))["total"],
        1
    );
}

#[test]
fn reviewed_sibling_order_and_distinct_symbols() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let ids = ["C", "C++", "C#", "A/B", "AB"].map(|t| add(&mut s, &r, t));
    let file = folder("sequence").join("peer.xmind");
    ok(&mut s, "file.saveAs", json!({"path":file}));
    let mut peer = Session::open(&file).unwrap();
    ok(
        &mut peer,
        "topic.move",
        json!({"topic":ids[2],"parent":r,"index":0}),
    );
    ok(&mut peer, "file.save", json!({}));
    let report = ok(&mut s, "tools.compareMaps", json!({"path":file}));
    assert_ne!(report["total"], 0);
    let changes: Vec<_> = report["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["id"])
        .collect();
    ok(
        &mut s,
        "tools.takeChanges",
        json!({"path":file,"ids":changes}),
    );
    assert_eq!(tree(&mut s, 0), tree(&mut peer, 0));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "tools.duplicates", json!({}))["groups"],
        json!([])
    );
}
#[test]
fn reviewed_symbols_are_significant() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    for name in ["C", "C++", "C#", "A/B", "AB", "1", "-1", "C--"] {
        add(&mut s, &r, name);
    }
    assert_eq!(
        ok(&mut s, "tools.duplicates", json!({}))["groups"],
        json!([])
    );
    assert_eq!(
        ok(&mut s, "tools.duplicates", json!({"loose":true}))["groups"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
#[test]
fn reviewed_missing_attachment_cannot_be_adopted() {
    let file = folder("missing-resource").join("peer.xmind");
    let broken = stored_zip(&[
        (
            "content.json",
            br#"[{"id":"s","rootTopic":{"id":"r","href":"xap:resources/missing.bin"}}]"#,
        ),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#,
        ),
    ]);
    std::fs::write(&file, broken).unwrap();
    let mut s = Session::blank_seeded(1);
    let before = tree(&mut s, 0);
    let report = ok(&mut s, "tools.compareMaps", json!({"path":file}));
    assert_eq!(report["unreadable"][0]["path"], "resources/missing.bin");
    assert!(
        run(
            &mut s,
            "tools.takeChanges",
            json!({"path":file,"ids":["r"]})
        )
        .is_err()
    );
    assert_eq!(tree(&mut s, 0), before);
}

#[test]
fn reviewed_batch_rolls_back_when_last_move_is_impossible() {
    let mut s = Session::blank_seeded(923);
    let root_id = root(&mut s, 0);
    let first = add(&mut s, &root_id, "第一项");
    let second = add(&mut s, &root_id, "第二项");
    let file = folder("batch-change").join("peer.xmind");
    ok(&mut s, "file.saveAs", json!({"path":file}));
    let mut peer = Session::open(&file).unwrap();
    ok(
        &mut peer,
        "topic.setTitle",
        json!({"topic":first,"title":"另一版本"}),
    );
    let destination = add(&mut peer, &root_id, "新上级");
    ok(
        &mut peer,
        "topic.move",
        json!({"topic":second,"parent":destination,"index":0}),
    );
    ok(&mut peer, "file.save", json!({}));
    let report = ok(&mut s, "tools.compareMaps", json!({"path":file}));
    let before = tree(&mut s, 0);
    assert!(
        run(
            &mut s,
            "tools.takeChanges",
            json!({"path":file,"ids":[first,second],"preview":report["preview"]})
        )
        .is_err()
    );
    assert_eq!(tree(&mut s, 0), before);
    assert!(!s.is_dirty());
}

#[test]
fn fitting_one_branch_ignores_the_other_visible_siblings() {
    let mut s = Session::blank_seeded(808);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "要看的分支");
    for i in 0..40 {
        add(&mut s, &r, &format!("其他分支 {i}"));
    }
    let all = ok(&mut s, "view.fitMap", json!({"width":900,"height":600}));
    let part = ok(
        &mut s,
        "view.fitMap",
        json!({"width":900,"height":600,"topic":a}),
    );
    assert!(part["zoom"].as_f64().unwrap() > all["zoom"].as_f64().unwrap());
}
