//! Markdown 导出。
//!
//! 写法（本软件自定，未经原版确认）：
//! - 中心主题是一级标题，往下每层加一级，到第 5 层（六级标题）为止；
//!   更深的主题写成列表，每深一层缩进两个空格；
//! - 备注的纯文本写在主题下面；只有富文本的备注不导出（见 [`TextExport`]）；
//! - 折叠的分支照样导出；自由主题、概要、标注等非普通子主题不导出；
//! - 标题里的换行换成空格；会被误认成 Markdown 语法的字符用反斜杠转义，
//!   `mm-import` 的 Markdown 导入会把它们还原；
//! - 标题里的粗体、斜体、删除线、等宽字写成行内格式，网页链接写成 `[标题](网址)`，
//!   待办写成 `[ ]`、`[x]`；备注里成对的代码块围栏原样写出；
//! - 主题里的小表格写成 Markdown 表格；
//! - 标签、标记、图片等不导出。

use crate::markdown_title;
use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, Topic, TopicKey};

/// 写成标题的最深一层。中心主题为第 0 层，对应一级标题。
const DEEPEST_HEADING: usize = 5;

pub fn markdown(doc: &Document, root: TopicKey) -> TextExport {
    markdown_with(doc, root, |_| Vec::new())
}

/// 同上，另外在每个主题的备注之后写上 `more` 给的几行（已经是 Markdown，不再转义）。
pub fn markdown_with(
    doc: &Document,
    root: TopicKey,
    more: impl Fn(&Topic) -> Vec<String>,
) -> TextExport {
    let mut stats = TextExport::default();
    let mut out = String::new();
    walk(doc, root, &mut stats, |event| {
        let Event::Enter(topic, depth, note) = event else {
            return;
        };
        let lines: Vec<String> = note_lines(note.unwrap_or_default())
            .into_iter()
            .chain(table_lines(topic, note.is_some_and(|n| !n.is_empty())))
            .chain(more(topic))
            .collect();
        let title = markdown_title::title(topic);
        if depth <= DEEPEST_HEADING {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&"#".repeat(depth + 1));
            if !title.is_empty() {
                out.push(' ');
                out.push_str(markdown_title::checkbox(topic));
                out.push_str(&escape_heading_end(&title));
            }
            out.push('\n');
            if !lines.is_empty() {
                out.push('\n');
            }
            for line in lines {
                out.push_str(&line);
                out.push('\n');
            }
        } else {
            let indent = "  ".repeat(depth - DEEPEST_HEADING - 1);
            if depth == DEEPEST_HEADING + 1 && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&indent);
            out.push('-');
            if !title.is_empty() {
                out.push(' ');
                out.push_str(markdown_title::checkbox(topic));
                out.push_str(&title);
            }
            out.push('\n');
            for line in lines {
                if !line.is_empty() {
                    out.push_str(&indent);
                    out.push_str("  ");
                    out.push_str(&line);
                }
                out.push('\n');
            }
        }
    });
    stats.text = out;
    stats
}

/// 主题里的小表格写成 Markdown 表格。没有表头的，第一行写空的表头，免得数据被当成表头。
fn table_lines(topic: &Topic, after_note: bool) -> Vec<String> {
    let Some(grid) = mm_layout::Grid::of(&topic.extra) else {
        return Vec::new();
    };
    let columns = grid.columns();
    let row = |cells: &[String]| {
        let cell = |text: &String| {
            let text = text.lines().collect::<Vec<_>>().join("<br>");
            escape_inline(&text).replace('|', "\\|")
        };
        format!(
            "| {} |",
            cells.iter().map(cell).collect::<Vec<_>>().join(" | ")
        )
    };
    let (head, body) = match grid.rows.split_first() {
        Some((head, body)) if grid.header => (row(head), body),
        _ => (row(&vec![String::new(); columns]), &grid.rows[..]),
    };
    let mut out = Vec::new();
    if after_note {
        out.push(String::new());
    }
    out.push(head);
    out.push(format!("|{}", " --- |".repeat(columns)));
    out.extend(body.iter().map(|cells| row(cells)));
    out
}

/// 备注的各行。成对的代码块围栏连同里面的内容原样写出，其余的行逐行转义。
fn note_lines(note: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = note.lines();
    while let Some(line) = lines.next() {
        let fence = line.chars().take_while(|&c| c == '`').count();
        // 收尾的围栏至少和开头一样长，后面不能再有字。
        let closes = |l: &str| {
            let l = l.trim();
            l.len() >= fence && l.bytes().all(|b| b == b'`')
        };
        let block = (fence >= 3 && !line[fence..].contains('`'))
            .then(|| lines.clone().position(closes))
            .flatten();
        let Some(end) = block else {
            out.push(escape_block_start(line));
            continue;
        };
        out.push(line.to_owned());
        out.extend(lines.by_ref().take(end + 1).map(str::to_owned));
    }
    out
}

/// 反斜杠后面跟着 ASCII 标点时，反斜杠本身要转义，否则导入时会被当作转义符吃掉。
pub(crate) fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            out.push('\\');
        }
    }
    out
}

/// 标题末尾的 `#` 会被当成收尾序列去掉，转义最后一个。
fn escape_heading_end(title: &str) -> String {
    match title.strip_suffix('#') {
        Some(head) => format!("{head}\\#"),
        None => title.to_string(),
    }
}

/// 备注的一行：去掉行首空白，转义行内的反斜杠，行首若像标题、列表、引用、
/// 代码块围栏、分隔线、表格，就在那个字符前加反斜杠。
fn escape_block_start(line: &str) -> String {
    let line = escape_inline(line.trim_start());
    let first = line.chars().next();
    match first {
        Some('#' | '>' | '-' | '+' | '*' | '=' | '_' | '`' | '~' | '|') => format!("\\{line}"),
        Some('0'..='9') => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            match line.as_bytes().get(digits) {
                Some(b'.' | b')') => format!("{}\\{}", &line[..digits], &line[digits..]),
                _ => line,
            }
        }
        _ => line,
    }
}
