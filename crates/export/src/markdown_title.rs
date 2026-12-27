//! 标题写成 Markdown：富文本写成行内记号，网页链接写成 `[标题](网址)`。
//! 写法和 `mm-import` 的行内解析对应，导出再导入不走样。

use crate::markdown::escape_inline;
use mm_model::Topic;
use serde_json::Value;

/// 待办写在标题最前面。没有安排成任务的返回空串。
pub(crate) fn checkbox(topic: &Topic) -> &'static str {
    let status = topic
        .extra
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
        .and_then(|e| e.pointer("/content/status")?.as_str());
    match status {
        Some("done") => "[x] ",
        Some("todo") => "[ ] ",
        _ => "",
    }
}

pub(crate) fn title(topic: &Topic) -> String {
    let plain = topic.title_str().replace(['\r', '\n'], " ");
    let runs = topic.extra.get("attributedTitle").and_then(Value::as_array);
    let whole: Option<String> = runs.and_then(|list| {
        let texts = list.iter().map(|r| r.get("text")?.as_str());
        texts.collect::<Option<Vec<_>>>().map(|t| t.concat())
    });
    let mut out = match runs {
        // 富文本和标题对不上时以标题为准。
        Some(list) if whole.as_deref() == Some(topic.title_str()) => list.iter().map(run).collect(),
        _ => escape(&plain),
    };
    for mark in ["[ ]", "[x]", "[X]"] {
        if out.starts_with(mark) {
            out.insert(0, '\\');
        }
    }
    let href = topic.extra.get("href").and_then(Value::as_str);
    match href.filter(|h| h.starts_with("http://") || h.starts_with("https://")) {
        // 网址里的括号和空格会让链接提前结束。
        Some(url) => {
            let url = url.replace('(', "%28").replace(')', "%29");
            format!("[{out}]({})", url.replace(' ', "%20"))
        }
        None => out,
    }
}

fn run(run: &Value) -> String {
    let text = run.get("text").and_then(Value::as_str).unwrap_or("");
    let text = text.replace(['\r', '\n'], " ");
    let is = |key: &str, value: &str| {
        let found = run.get(key).and_then(Value::as_str);
        found.is_some_and(|v| v.contains(value))
    };
    let core = text.trim();
    if core.is_empty() {
        return text;
    }
    let code = is("fo:font-family", "monospace") && !core.contains('`');
    let mut out = if code {
        format!("`{core}`")
    } else {
        escape(core)
    };
    for (key, value, mark) in [
        ("fo:text-decoration", "line-through", "~~"),
        ("fo:font-style", "italic", "*"),
        ("fo:font-weight", "bold", "**"),
    ] {
        if is(key, value) {
            out = format!("{mark}{out}{mark}");
        }
    }
    // 记号要紧贴文字，两头的空格放到外面。
    let lead = text.len() - text.trim_start().len();
    let tail = text.trim_end().len();
    format!("{}{out}{}", &text[..lead], &text[tail..])
}

/// 普通文字里会被当成行内记号的字符前加反斜杠。两边都是空格的星号之类不会被误认，不动它。
fn escape(text: &str) -> String {
    let text = escape_inline(text);
    let chars: Vec<char> = text.chars().collect();
    let count = |c: char| chars.iter().filter(|&&x| x == c).count();
    let links = text.contains("](");
    let mut out = String::with_capacity(text.len());
    let mut skip = false;
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let after = chars.get(i + 1).copied();
        let gap = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let risky = match c {
            '*' => count(c) > 1 && !(gap(before) && gap(after)),
            '_' => count(c) > 1 && !(gap(before) && gap(after)) && !(word(before) && word(after)),
            '~' | '=' => count(c) > 3 && (before == Some(c) || after == Some(c)),
            '`' => count(c) > 1,
            '[' => links,
            '<' => ["http", "mailto"].iter().any(|p| {
                let rest: String = chars[i + 1..].iter().take(6).collect();
                rest.to_ascii_lowercase().starts_with(p)
            }),
            _ => false,
        };
        // `escape_inline` 已经写出的反斜杠和它后面的字是一对，不再动。
        if risky && !skip {
            out.push('\\');
        }
        skip = c == '\\' && !skip;
        out.push(c);
    }
    out
}
