//! Mermaid mindmap 缩进树子集。只接受文本和基本形状。
use crate::{Builder, ImportError, Outline, decode};
fn invalid() -> ImportError {
    ImportError::Malformed("需要 mindmap 缩进树，每行一个主题，暂不支持图标、样式或多根".into())
}
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '#' || !it.peek().is_some_and(char::is_ascii_digit) {
            out.push(c);
            continue;
        }
        let mut code = String::new();
        while code.len() < 7 && it.peek().is_some_and(char::is_ascii_digit) {
            if let Some(n) = it.next() {
                code.push(n)
            }
        }
        if it.peek() == Some(&';')
            && let Some(sym) = code.parse::<u32>().ok().and_then(char::from_u32)
        {
            it.next();
            out.push(sym);
        } else {
            out.push('#');
            out.push_str(&code);
        }
    }
    out
}
fn label(line: &str) -> Result<String, ImportError> {
    if line.starts_with("::") || line.contains(":::") || line.starts_with("%%{") {
        return Err(invalid());
    }
    let mut title = line;
    if let Some(at) = line.find(['[', '(', '{']) {
        let id = &line[..at];
        if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            let shape = &line[at..];
            for (pre, post) in [
                ("((", "))"),
                ("([", "])"),
                ("{{", "}}"),
                ("[", "]"),
                ("(", ")"),
            ] {
                if let Some(t) = shape.strip_prefix(pre).and_then(|v| v.strip_suffix(post)) {
                    title = t;
                    break;
                }
            }
            if title == line {
                return Err(invalid());
            }
        }
    }
    let t = title
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(title);
    Ok(unescape(t))
}
pub fn parse(bytes: &[u8], fallback: &str) -> Result<Outline, ImportError> {
    let mut lines = decode(bytes)?.lines().filter(|l| {
        !l.trim().is_empty()
            && (!l.trim_start().starts_with("%%") || l.trim_start().starts_with("%%{"))
    });
    if lines.next().map(str::trim) != Some("mindmap") {
        return Err(invalid());
    }
    let mut builder = Builder::new();
    let mut stack = Vec::<(usize, usize)>::new();
    let mut last = None;
    for line in lines {
        let content = line.trim_start_matches(' ');
        if content.starts_with(char::is_whitespace) {
            return Err(invalid());
        }
        let level = line.len() - content.len();
        let mut equal = false;
        while let Some(&(indent, _)) = stack.last() {
            if indent < level {
                break;
            }
            equal = indent == level;
            stack.pop();
        }
        if let Some(previous) = last
            && (stack.is_empty() || (level < previous && !equal))
        {
            return Err(invalid());
        }
        let parent = stack.last().map_or(0, |v| v.1);
        let id = builder.push(parent, label(content.trim_end())?)?;
        stack.push((level, id));
        last = Some(level);
    }
    if stack.is_empty() {
        return Err(invalid());
    }
    Ok(builder.finish(None, fallback))
}
