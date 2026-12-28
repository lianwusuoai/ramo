//! `topic.table`、`topic.table.cell`：主题里的小表格。内容的写法见 `mm_style::grid`。

use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::{Args, flag, id_of, index, required_topic, table, text};
use crate::{CommandError, Session};
use mm_layout::{GRID, Grid, MAX_COLUMNS, MAX_ROWS};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

const CELL_MAX: usize = 2000;

/// 主题里的小表格。没有或认不出来时为 `None`。
pub fn topic_grid(session: &Session, key: TopicKey) -> Option<Grid> {
    Grid::of(&session.doc().topic(key)?.extra)
}

/// 从表格软件或网页拷来的文字拆成一格一格。
pub fn table_cells(text: &str) -> Vec<Vec<String>> {
    table::cells(text)
}

/// 扩展里的整个对象，和从中认出来的表格。
type Saved = (Map<String, Value>, Grid);

/// 现有的内容，连同不认识的键。
fn saved(session: &Session, key: TopicKey) -> Result<Option<Saved>, CommandError> {
    let Some((_, content)) = extension(session, Owner::Topic(key), GRID)? else {
        return Ok(None);
    };
    match (Grid::parse(&content), content) {
        (Some(grid), Value::Object(map)) => Ok(Some((map, grid))),
        _ => Err(unknown_shape(GRID)),
    }
}

fn store(
    session: &mut Session,
    key: TopicKey,
    mut map: Map<String, Value>,
    grid: &Grid,
) -> Result<Value, CommandError> {
    if grid.cells().any(|c| c.chars().count() > CELL_MAX) {
        return Err(CommandError::BadArgs(format!(
            "一个格子最多 {CELL_MAX} 个字"
        )));
    }
    map.insert("rows".into(), json!(grid.rows));
    map.insert("header".into(), json!(grid.header));
    let changed = set_extension(session, Owner::Topic(key), GRID, Some(Value::Object(map)))?;
    Ok(json!({
        "topic": id_of(session, key),
        "rows": grid.rows,
        "header": grid.header,
        "changed": changed,
    }))
}

/// 表格的格子：一行一个数组。数字和真假照字面写成文字，空值是空格子。
fn rows_of(value: &Value) -> Option<Vec<Vec<String>>> {
    let cell = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => Some(String::new()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    };
    let row = |v: &Value| v.as_array()?.iter().map(cell).collect::<Option<Vec<_>>>();
    value.as_array()?.iter().map(row).collect()
}

pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if flag(args, "clear") == Some(true) {
        let changed = saved(session, key)?.is_some()
            && set_extension(session, Owner::Topic(key), GRID, None)?;
        return Ok(json!({"topic": id_of(session, key), "rows": null, "changed": changed}));
    }
    let rows = match (args.get("rows"), text(args, "text")) {
        (Some(_), Some(_)) => {
            return Err(CommandError::BadArgs("rows 和 text 只能给一个".into()));
        }
        (Some(rows), None) => Some(rows_of(rows).ok_or_else(|| {
            CommandError::BadArgs(
                "rows 是一行一个数组，格子是文字，如 [[\"项目\",\"数量\"],[\"苹果\",\"3\"]]".into(),
            )
        })?),
        (None, Some(text)) => Some(table::cells(text)),
        (None, None) => None,
    };
    let header = flag(args, "header");
    let now = saved(session, key)?;
    // 什么都不给就是查看，不改文件。
    if rows.is_none() && header.is_none() {
        let grid = now.map(|(_, grid)| grid);
        return Ok(json!({
            "topic": id_of(session, key),
            "rows": grid.as_ref().map(|g| &g.rows),
            "header": grid.as_ref().map(|g| g.header),
            "changed": false,
        }));
    }
    let (map, grid) = match (now, rows) {
        (None, None) => return Err(CommandError::BadArgs("这个主题里没有表格".into())),
        (now, rows) => {
            let (map, before) = now.unwrap_or_default();
            let fresh = before.rows.is_empty();
            let grid = Grid {
                rows: rows.unwrap_or(before.rows),
                header: header.unwrap_or(fresh || before.header),
            };
            (map, grid)
        }
    };
    let grid = grid.squared().ok_or_else(|| {
        CommandError::BadArgs(format!(
            "表格至少一行一列，最多 {MAX_ROWS} 行 {MAX_COLUMNS} 列"
        ))
    })?;
    store(session, key, map, &grid)
}

pub(super) fn cell(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let missing = || CommandError::BadArgs("缺少 row 或 column".into());
    let row = index(args, "row").ok_or_else(missing)?;
    let column = index(args, "column").ok_or_else(missing)?;
    let value = text(args, "text").unwrap_or_default();
    let (map, mut grid) =
        saved(session, key)?.ok_or_else(|| CommandError::BadArgs("这个主题里没有表格".into()))?;
    let slot = grid.rows.get_mut(row).and_then(|r| r.get_mut(column));
    let Some(slot) = slot else {
        return Err(CommandError::BadArgs(format!(
            "没有这一格：表格有 {} 行 {} 列，行和列都从 0 数起",
            grid.rows.len(),
            grid.columns()
        )));
    };
    *slot = value.to_owned();
    store(session, key, map, &grid)
}
