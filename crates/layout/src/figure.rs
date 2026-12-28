//! 直角、圆角矩形之外的外形：流程图、括号、云朵等主题形状，波浪、扇贝等外框形状，
//! 以及手绘描边和斜线填充。
//!
//! 形状的名字来自文件格式（docs/format/03 §3.1、§3.4），轮廓是本软件自己画的，
//! 细节比例未经原版确认。

use crate::Rect;
use mm_style::{FillPattern, Glyph, LinePattern, Shape, TopicStyle};
use std::f32::consts::{PI, TAU};

type P = (f32, f32);

/// 一个外形画出来要的全部几何。先铺底，再画纹理，最后描线。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figure {
    /// 闭合面，按顺序画，后面的盖住前面的。
    pub faces: Vec<Vec<P>>,
    /// 面自己的边要不要描。括号类、手绘的边在 `lines` 里。
    pub stroke_faces: bool,
    /// 只描边的线。
    pub lines: Vec<Vec<P>>,
    /// 用填充色画的纹理线。非空时面不铺底色。
    pub hatch: Vec<Vec<P>>,
}

/// 单位方格里的点按比例放进矩形。
struct Frame(Rect);

impl Frame {
    fn at(&self, x: f32, y: f32) -> P {
        (self.0.x + self.0.w * x, self.0.y + self.0.h * y)
    }
    fn poly(&self, points: &[P]) -> Vec<P> {
        points.iter().map(|&(x, y)| self.at(x, y)).collect()
    }
}

fn arc(center: P, rx: f32, ry: f32, from: f32, to: f32, steps: usize) -> Vec<P> {
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            (center.0 + rx * a.cos(), center.1 + ry * a.sin())
        })
        .collect()
}

fn cubic(a: P, b: P, c: P, d: P) -> impl Iterator<Item = P> {
    (1..=16).map(move |i| crate::cubic_point([a, b, c, d], i as f32 / 16.0))
}

pub(crate) fn round_rect(r: Rect, radius: f32) -> Vec<P> {
    let k = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if k < 0.1 {
        return Frame(r).poly(&[(0., 0.), (1., 0.), (1., 1.), (0., 1.)]);
    }
    let (l, t, rr, b) = (r.x + k, r.y + k, r.right() - k, r.bottom() - k);
    [
        ((l, t), PI),
        ((rr, t), PI * 1.5),
        ((rr, b), 0.0),
        ((l, b), PI * 0.5),
    ]
    .into_iter()
    .flat_map(|(c, a)| arc(c, k, k, a, a + PI / 2.0, 6))
    .collect()
}

fn face(points: Vec<P>) -> Figure {
    Figure {
        faces: vec![points],
        stroke_faces: true,
        ..Figure::default()
    }
}

fn topic_radius(rect: Rect) -> f32 {
    (rect.h * 0.25).min(8.0)
}

/// 三次曲线围成的闭合轮廓：起点，加上每段的两个控制点和终点（单位方格坐标）。
fn blob(f: &Frame, start: P, segments: &[[P; 3]]) -> Vec<P> {
    let mut at = f.at(start.0, start.1);
    let mut out = vec![at];
    for [b, c, d] in segments {
        let end = f.at(d.0, d.1);
        out.extend(cubic(at, f.at(b.0, b.1), f.at(c.0, c.1), end));
        at = end;
    }
    out
}

/// 流程图、括号这些形状的轮廓。
fn glyph(kind: Glyph, r: Rect) -> Figure {
    let f = Frame(r);
    let (l, t, right, b) = (r.x, r.y, r.right(), r.bottom());
    let (cx, cy) = (r.x + r.w / 2.0, r.center_y());
    // 斜边、箭头这些横向占的宽度按高度算，盒子很长时也不会拉变形。
    let slant = crate::draw::slant(r).min(r.w / 3.0);
    let lines = |lines: Vec<Vec<P>>, radius: f32| Figure {
        faces: vec![round_rect(r, radius)],
        stroke_faces: false,
        lines,
        hatch: Vec::new(),
    };
    match kind {
        Glyph::Circle => face(arc((cx, cy), r.w / 2.0, r.h / 2.0, 0.0, TAU, 48)),
        Glyph::DoubleCircle => Figure {
            lines: vec![arc(
                (cx, cy),
                r.w / 2.0 - 4.0,
                r.h / 2.0 - 4.0,
                0.0,
                TAU,
                48,
            )],
            ..face(arc((cx, cy), r.w / 2.0, r.h / 2.0, 0.0, TAU, 48))
        },
        Glyph::Stack => {
            let step = 4.0f32.min(r.h / 6.0);
            let (w, h) = (r.w - step, r.h - step);
            let at = |x, y| Rect { x, y, w, h };
            let k = topic_radius(r);
            Figure {
                faces: vec![
                    round_rect(at(l + step, t + step), k),
                    round_rect(at(l, t), k),
                ],
                stroke_faces: true,
                ..Figure::default()
            }
        }
        Glyph::Card => face(round_rect(r, 3.0)),
        Glyph::CutCorner => {
            let k = slant.min(12.0);
            Figure {
                lines: vec![vec![(right - k, t), (right - k, t + k), (right, t + k)]],
                ..face(vec![
                    (l, t),
                    (right - k, t),
                    (right, t + k),
                    (right, b),
                    (l, b),
                ])
            }
        }
        Glyph::DoubleUnderline => Figure {
            lines: vec![
                vec![(l, b - 4.0), (right, b - 4.0)],
                vec![(l, b), (right, b)],
            ],
            ..Figure::default()
        },
        Glyph::SquareBracket => {
            let k = 6.0f32.min(r.w / 4.0);
            lines(
                vec![
                    vec![(l + k, t), (l, t), (l, b), (l + k, b)],
                    vec![(right - k, t), (right, t), (right, b), (right - k, b)],
                ],
                0.0,
            )
        }
        Glyph::RoundBracket => {
            let k = 8.0f32.min(r.w / 4.0);
            lines(
                vec![
                    arc((l + k, cy), k, r.h / 2.0, PI * 1.5, PI * 0.5, 16),
                    arc((right - k, cy), k, r.h / 2.0, -PI * 0.5, PI * 0.5, 16),
                ],
                k,
            )
        }
        Glyph::CurlyBracket => {
            let k = 4.0f32.min(r.w / 8.0);
            let side = |x: f32, dir: f32| {
                let (tip, spine, end) = (x, x + dir * k, x + dir * 2.0 * k);
                let mut line = vec![(end, t)];
                line.extend(cubic((end, t), (spine, t), (spine, t), (spine, t + k)));
                line.push((spine, cy - k));
                line.extend(cubic((spine, cy - k), (spine, cy), (spine, cy), (tip, cy)));
                line.extend(cubic((tip, cy), (spine, cy), (spine, cy), (spine, cy + k)));
                line.push((spine, b - k));
                line.extend(cubic((spine, b - k), (spine, b), (spine, b), (end, b)));
                line
            };
            lines(vec![side(l, 1.0), side(right, -1.0)], 0.0)
        }
        Glyph::CornerQuote => {
            let k = (r.h * 0.35).min(r.w / 4.0);
            lines(
                vec![
                    vec![(l, t + k), (l, t), (l + k, t)],
                    vec![(right, b - k), (right, b), (right - k, b)],
                ],
                0.0,
            )
        }
        Glyph::BookQuote | Glyph::DoubleBookQuote => {
            let k = (r.h * 0.22).min(r.w / 8.0);
            let chevron = |x: f32, dir: f32| {
                vec![
                    (x + dir * k, t + r.h * 0.15),
                    (x, cy),
                    (x + dir * k, b - r.h * 0.15),
                ]
            };
            let mut marks = vec![chevron(l, 1.0), chevron(right, -1.0)];
            if kind == Glyph::DoubleBookQuote {
                marks.push(chevron(l + k * 0.7, 1.0));
                marks.push(chevron(right - k * 0.7, -1.0));
            }
            lines(marks, 0.0)
        }
        Glyph::DoubleQuote => {
            let k = (r.h * 0.2).min(6.0);
            let mark = |x: f32, y: f32, dir: f32| {
                let mut line = vec![(x + dir * k * 0.6, y)];
                line.extend(cubic(
                    (x + dir * k * 0.6, y),
                    (x, y + dir * k * 0.3),
                    (x, y + dir * k),
                    (x + dir * k * 0.3, y + dir * k * 1.4),
                ));
                line
            };
            lines(
                vec![
                    mark(l + 1.0, t + 2.0, 1.0),
                    mark(l + 1.0 + k, t + 2.0, 1.0),
                    mark(right - 1.0, b - 2.0, -1.0),
                    mark(right - 1.0 - k, b - 2.0, -1.0),
                ],
                0.0,
            )
        }
        Glyph::Waterdrop => face(blob(
            &f,
            (0.5, 0.0),
            &[
                [(0.62, 0.2), (1.0, 0.4), (1.0, 0.64)],
                [(1.0, 0.86), (0.78, 1.0), (0.5, 1.0)],
                [(0.22, 1.0), (0.0, 0.86), (0.0, 0.64)],
                [(0.0, 0.4), (0.38, 0.2), (0.5, 0.0)],
            ],
        )),
        Glyph::Star => face(
            (0..10)
                .map(|i| {
                    let a = PI * (i as f32 / 5.0 - 0.5);
                    let k = if i % 2 == 0 { 0.5 } else { 0.27 };
                    f.at(0.5 + k * a.cos(), 0.5 + k * a.sin())
                })
                .collect(),
        ),
        Glyph::CutDiamond => {
            let k = slant * 0.6;
            face(vec![
                (l + k, t),
                (right - k, t),
                (right, t + k),
                (right, b - k),
                (right - k, b),
                (l + k, b),
                (l, b - k),
                (l, t + k),
            ])
        }
        Glyph::Shield => face(blob(
            &f,
            (0.5, 0.0),
            &[
                [(0.65, 0.1), (0.85, 0.12), (1.0, 0.12)],
                [(1.0, 0.55), (0.95, 0.8), (0.5, 1.0)],
                [(0.05, 0.8), (0.0, 0.55), (0.0, 0.12)],
                [(0.15, 0.12), (0.35, 0.1), (0.5, 0.0)],
            ],
        )),
        Glyph::ArrowLeft | Glyph::ArrowRight => {
            let head = (r.h * 0.6).min(r.w / 2.0);
            let (tip, neck, tail) = if kind == Glyph::ArrowLeft {
                (l, l + head, right)
            } else {
                (right, right - head, l)
            };
            let (top, low) = (t + r.h * 0.2, b - r.h * 0.2);
            face(vec![
                (tip, cy),
                (neck, t),
                (neck, top),
                (tail, top),
                (tail, low),
                (neck, low),
                (neck, b),
            ])
        }
        Glyph::Chevron => face(vec![
            (l, t),
            (right - slant, t),
            (right, cy),
            (right - slant, b),
            (l, b),
            (l + slant, cy),
        ]),
        Glyph::Label => face(vec![
            (l, t),
            (right - slant, t),
            (right, cy),
            (right - slant, b),
            (l, b),
        ]),
        Glyph::Bookmark => face(f.poly(&[(0., 0.), (1., 0.), (1., 1.), (0.5, 0.8), (0., 1.)])),
        Glyph::Cloud => face(blob(
            &f,
            (0.2, 0.92),
            &[
                [(0.0, 0.95), (-0.04, 0.58), (0.12, 0.5)],
                [(0.06, 0.2), (0.28, 0.1), (0.36, 0.22)],
                [(0.45, -0.06), (0.74, -0.04), (0.76, 0.24)],
                [(0.95, 0.18), (1.02, 0.44), (0.92, 0.56)],
                [(1.06, 0.74), (0.96, 0.98), (0.78, 0.9)],
                [(0.68, 1.04), (0.52, 1.02), (0.48, 0.92)],
                [(0.4, 1.04), (0.26, 1.02), (0.2, 0.92)],
            ],
        )),
        Glyph::Heart => face(blob(
            &f,
            (0.5, 0.22),
            &[
                [(0.58, -0.06), (1.0, -0.08), (1.0, 0.32)],
                [(1.0, 0.62), (0.7, 0.8), (0.5, 1.0)],
                [(0.3, 0.8), (0.0, 0.62), (0.0, 0.32)],
                [(0.0, -0.08), (0.42, -0.06), (0.5, 0.22)],
            ],
        )),
        Glyph::ManualInput => face(f.poly(&[(0., 0.25), (1., 0.), (1., 1.), (0., 1.)])),
        Glyph::Subprocess => {
            let k = 8.0f32.min(r.w / 6.0);
            Figure {
                lines: vec![
                    vec![(l + k, t), (l + k, b)],
                    vec![(right - k, t), (right - k, b)],
                ],
                ..face(round_rect(r, 0.0))
            }
        }
        Glyph::Trapezoid => face(vec![(l + slant, t), (right - slant, t), (right, b), (l, b)]),
        Glyph::TrapezoidDown => face(vec![(l, t), (right, t), (right - slant, b), (l + slant, b)]),
        Glyph::Database => {
            let k = r.h * 0.12;
            let mut body = arc((cx, t + k), r.w / 2.0, k, PI, TAU, 20);
            body.extend(arc((cx, b - k), r.w / 2.0, k, 0.0, PI, 20));
            Figure {
                lines: vec![arc((cx, t + k), r.w / 2.0, k, 0.0, PI, 20)],
                ..face(body)
            }
        }
        Glyph::Document => face(page(r)),
        Glyph::Documents => {
            let k = 4.0f32.min(r.h / 8.0);
            let sheet = |i: f32| {
                page(Rect {
                    x: l + k * i,
                    y: t + k * (2.0 - i),
                    w: r.w - k * 2.0,
                    h: r.h - k * 2.0,
                })
            };
            Figure {
                faces: vec![sheet(2.0), sheet(1.0), sheet(0.0)],
                stroke_faces: true,
                ..Figure::default()
            }
        }
        Glyph::Delay => {
            let k = (r.h / 2.0).min(r.w / 2.0);
            let mut points = vec![(l, b), (l, t)];
            points.extend(arc((right - k, cy), k, r.h / 2.0, -PI / 2.0, PI / 2.0, 20));
            face(points)
        }
        Glyph::OffPage => face(f.poly(&[(0., 0.), (1., 0.), (1., 0.7), (0.5, 1.), (0., 0.7)])),
        Glyph::Merge => face(f.poly(&[(0., 0.), (1., 0.), (0.5, 1.)])),
        Glyph::Extract => face(f.poly(&[(0.5, 0.), (1., 1.), (0., 1.)])),
        Glyph::Display => {
            let k = (r.h * 0.4).min(r.w / 3.0);
            let mut points = vec![(l, cy), (l + k, t)];
            points.extend(arc((right - k, cy), k, r.h / 2.0, -PI / 2.0, PI / 2.0, 20));
            points.push((l + k, b));
            face(points)
        }
        Glyph::InternalStorage => {
            let k = (r.h * 0.2).min(r.w / 6.0);
            Figure {
                lines: vec![
                    vec![(l + k, t), (l + k, b)],
                    vec![(l, t + k), (right, t + k)],
                ],
                ..face(round_rect(r, 0.0))
            }
        }
        Glyph::Junction | Glyph::OrGate => {
            let (rx, ry) = (r.w / 2.0, r.h / 2.0);
            // 字在正中间，十字和叉只画靠边的一小段，不压到字。
            let start = if kind == Glyph::Junction {
                PI / 4.0
            } else {
                0.0
            };
            let tick = |i: u8| {
                let a = start + PI / 2.0 * f32::from(i);
                let at = |k: f32| (cx + rx * k * a.cos(), cy + ry * k * a.sin());
                vec![at(0.82), at(1.0)]
            };
            Figure {
                lines: (0..4).map(tick).collect(),
                ..face(arc((cx, cy), rx, ry, 0.0, TAU, 48))
            }
        }
        Glyph::GatewayOne | Glyph::GatewayAll => {
            // 记号画在上面的尖角里，中间留给字。
            let (y, k) = (t + r.h * 0.2, (r.h * 0.055).min(r.w * 0.055));
            let mark = if kind == Glyph::GatewayOne {
                [
                    vec![(cx - k, y - k), (cx + k, y + k)],
                    vec![(cx - k, y + k), (cx + k, y - k)],
                ]
            } else {
                [
                    vec![(cx - k, y), (cx + k, y)],
                    vec![(cx, y - k), (cx, y + k)],
                ]
            };
            Figure {
                lines: mark.into(),
                ..face(f.poly(&[(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)]))
            }
        }
        Glyph::LoopLimit => {
            let k = slant.min(r.w / 4.0);
            face(vec![
                (l + k, t),
                (right - k, t),
                (right, t + k),
                (right, b),
                (l, b),
                (l, t + k),
            ])
        }
        Glyph::Comment => {
            let k = 8.0f32.min(r.w / 4.0);
            lines(vec![vec![(l + k, t), (l, t), (l, b), (l + k, b)]], 0.0)
        }
        Glyph::Flag => {
            let wave = |i: usize| (i as f32 / 20.0, 0.08 * (i as f32 / 20.0 * TAU).sin());
            let mut points: Vec<P> = (0..=20).map(wave).map(|(x, y)| f.at(x, 0.08 + y)).collect();
            points.extend((0..=20).rev().map(wave).map(|(x, y)| f.at(x, 0.92 + y)));
            face(points)
        }
    }
}

/// 底边是波浪的一页纸。
fn page(r: Rect) -> Vec<P> {
    let f = Frame(r);
    let mut points = vec![f.at(1.0, 0.0), f.at(1.0, 0.88)];
    points.extend((0..=20).map(|i| {
        let x = 1.0 - i as f32 / 20.0;
        f.at(x, 0.9 + 0.09 * (x * TAU).sin())
    }));
    points.push(f.at(0.0, 0.0));
    points
}

/// 主题的外形要按 [`Figure`] 画时给出几何；普通的直角、圆角矩形等返回 `None`，
/// 照 [`crate::outline`] 画。
pub fn figure(style: &TopicStyle, rect: Rect) -> Option<Figure> {
    let hatched = style.fill.is_some()
        && !matches!(style.fill_pattern, FillPattern::Solid | FillPattern::Sketch);
    let sketchy = style.border_sketch || style.fill_pattern == FillPattern::Sketch;
    let dashed = !matches!(style.border_pattern, LinePattern::Solid | LinePattern::None);
    let mut figure = match style.shape {
        Shape::Glyph(kind) => glyph(kind, rect),
        Shape::Custom(custom) => {
            let contour = custom.contour();
            let f = Frame(rect);
            let scaled = |rings: &[Vec<P>]| rings.iter().map(|r| f.poly(r)).collect();
            Figure {
                faces: scaled(&contour.faces),
                stroke_faces: true,
                lines: scaled(&contour.lines),
                hatch: Vec::new(),
            }
        }
        Shape::Underline => {
            return style.line_sketch.then(|| Figure {
                lines: sketch(&[(rect.x, rect.bottom()), (rect.right(), rect.bottom())], 7),
                ..Figure::default()
            });
        }
        _ if !(hatched || sketchy || dashed) => return None,
        shape => face(match crate::outline(shape, rect) {
            crate::Outline::RoundRect { radius } => round_rect(rect, radius),
            crate::Outline::Polygon(points) => points,
            crate::Outline::Ellipse => return Some(finish(glyph(Glyph::Circle, rect), style)),
            crate::Outline::Underline => return None,
        }),
    };
    if hatched || sketchy {
        figure = finish(figure, style);
    }
    Some(figure)
}

/// 加上填充纹理和手绘描边。
fn finish(mut figure: Figure, style: &TopicStyle) -> Figure {
    if style.fill.is_some()
        && let Some(front) = figure.faces.last()
    {
        figure.hatch = hatch(front, style.fill_pattern);
    }
    if style.border_sketch {
        figure.roughen();
    }
    figure
}

impl Figure {
    /// 边和线都换成手绘的抖动线。
    pub(crate) fn roughen(&mut self) {
        let mut strokes = Vec::new();
        if self.stroke_faces {
            for face in &self.faces {
                let mut closed = face.clone();
                closed.extend(face.first().copied());
                strokes.push(closed);
            }
        }
        strokes.append(&mut self.lines);
        self.stroke_faces = false;
        self.lines = strokes
            .iter()
            .enumerate()
            .flat_map(|(i, s)| sketch(s, i as u32))
            .collect();
    }
}

/// 填充纹理：平行线裁到轮廓里面。
fn hatch(face: &[P], pattern: FillPattern) -> Vec<Vec<P>> {
    let (gap, angles): (f32, &[f32]) = match pattern {
        FillPattern::Solid | FillPattern::Sketch => return Vec::new(),
        FillPattern::Hachure => (6.0, &[-PI / 4.0]),
        FillPattern::HachureLeft => (6.0, &[PI / 4.0]),
        FillPattern::HachureThin => (4.0, &[-PI / 4.0]),
        FillPattern::Crossing => (6.0, &[-PI / 4.0, PI / 4.0]),
        FillPattern::CrossingThin => (4.0, &[-PI / 4.0, PI / 4.0]),
    };
    let mut out = Vec::new();
    for angle in angles {
        let (sin, cos) = angle.sin_cos();
        // 转到纹理线水平的坐标系里逐行求交。
        let turned: Vec<P> = face
            .iter()
            .map(|&(x, y)| (x * cos + y * sin, y * cos - x * sin))
            .collect();
        let (low, high) = turned
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        // 盒子特别大时放宽间距，线数有上限。
        let gap = gap.max((high - low) / 400.0);
        let mut y = low + gap / 2.0;
        while y < high {
            let mut cuts: Vec<f32> = (0..turned.len())
                .filter_map(|i| {
                    let (a, b) = (turned[i], turned[(i + 1) % turned.len()]);
                    ((a.1 <= y) != (b.1 <= y)).then(|| a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1))
                })
                .collect();
            cuts.sort_by(f32::total_cmp);
            for pair in cuts.as_chunks::<2>().0 {
                let back = |x: f32| (x * cos - y * sin, x * sin + y * cos);
                out.push(vec![back(pair[0]), back(pair[1])]);
            }
            y += gap;
        }
    }
    out
}

/// 手绘线：沿着原来的线描两遍，每遍轻轻抖动。同样的输入总得到同样的结果，
/// 重画时线不会跳。
pub(crate) fn sketch(points: &[P], seed: u32) -> Vec<Vec<P>> {
    const STEP: f32 = 14.0;
    const SWING: f32 = 1.3;
    let total: f32 = points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum();
    if total < 1.0 {
        return vec![points.to_vec()];
    }
    // 线很长时加大步长，点数有上限。
    let step = STEP.max(total / 600.0);
    (0..2u32)
        .map(|pass| {
            let mut state = seed
                .wrapping_mul(0x9e37_79b9)
                .wrapping_add(pass.wrapping_mul(0x85eb_ca6b))
                | 1;
            let mut wobble = || {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state % 2001) as f32 / 1000.0 - 1.0
            };
            let mut out = vec![points[0]];
            let mut left = step;
            for w in points.windows(2) {
                let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
                let mut at = left;
                while at < len {
                    let t = at / len;
                    out.push((
                        w[0].0 + (w[1].0 - w[0].0) * t + wobble() * SWING,
                        w[0].1 + (w[1].1 - w[0].1) * t + wobble() * SWING,
                    ));
                    at += step;
                }
                left = at - len;
                // 拐角保留，不然矩形会被抹圆。
                out.push((w[1].0 + wobble() * 0.4, w[1].1 + wobble() * 0.4));
            }
            out
        })
        .collect()
}

/// 外框形状的几何；`rect`、`roundedRect` 和不认识的返回 `None`，按圆角矩形画。
/// `newboundary1` 到 `3` 没查到原版画成什么样，也按圆角矩形画。
pub(crate) fn boundary(shape: &str, r: Rect) -> Option<Figure> {
    let (l, t, right, b) = (r.x, r.y, r.right(), r.bottom());
    let k = 12.0f32.min(r.w / 4.0).min(r.h / 4.0);
    // 沿四条边走一圈，`bump(每段里的位置 0–1)` 是往外鼓多少。
    let around = |length: f32, bump: &dyn Fn(f32) -> f32| {
        let mut out = Vec::new();
        for (from, to, normal) in [
            ((l, t), (right, t), (0.0, -1.0)),
            ((right, t), (right, b), (1.0, 0.0)),
            ((right, b), (l, b), (0.0, 1.0)),
            ((l, b), (l, t), (-1.0, 0.0)),
        ] {
            let len = (to.0 - from.0).abs() + (to.1 - from.1).abs();
            let count = (len / length).round().clamp(1.0, 200.0) as usize;
            for i in 0..count * 8 {
                let s = i as f32 / (count * 8) as f32;
                let out_by = bump((i % 8) as f32 / 8.0);
                out.push((
                    from.0 + (to.0 - from.0) * s + normal.0 * out_by,
                    from.1 + (to.1 - from.1) * s + normal.1 * out_by,
                ));
            }
        }
        out
    };
    let octagon = vec![
        (l + k, t),
        (right - k, t),
        (right, t + k),
        (right, b - k),
        (right - k, b),
        (l + k, b),
        (l, b - k),
        (l, t + k),
    ];
    Some(match shape {
        "scallops" => face(around(18.0, &|s| 5.0 * (s * PI).sin())),
        "waves" => face(around(24.0, &|s| 3.0 * (s * TAU).sin())),
        "polygon" => face(octagon),
        "roundedPolygon" => {
            let n = octagon.len();
            let mid = |a: P, c: P, s: f32| (a.0 + (c.0 - a.0) * s, a.1 + (c.1 - a.1) * s);
            let near = |a: P, c: P| {
                let len = (c.0 - a.0).hypot(c.1 - a.1).max(0.001);
                mid(a, c, (5.0 / len).min(0.5))
            };
            face(
                (0..n)
                    .flat_map(|i| {
                        let (p, c, q) =
                            (octagon[(i + n - 1) % n], octagon[i], octagon[(i + 1) % n]);
                        let (a, z) = (near(c, p), near(c, q));
                        (0..=4).map(move |s| {
                            let s = s as f32 / 4.0;
                            mid(mid(a, c, s), mid(c, z, s), s)
                        })
                    })
                    .collect(),
            )
        }
        "tension" => {
            let bow = k * 0.5;
            let side = |a: P, c: P, normal: P| {
                (0..16).map(move |i| {
                    let s = i as f32 / 16.0;
                    let inward = bow * (s * PI).sin();
                    (
                        a.0 + (c.0 - a.0) * s - normal.0 * inward,
                        a.1 + (c.1 - a.1) * s - normal.1 * inward,
                    )
                })
            };
            face(
                side((l, t), (right, t), (0.0, -1.0))
                    .chain(side((right, t), (right, b), (1.0, 0.0)))
                    .chain(side((right, b), (l, b), (0.0, 1.0)))
                    .chain(side((l, b), (l, t), (-1.0, 0.0)))
                    .collect(),
            )
        }
        "cross" => {
            let o = 6.0;
            Figure {
                faces: vec![round_rect(r, 0.0)],
                stroke_faces: false,
                lines: vec![
                    vec![(l - o, t), (right + o, t)],
                    vec![(l - o, b), (right + o, b)],
                    vec![(l, t - o), (l, b + o)],
                    vec![(right, t - o), (right, b + o)],
                ],
                hatch: Vec::new(),
            }
        }
        "focus" => {
            let k = k * 1.5;
            let corner =
                |x: f32, y: f32, dx: f32, dy: f32| vec![(x + dx * k, y), (x, y), (x, y + dy * k)];
            Figure {
                faces: vec![round_rect(r, 0.0)],
                stroke_faces: false,
                lines: vec![
                    corner(l, t, 1.0, 1.0),
                    corner(right, t, -1.0, 1.0),
                    corner(right, b, -1.0, -1.0),
                    corner(l, b, 1.0, -1.0),
                ],
                hatch: Vec::new(),
            }
        }
        _ => return None,
    })
}

/// 把简单多边形切成三角形，返回顶点下标。窗口画凹形填充要用。
/// 自交的轮廓切不完时停下，已经切出来的照样返回。
pub fn triangulate(points: &[P]) -> Vec<[usize; 3]> {
    let cross = |a: P, b: P, c: P| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let area: f32 = (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    let turn = if area < 0.0 { -1.0 } else { 1.0 };
    let mut rest: Vec<usize> = (0..points.len()).collect();
    let mut out = Vec::with_capacity(points.len().saturating_sub(2));
    while rest.len() > 2 {
        let n = rest.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (rest[(i + n - 1) % n], rest[i], rest[(i + 1) % n]);
            let (pa, pb, pc) = (points[a], points[b], points[c]);
            let bend = cross(pa, pb, pc) * turn;
            if bend <= 0.0 {
                // 三点一线的顶点直接去掉，凹进去的不能切。
                return bend == 0.0;
            }
            !rest.iter().any(|&k| {
                let p = points[k];
                ![pa, pb, pc].contains(&p)
                    && cross(pa, pb, p) * turn >= 0.0
                    && cross(pb, pc, p) * turn >= 0.0
                    && cross(pc, pa, p) * turn >= 0.0
            })
        });
        let Some(i) = ear else { break };
        out.push([rest[(i + n - 1) % n], rest[i], rest[(i + 1) % n]]);
        rest.remove(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(points: &[P]) -> f32 {
        (0..points.len())
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                (a.0 * b.1 - b.0 * a.1) / 2.0
            })
            .sum::<f32>()
            .abs()
    }

    const BOX: Rect = Rect {
        x: 10.0,
        y: 20.0,
        w: 160.0,
        h: 48.0,
    };

    #[test]
    fn every_glyph_stays_in_its_box_and_fills_completely() {
        for &kind in Glyph::ALL {
            let shape = glyph(kind, BOX);
            assert!(!shape.faces.is_empty() || !shape.lines.is_empty());
            let points = shape.faces.iter().chain(&shape.lines).flatten();
            for &(x, y) in points {
                assert!(
                    x >= BOX.x - 1.0
                        && x <= BOX.right() + 1.0
                        && y >= BOX.y - 1.0
                        && y <= BOX.bottom() + 1.0,
                    "{kind:?} 画到盒子外面 {x} {y}"
                );
            }
            for face in &shape.faces {
                let cut: f32 = triangulate(face)
                    .iter()
                    .map(|t| area(&t.map(|i| face[i])))
                    .sum();
                assert!((cut - area(face)).abs() < 1.0, "{kind:?} 没有填满");
            }
        }
    }

    #[test]
    fn hatching_stays_inside_and_sketching_is_repeatable() {
        let star = &glyph(Glyph::Star, BOX).faces[0];
        let lines = hatch(star, FillPattern::Crossing);
        assert!(lines.len() > 10);
        assert!(
            lines
                .iter()
                .flatten()
                .all(|p| p.0 >= BOX.x - 0.1 && p.0 <= BOX.right() + 0.1)
        );
        let line = [(0.0, 0.0), (300.0, 0.0)];
        let rough = sketch(&line, 3);
        assert_eq!(rough, sketch(&line, 3));
        assert_eq!(rough.len(), 2);
        assert!(rough.iter().flatten().all(|p| p.1.abs() < 1.4));
        assert_eq!(rough[0][0], (0.0, 0.0), "起点不动，线不会和主题脱开");
    }

    #[test]
    fn boundary_shapes_hug_the_frame() {
        for shape in [
            "scallops",
            "waves",
            "polygon",
            "roundedPolygon",
            "tension",
            "cross",
            "focus",
        ] {
            let f = boundary(shape, BOX).unwrap();
            for p in f.faces.iter().chain(&f.lines).flatten() {
                assert!(p.0 > BOX.x - 7.0 && p.0 < BOX.right() + 7.0, "{shape}");
            }
        }
        assert!(boundary("roundedRect", BOX).is_none());
    }
}
