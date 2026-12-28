//! 主题里小表格的排版：列宽按内容，太长的折行，数字靠右。画布和导出共用这里算好的位置。

use crate::{Face, Rect, TextMeasurer, wrap::wrap_plain};
use mm_style::grid::Grid;

/// 一列最宽多少，再长就折行。
const COLUMN_MAX: f32 = 220.0;
const COLUMN_MIN: f32 = 28.0;
const PAD_X: f32 = 7.0;
const PAD_Y: f32 = 4.0;

/// 排好的小表格。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedGrid {
    /// 左上角，相对主题盒子左上角。
    pub x: f32,
    pub y: f32,
    /// 各列右边、各行下边到左上角的距离。
    pub columns: Vec<f32>,
    pub rows: Vec<f32>,
    pub header: bool,
    pub size: f32,
    pub line_height: f32,
    /// 折好行的文字和是否靠右，按行优先。
    cells: Vec<(String, bool)>,
}

/// 一行要画的字，位置相对主题盒子左上角。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLine<'a> {
    pub text: &'a str,
    /// 靠右时是右端，否则是左端。
    pub x: f32,
    pub top: f32,
    pub right: bool,
    pub header: bool,
}

/// 去掉常见的货币、百分号和千分位还是个数字，就靠右对齐。
fn is_number(text: &str) -> bool {
    let text = text.trim().trim_end_matches('%');
    let digits = text.trim_start_matches(['¥', '￥', '$', '€', '£', '+', '-', '−']);
    digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.replace(',', "").parse::<f64>().is_ok()
}

impl PlacedGrid {
    pub(crate) fn place(grid: &Grid, font_size: f32, measurer: &dyn TextMeasurer) -> Self {
        let size = font_size * 0.78;
        let mut line_height = size * 1.3;
        let mut columns = vec![COLUMN_MIN; grid.columns()];
        let mut rows = Vec::with_capacity(grid.rows.len());
        let mut cells = Vec::new();
        for (r, row) in grid.rows.iter().enumerate() {
            let mut lines = 1;
            for (text, column) in row.iter().zip(&mut columns) {
                let mut face = Face::plain(size);
                if grid.header && r == 0 {
                    face.weight = 700;
                }
                let shown = wrap_plain(text, face, COLUMN_MAX, measurer);
                let mut count = 0;
                for line in shown.split('\n') {
                    let m = measurer.measure_face(line, &face);
                    *column = column.max(m.w + PAD_X * 2.0);
                    line_height = line_height.max(m.h);
                    count += 1;
                }
                lines = lines.max(count);
                cells.push((shown, face.weight < 700 && is_number(text)));
            }
            rows.push(lines);
        }
        let mut x = 0.0;
        for column in &mut columns {
            x += *column;
            *column = x;
        }
        let mut y = 0.0;
        let rows = rows
            .into_iter()
            .map(|lines| {
                y += lines as f32 * line_height + PAD_Y * 2.0;
                y
            })
            .collect();
        Self {
            x: 0.0,
            y: 0.0,
            columns,
            rows,
            header: grid.header,
            size,
            line_height,
            cells,
        }
    }

    /// 整个表格的范围，相对主题盒子左上角。
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.columns.last().copied().unwrap_or(0.0),
            h: self.rows.last().copied().unwrap_or(0.0),
        }
    }

    /// 表头的底，没有表头时为 `None`。
    pub fn header_rect(&self) -> Option<Rect> {
        let h = *self.rows.first().filter(|_| self.header)?;
        Some(Rect { h, ..self.rect() })
    }

    /// 全部格线，连外框，两端相对主题盒子左上角。
    pub fn rules(&self) -> impl Iterator<Item = [(f32, f32); 2]> + '_ {
        let all = self.rect();
        let down = std::iter::once(0.0).chain(self.columns.iter().copied());
        let across = std::iter::once(0.0).chain(self.rows.iter().copied());
        down.map(move |x| [(all.x + x, all.y), (all.x + x, all.bottom())])
            .chain(across.map(move |y| [(all.x, all.y + y), (all.right(), all.y + y)]))
    }

    /// 要画的每一行字。
    pub fn lines(&self) -> impl Iterator<Item = GridLine<'_>> {
        let columns = self.columns.len().max(1);
        self.cells.iter().enumerate().flat_map(move |(i, cell)| {
            let (row, column) = (i / columns, i % columns);
            let before = |list: &[f32], at: usize| match at {
                0 => 0.0,
                _ => list.get(at - 1).copied().unwrap_or(0.0),
            };
            let (text, right) = cell;
            let x = match right {
                true => self.columns.get(column).copied().unwrap_or(0.0) - PAD_X,
                false => before(&self.columns, column) + PAD_X,
            };
            let top = self.y + before(&self.rows, row) + PAD_Y;
            text.split('\n')
                .enumerate()
                .filter(|(_, line)| !line.is_empty())
                .map(move |(n, line)| GridLine {
                    text: line,
                    x: self.x + x,
                    top: top + n as f32 * self.line_height,
                    right: *right,
                    header: self.header && row == 0,
                })
        })
    }

    /// 这一点（相对主题盒子左上角）在第几行第几列。
    pub fn cell_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let (x, y) = (x - self.x, y - self.y);
        let at = |list: &[f32], v: f32| {
            (v >= 0.0)
                .then(|| list.iter().position(|end| v < *end))
                .flatten()
        };
        Some((at(&self.rows, y)?, at(&self.columns, x)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_numbers_are_right_aligned() {
        for yes in ["12", "-3.5", "¥1,200", "85%", "+7"] {
            assert!(is_number(yes), "{yes}");
        }
        for no in ["", "1月", "2026-12-27", "inf", "-", "v1.2"] {
            assert!(!is_number(no), "{no}");
        }
    }
}
