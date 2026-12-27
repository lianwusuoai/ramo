//! 在一行 Markdown 里认出链接。

use crate::inline::REACH;

type Link = (usize, usize, String);

/// `[文字](网址)` 从 `at` 开始时，返回文字的结尾、整体的结尾和网址；
/// 不是链接时返回白走了多少步。`budget` 用完就不找了，返回 `None`。
pub(crate) fn target(chars: &[char], at: usize, budget: usize) -> Option<Result<Link, usize>> {
    if budget == 0 {
        return None;
    }
    let limit = chars.len().min(at + REACH);
    let (mut end, mut depth) = (at, 0usize);
    while end < limit {
        match chars[end] {
            '\\' => end += 1,
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            break;
        }
        end += 1;
    }
    if chars.get(end) != Some(&']') || chars.get(end + 1) != Some(&'(') {
        return Some(Err(end - at));
    }
    // 网址里可以有成对的括号。
    let (start, mut close, mut depth) = (end + 2, end + 2, 0usize);
    loop {
        match chars.get(close).filter(|_| close < limit) {
            None => return Some(Err(close - at)),
            Some('(') => depth += 1,
            Some(')') if depth == 0 => break,
            Some(')') => depth -= 1,
            _ => {}
        }
        close += 1;
    }
    let inner: String = chars[start..close].iter().collect();
    // 网址后面可以带引号里的说明文字。
    let url = inner.split_whitespace().next().unwrap_or("");
    let url = url.trim_start_matches('<').trim_end_matches('>');
    Some(Ok((end, close + 1, url.to_owned())))
}

/// `<https://…>`：返回网址和占多少个字。
pub(crate) fn autolink(chars: &[char], at: usize) -> Option<(String, usize)> {
    let inner = chars.get(at + 1..chars.len().min(at + REACH))?;
    let end = inner.iter().position(|&c| c == '>' || c.is_whitespace())?;
    let url: String = inner[..end].iter().collect();
    (inner[end] == '>' && crate::is_web_link(&url)).then_some((url, end + 2))
}
