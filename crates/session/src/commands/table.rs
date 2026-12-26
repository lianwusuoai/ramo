//! 从 Excel、WPS、网页里拷来的表格变成主题。
//!
//! 表格拷出来是用 Tab 隔开的文字。两种变法：
//! - `levels`：一列是一级。左边一列有重复或合并过的单元格时用，例如「省 → 市 → 区」；
//! - `records`：一行是一个主题，第一行当表头，其余各列写成「表头：内容」。

use crate::{CommandError, Session};
use mm_model::{Op, TopicKey};

const MAX_CELLS: usize = 20_000;

/// 按 Tab 和换行拆开，认得 Excel 给带换行的单元格加的引号。
pub(super) fn cells(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let Some(row) = rows.last_mut() else {
            break;
        };
        let start = row.last().is_some_and(String::is_empty);
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                if let Some(cell) = row.last_mut() {
                    cell.push('"');
                }
            }
            '"' if quoted => quoted = false,
            '"' if start && closes(chars.clone()) => quoted = true,
            '\t' if !quoted => row.push(String::new()),
            '\n' if !quoted => rows.push(vec![String::new()]),
            '\r' => {}
            _ => {
                if let Some(cell) = row.last_mut() {
                    cell.push(c);
                }
            }
        }
    }
    for cell in rows.iter_mut().flatten() {
        *cell = cell.trim().to_owned();
    }
    rows.retain(|row| row.iter().any(|c| !c.is_empty()));
    rows
}

/// 单元格开头的引号在后面有配对，而且配对后面就是单元格结尾。
fn closes(mut rest: std::iter::Peekable<std::str::Chars>) -> bool {
    while let Some(c) = rest.next() {
        if c == '"' {
            match rest.peek() {
                Some('"') => {
                    rest.next();
                }
                None | Some('\t' | '\n' | '\r') => return true,
                _ => return false,
            }
        }
    }
    false
}

/// 看着像表格就拆开：各行一样多格，至少两格，而且有字后面跟着 Tab 的行。
/// 用 Tab 缩进的大纲每行只有一处有字，不算表格。
pub(super) fn rows(text: &str) -> Option<Vec<Vec<String>>> {
    let rows = cells(text);
    let width = rows.first()?.len();
    let filled = |row: &Vec<String>| row.iter().filter(|c| !c.is_empty()).count();
    (width >= 2 && rows.iter().all(|r| r.len() == width) && rows.iter().any(|r| filled(r) >= 2))
        .then_some(rows)
}

/// 左边一列有空着的，或者连着几行一样：一列是一级。
fn has_levels(rows: &[Vec<String>]) -> bool {
    rows.windows(2).any(|w| {
        w[1].first()
            .is_none_or(|c| c.is_empty() || w[0].first() == Some(c))
    })
}

pub(super) fn insert(
    session: &mut Session,
    parent: TopicKey,
    rows: &[Vec<String>],
    mode: Option<&str>,
) -> Result<Vec<String>, CommandError> {
    if rows.iter().map(Vec::len).sum::<usize>() > MAX_CELLS {
        return Err(CommandError::BadArgs(format!(
            "表格太大，一次最多 {MAX_CELLS} 格"
        )));
    }
    let mut top = Vec::new();
    let levels = match mode {
        Some("levels") => true,
        Some("records") => false,
        _ => rows.len() < 2 || has_levels(rows),
    };
    if levels {
        // 每一级上次放的内容和主题；和上一行一样或空着的接着用。
        let mut path: Vec<(String, TopicKey)> = Vec::new();
        for row in rows {
            let mut under = parent;
            let mut same = true;
            for (level, cell) in row.iter().enumerate() {
                if cell.is_empty() {
                    if same && let Some((_, key)) = path.get(level) {
                        // 合并过的单元格：这一行右边还有内容才算接着上面的。
                        if row[level + 1..].iter().any(|c| !c.is_empty()) {
                            under = *key;
                        }
                    }
                    continue;
                }
                let last = row[level + 1..].iter().all(String::is_empty);
                if same
                    && !last
                    && let Some((_, key)) = path.get(level).filter(|(text, _)| text == cell)
                {
                    under = *key;
                    continue;
                }
                same = false;
                let (key, id) = add(session, under, cell)?;
                if under == parent {
                    top.push(id);
                }
                // 中间空着的列也占一格，右边的才对得上自己那一列。
                path.truncate(level);
                while path.len() < level {
                    path.push((String::new(), under));
                }
                path.push((cell.clone(), key));
                under = key;
            }
        }
        return Ok(top);
    }
    let Some((head, body)) = rows.split_first() else {
        return Ok(top);
    };
    for row in body {
        let Some(at) = row.iter().position(|c| !c.is_empty()) else {
            continue;
        };
        let (key, id) = add(session, parent, &row[at])?;
        top.push(id);
        for (i, cell) in row.iter().enumerate().skip(at + 1) {
            if cell.is_empty() {
                continue;
            }
            match head.get(i).filter(|h| !h.is_empty()) {
                Some(name) => add(session, key, &format!("{name}：{cell}"))?,
                None => add(session, key, cell)?,
            };
        }
    }
    Ok(top)
}

fn add(
    session: &mut Session,
    parent: TopicKey,
    title: &str,
) -> Result<(TopicKey, String), CommandError> {
    let (topic, id) = session.new_topic(title.to_owned())?;
    let index = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    session.apply(Op::Attach {
        topic,
        parent,
        index,
    })?;
    Ok((topic, id))
}
