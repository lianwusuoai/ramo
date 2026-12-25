//! 排序、表格粘贴、拆成新导图、常用分支。

use crate::*;

fn titles(s: &Session, id: &str) -> Vec<String> {
    let doc = s.doc();
    let key = doc.find(id).unwrap();
    doc.topic(key)
        .unwrap()
        .children()
        .iter()
        .map(|k| doc.topic(*k).unwrap().title_str().to_owned())
        .collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-branch-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn subtopics_are_sorted_by_name_number_and_priority_in_one_undo_step() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let ids: Vec<String> = ["第10章", "张三", "第2章", "apple", "李四", "Banana"]
        .iter()
        .map(|t| add(&mut s, &r, t))
        .collect();
    let before = titles(&s, &r);
    ok(&mut s, "topic.sort", json!({"topic": r}));
    assert_eq!(
        titles(&s, &r),
        ["apple", "Banana", "第2章", "第10章", "李四", "张三"]
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(titles(&s, &r), before);

    for (id, priority) in [(&ids[0], 3), (&ids[3], 1)] {
        ok(
            &mut s,
            "insert.task",
            json!({"topic": id, "priority": priority}),
        );
    }
    // 没填的两种方向都在最后，彼此的先后不变。
    let rest = ["张三", "第2章", "李四", "Banana"];
    for (descending, first) in [(false, ["apple", "第10章"]), (true, ["第10章", "apple"])] {
        ok(
            &mut s,
            "topic.sort",
            json!({"topic": r, "by": "priority", "descending": descending}),
        );
        assert_eq!(titles(&s, &r)[..2], first);
        assert_eq!(titles(&s, &r)[2..], rest);
    }
    ok(
        &mut s,
        "topic.addSummary",
        json!({"topic": r, "start": 0, "end": 1}),
    );
    assert!(run(&mut s, "topic.sort", json!({"topic": r})).is_err());
}

#[test]
fn a_pasted_table_becomes_levels_or_records_and_an_outline_stays_an_outline() {
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let mut paste = |text: &str| {
        let before = s.doc().revision();
        ok(
            &mut s,
            "import.pasteContent",
            json!({"parent": r, "text": text}),
        );
        let out = tree(&mut s, 0);
        ok(&mut s, "edit.undo", json!({}));
        assert!(s.doc().revision() > before);
        out.lines().skip(1).collect::<Vec<_>>().join("\n")
    };
    // 合并过的单元格拷出来是空的，和上面写着同样内容一样。
    let want = "  广东\n    广州\n      天河\n      越秀\n    深圳\n      南山\n  浙江\n    杭州\n      西湖";
    for text in [
        "广东\t广州\t天河\r\n\t\t越秀\r\n\t深圳\t南山\r\n浙江\t杭州\t西湖\r\n",
        "广东\t广州\t天河\n广东\t广州\t越秀\n广东\t深圳\t南山\n浙江\t杭州\t西湖",
    ] {
        assert_eq!(paste(text), want);
    }
    assert_eq!(
        paste("姓名\t电话\t备注\n小王\t123\t\"他说\"\"好\"\"\n明天来\"\n小李\t\t5\" 屏"),
        "  小王\n    电话：123\n    备注：他说\"好\"\n明天来\n  小李\n    备注：5\" 屏"
    );
    assert_eq!(paste("一\n\t二\n\t\t三"), "  一\n    二\n      三");
}

#[test]
fn a_branch_moves_to_its_own_file_with_everything_it_carries_and_links_both_ways() {
    let dir = folder("split");
    let mut s = from_content(
        r##"[{"id":"s","class":"sheet","title":"画布","rootTopic":{"id":"r","title":"根","children":{"attached":[
        {"id":"t","title":"旅行","summaries":[{"id":"sum","range":"(0,1)","topicId":"st"}],"children":{
            "summary":[{"id":"st","title":"共两件"}],
            "attached":[{"id":"a","title":"车票","href":"xmind:#b","mystery":{"x":1}},{"id":"b","title":"民宿"}]}},
        {"id":"o","title":"别处"}]}},
        "relationships":[{"id":"in","end1Id":"a","end2Id":"b"},{"id":"out","end1Id":"o","end2Id":"a"}]}]"##,
    );
    let own = dir.join("总图.xmind");
    ok(&mut s, "file.saveAs", json!({"path": own}));
    let path = dir.join("旅行.xmind");
    let out = ok(
        &mut s,
        "topic.splitToMap",
        json!({"topic": "t", "path": path}),
    );
    assert_eq!(
        (&out["topics"], &out["removedRelationships"]),
        (&json!(4), &json!(2))
    );
    assert_eq!(tree(&mut s, 0), "根\n  旅行\n  别处");

    let mut new = Session::open(&path).unwrap();
    assert_eq!(new.doc().sheets().len(), 1);
    let map = tree(&mut new, 0);
    assert!(map.contains("车票") && map.contains("共两件"), "{map}");
    let (a, b) = (id(&mut new, "车票"), id(&mut new, "民宿"));
    assert_ne!(a, "a");
    assert_eq!(field(&new, &a, "href"), Some(json!(format!("xmind:#{b}"))));
    assert_eq!(field(&new, &a, "mystery"), Some(json!({"x": 1})));
    let lines = sheet_field(&new, 0, "relationships").unwrap();
    assert_eq!(lines.as_array().unwrap().len(), 1);
    assert_eq!(lines[0]["end1Id"], json!(a));
    // 两边互相指着。
    let link = |s: &Session, id: &str| {
        let key = s.doc().find(id).unwrap();
        mm_session::map_link::of(&s.doc().topic(key).unwrap().extra, None).unwrap()
    };
    let center = root(&mut new, 0);
    assert_eq!(link(&s, "t").topic.as_deref(), Some(center.as_str()));
    let back = link(&new, &center);
    assert_eq!((back.topic.as_deref(), back.path), (Some("t"), own));

    ok(&mut s, "edit.undo", json!({}));
    assert!(tree(&mut s, 0).contains("车票"));
    // 已经有的文件不覆盖，中心主题不能拆。
    assert!(
        run(
            &mut s,
            "topic.splitToMap",
            json!({"topic": "t", "path": path})
        )
        .is_err()
    );
    let other = dir.join("x.xmind");
    assert!(
        run(
            &mut s,
            "topic.splitToMap",
            json!({"topic": "r", "path": other})
        )
        .is_err()
    );
    assert!(!other.exists());
}

#[test]
fn a_saved_branch_is_reused_in_another_map() {
    let dir = folder("saved");
    let open = |seed| {
        let mut s = Session::blank_seeded(seed);
        s.load_preferences(dir.join("prefs.json")).unwrap();
        s
    };
    let mut s = open(1);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "开会: 清单");
    add(&mut s, &t, "议题");
    ok(&mut s, "insert.label", json!({"topic": t, "label": "常用"}));
    let saved = ok(&mut s, "branch.save", json!({"topic": t}));
    assert_eq!(saved["name"], "开会  清单");
    assert!(run(&mut s, "branch.save", json!({"topic": t})).is_err());
    assert!(
        run(
            &mut s,
            "branch.save",
            json!({"topic": t, "name": "../跑出去"})
        )
        .is_err()
    );

    let mut other = open(2);
    let r = root(&mut other, 0);
    let name = json!("开会  清单");
    for _ in 0..2 {
        ok(
            &mut other,
            "branch.insert",
            json!({"topic": r, "name": name}),
        );
    }
    assert_eq!(
        tree(&mut other, 0).lines().skip(1).collect::<Vec<_>>(),
        ["  开会: 清单", "    议题", "  开会: 清单", "    议题"]
    );
    ok(&mut other, "branch.remove", json!({"name": name}));
    assert_eq!(
        ok(&mut other, "branch.list", json!({}))["branches"],
        json!([])
    );
}
