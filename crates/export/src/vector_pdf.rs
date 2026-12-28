//! 矢量 PDF：把已经排好的 SVG 逐个图元写进 PDF，文字嵌入字体子集，能放大、选中和搜索。
//!
//! 只处理导出用到的图元。遇到滤镜、蒙版一类没有对应写法的内容返回错误，
//! 由调用方退回整页图片，不悄悄漏画。

use crate::raster::parse_svg;
use crate::{PdfLink, PdfPage, PdfTarget};
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::configure::{ConfigurationBuilder, PdfVersion};
use krilla::destination::{Destination, XyzDestination};
use krilla::embed::{AssociationKind, EmbeddedFile};
use krilla::geom::{Path, PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{
    Fill, FillRule, LineCap, LineJoin, LinearGradient, Paint, Pattern, RadialGradient,
    SpreadMethod, Stop, Stroke, StrokeDash,
};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use krilla::{Document, SerializeSettings};
use resvg::tiny_skia::{self, PathSegment};
use resvg::usvg;
use std::collections::HashMap;

/// PDF 页面边长上限（点）。更大的页面很多阅读器打不开。
const MAX_SIDE: f32 = 14_400.0;
/// 图元嵌套上限。
const MAX_DEPTH: usize = 256;

type Done = Result<(), String>;

/// 装进 PDF 的一个文件，在阅读器的附件栏里取出。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// 页面以外的选项。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfExtra {
    pub files: Vec<PdfFile>,
    /// 文字画成轮廓：不嵌字体，但也不能选中和搜索。
    pub outline_text: bool,
}

/// 每段 SVG 一页，页面大小是 SVG 尺寸乘 `scale`。
pub fn vector_pdf(pages: &[PdfPage], scale: f32, extra: &PdfExtra) -> Result<Vec<u8>, String> {
    // 1.7 起附件名才能写中文，没有附件时仍用老阅读器都认的 1.4。
    let version = if extra.files.is_empty() {
        PdfVersion::Pdf14
    } else {
        PdfVersion::Pdf17
    };
    write(pages, scale, settings(version), extra)
}

/// PDF 1.4 不用压缩对象表，老阅读器和打印店也能打开。
fn settings(version: PdfVersion) -> SerializeSettings {
    let version = ConfigurationBuilder::new().with_version(version);
    SerializeSettings {
        configuration: version.finish().unwrap_or_default(),
        ..Default::default()
    }
}

/// 能点的区域。`scales` 是各页实际用的倍数。
fn annotation(link: &PdfLink, zoom: f32, scales: &[f32]) -> Option<Annotation> {
    let r = link.rect;
    let rect = Rect::from_xywh(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom)?;
    let target = match &link.to {
        PdfTarget::Url(url) => Target::Action(Action::Link(LinkAction::new(url.clone()))),
        PdfTarget::Place { page, x, y } => {
            let there = scales.get(*page)?;
            let point = Point::from_xy(x * there, y * there);
            Target::Destination(Destination::Xyz(XyzDestination::new(*page, point)))
        }
    };
    Some(Annotation::new_link(
        LinkAnnotation::new(rect, target),
        None,
    ))
}

fn write(
    pages: &[PdfPage],
    scale: f32,
    settings: SerializeSettings,
    extra: &PdfExtra,
) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("没有可导出的页面".into());
    }
    let mut pdf = Document::new_with(settings);
    for file in &extra.files {
        let done = pdf.embed_file(EmbeddedFile {
            path: file.name.clone(),
            mime_type: None,
            description: None,
            association_kind: AssociationKind::Unspecified,
            data: file.bytes.clone().into(),
            modification_date: None,
            compress: None,
            location: None,
        });
        done.ok_or_else(|| format!("附件重名：{}", file.name))?;
    }
    let mut fonts = HashMap::new();
    let trees = pages
        .iter()
        .map(|page| parse_svg(&page.svg))
        .collect::<Result<Vec<_>, _>>()?;
    // 太大的页面缩到上限以内。跳转目标可能在别的页，先算好每一页的倍数。
    let scales: Vec<f32> = trees
        .iter()
        .map(|tree| scale.min(MAX_SIDE / tree.size().width().max(tree.size().height())))
        .collect();
    for ((content, tree), &scale) in pages.iter().zip(&trees).zip(&scales) {
        let (w, h) = (tree.size().width(), tree.size().height());
        let size = PageSettings::from_wh(w * scale, h * scale).ok_or("非法页面尺寸")?;
        let mut page = pdf.start_page_with(size);
        let mut surface = page.surface();
        // 画到一半出错也要让页面正常收尾，错误最后再返回。
        let drawn = Painter {
            tree,
            fonts: &mut fonts,
            zoom: scale,
            outline_text: extra.outline_text,
        }
        .group(tree.root(), &mut surface, 0);
        surface.finish();
        for link in &content.links {
            if let Some(area) = annotation(link, scale, &scales) {
                page.add_annotation(area);
            }
        }
        page.finish();
        drawn?;
        fonts.clear(); // 字体编号只在同一棵树里有效。
    }
    pdf.finish().map_err(|e| format!("生成 PDF 失败：{e:?}"))
}

type FontKey = (usvg::FontKey, Vec<([u8; 4], u32)>);

struct Painter<'a> {
    tree: &'a usvg::Tree,
    fonts: &'a mut HashMap<FontKey, Option<Font>>,
    /// 所有坐标直接乘好倍数再写出。PDF 1.4 的数值不能超过 32767，
    /// 大图用原坐标加一个缩放矩阵会越界。
    zoom: f32,
    outline_text: bool,
}

impl Painter<'_> {
    /// 换到乘过倍数的坐标系里的同一个变换：只有平移量变。
    fn matrix(&self, t: tiny_skia::Transform) -> tiny_skia::Transform {
        tiny_skia::Transform {
            tx: t.tx * self.zoom,
            ty: t.ty * self.zoom,
            ..t
        }
    }

    fn group(&mut self, group: &usvg::Group, surface: &mut Surface, depth: usize) -> Done {
        if depth > MAX_DEPTH {
            return Err("图形嵌套太深".into());
        }
        if !group.filters().is_empty()
            || group.mask().is_some()
            || group.blend_mode() != usvg::BlendMode::Normal
        {
            return Err("含有滤镜、蒙版或混合模式".into());
        }
        surface.push_transform(&matrix(self.matrix(group.transform())));
        let mut pushed = 1;
        let mut done = Ok(());
        let mut clip = group.clip_path();
        while let Some(path) = clip {
            match clip_outline(path, self.zoom) {
                Ok((outline, rule)) => {
                    surface.push_clip_path(&outline, &rule);
                    pushed += 1;
                }
                Err(e) => done = Err(e),
            }
            clip = path.clip_path();
        }
        if group.opacity() != usvg::Opacity::ONE {
            surface.push_opacity(unit(group.opacity().get()));
            surface.push_isolated();
            pushed += 2;
        }
        for node in group.children() {
            if done.is_err() {
                break;
            }
            done = match node {
                usvg::Node::Group(g) => self.group(g, surface, depth + 1),
                usvg::Node::Path(p) => self.path(p, surface, depth),
                usvg::Node::Image(i) => self.image(i, surface, depth),
                usvg::Node::Text(t) => self.text(t, surface, depth),
            };
        }
        for _ in 0..pushed {
            surface.pop();
        }
        done
    }

    fn path(&mut self, path: &usvg::Path, surface: &mut Surface, depth: usize) -> Done {
        if !path.is_visible() {
            return Ok(());
        }
        let Some(outline) = outline(
            path.data(),
            tiny_skia::Transform::from_scale(self.zoom, self.zoom),
        ) else {
            return Ok(());
        };
        let plain = tiny_skia::Transform::identity();
        let fill = path
            .fill()
            .map(|f| self.fill(f, surface, plain, depth))
            .transpose()?;
        let stroke = path
            .stroke()
            .map(|s| self.stroke(s, surface, plain, depth))
            .transpose()?;
        // 两者都空时库会默认涂黑。
        if fill.is_none() && stroke.is_none() {
            return Ok(());
        }
        let passes = match (path.paint_order(), fill, stroke) {
            (usvg::PaintOrder::StrokeAndFill, Some(fill), Some(stroke)) => {
                vec![(None, Some(stroke)), (Some(fill), None)]
            }
            (_, fill, stroke) => vec![(fill, stroke)],
        };
        for (fill, stroke) in passes {
            surface.set_fill(fill);
            surface.set_stroke(stroke);
            surface.draw_path(&outline);
        }
        Ok(())
    }

    fn image(&mut self, image: &usvg::Image, surface: &mut Surface, depth: usize) -> Done {
        if !image.is_visible() {
            return Ok(());
        }
        let (w, h) = (image.size().width(), image.size().height());
        let size = Size::from_wh(w * self.zoom, h * self.zoom).ok_or("图片没有尺寸")?;
        let decoded = match image.kind() {
            usvg::ImageKind::JPEG(d) => Image::from_jpeg(d.clone().into(), false),
            usvg::ImageKind::PNG(d) => Image::from_png(d.clone().into(), false),
            usvg::ImageKind::SVG(tree) => {
                let bounds = Rect::from_xywh(0.0, 0.0, size.width(), size.height());
                let clip = bounds.and_then(rectangle).ok_or("图片没有尺寸")?;
                surface.push_clip_path(&clip, &FillRule::NonZero);
                let done = Painter {
                    tree,
                    fonts: &mut HashMap::new(),
                    zoom: self.zoom,
                    outline_text: self.outline_text,
                }
                .group(tree.root(), surface, depth + 1);
                surface.pop();
                return done;
            }
            _ => return Err("不支持的图片格式".into()),
        };
        surface.draw_image(decoded.map_err(|e| format!("图片无法嵌入：{e}"))?, size);
        Ok(())
    }

    fn text(&mut self, text: &usvg::Text, surface: &mut Surface, depth: usize) -> Done {
        for span in text.layouted().iter().filter(|s| s.visible) {
            for line in [&span.overline, &span.underline].into_iter().flatten() {
                self.path(line, surface, depth)?;
            }
            let size = span.font_size.get() * self.zoom;
            for glyph in &span.positioned_glyphs {
                let font = self.font(span, glyph.font).ok_or("字体无法嵌入")?;
                // 字形变换里含「字号 ÷ 每字单位数」，字号由 PDF 自己处理，先除掉。
                let unscale = font.units_per_em() / span.font_size.get();
                let place = self.matrix(
                    glyph
                        .transform()
                        .pre_concat(tiny_skia::Transform::from_scale(unscale, unscale)),
                );
                let Some(back) = place.invert() else {
                    continue;
                };
                let fill = span
                    .fill
                    .as_ref()
                    .map(|f| self.fill(f, surface, back, depth))
                    .transpose()?;
                let stroke = span
                    .stroke
                    .as_ref()
                    .map(|s| self.stroke(s, surface, back, depth))
                    .transpose()?;
                if fill.is_none() && stroke.is_none() {
                    continue;
                }
                surface.push_transform(&matrix(place));
                let passes = match (span.paint_order, fill, stroke) {
                    // 先描边再填充时，描边画成轮廓，免得同一段文字被选中两次。
                    (usvg::PaintOrder::StrokeAndFill, Some(fill), Some(stroke)) => {
                        vec![(None, Some(stroke), true), (Some(fill), None, false)]
                    }
                    (_, fill, stroke) => vec![(fill, stroke, false)],
                };
                for (fill, stroke, outlined) in passes {
                    let outlined = outlined || self.outline_text;
                    surface.set_fill(fill);
                    surface.set_stroke(stroke);
                    let id = GlyphId::new(glyph.id.0);
                    let one = KrillaGlyph::new(id, 0.0, 0.0, 0.0, 0.0, 0..glyph.text.len(), None);
                    let start = Point::from_xy(0.0, 0.0);
                    surface.draw_glyphs(start, &[one], font.clone(), &glyph.text, size, outlined);
                }
                surface.pop();
            }
            if let Some(line) = &span.line_through {
                self.path(line, surface, depth)?;
            }
        }
        Ok(())
    }

    fn font(&mut self, span: &usvg::layout::Span, key: usvg::FontKey) -> Option<Font> {
        let axes: Vec<([u8; 4], u32)> = span
            .variations
            .iter()
            .map(|v| (v.tag, v.value.to_bits()))
            .collect();
        let tree = self.tree;
        self.fonts
            .entry((key, axes))
            .or_insert_with(|| {
                let data = tree.font(key)?;
                let axes: Vec<(Tag, f32)> = span
                    .variations
                    .iter()
                    .map(|v| (Tag::new(&v.tag), v.value))
                    .collect();
                Font::new_variable(data.data.clone().into(), data.index, &axes)
            })
            .clone()
    }

    fn fill(
        &mut self,
        fill: &usvg::Fill,
        surface: &mut Surface,
        back: tiny_skia::Transform,
        depth: usize,
    ) -> Result<Fill, String> {
        Ok(Fill {
            paint: self.paint(fill.paint(), surface, back, depth)?,
            opacity: unit(fill.opacity().get()),
            rule: fill_rule(fill.rule()),
        })
    }

    fn stroke(
        &mut self,
        stroke: &usvg::Stroke,
        surface: &mut Surface,
        back: tiny_skia::Transform,
        depth: usize,
    ) -> Result<Stroke, String> {
        Ok(Stroke {
            paint: self.paint(stroke.paint(), surface, back, depth)?,
            width: stroke.width().get() * self.zoom,
            miter_limit: stroke.miterlimit().get(),
            line_cap: match stroke.linecap() {
                usvg::LineCap::Butt => LineCap::Butt,
                usvg::LineCap::Round => LineCap::Round,
                usvg::LineCap::Square => LineCap::Square,
            },
            line_join: match stroke.linejoin() {
                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => LineJoin::Miter,
                usvg::LineJoin::Round => LineJoin::Round,
                usvg::LineJoin::Bevel => LineJoin::Bevel,
            },
            opacity: unit(stroke.opacity().get()),
            dash: stroke.dasharray().map(|array| StrokeDash {
                array: array.iter().map(|n| n * self.zoom).collect(),
                offset: stroke.dashoffset() * self.zoom,
            }),
        })
    }

    /// `back` 抵消逐字变换，让渐变和图案按整段文字铺，而不是每个字重来一遍。
    fn paint(
        &mut self,
        paint: &usvg::Paint,
        surface: &mut Surface,
        back: tiny_skia::Transform,
        depth: usize,
    ) -> Result<Paint, String> {
        let back = back.pre_scale(self.zoom, self.zoom);
        let spread = |method| match method {
            usvg::SpreadMethod::Pad => SpreadMethod::Pad,
            usvg::SpreadMethod::Reflect => SpreadMethod::Reflect,
            usvg::SpreadMethod::Repeat => SpreadMethod::Repeat,
        };
        let stops = |stops: &[usvg::Stop]| {
            let stop = |s: &usvg::Stop| Stop {
                offset: unit(s.offset().get()),
                color: color(s.color()).into(),
                opacity: unit(s.opacity().get()),
            };
            stops.iter().map(stop).collect()
        };
        Ok(match paint {
            usvg::Paint::Color(c) => color(*c).into(),
            usvg::Paint::LinearGradient(g) => LinearGradient {
                x1: g.x1(),
                y1: g.y1(),
                x2: g.x2(),
                y2: g.y2(),
                transform: matrix(back.pre_concat(g.transform())),
                spread_method: spread(g.spread_method()),
                stops: stops(g.stops()),
                anti_alias: false,
            }
            .into(),
            usvg::Paint::RadialGradient(g) => RadialGradient {
                cx: g.cx(),
                cy: g.cy(),
                cr: g.r().get(),
                fx: g.fx(),
                fy: g.fy(),
                fr: 0.0,
                transform: matrix(back.pre_concat(g.transform())),
                spread_method: spread(g.spread_method()),
                stops: stops(g.stops()),
                anti_alias: false,
            }
            .into(),
            usvg::Paint::Pattern(p) => {
                let mut builder = surface.stream_builder();
                let mut tile = builder.surface();
                let done = Painter {
                    tree: self.tree,
                    fonts: &mut *self.fonts,
                    zoom: 1.0, // 图块用自己的坐标系，倍数在下面的变换里。
                    outline_text: self.outline_text,
                }
                .group(p.root(), &mut tile, depth + 1);
                tile.finish();
                done?;
                let rect = p.rect();
                Pattern {
                    stream: builder.finish(),
                    transform: matrix(
                        back.pre_concat(p.transform())
                            .pre_translate(rect.x(), rect.y()),
                    ),
                    width: rect.width(),
                    height: rect.height(),
                }
                .into()
            }
        })
    }
}

fn unit(value: f32) -> NormalizedF32 {
    NormalizedF32::new(value.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE)
}

fn color(c: usvg::Color) -> rgb::Color {
    rgb::Color::new(c.red, c.green, c.blue)
}

fn matrix(t: tiny_skia::Transform) -> Transform {
    Transform::from_row(t.sx, t.ky, t.kx, t.sy, t.tx, t.ty)
}

fn fill_rule(rule: usvg::FillRule) -> FillRule {
    match rule {
        usvg::FillRule::NonZero => FillRule::NonZero,
        usvg::FillRule::EvenOdd => FillRule::EvenOdd,
    }
}

fn outline(path: &tiny_skia::Path, transform: tiny_skia::Transform) -> Option<Path> {
    let path = path.clone().transform(transform)?;
    let mut out = PathBuilder::new();
    trace(&path, &mut out);
    out.finish()
}

fn trace(path: &tiny_skia::Path, out: &mut PathBuilder) {
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => out.move_to(p.x, p.y),
            PathSegment::LineTo(p) => out.line_to(p.x, p.y),
            PathSegment::QuadTo(a, p) => out.quad_to(a.x, a.y, p.x, p.y),
            PathSegment::CubicTo(a, b, p) => out.cubic_to(a.x, a.y, b.x, b.y, p.x, p.y),
            PathSegment::Close => out.close(),
        }
    }
}

fn rectangle(rect: Rect) -> Option<Path> {
    let mut out = PathBuilder::new();
    out.push_rect(rect);
    out.finish()
}

/// 裁剪区。只认一个形状，多个形状的组合在 PDF 里没有等价写法。
fn clip_outline(clip: &usvg::ClipPath, zoom: f32) -> Result<(Path, FillRule), String> {
    let mut group = clip.root();
    let mut transform = clip.transform().post_scale(zoom, zoom);
    loop {
        let [node] = group.children() else {
            return Err("复杂的裁剪区".into());
        };
        match node {
            usvg::Node::Group(inner) if inner.clip_path().is_none() => {
                transform = transform.pre_concat(inner.transform());
                group = inner;
            }
            usvg::Node::Path(path) => {
                let rule = path
                    .fill()
                    .map_or(FillRule::NonZero, |f| fill_rule(f.rule()));
                let path = outline(path.data(), transform).ok_or("空的裁剪区")?;
                return Ok((path, rule));
            }
            _ => return Err("复杂的裁剪区".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readable(body: &str) -> Result<String, String> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100" font-family="sans-serif">{body}</svg>"#
        );
        let settings = SerializeSettings {
            compress_content_streams: false,
            ..settings(PdfVersion::Pdf14)
        };
        write(&[svg.into()], 2.0, settings, &PdfExtra::default())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    #[test]
    fn text_stays_text_and_shapes_stay_vector() {
        let pdf = readable(
            r##"<defs><pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><path d="M0 0L4 4" stroke="#000"/></pattern></defs>
            <rect width="200" height="100" fill="url(#p)"/><g opacity="0.5"><circle cx="20" cy="20" r="9" fill="#f00" stroke="#00f" stroke-dasharray="2 1"/></g>
            <text x="10" y="50" font-size="16">Az</text>"##,
        )
        .unwrap();
        assert!(!pdf.contains("/DCTDecode") && !pdf.contains("/Subtype /Image"));
        assert!(pdf.contains("/FontFile"), "字体要嵌进文件，换台机器也能看");
        // 字形到文字的对照表：A 是 0041，z 是 007A。有它才能搜索和复制。
        assert!(pdf.contains("beginbfchar") || pdf.contains("beginbfrange"));
        assert!(pdf.contains("<0041>") && pdf.contains("<007A>"));
        assert!(pdf.contains("400") && pdf.contains("200"), "页面按倍数放大");
    }

    #[test]
    fn unsupported_content_is_an_error_not_a_silent_gap() {
        let blur = r##"<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs><rect width="50" height="50" filter="url(#f)"/>"##;
        assert!(readable(blur).is_err());
        assert!(vector_pdf(&[], 1.0, &PdfExtra::default()).is_err());
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="50">{blur}</svg>"#
        );
        let (bytes, reason) = crate::pdf_from_svgs(&[svg], 1).unwrap();
        assert!(reason.is_some() && bytes.starts_with(b"%PDF"));
    }
}
