//! 检查更新：访问一次本项目的发布页接口。用户点「检查更新」时查，桌面启动时也会自动查，
//! 每天最多一次，可以关掉。请求不带任何用户信息，也不会自动下载或安装。

use super::Args;
use crate::{CommandError, Session};
use serde_json::{Value, json};

const LATEST: &str = "https://api.github.com/repos/wang5333/ramo/releases/latest";
const PAGE: &str = "https://github.com/wang5333/ramo/releases";

/// 问一次最新版本。会等网络，窗口里要放到后台线程调用。
pub fn latest_release() -> Result<Value, CommandError> {
    let reply = super::link_fetch::http_get(LATEST, 8000)?;
    if reply.status != 200 {
        return Err(CommandError::Io(format!(
            "发布页返回 {}，请稍后再试",
            reply.status
        )));
    }
    let release: Value = serde_json::from_slice(&reply.body)
        .map_err(|_| CommandError::Io("发布页的回复看不懂，请稍后再试".into()))?;
    compare(env!("CARGO_PKG_VERSION"), &release)
}

/// 版本号按数字逐段比较，缺的段当 0：`0.16` 和 `0.16.0` 是同一版。
fn parts(version: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let version = version.trim().trim_start_matches(['v', 'V']);
    for (i, part) in version.split('.').enumerate() {
        *out.get_mut(i)? = part.parse().ok()?;
    }
    Some(out)
}

fn compare(current: &str, release: &Value) -> Result<Value, CommandError> {
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let (Some(latest), Some(mine)) = (parts(tag), parts(current)) else {
        return Err(CommandError::Io(format!("认不出最新版本号「{tag}」")));
    };
    // 只认本项目自己的发布页，别的地址一律换成固定地址。
    let url = release["html_url"]
        .as_str()
        .filter(|u| {
            u.strip_prefix(PAGE)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .unwrap_or(PAGE);
    Ok(json!({
        "current": current,
        "latest": tag.trim_start_matches(['v', 'V']),
        "newer": latest > mine,
        "url": url,
    }))
}

/// 自动检查的开关，和「跳过这一版」。
pub(super) fn reminder(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = super::flag(args, "enabled");
    match super::text(args, "skip") {
        Some(version) if parts(version).is_none() => {
            return Err(CommandError::BadArgs(format!(
                "{version} 不是有效的版本号（如 0.17）"
            )));
        }
        Some(version) => s.set_preference("skippedUpdate", json!(version))?,
        None => {}
    }
    if enabled.is_some() || !args.contains_key("skip") {
        let enabled = enabled.unwrap_or_else(|| !s.update_reminder());
        s.set_preference("updateReminder", json!(enabled))?;
    }
    Ok(json!({"enabled": s.update_reminder(), "skipped": s.skipped_update()}))
}

pub(super) fn check(_: &mut Session, _: &Args) -> Result<Value, CommandError> {
    latest_release()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_and_links_stay_on_the_release_page() {
        let ask = |mine: &str, tag: &str, url: &str| {
            compare(mine, &json!({"tag_name": tag, "html_url": url}))
        };
        let new = ask(
            "0.16.0",
            "v0.17",
            "https://github.com/wang5333/ramo/releases/tag/0.17",
        );
        let new = new.unwrap();
        assert_eq!(new["newer"], true);
        assert_eq!(new["latest"], "0.17");
        assert!(new["url"].as_str().unwrap().ends_with("/tag/0.17"));
        assert_eq!(ask("0.16.0", "0.16", "").unwrap()["newer"], false);
        assert_eq!(ask("0.9.0", "0.10", "").unwrap()["newer"], true);
        assert_eq!(ask("0.17.0", "0.16.9", "").unwrap()["newer"], false);
        for fake in [
            "https://example.com/x",
            "https://github.com/wang5333/ramo/releases.evil",
        ] {
            assert_eq!(ask("0.16.0", "0.17", fake).unwrap()["url"], PAGE);
        }
        assert!(ask("0.16.0", "最新", "").is_err());
    }
}
