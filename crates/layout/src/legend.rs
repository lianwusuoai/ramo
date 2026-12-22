//! 标记图例（P1 #263）：画布实际用到的标记统计与图例框几何。
//!
//! 导出（mm-export）和桌面画布共用这一份计算，会话层的 `marker.legend`
//! 也用 [`legend_entries`] 生成条目，三处结果一致。只读文档与布局结果。
//!
//! serde_json 不在本 crate 的依赖白名单里，扩展字段的值靠 `mm_model::Extra`
//! 的类型推断调用方法，不在签名里具名（与 table.rs 同理）。

use crate::{Rect, SheetLayout, TextMeasurer};
use mm_model::{Document, Extra};
use std::collections::HashMap;

/// 图例的一个条目：画布上实际用到的一种标记（#263）。
#[derive(Clone, Debug, PartialEq)]
pub struct LegendEntry {
    pub marker_id: String,
    /// 画布内使用这种标记的次数。
    pub count: u64,
    /// 第一个用到它的主题 id（文档先序）。
    pub first_topic: String,
    /// 显示名：legend.markers 里的说明 → 自定义标记组里的名称 → 标记 id。
    pub name: String,
}

/// 图例里的一行：标记图标 + 名称。坐标为布局坐标。
#[derive(Clone, Debug)]
pub struct LegendRow {
    pub marker_id: String,
    /// 图标左上角与边长（标记画法按单位方格缩放）。
    pub icon: (f32, f32, f32),
    /// 名称文字的基线起点。
    pub text: (f32, f32),
    pub name: String,
}

/// 要画的图例框（legend.visibility 为 visible 且画布用到了标记时才有）。
#[derive(Clone, Debug)]
pub struct LegendDraw {
    pub body: Rect,
    /// 标题「图例」的基线起点。
    pub title: (f32, f32),
    /// 标题文字，默认「图例」，导出时按界面语言替换。
    pub heading: String,
    pub rows: Vec<LegendRow>,
}

/// 画布实际使用的标记及显示名（显式栈先序遍历，按首次出现顺序）。
///
/// `legend` 是画布的 legend 对象（读其中 `markers.<id>.name` 说明）；会话层在
/// 写回前传入新值，导出层传入文件里的值——两边共用这一份统计。
pub fn legend_entries(doc: &Document, sheet: usize, legend: Option<&Extra>) -> Vec<LegendEntry> {
    let Some(sheet_obj) = doc.sheets().get(sheet) else {
        return Vec::new();
    };
    let mut entries: Vec<LegendEntry> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for key in doc.walk(sheet_obj.root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let Some(markers) = topic.extra.get("markers").and_then(|v| v.as_array()) else {
            continue;
        };
        for marker in markers {
            let Some(id) = marker.get("markerId").and_then(|v| v.as_str()) else {
                continue;
            };
            match index.get(id) {
                Some(&i) => entries[i].count += 1,
                None => {
                    index.insert(id.to_string(), entries.len());
                    entries.push(LegendEntry {
                        marker_id: id.to_string(),
                        count: 1,
                        first_topic: topic.id.clone(),
                        name: id.to_string(),
                    });
                }
            }
        }
    }
    let custom_groups = sheet_obj
        .extra
        .get("customMarkerGroups")
        .and_then(|v| v.as_array());
    for entry in &mut entries {
        let described = legend
            .and_then(|l| l.get("markers"))
            .and_then(|m| m.get(&entry.marker_id))
            .and_then(|d| d.get("name"))
            .and_then(|v| v.as_str());
        let custom = custom_groups.into_iter().flatten().find_map(|g| {
            g.get("markers")?.as_array()?.iter().find_map(|m| {
                (m.get("id").and_then(|v| v.as_str()) == Some(entry.marker_id.as_str()))
                    .then(|| m.get("name").and_then(|v| v.as_str()))
                    .flatten()
            })
        });
        if let Some(name) = described.or(custom) {
            entry.name = name.to_string();
        }
    }
    entries
}

/// 图例框几何（导出与桌面画布共用）。只在布局根是画布中心主题时给出。
///
/// 图例框几何。位置取 legend.position（左上角，按布局坐标解读，与专区同一约定，
/// 未经原版确认）；没有位置时放在内容右侧、与内容顶边对齐。
/// 框内排版（标题行、每行图标 16 + 间距 8 + 名称、内边距 10）是本软件的设计，
/// 不是原版尺寸。
pub fn legend_layout(
    doc: &Document,
    sheet: usize,
    layout: &SheetLayout,
    measurer: &dyn TextMeasurer,
) -> Option<LegendDraw> {
    const PAD: f32 = 10.0;
    const TITLE_H: f32 = 22.0;
    const ROW_H: f32 = 22.0;
    const ICON: f32 = 16.0;
    const GAP: f32 = 8.0;
    const NAME_FONT: f32 = 13.0;
    let sheet_obj = doc.sheets().get(sheet)?;
    // 图例属于整张画布：分支导出、聚焦等布局根不是中心主题的情况不画。
    if layout.nodes.first().map(|n| n.topic) != Some(sheet_obj.root) {
        return None;
    }
    let legend = sheet_obj.extra.get("legend")?.as_object()?;
    if legend.get("visibility").and_then(|v| v.as_str()) != Some("visible") {
        return None;
    }
    let entries = legend_entries(doc, sheet, Some(legend));
    if entries.is_empty() {
        return None;
    }
    let coord = |k: &str| {
        legend
            .get("position")
            .and_then(|p| p.get(k))
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && v.abs() <= 1e7)
            .map(|v| v as f32)
    };
    let (x, y) = match (coord("x"), coord("y")) {
        (Some(x), Some(y)) => (x, y),
        _ => (layout.bounds.right() + 40.0, layout.bounds.y),
    };
    let name_w = entries
        .iter()
        .map(|e| measurer.measure(&e.name, NAME_FONT).w)
        .fold(0.0, f32::max);
    let title_w = measurer.measure("图例", 14.0).w;
    let w = (PAD * 2.0 + ICON + GAP + name_w)
        .max(PAD * 2.0 + title_w)
        .max(100.0);
    let h = PAD * 2.0 + TITLE_H + ROW_H * entries.len() as f32;
    let rows = entries
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let top = y + PAD + TITLE_H + ROW_H * i as f32;
            LegendRow {
                marker_id: e.marker_id,
                icon: (x + PAD, top + (ROW_H - ICON) / 2.0, ICON),
                text: (x + PAD + ICON + GAP, top + ROW_H / 2.0 + NAME_FONT * 0.35),
                name: e.name,
            }
        })
        .collect();
    Some(LegendDraw {
        body: Rect { x, y, w, h },
        title: (x + PAD, y + PAD + 14.0),
        heading: "图例".into(),
        rows,
    })
}
