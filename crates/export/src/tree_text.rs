//! 普通子主题的文本导出。层级和出现顺序均来自同一份树。
use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, TopicKey};
use std::fmt::Write;

// 表格软件会把以这些字符开头的内容当公式，即使字段加了双引号。
// 加一个可见的单引号作为文本标记，保留原始内容。
fn cell(out: &mut String, text: &str) {
    out.push('"');
    if text
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || text.starts_with(['\t', '\r', '\n'])
    {
        out.push('\'');
    }
    for c in text.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

pub fn csv(doc: &Document, root: TopicKey, _: &str) -> TextExport {
    let mut out = TextExport::default();
    let mut text = String::from("\u{feff}Depth,Title,Note\r\n");
    walk(doc, root, &mut out, |event| {
        if let Event::Enter(t, depth, note) = event {
            let _ = write!(text, "{depth},");
            cell(&mut text, t.title_str());
            text.push(',');
            cell(&mut text, note.unwrap_or_default());
            text.push_str("\r\n");
        }
    });
    out.text = text;
    out
}

pub fn org(doc: &Document, root: TopicKey, _: &str) -> TextExport {
    outline(doc, root, true)
}
pub fn plain(doc: &Document, root: TopicKey, _: &str) -> TextExport {
    outline(doc, root, false)
}

fn outline(doc: &Document, root: TopicKey, org: bool) -> TextExport {
    let mut out = TextExport::default();
    let mut text = String::new();
    walk(doc, root, &mut out, |event| {
        if let Event::Enter(t, depth, note) = event {
            if org {
                text.extend(std::iter::repeat_n('*', depth + 1));
                text.push(' ');
            } else {
                text.extend(std::iter::repeat_n('\t', depth));
            }
            text.push_str(&t.title_str().replace(['\n', '\r', '\t'], " "));
            text.push('\n');
            if let Some(note) = note {
                for line in note.lines() {
                    if org {
                        // Org 的转义逗号。不要让备注产生新的标题、配置项或代码块。
                        if line.trim_start().starts_with(['*', '#', ':', ',']) {
                            text.push(',');
                        }
                    } else {
                        text.extend(std::iter::repeat_n('\t', depth + 1));
                        text.push_str("| ");
                    }
                    text.push_str(line);
                    text.push('\n');
                }
            }
        }
    });
    out.text = text;
    out
}
