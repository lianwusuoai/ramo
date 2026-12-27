//! 外框（docs/format/06 §3.2）：框住父主题的一段子主题，标题贴在框的上边外侧。
//!
//! 几何只在这里算一次，桌面画布和导出共用；排位引擎按 [`wraps`] 给兄弟主题留位。

use crate::{Color, ElementStyle, Face, LinePattern, Placed, Rect, Side, TextMeasurer};
use mm_model::{Document, TopicKey};
use mm_style::Elements;
use std::collections::HashMap;

/// 一个外框。
#[derive(Clone, Debug, PartialEq)]
pub struct Boundary {
    /// 文件里的 id，没写时为空。
    pub id: String,
    /// 写着这个外框的主题。
    pub parent: TopicKey,
    /// 覆盖第几个到第几个子主题（闭区间）。框住整个分支（`master`）时为 `None`。
    pub range: Option<(usize, usize)>,
    pub body: Rect,
    pub radius: f32,
    /// 不是普通圆角矩形时的轮廓：波浪、扇贝、手绘等。
    pub figure: Option<crate::Figure>,
    pub stroke: Color,
    /// 线宽，0 表示不画线。
    pub width: f32,
    pub pattern: LinePattern,
    pub fill: Option<(Color, f32)>,
    pub title: Option<BoundaryTitle>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundaryTitle {
    pub text: String,
    /// 标题底框，颜色用外框的线色。
    pub rect: Rect,
    pub size: f32,
    pub color: Color,
}

impl Boundary {
    /// 连标题一起占的范围。
    pub fn bounds(&self) -> Rect {
        match &self.title {
            Some(title) => self.body.union(&title.rect),
            None => self.body,
        }
    }
}

impl BoundaryTitle {
    /// 文字左边和竖直中线。
    pub fn text_at(&self) -> (f32, f32) {
        (self.rect.x + 10.0, self.rect.center_y() + 1.0)
    }
}

/// 解析范围串 `(起,止)`，闭区间下标。
pub fn parse_range(range: &str) -> Option<(usize, usize)> {
    let (s, e) = range
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split_once(',')?;
    let (s, e) = (s.trim().parse().ok()?, e.trim().parse().ok()?);
    (s <= e).then_some((s, e))
}

/// 标题底框的高度：一行字加上 5、下 3 的内边距。
fn title_height(size: f32) -> f32 {
    size * 1.25 + 8.0
}

/// 要画的标题。整张画布关掉外框标题时没有。
fn title_of(title: Option<&str>, shown: bool) -> Option<&str> {
    title.filter(|t| shown && !t.is_empty())
}

fn titles_shown(doc: &Document, sheet: usize) -> bool {
    doc.sheets()
        .get(sheet)
        .and_then(|s| s.extra.get("showBoundaryTitle"))
        .and_then(|v| v.as_bool())
        != Some(false)
}

fn line_width(style: &ElementStyle) -> f32 {
    style.line_width.unwrap_or(2.0)
}

/// 外框要兄弟主题让出的空。`first`、`last` 按文件顺序说。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Wrap {
    pub pad: f32,
    pub title: f32,
    pub first: bool,
    pub last: bool,
}

impl Wrap {
    /// 分支盒的左、上、右、下各要加多少。`stack` 是兄弟往哪边排。
    pub fn margins(self, stack: Side) -> [f32; 4] {
        let Wrap {
            pad,
            title,
            first,
            last,
        } = self;
        let on = |yes: bool, v: f32| if yes { v } else { 0.0 };
        match stack {
            Side::Right => [on(first, pad), pad + title, on(last, pad), pad],
            Side::Left => [on(last, pad), pad + title, on(first, pad), pad],
            Side::Up => [pad, on(last, pad + title), pad, on(first, pad)],
            _ => [pad, on(first, pad + title), pad, on(last, pad)],
        }
    }
}

/// 每个被框住的子主题要多留多少空，键是 `nodes` 下标。没有外框的画布返回空表。
pub(crate) fn wraps(
    doc: &Document,
    nodes: &[Placed],
    children: &[Vec<usize>],
) -> HashMap<usize, Wrap> {
    let mut out = HashMap::new();
    let mut look = None;
    for (index, node) in nodes.iter().enumerate() {
        if children[index].is_empty() {
            continue;
        }
        let Some(items) = doc
            .topic(node.topic)
            .and_then(|t| t.extra.get("boundaries")?.as_array())
        else {
            continue;
        };
        if look.is_none() {
            let Some(sheet) = doc.sheet_of(nodes[0].topic) else {
                return out;
            };
            look = Elements::new(doc, sheet).map(|e| (e, titles_shown(doc, sheet)));
        }
        let Some((elements, shown)) = &look else {
            return out;
        };
        let kids: Vec<usize> = children[index]
            .iter()
            .copied()
            .filter(|&k| nodes[k].aux.is_none())
            .collect();
        for item in items {
            let Some((s, e)) = item
                .get("range")
                .and_then(|r| r.as_str())
                .and_then(parse_range)
                .filter(|&(_, e)| {
                    let all = doc.topic(node.topic).map(|t| t.children().len());
                    all.is_some_and(|all| e < all)
                })
                .and_then(|range| crate::only::shown_range(doc, nodes, index, &kids, range))
            else {
                continue;
            };
            let style = elements.style("boundary", item);
            let pad = 9.0 + line_width(&style);
            let title = title_of(item.get("title").and_then(|t| t.as_str()), *shown)
                .map_or(0.0, |_| title_height(style.font_size.unwrap_or(14.0)));
            for (i, &k) in kids.iter().enumerate().take(e + 1).skip(s) {
                let wrap: &mut Wrap = out.entry(k).or_default();
                wrap.pad = wrap.pad.max(pad);
                wrap.title = wrap.title.max(title);
                wrap.first |= i == s;
                wrap.last |= i == e;
            }
        }
    }
    out
}

/// 算出全部外框，以及范围不合法或子主题没显示而画不出的个数。
pub(crate) fn layout(
    doc: &Document,
    sheet: usize,
    nodes: &[Placed],
    measure: &dyn TextMeasurer,
) -> (Vec<Boundary>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0;
    let has = |n: &Placed| {
        doc.topic(n.topic)
            .is_some_and(|t| t.extra.contains_key("boundaries"))
    };
    if !nodes.iter().any(has) {
        return (out, skipped);
    }
    let Some(elements) = Elements::new(doc, sheet) else {
        return (out, skipped);
    };
    let shown = titles_shown(doc, sheet);
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent {
            kids[p].push(i);
        }
    }
    // 从叶子往上算每个分支占的范围。里层的外框算进分支里，外层的框才不会和它重叠。
    let mut branch: Vec<Rect> = nodes.iter().map(Placed::occupied).collect();
    for index in (0..nodes.len()).rev() {
        for &k in &kids[index] {
            branch[index] = branch[index].union(&branch[k]);
        }
        let Some(topic) = doc.topic(nodes[index].topic).filter(|_| has(&nodes[index])) else {
            continue;
        };
        let items = topic.extra.get("boundaries").and_then(|v| v.as_array());
        let mut grown = branch[index];
        for item in items.into_iter().flatten() {
            let raw = item.get("range").and_then(|v| v.as_str()).unwrap_or("");
            let range = parse_range(raw);
            let inner = match range {
                None if raw == "master" => Some(branch[index]),
                None => None,
                // 有的子主题没画出来时，框住画出来的那些；一个都没有就不画。
                Some((_, e)) if e >= topic.children().len() => None,
                Some(range) => {
                    let kids = &kids[index];
                    match crate::only::shown_range(doc, nodes, index, kids, range) {
                        Some((s, e)) => kids
                            .get(s..=e)
                            .and_then(|c| c.iter().map(|&k| branch[k]).reduce(|a, b| a.union(&b))),
                        None => continue,
                    }
                }
            };
            let Some(inner) = inner else {
                // 折叠起来的子主题看不见，框自然也不画，不算数据有问题。
                skipped += usize::from(nodes[index].hidden == 0);
                continue;
            };
            let style = elements.style("boundary", item);
            let width = line_width(&style);
            let pad = 9.0 + width;
            let body = Rect {
                x: inner.x - pad,
                y: inner.y - pad,
                w: inner.w + pad * 2.0,
                h: inner.h + pad * 2.0,
            };
            let size = style.font_size.unwrap_or(14.0);
            // 标题比框宽时照样写全，不截断（原版会折行，见 docs/format/06 §3.2）。
            let title = title_of(item.get("title").and_then(|t| t.as_str()), shown).map(|text| {
                let face = Face::plain(size);
                let h = title_height(size);
                BoundaryTitle {
                    text: text.to_string(),
                    rect: Rect {
                        x: body.x + 15.0 + width,
                        y: body.y - h,
                        w: measure.measure_face(text, &face).w + 20.0,
                        h,
                    },
                    size,
                    color: style.text_color.unwrap_or(Color::BLACK),
                }
            });
            let radius = style.boundary_radius(width, body.w, body.h);
            let mut figure = crate::figure::boundary(style.shape_name().unwrap_or(""), body);
            if style.sketch {
                let mut rough = figure.unwrap_or_else(|| crate::Figure {
                    faces: vec![crate::figure::round_rect(body, radius)],
                    stroke_faces: true,
                    ..Default::default()
                });
                rough.roughen();
                figure = Some(rough);
            }
            let boundary = Boundary {
                id: item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                parent: nodes[index].topic,
                range,
                body,
                radius,
                figure,
                stroke: style.line_color.unwrap_or(mm_style::BOUNDARY_LINE),
                width,
                pattern: style.line_pattern.unwrap_or(LinePattern::Dash),
                fill: style.fill.map(|c| (c, style.fill_opacity.unwrap_or(0.2))),
                title,
            };
            grown = grown.union(&boundary.bounds());
            out.push(boundary);
        }
        branch[index] = grown;
    }
    // 外层的先画，里层的盖在上面。
    out.reverse();
    (out, skipped)
}
