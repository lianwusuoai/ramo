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
    let mut out = String::new();
    let mut at = 0;
    let links = mm_layout::title_links(topic);
    let mut pending = links.iter().peekable();
    // 样式与链接可以各自分段。每次只推进到下一个边界，不重复扫描长标题。
    let mut emit = |text: &str, props: &Value| {
        let mut start = 0;
        for (byte, ch) in text.char_indices() {
            if let Some((range, _)) = pending.peek()
                && range.start == at
            {
                out.push_str(&run(&text[start..byte], props));
                out.push('[');
                start = byte;
            }
            at += 1;
            if let Some((range, url)) = pending.peek()
                && range.end == at
            {
                let end = byte + ch.len_utf8();
                out.push_str(&run(&text[start..end], props));
                out.push_str("](");
                out.push_str(&address(url));
                out.push(')');
                pending.next();
                start = end;
            }
        }
        out.push_str(&run(&text[start..], props));
    };
    if let Some(list) = runs.filter(|_| whole.as_deref() == Some(topic.title_str())) {
        for part in list {
            emit(part["text"].as_str().unwrap_or_default(), part);
        }
    } else if links.is_empty() {
        out = escape(&plain);
    } else {
        emit(&plain, &Value::Null);
    }
    for mark in ["[ ]", "[x]", "[X]"] {
        if out.starts_with(mark) {
            out.insert(0, '\\');
        }
    }
    let href = topic.extra.get("href").and_then(Value::as_str);
    if let Some(url) = href.filter(|h| mm_layout::valid_title_url(h)) {
        if links.is_empty() {
            return format!("[{out}]({})", address(url));
        }
        // Markdown 不能嵌套链接。两种同时存在时，把整题网址单列在后面。
        out.push_str(&format!(" <{}>", address(url)));
    }
    out
}

fn address(url: &str) -> String {
    url.replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20")
}

fn run(text: &str, run: &Value) -> String {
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
        if is(key, value)
            || (key == "fo:font-weight"
                && run[key]
                    .as_str()
                    .and_then(|s| s.parse::<u16>().ok())
                    .is_some_and(|w| w >= 600))
        {
            out = format!("{mark}{out}{mark}");
        }
    }
    if run
        .get("fo:background-color")
        .and_then(Value::as_str)
        .is_some()
    {
        out = format!("=={out}==");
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
    let mut counts = [0usize; 128];
    for &c in &chars {
        if c.is_ascii() {
            counts[c as usize] += 1;
        }
    }
    let count = |c: char| counts[c as usize];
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
