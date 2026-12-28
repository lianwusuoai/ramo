//! 主页「我的导图」：钉住的在前，最近的在后。
use super::*;
use serde_json::json;

#[test]
fn pinned_maps_come_first_and_survive_a_moved_file() {
    let dir = TempDir::new("home-maps");
    let paths: Vec<String> = ["甲", "乙", "丙"]
        .iter()
        .map(|name| {
            let path = dir.path(&format!("{name}.xmind"));
            let mut s = Session::blank();
            ok(&mut s, "file.saveAs", json!({"path": path}));
            path
        })
        .collect();
    let mut s = Session::blank();
    assert!(
        run(&mut s, "home.pin", json!({})).is_err(),
        "没存过的不能钉"
    );
    for path in &paths {
        ok(&mut s, "file.open", json!({"path": path}));
    }
    let titles = |s: &mut Session| -> Vec<(String, bool, bool)> {
        let maps = ok(s, "home.maps", json!({}))["maps"].clone();
        let row = |m: &serde_json::Value| {
            let title = m["title"].as_str().unwrap().to_string();
            (title, m["pinned"] == true, m["missing"] == true)
        };
        maps.as_array().unwrap().iter().map(row).collect()
    };
    let named = |t: &str, pinned, missing| (t.to_string(), pinned, missing);
    ok(&mut s, "home.pin", json!({"path": paths[0]}));
    assert_eq!(titles(&mut s)[0], named("甲", true, false));
    assert_eq!(titles(&mut s).len(), 3, "钉住的不在最近里重复");
    std::fs::remove_file(&paths[0]).unwrap();
    assert_eq!(titles(&mut s)[0], named("甲", true, true));
    assert!(!s.is_dirty());
    // 文件没了也能取下来。
    ok(
        &mut s,
        "home.pin",
        json!({"path": paths[0], "enabled": false}),
    );
    assert!(!titles(&mut s)[0].1);
    assert!(run(&mut s, "home.pin", json!({"path": paths[0]})).is_err());
}
