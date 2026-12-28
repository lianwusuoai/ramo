//! 导出。画图的格式只读布局结果，不自己排版；文本类格式（Markdown、OPML）
//! 只遍历主题树，不需要布局。
//!
//! SVG 同时是画面的参照实现：将来 GPU 画布画出来的位置应该和这里一致，
//! 因为两者读的是同一份布局结果。

mod adorn;
mod bg_remove;
mod diagram;
mod fonts;
mod gantt;
mod gantt_web;
mod movie;
mod raster;
mod vector_pdf;
mod video;
pub use adorn::{Adornments, adorn_sheet};
pub use bg_remove::{ImageInfo, decode_image_info, remove_image_background};
pub use diagram::{DiagramKind, DiagramPart, diagram_svg};
pub use fonts::FontMeasurer;
pub use gantt::{
    GanttScale, GanttTask, GanttWords, gantt_civil_from_days, render_gantt_svg, resolve_gantt_scale,
};
pub use gantt_web::gantt_web_page;
pub use mm_layout::{LegendDraw, LegendEntry, LegendRow, legend_entries};
pub use movie::{
    Movie, MovieError, MovieFormat, MovieInput, find_ffmpeg, growth_movie, shrink_image,
    slides_movie,
};
pub use raster::{
    Raster, RasterFormat, RasterOptions, framed_svg, image_natural_size, outline_svg, parse_svg,
    preview_png, rasterize, rasterize_full, rasterize_measured, rasterize_zone, svg_png,
    svg_preview_png, svg_to_raster, thumbnail_png,
};
pub use video::{PitchSlide, render_pitch_mp4};
mod markdown;
mod markdown_title;
mod mermaid;
mod office;
mod opml;
mod pdf;
mod pdf_links;
mod picture;
mod pitch;
mod svg_shape;
mod textbundle;
mod tree;
mod tree_text;
mod web;

pub use markdown::{markdown, markdown_with};
pub use mermaid::mermaid;
pub use office::pptx_pitch;
pub use office::{docx, pptx, xlsx, xlsx_table};
pub use opml::opml;
pub use pdf::{
    PdfImagePage, PdfOptions, PrintPageOptions, pdf_from_jpegs, pdf_from_pages, pdf_from_svgs,
    pdf_with, render_print_pages, render_print_pages_full, text_page_svg,
};
pub use pdf_links::{DrawnSheet, PdfLink, PdfPage, PdfTarget, linked_pages};
pub use picture::{Cropped, crop_image, image_tone};
pub use pitch::{PitchPage, SLIDE, pitch_page_svg, pitch_pages, pitch_pages_from, slide_levels};
pub use svg_shape::svg_shape;
pub use textbundle::{TEXTBUNDLE_INFO, textpack, textpack_with_assets};
pub use tree::TextExport;
pub use tree_text::{csv, org, plain};
pub use vector_pdf::{PdfExtra, PdfFile};
pub use web::{WebPage, web_page};

use mm_layout::{
    Backdrop, Connector, Outline, Placed, Prim, Seg, SheetLayout, marker_art, outline,
};
use mm_model::Document;
use std::fmt::Write;

const MARGIN: f32 = 32.0;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";

/// 叠加在画面上的文字水印（打印自定义水印与画布水印共用）。
/// 字号三档 small/medium/large 是本软件自定的原创档位，未经原版确认。
#[derive(Clone, Debug, PartialEq)]
pub struct TextWatermark {
    pub text: String,
    pub font_size: f32,
    pub color: mm_layout::Color,
    /// 0–1。
    pub opacity: f32,
    /// 顺时针角度。
    pub rotation: f32,
    /// 平铺单元格像素宽/高。
    pub cell: (f32, f32),
}

/// 导出/打印时的叠加物：画布水印、打印水印、署名标识。
#[derive(Clone, Debug, Default)]
pub struct Overlays {
    /// 画布水印（`org.xmind.ui.watermark` 扩展，目前只支持文字型）。
    pub sheet_watermark: Option<TextWatermark>,
    /// true 时画布水印不画（export.removeWatermark 或打印配置）。
    pub strip_watermark: bool,
    /// 打印/导出自定义水印（print.watermark），画在水印之上。
    pub print_watermark: Option<TextWatermark>,
    /// 署名标识：文字与位置（bottomRight/bottomLeft/bottomCenter）。
    pub branding: Option<(String, String)>,
}

impl Overlays {
    pub fn has_watermark(&self) -> bool {
        self.print_watermark.is_some() || (self.sheet_watermark.is_some() && !self.strip_watermark)
    }
}

/// 把一张画布的布局画成 SVG。主题上的图片只画出占位的框。
pub fn svg(doc: &Document, layout: &SheetLayout) -> String {
    svg_with_images(doc, layout, &|_| None)
}

/// 把一张画布的布局画成 SVG。`image` 按文件包里的条目名给出图片内容，
/// 给不出的图片画成占位的框。
pub fn svg_with_images(
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> String {
    svg_full(doc, layout, image, None, &Overlays::default())
}

/// 完整版 SVG 渲染：可带附加物（关系线、外框、概要、标注、编号）与叠加层。
/// 附加物的包围盒会并入画布尺寸，保证关系线等伸到节点外的部分不被裁掉。
pub fn svg_full(
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    adornments: Option<&Adornments>,
    overlays: &Overlays,
) -> String {
    let bounds = match adornments.and_then(Adornments::bounds) {
        Some(extra) => union_rect(layout.bounds, extra),
        None => layout.bounds,
    };
    let (width, height) = (bounds.w + MARGIN * 2.0, bounds.h + MARGIN * 2.0);
    render_svg(
        &SceneInput {
            doc,
            layout,
            image,
            adornments,
            overlays,
        },
        &SvgFrame {
            size: (width, height),
            background: Some(layout.background.to_hex()),
            date: None,
            bounds,
            frame: None,
        },
    )
}

/// 专区导出时四周的留白。
const PAD: f32 = 8.0;

/// 专区导出画面的宽高，含四周留白。
pub fn svg_zone_size(zone: mm_layout::Rect) -> (f32, f32) {
    (zone.w + PAD * 2.0, zone.h + PAD * 2.0)
}

/// 专区导出 SVG：视口正好对齐专区范围（布局坐标），四周留白边。
/// 这是「真正按专区边界裁切」的实现：画面只含专区内的内容。
pub fn svg_zone(
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    adornments: Option<&Adornments>,
    overlays: &Overlays,
    zone: mm_layout::Rect,
) -> String {
    let (w, h) = svg_zone_size(zone);
    let frame = Some((w, h, PAD - zone.x, PAD - zone.y));
    render_svg(
        &SceneInput {
            doc,
            layout,
            image,
            adornments,
            overlays,
        },
        &SvgFrame {
            size: (w, h),
            background: Some(layout.background.to_hex()),
            date: None,
            bounds: layout.bounds,
            frame,
        },
    )
}

fn union_rect(a: mm_layout::Rect, b: mm_layout::Rect) -> mm_layout::Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    mm_layout::Rect {
        x,
        y,
        w: a.right().max(b.right()) - x,
        h: a.bottom().max(b.bottom()) - y,
    }
}

/// 主题里的小表格。`rect` 是主题盒子，`ink` 是标题颜色。
fn draw_grid(
    out: &mut String,
    grid: &mm_layout::PlacedGrid,
    rect: mm_layout::Rect,
    ink: mm_layout::Color,
) {
    use std::fmt::Write as _;
    let ink = ink.to_hex();
    if let Some(head) = grid.header_rect() {
        let _ = write!(
            out,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{ink}" fill-opacity="0.09"/>"#,
            rect.x + head.x,
            rect.y + head.y,
            head.w,
            head.h,
        );
    }
    let mut path = String::new();
    for [a, b] in grid.rules() {
        let (x, y) = (rect.x, rect.y);
        let _ = write!(
            path,
            "M{:.1} {:.1}L{:.1} {:.1}",
            x + a.0,
            y + a.1,
            x + b.0,
            y + b.1
        );
    }
    let _ = write!(
        out,
        r#"<path d="{path}" fill="none" stroke="{ink}" stroke-opacity="0.35" stroke-width="1"/>"#
    );
    for line in grid.lines() {
        let _ = write!(
            out,
            r#"<text class="topic-table" x="{:.1}" y="{:.1}" font-size="{:.1}" fill="{ink}"{}{}>{}</text>"#,
            rect.x + line.x,
            rect.y + line.top + grid.size,
            grid.size,
            if line.right {
                r#" text-anchor="end""#
            } else {
                ""
            },
            if line.header {
                r#" font-weight="bold""#
            } else {
                ""
            },
            escape(line.text)
        );
    }
}

/// 背景图片：铺满和整张都对着导出的整个画面，平铺从布局原点开始。
fn draw_wallpaper(
    out: &mut String,
    wallpaper: &mm_layout::Wallpaper,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    (width, height): (f32, f32),
    (dx, dy): (f32, f32),
) {
    let Some(bytes) = image(&wallpaper.entry) else {
        return;
    };
    let Some(mime) = mime(&wallpaper.entry, &bytes) else {
        return;
    };
    let data = format!("data:{mime};base64,{}", base64(&bytes));
    let opacity = wallpaper.opacity;
    let whole = |ratio: &str| {
        format!(
            r#"<image class="wallpaper" x="0" y="0" width="{width:.1}" height="{height:.1}" preserveAspectRatio="xMidYMid {ratio}" opacity="{opacity:.2}" href="{data}"/>"#
        )
    };
    let text = match wallpaper.fit {
        mm_layout::Fit::Cover => whole("slice"),
        mm_layout::Fit::Contain => whole("meet"),
        mm_layout::Fit::Tile => {
            let Some((w, h)) = wallpaper.size.or_else(|| image_natural_size(&bytes)) else {
                return;
            };
            let (w, h) = (w.max(1.0), h.max(1.0));
            format!(
                r#"<defs><pattern id="mm-wallpaper" width="{w:.1}" height="{h:.1}" patternUnits="userSpaceOnUse" x="{:.1}" y="{:.1}"><image width="{w:.1}" height="{h:.1}" href="{data}"/></pattern></defs><rect class="wallpaper" width="100%" height="100%" fill="url(#mm-wallpaper)" opacity="{opacity:.2}"/>"#,
                dx.rem_euclid(w),
                dy.rem_euclid(h),
            )
        }
    };
    out.push_str(&text);
}

/// `frame` 覆盖整张图尺寸与内容平移：专区导出用它把专区范围对齐到视口。
/// 四元组为 (宽, 高, dx, dy)。
/// 画布渲染输入：把共享的文档/布局/图片解析器装箱，
/// 避免 svg/raster/pdf 三条管线各自展开同一份参数清单。
pub struct SceneInput<'a> {
    /// 导图文档。
    pub doc: &'a Document,
    /// 布局结果。
    pub layout: &'a SheetLayout,
    /// 包内资源解析器（`xap:` 路径 → 字节）。
    pub image: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// 附加物几何（None 退化为纯主题渲染）。
    pub adornments: Option<&'a Adornments>,
    /// 叠加层配置（水印/署名）。
    pub overlays: &'a Overlays,
}

/// SVG 画面规格：画布尺寸、背景、日期条与视口裁切。
pub(crate) struct SvgFrame {
    /// 画面宽高。
    pub size: (f32, f32),
    /// 背景色（None 透明）。
    pub background: Option<String>,
    /// 日期条 `(日期文本, 是否显示)`。
    pub date: Option<(String, bool)>,
    /// 内容包围盒（用于居中）。
    pub bounds: mm_layout::Rect,
    /// 视口裁切 `(宽,高,内容偏移x,内容偏移y)`。
    pub frame: Option<(f32, f32, f32, f32)>,
}

/// 内容居中时，布局坐标到画面坐标的平移量。有日期条时让出它的高度。
fn centered(size: (f32, f32), bounds: mm_layout::Rect, dated: bool) -> (f32, f32) {
    let footer = if dated { raster::DATE_HEIGHT } else { 0. };
    (
        (size.0 - bounds.w) * 0.5 - bounds.x,
        (size.1 - bounds.h - footer) * 0.5 - bounds.y,
    )
}

fn render_svg(scene: &SceneInput, spec: &SvgFrame) -> String {
    let (doc, layout, image, adornments, overlays) = (
        scene.doc,
        scene.layout,
        scene.image,
        scene.adornments,
        scene.overlays,
    );
    let bounds = spec.bounds;
    let (width, height) = spec.size;
    let background = spec.background.as_deref();
    let date = spec.date.as_ref().map(|(d, show)| (d.as_str(), *show));
    let frame = spec.frame;
    let (width, height, dx, dy) = match frame {
        Some((w, h, dx, dy)) => (w, h, dx, dy),
        None => {
            let (dx, dy) = centered((width, height), bounds, date.is_some());
            (width, height, dx, dy)
        }
    };

    // 透明底时不知道会垫在什么颜色上，按画布底色算。
    let paper = background
        .and_then(mm_layout::Color::parse)
        .unwrap_or(layout.background);
    let wallpaper = layout.wallpaper.as_ref().filter(|_| background.is_some());
    let paper = wallpaper.map_or(paper, |w| w.tint(paper));
    let mut behind = Backdrop::new(layout, paper);
    if let Some(ads) = adornments {
        for zone in &ads.zones {
            behind.cover(zone.body, zone.fill.0, zone.fill.1);
        }
        behind.cover_boundaries(&ads.boundaries);
    }
    behind.cover_cells(&layout.table_cells);

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.1} {height:.1}" font-family="{FONT}">"#
    );
    if let Some(color) = background {
        let _ = write!(out, r#"<rect width="100%" height="100%" fill="{color}"/>"#);
        if let Some(wallpaper) = wallpaper {
            draw_wallpaper(&mut out, wallpaper, image, (width, height), (dx, dy));
        }
        // 背景纹理铺在底色上、内容下面；图案原点对齐布局原点，和画布上一致。
        if let Some(t) = &layout.texture {
            let sp = t.spacing;
            let mark = if t.dots {
                format!(
                    r#"<circle cx="{:.1}" cy="{:.1}" r="1.2" fill="{}"/>"#,
                    sp / 2.0,
                    sp / 2.0,
                    t.color.to_hex()
                )
            } else {
                format!(
                    r#"<path d="M{sp:.1} 0 L0 0 0 {sp:.1}" fill="none" stroke="{}" stroke-width="0.6"/>"#,
                    t.color.to_hex()
                )
            };
            let _ = write!(
                out,
                r#"<defs><pattern id="mm-texture" width="{sp:.1}" height="{sp:.1}" patternUnits="userSpaceOnUse" x="{:.1}" y="{:.1}">{mark}</pattern></defs><rect class="texture" width="100%" height="100%" fill="url(#mm-texture)" opacity="{:.2}"/>"#,
                dx.rem_euclid(sp),
                dy.rem_euclid(sp),
                t.opacity
            );
        }
    }
    let _ = write!(out, r#"<g transform="translate({dx:.1} {dy:.1})">"#);

    if let Some(ads) = adornments {
        // 专区在最底层：按 zones 数组顺序（层序）依次画，后画者压先画者（P1 #214-217）。
        // 主题与附加物全部画在专区之上——专区是内容的「地板」，不是遮挡物。
        for zone in &ads.zones {
            let dash = if zone.dashed {
                r#" stroke-dasharray="6 4""#
            } else {
                ""
            };
            let _ = write!(
                out,
                r#"<rect class="zone-body" data-zone-id="{}" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{}" fill-opacity="{:.2}" stroke="{}" stroke-width="{:.1}"{dash}/>"#,
                escape(&zone.id),
                zone.body.x,
                zone.body.y,
                zone.body.w,
                zone.body.h,
                zone.fill.0.to_hex(),
                zone.fill.1,
                zone.stroke.to_hex(),
                zone.stroke_width,
            );
            if let (Some((tx, ty, text, color)), Some(tr)) = (&zone.title, &zone.title_rect) {
                let color = behind.zone_title(*color, zone.stroke, *tr);
                let _ = write!(
                    out,
                    r#"<rect class="zone-title-bg" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3" fill="{}" fill-opacity="0.85"/><text class="zone-title" x="{tx:.1}" y="{ty:.1}" font-size="14" fill="{}">{}</text>"#,
                    tr.x,
                    tr.y,
                    tr.w,
                    tr.h,
                    zone.stroke.to_hex(),
                    color.to_hex(),
                    escape(text)
                );
            }
        }
        // 外框在专区之上、主题节点之下。
        // 表格格线在专区之上、外框/关系线/分支线/主题之下。
        draw_table_cells(&mut out, layout, &behind);
        for boundary in &ads.boundaries {
            draw_boundary(&mut out, boundary);
        }
        for rel in &ads.relationships {
            let dash = dash_attrs(rel.pattern, rel.width);
            let _ = write!(
                out,
                r#"<path d="{}" fill="none" stroke="{}" stroke-width="{:.1}"{dash}/>"#,
                rel.d,
                rel.stroke.to_hex(),
                rel.width
            );
            if !rel.jumps.is_empty() {
                let _ = write!(
                    out,
                    r#"<path class="rel-jump" d="{}" fill="none" stroke="{}" stroke-width="{:.1}"/>"#,
                    rel.jumps,
                    rel.stroke.to_hex(),
                    rel.width
                );
            }
            for part in &rel.arrows {
                let points: Vec<String> =
                    part.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
                let _ = write!(
                    out,
                    r#"<polygon class="rel-arrow" points="{}" fill="{}"/>"#,
                    points.join(" "),
                    rel.stroke.to_hex()
                );
            }
        }
    } else {
        draw_table_cells(&mut out, layout, &behind);
    }

    draw_all(&mut out, &layout.links, |out, link| {
        draw_link(out, link, &layout.nodes);
    });

    if layout.nodes.iter().any(|node| node.image.is_some()) {
        // 图片要从文件包里现取，只能一个个来。
        for node in &layout.nodes {
            draw_node(&mut out, doc, node, image, &behind);
        }
    } else {
        draw_all(&mut out, &layout.nodes, |out, node| {
            draw_node(out, doc, node, &|_| None, &behind);
        });
    }

    if let Some(ads) = adornments {
        // 概要：括号 + 概要主题节点。
        for summary in &ads.summaries {
            let _ = write!(
                out,
                r#"<path d="{}" fill="none" stroke="{}" stroke-width="{:.1}"/>"#,
                summary.brace_d.trim_end(),
                summary.stroke.to_hex(),
                summary.stroke_width
            );
            draw_node(&mut out, doc, &summary.node, image, &behind);
        }
        // 标注：引线 + 标注节点。
        for callout in &ads.callouts {
            let ((fx, fy), (tx, ty)) = callout.tail;
            let _ = write!(
                out,
                r#"<line x1="{fx:.1}" y1="{fy:.1}" x2="{tx:.1}" y2="{ty:.1}" stroke="{}" stroke-width="1"/>"#,
                callout.tail_color.to_hex()
            );
            draw_node(&mut out, doc, &callout.node, image, &behind);
        }
        // 关系线标题最后画，保证压在曲线上方。
        for rel in &ads.relationships {
            if let Some((x, y, text)) = &rel.title {
                if let Some(r) = rel.caption {
                    let _ = write!(
                        out,
                        r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="5" fill="{}"/>"##,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        layout.background.to_hex()
                    );
                }
                let _ = write!(
                    out,
                    r##"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" font-size="{:.1}" fill="{}">{}</text>"##,
                    rel.title_size,
                    rel.title_color.to_hex(),
                    escape(text)
                );
            }
            if let Some((note, (x, y))) = &rel.note {
                // 浏览器里停在圆点上能看到笔记。
                let _ = write!(
                    out,
                    r#"<circle class="rel-note" cx="{x:.1}" cy="{y:.1}" r="{}" fill="{}" stroke="{}" stroke-width="1.5"><title>{}</title></circle>"#,
                    mm_layout::NOTE_DOT,
                    rel.stroke.to_hex(),
                    layout.background.to_hex(),
                    escape(note)
                );
            }
            for (text, r) in &rel.end_texts {
                let _ = write!(
                    out,
                    r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="5" fill="{}"/><text class="rel-end" x="{:.1}" y="{:.1}" text-anchor="middle" font-size="{:.1}" fill="{}">{}</text>"##,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    layout.background.to_hex(),
                    r.x + r.w / 2.0,
                    r.center_y() + rel.title_size * 0.3,
                    rel.title_size,
                    rel.title_color.to_hex(),
                    escape(text)
                );
            }
        }
        // 标记图例（#263）画在最上层：白底框 + 标题 + 每行标记图标与名称。
        // 配色是本软件的设计，未经原版确认。
        if let Some(legend) = &ads.legend {
            let b = legend.body;
            let _ = write!(
                out,
                r##"<rect class="legend" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="6" fill="#ffffff" fill-opacity="0.95" stroke="#c9ced6" stroke-width="1"/>"##,
                b.x, b.y, b.w, b.h
            );
            let _ = write!(
                out,
                r##"<text class="legend-title" x="{:.1}" y="{:.1}" font-size="14" font-weight="bold" fill="#1f2a44">{}</text>"##,
                legend.title.0,
                legend.title.1,
                escape(&legend.heading)
            );
            for row in &legend.rows {
                let (ix, iy, size) = row.icon;
                let _ = write!(
                    out,
                    r#"<g class="legend-icon" transform="translate({ix:.1} {iy:.1}) scale({size:.2})">"#
                );
                for prim in marker_art(&row.marker_id).prims {
                    draw_prim(&mut out, &prim);
                }
                out.push_str("</g>");
                let _ = write!(
                    out,
                    r##"<text class="legend-name" x="{:.1}" y="{:.1}" font-size="13" fill="#1f2a44">{}</text>"##,
                    row.text.0,
                    row.text.1,
                    escape(&row.name)
                );
            }
        }
    }

    out.push_str("</g>");
    draw_overlays(&mut out, width, height, overlays, paper);
    if let Some((label, light)) = date {
        let ink = if light {
            mm_layout::Color::WHITE
        } else {
            mm_layout::Color::rgb(0x33, 0x33, 0x33)
        };
        let ink = match background {
            Some(_) if !paper.is_pale() => ink.legible_on(paper),
            _ => ink,
        };
        draw_date(&mut out, width, height, label, ink);
    }
    out.push_str("</svg>\n");
    out
}

fn draw_link(out: &mut String, link: &mm_layout::Link, nodes: &[Placed]) {
    if link.pattern == mm_layout::LinePattern::None {
        return;
    }
    let mut d = String::new();
    let mut join = "miter";
    match &link.shape {
        Connector::Curve([a, b, c, e]) => {
            let _ = write!(
                d,
                "M{:.1} {:.1} C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
                a.0, a.1, b.0, b.1, c.0, c.1, e.0, e.1
            );
        }
        Connector::Polyline { points, rounded } => {
            if *rounded {
                join = "round";
            }
            for (i, (x, y)) in points.iter().enumerate() {
                let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
            }
        }
        Connector::Path(segments) => {
            for segment in segments {
                let _ = match segment {
                    Seg::Move((x, y)) => write!(d, "M{x:.1} {y:.1} "),
                    Seg::Line((x, y)) => write!(d, "L{x:.1} {y:.1} "),
                    Seg::Quad((cx, cy), (x, y)) => {
                        write!(d, "Q{cx:.1} {cy:.1} {x:.1} {y:.1} ")
                    }
                };
            }
        }
    }
    // 渐细：中心主题发出的实线画成填充多边形（docs/format/05 §1.7）。
    if let Some(outline) = link.taper_outline(nodes) {
        let mut poly = String::new();
        for (i, (x, y)) in outline.iter().enumerate() {
            let _ = write!(poly, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
        }
        let _ = write!(
            out,
            r#"<path class="tapered" d="{poly} Z" fill="{}" stroke="none"/>"#,
            link.color.to_hex()
        );
        return;
    }
    if let Some([(x, y), (a, b), (u, v)]) = link.end_arrow(nodes) {
        let _ = write!(
            out,
            r#"<polygon class="branch-arrow" points="{x:.1},{y:.1} {a:.1},{b:.1} {u:.1},{v:.1}" fill="{}"/>"#,
            link.color.to_hex()
        );
    }
    let dash = dash_attrs(link.pattern, link.width);
    let _ = write!(
        out,
        r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linejoin="{join}"{dash}/>"#,
        link.color.to_hex(),
        link.width
    );
}

/// 逐个画，条目多时分几段同时画，再按原来的先后接起来，结果和逐个画完全一样。
fn draw_all<T: Sync>(out: &mut String, items: &[T], draw: impl Fn(&mut String, &T) + Sync) {
    let lanes = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    if items.len() < 8_192 || lanes < 2 {
        for item in items {
            draw(out, item);
        }
        return;
    }
    let part = |items: &[T]| {
        let mut text = String::with_capacity(items.len() * 128);
        for item in items {
            draw(&mut text, item);
        }
        text
    };
    let part = &part;
    std::thread::scope(|scope| {
        let mut chunks = items.chunks(items.len().div_ceil(lanes));
        let first = chunks.next().unwrap_or_default();
        let rest: Vec<_> = chunks
            .map(|chunk| {
                let worker = std::thread::Builder::new().spawn_scoped(scope, move || part(chunk));
                (chunk, worker.ok())
            })
            .collect();
        for item in first {
            draw(out, item);
        }
        for (chunk, worker) in rest {
            // 线程没建起来或中途退出，这一段就在这里画。
            match worker.and_then(|w| w.join().ok()) {
                Some(text) => out.push_str(&text),
                None => out.push_str(&part(chunk)),
            }
        }
    });
}

/// 线型对应的 SVG 属性，实线为空。
fn dash_attrs(pattern: mm_layout::LinePattern, width: f32) -> String {
    let dashes = pattern.dashes(width);
    if dashes.is_empty() {
        return String::new();
    }
    let list: Vec<String> = dashes.iter().map(|n| format!("{n:.1}")).collect();
    let cap = match pattern {
        mm_layout::LinePattern::RoundDot => r#" stroke-linecap="round""#,
        _ => "",
    };
    format!(r#" stroke-dasharray="{}"{cap}"#, list.join(" "))
}

/// 照 [`mm_layout::Figure`] 画。`fill`、`stroke` 是现成的 SVG 属性，`hatch` 是纹理线的属性。
fn draw_figure(
    out: &mut String,
    figure: &mm_layout::Figure,
    fill: &str,
    stroke: &str,
    hatch: &str,
) {
    let path = |points: &[(f32, f32)], close: bool| {
        let mut d = String::new();
        for (i, (x, y)) in points.iter().enumerate() {
            let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { "L" });
        }
        if close {
            d.push('Z');
        }
        d
    };
    let fill = if figure.hatch.is_empty() {
        fill
    } else {
        r#"fill="none""#
    };
    let edge = if figure.stroke_faces { stroke } else { "" };
    for face in &figure.faces {
        let _ = write!(out, r#"<path d="{}" {fill} {edge}/>"#, path(face, true));
    }
    let mut group = |lines: &[Vec<(f32, f32)>], paint: &str| {
        if !lines.is_empty() {
            let d: String = lines.iter().map(|l| path(l, false)).collect();
            let _ = write!(out, r#"<path d="{d}" fill="none" {paint}/>"#);
        }
    };
    group(&figure.hatch, hatch);
    group(&figure.lines, stroke);
}

fn draw_boundary(out: &mut String, b: &mm_layout::Boundary) {
    let fill = match b.fill {
        Some((color, opacity)) => {
            format!(r#"fill="{}" fill-opacity="{opacity:.2}""#, color.to_hex())
        }
        None => r#"fill="none""#.to_string(),
    };
    let stroke = if b.width > 0.0 && b.pattern != mm_layout::LinePattern::None {
        format!(
            r#" stroke="{}" stroke-width="{:.1}"{}"#,
            b.stroke.to_hex(),
            b.width,
            dash_attrs(b.pattern, b.width)
        )
    } else {
        String::new()
    };
    let place = match &b.figure {
        Some(figure) => {
            let _ = write!(out, r#"<g class="boundary">"#);
            draw_figure(out, figure, &fill, &stroke, "");
            out.push_str("</g>");
            None
        }
        None => Some(b.body),
    };
    if let Some(body) = place {
        let _ = write!(
            out,
            r#"<rect class="boundary" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{:.1}" {fill}{stroke}/>"#,
            body.x, body.y, body.w, body.h, b.radius,
        );
    }
    if let Some(title) = &b.title {
        let (x, y) = title.text_at();
        let r = title.rect;
        let _ = write!(
            out,
            r#"<rect class="boundary-title" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="5" fill="{}"/><text x="{x:.1}" y="{:.1}" font-size="{:.1}" fill="{}">{}</text>"#,
            r.x,
            r.y,
            r.w,
            r.h,
            b.stroke.to_hex(),
            y + title.size * 0.36,
            title.size,
            title.color.to_hex(),
            escape(&title.text)
        );
    }
}

/// 表格族（矩阵、树型表格、网格，#344–#346）的格线：布局层 `table_cells` 的每个格子
/// 画一条框线；没有对应主题的表头格（矩阵次表头、引导表头）在格内居中画出表头文字。
/// 线色取中心主题的分支线色、线宽 1，表头文字取主分支文字色——都是推断，
/// 原版表格的线色/线宽规则未经原版确认。
fn draw_table_cells(out: &mut String, layout: &SheetLayout, behind: &Backdrop) {
    if layout.table_cells.is_empty() {
        return;
    }
    let stroke = layout
        .nodes
        .first()
        .map_or(mm_layout::Color::BLACK, |n| n.style.line_color)
        .to_hex();
    let (text_color, font_size) = layout
        .nodes
        .iter()
        .find(|n| n.depth == 1)
        .or_else(|| layout.nodes.first())
        .map_or((mm_layout::Color::BLACK, 14.0), |n| {
            (n.style.text_color, n.font_size)
        });
    for cell in &layout.table_cells {
        let r = cell.rect;
        let Some(look) = &cell.style else {
            let _ = write!(
                out,
                r#"<rect class="table-cell" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="{stroke}" stroke-width="1.0"/>"#,
                r.x, r.y, r.w, r.h
            );
            continue;
        };
        // 网格格子：自己的填充与边框（docs/format/05 §11.1）。
        let fill = look.fill.map_or_else(
            || r#"fill="none""#.to_string(),
            |(c, a)| format!(r#"fill="{}" fill-opacity="{a:.2}""#, c.to_hex()),
        );
        let border = look.stroke.map_or_else(
            || r#"stroke="none""#.to_string(),
            |c| {
                let dash = if look.dashed {
                    r#" stroke-dasharray="6 4""#
                } else {
                    ""
                };
                format!(
                    r#"stroke="{}" stroke-width="{:.1}"{dash}"#,
                    c.to_hex(),
                    look.stroke_width
                )
            },
        );
        let _ = write!(
            out,
            r#"<rect class="table-cell" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" {fill} {border}/>"#,
            r.x, r.y, r.w, r.h
        );
    }
    for cell in &layout.table_cells {
        let Some(text) = cell
            .text
            .as_deref()
            .filter(|t| cell.node.is_none() && !t.is_empty())
        else {
            continue;
        };
        let r = cell.rect;
        let font_size = cell.text_look.map_or(font_size, |(_, size)| size);
        let _ = write!(
            out,
            r#"<text class="table-cell-text" x="{:.1}" y="{:.1}" text-anchor="middle" font-size="{font_size:.0}" fill="{}">{}</text>"#,
            r.x + r.w / 2.0,
            r.center_y() + font_size * 0.35,
            behind.header(layout, cell, text_color).to_hex(),
            escape(text)
        );
    }
}

fn draw_node(
    out: &mut String,
    doc: &Document,
    node: &Placed,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    behind: &Backdrop,
) {
    let rect = node.rect;
    let style = &node.style;
    let ink = behind.title(node);
    // task.highlight 突出光圈：画在形状之下，外圈 3px 露出来，不遮盖文字。
    if node.highlighted {
        let _ = write!(
            out,
            r##"<rect class="task-highlight" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="6" fill="#f59e0b" fill-opacity="0.25" stroke="#f59e0b" stroke-width="2.5"/>"##,
            rect.x - 4.0,
            rect.y - 4.0,
            rect.w + 8.0,
            rect.h + 8.0
        );
    }
    let fill = style.fill.map_or("none".to_string(), |c| c.to_hex());
    let stroke = match style.border_color {
        Some(color) if style.border_width > 0.0 => color.to_hex(),
        _ => "none".to_string(),
    };
    let paint = format!(
        r#"fill="{fill}" stroke="{stroke}" stroke-width="{:.1}""#,
        style.border_width
    );
    if let Some(figure) = mm_layout::figure(style, rect) {
        // 双下划线、手绘下划线。
        let (color, width) = if figure.faces.is_empty() {
            let (color, width) = style.underline_stroke();
            (color.to_hex(), width)
        } else {
            (stroke, style.border_width)
        };
        draw_figure(
            out,
            &figure,
            &format!(r#"fill="{fill}""#),
            &format!(
                r#"stroke="{color}" stroke-width="{width:.1}"{}"#,
                dash_attrs(style.border_pattern, width)
            ),
            &format!(r#"stroke="{fill}" stroke-width="1.2""#),
        );
    } else {
        match outline(style.shape, rect) {
            Outline::RoundRect { radius } => {
                let _ = write!(
                    out,
                    r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{radius:.1}" {paint}/>"#,
                    rect.x, rect.y, rect.w, rect.h
                );
            }
            Outline::Ellipse => {
                let _ = write!(
                    out,
                    r#"<ellipse cx="{:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" {paint}/>"#,
                    rect.x + rect.w / 2.0,
                    rect.center_y(),
                    rect.w / 2.0,
                    rect.h / 2.0
                );
            }
            Outline::Polygon(points) => {
                let list: Vec<String> = points
                    .iter()
                    .map(|(x, y)| format!("{x:.1},{y:.1}"))
                    .collect();
                let _ = write!(out, r#"<polygon points="{}" {paint}/>"#, list.join(" "));
            }
            Outline::Underline => {
                let (color, width) = style.underline_stroke();
                let y = rect.bottom();
                let _ = write!(
                    out,
                    r#"<line x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="{:.1}"/>"#,
                    rect.x,
                    rect.right(),
                    color.to_hex(),
                    width
                );
            }
        }
    }

    let title = doc.topic(node.topic).map(|t| t.title_str()).unwrap_or("");
    let lines: Vec<&str> = node
        .wrapped_title
        .as_deref()
        .unwrap_or(title)
        .split('\n')
        .collect();
    let text = node.absolute(node.text);
    // 行高以量字结果为准，和盒子高度对得上。
    let line_height = text.h / lines.len() as f32;
    // 基线大约在字高中线下方 0.35 个字号处。
    let first =
        text.center_y() - line_height * (lines.len() as f32 - 1.0) / 2.0 + node.font_size * 0.35;
    let mut attrs = weight_attr(style);
    if style.italic {
        attrs.push_str(r#" font-style="italic""#);
    }
    attrs.push_str(&family_attr(
        style.font_family.as_deref(),
        style.cjk_font.as_deref(),
    ));
    // 编号沿用标题的字重/斜体，不带下划线/删除线（装饰只属于标题文字）。
    let font_attrs = attrs.clone();
    attrs.push_str(&decoration_attr(style.underline, style.strike));
    match node.spans.as_deref().filter(|spans| !spans.is_empty()) {
        // 富文本标题（#178）：按布局层 PlacedSpan 逐段画，段级样式覆盖主题样式；
        // 同一行的段共用一条基线（行中线下方 0.35 个最大段字号）。
        Some(_) => {
            for (row, middle, size) in node.span_rows() {
                let baseline = rect.y + middle + size * 0.35;
                for span in row {
                    let at = node.absolute(span.rect);
                    let mut span_attrs = String::new();
                    match span.weight.as_deref() {
                        Some(weight) => {
                            let _ = write!(span_attrs, r#" font-weight="{}""#, escape(weight));
                        }
                        None => span_attrs.push_str(&weight_attr(style)),
                    }
                    if span.italic {
                        span_attrs.push_str(r#" font-style="italic""#);
                    }
                    span_attrs.push_str(&decoration_attr(span.underline, span.strike));
                    span_attrs.push_str(&family_attr(
                        span.family.as_deref().or(style.font_family.as_deref()),
                        style.cjk_font.as_deref(),
                    ));
                    if let Some(mark) = span.mark {
                        let _ = write!(
                            out,
                            r#"<rect class="title-mark" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="2" fill="{}"/>"#,
                            at.x,
                            at.y,
                            at.w,
                            at.h,
                            mark.to_hex()
                        );
                    }
                    let own = span.color.as_deref().map(escape);
                    let fill = own.unwrap_or_else(|| span.ink(ink).to_hex());
                    let _ = write!(
                        out,
                        r#"<text class="title-span" x="{:.1}" y="{baseline:.1}" font-size="{:.1}" fill="{fill}"{span_attrs}>{}</text>"#,
                        at.x,
                        span.font_size,
                        title_line(&span.text)
                    );
                }
            }
        }
        None => {
            // 多行标题按 fo:text-align 对齐（兜底主题：中心主题居中，其余靠左）。
            let (anchor, x) = match style.align {
                mm_layout::Align::Left => ("start", text.x),
                mm_layout::Align::Center => ("middle", text.x + text.w / 2.0),
                mm_layout::Align::Right => ("end", text.right()),
            };
            let _ = write!(
                out,
                r#"<text text-anchor="{anchor}" font-size="{:.0}" fill="{}"{attrs}>"#,
                node.font_size,
                ink.to_hex()
            );
            for (i, line) in lines.iter().enumerate() {
                let _ = write!(
                    out,
                    r#"<tspan x="{x:.1}" y="{:.1}">{}</tspan>"#,
                    first + line_height * i as f32,
                    title_line(line)
                );
            }
            out.push_str("</text>");
        }
    }
    // 编号：直接画布局层产出的 Placed.numbering（单一事实源：文本、计数规则、
    // 位置都由 mm_layout::numbering 与 tidy 决定，盒子里已为它预留了宽度）。
    // 基线取编号框中线下方 0.35 个字号，与标题同一口径。
    if let Some(number) = &node.numbering {
        let at = node.absolute(number.rect);
        let _ = write!(
            out,
            r#"<text class="numbering" x="{:.1}" y="{:.1}" font-size="{:.0}" fill="{}"{font_attrs}>{}</text>"#,
            at.x,
            at.center_y() + number.font_size * 0.35,
            number.font_size,
            ink.to_hex(),
            escape(&number.text)
        );
    }

    if let Some(picture) = &node.image {
        let at = node.absolute(picture.rect);
        let place = format!(
            r#"x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}""#,
            at.x, at.y, at.w, at.h
        );
        // 图片样式（docs/format/02 §12：opacity/borderColor/borderWidth/
        // shadowVisible 为包内·核心；rotation 未经原版确认，按推断实现）。
        let image_style = doc
            .topic(node.topic)
            .and_then(|t| t.extra.get("image"))
            .filter(|im| im.is_object());
        let get_num = |key: &str| -> Option<f32> {
            image_style
                .and_then(|im| im.get(key))
                .and_then(serde_json::Value::as_f64)
                .map(|v| v as f32)
                .filter(|v| v.is_finite())
        };
        let opacity = get_num("opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        let rotation = get_num("rotation").unwrap_or(0.0);
        let border_color = image_style
            .and_then(|im| im.get("borderColor"))
            .and_then(serde_json::Value::as_str)
            .and_then(mm_layout::Color::parse);
        let border_width = get_num("borderWidth").unwrap_or(0.0).clamp(0.0, 40.0);
        let shadow = image_style
            .and_then(|im| im.get("shadowVisible"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let mut group_attrs = String::new();
        if opacity < 1.0 {
            let _ = write!(group_attrs, r#" opacity="{opacity:.2}""#);
        }
        if rotation.abs() > f32::EPSILON {
            let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
            let _ = write!(
                group_attrs,
                r#" transform="rotate({rotation:.1} {cx:.1} {cy:.1})""#
            );
        }
        let grouped = !group_attrs.is_empty() || shadow || border_color.is_some();
        if grouped {
            let _ = write!(out, r#"<g{group_attrs}>"#);
        }
        if shadow {
            // 阴影用半透明黑色矩形近似（原版阴影模糊参数未查明，已如实降级）。
            let _ = write!(
                out,
                r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="#000000" fill-opacity="0.28" rx="2"/>"##,
                at.x + 3.0,
                at.y + 4.0,
                at.w,
                at.h
            );
        }
        let data = picture
            .entry()
            .and_then(|entry| image(entry).map(|bytes| (entry, bytes)))
            .and_then(|(entry, bytes)| Some((mime(entry, &bytes)?, bytes)));
        match data {
            Some((mime, bytes)) => {
                let _ = write!(
                    out,
                    r#"<image {place} preserveAspectRatio="xMidYMid meet" href="data:{mime};base64,{}"/>"#,
                    base64(&bytes)
                );
            }
            None => {
                let _ = write!(
                    out,
                    r##"<rect {place} fill="none" stroke="#9aa0a6" stroke-dasharray="4 3"/>"##
                );
            }
        }
        if picture.video {
            let ((x, y), r, [a, b, c]) = mm_layout::PlacedImage::play_mark(at);
            let _ = write!(
                out,
                r##"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" fill="#000000" fill-opacity="0.55"/><path d="M{:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}Z" fill="#ffffff"/>"##,
                a.0, a.1, b.0, b.1, c.0, c.1
            );
        }
        if let (Some(color), true) = (border_color, border_width > 0.0) {
            let _ = write!(
                out,
                r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="{}" stroke-width="{border_width:.1}"/>"#,
                at.x + border_width / 2.0,
                at.y + border_width / 2.0,
                (at.w - border_width).max(0.0),
                (at.h - border_width).max(0.0),
                color.to_hex()
            );
        }
        if grouped {
            out.push_str("</g>");
        }
    }
    // 排在前面的标记画在上层，所以倒着画。
    for marker in node.markers.iter().rev() {
        let class = match marker.id.as_str() {
            "mm-note" => " class=\"note-icon\"",
            "mm-task-cancelled" => " class=\"task-cancelled-icon\"",
            _ => "",
        };
        let _ = write!(
            out,
            r#"<g{class} transform="translate({:.1} {:.1}) scale({:.2})">"#,
            rect.x + marker.x,
            rect.y + marker.y,
            marker.size
        );
        let prims = mm_layout::topic_info_art(&marker.id, ink, doc, node.topic)
            .unwrap_or_else(|| marker_art(&marker.id).prims);
        for prim in prims {
            draw_prim(out, &prim);
        }
        out.push_str("</g>");
    }

    // 「块」模式笔记卡片：矩形卡片 + 折行文本（真实几何来自布局层）。
    for (label, slot) in &node.labels {
        let at = node.absolute(*slot);
        let (background, ink) = behind.label(label, (at.x + at.w / 2., at.center_y()));
        let _ = write!(
            out,
            r#"<rect class="topic-label" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{}" stroke="{}"/><text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="13" fill="{}">{}</text>"#,
            at.x,
            at.y,
            at.w,
            at.h,
            background.map_or_else(|| "none".to_owned(), |c| c.to_hex()),
            mm_layout::LABEL_LINE.to_hex(),
            at.x + at.w / 2.,
            at.center_y() + 4.5,
            ink.to_hex(),
            escape(label)
        );
    }
    if let Some(note) = &node.note {
        let at = node.absolute(note.rect);
        let _ = write!(
            out,
            r##"<rect class="note-card" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3" fill="{}" stroke="#d9c97e" stroke-width="0.8"/>"##,
            at.x,
            at.y,
            at.w,
            at.h,
            mm_layout::NOTE_PAPER.to_hex()
        );
        let note_font = node.font_size * 0.78;
        for (i, line) in note.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline = rect.y + note.text_y + note.line_height * (i as f32 + 0.75);
            let _ = write!(
                out,
                r##"<text class="note-text" x="{:.1}" y="{:.1}" font-size="{note_font:.1}" fill="{}">{}</text>"##,
                rect.x + note.text_x,
                baseline,
                mm_layout::NOTE_INK.to_hex(),
                escape(line)
            );
        }
    }

    if let Some(d) = &node.details {
        for (i, line) in d.text.split('\n').enumerate() {
            let _ = write!(
                out,
                r#"<text class="topic-details" x="{:.1}" y="{:.1}" font-size="{:.1}" fill="{}">{}</text>"#,
                rect.x + d.x,
                rect.y + d.y + d.size + i as f32 * d.line_height,
                d.size,
                ink.to_hex(),
                escape(line)
            );
        }
    }

    if let Some(grid) = &node.grid {
        draw_grid(out, grid, rect, ink);
    }

    // 主题内任务信息行（task.displayInTopic）。
    if let Some(task) = &node.task {
        let at = node.absolute(task.rect);
        let color = behind.task(node, style.fill).to_hex();
        let deco = if task.status.as_deref() == Some("cancelled") {
            r#" text-decoration="line-through""#
        } else {
            ""
        };
        let task_font = node.font_size * 0.72;
        let _ = write!(
            out,
            r##"<text class="task-row" x="{:.1}" y="{:.1}" font-size="{task_font:.1}" fill="{color}"{deco}>{}</text>"##,
            at.x,
            at.y + task_font,
            escape(&task.text)
        );
    }

    if node.hidden > 0 {
        let (x, y) = node.badge_center(12.0);
        let _ = write!(
            out,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="9" fill="#ffffff" stroke="{}" stroke-width="1.5"/><text x="{x:.1}" y="{:.1}" text-anchor="middle" font-size="9" fill="#1f2a44">{}</text>"##,
            style.line_color.to_hex(),
            y + 3.2,
            node.hidden
        );
    }
}

fn weight_attr(style: &mm_layout::TopicStyle) -> String {
    match style.weight {
        400 => String::new(),
        700 => r#" font-weight="bold""#.into(),
        w => format!(r#" font-weight="{w}""#),
    }
}

fn decoration_attr(underline: bool, strike: bool) -> String {
    let value = match (underline, strike) {
        (true, true) => "underline line-through",
        (true, false) => "underline",
        (false, true) => "line-through",
        (false, false) => return String::new(),
    };
    format!(r#" text-decoration="{value}""#)
}

/// 主题指定的字体名，按优先顺序。去掉引号和尖括号，免得破坏输出的 XML。
pub(crate) fn family_names(family: Option<&str>, cjk: Option<&str>) -> Vec<String> {
    [family, cjk]
        .into_iter()
        .flatten()
        .flat_map(|list| list.split(','))
        .map(|f| f.replace(['"', '\'', '<', '>', '&'], ""))
        .map(|f| f.trim().trim_start_matches('@').to_string())
        .filter(|f| !f.is_empty() && f != "sans-serif")
        .collect()
}

/// 指定的字体排在默认字体前面，系统没有这些字体时按默认字体显示。
fn family_attr(family: Option<&str>, cjk: Option<&str>) -> String {
    let names: Vec<String> = family_names(family, cjk)
        .iter()
        .map(|f| format!("'{f}'"))
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!(r#" font-family="{}, {FONT}""#, names.join(", "))
    }
}

fn draw_prim(out: &mut String, prim: &Prim) {
    let _ = match prim {
        Prim::Circle {
            center,
            radius,
            fill,
            stroke,
        } => {
            let fill = fill.map_or("none".to_string(), |c| c.to_hex());
            let (color, width) = stroke.map_or(("none".to_string(), 0.0), |(c, w)| (c.to_hex(), w));
            write!(
                out,
                r#"<circle cx="{:.3}" cy="{:.3}" r="{radius:.3}" fill="{fill}" stroke="{color}" stroke-width="{width:.3}"/>"#,
                center.0, center.1
            )
        }
        Prim::Polygon { points, fill } => {
            let list: Vec<String> = points
                .iter()
                .map(|(x, y)| format!("{x:.3},{y:.3}"))
                .collect();
            write!(
                out,
                r#"<polygon points="{}" fill="{}"/>"#,
                list.join(" "),
                fill.to_hex()
            )
        }
        Prim::Line {
            from,
            to,
            color,
            width,
        } => write!(
            out,
            r#"<line x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}" stroke="{}" stroke-width="{width:.3}" stroke-linecap="round"/>"#,
            from.0,
            from.1,
            to.0,
            to.1,
            color.to_hex()
        ),
        Prim::Text { text, size, color } => write!(
            out,
            r#"<text x="0.5" y="{:.3}" text-anchor="middle" font-size="{size:.3}" font-weight="bold" fill="{}">{}</text>"#,
            0.5 + size * 0.35,
            color.to_hex(),
            escape(text)
        ),
    };
}

/// 按扩展名判断图片类型。不认识的不嵌入。
/// 按内容认图片格式，认不出再看后缀。真实文件里有后缀写成 png 的 JPEG。
fn mime(entry: &str, bytes: &[u8]) -> Option<&'static str> {
    let head = &bytes[..bytes.len().min(512)];
    Some(match head {
        _ if head.starts_with(b"\x89PNG") => "image/png",
        _ if head.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        _ if head.starts_with(b"GIF8") => "image/gif",
        _ if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") => "image/webp",
        _ if raster::looks_like_svg(bytes) => "image/svg+xml",
        _ => match entry.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            _ => return None,
        },
    })
}

pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// XML 1.0 不允许的字符：除制表、换行、回车以外的控制字符，以及两个「非字符」。
/// 标题里混进一个，整张图、整份 Office 文件就打不开。
pub(crate) fn xml_allows(c: char) -> bool {
    !matches!(c, '\u{fffe}' | '\u{ffff}') && (c >= ' ' || matches!(c, '\t' | '\n' | '\r'))
}

/// SVG 渲染器默认基方向为从左到右。隔离整行，行首尾的方向标记让句末标点
/// 跟随阿拉伯文或希伯来文；原始标题和内部字母顺序不变。
fn title_line(text: &str) -> String {
    if mm_layout::direction::rtl_base(text) {
        format!("&#x2067;&#x200F;{}&#x200F;&#x2069;", escape(text))
    } else {
        escape(text)
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\r' => {}
            c if !xml_allows(c) => {}
            c => out.push(c),
        }
    }
    out
}

fn draw_date(out: &mut String, width: f32, height: f32, date: &str, ink: mm_layout::Color) {
    let x = width / 2.0;
    let y = height - 12.0;
    let color = ink.to_hex();
    let _ = write!(
        out,
        r#"<text x="{x}" y="{y}" text-anchor="middle" font-size="14" fill="{color}">{date}</text>"#,
        date = escape(date),
    );
}

/// 概要/标注的内边距（mm-layout 的 padding 不公开，这里按同样的表自己算一份；
/// 数值来自 docs/format/05，未经原版样本核对）。builtin_theme 时用默认外观间距。
pub(crate) fn aux_padding(style: &mm_layout::TopicStyle) -> (f32, f32) {
    let _ = style;
    (12.0, 6.0)
}

/// 画叠加层：平铺水印与署名。叠加层在画布的 SVG 坐标之外，用整张图的尺寸。
fn draw_overlays(
    out: &mut String,
    width: f32,
    height: f32,
    overlays: &Overlays,
    paper: mm_layout::Color,
) {
    let tile = |out: &mut String, wm: &TextWatermark| {
        let (cw, ch) = wm.cell;
        if wm.text.is_empty() || cw < 8.0 || ch < 8.0 {
            return;
        }
        // 覆盖整张图（含旋转后的边角），平铺数量封顶 400，避免超大画布生成巨型 SVG。
        let cols = ((width / cw).ceil() as i32 + 2).clamp(1, 40);
        let rows = ((height / ch).ceil() as i32 + 2).clamp(1, 40);
        if cols * rows > 400 {
            return;
        }
        let mut grid = String::new();
        for row in 0..rows {
            for col in 0..cols {
                let x = col as f32 * cw + cw / 2.0;
                let y = row as f32 * ch + ch / 2.0;
                let _ = write!(
                    grid,
                    r#"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" font-size="{:.0}" fill="{}" fill-opacity="{:.2}" transform="rotate({:.1} {x:.1} {y:.1})">{}</text>"#,
                    wm.font_size,
                    wm.color.to_hex(),
                    wm.opacity.clamp(0.0, 1.0),
                    wm.rotation,
                    escape(&wm.text)
                );
            }
        }
        out.push_str(&grid);
    };
    if !overlays.strip_watermark
        && let Some(wm) = &overlays.sheet_watermark
    {
        tile(out, wm);
    }
    if let Some(wm) = &overlays.print_watermark {
        tile(out, wm);
    }
    if let Some((text, position)) = &overlays.branding
        && !text.is_empty()
    {
        let margin = 14.0;
        let y = height - 12.0;
        let (x, anchor) = match position.as_str() {
            "bottomLeft" => (margin, "start"),
            "bottomCenter" => (width / 2.0, "middle"),
            _ => (width - margin, "end"),
        };
        // 白底衬条保证署名在任何背景上可读（自定的原创样式）。
        let width_est = text.chars().count() as f32 * 7.5 + 12.0;
        let rx = match anchor {
            "start" => x - 6.0,
            "middle" => x - width_est / 2.0,
            _ => x - width_est + 6.0,
        };
        let mut ink = mm_layout::Color::rgb(0x5f, 0x63, 0x68);
        if !paper.is_pale() {
            ink = ink.legible_on(mm_layout::Color::WHITE.with_alpha(0.75).over(paper));
        }
        let _ = write!(
            out,
            r##"<rect x="{rx:.1}" y="{:.1}" width="{width_est:.1}" height="20" rx="4" fill="#ffffff" fill-opacity="0.75"/><text x="{x:.1}" y="{y:.1}" text-anchor="{anchor}" font-size="12" fill="{}">{}</text>"##,
            y - 16.0,
            ink.to_hex(),
            escape(text)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
    use mm_model::{Sheet, Slot, Topic};

    #[test]
    fn titles_are_escaped_and_every_node_is_drawn() {
        let mut doc = Document::new();
        let root = doc
            .alloc(Topic::new("r", Some("A & B <tag>".into())))
            .unwrap();
        let child = doc
            .alloc(Topic::new("c", Some("两行\n标题".into())))
            .unwrap();
        doc.link(root, Slot::Attached, child).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
        let image = svg(&doc, &layout);

        assert!(image.contains("A &amp; B &lt;tag&gt;"));
        assert!(!image.contains("<tag>"));
        assert_eq!(image.matches("<tspan").count(), 3, "根 1 行 + 子主题 2 行");
        assert_eq!(image.matches("<path d=\"M").count(), 1, "一条连线");
        assert!(
            image.contains(&format!("fill=\"{}\"", layout.background.to_hex())),
            "背景用算出来的画布颜色"
        );
    }

    #[test]
    fn drawing_in_parallel_keeps_the_order() {
        let items: Vec<usize> = (0..20_001).collect();
        let draw = |out: &mut String, i: &usize| {
            let _ = write!(out, "{i},");
        };
        let mut one_by_one = String::from("头");
        items.iter().for_each(|i| draw(&mut one_by_one, i));
        let mut together = String::from("头");
        draw_all(&mut together, &items, draw);
        assert!(one_by_one == together);
    }

    #[test]
    fn markers_and_images_are_drawn_and_images_are_embedded() {
        let mut doc = Document::new();
        let mut topic = Topic::new("r", Some("带图".into()));
        topic.extra.insert(
            "markers".into(),
            serde_json::json!([{"markerId": "priority-1"}, {"markerId": "task-half"}]),
        );
        topic.extra.insert(
            "image".into(),
            serde_json::json!({"src": "xap:resources/a.png", "width": 40, "height": 30}),
        );
        let root = doc.alloc(topic).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
        let node = &layout.nodes[0];
        assert_eq!(node.markers.len(), 2);
        let picture = node.image.as_ref().unwrap();
        assert!(picture.rect.bottom() <= node.text.y, "图片默认在标题上方");
        assert!(
            node.markers[1].x + node.markers[1].size <= node.text.x,
            "标记在标题左边"
        );

        let plain = svg(&doc, &layout);
        assert_eq!(
            plain.matches("<g transform=\"translate(").count(),
            3,
            "两个标记各一组"
        );
        assert!(
            plain.contains("stroke-dasharray"),
            "拿不到图片内容时画占位框"
        );

        let embedded = svg_with_images(&doc, &layout, &|entry| {
            (entry == "resources/a.png").then(|| b"Man".to_vec())
        });
        assert!(embedded.contains("data:image/png;base64,TWFu"));
    }

    #[test]
    fn base64_pads_short_tails() {
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }
}

#[cfg(test)]
mod mixed_direction {
    use super::*;
    use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
    use mm_model::{Sheet, Topic};

    #[test]
    fn arabic_sentence_stays_in_logical_order_with_rtl_boundaries() {
        let mut doc = Document::new();
        let title = "تقرير (Q3) جاهز.";
        let root = doc.alloc(Topic::new("r", Some(title.into()))).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
        let svg = svg(&doc, &layout);
        assert!(svg.contains(&format!("&#x200F;{title}&#x200F;")));
        assert!(svg.contains(&format!("&#x2067;&#x200F;{title}&#x200F;&#x2069;")));
        assert_eq!(doc.topic(root).unwrap().title_str(), title);
    }
}
