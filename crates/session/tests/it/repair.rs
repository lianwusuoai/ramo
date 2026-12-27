//! 用自己构造的坏文件逐种检验「修复打开」（X优18）。
use crate::*;

/// 带笔记、自由主题、概要、外框、内部链接和图片的一份导图，返回文件字节。
fn rich_map(dir: &TempDir) -> Vec<u8> {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "年度计划" }),
    );
    let a = add(&mut s, &r, "上半年");
    let b = add(&mut s, &r, "下半年");
    for i in 0..60 {
        add(&mut s, &a, &format!("事项 {i}"));
    }
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": a, "text": "别忘了预算" }),
    );
    ok(
        &mut s,
        "insert.topicLink",
        json!({ "topic": b, "target": a }),
    );
    ok(
        &mut s,
        "topic.addSummary",
        json!({ "topic": r, "start": 0, "end": 1, "title": "全年" }),
    );
    ok(
        &mut s,
        "topic.addFloating",
        json!({ "title": "自由想法", "x": 300, "y": 300 }),
    );
    let path = dir.path("rich.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    std::fs::read(path).unwrap()
}

fn entries(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    mm_format_xmind::salvage_zip_entries(bytes).unwrap().entries
}

fn repair(dir: &TempDir, name: &str, bytes: &[u8]) -> (Session, Result<Value, CommandError>) {
    let path = dir.path(name);
    std::fs::write(&path, bytes).unwrap();
    let mut s = Session::blank();
    let result = run(&mut s, "file.repairOpen", json!({ "path": path }));
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "原文件不能动");
    (s, result)
}

fn titles(s: &Session) -> Vec<String> {
    let root = s.doc().sheets()[0].root;
    s.doc()
        .walk(root)
        .map(|k| s.doc().topic(k).unwrap().title_str().to_owned())
        .collect()
}

#[test]
fn a_file_without_its_zip_directory_comes_back_whole() {
    let dir = TempDir::new("repair-no-directory");
    let bytes = rich_map(&dir);
    let before = Session::from_bytes(bytes.clone()).unwrap();
    // 去掉末尾的目录，相当于下载到最后断掉。
    let (s, result) = repair(&dir, "cut.xmind", &bytes[..bytes.len() - 40]);
    assert_eq!(result.unwrap()["repaired"], true);
    assert_eq!(titles(&s), titles(&before));
    assert!(s.is_dirty(), "找回的内容还没存盘，关闭前要提醒");
}

#[test]
fn a_map_cut_or_garbled_halfway_keeps_everything_before_the_damage() {
    let dir = TempDir::new("repair-garbled");
    let mut parts = entries(&rich_map(&dir));
    let content = parts["content.json"].clone();
    let at = content
        .windows(9)
        .position(|w| w == "事项 30".as_bytes())
        .unwrap();
    let mut garbled = content.clone();
    garbled[at - 12..at - 2].fill(b'}');
    for (name, broken) in [("cut", content[..at].to_vec()), ("garbled", garbled)] {
        parts.insert("content.json".into(), broken);
        let bytes = mm_format_xmind::pack_entries(&parts).unwrap();
        let (mut s, result) = repair(&dir, &format!("{name}.xmind"), &bytes);
        let result = result.unwrap();
        let found = tree(&mut s, 0);
        assert!(found.contains("    事项 29"), "{name}：{found}");
        assert!(found.starts_with("年度计划"), "{name}：{found}");
        assert!(
            !result["losses"].as_array().unwrap().is_empty(),
            "要说清丢了什么"
        );
    }
}

#[test]
fn fixing_one_bad_id_does_not_cost_the_rest_of_the_map() {
    let dir = TempDir::new("repair-bad-id");
    let bytes = rich_map(&dir);
    let before = Session::from_bytes(bytes.clone()).unwrap();
    let mut parts = entries(&bytes);
    let mut content: Value = serde_json::from_slice(&parts["content.json"]).unwrap();
    let children = content[0]["rootTopic"]["children"]["attached"][0]["children"]["attached"]
        .as_array_mut()
        .unwrap();
    children[1]["id"] = children[0]["id"].clone();
    parts.insert("content.json".into(), content.to_string().into_bytes());
    let bytes = mm_format_xmind::pack_entries(&parts).unwrap();
    assert!(matches!(
        Session::from_bytes(bytes.clone()).unwrap().access(),
        Access::ReadOnly(_)
    ));

    let (s, result) = repair(&dir, "bad-id.xmind", &bytes);
    result.unwrap();
    assert!(matches!(s.access(), Access::Editable));
    // 自由主题和概要也在 walk 里。
    assert_eq!(titles(&s), titles(&before));
    let root = s.doc().topic(s.doc().sheets()[0].root).unwrap();
    assert!(root.extra.contains_key("summaries"));
    let href = s
        .doc()
        .walk(s.doc().sheets()[0].root)
        .find_map(|k| {
            s.doc()
                .topic(k)?
                .extra
                .get("href")?
                .as_str()
                .map(str::to_owned)
        })
        .unwrap();
    assert!(
        s.doc()
            .find(href.strip_prefix("xmind:#").unwrap())
            .is_some(),
        "内部链接还要能跳"
    );
}

#[test]
fn a_locked_file_or_plain_garbage_is_an_error_not_an_empty_map() {
    let dir = TempDir::new("repair-hopeless");
    let mut s = Session::blank_seeded(3);
    ok(&mut s, "file.setPassword", json!({ "password": "secret" }));
    let locked = dir.path("locked.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": locked }));
    let (_, result) = repair(&dir, "locked.xmind", &std::fs::read(&locked).unwrap());
    assert!(result.unwrap_err().to_string().contains("密码"));

    let noise: Vec<u8> = (0..4000u32).map(|i| (i * i % 253) as u8 | 0x80).collect();
    for bytes in [noise.as_slice(), b""] {
        let (s, result) = repair(&dir, "noise.xmind", bytes);
        assert!(result.unwrap_err().to_string().contains("没有找到"));
        assert!(!s.is_dirty(), "失败时当前文档不变");
    }
}
