//! 只输出普通主题层级和标题。用十进制字符引用避免标题形成指令或破坏缩进。
use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, TopicKey};
use std::fmt::Write;
pub fn mermaid(doc: &Document, root: TopicKey, _: &str) -> TextExport {
    let mut out = TextExport::default();
    let mut text = String::from("mindmap\n");
    let mut index = 0;
    walk(doc, root, &mut out, |e| {
        if let Event::Enter(t, depth, _) = e {
            for _ in 0..=depth {
                text.push_str("  ");
            }
            let _ = write!(text, "n{index}[\"");
            index += 1;
            for c in t.title_str().chars() {
                if c.is_control()
                    || matches!(
                        c,
                        '#' | '%' | '&' | '"' | '<' | '>' | '[' | ']' | '\\' | '\u{60}' | ':'
                    )
                {
                    let _ = write!(text, "#{};", c as u32);
                } else {
                    text.push(c)
                }
            }
            text.push_str("\"]\n");
        }
    });
    out.text = text;
    out
}
