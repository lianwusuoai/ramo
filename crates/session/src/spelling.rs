//! 拼写检查：挑出要查的词，交给系统词典。用户学过的词记在偏好里。

use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::ops::Range;

/// 查词的两个入口。默认用系统词典，测试换成假的。
#[derive(Clone, Copy)]
pub struct Speller {
    /// 每个词对不对；没有词典时为 `None`。
    pub check: fn(&[&str]) -> Option<Vec<bool>>,
    pub suggest: fn(&str) -> Vec<String>,
}

impl Default for Speller {
    fn default() -> Self {
        Self {
            check: mm_platform::spelling::check,
            suggest: mm_platform::spelling::suggest,
        }
    }
}

const LEARNED: &str = "learnedWords";
/// 偏好文件有大小上限，学过的词最多记这么多。
const MAX_LEARNED: usize = 1500;

/// 拉丁字母。中文、日文这些没有拼写一说，系统词典也多半只有本国语言和英语。
fn latin(c: char) -> bool {
    c.is_alphabetic() && (c < '\u{250}' || ('\u{1E00}'..'\u{1F00}').contains(&c))
}

/// 文字里值得查拼写的词和它们的字节位置。网址、邮箱、文件名、代码名、缩写都跳过。
pub fn words(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    // 按空白和非拉丁文字切成小段，一段里有数字、@、下划线等就整段不查。
    let breaks = |c: char| c.is_whitespace() || (c.is_alphabetic() && !latin(c));
    let mut start = 0;
    for chunk in text.split(breaks) {
        let at = start;
        start = at
            + chunk.len()
            + text[at + chunk.len()..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        let inner = chunk.trim_matches(|c: char| !latin(c));
        if inner
            .chars()
            .any(|c| c.is_numeric() || matches!(c, '@' | '_' | '\\' | '/' | '.' | ':' | '#' | '='))
            || chunk.starts_with(['#', '@', '$'])
        {
            continue;
        }
        let mut from = None;
        for (i, c) in chunk.char_indices().chain([(chunk.len(), ' ')]) {
            if latin(c) || (from.is_some() && matches!(c, '\'' | '’')) {
                from.get_or_insert(i);
            } else if let Some(begin) = from.take() {
                let word = chunk[begin..i].trim_end_matches(['\'', '’']);
                let shout = word.chars().skip(1).any(char::is_uppercase);
                if word.chars().count() > 2 && !shout {
                    out.push((at + begin..at + begin + word.len(), word));
                }
            }
        }
    }
    out
}

impl Session {
    pub fn set_speller(&mut self, speller: Speller) {
        self.speller = speller;
    }

    pub fn speller(&self) -> Speller {
        self.speller
    }

    /// 键入时检查拼写，默认开。
    pub fn checks_spelling(&self) -> bool {
        self.preference("spellCheck") != Some(&json!(false))
    }

    /// 学过的词，都是小写。
    pub fn learned_words(&self) -> Vec<String> {
        self.preference(LEARNED)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }

    pub(crate) fn learn_word(&mut self, word: &str, forget: bool) -> Result<usize, CommandError> {
        let word = word.trim().to_lowercase().replace('’', "'");
        if word.is_empty() || word.chars().count() > 60 || word.contains(char::is_whitespace) {
            return Err(CommandError::BadArgs("请给一个词".into()));
        }
        let mut list = self.learned_words();
        list.retain(|w| *w != word);
        if !forget {
            if list.len() >= MAX_LEARNED {
                return Err(CommandError::BadArgs("学过的词太多了，先忘掉几个".into()));
            }
            list.push(word);
        }
        let count = list.len();
        self.set_preference(LEARNED, json!(list))?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn only_real_words_are_checked() {
        let found = |t| words(t).into_iter().map(|(_, w)| w).collect::<Vec<_>>();
        let text = "使用teh文件 don't stop, API v2 a@b.com https://example.com/teh readme.md camelCase naïve 'quote' #tag";
        assert_eq!(found(text), ["teh", "don't", "stop", "naïve", "quote"]);
        for (range, word) in words(text) {
            assert_eq!(&text[range], word);
        }
        assert_eq!(found("end."), ["end"], "句号不算文件名");
        assert_eq!(found("привет 你好 ok"), [""; 0]);
    }
}
