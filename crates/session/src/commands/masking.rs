//! 隐私打码认得哪些内容。标签后面的值、证件号、电话、邮箱、密钥、车牌，和用户自己给的词。
//!
//! 规则只认写法，不懂意思。发出去之前仍要自己看一遍。

use super::{Args, CommandError, text};

/// 冒号前面写着这些字时，后面整段都盖住。
const LABELS: &[&str] = &[
    "密码",
    "口令",
    "密钥",
    "验证码",
    "姓名",
    "联系人",
    "收件人",
    "地址",
    "住址",
    "账号",
    "卡号",
    "身份证号",
    "身份证",
    "护照号",
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api key",
    "apikey",
    "api_key",
    "access key",
    "address",
    "full name",
    "passport",
    "account",
];
/// 车牌第一个字。
const PLATES: &str = "京津沪渝冀豫云辽黑湘皖鲁新苏浙赣鄂桂甘晋蒙陕吉闽贵粤青藏川宁琼";

/// 一次打码用的规则。
pub(super) struct Rules {
    strict: bool,
    /// 用户自己给的词，长的在前。
    words: Vec<String>,
}

impl Rules {
    pub(super) fn parse(args: &Args) -> Result<Self, CommandError> {
        let level = text(args, "level").unwrap_or("sensitive");
        if level != "sensitive" && level != "strict" {
            return Err(CommandError::BadArgs(format!(
                "level 应为 sensitive 或 strict，收到 {level}"
            )));
        }
        let mut words: Vec<String> = text(args, "words")
            .unwrap_or_default()
            .split(['\n', ',', '，', '、', ';', '；'])
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
        words.dedup();
        Ok(Self {
            strict: level == "strict",
            words,
        })
    }

    /// 人名这类整段都要盖住的地方用。
    pub(super) fn whole() -> Self {
        Self {
            strict: true,
            words: Vec::new(),
        }
    }

    pub(super) fn level(&self) -> &'static str {
        if self.strict { "strict" } else { "sensitive" }
    }

    pub(super) fn mask(&self, input: &str) -> String {
        if self.strict {
            let mut chars = input.chars();
            return match (chars.next(), chars.clone().next()) {
                (None, _) => String::new(),
                (Some(_), None) => "*".into(),
                (Some(first), _) => std::iter::once(first).chain(chars.map(|_| '*')).collect(),
            };
        }
        let mut out: String = input
            .split_inclusive('\n')
            .map(|line| tokens(&after_labels(line)))
            .collect();
        for word in &self.words {
            out = cover(&out, word);
        }
        out
    }
}

/// 把 `word` 换成同样长的星号，英文不分大小写。
fn cover(input: &str, word: &str) -> String {
    let stars = "*".repeat(word.chars().count());
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(first) = rest.chars().next() {
        // 小写后长度会变的字不多见，按原文一段一段比，切片总在字的边界上。
        let hit = rest
            .get(..word.len())
            .is_some_and(|head| head.to_lowercase() == word.to_lowercase());
        let step = if hit { word.len() } else { first.len_utf8() };
        if hit {
            out.push_str(&stars);
        } else {
            out.push(first);
        }
        rest = &rest[step..];
    }
    out
}

/// 「密码：abc」这类写法，盖住冒号后面到逗号或行尾的字。
fn after_labels(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find([':', '：', '=']) {
        let sep = rest[at..].chars().next().map_or(1, char::len_utf8);
        let (head, tail) = rest.split_at(at + sep);
        out.push_str(head);
        let name = rest[..at].trim_end().to_lowercase();
        let named = LABELS.iter().any(|l| {
            name.strip_suffix(l).is_some_and(|before| {
                // 英文词前面不能还连着字母，「reset_token」算，「mytokens」不算。
                !l.is_ascii() || !before.ends_with(|c: char| c.is_ascii_alphanumeric())
            })
        });
        rest = tail;
        if named {
            let end = tail
                .find([',', '，', ';', '；', '\n', '\r'])
                .unwrap_or(tail.len());
            let (value, after) = tail.split_at(end);
            out.extend(
                value
                    .chars()
                    .map(|c| if c.is_whitespace() { c } else { '*' }),
            );
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// 一行里用空白隔开的每一段分别看。空白原样留着；「138 0013 8000」这种分段写的号码合起来看。
fn tokens(line: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut start = 0;
    let mut blank = None;
    for (i, c) in line.char_indices() {
        if blank.is_some_and(|b| b != c.is_whitespace()) {
            parts.push(&line[start..i]);
            start = i;
        }
        blank = Some(c.is_whitespace());
    }
    parts.push(&line[start..]);
    let digits = |s: &str| s.len() >= 2 && s.chars().all(|c| c.is_ascii_digit() || c == '+');
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < parts.len() {
        let mut end = i + 1;
        if digits(parts[i]) {
            while end + 1 < parts.len() && parts[end] == " " && digits(parts[end + 1]) {
                end += 2;
            }
        }
        let joined = parts[i..end].concat();
        // 少于 7 位的几个数多半是表格里的数，不合起来。
        let long = joined.bytes().filter(u8::is_ascii_digit).count() >= 7;
        if end > i + 1 && long {
            out.push_str(&tail_digits(&joined));
        } else {
            for part in &parts[i..end] {
                out.push_str(&token(part));
            }
        }
        i = end;
    }
    out
}

fn token(tok: &str) -> String {
    // 识别可能紧跟中文或标点的邮箱（如 "内部备注：hr@corp.com"）。
    if let Some(at) = tok.find('@')
        && at > 0
        && tok[at + 1..].contains('.')
    {
        let mail = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
        let local = &tok[..at][tok[..at].trim_end_matches(mail).len()..];
        if let Some(first) = local.chars().next() {
            let prefix = &tok[..at - local.len()];
            return format!("{prefix}{first}***{}", &tok[at..]);
        }
    }
    if let Some(masked) = secret(tok).or_else(|| plate(tok)) {
        return masked;
    }
    if tok.bytes().filter(u8::is_ascii_digit).count() >= 4 {
        return tail_digits(tok);
    }
    tok.to_string()
}

/// 数字只留最后四位。
fn tail_digits(tok: &str) -> String {
    let count = tok.bytes().filter(u8::is_ascii_digit).count();
    let mut seen = 0;
    tok.chars()
        .map(|c| {
            seen += usize::from(c.is_ascii_digit());
            if c.is_ascii_digit() && seen + 4 <= count {
                '*'
            } else {
                c
            }
        })
        .collect()
}

/// 很长的一串字母和数字，像密钥。网址不算，留前四位好认。
fn secret(tok: &str) -> Option<String> {
    let run = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=');
    let start = tok.find(run)?;
    let body = &tok[start..];
    let end = body.find(|c| !run(c)).unwrap_or(body.len());
    let body = &body[..end];
    let has = |f: fn(&u8) -> bool| body.bytes().filter(f).count() >= 3;
    let dense = !body.contains('/') || tok.len() == body.len();
    if body.len() < 20
        || !dense
        || tok.contains("://")
        || !has(u8::is_ascii_digit)
        || !has(u8::is_ascii_alphabetic)
    {
        return None;
    }
    let (keep, hide) = body.split_at(4);
    let (before, after) = (&tok[..start], &tok[start + end..]);
    Some(format!("{before}{keep}{}{after}", "*".repeat(hide.len())))
}

/// 国内车牌：省份简称、一个字母、五六位字母数字。
fn plate(tok: &str) -> Option<String> {
    let chars: Vec<char> = tok.chars().collect();
    let at = (0..chars.len()).find(|&i| {
        PLATES.contains(chars[i]) && chars.get(i + 1).is_some_and(char::is_ascii_uppercase)
    })?;
    let from = at + 2 + usize::from(matches!(chars.get(at + 2), Some('·' | '.' | '-')));
    let body = chars[from.min(chars.len())..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric())
        .count();
    if !(5..=6).contains(&body) {
        return None;
    }
    let hide = from..from + body - 2;
    let cover = |(i, c): (usize, &char)| if hide.contains(&i) { '*' } else { *c };
    Some(chars.iter().enumerate().map(cover).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn masked(input: &str, words: &str) -> String {
        let args = json!({ "words": words });
        let rules = Rules::parse(args.as_object().unwrap()).unwrap();
        rules.mask(input)
    }

    #[test]
    fn common_private_values_are_covered_and_the_rest_is_kept() {
        for (input, want) in [
            ("联系 alice@example.com", "联系 a***@example.com"),
            ("内部备注：hr@corp.com", "内部备注：h***@corp.com"),
            ("电话 138 0013 8000 转", "电话 *** **** 8000 转"),
            ("第 12 章  共 30 页", "第 12 章  共 30 页"),
            ("11010119900307123X", "*************7123X"),
            ("登录密码：hunter2，明天改", "登录密码：*******，明天改"),
            ("password = a b", "password = * *"),
            ("mytokens: 3 个", "mytokens: 3 个"),
            ("粤B·12345 停这", "粤B·***45 停这"),
            ("第一行\n第二行", "第一行\n第二行"),
            ("ghp_abcdEFGH1234567890zz", "ghp_********************"),
        ] {
            assert_eq!(masked(input, ""), want);
        }
    }

    #[test]
    fn own_words_are_covered_in_any_case() {
        assert_eq!(
            masked("Apollo 计划，apollo", "APOLLO、计划"),
            "****** **，******"
        );
    }
}
