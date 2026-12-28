//! 0.19：一次保存全部、找回关闭的标签页、所在文件夹。
use super::*;

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ramo-tabs-{}-{name}", std::process::id()))
}

fn save_as(s: &mut Session, path: &std::path::Path) {
    let args = json!({ "path": path.display().to_string(), "overwrite": true });
    ok(s, "file.saveAs", args);
}

fn grow(s: &mut Session, title: &str) {
    let r = root(s, 0);
    ok(s, "topic.addChild", json!({ "parent": r, "title": title }));
}

/// F优55、F缺22：每份各存各的；被别处改过的那份不覆盖，也不拖累别的。
#[test]
fn save_all_reports_every_tab_separately() {
    let (a, b) = (temp("a.xmind"), temp("b.xmind"));
    let mut s = Session::blank_seeded(3);
    save_as(&mut s, &a);
    grow(&mut s, "甲");
    ok(&mut s, "file.newTab", json!({}));
    save_as(&mut s, &b);
    grow(&mut s, "乙");
    std::fs::write(&b, b"changed elsewhere").unwrap();
    ok(&mut s, "file.newTab", json!({}));
    grow(&mut s, "丙");

    let done = ok(&mut s, "file.saveAll", json!({}));
    assert_eq!(done["saved"][0]["index"], 0);
    assert_eq!(done["saved"].as_array().map(Vec::len), Some(1));
    assert_eq!(done["failed"][0]["index"], 1);
    assert!(
        done["failed"][0]["reason"]
            .as_str()
            .is_some_and(|r| !r.is_empty())
    );
    assert_eq!(done["unnamed"], json!([2]));
    assert_eq!(s.tab_index(), 2);
    let dirty: Vec<bool> = s.tabs().map(Session::is_dirty).collect();
    assert_eq!(dirty, vec![false, true, true]);
    assert!(tree(&mut Session::open(&a).unwrap(), 0).contains("甲"));
    assert_eq!(std::fs::read(&b).unwrap(), b"changed elsewhere");
}

/// F优90：存过盘的重新读文件；没保存就关掉的，内容和撤销都还在。
#[test]
fn closed_tabs_come_back_newest_first() {
    let a = temp("closed.xmind");
    let mut s = Session::blank_seeded(5);
    save_as(&mut s, &a);
    ok(&mut s, "file.newTab", json!({}));
    grow(&mut s, "没存过");
    ok(&mut s, "file.newTab", json!({}));
    // 从没动过的空白页关掉就算了，不占位置。
    ok(&mut s, "file.closeFile", json!({}));
    ok(
        &mut s,
        "window.tabMenu",
        json!({ "action": "close", "index": 0 }),
    );
    ok(&mut s, "file.closeFile", json!({ "discardChanges": true }));

    let list = ok(&mut s, "file.reopenClosed", json!({ "list": true }));
    assert_eq!(list["closed"].as_array().map(Vec::len), Some(2));
    let first = ok(&mut s, "file.reopenClosed", json!({}));
    assert_eq!(first["unsaved"], true);
    assert!(s.is_dirty() && tree(&mut s, 0).contains("没存过"));
    ok(&mut s, "edit.undo", json!({}));
    assert!(!tree(&mut s, 0).contains("没存过"));
    // 文件暂时不在（移动硬盘没插）：报错，但记录不丢，放回来还能打开。
    let away = temp("away.xmind");
    std::fs::rename(&a, &away).unwrap();
    assert!(run(&mut s, "file.reopenClosed", json!({})).is_err());
    std::fs::rename(&away, &a).unwrap();
    ok(&mut s, "file.reopenClosed", json!({}));
    assert_eq!(s.path(), Some(a.as_path()));
    let folder = ok(&mut s, "file.reveal", json!({}))["folder"].clone();
    assert_eq!(folder, json!(a.parent().unwrap().display().to_string()));
    assert!(run(&mut s, "file.reopenClosed", json!({})).is_err());
}
