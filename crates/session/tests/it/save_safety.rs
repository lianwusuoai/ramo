//! 保存已有文件时不能损坏文件之外的东西：软链接、权限和扩展属性。
#![cfg(unix)]

use super::*;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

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
