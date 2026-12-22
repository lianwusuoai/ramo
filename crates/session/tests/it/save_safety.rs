//! 保存已有文件时不能损坏文件之外的东西：软链接、权限和扩展属性。
#![cfg(unix)]

use super::*;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;

fn edited(path: &str) -> Session {
    let mut s = Session::blank();
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let r = root(&mut s, 0);
    add(&mut s, &r, "新内容");
    s
}

#[test]
fn saving_through_a_symlink_updates_the_real_file_and_keeps_the_link() {
    let dir = TempDir::new("save-symlink");
    fs::create_dir(dir.path("real")).unwrap();
    let real = dir.path("real/map.xmind");
    let link = dir.path("link.xmind");
    ok(
        &mut Session::blank(),
        "file.saveAs",
        json!({ "path": real }),
    );
    symlink("real/map.xmind", &link).unwrap();

    let mut s = Session::open(std::path::Path::new(&link)).unwrap();
    let r = root(&mut s, 0);
    add(&mut s, &r, "新内容");
    ok(&mut s, "file.save", json!({}));

    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let mut again = Session::open(std::path::Path::new(&real)).unwrap();
    id(&mut again, "新内容");
    // 临时文件写在真正的文件旁边，两个目录都不能有残留。
    assert_eq!(fs::read_dir(dir.path("real")).unwrap().count(), 1);

    // 存过一次之后还能接着存，不会误报「文件被外部改动」。
    add(&mut s, &r, "第二次");
    ok(&mut s, "file.save", json!({}));
}

#[test]
fn saving_keeps_the_file_mode() {
    let dir = TempDir::new("save-mode");
    let path = dir.path("private.xmind");
    let mut s = edited(&path);
    for mode in [0o600, 0o640, 0o444] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        let r = root(&mut s, 0);
        add(&mut s, &r, &format!("权限 {mode:o}"));
        ok(&mut s, "file.save", json!({}));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, mode);
    }
}

#[test]
fn saving_keeps_extended_attributes() {
    let dir = TempDir::new("save-xattr");
    let path = dir.path("tagged.xmind");
    let mut s = edited(&path);
    // 有的文件系统不支持用户扩展属性，那里没有可保留的东西。
    if let Err(e) = xattr::set(&path, "user.ramo.test", b"tag") {
        eprintln!("跳过：此处不支持扩展属性（{e}）");
        return;
    }
    ok(&mut s, "file.save", json!({}));
    assert_eq!(
        xattr::get(&path, "user.ramo.test").unwrap().as_deref(),
        Some(b"tag".as_slice())
    );
}

/// 自动存回很频繁，不能几分钟就把旧版本挤掉；手动保存仍然每次都留。
#[test]
fn auto_save_keeps_history_sparse_and_isolates_failures() {
    let dir = TempDir::new("auto-save-history");
    let mut s = Session::blank();
    s.load_preferences(std::path::PathBuf::from(dir.path("prefs/preferences.json")))
        .unwrap();
    assert!(!s.auto_save() && s.auto_save_unasked());
    ok(&mut s, "pref.autoSave", json!({"enabled": true}));
    assert!(s.auto_save() && !s.auto_save_unasked());

    let (a, b) = (dir.path("a.xmind"), dir.path("b.xmind"));
    ok(&mut s, "file.saveAs", json!({"path": a}));
    let r = root(&mut s, 0);
    for i in 0..5 {
        add(&mut s, &r, &format!("自动 {i}"));
        assert_eq!(s.auto_save_now().saved, 1);
    }
    let count = |s: &mut Session| ok(s, "file.localHistory", json!({}))["count"].clone();
    assert_eq!(count(&mut s), 1);
    add(&mut s, &r, "手动");
    ok(&mut s, "file.save", json!({}));
    assert_eq!(count(&mut s), 2);

    // 两个标签页，一份在别处被改过：另一份照样存。
    add(&mut s, &r, "A 的新内容");
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.saveAs", json!({"path": b}));
    let r = root(&mut s, 0);
    add(&mut s, &r, "B 的新内容");
    let mut other = Session::open(std::path::Path::new(&a)).unwrap();
    let r = root(&mut other, 0);
    add(&mut other, &r, "别处");
    ok(&mut other, "file.save", json!({}));
    let done = s.auto_save_now();
    assert_eq!((done.saved, done.failed.len()), (1, 1));
    assert!(matches!(
        done.failed[0].1,
        mm_session::CommandError::Conflict(_)
    ));

    ok(&mut s, "file.newTab", json!({"activateIndex": 0}));
    assert_eq!(ok(&mut s, "file.diskState", json!({}))["state"], "changed");
    assert!(
        run(&mut s, "file.reload", json!({})).is_err(),
        "有修改要先确认"
    );
    ok(&mut s, "file.reload", json!({"discardChanges": true}));
    id(&mut s, "别处");
    assert_eq!(ok(&mut s, "file.diskState", json!({}))["state"], "same");
}

/// 别的工具写出的标题可能是数字。改了名，新标题盖住旧值，必须存得下去。
#[test]
fn a_field_of_the_wrong_type_can_be_overwritten_and_saved() {
    let dir = TempDir::new("wrong-type");
    let mut s = from_content(
        r#"[{"id":"s","title":7,"rootTopic":{"id":"r","title":2026,"structureClass":3,"branch":1,
            "children":{"attached":[{"id":"a","title":{},"branch":[]}]}}}]"#,
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": "r", "title": "年报"}),
    );
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": "a", "title": "一月"}),
    );
    ok(
        &mut s,
        "structure.set",
        json!({"topic": "r", "structure": "org.xmind.ui.logic.right"}),
    );
    ok(&mut s, "sheet.rename", json!({"sheet": "s", "title": "页"}));
    let to = dir.path("named.xmind");
    ok(&mut s, "file.saveAs", json!({"path": to}));
    let back = Session::open(Path::new(&to)).unwrap();
    assert_eq!(back.doc().sheets()[0].title.as_deref(), Some("页"));
    assert!(back.doc().content_eq(s.doc()));
}

/// 文件名快到系统上限（255 字节，汉字约 85 个）时，也要能新建、覆盖、留历史版本。
#[test]
fn a_very_long_file_name_can_still_be_saved() {
    let dir = TempDir::new("long-name");
    let path = dir.path(&format!("{}.xmind", "很长的名字".repeat(16)));
    let mut s = edited(&path);
    ok(&mut s, "file.save", json!({}));
    let r = root(&mut s, 0);
    add(&mut s, &r, "再改");
    ok(&mut s, "file.save", json!({}));
    assert!(
        Session::open(Path::new(&path))
            .unwrap()
            .doc()
            .content_eq(s.doc())
    );
}

/// 存不成的时候：磁盘上的旧文件一个字节不动，改动还在、还算没存，能另存到别处。
#[test]
fn a_failed_save_keeps_the_old_file_and_the_edits() {
    let dir = TempDir::new("failed-save");
    fs::create_dir_all(dir.path("in")).unwrap();
    let path = dir.path("in/map.xmind");
    let mut s = edited(&path);
    let old = fs::read(&path).unwrap();
    fs::set_permissions(dir.path("in"), fs::Permissions::from_mode(0o555)).unwrap();
    let refused = run(&mut s, "file.save", json!({}));
    fs::set_permissions(dir.path("in"), fs::Permissions::from_mode(0o755)).unwrap();
    // 以管理员身份跑测试时拦不住写入，这一段就没有意义。
    if refused.is_err() {
        assert_eq!(fs::read(&path).unwrap(), old);
        assert!(s.is_dirty());
        assert_eq!(
            fs::read_dir(dir.path("in")).unwrap().count(),
            1,
            "留下了临时文件"
        );
    }
    // 整个文件夹被挪走。
    fs::rename(dir.path("in"), dir.path("gone")).unwrap();
    add_one(&mut s);
    assert!(run(&mut s, "file.save", json!({})).is_err());
    assert!(s.is_dirty());
    let other = dir.path("other.xmind");
    ok(&mut s, "file.saveAs", json!({"path": other}));
    assert!(!s.is_dirty());
}

fn add_one(s: &mut Session) {
    let r = root(s, 0);
    add(s, &r, "又一个");
}

/// 自建的主题和教过的词都存在设置里。存多了，别的设置也要照样能改。
#[test]
fn settings_have_room_for_many_custom_themes() {
    let dir = TempDir::new("many-themes");
    let mut s = Session::open(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap();
    s.load_preferences(dir.path("preferences.json").into())
        .unwrap();
    for i in 0..60 {
        ok(
            &mut s,
            "theme.createFromCurrent",
            json!({"name": format!("主题 {i}")}),
        );
    }
    ok(&mut s, "pref.appearance", json!({"mode": "dark"}));
    let size = fs::metadata(dir.path("preferences.json")).unwrap().len();
    assert!(size > 64 * 1024, "造得不够多，测不出上限：{size}");
}
