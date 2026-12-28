//! 拖动树型表格的竖格线改列宽，双击格线回到自动宽度。松手时执行一条命令，一次撤销。

use crate::App;
use eframe::egui::{Painter, Pos2, Stroke};
use mm_layout::SheetLayout;
use serde_json::json;

/// 离格线多近算抓住，屏幕上的点数。
const GRAB: f32 = 4.0;

/// 抓住的一条格线。坐标都是布局坐标。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColumnEdge {
    /// 格线左边那一列里的一个主题。
    pub key: mm_model::TopicKey,
    pub left: f32,
    pub x: f32,
}

impl ColumnEdge {
    fn width(&self, x: f32) -> usize {
        let limits = mm_session::commands::COLUMN_WIDTH;
        ((x - self.left).max(0.0).round() as usize).clamp(*limits.start(), *limits.end())
    }
}

/// `at` 附近有没有能拖的竖格线。
pub(crate) fn edge_at(layout: &SheetLayout, at: (f32, f32), zoom: f32) -> Option<ColumnEdge> {
    if !mm_session::commands::is_tree_table(layout) {
        return None;
    }
    let near = GRAB / zoom.max(0.01);
    layout
        .table_cells
        .iter()
        .filter(|c| (c.rect.right() - at.0).abs() <= near)
        .filter(|c| c.rect.y <= at.1 && at.1 <= c.rect.bottom())
        .find_map(|c| {
            // 横跨几列的格子右边也是最后那一列的边，换成那一列自己的格子。
            let own = layout.table_cells.iter().find(|o| {
                o.col_span == 1 && o.node.is_some() && (o.rect.right() - c.rect.right()).abs() < 0.5
            })?;
            Some(ColumnEdge {
                key: layout.nodes.get(own.node?)?.topic,
                left: own.rect.x,
                x: own.rect.right(),
            })
        })
}

impl App {
    /// 松手：`x` 是格线拖到的位置；`None` 回到自动宽度。
    pub(crate) fn set_column_width(&mut self, edge: ColumnEdge, x: Option<f32>) {
        let Some(topic) = self.id_of(edge.key) else {
            return;
        };
        let args = match x {
            Some(x) => json!({"topic": topic, "width": edge.width(x)}),
            None => json!({"topic": topic}),
        };
        self.run("structure.treeTable.columnWidth", args);
    }
}

/// 拖动时画一条竖线，标出松手后格线的位置。
pub(crate) fn paint(
    painter: &Painter,
    layout: &SheetLayout,
    edge: ColumnEdge,
    live: f32,
    point: impl Fn(f32, f32) -> Pos2,
) {
    let x = edge.left + edge.width(live) as f32;
    let cells = &layout.table_cells;
    let top = cells.iter().map(|c| c.rect.y).fold(f32::MAX, f32::min);
    let bottom = cells
        .iter()
        .map(|c| c.rect.bottom())
        .fold(f32::MIN, f32::max);
    painter.line_segment(
        [point(x, top), point(x, bottom)],
        Stroke::new(2.0, crate::canvas::SELECTION),
    );
}
