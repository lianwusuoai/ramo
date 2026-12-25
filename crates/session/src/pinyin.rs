//! 按拼音首字母查找常用汉字。表按国标一级字库（3755 个常用字，本来就按拼音排序）生成，
//! 多音字只认最常见的读音，生僻字不参与。

use std::collections::HashMap;
use std::sync::LazyLock;

/// 每行第一个字母是首字母，后面是读音以它开头的字。
const TABLE: &str = include_str!("pinyin.txt");

static INITIALS: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    TABLE
        .lines()
        .filter_map(|line| {
            let mut chars = line.chars();
            Some((chars.next()?, chars))
        })
        .flat_map(|(initial, chars)| chars.map(move |c| (c, initial)))
        .collect()
});

/// 每个字在表里第几个。表本来就按拼音排，序号就是拼音先后。
static ORDER: LazyLock<HashMap<char, u32>> = LazyLock::new(|| {
    (0..)
        .zip(TABLE.lines().flat_map(|line| line.chars().skip(1)))
        .map(|(i, c)| (c, i))
        .collect()
});

/// 排序用的一段：数字按大小，字母不分大小写，汉字按拼音，其余按编码。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Piece {
    /// 去掉前导零的数字：先比位数，再逐位比。
    Number(usize, String),
    Letter(char),
    Han(u32),
    Other(char),
}

pub(crate) fn sort_key(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = String::from(c);
            while let Some(d) = chars.next_if(char::is_ascii_digit) {
                digits.push(d);
            }
            let digits = digits.trim_start_matches('0').to_owned();
            out.push(Piece::Number(digits.len(), digits));
        } else if let Some(at) = ORDER.get(&c) {
            out.push(Piece::Han(*at));
        } else if c.is_alphabetic() && !('\u{4e00}'..='\u{9fff}').contains(&c) {
            out.extend(c.to_lowercase().map(Piece::Letter));
        } else {
            out.push(Piece::Other(c));
        }
    }
    out
}

/// 文字里有没有 `query`：不分大小写；全是字母的词也按拼音首字母找，如 `dc` 找到「导出」。
/// `query` 要先转成小写。
pub fn matches(text: &str, query: &str) -> bool {
    if text.to_lowercase().contains(query) {
        return true;
    }
    if query.len() < 2 || !query.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    let initials: String = text
        .chars()
        .map(|c| INITIALS.get(&c).copied().unwrap_or('·'))
        .collect();
    initials.contains(query)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn finds_text_by_content_or_pinyin_initials() {
        assert!(matches("导出为 PDF", "pdf"));
        assert!(matches("导出为图片", "dc") && matches("导出为图片", "tp"));
        assert!(matches("组织结构图", "zzjg"));
        assert!(!matches("导出", "d"), "单个字母命中太多，不按首字母找");
        assert!(!matches("Undo", "ud") && !matches("导出", "cd"));
    }
}
