//! 标题里部分文字的链接，存在主题扩展 `ramo.titleLinks`：
//! `{"links": [{"at": 3, "text": "官网", "url": "https://…"}]}`，`at` 是第几个字。
//! 只认标题中对应位置的文字，避免同名文字之间串链接。

use crate::numbers::extension;
use mm_model::Topic;
use serde_json::Value;
use std::ops::Range;

pub const TITLE_LINKS: &str = "ramo.titleLinks";

/// 数据来自外部文件时也必须检查，不能经由局部链接启动程序。
pub fn valid_title_url(url: &str) -> bool {
    ["http://", "https://", "mailto:"].iter().any(|prefix| {
        url.len() > prefix.len()
            && url
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    }) && !url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>'))
}

/// 每个链接盖住标题的第几个字到第几个字，以及网址。
/// 千枝自有扩展，未经原版确认。指向的文字被其他应用改过时，不猜它现在指向哪里。
pub fn title_links(topic: &Topic) -> Vec<(Range<usize>, &str)> {
    let Some(links) = extension(&topic.extra, TITLE_LINKS)
        .and_then(|c| c.get("links"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let title = topic.title_str();
    let mut end = 0;
    let mut chars = title.char_indices().peekable();
    links
        .iter()
        .filter_map(|link| {
            let text = link.get("text")?.as_str().filter(|t| !t.is_empty())?;
            let url = link.get("url")?.as_str().filter(|s| valid_title_url(s))?;
            let at = usize::try_from(link.get("at")?.as_u64()?).ok()?;
            if at < end {
                return None;
            }
            for _ in end..at {
                chars.next()?;
            }
            end = at;
            let (i, _) = *chars.peek()?;
            if !title[i..].starts_with(text) {
                return None;
            }
            for _ in text.chars() {
                chars.next()?;
                end += 1;
            }
            Some((at..end, url))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_external_file_cannot_enable_local_launches_from_title_text() {
        let mut t = Topic::new("a", Some("local".into()));
        for url in [
            "file:///tmp/a",
            "custom:app",
            "https://bad\nhost",
            "mailto:",
        ] {
            t.extra.insert("extensions".into(), json!([{"provider":TITLE_LINKS, "content":{"links":[{"at":0,"text":"local","url":url}]}}]));
            assert!(title_links(&t).is_empty(), "{url}");
        }
    }
}
