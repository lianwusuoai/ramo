//! 标签页整体的操作：一次保存全部、找回刚关闭的标签页、当前文件在哪个文件夹。

use super::{Args, CommandError, flag, index};
use crate::{ClosedTab, Session};
use serde_json::{Value, json};

/// `file.saveAll`：每份各存各的，一份失败不影响别的；结果逐份列出，存完再读一遍磁盘核对。
pub(super) fn save_all(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let current = session.tab_index();
    let result = save_each(session);
    // 成没成都回到原来那一页。
    session.activate_tab(current)?;
    result
}

fn save_each(session: &mut Session) -> Result<Value, CommandError> {
    let (mut saved, mut failed, mut unnamed) = (Vec::new(), Vec::new(), Vec::new());
    for index in 0..session.tabs().count() {
        // 切过去再存：偏好、最近文件这些跟着窗口走的数据只在当前页上。
        session.activate_tab(index)?;
        if !session.is_dirty() {
            continue;
        }
        let Some(path) = session.path().map(std::path::Path::to_path_buf) else {
            unnamed.push(index);
            continue;
        };
        let shown = path.display().to_string();
        let result = session.save_to(&path, true).and_then(|_| {
            let on_disk = std::fs::read(&path)?;
            match Some(on_disk.as_slice()) == session.package().source() {
                true => Ok(()),
                false => Err(CommandError::VerifyFailed),
            }
        });
        match result {
            Ok(()) => saved.push(json!({ "index": index, "path": shown })),
            Err(e) => {
                failed.push(json!({ "index": index, "path": shown, "reason": e.to_string() }));
            }
        }
    }
    Ok(json!({ "saved": saved, "failed": failed, "unnamed": unnamed }))
}

/// `file.reopenClosed`：在新标签页里打开最近关闭的那一页。没保存就关掉的，内容也还在。
pub(super) fn reopen_closed(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "list") == Some(true) {
        let names: Vec<_> = session.closed_tabs().map(ClosedTab::name).collect();
        return Ok(json!({ "closed": names }));
    }
    // 文件一时打不开（移动硬盘没插、网络盘断开）时先报错，记录留着，下次还能再试。
    let at = index(args, "index").unwrap_or(0);
    let reread = match session.closed_tabs().nth(at) {
        None => return Err(CommandError::BadArgs("没有刚关闭的标签页".into())),
        Some(ClosedTab::Unsaved(_)) => None,
        Some(ClosedTab::Saved(path)) => {
            let path = path.clone();
            match session.tabs().position(|t| t.path() == Some(&path)) {
                Some(index) => Some(Err(index)),
                None => Some(Ok(Session::open(&path)?)),
            }
        }
    };
    let Some(closed) = session.take_closed_tab(at) else {
        return Err(CommandError::BadArgs("没有刚关闭的标签页".into()));
    };
    let name = closed.name();
    let unsaved = matches!(closed, ClosedTab::Unsaved(_));
    match (closed, reread) {
        (ClosedTab::Unsaved(tab), _) => session.push_tab(*tab),
        (_, Some(Ok(tab))) => session.push_tab(tab),
        (_, Some(Err(index))) => session.activate_tab(index)?,
        (_, None) => {}
    }
    Ok(json!({
        "name": name,
        "unsaved": unsaved,
        "active": session.tab_index(),
        "remaining": session.closed_tabs().count(),
    }))
}

/// `file.reveal`：当前文件的位置。窗口版会打开所在文件夹并选中它。
pub(super) fn reveal(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let path = session
        .path()
        .ok_or_else(|| CommandError::BadArgs("还没有保存过，没有所在文件夹".into()))?;
    Ok(json!({
        "path": path.display().to_string(),
        "folder": path.parent().map(|p| p.display().to_string()),
    }))
}
