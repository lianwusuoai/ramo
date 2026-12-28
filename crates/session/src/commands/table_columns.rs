//! `structure.treeTable.columnWidth`：改树型表格一整列的宽度。
//!
//! 写的是这一列各主题自己的 `customWidth`，和单独设主题宽度同一个字段，
//! 用 Xmind 打开也是这个宽度。

use super::fields::{Owner, set_extension, set_field};
use super::{Args, id_of, index, required_topic};
use crate::{CommandError, Session};
use mm_layout::{Metrics, SheetLayout, Structure, TableCell, layout_sheet};
use mm_model::TopicKey;
use serde_json::{Value, json};

/// 列宽的可用范围。上限和主题宽度一致。
pub const COLUMN_WIDTH: std::ops::RangeInclusive<usize> = 40..=3000;

/// 这份布局是不是树型表格。
pub fn is_tree_table(layout: &SheetLayout) -> bool {
    matches!(
        layout.structure,
        Structure::TreeTable
            | Structure::TreeTableTop
            | Structure::TreeTableRight
            | Structure::TreeTableBottom
    )
}

/// `node` 所在列的格子：正好占这一列的，和从别的列横跨过来的。
fn column(layout: &SheetLayout, node: usize) -> Option<(f32, Vec<&TableCell>)> {
    let cells = || layout.table_cells.iter().filter(|c| c.table == 0);
    let own = cells().find(|c| c.node == Some(node) && c.col_span == 1)?;
    let (left, right) = (own.rect.x, own.rect.right());
    let all = cells()
        .filter(|c| c.rect.x < right - 0.5 && c.rect.right() > left + 0.5)
        .collect();
    Some((own.rect.w, all))
}

/// 横跨的格子把别的列撑宽了时，那些列先按现在的宽度定住，免得只拖一条线、整张表都在变。
fn stretched(layout: &SheetLayout, cells: &[&TableCell]) -> Vec<(TopicKey, Option<usize>)> {
    let mut held = Vec::new();
    for wide in cells.iter().filter(|c| c.col_span > 1) {
        let inside = |c: &&TableCell| {
            c.col_span == 1
                && c.rect.x >= wide.rect.x - 0.5
                && c.rect.right() <= wide.rect.right() + 0.5
        };
        for cell in layout.table_cells.iter().filter(inside) {
            let widest = layout
                .table_cells
                .iter()
                .filter(|c| c.col_span == 1 && (c.rect.x - cell.rect.x).abs() < 0.5)
                .filter_map(|c| Some(layout.nodes.get(c.node?)?.rect.w))
                .fold(0.0, f32::max);
            if widest + 0.5 < cell.rect.w
                && let Some(node) = cell.node.and_then(|i| layout.nodes.get(i))
            {
                held.push((node.topic, Some(cell.rect.w.round() as usize)));
            }
        }
    }
    held
}

pub(super) fn width(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let wanted = index(args, "width");
    if wanted.is_some_and(|w| !COLUMN_WIDTH.contains(&w)) {
        return Err(CommandError::BadArgs("列宽要在 40 到 3000 之间".into()));
    }
    let sheet = session
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let layout = layout_sheet(
        session.doc(),
        sheet,
        &mm_export::FontMeasurer,
        &Metrics::default(),
    )
    .filter(is_tree_table)
    .ok_or_else(|| CommandError::BadArgs("这张画布不是树型表格".into()))?;
    let found = layout
        .nodes
        .iter()
        .position(|n| n.topic == key)
        .and_then(|node| column(&layout, node));
    let (now, cells) = found.ok_or_else(|| {
        CommandError::BadArgs("请指定正好占一列的格子，横跨几列的格子没有自己的列宽".into())
    })?;
    let mut plan = Vec::new();
    if wanted.is_some() {
        plan.extend(stretched(&layout, &cells));
    }
    for cell in cells {
        let Some(node) = cell.node.and_then(|i| layout.nodes.get(i)) else {
            continue;
        };
        let width = match wanted {
            None => (cell.col_span == 1).then_some(None),
            Some(w) if cell.col_span == 1 => Some(Some(w)),
            // 横跨几列的格子内容太宽时会把整张表撑住，拖窄就没有效果，让它跟着折行。
            Some(w) => {
                let room = cell.rect.w - now + w as f32;
                (node.rect.w > room + 0.5).then(|| Some(room.floor().max(40.0) as usize))
            }
        };
        if let Some(width) = width {
            plan.push((node.topic, width));
        }
    }
    let mut changed = 0;
    for (key, width) in plan {
        let owner = Owner::Topic(key);
        let equal = set_extension(session, owner, "ramo.equalWidth", None)?;
        let own = set_field(session, owner, "customWidth", width.map(|w| json!(w)))?;
        changed += usize::from(equal || own);
    }
    Ok(json!({"topic": id_of(session, key), "width": wanted, "changed": changed}))
}
