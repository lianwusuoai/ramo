//! 宽松的 HTML 切分：只分出标签和文字，标签配不上、写错都不报错。

/// 一个标签或一段文字。
pub(crate) enum Token<'a> {
    Open(String, &'a str),
    Close(String),
    Text(&'a str),
}

/// 这些标签里的内容不是给人看的，整段跳过。
const HIDDEN: [&str; 7] = [
    "script", "style", "noscript", "template", "svg", "iframe", "title",
];
/// 为没写完的标签最多白找多少字节，免得恶意内容越找越慢。
const WASTE: usize = 32 << 20;

pub(crate) struct Tokens<'a> {
    rest: &'a str,
    wasted: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(html: &'a str) -> Self {
        Self {
            rest: html,
            wasted: 0,
        }
    }

    /// 跳到 `</name>` 之后。没有收尾标签时跳过全部。
    fn skip_to_close(&mut self, name: &str) {
        let mut from = 0;
        while let Some(at) = self.rest[from..].find("</") {
            let at = from + at;
            let tail = &self.rest[at + 2..];
            let same = tail.get(..name.len());
            if same.is_some_and(|t| t.eq_ignore_ascii_case(name)) {
                let end = tail.find('>').map_or(tail.len(), |i| i + 1);
                self.rest = &tail[end..];
                return;
            }
            from = at + 2;
        }
        self.rest = "";
    }

    fn skip_past(&mut self, needle: &str) {
        let end = self.rest.find(needle).map(|i| i + needle.len());
        self.rest = &self.rest[end.unwrap_or(self.rest.len())..];
    }
}

/// 标签在哪里结束。引号里的 `>` 不算。
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in tag.char_indices() {
        match (quote, c) {
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let start = self.rest.find('<').unwrap_or(self.rest.len());
            if start > 0 {
                let (text, rest) = self.rest.split_at(start);
                self.rest = rest;
                return Some(Token::Text(text));
            }
            if self.rest.starts_with("<!--") {
                self.skip_past("-->");
                continue;
            }
            // Word 把项目符号写在这样一段里，层级另有标记，符号本身不要。
            if self.rest.starts_with("<![if !supportLists]>") {
                self.skip_past("<![endif]>");
                continue;
            }
            let inner = &self.rest[1..];
            let named = inner.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
            let looked = named && self.wasted < WASTE;
            let Some(end) = looked.then(|| tag_end(inner)).flatten() else {
                self.wasted += if looked { inner.len() } else { 0 };
                // 单独的小于号。
                let (text, rest) = self.rest.split_at(1);
                self.rest = rest;
                return Some(Token::Text(text));
            };
            let body = &inner[..end];
            self.rest = &inner[end + 1..];
            let closing = body.starts_with('/');
            let body = body.trim_start_matches('/');
            let cut = body
                .find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(body.len());
            let name = body[..cut].to_ascii_lowercase();
            if name.starts_with(['!', '?']) || name.is_empty() {
                continue;
            }
            if closing {
                return Some(Token::Close(name));
            }
            if HIDDEN.contains(&name.as_str()) {
                if !body.ends_with('/') {
                    self.skip_to_close(&name);
                }
                continue;
            }
            return Some(Token::Open(name, &body[cut..]));
        }
    }
}

/// 取标签上的一个属性，字符实体已还原。
pub(crate) fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        if rest.is_empty() {
            return None;
        }
        let key = &rest[..end];
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(tail) = rest.strip_prefix('=') {
            let tail = tail.trim_start();
            let quote = tail.chars().next().filter(|c| matches!(c, '"' | '\''));
            let body = &tail[quote.map_or(0, char::len_utf8)..];
            let stop = match quote {
                Some(q) => body.find(q),
                None => body.find(char::is_whitespace),
            };
            value = &body[..stop.unwrap_or(body.len())];
            rest = &body[(value.len() + quote.map_or(0, char::len_utf8)).min(body.len())..];
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(decode(value));
        }
    }
}

/// 还原字符实体。不认识的原样留下。
pub(crate) fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let end = tail.bytes().take(12).position(|b| b == b';');
        match end.and_then(|end| Some((entity(&tail[..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| *c != '\0');
    }
    const NAMES: [(&str, char); 22] = [
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", ' '),
        ("mdash", '—'),
        ("ndash", '–'),
        ("hellip", '…'),
        ("middot", '·'),
        ("bull", '•'),
        ("lsquo", '‘'),
        ("rsquo", '’'),
        ("ldquo", '“'),
        ("rdquo", '”'),
        ("copy", '©'),
        ("reg", '®'),
        ("trade", '™'),
        ("times", '×'),
        ("laquo", '«'),
        ("raquo", '»'),
        ("euro", '€'),
    ];
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}
