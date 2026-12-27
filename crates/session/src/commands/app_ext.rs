//! 应用窗口显隐与退出命令：`app.hide`、`app.hideOthers`、`app.showAll`、
//! `app.quitKeepWindows`、`app.closeAllWindows`

use super::{Args, flag};
use crate::{CommandError, Session};
use serde_json::{Value, json};

const VISIBILITY_KEY: &str = "appVisibility";

fn read_visibility(session: &Session) -> (bool, bool) {
    let obj = session
        .preference(VISIBILITY_KEY)
        .and_then(Value::as_object);
    let hidden = obj
        .and_then(|m| m.get("hidden").and_then(Value::as_bool))
        .unwrap_or(false);
    let others_hidden = obj
        .and_then(|m| m.get("othersHidden").and_then(Value::as_bool))
        .unwrap_or(false);
    (hidden, others_hidden)
}

/// 6. `app.hide`：隐藏应用窗口。
pub(super) fn app_hide(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (_, others_hidden) = read_visibility(session);
    let hidden = flag(args, "enabled").unwrap_or(true);
    let state = json!({
        "hidden": hidden,
        "othersHidden": others_hidden,
    });
    session.set_preference(VISIBILITY_KEY, state.clone())?;
    let mut result = state;
    result["applied"] = json!(false);
    Ok(result)
}

/// 7. `app.hideOthers`：隐藏其他应用窗口。
pub(super) fn app_hide_others(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (hidden, _) = read_visibility(session);
    let others_hidden = flag(args, "enabled").unwrap_or(true);
    let state = json!({
        "hidden": hidden,
        "othersHidden": others_hidden,
    });
    session.set_preference(VISIBILITY_KEY, state.clone())?;
    let mut result = state;
    result["applied"] = json!(false);
    Ok(result)
}

/// 8. `app.showAll`：显示全部窗口并取消隐藏/最小化状态。
pub(super) fn app_show_all(session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    session.sync_minimized(false);
    let state = json!({
        "hidden": false,
        "othersHidden": false,
        "minimized": false,
        "tabs": session.tabs().count(),
    });
    session.set_preference(
        VISIBILITY_KEY,
        json!({ "hidden": false, "othersHidden": false }),
    )?;
    let mut result = state;
    result["applied"] = json!(false);
    Ok(result)
}

/// 9. `app.quitKeepWindows`：退出并保留当前打开窗口状态（下次启动恢复）。
pub(super) fn app_quit_keep_windows(
    session: &mut Session,
    _args: &Args,
) -> Result<Value, CommandError> {
    let open_tabs = session.tabs().count();
    let needs_confirmation = session.tabs().any(Session::is_dirty);
    session.set_preference("restoreWindowsOnLaunch", json!(true))?;
    Ok(json!({
        "keepWindows": true,
        "openTabs": open_tabs,
        "needsConfirmation": needs_confirmation,
        "quitRequested": false,
    }))
}

/// 10. `app.closeAllWindows`：关闭所有打开的窗口/标签页（存在未保存修改时须确认）。
pub(super) fn app_close_all_windows(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let discard = flag(args, "discardChanges") == Some(true);
    let dirty_tabs = session.tabs().filter(|t| t.is_dirty()).count();
    if dirty_tabs > 0 && !discard {
        return Ok(json!({
            "closed": false,
            "needsConfirmation": true,
            "dirtyTabs": dirty_tabs,
            "tabs": session.tabs().count(),
        }));
    }
    let total_before = session.tabs().count();
    while session.confirm_close_tab() {}
    session.close_last();
    Ok(json!({
        "closed": true,
        "closedCount": total_before,
        "needsConfirmation": false,
        "tabs": session.tabs().count(),
    }))
}
