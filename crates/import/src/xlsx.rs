//! Excel（.xlsx）工作表的读法：只取值，不算公式（用文件里存好的结果），不看颜色和图表。

use crate::table::{Cell, MAX_CELLS, MAX_COLUMNS, Table};
use crate::table_value::{Order, date, from_days};
use crate::xml::{document, name};
use crate::{ImportError, MAX_TOPICS, is_web_link};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap};

/// 按名字取包里的一个部件；没有时返回空。解压大小由调用方限制。
pub type Part<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<u8>>, ImportError>;

fn text(bytes: &[u8]) -> Result<&str, ImportError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

fn all<'a, 'i>(doc: &'a Document<'i>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    doc.descendants().filter(move |n| name(n) == tag)
}

/// 不带命名空间前缀的属性（`r:id` 也按 `id` 找，优先带前缀的）。
fn relation<'a>(node: &Node<'a, '_>) -> Option<&'a str> {
    let ids = node.attributes().filter(|a| a.name() == "id");
    ids.max_by_key(|a| a.namespace().is_some())
        .map(|a| a.value())
}

/// `关系编号 → 目标`。
fn relations(read: Part, part: &str) -> Result<HashMap<String, String>, ImportError> {
    let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
    let Some(bytes) = read(&format!("{folder}/_rels/{file}.rels"))? else {
        return Ok(HashMap::new());
    };
    let doc = document(text(&bytes)?)?;
    let pairs = all(&doc, "Relationship")
        .filter_map(|r| Some((r.attribute("Id")?.into(), r.attribute("Target")?.into())));
    Ok(pairs.collect())
}

/// 读第 `which` 张工作表。返回这张表和全部工作表的名字。
pub fn parse(read: Part, which: usize) -> Result<(Table, Vec<String>), ImportError> {
    let missing = |what: &str| ImportError::Malformed(format!("Excel 文件里缺少 {what}"));
    let book_bytes = read("xl/workbook.xml")?.ok_or_else(|| missing("xl/workbook.xml"))?;
    let book = document(text(&book_bytes)?)?;
    let sheets: Vec<(String, Option<&str>)> = all(&book, "sheet")
        .map(|s| (s.attribute("name").unwrap_or("").into(), relation(&s)))
        .collect();
    let names: Vec<String> = sheets.iter().map(|s| s.0.clone()).collect();
    let (title, id) = sheets
        .get(which)
        .ok_or_else(|| ImportError::Malformed(format!("没有第 {} 张工作表", which + 1)))?;
    let targets = relations(read, "xl/workbook.xml")?;
    let target = id
        .and_then(|id| targets.get(id))
        .ok_or_else(|| missing("工作表"))?;
    let part = match target.strip_prefix('/') {
        Some(whole) => whole.to_owned(),
        None => format!("xl/{target}"),
    };
    let strings = match read("xl/sharedStrings.xml")? {
        Some(bytes) => shared(&document(text(&bytes)?)?),
        None => Vec::new(),
    };
    let formats = match read("xl/styles.xml")? {
        Some(bytes) => Formats::new(&document(text(&bytes)?)?),
        None => Formats::default(),
    };
    let from_1904 = all(&book, "workbookPr")
        .any(|p| matches!(p.attribute("date1904"), Some("1" | "true" | "on")));
    let bytes = read(&part)?.ok_or_else(|| missing(&part))?;
    let sheet = document(text(&bytes)?)?;
    let mut table = Table {
        name: Some(title.clone()).filter(|t| !t.trim().is_empty()),
        ..Table::default()
    };
    // 键是原来的行号，最后去掉空行再排紧。
    let mut rows: BTreeMap<usize, Vec<Cell>> = BTreeMap::new();
    let mut next_row = 0;
    let mut total = 0;
    for row in all(&sheet, "row") {
        let given = row.attribute("r").and_then(|r| r.parse::<usize>().ok());
        let at = given.and_then(|r| r.checked_sub(1)).unwrap_or(next_row);
        next_row = at + 1;
        let mut cells: Vec<Cell> = Vec::new();
        let mut next = 0;
        for c in row.children().filter(|n| name(n) == "c") {
            let column = c.attribute("r").and_then(place).map_or(next, |p| p.1);
            next = column + 1;
            let value = formats.value(&c, &strings, from_1904);
            if value.is_empty() {
                continue;
            }
            if column >= MAX_COLUMNS {
                table.skip("超出列数上限的单元格");
                continue;
            }
            if cells.len() <= column {
                let more = column + 1 - cells.len();
                total += more;
                if total > MAX_CELLS {
                    return Err(ImportError::TooManyCells { limit: MAX_CELLS });
                }
                cells.reserve_exact(more);
                cells.resize(column + 1, Cell::Empty);
            }
            cells[column] = value;
        }
        if !cells.is_empty() {
            rows.insert(at, cells);
        }
        if rows.len() > MAX_TOPICS {
            return Err(ImportError::TooManyTopics { limit: MAX_TOPICS });
        }
    }
    fill_merged(&sheet, &mut rows, MAX_CELLS - total)?;
    let order: HashMap<usize, usize> = rows.keys().enumerate().map(|(i, &r)| (r, i)).collect();
    let targets = relations(read, &part)?;
    for link in all(&sheet, "hyperlink") {
        let at = link.attribute("ref").and_then(place);
        let url = relation(&link).and_then(|id| targets.get(id));
        if let (Some((row, column)), Some(url)) = (at, url)
            && let Some(&row) = order.get(&row)
            && is_web_link(url)
        {
            table.links.insert((row, column), url.clone());
        }
    }
    table.rows = rows.into_values().collect();
    Ok((table, names))
}

/// `C5` → （行 4，列 2）；区域取左上角。
fn place(reference: &str) -> Option<(usize, usize)> {
    let split = reference.find(|c: char| c.is_ascii_digit())?;
    let (letters, rest) = reference.split_at(split);
    let mut column = 0usize;
    for b in letters.bytes().filter(|b| *b != b'$') {
        let digit = b
            .to_ascii_uppercase()
            .checked_sub(b'A')
            .filter(|d| *d < 26)?;
        column = column
            .checked_mul(26)?
            .checked_add(usize::from(digit) + 1)?;
    }
    let end = rest.find(|c: char| !c.is_ascii_digit());
    let row: usize = rest[..end.unwrap_or(rest.len())].parse().ok()?;
    Some((row.checked_sub(1)?, column.checked_sub(1)?))
}

/// 竖着合并的单元格，每一行都有这个值，例如几行任务共用一个负责人。
fn fill_merged(
    sheet: &Document,
    rows: &mut BTreeMap<usize, Vec<Cell>>,
    mut budget: usize,
) -> Result<(), ImportError> {
    for merge in all(sheet, "mergeCell") {
        let Some((from, to)) = merge.attribute("ref").and_then(|r| r.split_once(':')) else {
            continue;
        };
        let (Some((top, left)), Some((bottom, _))) = (place(from), place(to)) else {
            continue;
        };
        let value = rows.get(&top).and_then(|r| r.get(left)).cloned();
        let Some(value) = value.filter(|v| !v.is_empty()) else {
            continue;
        };
        if bottom <= top {
            continue;
        }
        for (_, row) in rows.range_mut(top + 1..=bottom) {
            // 已经有的格子也算一次，免得很多重叠的合并区域反复扫同几行。
            let cost = (left + 1).saturating_sub(row.len()).max(1);
            budget = budget
                .checked_sub(cost)
                .ok_or(ImportError::TooManyCells { limit: MAX_CELLS })?;
            if row.len() <= left {
                row.resize(left + 1, Cell::Empty);
            }
            if let Some(cell) = row.get_mut(left).filter(|c| c.is_empty()) {
                *cell = value.clone();
            }
        }
    }
    Ok(())
}

/// 共享字符串。注音（rPh）不算正文。
fn shared(doc: &Document) -> Vec<String> {
    all(doc, "si").map(|si| plain(&si)).collect()
}

fn plain(node: &Node) -> String {
    let inside = |n: &Node| n.ancestors().any(|a| name(&a) == "rPh");
    node.descendants()
        .filter(|n| name(n) == "t" && !inside(n))
        .filter_map(|n| n.text())
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Date,
    Time,
    /// `[h]:mm`，累计的时长，可以超过 24 小时。
    Elapsed,
}

/// 单元格样式编号 → 显示成数字、日期还是时间。
#[derive(Default)]
struct Formats(Vec<Kind>);

impl Formats {
    fn new(doc: &Document) -> Self {
        let custom: HashMap<&str, Kind> = all(doc, "numFmt")
            .filter_map(|f| {
                Some((
                    f.attribute("numFmtId")?,
                    kind_of(f.attribute("formatCode")?),
                ))
            })
            .collect();
        let styles = all(doc, "cellXfs")
            .flat_map(|x| x.children().filter(|n| name(n) == "xf").collect::<Vec<_>>());
        let kinds = styles.map(|xf| {
            let id = xf.attribute("numFmtId").unwrap_or("0");
            custom
                .get(id)
                .copied()
                .unwrap_or_else(|| match id.parse().unwrap_or(0) {
                    14..=17 | 22 | 27..=31 | 36 | 50..=54 | 57 | 58 => Kind::Date,
                    18..=21 | 32..=35 | 45..=47 | 55 | 56 => Kind::Time,
                    _ => Kind::Plain,
                })
        });
        Self(kinds.collect())
    }

    fn value(&self, cell: &Node, strings: &[String], from_1904: bool) -> Cell {
        let raw = cell
            .children()
            .find(|n| name(n) == "v")
            .and_then(|v| v.text())
            .unwrap_or("")
            .trim();
        match cell.attribute("t").unwrap_or("n") {
            "s" => {
                let found = raw.parse().ok().and_then(|i: usize| strings.get(i));
                found.map_or(Cell::Empty, |s| Cell::from_text(s))
            }
            "inlineStr" => Cell::from_text(&plain(cell)),
            "str" => Cell::from_text(raw),
            "b" => Cell::Text(if raw == "1" { "TRUE" } else { "FALSE" }.into()),
            "d" => date(raw, Order::Unknown).map_or_else(|| Cell::from_text(raw), Cell::Date),
            // 公式出错的格子（#N/A 等）没有值。
            "e" => Cell::Empty,
            _ => {
                let Some(number) = raw.parse::<f64>().ok().filter(|n| n.is_finite()) else {
                    return Cell::from_text(raw);
                };
                let style = cell.attribute("s").and_then(|s| s.parse::<usize>().ok());
                let kind = style.and_then(|s| self.0.get(s)).copied();
                match kind.unwrap_or(Kind::Plain) {
                    Kind::Plain => Cell::Number(number),
                    kind => moment(number, kind, from_1904).unwrap_or(Cell::Number(number)),
                }
            }
        }
    }
}

/// 自定义格式里有没有年、日或时。引号里的字、方括号和转义的字符不算。
fn kind_of(code: &str) -> Kind {
    let (mut quoted, mut bracket, mut escaped) = (false, false, false);
    let mut kind = Kind::Plain;
    let mut month = false;
    // 分号后面是负数和零的写法，不看。
    let mut rest = code.split(';').next().unwrap_or("").chars();
    while let Some(c) = rest.next() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' if elapsed(rest.as_str()) => return Kind::Elapsed,
            '\\' | '_' | '*' => escaped = true,
            '[' => bracket = true,
            ']' => bracket = false,
            _ if bracket => {}
            'y' | 'Y' | 'd' | 'D' | 'e' if c != 'e' || code.contains('m') => return Kind::Date,
            'h' | 'H' | 's' | 'S' => kind = Kind::Time,
            'm' | 'M' => month = true,
            _ => {}
        }
    }
    // 只有 m、没有时和秒，m 就是月份。
    match kind {
        Kind::Plain if month => Kind::Date,
        _ => kind,
    }
}

/// 方括号里只有时、分或秒，例如 `[h]`、`[mm]`；`[Red]`、`[$-409]` 不是。
fn elapsed(rest: &str) -> bool {
    rest.split_once(']').is_some_and(|(inside, _)| {
        matches!(
            inside.to_ascii_lowercase().as_str(),
            "h" | "hh" | "m" | "mm" | "s" | "ss"
        )
    })
}

/// Excel 的日期是天数，小数部分是时间。
fn moment(serial: f64, kind: Kind, from_1904: bool) -> Option<Cell> {
    // 9999-12-31 之后和负数不是日期。
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let minutes = (serial * 1440.0).round() as i64;
    let (day, minute) = (minutes.div_euclid(1440), minutes.rem_euclid(1440));
    let clock = format!("{:02}:{:02}", minute / 60, minute % 60);
    if kind == Kind::Elapsed {
        return Some(Cell::Text(format!("{}:{:02}", minutes / 60, minute % 60)));
    }
    if kind == Kind::Time && day == 0 {
        return Some(Cell::Text(clock));
    }
    // Excel 把 1900 年当闰年，1900-02-29 之前差一天。
    let base = match from_1904 {
        true => 24_107,
        false => 25_569 - i64::from(day < 60),
    };
    let (y, m, d) = from_days(day - base);
    let mut out = format!("{y:04}-{m:02}-{d:02}");
    if minute != 0 {
        out = format!("{out} {clock}");
    }
    Some(Cell::Date(out))
}
