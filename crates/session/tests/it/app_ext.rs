use super::*;

#[test]
fn app_visibility_quit_keep_windows_and_close_all_windows() {
    let mut s = Session::blank_seeded(112);

    let h = ok(&mut s, "app.hide", json!({}));
    assert_eq!(h["hidden"], true);

    let ho = ok(&mut s, "app.hideOthers", json!({}));
    assert_eq!(ho["othersHidden"], true);

    ok(&mut s, "window.minimize", json!({}));
    let shown = ok(&mut s, "app.showAll", json!({}));
    assert_eq!(shown["hidden"], false);
    assert_eq!(shown["othersHidden"], false);
    assert_eq!(shown["minimized"], false);

    ok(&mut s, "file.newTab", json!({}));
    let r = root(&mut s, 0);
    add(&mut s, &r, "未保存节点");

    let qk = ok(&mut s, "app.quitKeepWindows", json!({}));
    assert_eq!(qk["keepWindows"], true);
    assert_eq!(qk["openTabs"], 2);
    assert_eq!(qk["needsConfirmation"], true);

    let blocked = ok(&mut s, "app.closeAllWindows", json!({}));
    assert_eq!(blocked["closed"], false);
    assert_eq!(blocked["needsConfirmation"], true);
    assert_eq!(blocked["dirtyTabs"], 1);
    assert_eq!(s.tabs().count(), 2);

    let closed = ok(
        &mut s,
        "app.closeAllWindows",
        json!({ "discardChanges": true }),
    );
    assert_eq!(closed["closed"], true);
    assert_eq!(closed["closedCount"], 2);
    assert_eq!(s.tabs().count(), 1);
    assert!(!s.is_dirty());
}
