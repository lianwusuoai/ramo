//! Markdown 的行内格式：粗体、斜体、删除线、高亮、行内代码和链接。
//!
//! 配不成对的记号当普通文字留下。每次往后找多远、一共找多少步、同时能开着多少个记号
//! 都有上限，恶意构造的长行也只花线性时间；用完以后剩下的括号和反引号当普通文字。

use crate::Span;
use crate::inline_link::{autolink, target};
use std::collections::BTreeSet;

/// 找收尾记号时最多往后看多少个字。
pub(crate) const REACH: usize = 4_096;
const MAX_OPEN: usize = 32;

/// 一段连续记号里的一个：哪种字符、几个字符宽。
type Mark = (char, usize);

enum Piece {
    Text(String),
    Code(String),
    /// 开始或结束的记号。没配上对的仍按原文字显示。
    Mark(Mark),
    Link(Option<String>),
}

#[derive(Default)]
struct Parser {
    chars: Vec<char>,
    pieces: Vec<Piece>,
    /// 还开着的记号：种类和它在 `pieces` 里的位置。
    open: Vec<(Mark, usize)>,
    /// 配成对的记号在 `pieces` 里的位置。
    paired: BTreeSet<usize>,
    /// 正在读的链接文字到哪里结束，以及整个链接到哪里结束。
    link: Option<(usize, usize)>,
    /// 往后找收尾记号还能走多少步。
    budget: usize,
}

/// 解析一段文字，返回去掉记号后的各段。各段文字连起来就是显示的内容；没有格式时
/// 只有一段，空文字得到空列表。
pub fn parse(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser {
        budget: 64 * REACH + 4 * chars.len(),
        chars,
        ..Parser::default()
    };
    p.scan();
    p.spans()
}

impl Parser {
    fn text(&mut self, s: impl IntoIterator<Item = char>) {
        if let Some(Piece::Text(last)) = self.pieces.last_mut() {
            last.extend(s);
        } else {
            self.pieces.push(Piece::Text(s.into_iter().collect()));
        }
    }

    /// 从 `at` 起有几个一样的字符连着。
    fn run(&self, at: usize) -> usize {
        let c = self.chars.get(at);
        self.chars[at..]
            .iter()
            .take_while(|x| Some(*x) == c)
            .count()
    }

    fn scan(&mut self) {
        let mut i = 0;
        while let Some(&c) = self.chars.get(i) {
            if let Some((end, after)) = self.link
                && i >= end
            {
                self.pieces.push(Piece::Link(None));
                self.link = None;
                i = after;
                continue;
            }
            let next = self.chars.get(i + 1).copied();
            i += match c {
                '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                    self.text(next);
                    2
                }
                '`' => self.code(i),
                '*' | '_' | '~' | '=' => self.marks(i),
                // 图片只留说明文字，网址当链接。
                '!' if next == Some('[') && self.target(i + 1).is_some() => 1,
                '[' => self.link_start(i),
                '<' => self.angle(i),
                _ => {
                    self.text([c]);
                    1
                }
            };
        }
        if self.link.is_some() {
            self.pieces.push(Piece::Link(None));
        }
    }

    fn target(&mut self, at: usize) -> Option<(usize, usize, String)> {
        let found = target(&self.chars, at, self.budget)?;
        match found {
            Ok(link) => Some(link),
            Err(steps) => {
                self.budget = self.budget.saturating_sub(steps);
                None
            }
        }
    }

    fn code(&mut self, at: usize) -> usize {
        let n = self.run(at);
        let mut end = at + n;
        let reach = REACH.min(self.budget);
        while end < self.chars.len().min(at + reach) {
            if self.chars[end] != '`' {
                end += 1;
                continue;
            }
            let close = self.run(end);
            if close == n {
                let inner: String = self.chars[at + n..end].iter().collect();
                self.pieces.push(Piece::Code(inner.trim().to_owned()));
                return end + n - at;
            }
            end += close;
        }
        self.budget = self.budget.saturating_sub(end - at);
        self.text(std::iter::repeat_n('`', n));
        n
    }

    fn link_start(&mut self, at: usize) -> usize {
        // 链接里不再套链接。
        let found = match self.link {
            Some(_) => None,
            None => self.target(at),
        };
        match found {
            Some((end, after, url)) => {
                self.link = Some((end, after));
                self.pieces.push(Piece::Link(Some(url)));
            }
            None => self.text(['[']),
        }
        1
    }

    fn angle(&mut self, at: usize) -> usize {
        let Some((url, length)) = autolink(&self.chars, at) else {
            self.text(['<']);
            return 1;
        };
        self.pieces.push(Piece::Link(Some(url.clone())));
        self.pieces.push(Piece::Text(url));
        self.pieces.push(Piece::Link(None));
        length
    }
}

impl Parser {
    fn marks(&mut self, at: usize) -> usize {
        let c = self.chars[at];
        let total = self.run(at);
        let before = at.checked_sub(1).and_then(|i| self.chars.get(i)).copied();
        let after = self.chars.get(at + total).copied();
        let gap = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        // 下划线在单词中间不算记号，免得 file_name_x 变成斜体。
        let inside = c == '_' && word(before) && word(after);
        let (can_open, can_close) = (!gap(after) && !inside, !gap(before) && !inside);
        // 单个或连着三个以上的 ~ 和 = 不是记号。
        let usable = total == 2 || !matches!(c, '~' | '=');
        let mut left = total;
        while left > 0 {
            let fits = |m: &(Mark, usize)| m.0.0 == c && m.0.1 <= left;
            let opener = self.open.iter().rposition(fits).filter(|_| can_close);
            let size = if let Some(found) = opener {
                let ((_, size), start) = self.open[found];
                self.open.truncate(found);
                self.paired.extend([start, self.pieces.len()]);
                size
            } else {
                let size = left.min(2);
                if usable && can_open && self.open.len() < MAX_OPEN {
                    self.open.push(((c, size), self.pieces.len()));
                }
                size
            };
            self.pieces.push(Piece::Mark((c, size)));
            left -= size;
        }
        total
    }

    fn spans(self) -> Vec<Span> {
        let mut style = Span::default();
        let mut out: Vec<Span> = Vec::new();
        let mut add = |style: &Span, text: String, code: bool| {
            let next = Span {
                text,
                code,
                ..style.clone()
            };
            match out.last_mut() {
                _ if next.text.is_empty() => {}
                Some(last) if last.same_style(&next) => last.text.push_str(&next.text),
                _ => out.push(next),
            }
        };
        for (i, piece) in self.pieces.into_iter().enumerate() {
            match piece {
                Piece::Text(text) => add(&style, text, false),
                Piece::Code(text) => add(&style, text, true),
                Piece::Link(url) => style.link = url,
                Piece::Mark((c, n)) if !self.paired.contains(&i) => {
                    add(&style, std::iter::repeat_n(c, n).collect(), false);
                }
                Piece::Mark(('~', _)) => style.strike = !style.strike,
                Piece::Mark(('=', _)) => style.mark = !style.mark,
                Piece::Mark((_, 2)) => style.bold = !style.bold,
                Piece::Mark(_) => style.italic = !style.italic,
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 写成「文字{样式}」，没有样式的只写文字。
    fn show(text: &str) -> String {
        let one = |s: &Span| {
            let flags = [
                (s.bold, "粗"),
                (s.italic, "斜"),
                (s.strike, "删"),
                (s.code, "码"),
                (s.mark, "亮"),
            ];
            let mut style: String = flags.iter().filter(|f| f.0).map(|f| f.1).collect();
            if let Some(url) = &s.link {
                style.push_str(url);
            }
            match style.as_str() {
                "" => s.text.clone(),
                style => format!("{}{{{style}}}", s.text),
            }
        };
        parse(text).iter().map(one).collect()
    }

    #[test]
    fn inline_marks_become_styles_and_unpaired_ones_stay_text() {
        for (text, want) in [
            ("普通", "普通"),
            ("**粗**和*斜*", "粗{粗}和斜{斜}"),
            ("***都有***", "都有{粗斜}"),
            ("**外 *内* 外**", "外 {粗}内{粗斜} 外{粗}"),
            ("__粗__ _斜_ file_name_x", "粗{粗} 斜{斜} file_name_x"),
            ("~~删~~ ==亮== a==b c~d", "删{删} 亮{亮} a==b c~d"),
            ("`a*b*` 与 ``x`y``", "a*b*{码} 与 x`y{码}"),
            ("3 * 4 * 5 和 **没关", "3 * 4 * 5 和 **没关"),
            (r"\*不是\* \# C:\Users", r"*不是* # C:\Users"),
            (
                "[看**这里**](https://e.com/a_(b) \"说明\")!",
                "看{https://e.com/a_(b)}这里{粗https://e.com/a_(b)}!",
            ),
            (
                "![图](a.png) <https://e.com> <b>",
                "图{a.png} https://e.com{https://e.com} <b>",
            ),
            ("[没有网址] [x](没关", "[没有网址] [x](没关"),
            ("", ""),
        ] {
            assert_eq!(show(text), want, "{text}");
        }
    }

    /// 恶意长行不能让解析变慢：时间只随长度线性增长。
    #[test]
    fn hostile_lines_finish_quickly() {
        let started = std::time::Instant::now();
        for unit in ["*a ", "[", "`a``", "[](", "**", "_a", "<", "![["] {
            let line = unit.repeat(200_000 / unit.len());
            let spans = parse(&line);
            assert!(!spans.is_empty());
        }
        let took = started.elapsed();
        assert!(took.as_secs() < 60, "{took:?}");
    }
}
