//! 主题里的小表格，存在扩展 `ramo.table`：`{rows: [["单元格", …], …], header: 第一行是不是表头}`。
//! 千枝自己的写法。别的软件打开时看不到，另存时会不会留下未经原版确认。

use mm_model::Extra;
use serde_json::Value;

pub const GRID: &str = "ramo.table";
/// 再大就该单独做一张表了：每个格子都要量字、折行。
pub const MAX_ROWS: usize = 100;
pub const MAX_COLUMNS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    /// 每行格数相同，至少一行一列。
    pub rows: Vec<Vec<String>>,
    pub header: bool,
}

impl Grid {
    pub fn of(extra: &Extra) -> Option<Self> {
        Self::parse(crate::numbers::extension(extra, GRID)?)
    }

    /// 认不出来的内容返回 `None`：不画，也不改。
    pub fn parse(content: &Value) -> Option<Self> {
        let header = match content.get("header") {
            None => false,
            Some(v) => v.as_bool()?,
        };
        let cell = |v: &Value| v.as_str().map(str::to_owned);
        let row = |v: &Value| v.as_array()?.iter().map(cell).collect::<Option<Vec<_>>>();
        let rows = content.get("rows")?.as_array()?;
        let rows = rows.iter().map(row).collect::<Option<Vec<_>>>()?;
        Self { rows, header }.squared()
    }

    /// 短的行补上空格子。没有格子或超过上限时返回 `None`。
    pub fn squared(mut self) -> Option<Self> {
        let columns = self.columns();
        if columns == 0 || columns > MAX_COLUMNS || self.rows.len() > MAX_ROWS {
            return None;
        }
        for row in &mut self.rows {
            row.resize(columns, String::new());
        }
        Some(self)
    }

    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    pub fn cells(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().flatten().map(String::as_str)
    }
}
