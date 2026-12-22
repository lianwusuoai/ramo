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
