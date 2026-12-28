//! 将文档导出为 PNG 或 JPEG 位图。

use resvg::{tiny_skia, usvg};

use super::{Adornments, Document, Overlays, SheetLayout, render_svg, union_rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterFormat {
    Png,
    Jpeg,
}

impl RasterFormat {
    pub fn accepts(self, path: &std::path::Path) -> bool {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match self {
            RasterFormat::Png => ext == "png",
            RasterFormat::Jpeg => ext == "jpeg" || ext == "jpg",
        }
    }

    pub(crate) fn encode(self, pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>, String> {
        match self {
            RasterFormat::Png => pixmap.encode_png().map_err(|e| e.to_string()),
            RasterFormat::Jpeg => {
                let mut buf = Vec::new();
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 92);
                let rgb: Vec<u8> = pixmap
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|px| [px[0], px[1], px[2]])
                    .collect();
                let w = pixmap.width();
                let h = pixmap.height();
                enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                    .map_err(|e| e.to_string())?;
                Ok(buf)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RasterOptions {
    pub scale: u32,
    pub aspect: &'static str,
    pub margin: u32,
    pub background: Option<[u8; 3]>,
    pub radius: u32,
    pub shadow: bool,
    pub date: bool,
    pub transparent: bool,
}
impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            scale: 1,
            aspect: "auto",
            margin: 32,
            background: None,
            radius: 0,
            shadow: false,
            date: false,
            transparent: false,
        }
    }
}

pub(super) const DATE_HEIGHT: f32 = 32.;
/// 把文档渲染为图片字节流，同时返回像素宽高。
///
/// * `doc`    — 文档模型。
/// * `layout` — 已计算好的画布布局。
/// * `image`  — 按路径查找嵌入图片的回调。
pub fn rasterize(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    rasterize_full(
        options,
        date,
        format,
        &crate::SceneInput {
            doc,
            layout,
            image,
            adornments: None,
            overlays: &Overlays::default(),
        },
    )
}

/// 完整版位图渲染：附加物（关系线、外框、概要、标注、编号）参与画面与画布尺寸，
/// 叠加层（水印、署名）画在图像上。
pub fn rasterize_full(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    scene: &crate::SceneInput,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    rasterize_measured(options, date, format, scene)
        .map(|r| (r.bytes, r.width, r.height, r.skipped))
}

/// 位图连同「为了不超出上限缩小了多少」。
pub fn rasterize_measured(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    scene: &crate::SceneInput,
) -> Result<Raster, String> {
    render(options, date, format, scene, None)
}

pub struct Raster {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// 没能画出来的图片数。
    pub skipped: usize,
    /// 相对所选倍数的缩放，1 表示没有缩小。
    pub ratio: f32,
}

/// 包内预览直接按目标像素栅格化，大图不分配原尺寸位图。
pub fn thumbnail_png(scene: &crate::SceneInput) -> Result<Vec<u8>, String> {
    render(
        &RasterOptions::default(),
        None,
        RasterFormat::Png,
        scene,
        Some(1024),
    )
    .map(|r| r.bytes)
}

/// 给 Agent 看的预览：最长边不超过 `max_side`，大图直接按目标像素栅格化。
pub fn preview_png(
    scene: &crate::SceneInput,
    max_side: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    render(
        &RasterOptions::default(),
        None,
        RasterFormat::Png,
        scene,
        Some(max_side),
    )
    .map(|r| (r.bytes, r.width, r.height))
}

/// 解析导出用的 SVG，文字用系统字体。
/// 解析导出的 SVG，缺字时按导出同一套规则换字体。
pub fn parse_svg(svg: &str) -> Result<usvg::Tree, String> {
    let resolvers = usvg::Resolvers {
        font: crate::fonts::system(),
        ..Default::default()
    };
    usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &resolvers)
        .map_err(|e| format!("SVG 解析失败: {e}"))
}

/// 仅处理千枝刚生成的 SVG，沿用位图渲染的字体回退。转成轮廓后不能再选中文字。
pub fn outline_svg(svg: &str) -> Result<String, String> {
    let tree = parse_svg(svg)?;
    let outlined = tree.to_string(&usvg::WriteOptions {
        preserve_text: false,
        ..Default::default()
    });
    if svg.contains("<text") && !outlined.contains("<path") {
        return Err("没有可用的字体轮廓，请检查系统字体或改用保留文字的 SVG".into());
    }
    Ok(outlined)
}

const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 32_000_000;

/// 超出位图上限时要缩到几分之几；不超时为 1。
fn shrink_to_limits(w: f32, h: f32) -> f32 {
    let area = (MAX_PIXELS as f32 / (w * h)).sqrt();
    // 各边向上取整后仍不能越界，留一点余量。
    let ratio = (MAX_SIDE as f32 / w.max(h)).min(area);
    if ratio < 1.0 { ratio * 0.999 } else { 1.0 }
}

/// 一张导出图的 SVG 和它的外框尺寸，位图和矢量 PDF 共用。
pub(crate) struct Framed {
    pub svg: String,
    outer: (f32, f32),
    skipped: usize,
    offset: (f32, f32),
}

/// 整张画布连同边距的 SVG，给矢量 PDF 用。第二项是布局坐标到画面坐标的平移量。
pub fn framed_svg(
    options: &RasterOptions,
    scene: &crate::SceneInput,
) -> Result<(String, (f32, f32)), String> {
    frame(options, None, RasterFormat::Jpeg, scene).map(|f| (f.svg, f.offset))
}

fn frame(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    scene: &crate::SceneInput,
) -> Result<Framed, String> {
    let (doc, layout, image, adornments, overlays) = (
        scene.doc,
        scene.layout,
        scene.image,
        scene.adornments,
        scene.overlays,
    );
    let bounds = match adornments.and_then(Adornments::bounds) {
        Some(extra) => union_rect(layout.bounds, extra),
        None => layout.bounds,
    };
    use std::cell::Cell;
    let remaining = Cell::new((16 * 1024 * 1024usize, 16_000_000u64));
    let loaded = Cell::new(0usize);
    let safe_image: &dyn Fn(&str) -> Option<Vec<u8>> = &|name: &str| {
        let (budget, pixels) = remaining.get();
        if budget == 0 || pixels == 0 {
            return None;
        }
        let bytes = image(name)?;
        if bytes.len() > budget.min(8 * 1024 * 1024) {
            return None;
        }
        // 按内容认格式：真实文件里有后缀写成 png 的 JPEG。SVG 先画成位图。
        let bytes = if looks_like_svg(&bytes) {
            svg_preview_png(&bytes).ok()?
        } else {
            bytes
        };
        let fmt = image::guess_format(&bytes).ok()?;
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), fmt)
            .into_dimensions()
            .ok()?;
        let area = u64::from(w) * u64::from(h);
        if area > pixels || w > 16384 || h > 16384 {
            return None;
        }
        remaining.set((budget - bytes.len(), pixels - area));
        // 头部可读不代表像素数据完整。损坏的资源与缺失资源一起报告。
        image::load_from_memory_with_format(&bytes, fmt).ok()?;
        loaded.set(loaded.get() + 1);
        Some(bytes)
    };
    let margin = (options.margin as f32)
        .max((options.radius as f32 * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil())
        + ink_padding(layout);
    // 为阴影留出两轮模糊半径和向下偏移，再校正最终长宽比。
    let inset = if options.shadow { 12u32 } else { 0 };
    let extra = (2 * inset) as f32;
    let (footer_width, footer_height) = if date.is_some() {
        (128.0 + 2.0 * options.radius as f32, DATE_HEIGHT)
    } else {
        (0.0, 0.0)
    };
    let outer = fit_ratio(
        (bounds.w + margin * 2.0).max(footer_width) + extra,
        bounds.h + margin * 2.0 + extra + footer_height,
        options.aspect,
    )?;
    let size = (outer.0 - extra, outer.1 - extra);
    let background: String = match options.background {
        Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
        None => layout.background.to_hex(),
    };

    let background: Option<String> = if options.transparent && format == RasterFormat::Png {
        None
    } else {
        Some(background)
    };
    let date = date.map(|label| {
        let bg = layout.background;
        let [r, g, b] = options.background.unwrap_or([bg.r, bg.g, bg.b]);
        let light =
            background.is_some() && (299 * r as u32 + 587 * g as u32 + 114 * b as u32) < 128000;
        (label, light)
    });
    let offset = crate::centered(size, bounds, date.is_some());
    let svg = render_svg(
        &crate::SceneInput {
            doc,
            layout,
            image: safe_image,
            adornments,
            overlays,
        },
        &crate::SvgFrame {
            size,
            background,
            date: date.map(|(label, light)| (label.to_string(), light)),
            bounds,
            frame: None,
        },
    );
    let skipped = layout
        .nodes
        .iter()
        .filter(|n| n.image.is_some())
        .count()
        .saturating_sub(loaded.get());

    Ok(Framed {
        svg,
        outer,
        skipped,
        offset,
    })
}

fn render(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    scene: &crate::SceneInput,
    max_side: Option<u32>,
) -> Result<Raster, String> {
    let Framed {
        svg,
        outer,
        skipped,
        ..
    } = frame(options, date, format, scene)?;
    let tree = parse_svg(&svg)?;
    let inset = if options.shadow { 12u32 } else { 0 };

    let size = tiny_skia::IntSize::from_wh(outer.0 as u32, outer.1 as u32)
        .ok_or_else(|| "非法图像尺寸".to_string())?;
    let scale = options.scale;
    if scale == 0 || scale > 3 {
        return Err(format!("非法倍数: {scale}"));
    }
    let wanted = max_side.map_or(1., |limit| (limit as f32 / outer.0.max(outer.1)).min(1.));
    // 图太大时缩小到上限以内，而不是拒绝导出。调用方从返回的像素尺寸看得出缩了多少。
    let ratio = wanted
        * shrink_to_limits(
            outer.0 * scale as f32 * wanted,
            outer.1 * scale as f32 * wanted,
        );
    let scaled = |side: u32| ((side as f32 * ratio).ceil() as u32).max(1);
    let w = size
        .width()
        .checked_mul(scale)
        .ok_or_else(|| "宽度溢出".to_string())?;
    let h = size
        .height()
        .checked_mul(scale)
        .ok_or_else(|| "高度溢出".to_string())?;
    let (w, h) = (scaled(w), scaled(h));
    if w > 16384 || h > 16384 {
        return Err(format!("边长超限: {w}x{h}"));
    }
    let pixels = (w as u64)
        .checked_mul(h as u64)
        .ok_or_else(|| "像素总数溢出".to_string())?;
    if pixels > 32_000_000 {
        return Err(format!("像素总数超限: {pixels}"));
    }
    let unit = scale as f32 * ratio;
    let px = |n: u32| (n as f32 * unit).round() as u32;
    let pad = px(inset);
    let transform =
        tiny_skia::Transform::from_scale(unit, unit).post_translate(pad as f32, pad as f32);
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;

    // JPEG 不存透明度。先铺白色以免预乘像素的边缘变暗。
    if format == RasterFormat::Jpeg && !options.shadow {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    if options.shadow {
        round_corners(&mut pixmap, px(options.radius), RasterFormat::Png, pad);
        add_shadow(&mut pixmap, px(1).max(1), format);
    } else {
        round_corners(&mut pixmap, px(options.radius), format, 0);
    }
    let bytes = format.encode(&pixmap)?;

    Ok(Raster {
        bytes,
        width: w,
        height: h,
        skipped,
        ratio,
    })
}

/// 专区位图导出：先渲染整张画布（含附加物与叠加层），再把画面平移到
/// 专区视口重新栅格化，产出正好按专区边界裁切的位图。
/// 返回 `(图像字节, 宽, 高, 跳过图片数)`。
pub fn rasterize_zone(
    format: RasterFormat,
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    adornments: Option<&Adornments>,
    overlays: &Overlays,
    zone: mm_layout::Rect,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    use std::cell::Cell;
    let loaded = Cell::new(0usize);
    let counting: &dyn Fn(&str) -> Option<Vec<u8>> = &|name: &str| {
        let bytes = image(name)?;
        loaded.set(loaded.get() + 1);
        Some(bytes)
    };
    let svg = super::svg_zone(doc, layout, counting, adornments, overlays, zone);
    let (bytes, w, h) = svg_to_raster(&svg, format)?;
    let skipped = layout
        .nodes
        .iter()
        .filter(|n| n.image.is_some())
        .count()
        .saturating_sub(loaded.get());
    Ok((bytes, w, h, skipped))
}

/// 图片自己写明的宽高。只读文件头，不解码。
pub fn image_natural_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let size = if looks_like_svg(bytes) {
        let text = std::str::from_utf8(bytes).ok()?;
        let xml = usvg::roxmltree::Document::parse(text).ok()?;
        let root = xml.root_element();
        let side = |name| {
            let raw = root.attribute(name)?.trim().trim_end_matches("px");
            raw.parse::<f32>().ok()
        };
        match (side("width"), side("height")) {
            (Some(w), Some(h)) => (w, h),
            _ => {
                let numbers: Vec<f32> = root
                    .attribute("viewBox")?
                    .split([' ', ','])
                    .filter_map(|n| n.parse().ok())
                    .collect();
                (*numbers.get(2)?, *numbers.get(3)?)
            }
        }
    } else {
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        (w as f32, h as f32)
    };
    (size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

/// 内容是不是 SVG。
pub(crate) fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with('<') && head.contains("<svg")
}

/// 只为包内静态矢量图生成缩略图。禁止外部资源、嵌套位图、滤镜和 DTD。
/// 预览最多放大四倍，长边不超过 1024 像素，不改变包内原始 SVG。
pub fn svg_preview_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    svg_fitted(bytes, 1024, 4.0)
}

/// 把用户的 SVG 画成长边 `side` 像素的 PNG，限制和 [`svg_preview_png`] 相同。
pub fn svg_png(bytes: &[u8], side: u32) -> Result<Vec<u8>, String> {
    svg_fitted(bytes, side.clamp(16, 2048), f32::INFINITY)
}

fn svg_fitted(bytes: &[u8], longest: u32, most: f32) -> Result<Vec<u8>, String> {
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("SVG 预览上限为 2 MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "SVG 需要 UTF-8 编码")?;
    let xml = usvg::roxmltree::Document::parse(text).map_err(|_| "无效的 SVG 文件")?;
    if xml.root_element().tag_name().name() != "svg" {
        return Err("缺少 SVG 根元素".into());
    }
    for (i, node) in xml.descendants().enumerate() {
        if i >= 20000
            || matches!(
                node.tag_name().name(),
                "filter" | "image" | "foreignObject" | "script"
            )
            || node
                .attributes()
                .any(|a| a.name() == "href" && !a.value().starts_with('#'))
        {
            return Err("仅支持不含外部引用的简单静态 SVG".into());
        }
    }
    let resolvers = usvg::Resolvers {
        font: crate::fonts::system(),
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let options = usvg::Options {
        max_depth: 64,
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&xml, &options, &resolvers).map_err(|_| "SVG 解析失败")?;
    let size = tree.size();
    let side = size.width().max(size.height());
    if !side.is_finite() || side > 65536.0 {
        return Err("SVG 画布尺寸超出预览上限".into());
    }
    let longest = longest as f32;
    let scale = (longest / side).min(most);
    let pixels = |n: f32| (n * scale).ceil().clamp(1.0, longest) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(pixels(size.width()), pixels(size.height()))
        .ok_or("无法分配 SVG 预览")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    RasterFormat::Png.encode(&pixmap)
}

/// 把一段独立的 SVG 栅格化为 PNG 或 JPEG 字节。
/// 返回 `(图像字节, 宽, 高)`。
pub fn svg_to_raster(svg: &str, format: RasterFormat) -> Result<(Vec<u8>, u32, u32), String> {
    let tree = parse_svg(svg)?;
    let size = tree.size();
    let ratio = shrink_to_limits(size.width(), size.height());
    let w = (size.width() * ratio).ceil().max(1.0) as u32;
    let h = (size.height() * ratio).ceil().max(1.0) as u32;
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;
    if format == RasterFormat::Jpeg {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(ratio, ratio),
        &mut pixmap.as_mut(),
    );
    let bytes = format.encode(&pixmap)?;
    Ok((bytes, w, h))
}

/// 把一段独立的 SVG 栅格化为 JPEG 字节（PDF 的大纲、演说文字页用）。
/// 返回 (jpeg, 宽, 高)。
pub(crate) fn svg_to_jpeg(svg: &str) -> Result<(Vec<u8>, u32, u32), String> {
    svg_to_raster(svg, RasterFormat::Jpeg)
}

fn fit_ratio(width: f32, height: f32, aspect: &str) -> Result<(f32, f32), String> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(format!("非法尺寸 {width}x{height}"));
    }
    let (rw, rh): (f32, f32) = match aspect {
        "auto" => return Ok((width.ceil(), height.ceil())),
        "1:1" => (1.0, 1.0),
        "4:3" => (4.0, 3.0),
        "16:9" => (16.0, 9.0),
        "3:4" => (3.0, 4.0),
        "9:16" => (9.0, 16.0),
        other => return Err(format!("未知比例 {other}")),
    };
    let units = (width / rw).max(height / rh).ceil();
    Ok((units * rw, units * rh))
}

fn ink_padding(layout: &SheetLayout) -> f32 {
    let mut max_pad: f32 = 0.0;
    for node in &layout.nodes {
        let bw = node.style.border_width / 2.0;
        let lw = node.style.line_width / 2.0;
        if bw > max_pad {
            max_pad = bw;
        }
        if lw > max_pad {
            max_pad = lw;
        }
        if node.hidden > 0 {
            let (cx, cy) = node.badge_center(12.0);
            let r = 10.0;
            let b = &layout.bounds;
            let overflow = (b.x + r - cx)
                .max(cx + r - b.x - b.w)
                .max(b.y + r - cy)
                .max(cy + r - b.y - b.h);
            if overflow > max_pad {
                max_pad = overflow;
            }
        }
    }
    max_pad.ceil()
}

fn round_corners(map: &mut tiny_skia::Pixmap, radius: u32, format: RasterFormat, pad: u32) {
    let w = map.width();
    let h = map.height();
    let r = radius.min((w.min(h) / 2).saturating_sub(pad));
    let pad = pad as usize;
    if r == 0 {
        return;
    }
    let bg = if matches!(format, RasterFormat::Jpeg) {
        255.0
    } else {
        0.0
    };
    let data = map.data_mut();
    let w = w as usize;
    let ri = r as usize;
    for y in 0..ri {
        for x in 0..ri {
            let dx = r as f32 - x as f32 - 0.5;
            let dy = r as f32 - y as f32 - 0.5;
            let a = (r as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let (x, y) = (x + pad, y + pad);
            let positions = [
                y * w + x,
                y * w + (w - 1 - x),
                (h as usize - 1 - y) * w + x,
                (h as usize - 1 - y) * w + (w - 1 - x),
            ];
            for &idx in &positions {
                let off = idx * 4;
                for c in 0..4 {
                    let old = data[off + c] as f32;
                    data[off + c] = (old * a + bg * (1.0 - a)).round() as u8;
                }
            }
        }
    }
}

/// 滑动窗口在边界外补零，横纵各扫描一遍。
fn blur(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines, stride, step) = if horizontal {
        (w, h, 1usize, w)
    } else {
        (h, w, w, 1usize)
    };
    let win = (2 * r + 1) as u32;
    for line in 0..lines {
        let base = line * step;
        let mut sum: u32 = 0u32;
        for k in 0..=r.min(len - 1) {
            sum += src[base + k * stride] as u32;
        }
        for i in 0..len {
            let half = win / 2;
            dst[base + i * stride] = ((sum + half) / win) as u8;
            if i >= r {
                sum -= src[base + (i - r) * stride] as u32;
            }
            if i + r + 1 < len {
                sum += src[base + (i + r + 1) * stride] as u32;
            }
        }
    }
}

/// 预乘像素下，黑色投影位于图像后方，只增加不透明度。
fn add_shadow(map: &mut tiny_skia::Pixmap, scale: u32, format: RasterFormat) {
    let w = map.width() as usize;
    let h = map.height() as usize;
    let r = (4 * scale) as usize;
    let mut alpha: Vec<u8> = map.data().as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    let mut tmp: Vec<u8> = vec![0u8; alpha.len()];
    for _ in 0..2 {
        blur(&alpha, &mut tmp, w, h, r, true);
        blur(&tmp, &mut alpha, w, h, r, false);
    }
    map.data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
        .for_each(|(i, p)| {
            let sa = i
                .checked_sub(r * w)
                .and_then(|j| alpha.get(j))
                .copied()
                .unwrap_or(0u8);
            let sa = (sa as u32 * 28 + 50) / 100;
            let a = p[3] as u32 + ((255 - p[3] as u32) * sa + 127) / 255;
            if format == RasterFormat::Jpeg {
                p[0] = (p[0] as u32 + 255 - a) as u8;
                p[1] = (p[1] as u32 + 255 - a) as u8;
                p[2] = (p[2] as u32 + 255 - a) as u8;
                p[3] = 255;
            } else {
                p[3] = a as u8;
            }
        });
}

#[cfg(test)]
mod svg_preview_tests {
    use super::*;

    #[test]
    fn unsupported_and_oversized_svg_resources_are_rejected() {
        for body in [
            r#"<image href="outside.png"/>"#,
            r#"<image href="data:image/png;base64,AAAA"/>"#,
            r#"<use href="file:///external.svg"/>"#,
            "<filter/>",
            "<script/>",
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">{body}</svg>"#
            );
            assert!(svg_preview_png(svg.as_bytes()).is_err());
        }
        assert!(
            svg_preview_png(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="999999" height="999999"/>"#
            )
            .is_err()
        );
        assert!(svg_preview_png(&vec![0; 2 * 1024 * 1024 + 1]).is_err());
    }

    #[test]
    fn picture_kind_and_size_come_from_the_content() {
        let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="64px" height="48px"/>"#;
        assert_eq!(image_natural_size(svg), Some((64.0, 48.0)));
        let boxed = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 20"/>"#;
        assert_eq!(image_natural_size(boxed), Some((30.0, 20.0)));
        let png = svg_preview_png(svg).unwrap();
        assert_eq!(image_natural_size(&png), Some((256.0, 192.0)));
        assert_eq!(image_natural_size(b"not an image"), None);
        assert!(looks_like_svg(svg) && !looks_like_svg(&png));
    }
}
