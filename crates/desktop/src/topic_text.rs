//! 画布上主题里的文字和附属行：标题（含富文本分段）、编号、笔记卡片、任务行、表格格线，
//! 以及整张画布的标记图例。
//!
//! 和导出（`mm_export::draw_node`）画同样的布局结果，口径一致：
//! - 粗体：egui 没有粗体字形，按粗体的部分再画一遍、横向错开约 1/18 字号来加粗。
//! - 斜体、下划线、删除线用 egui 文本格式自带的绘制。
//! - 富文本分段的字重、颜色、字号覆盖主题样式；斜体和装饰线来自主题样式（与导出相同）。

use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui::text::{LayoutJob, TextFormat};
use mm_layout::{Placed, SheetLayout};

/// 粗体第二遍的横向偏移。
fn bold_offset(size: f32) -> f32 {
    (size / 18.0).max(0.5)
}

/// 字重是否算粗体：`bold`、`bolder` 或不小于 600 的数值。
pub(crate) fn is_bold_weight(weight: &str) -> bool {
    let weight = weight.trim();
    weight.eq_ignore_ascii_case("bold")
        || weight.eq_ignore_ascii_case("bolder")
        || weight.parse::<f32>().is_ok_and(|w| w >= 600.0)
}

/// 文字的一段：内容、字号（屏幕像素）、颜色和字形。
struct Run<'a> {
    text: &'a str,
    size: f32,
    color: Color32,
    bold: bool,
}

#[derive(Clone, Copy)]
struct Decor {
    italic: bool,
    underline: bool,
    strike: bool,
}

/// 第一遍画全部文字和装饰线；`bold_pass` 为真时只画粗体段、不画装饰线，供错开加粗。
fn job(runs: &[Run], decor: Decor, bold_pass: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    for run in runs {
        let visible = !bold_pass || run.bold;
        let color = if visible {
            run.color
        } else {
            Color32::TRANSPARENT
        };
        let mut format = TextFormat::simple(FontId::proportional(run.size), color);
        format.italics = decor.italic;
        if !bold_pass {
            let line = Stroke::new((run.size / 14.0).max(1.0), run.color);
            if decor.underline {
                format.underline = line;
            }
            if decor.strike {
                format.strikethrough = line;
            }
        }
        job.append(run.text, 0.0, format);
    }
    job
}

/// 把若干段文字按 `anchor` 放到 `at`，粗体段错开再画一遍。
fn paint_runs(painter: &egui::Painter, at: Pos2, anchor: Align2, runs: &[Run], decor: Decor) {
    paint_runs_aligned(painter, at, anchor, runs, decor, egui::Align::LEFT);
}

/// 同 `paint_runs`，多行文字按 `halign` 对齐（主题的 fo:text-align）。
fn paint_runs_aligned(
    painter: &egui::Painter,
    at: Pos2,
    anchor: Align2,
    runs: &[Run],
    decor: Decor,
    halign: egui::Align,
) {
    let aligned = |bold_pass: bool| {
        let mut j = job(runs, decor, bold_pass);
        j.halign = halign;
        painter.layout_job(j)
    };
    let galley = aligned(false);
    // 居中、靠右对齐时排版框的左上角不在原点，先挪回来再按 anchor 摆放。
    let shift = galley.rect.min.to_vec2();
    let origin = anchor.anchor_size(at, galley.size()).min - shift;
    painter.galley(origin, galley, Color32::BLACK);
    if let Some(size) = runs
        .iter()
        .filter(|r| r.bold)
        .map(|r| r.size)
        .reduce(f32::max)
    {
        let bold = aligned(true);
        painter.galley(
            origin + Vec2::new(bold_offset(size), 0.0),
            bold,
            Color32::BLACK,
        );
    }
}

/// 画标题时用到的屏幕几何和颜色。
#[derive(Clone, Copy)]
pub(crate) struct TitlePlace {
    /// 标题文字框的屏幕矩形。
    pub slot: Rect,
    /// 主题盒子左上角的屏幕坐标。
    pub box_min: Pos2,
    pub zoom: f32,
    pub text_color: Color32,
    /// 为真时（ZEN 等专注配色）忽略富文本分段自带的颜色。
    pub plain_color: bool,
}

/// 主题标题（含富文本分段）和编号。
pub(crate) fn paint_title(painter: &egui::Painter, node: &Placed, title: &str, place: &TitlePlace) {
    let TitlePlace {
        slot,
        box_min,
        zoom,
        text_color,
        plain_color,
    } = *place;
    let style = &node.style;
    let decor = Decor {
        italic: style.italic,
        underline: style.underline,
        strike: style.strike,
    };
    let font = node.font_size * zoom;
    match node.spans.as_deref().filter(|spans| !spans.is_empty()) {
        Some(spans) => {
            let runs: Vec<Run> = spans
                .iter()
                .map(|span| Run {
                    text: &span.text,
                    size: span.font_size * zoom,
                    color: span
                        .color
                        .as_deref()
                        .filter(|_| !plain_color)
                        .and_then(mm_layout::Color::parse)
                        .map_or(text_color, |c| {
                            Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
                        }),
                    bold: span.weight.as_deref().map_or(style.bold, is_bold_weight),
                })
                .collect();
            paint_runs(painter, slot.center(), Align2::CENTER_CENTER, &runs, decor);
        }
        None => {
            let runs = [Run {
                text: node.wrapped_title.as_deref().unwrap_or(title),
                size: font,
                color: text_color,
                bold: style.bold,
            }];
            let halign = match style.align {
                mm_layout::Align::Left => egui::Align::LEFT,
                mm_layout::Align::Center => egui::Align::Center,
                mm_layout::Align::Right => egui::Align::RIGHT,
            };
            paint_runs_aligned(
                painter,
                slot.center(),
                Align2::CENTER_CENTER,
                &runs,
                decor,
                halign,
            );
        }
    }

    // 编号沿用标题的字重和斜体，不带下划线、删除线（与导出相同）。
    if let Some(number) = &node.numbering {
        let at = box_min + Vec2::new(number.rect.x, number.rect.center_y()) * zoom;
        let runs = [Run {
            text: &number.text,
            size: number.font_size * zoom,
            color: text_color,
            bold: style.bold,
        }];
        let decor = Decor {
            underline: false,
            strike: false,
            ..decor
        };
        paint_runs(painter, at, Align2::LEFT_CENTER, &runs, decor);
    }
}

/// 笔记卡片（块模式）和任务信息行，几何都来自布局层。
pub(crate) fn paint_note_and_task(
    painter: &egui::Painter,
    node: &Placed,
    box_min: Pos2,
    zoom: f32,
) {
    for (label, slot) in &node.labels {
        let rect = Rect::from_min_size(
            box_min + Vec2::new(slot.x, slot.y) * zoom,
            Vec2::new(slot.w, slot.h) * zoom,
        );
        painter.rect_filled(rect, 6. * zoom, Color32::from_rgb(239, 243, 249));
        if zoom >= 0.25 {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12. * zoom),
                Color32::from_rgb(64, 82, 106),
            );
        }
    }
    if let Some(note) = &node.note {
        let card = Rect::from_min_size(
            box_min + Vec2::new(note.rect.x, note.rect.y) * zoom,
            Vec2::new(note.rect.w, note.rect.h) * zoom,
        );
        painter.rect(
            card,
            3.0 * zoom,
            Color32::from_rgb(0xff, 0xfb, 0xe8),
            Stroke::new(0.8, Color32::from_rgb(0xd9, 0xc9, 0x7e)),
            StrokeKind::Inside,
        );
        let size = node.font_size * 0.78 * zoom;
        if size >= 3.0 {
            for (i, line) in note.lines.iter().enumerate() {
                if line.is_empty() {
                    continue;
                }
                let at = box_min
                    + Vec2::new(note.text_x, note.text_y + note.line_height * i as f32) * zoom;
                painter.text(
                    at,
                    Align2::LEFT_TOP,
                    line,
                    FontId::proportional(size),
                    Color32::from_rgb(0x5c, 0x56, 0x44),
                );
            }
        }
    }

    if let Some(task) = &node.task {
        let size = node.font_size * 0.72 * zoom;
        if size < 3.0 {
            return;
        }
        let (color, cancelled) = match task.status.as_deref() {
            Some("done") => (Color32::from_rgb(0x16, 0xa3, 0x4a), false),
            Some("cancelled") => (Color32::from_rgb(0x8a, 0x8f, 0x98), true),
            _ => (Color32::from_rgb(0x47, 0x55, 0x69), false),
        };
        let runs = [Run {
            text: &task.text,
            size,
            color,
            bold: false,
        }];
        let decor = Decor {
            italic: false,
            underline: false,
            strike: cancelled,
        };
        let at = box_min + Vec2::new(task.rect.x, task.rect.y) * zoom;
        paint_runs(painter, at, Align2::LEFT_TOP, &runs, decor);
    }
}

/// task.highlight 的突出光圈：画在主题形状之下，外圈露出 4 个布局单位。
pub(crate) fn paint_highlight(painter: &egui::Painter, rect: Rect, zoom: f32) {
    let amber = Color32::from_rgb(0xf5, 0x9e, 0x0b);
    painter.rect(
        rect.expand(4.0 * zoom),
        6.0 * zoom,
        Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 64),
        Stroke::new(2.5, amber),
        StrokeKind::Middle,
    );
}

/// 表格类结构（电子表格、树型表格、矩阵）的格线和没有主题的表头格文字。
/// `to_screen` 把布局坐标的矩形换成屏幕矩形。
pub(crate) fn paint_table_cells(
    painter: &egui::Painter,
    layout: &SheetLayout,
    zoom: f32,
    to_screen: impl Fn(mm_layout::Rect) -> Rect,
) {
    let Some(root) = layout.nodes.first() else {
        return;
    };
    let line = root.style.line_color;
    let stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(line.r, line.g, line.b, line.a),
    );
    let text = root.style.text_color;
    let text = Color32::from_rgba_unmultiplied(text.r, text.g, text.b, text.a);
    let size = root.font_size * zoom;
    for cell in &layout.table_cells {
        let rect = to_screen(cell.rect);
        match &cell.style {
            None => {
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
            }
            // 网格格子：自己的填充与边框（与导出同规则）。虚线边框按实线画。
            Some(look) => {
                let c32 = |c: mm_layout::Color, a: f32| {
                    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, (c.a as f32 * a) as u8)
                };
                if let Some((c, a)) = look.fill {
                    painter.rect_filled(rect, 0.0, c32(c, a));
                }
                if let Some(c) = look.stroke {
                    painter.rect_stroke(
                        rect,
                        0.0,
                        Stroke::new((look.stroke_width * zoom).max(0.5), c32(c, 1.0)),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        if cell.node.is_none()
            && size >= 3.0
            && let Some(label) = cell.text.as_deref().filter(|t| !t.is_empty())
        {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(size),
                text,
            );
        }
    }
}

/// 标记图例（#263）：白底框、标题「图例」、每行标记图标与名称。
/// 几何来自 `mm_layout::legend_layout`（导出用同一份），量字用界面真实字体；
/// 配色与导出 SVG 相同，是本软件的设计，未经原版确认。
pub(crate) fn paint_legend(
    painter: &egui::Painter,
    doc: &mm_model::Document,
    sheet: usize,
    layout: &SheetLayout,
    zoom: f32,
    to_screen: impl Fn(mm_layout::Rect) -> Rect,
) {
    let measurer = crate::measure::EguiMeasurer::new(painter.ctx());
    let Some(legend) = mm_layout::legend_layout(doc, sheet, layout, &measurer) else {
        return;
    };
    let ink = Color32::from_rgb(0x1f, 0x2a, 0x44);
    let point = |x: f32, y: f32| {
        to_screen(mm_layout::Rect {
            x,
            y,
            w: 0.0,
            h: 0.0,
        })
        .min
    };
    painter.rect(
        to_screen(legend.body),
        6.0 * zoom,
        Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 242),
        Stroke::new(1.0, Color32::from_rgb(0xc9, 0xce, 0xd6)),
        StrokeKind::Inside,
    );
    if 13.0 * zoom < 3.0 {
        return;
    }
    // 导出里的坐标是文字基线；egui 按左下角对齐，效果相同。
    let title = point(legend.title.0, legend.title.1);
    for dx in [0.0, bold_offset(14.0 * zoom)] {
        painter.text(
            title + Vec2::new(dx, 0.0),
            Align2::LEFT_BOTTOM,
            tr("图例"),
            FontId::proportional(14.0 * zoom),
            ink,
        );
    }
    for row in &legend.rows {
        let (ix, iy, size) = row.icon;
        crate::canvas::paint_marker(painter, point(ix, iy), size * zoom, &row.marker_id);
        painter.text(
            point(row.text.0, row.text.1),
            Align2::LEFT_BOTTOM,
            &row.name,
            FontId::proportional(13.0 * zoom),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_weights_follow_css_rules() {
        assert!(is_bold_weight("bold"));
        assert!(is_bold_weight("700"));
        assert!(is_bold_weight("600"));
        assert!(!is_bold_weight("normal"));
        assert!(!is_bold_weight("400"));
    }
}
