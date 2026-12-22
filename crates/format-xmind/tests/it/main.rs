#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod corpus;
mod legacy;

use mm_format_xmind::{Access, Generation, Package, open, package_diff, semantic_diff};
use mm_model::{Document, ModelError, Op, Sheet, Slot, Topic};
use std::io::{Cursor, Write};
use std::path::PathBuf;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn pack(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn xmind(content: &str) -> Vec<u8> {
    pack(&[
        ("content.json", content.as_bytes()),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#,
        ),
    ])
}

fn sheet_json(root_topic: &str) -> String {
    format!(r#"[{{"id":"s","class":"sheet","title":"画布","rootTopic":{root_topic}}}]"#)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic")
        .join(name);
    std::fs::read(path).unwrap()
}

fn content_of(bytes: Vec<u8>) -> String {
    let package = open(bytes).unwrap().package;
    String::from_utf8(package.entry_bytes("content.json").unwrap().unwrap()).unwrap()
}

#[test]
fn rewrite_preserves_everything_it_does_not_understand() {
    let original = fixture("unknown-fields.xmind");
    let opened = open(original.clone()).unwrap();
    assert_eq!(opened.package.generation(), Generation::Json);
    assert_eq!(opened.package.access(), &Access::Editable);
    let doc = opened.document.unwrap();

    let rewritten = opened.package.write(&doc).unwrap();
    assert_eq!(
        package_diff(&original, &rewritten, 50).unwrap(),
        Vec::<String>::new()
    );

    let text = content_of(rewritten);
    // 数字不经过浮点数转换：末尾的零和超长整数都不变。指数会统一写成 e+N，数值不变。
    for literal in ["2.50", "1e+3", "12345678901234567890", "1.0"] {
        assert!(text.contains(literal), "数字 {literal} 应保持精度");
    }
    assert!(
        text.find("\"markers\"").unwrap() < text.find("\"notes\"").unwrap(),
        "不认识的字段保持原来的先后顺序"
    );
}

#[test]
fn other_entries_are_copied_byte_for_byte_after_an_edit() {
    let original = fixture("unknown-fields.xmind");
    let opened = open(original.clone()).unwrap();
    let mut doc = opened.document.unwrap();
    doc.apply(Op::SetTitle {
        topic: doc.find("c").unwrap(),
        title: Some("已确认".into()),
    })
    .unwrap();
    let rewritten = open(opened.package.write(&doc).unwrap()).unwrap().package;

    let names = |p: &Package| {
        p.entries()
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&rewritten), names(&opened.package), "条目和顺序不变");
    for entry in opened
        .package
        .entries()
        .iter()
        .filter(|e| e.name != "content.json")
    {
        assert_eq!(
            rewritten.entry_bytes(&entry.name).unwrap(),
            opened.package.entry_bytes(&entry.name).unwrap(),
            "{} 应逐字节相同",
            entry.name
        );
    }
}

#[test]
fn editing_one_title_changes_exactly_that_field() {
    let original = fixture("unknown-fields.xmind");
    let opened = open(original.clone()).unwrap();
    let mut doc = opened.document.unwrap();
    doc.apply(Op::SetTitle {
        topic: doc.find("a11").unwrap(),
        title: Some("第三版 · 上海 🧭".into()),
    })
    .unwrap();
    let rewritten = opened.package.write(&doc).unwrap();

    let diff = semantic_diff(
        content_of(original).as_bytes(),
        content_of(rewritten).as_bytes(),
        50,
    )
    .unwrap();
    assert_eq!(diff.len(), 1, "只应有一处不同：{diff:?}");
    assert!(
        diff[0].starts_with(
            "$[0].rootTopic.children.attached[0].children.attached[0].children.attached[0].title"
        ),
        "{diff:?}"
    );
    assert!(diff[0].contains("第三版 · 上海 🧭"));
}

#[test]
fn folded_state_maps_to_the_branch_field() {
    let opened = open(fixture("unknown-fields.xmind")).unwrap();
    let mut doc = opened.document.unwrap();
    let a = doc.find("a").unwrap();
    assert!(doc.topic(a).unwrap().folded);
    assert!(!doc.topic(a).unwrap().extra.contains_key("branch"));

    doc.apply(Op::SetFolded {
        topic: a,
        folded: false,
    })
    .unwrap();
    let text = content_of(opened.package.write(&doc).unwrap());
    assert!(!text.contains("\"branch\""), "展开后不再写 branch 字段");

    let other = open(xmind(&sheet_json(r#"{"id":"r","branch":"other"}"#))).unwrap();
    let doc = other.document.unwrap();
    let root = doc.topic(doc.find("r").unwrap()).unwrap();
    assert!(!root.folded);
    assert_eq!(root.extra["branch"], "other", "不认识的取值原样保留");
}

#[test]
fn a_topic_without_title_stays_without_title() {
    let opened = open(fixture("unknown-fields.xmind")).unwrap();
    let doc = opened.document.unwrap();
    assert_eq!(doc.topic(doc.find("d").unwrap()).unwrap().title, None);
    assert!(
        opened.diagnostics.iter().any(|d| d.code == "empty-groups"),
        "空的子主题列表会被省略，要告诉用户"
    );
}

#[test]
fn other_kinds_of_children_are_kept_in_place() {
    let doc = open(fixture("unknown-fields.xmind"))
        .unwrap()
        .document
        .unwrap();
    let floating = doc.topic(doc.find("f").unwrap()).unwrap();
    assert_eq!(floating.slot(), &Slot::Aux("detached".into()));
    assert_eq!(floating.parent(), doc.find("root"));
    let summary = doc.topic(doc.find("sum").unwrap()).unwrap();
    assert_eq!(summary.slot(), &Slot::Aux("summary".into()));
}

#[test]
fn understood_summaries_follow_their_siblings_and_unknown_ranges_lock_them() {
    let mut doc = open(fixture("unknown-fields.xmind"))
        .unwrap()
        .document
        .unwrap();
    let (b, b1) = (doc.find("b").unwrap(), doc.find("b1").unwrap());
    assert!(!doc.topic(b).unwrap().order_locked);
    assert!(
        !doc.topic(doc.find("sum").unwrap()).unwrap().pinned,
        "主题引用自己的概要不算外部引用"
    );
    assert_eq!(
        doc.apply(Op::Detach { topic: b1 }),
        Err(ModelError::Pinned("b1".into())),
        "投影是主题链接的目标，要先由上层清掉链接"
    );

    for range in ["第一到第二", "(1,0)", "(0"] {
        let content = sheet_json(&format!(
            r#"{{"id":"r","boundaries":[{{"id":"x","range":"{range}"}}],"children":{{"attached":[{{"id":"a"}},{{"id":"b"}}]}}}}"#
        ));
        let mut doc = open(xmind(&content)).unwrap().document.unwrap();
        let a = doc.find("a").unwrap();
        assert_eq!(
            doc.apply(Op::Detach { topic: a }),
            Err(ModelError::OrderLocked("r".into())),
            "{range} 看不懂，不能猜"
        );
    }
}

#[test]
fn relationship_ends_and_link_targets_cannot_be_deleted() {
    let mut doc = open(fixture("unknown-fields.xmind"))
        .unwrap()
        .document
        .unwrap();
    for id in ["a2", "c", "b1"] {
        assert!(
            doc.topic(doc.find(id).unwrap()).unwrap().pinned,
            "{id} 被引用"
        );
    }
    assert!(!doc.topic(doc.find("a11").unwrap()).unwrap().pinned);
    assert_eq!(
        doc.apply(Op::Detach {
            topic: doc.find("a").unwrap()
        }),
        Err(ModelError::Pinned("a2".into())),
        "删除祖先也会带走关系线的端点"
    );
    // 移动不改变 ID，引用仍然有效。
    doc.apply(Op::Move {
        topic: doc.find("c").unwrap(),
        parent: doc.find("a").unwrap(),
        index: 0,
    })
    .unwrap();
}

#[test]
fn legacy_xml_file_is_read_only_and_can_only_be_copied() {
    let original = fixture("legacy-xml-only.xmind");
    let opened = open(original.clone()).unwrap();
    assert_eq!(opened.package.generation(), Generation::LegacyXml);
    assert!(matches!(opened.package.access(), Access::ReadOnly(_)));
    assert!(opened.document.is_some(), "旧版文件应当能查看");
    assert_eq!(opened.package.source(), Some(original.as_slice()));
    assert!(opened.package.write(&Document::new()).is_err());
}

#[test]
fn unknown_layouts_are_read_only_instead_of_guessed() {
    for content in [
        r#"{"version":3,"sheets":[]}"#,
        "[]",
        r#"[{"id":"s","title":"没有中心主题"}]"#,
        r#"[{"id":"s","rootTopic":"不是对象"}]"#,
        "这不是 JSON",
    ] {
        let opened = open(xmind(content)).unwrap();
        assert_eq!(
            opened.package.generation(),
            Generation::Unknown,
            "{content}"
        );
        assert!(matches!(opened.package.access(), Access::ReadOnly(_)));
        assert!(opened.document.is_none());
    }
}

#[test]
fn unrecognised_children_shape_is_preserved_and_locked() {
    let content = sheet_json(r#"{"id":"r","children":{"attached":[{"id":"x"}],"weird":5}}"#);
    let original = xmind(&content);
    let opened = open(original.clone()).unwrap();
    let mut doc = opened.document.unwrap();
    let root = doc.find("r").unwrap();
    assert!(doc.topic(root).unwrap().order_locked);
    assert_eq!(doc.find("x"), None, "看不懂的结构不拆开");

    doc.apply(Op::SetTitle {
        topic: root,
        title: Some("改个标题".into()),
    })
    .unwrap();
    let rewritten = content_of(opened.package.write(&doc).unwrap());
    assert!(rewritten.contains(r#""children":{"attached":[{"id":"x"}],"weird":5}"#));
}

#[test]
fn duplicate_or_missing_ids_make_the_file_read_only_but_viewable() {
    for root in [
        r#"{"id":"r","children":{"attached":[{"id":"x"},{"id":"x"}]}}"#,
        r#"{"id":"r","children":{"attached":[{"title":"没有 ID"}]}}"#,
    ] {
        let opened = open(xmind(&sheet_json(root))).unwrap();
        assert!(
            matches!(opened.package.access(), Access::ReadOnly(_)),
            "{root}"
        );
        let doc = opened.document.unwrap();
        // 每个主题一对花括号，再加一个 children 对象。
        assert_eq!(
            doc.walk(doc.sheets()[0].root).count(),
            root.matches("{").count() - 1
        );
    }
}

#[test]
fn password_protected_file_is_reported_as_such() {
    // 按公开资料的推测构造：内容不是 JSON，清单里登记了加密信息。未经原版加密样本验证。
    let bytes = pack(&[
        ("content.json", &[0x9c, 0x01, 0xff, 0x00, 0x7f]),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{"encryption-data":{"algorithm":"x"}}}}"#,
        ),
    ]);
    let opened = open(bytes).unwrap();
    match opened.package.access() {
        Access::ReadOnly(reason) => assert!(reason.contains("密码"), "{reason}"),
        Access::Editable => panic!("不应可编辑"),
    }
}

#[test]
fn garbage_is_rejected_cleanly() {
    assert!(open(b"hello, this is not a zip".to_vec()).is_err());
    let empty = open(pack(&[])).unwrap();
    assert!(matches!(empty.package.access(), Access::ReadOnly(_)));
}

fn chain(depth: usize) -> String {
    let mut text = String::new();
    for i in 0..depth {
        text.push_str(&format!(
            r#"{{"id":"n{i}","title":"第 {i} 层","children":{{"attached":["#
        ));
    }
    text.push_str(r#"{"id":"leaf"}"#);
    text.push_str(&"]}}".repeat(depth));
    sheet_json(&text)
}

#[test]
fn deep_tree_roundtrips_without_exhausting_the_stack() {
    let original = xmind(&chain(2_000));
    let opened = open(original.clone()).unwrap();
    assert_eq!(opened.package.access(), &Access::Editable);
    let doc = opened.document.unwrap();
    assert_eq!(doc.live_count(), 2_001);
    assert_eq!(doc.depth(doc.find("leaf").unwrap()), 2_000);

    let rewritten = opened.package.write(&doc).unwrap();
    assert_eq!(
        package_diff(&original, &rewritten, 10).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn absurdly_deep_content_is_read_only_not_a_crash() {
    let original = xmind(&chain(4_000));
    let opened = open(original.clone()).unwrap();
    match opened.package.access() {
        Access::ReadOnly(reason) => assert!(reason.contains("嵌套"), "{reason}"),
        Access::Editable => panic!("超过层数上限应只读"),
    }
    assert!(opened.document.is_none());
    assert_eq!(opened.package.source(), Some(original.as_slice()));
}

#[test]
fn new_document_can_be_written_and_read_back() {
    let mut doc = Document::new();
    let root = doc
        .create(Topic::new("root", Some("中心主题".into())))
        .unwrap();
    let child = doc
        .create(Topic::new("child", Some("含 \"引号\" 和\n换行".into())))
        .unwrap();
    doc.link(root, Slot::Attached, child).unwrap();
    doc.push_sheet(Sheet {
        id: "sheet".into(),
        title: Some("画布 1".into()),
        root,
        extra: mm_format_xmind::sheet_extra(),
    })
    .unwrap();

    let reopened = open(Package::blank().write(&doc).unwrap()).unwrap();
    assert_eq!(reopened.package.access(), &Access::Editable);
    assert!(reopened.document.unwrap().content_eq(&doc));
    let names: Vec<&str> = reopened
        .package
        .entries()
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, ["content.json", "metadata.json", "manifest.json"]);
}

#[test]
fn explicit_empty_children_and_mixed_empty_groups_survive_title_edits() {
    let mut expected = serde_json::json!([{"id":"s","rootTopic":{"id":"root","title":"before","children":{"attached":[{"id":"a","children":{}},{"id":"b","children":{"attached":[]}}],"future":[]}}}]);
    let opened = open(xmind(&expected.to_string())).unwrap();
    let mut doc = opened.document.unwrap();
    doc.apply(Op::SetTitle {
        topic: doc.find("root").unwrap(),
        title: Some("after".into()),
    })
    .unwrap();
    expected[0]["rootTopic"]["title"] = serde_json::json!("after");
    let saved = content_of(opened.package.write(&doc).unwrap());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&saved).unwrap(),
        expected
    );
}

fn listed(package: &mm_format_xmind::Package) -> Vec<&str> {
    let mut names: Vec<_> = package.entries().iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// 普通文件加密时，包里每个条目都要变成密文；旧格式的 content.xml 可能带着全部内容。
#[test]
fn encrypting_a_file_leaves_no_readable_entry_behind() {
    let content = sheet_json(r#"{"id":"r","title":"机密计划"}"#);
    let secrets: [(&str, &[u8]); 4] = [
        ("content.json", content.as_bytes()),
        ("content.xml", "<title>机密计划</title>".as_bytes()),
        ("notes/unknown.bin", "机密计划".as_bytes()),
        ("Thumbnails/thumbnail.png", "机密计划".as_bytes()),
    ];
    let opened = open(pack(&secrets)).unwrap();
    let doc = opened.document.unwrap();
    let bytes = opened.package.write_encrypted(&doc, "pw", None).unwrap();
    let locked = open(bytes.clone()).unwrap().package;
    for name in listed(&locked) {
        let raw = locked.entry_bytes(name).unwrap().unwrap();
        assert!(
            !String::from_utf8_lossy(&raw).contains("机密计划"),
            "{name} 还能直接读到内容"
        );
    }
    let unlocked = mm_format_xmind::open_with_password(bytes, "pw")
        .unwrap()
        .package;
    for (name, data) in &secrets[1..3] {
        assert_eq!(unlocked.entry_bytes(name).unwrap().as_deref(), Some(*data));
    }
}

/// 加密包里也可能有本来就没加密、不认识的条目，再保存或去掉密码都不能丢。
#[test]
fn unencrypted_entries_of_a_protected_file_are_kept() {
    let content = sheet_json(r#"{"id":"r","title":"标题"}"#);
    let opened = open(xmind(&content)).unwrap();
    let doc = opened.document.unwrap();
    let locked = opened.package.write_encrypted(&doc, "pw", None).unwrap();
    let source = open(locked).unwrap().package;
    let mut entries: Vec<(&str, Vec<u8>)> = listed(&source)
        .into_iter()
        .map(|n| (n, source.entry_bytes(n).unwrap().unwrap()))
        .collect();
    entries.push(("future/unknown.bin", b"keep me".to_vec()));
    let entries: Vec<(&str, &[u8])> = entries.iter().map(|(n, d)| (*n, d.as_slice())).collect();

    let opened = mm_format_xmind::open_with_password(pack(&entries), "pw").unwrap();
    let doc = opened.document.unwrap();
    let again = opened.package.write_encrypted(&doc, "pw", None).unwrap();
    let again = mm_format_xmind::open_with_password(again, "pw").unwrap();
    let plain = open(opened.package.write(&doc).unwrap()).unwrap();
    for (what, package) in [("再保存", again.package), ("去密码", plain.package)] {
        let kept = package.entry_bytes("future/unknown.bin").unwrap();
        assert_eq!(kept.as_deref(), Some(&b"keep me"[..]), "{what}");
    }
}

/// 填充校验有 1/256 的机会放过错误的密码，解出来的乱码也必须报成密码错误。
#[test]
fn a_wrong_password_never_opens_the_file() {
    let opened = open(xmind(&sheet_json(r#"{"id":"r","title":"标题"}"#))).unwrap();
    let doc = opened.document.unwrap();
    let locked = opened.package.write_encrypted(&doc, "pw", None).unwrap();
    for i in 0..600 {
        let result = mm_format_xmind::open_with_password(locked.clone(), &format!("wrong{i}"));
        assert!(
            matches!(result, Err(mm_format_xmind::FormatError::Crypto(_))),
            "wrong{i}"
        );
    }
}
