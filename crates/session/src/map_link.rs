//! 导图互联：主题链接到另一份导图，可以指到里面的某个主题。
//!
//! 链接本身是普通的文件链接（`href` 是 `file:///…/另一份.xmind`），别的软件点开至少能打开
//! 那份文件。指到哪个主题记在主题扩展 `ramo.mapLink`：
//! `{"href": "file:///…", "topic": "<主题 ID>", "title": "<当时的标题>", "near": "../另一份.xmind"}`。
//! `href` 和主题现在的链接不一样时，说明链接被换过，这份记录作废。`near` 是相对路径，
//! 整个文件夹挪了地方还找得到。原版另存后扩展还在不在，未经原版确认。

use mm_model::Extra;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

pub const MAP_LINK: &str = "ramo.mapLink";

/// 链接指向的导图和里面的主题。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapLink {
    pub path: PathBuf,
    pub topic: Option<String>,
    /// 做链接时那个主题的标题。
    pub title: Option<String>,
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `file:` 链接里的路径。`file:///路径`、`file://localhost/路径`、`file:相对路径` 都有人写。
pub fn file_path(href: &str) -> Option<PathBuf> {
    let scheme = href.get(..5)?;
    if !scheme.eq_ignore_ascii_case("file:") {
        return None;
    }
    let rest = percent_decode(&href[5..]);
    let rest = rest.strip_prefix("//localhost").unwrap_or(&rest);
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let drive = rest.strip_prefix('/').filter(|r| r.get(1..2) == Some(":"));
    Some(PathBuf::from(drive.unwrap_or(rest)))
}

fn is_map(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xmind"))
}

/// 这个主题链接到哪份导图。`base` 是它自己的文件所在的文件夹。
pub fn of(extra: &Extra, base: Option<&Path>) -> Option<MapLink> {
    let href = extra.get("href")?.as_str()?;
    let mut path = file_path(href).filter(|p| is_map(p))?;
    // 网络共享路径会把系统登录信息发给对方，碰都不碰。
    let text = path.to_string_lossy();
    if text.starts_with("\\\\") || text.starts_with("//") {
        return None;
    }
    if path.is_relative() {
        path = base?.join(path);
    }
    let note = mm_layout::numbers::extension(extra, MAP_LINK)
        .filter(|n| n.get("href").and_then(Value::as_str) == Some(href));
    let part = |key: &str| note?.get(key)?.as_str().map(str::to_owned);
    if let (Some(near), Some(base)) = (part("near"), base)
        && !path.exists()
        && Path::new(&near).is_relative()
        && !near.starts_with(['/', '\\'])
    {
        let moved = base.join(&near);
        if is_map(&moved) && moved.exists() {
            path = moved;
        }
    }
    Some(MapLink {
        path,
        topic: part("topic"),
        title: part("title"),
    })
}

/// 从文件夹 `from` 到 `to` 的相对路径。不在同一个盘上时没有。
pub(crate) fn relative(from: &Path, to: &Path) -> Option<String> {
    let from: Vec<Component> = from.components().collect();
    let to: Vec<Component> = to.components().collect();
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if same == 0 {
        return None;
    }
    let mut parts = vec!["..".to_owned(); from.len() - same];
    for part in &to[same..] {
        parts.push(part.as_os_str().to_str()?.to_owned());
    }
    Some(parts.join("/"))
}

/// 两条路径是不是同一个文件。
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || std::fs::canonicalize(a).is_ok_and(|a| std::fs::canonicalize(b).is_ok_and(|b| a == b))
}
