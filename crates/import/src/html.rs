//! 从网页、Word、在线文档复制来的 HTML：标题和列表变成层级，段落成为主题，
//! 粗体、斜体、删除线、代码和链接保留。规则为本软件自定。

use crate::html_token::{Token, Tokens, attribute};
use crate::{Builder, ImportError, MAX_INPUT_BYTES, Outline, Span, html_token, is_web_link};

/// 开始和结束时都断开文字的标签。
const BLOCKS: [&str; 24] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "blockquote",
    "figure",
    "figcaption",
    "table",
    "tr",
    "caption",
    "dl",
    "dt",
    "dd",
    "form",
    "details",
    "summary",
    "address",
    "hr",
    "br",
];

/// 行内样式和列表最多认多少层。再深的标签不算数，文字仍保留。
/// 没有上限时，大量不配对的标签会让查找耗时按平方增长。
const MAX_NEST: usize = 64;

struct List {
    /// 这一级最近的一项，下一级列表挂在它下面。
    last: Option<usize>,
}

struct Reader {
    b: Builder,
    /// 还没成为主题的文字。
    line: Vec<Span>,
    /// 开着的行内样式：标签名和它改之前的样式。
    styles: Vec<(String, Span)>,
    style: Span,
    /// (级别, 主题序号)，最底下是虚拟中心主题。
    headings: Vec<(usize, usize)>,
    heading: Option<usize>,
    lists: Vec<List>,
    /// 超出层数没有算进去的列表，收尾时对得上。
    deeper: usize,
    /// 刚开始一个列表项，下一段文字是它的标题。
    item: bool,
    /// 所在列表项已经有标题了，后面的段落写进它的备注。
    current: Option<usize>,
    /// 列表项前面的勾选框。
    todo: Option<bool>,
    /// 列表来自 Word 的段落标记，遇到普通段落就结束。
    word: bool,
    /// 代码块里的文字，原样留着换行和缩进。
    code: Option<String>,
}

/// 解析一段 HTML。第二个返回值为真时，`nodes[0]` 就是唯一的顶层内容；
/// 为假时它只是虚拟的中心主题。
pub fn parse(html: &str, fallback: &str) -> Result<(Outline, bool), ImportError> {
    if html.len() > MAX_INPUT_BYTES {
        let limit = MAX_INPUT_BYTES;
        return Err(ImportError::TooLarge { limit });
    }
    let mut r = Reader {
        b: Builder::new(),
        line: Vec::new(),
        styles: Vec::new(),
        style: Span::default(),
        headings: vec![(0, 0)],
        heading: None,
        lists: Vec::new(),
        deeper: 0,
        item: false,
        current: None,
        todo: None,
        word: false,
        code: None,
    };
    for token in Tokens::new(html) {
        match token {
            Token::Text(text) => r.text(text)?,
            Token::Open(name, attributes) => r.open(&name, attributes)?,
            Token::Close(name) => r.close(&name)?,
        }
    }
    r.flush()?;
    let single = r.b.top_level() == 1;
    Ok((r.b.finish(None, fallback), single))
}

fn heading_level(name: &str) -> Option<usize> {
    let level = name.strip_prefix('h')?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

impl Reader {
    fn text(&mut self, raw: &str) -> Result<(), ImportError> {
        let text = html_token::decode(raw);
        if let Some(code) = &mut self.code {
            code.push_str(&text);
            return Ok(());
        }
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            let gap = c.is_whitespace();
            let after_gap = match out.chars().last() {
                Some(last) => last == ' ',
                None => self.line.last().is_none_or(|s| s.text.ends_with(' ')),
            };
            match gap {
                true if after_gap => {}
                true => out.push(' '),
                false if matches!(c, '\u{200b}' | '\u{feff}') => {}
                false => out.push(c),
            }
        }
        self.push(out);
        Ok(())
    }

    fn push(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        let span = Span {
            text,
            ..self.style.clone()
        };
        match self.line.last_mut() {
            Some(last) if last.same_style(&span) => last.text.push_str(&span.text),
            _ => self.line.push(span),
        }
    }

    fn open(&mut self, name: &str, attributes: &str) -> Result<(), ImportError> {
        if let Some(level) = heading_level(name) {
            self.flush()?;
            self.heading = Some(level);
        } else if matches!(name, "ul" | "ol" | "menu") {
            self.flush()?;
            if self.lists.len() < MAX_NEST {
                self.lists.push(List { last: None });
            } else {
                self.deeper += 1;
            }
            self.item = false;
        } else if name == "li" {
            self.flush()?;
            if self.lists.is_empty() {
                self.lists.push(List { last: None });
            }
            self.item = true;
            self.current = None;
        } else if name == "pre" {
            self.flush()?;
            self.code = Some(String::new());
        } else if name == "br" && self.code.is_some() {
            self.text("\n")?;
        } else if name == "br" && self.heading.is_some() {
            self.push(" ".into());
        } else if matches!(name, "td" | "th") {
            // 表格一行一个主题，格子之间隔开。
            if !self.line.is_empty() {
                self.push(" | ".into());
            }
        } else if BLOCKS.contains(&name) {
            self.flush()?;
            self.word_list(attributes);
        } else {
            self.inline(name, attributes);
        }
        Ok(())
    }
}

impl Reader {
    fn close(&mut self, name: &str) -> Result<(), ImportError> {
        if heading_level(name).is_some() {
            self.flush()?;
            self.heading = None;
        } else if matches!(name, "ul" | "ol" | "menu") {
            self.flush()?;
            if self.deeper > 0 {
                self.deeper -= 1;
            } else {
                self.lists.pop();
            }
            self.item = false;
            // 回到外层列表项，后面的文字仍属于它。
            self.current = self.lists.last().and_then(|l| l.last);
        } else if name == "li" {
            self.flush()?;
            self.item = false;
            self.current = None;
        } else if name == "pre" {
            self.end_code()?;
        } else if BLOCKS.contains(&name) {
            self.flush()?;
        } else if let Some(at) = self.styles.iter().rposition(|(n, _)| n == name)
            && let Some((_, before)) = self.styles.drain(at..).next()
        {
            self.style = before;
        }
        Ok(())
    }

    /// 代码块写进前一个主题的备注，围栏写法和 Markdown 导入一样。
    fn end_code(&mut self) -> Result<(), ImportError> {
        let Some(code) = self.code.take().filter(|c| !c.trim().is_empty()) else {
            return Ok(());
        };
        let code = code.trim_matches('\n');
        let index = match self.current.or_else(|| self.b.last()) {
            Some(index) => index,
            None => {
                let first = code.lines().next().unwrap_or("").trim();
                self.b.push(0, first.to_owned())?
            }
        };
        self.b.note_line(index, "```".into());
        for line in code.lines() {
            self.b.note_line(index, line.trim_end().to_owned());
        }
        self.b.note_line(index, "```".into());
        Ok(())
    }

    fn inline(&mut self, name: &str, attributes: &str) {
        if name == "input" {
            let kind = attribute(attributes, "type").unwrap_or_default();
            if self.item && kind.eq_ignore_ascii_case("checkbox") {
                self.todo = Some(attribute(attributes, "checked").is_some());
            }
            return;
        }
        let mut style = self.style.clone();
        match name {
            "b" | "strong" => style.bold = true,
            "i" | "em" => style.italic = true,
            "s" | "del" | "strike" => style.strike = true,
            "code" | "kbd" | "samp" | "tt" => style.code = true,
            "mark" => style.mark = true,
            "a" => style.link = attribute(attributes, "href").filter(|u| is_web_link(u)),
            "span" | "font" => {}
            _ => return,
        }
        // 在线文档常把整段包在「不加粗的 b」里，以写明的样式为准。
        let css = attribute(attributes, "style").unwrap_or_default();
        for (key, value) in css.split(';').filter_map(|rule| rule.split_once(':')) {
            let value = value.trim();
            match key.trim() {
                "font-weight" => {
                    let heavy = value.parse::<u32>().is_ok_and(|w| w >= 600);
                    style.bold = heavy || value.starts_with("bold");
                }
                "font-style" => style.italic = value == "italic",
                "text-decoration" | "text-decoration-line" => {
                    style.strike = value.contains("line-through");
                }
                _ => {}
            }
        }
        if self.styles.len() < MAX_NEST {
            self.styles.push((name.to_owned(), self.style.clone()));
            self.style = style;
        }
    }
}

impl Reader {
    /// Word 的列表是带级别标记的普通段落：`mso-list:l0 level2 lfo1`。
    fn word_list(&mut self, attributes: &str) {
        let css = attribute(attributes, "style").unwrap_or_default();
        let level = css.split_once("mso-list:").and_then(|(_, rest)| {
            let digits = rest.split_once("level")?.1;
            let end = digits.find(|c: char| !c.is_ascii_digit());
            digits[..end.unwrap_or(digits.len())].parse::<usize>().ok()
        });
        if let Some(level) = level {
            let level = level.clamp(1, 9);
            self.lists.truncate(level);
            while self.lists.len() < level {
                self.lists.push(List { last: None });
            }
            self.deeper = 0;
            self.word = true;
            self.item = true;
            self.current = None;
        } else if self.word {
            self.word = false;
            self.lists.clear();
            self.item = false;
            self.current = None;
        }
    }

    fn heading_parent(&self) -> usize {
        self.headings.last().map_or(0, |h| h.1)
    }

    /// 攒着的文字到此为一段：标题、列表项、列表项的补充说明，或普通段落。
    fn flush(&mut self) -> Result<(), ImportError> {
        let mut line = std::mem::take(&mut self.line);
        if let Some(first) = line.first_mut() {
            first.text = first.text.trim_start().to_owned();
        }
        if let Some(last) = line.last_mut() {
            last.text = last.text.trim_end().to_owned();
        }
        if line.iter().all(|s| s.text.trim().is_empty()) {
            return Ok(());
        }
        let parent = if let Some(level) = self.heading {
            while self.headings.last().is_some_and(|&(l, _)| l >= level) {
                self.headings.pop();
            }
            self.heading_parent()
        } else if self.item {
            let outer = self.lists.iter().rev().skip(1).find_map(|l| l.last);
            outer.unwrap_or_else(|| self.heading_parent())
        } else if let Some(index) = self.current {
            let text = line.iter().map(|s| s.text.as_str()).collect();
            self.b.note_line(index, text);
            return Ok(());
        } else {
            self.heading_parent()
        };
        let index = self.b.push(parent, String::new())?;
        self.b.styled_title(index, line);
        if let Some(level) = self.heading {
            self.headings.push((level, index));
        } else if self.item {
            if let Some(list) = self.lists.last_mut() {
                list.last = Some(index);
            }
            if let Some(node) = self.b.node_mut(index) {
                node.todo = self.todo.take();
            }
            self.item = false;
            self.current = Some(index);
        }
        Ok(())
    }
}
