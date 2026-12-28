//! 画布上主题里的文字和附属行：标题（含富文本分段）、编号、笔记卡片、任务行、表格格线，
//! 以及整张画布的标记图例。
//!
//! 和导出（`mm_export::draw_node`）画同样的布局结果，口径一致：
//! - 字体和字重用系统里的真字体（见 fonts.rs）；系统没有够粗的字体时，
//!   把粗体部分再画一遍、横向错开约 1/18 字号来加粗。
//! - 斜体、下划线、删除线用 egui 文本格式自带的绘制。
//! - 富文本分段自己写了的样式覆盖主题样式（与导出相同）。

use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui::text::{LayoutJob, TextFormat};
use mm_layout::{Face, Placed, SheetLayout};

/// 粗体第二遍的横向偏移。
fn bold_offset(size: f32) -> f32 {
    (size / 18.0).max(0.5)
}

/// 比例停住这么久（秒）才按精确字号重画。
const ZOOM_SETTLE: f64 = 0.12;

#[derive(Clone, Copy)]
pub(crate) struct Zooming {
    zoom: f32,
    until: f64,
}

fn zooming_id() -> egui::Id {
    egui::Id::unique("canvas-zooming")
}

/// 换上另一个画布的缩放记录，返回换下来的。几个视图比例不同时各记各的，
/// 否则轮流画会被当成一直在缩放，字发虚而且停不下来。
pub(crate) fn swap_zooming(ctx: &egui::Context, next: Option<Zooming>) -> Option<Zooming> {
    ctx.data_mut(|d| {
        let id = zooming_id();
        let before = d.get_temp::<Zooming>(id);
        match next {
            Some(next) => {
                d.insert_temp(id, next);
            }
            None => d.remove::<Zooming>(id),
        }
        before
    })
}

/// 画布每帧画字之前调用，记下比例是不是正在变。
///
/// 缩放时每帧字号都不同，逐字重新生成字形是大图缩放卡顿的主因。所以比例变化期间
/// 只用几档固定字号排字、画的时候再等比缩小；停下来以后补一帧，回到精确字号，
/// 静止画面与从不缩放时完全一样。
pub(crate) fn observe_zoom(ctx: &egui::Context, zoom: f32) {
    let now = ctx.input(|i| i.time);
    let id = zooming_id();
    let last = ctx.data(|d| d.get_temp::<Zooming>(id));
    let until = match last {
        Some(last) if last.zoom != zoom => now + ZOOM_SETTLE,
        Some(last) => last.until,
        None => now,
    };
    ctx.data_mut(|d| d.insert_temp(id, Zooming { zoom, until }));
    if until > now {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }
}

/// 字号 `size` 这一帧要用的缩小倍数：按 `size / 倍数` 排字，再缩回来。不在缩放时为 1。
fn zoom_scale(ctx: &egui::Context, size: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let moving = ctx
        .data(|d| d.get_temp::<Zooming>(zooming_id()))
        .is_some_and(|z| now < z.until);
    if moving && size > 0.0 && size.is_finite() {
        size / step_up(size)
    } else {
        1.0
    }
}

/// 不小于 `size` 的最近一档，相邻两档差 √2 倍。只缩小不放大，字不会发糊。
fn step_up(size: f32) -> f32 {
    2f32.powf((size.log2() * 2.0).ceil() / 2.0).max(size)
}

fn add_galley(painter: &egui::Painter, at: Pos2, galley: std::sync::Arc<egui::Galley>, scale: f32) {
    if scale == 1.0 {
        painter.galley(at, galley, Color32::BLACK);
        return;
    }
    let mut shape = egui::epaint::TextShape::new(Pos2::ZERO, galley, Color32::BLACK);
    shape.transform(egui::emath::TSTransform::new(at.to_vec2(), scale));
    painter.add(shape);
}

fn c32(c: mm_layout::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// 随画布一起缩放的单行文字，用法与 `Painter::text` 相同。
pub(crate) fn canvas_text(
    painter: &egui::Painter,
    at: Pos2,
    anchor: Align2,
    text: impl ToString,
    font: FontId,
    color: Color32,
) {
    let scale = zoom_scale(painter.ctx(), font.size);
    let font = FontId::new(font.size / scale, font.family);
    let text = text.to_string();
    let galley = if mm_layout::direction::has_rtl(&text) {
        let mut job = LayoutJob::default();
        append_directional(&mut job, &text, TextFormat::simple(font, color));
        painter.layout_job(job)
    } else {
        painter.layout_no_wrap(text, font, color)
    };
    let origin = anchor.anchor_size(at, galley.size() * scale).min;
    add_galley(painter, origin, galley, scale);
}

/// 文字的一段：内容、字体（字号是屏幕像素）、颜色和装饰线。
#[derive(Clone)]
struct Run<'a> {
    text: &'a str,
    size: f32,
    family: egui::FontFamily,
    /// 找不到真粗体，要错开再画一遍。
    faux_bold: bool,
    color: Color32,
    decor: Decor,
}

impl<'a> Run<'a> {
    fn new(
        ctx: &egui::Context,
        text: &'a str,
        face: &Face,
        zoom: f32,
        color: Color32,
        decor: Decor,
    ) -> Self {
        let installed = crate::fonts::installed(ctx);
        Self {
            text,
            size: face.size * zoom,
            family: crate::fonts::family(face, installed),
            faux_bold: crate::fonts::needs_faux_bold(face, installed, text),
            color,
            decor,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Decor {
    italic: bool,
    underline: bool,
    strike: bool,
}

/// 直接放入独立排版段。LayoutJob::append 会把相邻的同样式段合并，
/// 阿拉伯文里的数字和英文就会再次按阿拉伯文的方向排。
fn append_directional(job: &mut LayoutJob, text: &str, format: TextFormat) {
    use egui::epaint::text::{ByteIndex, LayoutSection};
    mm_layout::direction::for_display(text, |piece| {
        let start = ByteIndex(job.text.len());
        job.text.push_str(piece);
        job.sections.push(LayoutSection::new(
            start..ByteIndex(job.text.len()),
            format.clone(),
        ));
    });
}

/// 第一遍画全部文字和装饰线；`bold_pass` 为真时只画粗体段、不画装饰线，供错开加粗。
fn job(runs: &[Run], bold_pass: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    for run in runs {
        let visible = !bold_pass || run.faux_bold;
        let color = if visible {
            run.color
        } else {
            Color32::TRANSPARENT
        };
        let mut format = TextFormat::simple(FontId::new(run.size, run.family.clone()), color);
        format.italics = run.decor.italic;
        if !bold_pass {
            let line = Stroke::new((run.size / 14.0).max(1.0), run.color);
            if run.decor.underline {
                format.underline = line;
            }
            if run.decor.strike {
                format.strikethrough = line;
            }
        }
        if mm_layout::direction::has_rtl(run.text) {
            append_directional(&mut job, run.text, format);
        } else {
            job.append(run.text, 0.0, format);
        }
    }
    job
}

/// 把若干段文字按 `anchor` 放到 `at`，粗体段错开再画一遍。
fn paint_runs(painter: &egui::Painter, at: Pos2, anchor: Align2, runs: &[Run]) {
    paint_runs_aligned(painter, at, anchor, runs, egui::Align::LEFT);
}

/// 同 `paint_runs`，多行文字按 `halign` 对齐（主题的 fo:text-align）。
fn paint_runs_aligned(
    painter: &egui::Painter,
    at: Pos2,
    anchor: Align2,
    runs: &[Run],
    halign: egui::Align,
) {
    let top = runs.iter().map(|r| r.size).fold(0.0, f32::max);
    let scale = zoom_scale(painter.ctx(), top);
    let stepped: Vec<Run> = runs
        .iter()
        .map(|r| Run {
            size: r.size / scale,
            ..r.clone()
        })
        .collect();
    let aligned = |bold_pass: bool| {
        let mut j = job(&stepped, bold_pass);
        j.halign = halign;
        painter.layout_job(j)
    };
    let galley = aligned(false);
    // 居中、靠右对齐时排版框的左上角不在原点，先挪回来再按 anchor 摆放。
    let shift = galley.rect.min.to_vec2() * scale;
    let origin = anchor.anchor_size(at, galley.size() * scale).min - shift;
    add_galley(painter, origin, galley, scale);
    if let Some(size) = runs
        .iter()
        .filter(|r| r.faux_bold)
        .map(|r| r.size)
        .reduce(f32::max)
    {
        let bold = aligned(true);
        add_galley(
            painter,
            origin + Vec2::new(bold_offset(size), 0.0),
            bold,
            scale,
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
    let ctx = painter.ctx();
    match node.spans.as_deref().filter(|spans| !spans.is_empty()) {
        Some(_) => {
            // 每行单独排，整行一条基线；每段从布局给的位置起笔。
            for (row, _, _) in node.span_rows() {
                let Some(first) = row.first() else { continue };
                let base = mm_layout::Color::rgb(text_color.r(), text_color.g(), text_color.b());
                for span in row.iter().filter(|_| !plain_color) {
                    if let Some(mark) = span.mark {
                        let at = box_min + Vec2::new(span.rect.x, span.rect.y) * zoom;
                        let size = Vec2::new(span.rect.w, span.rect.h) * zoom;
                        let rect = Rect::from_min_size(at, size);
                        painter.rect_filled(rect, 2.0 * zoom, c32(mark));
                    }
                }
                let runs: Vec<Run> = row
                    .iter()
                    .map(|span| {
                        let color = span
                            .color
                            .as_deref()
                            .filter(|_| !plain_color)
                            .and_then(mm_layout::Color::parse)
                            .or_else(|| span.mark.filter(|_| !plain_color).map(|_| span.ink(base)))
                            .map_or(text_color, |c| {
                                Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
                            });
                        let decor = Decor {
                            italic: span.italic,
                            underline: span.underline,
                            strike: span.strike,
                        };
                        Run::new(ctx, &span.text, &span.face(style), zoom, color, decor)
                    })
                    .collect();
                let at = box_min + Vec2::new(first.rect.x, first.rect.center_y()) * zoom;
                paint_runs(painter, at, Align2::LEFT_CENTER, &runs);
            }
        }
        None => {
            let text = node.wrapped_title.as_deref().unwrap_or(title);
            let face = Face::of(style, node.font_size);
            let runs = [Run::new(ctx, text, &face, zoom, text_color, decor)];
            let halign = match style.align {
                mm_layout::Align::Left => egui::Align::LEFT,
                mm_layout::Align::Center => egui::Align::Center,
                mm_layout::Align::Right => egui::Align::RIGHT,
            };
            paint_runs_aligned(painter, slot.center(), Align2::CENTER_CENTER, &runs, halign);
        }
    }

    // 编号沿用标题的字重和斜体，不带下划线、删除线（与导出相同）。
    if let Some(number) = &node.numbering {
        let at = box_min + Vec2::new(number.rect.x, number.rect.center_y()) * zoom;
        let decor = Decor {
            italic: style.italic,
            ..Decor::default()
        };
        let face = Face::of(style, number.font_size);
        let runs = [Run::new(ctx, &number.text, &face, zoom, text_color, decor)];
        paint_runs(painter, at, Align2::LEFT_CENTER, &runs);
    }
}

/// 标签、笔记卡片（块模式）和任务信息行，几何和颜色都来自布局层。
/// `fill` 是主题盒子实际画出来的填充。
pub(crate) fn paint_note_and_task(
    painter: &egui::Painter,
    node: &Placed,
    behind: &mm_layout::Backdrop,
    fill: Option<mm_layout::Color>,
    box_min: Pos2,
    zoom: f32,
) {
    for (label, slot) in &node.labels {
        let (background, ink) = behind.label(
            label,
            (
                node.rect.x + slot.x + slot.w / 2.0,
                node.rect.y + slot.center_y(),
            ),
        );
        let rect = Rect::from_min_size(
            box_min + Vec2::new(slot.x, slot.y) * zoom,
            Vec2::new(slot.w, slot.h) * zoom,
        );
        painter.rect(
            rect,
            8. * zoom,
            background.map_or(Color32::TRANSPARENT, c32),
            Stroke::new((1. * zoom).max(0.5), c32(mm_layout::LABEL_LINE)),
            StrokeKind::Inside,
        );
        if zoom >= 0.25 {
            canvas_text(
                painter,
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(mm_layout::LABEL_FONT * zoom),
                c32(ink),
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
            c32(mm_layout::NOTE_PAPER),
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
                canvas_text(
                    painter,
                    at,
                    Align2::LEFT_TOP,
                    line,
                    FontId::proportional(size),
                    c32(mm_layout::NOTE_INK),
                );
            }
        }
    }

    if let Some(d) = &node.details
        && d.size * zoom >= 3.0
    {
        let color = c32(behind.title(node));
        for (i, line) in d.text.split('\n').enumerate() {
            let at = box_min + Vec2::new(d.x, d.y + d.line_height * i as f32) * zoom;
            canvas_text(
                painter,
                at,
                Align2::LEFT_TOP,
                line,
                FontId::proportional(d.size * zoom),
                color,
            );
        }
    }
    if let Some(grid) = &node.grid {
        paint_grid(painter, grid, c32(behind.title(node)), box_min, zoom);
    }
    if let Some(task) = &node.task {
        let size = node.font_size * 0.72 * zoom;
        if size < 3.0 {
            return;
        }
        let color = c32(behind.task(node, fill));
        let cancelled = task.status.as_deref() == Some("cancelled");
        let decor = Decor {
            strike: cancelled,
            ..Decor::default()
        };
        let face = Face::plain(node.font_size * 0.72);
        let runs = [Run::new(
            painter.ctx(),
            &task.text,
            &face,
            zoom,
            color,
            decor,
        )];
        let at = box_min + Vec2::new(task.rect.x, task.rect.y) * zoom;
        paint_runs(painter, at, Align2::LEFT_TOP, &runs);
    }
}

/// 主题里的小表格，和导出用同一份位置。
fn paint_grid(
    painter: &egui::Painter,
    grid: &mm_layout::PlacedGrid,
    ink: Color32,
    box_min: Pos2,
    zoom: f32,
) {
    let at = |x: f32, y: f32| box_min + Vec2::new(x, y) * zoom;
    if let Some(head) = grid.header_rect() {
        let head = Rect::from_min_max(at(head.x, head.y), at(head.right(), head.bottom()));
        painter.rect_filled(head, 0.0, ink.gamma_multiply(0.09));
    }
    let stroke = Stroke::new(zoom.clamp(0.4, 2.0), ink.gamma_multiply(0.35));
    for [a, b] in grid.rules() {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    }
    if grid.size * zoom < 3.0 {
        return;
    }
    let shown = painter.clip_rect();
    for line in grid.lines() {
        let pos = at(line.x, line.top);
        if pos.y > shown.bottom() || pos.y + grid.line_height * zoom < shown.top() {
            continue;
        }
        let mut face = Face::plain(grid.size);
        if line.header {
            face.weight = 700;
        }
        let run = Run::new(painter.ctx(), line.text, &face, zoom, ink, Decor::default());
        let anchor = match line.right {
            true => Align2::RIGHT_TOP,
            false => Align2::LEFT_TOP,
        };
        paint_runs(painter, pos, anchor, &[run]);
    }
}

/// task.highlight 的突出光圈：画在主题形状之下，外圈露出 4 个布局单位。
pub(crate) fn paint_highlight(painter: &egui::Painter, rect: Rect, zoom: f32) {
    let amber = Color32::from_rgb(0xf5, 0x9e, 0x0b);
    painter.rect(
        rect.expand(4.0 * zoom),
        6.0 * zoom,
        c32(mm_layout::HIGHLIGHT),
        Stroke::new(2.5, amber),
        StrokeKind::Middle,
    );
}

/// 表格类结构（电子表格、树型表格、矩阵）的格线和没有主题的表头格文字。
/// `to_screen` 把布局坐标的矩形换成屏幕矩形。
pub(crate) fn paint_table_cells(
    painter: &egui::Painter,
    layout: &SheetLayout,
    behind: &mm_layout::Backdrop,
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
    for cell in &layout.table_cells {
        let rect = to_screen(cell.rect);
        if !painter.clip_rect().intersects(rect.expand(4.0)) {
            continue;
        }
        let size = cell.text_look.map_or(root.font_size, |(_, s)| s) * zoom;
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
                        if look.shared {
                            StrokeKind::Middle
                        } else {
                            StrokeKind::Inside
                        },
                    );
                }
            }
        }
        if cell.node.is_none()
            && size >= 3.0
            && let Some(label) = cell.text.as_deref().filter(|t| !t.is_empty())
        {
            canvas_text(
                painter,
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(size),
                c32(behind.header(layout, cell, text)),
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
        canvas_text(
            painter,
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
        canvas_text(
            painter,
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
    fn steps_only_shrink_and_stay_close() {
        for i in 1..4000 {
            let size = i as f32 * 0.1;
            let step = step_up(size);
            assert!(step >= size && step <= size * 1.4143, "{size} → {step}");
        }
    }
}

#[cfg(test)]
mod mixed_direction {
    use super::*;

    #[test]
    fn arabic_with_numbers_and_latin_text_is_shaped_in_separate_runs() {
        let format = |text| Run {
            text,
            size: 16.0,
            family: egui::FontFamily::Proportional,
            faux_bold: true,
            color: Color32::WHITE,
            decor: Decor::default(),
        };
        let pieces = |input: &'static str, bold| {
            let output = job(&[format(input)], bold);
            output.debug_sanity_check();
            output
                .sections
                .iter()
                .map(|s| output.text[s.byte_range.start.0..s.byte_range.end.0].to_string())
                .collect::<Vec<_>>()
        };
        for bold in [false, true] {
            assert_eq!(pieces("العدد: 12", bold), ["12", "العدد: "]);
            assert_eq!(
                pieces("تقرير (Q3) جاهز.", bold),
                [") جاهز.", "Q3", "تقرير ("]
            );
            assert_eq!(pieces("中文 Q3 12", bold), ["中文 Q3 12"]);
        }
    }
}
