//! 旧版 XML 文件：能看，能转成可编辑的副本，原文件一个字节都不变。

use super::*;

#[test]
fn legacy_file_becomes_an_editable_copy_and_the_original_is_untouched() {
    let dir = TempDir::new("legacy-copy");
    let path = PathBuf::from(dir.path("旧图.xmind"));
    let sample = fixture("../real/xmind-sdk-javascript-features-legacy.xmind");
    std::fs::copy(sample, &path).unwrap();
    let before = std::fs::read(&path).unwrap();

    let mut s = Session::open(&path).unwrap();
    assert!(s.is_readable(), "旧版文件应当能直接查看");
    assert!(matches!(s.access(), Access::ReadOnly(_)));
    let topics = s.doc().walk(s.doc().sheets()[0].root).count();
    assert!(topics > 5);

    // 原样另存仍是逐字节复制。
    let plain = dir.path("原样.xmind");
    ok(&mut s, "file.saveAs", json!({"path": plain}));
    assert_eq!(std::fs::read(&plain).unwrap(), before);
    let mut s = Session::open(&path).unwrap();

    let result = ok(&mut s, "file.convertLegacy", json!({}));
    assert_eq!(result["suggestedName"], "旧图-2.xmind");
    assert_eq!(s.tabs().count(), 2, "原文件留在原来的标签页");
    assert!(s.path().is_none(), "副本没有保存位置，不可能误写回原文件");
    assert!(s.is_dirty());
    assert_eq!(s.access(), &Access::Editable);
    let root = s.doc().sheets()[0].root;
    assert_eq!(s.doc().walk(root).count(), topics);

    let id = s.doc().topic(root).unwrap().id.clone();
    ok(
        &mut s,
        "topic.addChild",
        json!({"parent": id, "title": "新主题"}),
    );
    let copy = dir.path("副本.xmind");
    ok(&mut s, "file.saveAs", json!({"path": copy}));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let again = Session::open(std::path::Path::new(&copy)).unwrap();
    assert_eq!(again.access(), &Access::Editable);
    assert_eq!(
        again.doc().walk(again.doc().sheets()[0].root).count(),
        topics + 1
    );

    // 不是旧版文件时说清楚。
    let mut modern = Session::open(std::path::Path::new(&copy)).unwrap();
    assert!(
        modern
            .run("file.convertLegacy", &Default::default())
            .is_err()
    );
}

#[test]
fn legacy_notes_survive_conversion_save_and_reopen() {
    let dir = TempDir::new("legacy-notes");
    let notes = |s: &Session| {
        let d = s.doc();
        d.sheets()
            .iter()
            .flat_map(|sheet| d.walk(sheet.root))
            .filter_map(|key| d.topic(key)?.extra.get("notes").cloned())
            .collect::<Vec<_>>()
    };
    for name in [
        "xmindparser-xmind8-pro-legacy.xmind",
        "xmind-sdk-javascript-features-legacy.xmind",
    ] {
        let mut s = Session::open(&fixture(&format!("../real/{name}"))).unwrap();
        let before = notes(&s);
        assert!(!before.is_empty());
        ok(&mut s, "file.convertLegacy", json!({}));
        assert_eq!(notes(&s), before);
        let copy = dir.path(name);
        ok(&mut s, "file.saveAs", json!({"path":copy}));
        let again = Session::open(std::path::Path::new(&copy)).unwrap();
        assert_eq!(notes(&again), before);
    }
}
