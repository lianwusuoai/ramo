//! 标题折行。先找放得下的最长一段，再退回到最近的断行机会：
//! 西文按词断，中日韩文字之间都能断，收尾标点不落行首、起头标点不落行尾。
//! 默认折行宽 300 出自 docs/format/06 §2.1，中英混排的精确断行规则未经原版确认。

use crate::{Face, TextMeasurer};
use std::ops::Range;

/// 没写自定义宽度时，标题文字最宽到这里就换行（docs/format/06 §2.1）。
pub(crate) const TITLE_MAX_W: f32 = 300.0;

/// 一段连续的、字体相同的文字。
pub(crate) struct Run<'a> {
    pub text: &'a str,
    pub face: Face<'a>,
}

/// 一行里的一小段：第几个 [`Run`]，以及它在那段文字里的字节范围。
pub(crate) type Piece = (usize, Range<usize>);

struct Glyph {
    run: usize,
    at: usize,
    ch: char,
}

fn wide(c: char) -> bool {
    (c as u32) >= 0x2E80
}

/// 不能放在行首的字符：收尾标点，以及附着在前一个字符上的符号。
fn sticks_to_previous(c: char) -> bool {
    matches!(c,
        '，' | '。' | '、' | '；' | '：' | '？' | '！' | '）' | '》' | '」' | '』' | '】' | '〕' | '〉'
        | '”' | '’' | '…' | '—' | '·' | '％' | '～' | 'ー' | '々'
        | ',' | '.' | ';' | ':' | '?' | '!' | ')' | ']' | '}' | '%'
        | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}' | '\u{20e3}')
        || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)
}

/// 不能放在行尾的字符。
fn sticks_to_next(c: char) -> bool {
    matches!(
        c,
        '（' | '《'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〈'
            | '“'
            | '‘'
            | '('
            | '['
            | '{'
            | '\u{200d}'
            | '￥'
            | '＄'
    )
}

/// 能不能在 `a` 和 `b` 之间换行。
fn can_break(a: char, b: char) -> bool {
    if b.is_whitespace() || sticks_to_previous(b) || sticks_to_next(a) {
        return false;
    }
    a.is_whitespace() || a == '-' || (a == '/' && b.is_alphabetic()) || wide(a) || wide(b)
}

fn regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// 一段字符按 run 切开。
fn pieces(runs: &[Run], glyphs: &[Glyph]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for g in glyphs {
        let end = g.at + g.ch.len_utf8();
        match out.last_mut() {
            Some((run, range)) if *run == g.run => range.end = end,
            _ => out.push((g.run, g.at..end)),
        }
    }
    debug_assert!(out.iter().all(|(r, _)| *r < runs.len()));
    out
}

pub(crate) fn width(runs: &[Run], line: &[Piece], measurer: &dyn TextMeasurer) -> f32 {
    line.iter()
        .map(|(run, range)| {
            measurer
                .measure_face(&runs[*run].text[range.clone()], &runs[*run].face)
                .w
        })
        .sum()
}

/// 折成若干行。行尾的空格不占宽度，也不留在结果里。
pub(crate) fn wrap(runs: &[Run], max_w: f32, measurer: &dyn TextMeasurer) -> Vec<Vec<Piece>> {
    let glyphs: Vec<Glyph> = runs
        .iter()
        .enumerate()
        .flat_map(|(run, r)| {
            r.text
                .char_indices()
                .map(move |(at, ch)| Glyph { run, at, ch })
        })
        .collect();
    let mut lines = Vec::new();
    for paragraph in glyphs.split(|g| g.ch == '\n') {
        if paragraph.is_empty() {
            lines.push(Vec::new());
            continue;
        }
        let fits =
            |i: usize, j: usize| width(runs, &pieces(runs, &paragraph[i..j]), measurer) <= max_w;
        let mut i = 0;
        while i < paragraph.len() {
            let mut lo = i + 1;
            let mut hi = (i + 2).min(paragraph.len());
            while hi > lo && fits(i, hi) {
                lo = hi;
                hi = (i + 2 * (hi - i)).min(paragraph.len());
            }
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(i, mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            // 空格悬在行尾，不算超宽。
            while lo < paragraph.len() && paragraph[lo].ch.is_whitespace() {
                lo += 1;
            }
            let mut end = lo;
            if lo < paragraph.len() {
                end = (i + 1..=lo)
                    .rev()
                    .find(|&k| can_break(paragraph[k - 1].ch, paragraph[k].ch))
                    .unwrap_or(lo);
                // 整行没有断行机会时硬断，但不拆开组合字符和国旗。
                while end > i + 1
                    && end == lo
                    && !can_break(paragraph[end - 1].ch, paragraph[end].ch)
                    && (matches!(paragraph[end].ch, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}')
                        || paragraph[end - 1].ch == '\u{200d}'
                        || (regional(paragraph[end].ch) && regional(paragraph[end - 1].ch)))
                {
                    end -= 1;
                    lo = end;
                }
            }
            let mut stop = end;
            if end < paragraph.len() {
                while stop > i + 1 && paragraph[stop - 1].ch.is_whitespace() {
                    stop -= 1;
                }
            }
            lines.push(pieces(runs, &paragraph[i..stop]));
            i = end;
        }
    }
    lines
}

/// 纯文本的折行结果，行间用换行符隔开。
pub(crate) fn wrap_plain(
    text: &str,
    face: Face,
    max_w: f32,
    measurer: &dyn TextMeasurer,
) -> String {
    let runs = [Run { text, face }];
    let lines: Vec<String> = wrap(&runs, max_w, measurer)
        .iter()
        .map(|line| line.iter().map(|(_, r)| &text[r.clone()]).collect())
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EstimateMeasurer;

    fn go(text: &str, max_w: f32) -> Vec<String> {
        wrap_plain(text, Face::plain(10.), max_w, &EstimateMeasurer)
            .split('\n')
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn latin_words_stay_whole_and_long_ones_are_cut() {
        assert_eq!(go("hello brave world", 62.), ["hello brave", "world"]);
        assert_eq!(go("abcdefghijkl", 34.), ["abcdef", "ghijkl"]);
    }

    #[test]
    fn chinese_punctuation_never_starts_a_line() {
        // 五个字宽：「，」本该落到第二行行首，改为连同前一个字一起下移。
        assert_eq!(go("一二三四五，六", 50.), ["一二三四", "五，六"]);
        assert_eq!(go("一二三四（五六）", 50.), ["一二三四", "（五六）"]);
        assert_eq!(go("用 Bookie 节点", 60.), ["用 Bookie", "节点"]);
    }

    #[test]
    fn hard_breaks_and_empty_lines_survive() {
        assert_eq!(go("a\n\nb", 100.), ["a", "", "b"]);
        assert_eq!(go("一二\n三", 100.), ["一二", "三"]);
    }
}
