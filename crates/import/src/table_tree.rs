//! 把表格变成主题树：一行一个主题。对应规则是本软件自定的。

use crate::table::{Cell, Table};
use crate::table_fill::Rows;
use crate::table_role::{Plan, Role};
use crate::table_value::{Order, date_order, typed};
use crate::{Builder, ImportError, Outline};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// 建主题树。`fallback` 是中心主题的标题。
pub fn build(table: &Table, plan: &Plan, fallback: &str) -> Result<Outline, ImportError> {
    let body = usize::from(plan.header)..table.rows.len();
    let column = |c: usize| body.clone().map(move |r| table.cell(r, c));
    let above_one = |c: usize| {
        column(c).any(|v| matches!(typed(v, Order::Unknown), Cell::Number(n) if n > 1.0))
    };
    let width = plan.columns.len();
    let rows = Rows {
        table,
        plan,
        orders: (0..width).map(|c| date_order(column(c))).collect(),
        above_one: (0..width).map(above_one).collect(),
    };
    let mut out = Builder::new();
    let levels: Vec<usize> = rows.columns(Role::Level).collect();
    if !levels.is_empty() {
        by_levels(&rows, body, &levels, &mut out)?;
    } else if rows.columns(Role::Parent).next().is_some() {
        by_parent(&rows, body, &mut out)?;
    } else {
        by_depth(&rows, body, &mut out)?;
    }
    let mut outline = out.finish(None, fallback);
    outline.skipped.clone_from(&table.skipped);
    // Excel 默认的「Sheet1」不值得当名字。
    let plain = |n: &String| {
        let rest = ["Sheet", "工作表", "シート", "시트"]
            .iter()
            .find_map(|p| n.strip_prefix(p));
        rest.is_some_and(|r| r.trim().bytes().all(|b| b.is_ascii_digit()))
    };
    outline.title = table.name.clone().filter(|n| !plain(n));
    Ok(outline)
}

/// 按层级列的数字分层；没有层级列时都在第一层。
fn by_depth(rows: &Rows, body: Range<usize>, out: &mut Builder) -> Result<(), ImportError> {
    let mut above: Vec<(f64, usize)> = Vec::new();
    for r in body {
        let depth = rows.text(r, Role::Depth).and_then(|d| d.parse().ok());
        let depth = depth.filter(|d: &f64| d.is_finite()).unwrap_or(0.0);
        while above.last().is_some_and(|(d, _)| *d >= depth) {
            above.pop();
        }
        let parent = above.last().map_or(0, |(_, node)| *node);
        let node = out.push(parent, rows.text(r, Role::Title).unwrap_or_default())?;
        above.push((depth, node));
        rows.fill(r, node, out);
    }
    Ok(())
}

/// 按上级的标题找上级。找不到的、绕成圈的放在第一层。
fn by_parent(rows: &Rows, body: Range<usize>, out: &mut Builder) -> Result<(), ImportError> {
    let title = |r: usize| rows.text(r, Role::Title).unwrap_or_default();
    let mut first: HashMap<String, usize> = HashMap::new();
    for r in body.clone() {
        first.entry(title(r)).or_insert(r);
    }
    let mut below: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut starts = Vec::new();
    for r in body.clone() {
        let above = rows.text(r, Role::Parent).and_then(|p| first.get(&p));
        match above.filter(|p| **p != r) {
            Some(&p) => below.entry(p).or_default().push(r),
            None => starts.push(r),
        }
    }
    let mut placed = HashSet::new();
    // 圈里的行从 starts 走不到，最后按原来的顺序补上。
    for start in starts.into_iter().chain(body) {
        let mut stack = vec![(0, start)];
        while let Some((parent, r)) = stack.pop() {
            if !placed.insert(r) {
                continue;
            }
            let node = out.push(parent, title(r))?;
            rows.fill(r, node, out);
            let next = below.get(&r).into_iter().flatten().rev();
            stack.extend(next.map(|&c| (node, c)));
        }
    }
    Ok(())
}

/// 一列一层：前面各层相同的行归到同一个分支，空着的格子沿用上一行。
/// 有标题列时，标题挂在最深一层下面。
fn by_levels(
    rows: &Rows,
    body: Range<usize>,
    levels: &[usize],
    out: &mut Builder,
) -> Result<(), ImportError> {
    let titled = rows.columns(Role::Title).next().is_some();
    // 每一层现在的文字和主题。
    let mut path: Vec<(String, usize)> = Vec::new();
    for r in body {
        let mut texts: Vec<String> = levels
            .iter()
            .map(|&c| rows.table.cell(r, c).text().trim().to_owned())
            .collect();
        let used = texts.iter().rposition(|t| !t.is_empty());
        texts.truncate(used.map_or(0, |i| i + 1));
        let last = texts.len();
        for (i, text) in texts.into_iter().enumerate() {
            // 没有标题列时，最后一格就是这一行的主题，写了一样的字也是新的一行。
            let own = i + 1 == last && !titled;
            let same = |(t, _): &(String, usize)| text.is_empty() || (*t == text && !own);
            if path.get(i).is_some_and(same) {
                continue;
            }
            path.truncate(i);
            let parent = path.last().map_or(0, |(_, node)| *node);
            // 空着而且上面也没有可沿用的，就挂在左边最近的一层。
            let node = match text.is_empty() {
                true => parent,
                false => out.push(parent, text.clone())?,
            };
            path.push((text, node));
        }
        if last > 0 {
            path.truncate(last);
        }
        let above = path.last().map_or(0, |(_, node)| *node);
        let node = match rows.text(r, Role::Title) {
            Some(title) => out.push(above, title)?,
            None => above,
        };
        if node != 0 {
            rows.fill(r, node, out);
        }
    }
    Ok(())
}
