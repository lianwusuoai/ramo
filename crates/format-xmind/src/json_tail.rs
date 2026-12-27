//! 给写到一半的 JSON 收尾。只给「修复打开」用。

use crate::json;
use serde_json::Value;

/// 最后一个能安全截断的位置，和截断处还开着的括号该用什么收尾。
fn last_complete_value(text: &str) -> Option<(usize, Vec<u8>)> {
    let mut open: Vec<u8> = Vec::new();
    let mut safe = None;
    let (mut in_string, mut escaped) = (false, false);
    for (i, b) in text.bytes().enumerate() {
        if in_string {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                open.push(if b == b'{' { b'}' } else { b']' });
                safe = Some(i + 1);
            }
            b'}' | b']' => {
                // 配不上的括号就是损坏处。
                if open.last() != Some(&b) {
                    break;
                }
                open.pop();
                safe = Some(i + 1);
                if open.is_empty() {
                    break;
                }
            }
            b',' if !open.is_empty() => safe = Some(i),
            _ => {}
        }
    }
    // 层数每变一次都会更新 `safe`，所以 `open` 就是截断处的状态。
    safe.map(|end| (end, open))
}

/// 读一份可能坏掉的 JSON，返回内容和读到了第几个字节。完整时等于总长度。
/// 坏处之后的内容不要；一点都读不出来时返回 `None`。
pub fn read_damaged_json(bytes: &[u8]) -> Option<(Value, usize)> {
    let text = String::from_utf8_lossy(bytes);
    let mut upto = text.len();
    let mut attempt = text.clone().into_owned();
    // 收尾后仍不对，说明更靠前还有坏处。每次都往前退，次数封顶免得拖很久。
    for _ in 0..16 {
        let at = match json::parse_located(attempt.as_bytes()) {
            Ok(value) => return Some((value, upto)),
            Err((_, at)) => at?.min(upto),
        };
        // 出错的那个字节本身不要。
        let mut end = at.saturating_sub(1);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let (kept, _) = last_complete_value(&text[..end])?;
        attempt = complete_json(&text[..end])?;
        upto = kept;
    }
    None
}

/// 退回最后一个完整的值，再补上缺的括号。开头就不像 JSON 时返回 `None`。
fn complete_json(text: &str) -> Option<String> {
    let (end, open) = last_complete_value(text)?;
    let mut out = text.get(..end)?.to_owned();
    out.extend(open.iter().rev().map(|&b| char::from(b)));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_cut_anywhere_is_closed_at_the_last_complete_value() {
        let text = r#"[{"id":"a","t":"引号\" 和 }]","n":[1,2,{"k":true}],"z":{}},{"id":"b"}]"#;
        let mut last = 0;
        for (cut, _) in text.char_indices().skip(1) {
            let done = complete_json(&text[..cut]).unwrap();
            serde_json::from_str::<serde_json::Value>(&done)
                .unwrap_or_else(|e| panic!("截到 {cut} 收尾后仍不对：{done}（{e}）"));
            let (kept, _) = last_complete_value(&text[..cut]).unwrap();
            assert!(kept >= last, "截得越靠后，找回的不该变少");
            last = kept;
        }
        let done = complete_json(r#"[{"a":1},{"b":[1,2}]"#).unwrap();
        serde_json::from_str::<serde_json::Value>(&done).unwrap();
        assert!(complete_json("不是 JSON").is_none());
    }

    #[test]
    fn damaged_json_is_read_up_to_the_damage_even_when_deep_or_full_of_junk() {
        let good = br#"[{"a":1,"b":[true,"x"]}]"#;
        assert_eq!(read_damaged_json(good).unwrap().1, good.len());
        // 坏字节在中间、括号都配得上的，也要能退到坏处之前。
        let (value, upto) = read_damaged_json(b"[{\"a\":1,\"b\":tr\xffe},{\"c\":2}]").unwrap();
        assert_eq!(value.to_string(), r#"[{"a":1}]"#);
        assert!(upto < 10);
        let deep = r#"{"c":["#.repeat(400) + "7";
        assert!(read_damaged_json(deep.as_bytes()).is_some());
        assert!(read_damaged_json(b"\x00\x01").is_none());
    }
}
