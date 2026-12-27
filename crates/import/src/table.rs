//! 表格的统一形状，和 CSV 的读法。

use crate::{ImportError, MAX_INPUT_BYTES, MAX_TOPICS, decode};
use std::collections::BTreeMap;

/// 一张表最多几列。
pub const MAX_COLUMNS: usize = 256;
/// 一张表最多几格，补出来的空格子也算：几百 KB 的文件就能写出十万行、每行只有最右一格有字，
/// 按行补齐会占掉几百 MB 内存。
pub const MAX_CELLS: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Cell {
    #[default]
    Empty,
    Text(String),
    Number(f64),
    /// `2026-12-27`，带时间的是 `2026-12-27 14:30`。
    Date(String),
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        matches!(self, Cell::Empty)
    }

    pub fn text(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(s) | Cell::Date(s) => s.clone(),
            Cell::Number(n) => n.to_string(),
        }
    }

    pub(crate) fn from_text(text: &str) -> Self {
        match text.trim() {
            "" => Cell::Empty,
            t => Cell::Text(t.to_owned()),
        }
    }
}

/// 读出来的一张表，空行已经去掉。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Table {
    pub name: Option<String>,
    pub rows: Vec<Vec<Cell>>,
    /// 单元格上的网页链接：（行，列）。
    pub links: BTreeMap<(usize, usize), String>,
    pub skipped: BTreeMap<String, usize>,
}

impl Table {
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    pub fn cell(&self, row: usize, column: usize) -> &Cell {
        const NONE: &Cell = &Cell::Empty;
        self.rows
            .get(row)
            .and_then(|r| r.get(column))
            .unwrap_or(NONE)
    }

    pub(crate) fn skip(&mut self, what: &str) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }
}

/// UTF-8，或者 Excel「Unicode 文本」用的 UTF-16。
fn text_of(bytes: &[u8]) -> Result<String, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge {
            limit: MAX_INPUT_BYTES,
        });
    }
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|c| unit(*c));
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| ImportError::NotUtf8)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => match decode(bytes) {
            Err(ImportError::NotUtf8) => Err(ImportError::Malformed(
                "这份 CSV 不是 UTF-8 编码，请在表格软件里另存为「CSV UTF-8」或 .xlsx 再导入".into(),
            )),
            other => other.map(str::to_owned),
        },
    }
}

/// 解析 CSV。分隔符（逗号、分号、Tab）自己认。
pub fn csv(bytes: &[u8]) -> Result<Table, ImportError> {
    let text = text_of(bytes)?;
    // Excel 有时在第一行写明分隔符。
    let (separator, body) = match text.strip_prefix("sep=").map(|r| (r.chars().next(), r)) {
        Some((Some(c), rest)) => (c, rest.split_once('\n').map_or("", |(_, b)| b)),
        _ => (separator(&text), text.as_str()),
    };
    let mut table = Table::default();
    let mut row = Vec::new();
    let mut cell = String::new();
    let (mut quoted, mut was_quoted) = (false, false);
    let mut cells = 0;
    let mut chars = body.chars().peekable();
    loop {
        match chars.next() {
            Some('"') if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            Some('"') if quoted => quoted = false,
            Some('"') if cell.trim().is_empty() && !was_quoted => {
                cell.clear();
                (quoted, was_quoted) = (true, true);
            }
            Some(c) if quoted => cell.push(c),
            Some('\r') if chars.peek() == Some(&'\n') => {}
            Some(c) if c != separator && c != '\n' && c != '\r' => cell.push(c),
            end => {
                if row.len() < MAX_COLUMNS {
                    row.push(Cell::from_text(&cell));
                } else if !cell.trim().is_empty() {
                    table.skip("超出列数上限的单元格");
                }
                cell.clear();
                was_quoted = false;
                if end != Some(separator) {
                    let mut row = std::mem::take(&mut row);
                    let used = row.iter().rposition(|c| !c.is_empty());
                    row.truncate(used.map_or(0, |i| i + 1));
                    row.shrink_to_fit();
                    if !row.is_empty() {
                        cells += row.len();
                        if cells > MAX_CELLS {
                            return Err(ImportError::TooManyCells { limit: MAX_CELLS });
                        }
                        table.rows.push(row);
                    }
                    if table.rows.len() > MAX_TOPICS {
                        return Err(ImportError::TooManyTopics { limit: MAX_TOPICS });
                    }
                }
                if end.is_none() {
                    return Ok(table);
                }
            }
        }
    }
}

/// 前几行里，引号外面哪种分隔符最多。
fn separator(text: &str) -> char {
    let mut counts = [(',', 0usize), (';', 0), ('\t', 0)];
    let (mut quoted, mut lines) = (false, 0);
    for c in text.chars().take(64 * 1024) {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => {
                lines += 1;
                if lines == 10 {
                    break;
                }
            }
            _ if !quoted => {
                for (s, n) in &mut counts {
                    *n += usize::from(*s == c);
                }
            }
            _ => {}
        }
    }
    let mut best = counts[0];
    for c in counts {
        if c.1 > best.1 {
            best = c;
        }
    }
    best.0
}
