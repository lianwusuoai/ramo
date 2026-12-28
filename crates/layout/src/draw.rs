//! 画主题外形和分支线要用的几何。导出和窗口都从这里取，画出来才一致。

use crate::Rect;
use mm_style::{Glyph, Shape};

/// 主题的轮廓。
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    /// 圆角矩形，`radius` 为 0 就是直角。
    RoundRect {
        radius: f32,
    },
    Ellipse,
    /// 按顺序连起来的多边形顶点。
    Polygon(Vec<(f32, f32)>),
    /// 没有边框和填充，只在底边画一条线。
    Underline,
}

/// 主题外形的轮廓。[`Shape::Glyph`] 的样子由 [`crate::figure`] 给出。
pub fn outline(shape: Shape, rect: Rect) -> Outline {
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.center_y());
    match shape {
        Shape::Rect => Outline::RoundRect { radius: 0.0 },
        Shape::RoundedRect | Shape::Glyph(_) | Shape::Custom(_) | Shape::Other => {
            Outline::RoundRect {
                radius: (rect.h * 0.25).min(8.0),
            }
        }
        Shape::Pill => Outline::RoundRect {
            radius: rect.h / 2.0,
        },
        Shape::Underline => Outline::Underline,
        Shape::Ellipse => Outline::Ellipse,
        Shape::Diamond => Outline::Polygon(vec![(cx, t), (r, cy), (cx, b), (l, cy)]),
        Shape::Hexagon => {
            let inset = slant(rect);
            Outline::Polygon(vec![
                (l + inset, t),
                (r - inset, t),
                (r, cy),
                (r - inset, b),
                (l + inset, b),
                (l, cy),
            ])
        }
        Shape::Parallelogram => {
            let inset = slant(rect);
            Outline::Polygon(vec![(l + inset, t), (r, t), (r - inset, b), (l, b)])
        }
    }
}

/// 六边形、平行四边形的斜边在水平方向占多宽。
pub(crate) fn slant(rect: Rect) -> f32 {
    rect.h * 0.3
}

/// 为了让文字不压到斜边或弧线，各外形要在文字盒子外再加多大。
/// 返回放大后的宽高。比例是本软件自己定的，未经原版确认。
pub(crate) fn grow(shape: Shape, w: f32, h: f32) -> (f32, f32) {
    match shape {
        Shape::Ellipse => (w * 1.42, h * 1.42),
        Shape::Diamond => (w * 1.5, h * 3.0),
        Shape::Hexagon | Shape::Parallelogram => (w + h * 0.6, h),
        Shape::Pill => (w + h * 0.3, h),
        Shape::Glyph(glyph) => {
            // 圆的直径取文字盒子的对角线，长宽一样。
            if round(glyph) {
                let d = w.hypot(h);
                return (d, d);
            }
            let (kw, by_height, kh) = room(glyph);
            (w * kw + h * by_height, h * kh)
        }
        Shape::Custom(custom) => {
            let room = custom.contour().room.max(0.2);
            (w / room, h / room)
        }
        _ => (w, h),
    }
}

/// 长宽一样的圆。
fn round(glyph: Glyph) -> bool {
    matches!(
        glyph,
        Glyph::Circle | Glyph::DoubleCircle | Glyph::Junction | Glyph::OrGate
    )
}

/// 各形状要多大才装得下文字：宽放大几倍、再加几倍高、高放大几倍。
fn room(glyph: Glyph) -> (f32, f32, f32) {
    match glyph {
        Glyph::Waterdrop => (1.35, 0.0, 1.9),
        Glyph::Star => (2.0, 0.0, 2.8),
        Glyph::Heart => (1.6, 0.0, 2.0),
        Glyph::Cloud => (1.35, 0.0, 1.7),
        Glyph::Shield => (1.25, 0.0, 1.5),
        Glyph::ArrowLeft | Glyph::ArrowRight => (1.0, 1.6, 1.7),
        Glyph::Label | Glyph::Delay => (1.0, 0.5, 1.0),
        Glyph::Chevron | Glyph::CutDiamond | Glyph::Trapezoid | Glyph::TrapezoidDown => {
            (1.0, 0.6, 1.0)
        }
        Glyph::Bookmark | Glyph::Document | Glyph::Flag => (1.0, 0.0, 1.35),
        Glyph::Documents | Glyph::Database | Glyph::ManualInput | Glyph::OffPage => (1.0, 0.2, 1.5),
        Glyph::Merge | Glyph::Extract => (1.9, 0.0, 2.2),
        Glyph::GatewayOne | Glyph::GatewayAll => (1.5, 0.0, 3.0),
        Glyph::Display => (1.0, 0.8, 1.2),
        Glyph::InternalStorage | Glyph::LoopLimit => (1.0, 0.6, 1.4),
        Glyph::Subprocess
        | Glyph::BookQuote
        | Glyph::DoubleBookQuote
        | Glyph::DoubleQuote
        | Glyph::CurlyBracket => (1.0, 0.4, 1.0),
        _ => (1.0, 0.0, 1.0),
    }
}

/// [`grow`] 反过来：盒子要正好 `w` 宽时，文字盒子（含内边距）能有多宽。
/// 斜边占的宽度随高度变，折行之前还不知道高度，按单行估。
pub(crate) fn shrink(shape: Shape, w: f32, pad_x: f32) -> f32 {
    let line = pad_x * 2.0 + 20.0;
    match shape {
        Shape::Ellipse => w / 1.42,
        Shape::Diamond => w / 1.5,
        Shape::Hexagon | Shape::Parallelogram => w - line * 0.6,
        Shape::Pill => w - line * 0.3,
        Shape::Glyph(glyph) if round(glyph) => w / 1.42,
        Shape::Glyph(glyph) => {
            let (kw, by_height, _) = room(glyph);
            (w - line * by_height) / kw
        }
        Shape::Custom(custom) => w * custom.contour().room.max(0.2),
        _ => w,
    }
}

/// 路径的一段。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move((f32, f32)),
    Line((f32, f32)),
    /// 二次曲线：控制点、终点。
    Quad((f32, f32), (f32, f32)),
}

/// 一条分支线的形状。
#[derive(Clone, Debug, PartialEq)]
pub enum Connector {
    /// 三次贝塞尔曲线的四个控制点。
    Curve([(f32, f32); 4]),
    /// 折线。`rounded` 表示拐角要圆。
    Polyline {
        points: Vec<(f32, f32)>,
        rounded: bool,
    },
    /// 任意路径，括号图的括号用它。
    Path(Vec<Seg>),
}

impl Connector {
    /// 要圆角的折线换成带圆弧的路径，其余形状原样返回。线段太短时圆角跟着缩小。
    pub(crate) fn round_corners(self, radius: f32) -> Connector {
        let points = match self {
            Connector::Polyline {
                points,
                rounded: true,
            } if points.len() > 2 => points,
            other => return other,
        };
        let toward = |from: (f32, f32), to: (f32, f32)| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let len = dx.hypot(dy);
            let step = (radius.min(len / 2.0) / len.max(0.001)).min(0.5);
            (from.0 + dx * step, from.1 + dy * step)
        };
        let mut path = vec![Seg::Move(points[0])];
        for w in points.windows(3) {
            path.push(Seg::Line(toward(w[1], w[0])));
            path.push(Seg::Quad(w[1], toward(w[1], w[2])));
        }
        path.extend(points.last().map(|&p| Seg::Line(p)));
        Connector::Path(path)
    }

    /// 换成手绘的抖动线。
    pub(crate) fn sketched(self, seed: u32) -> Connector {
        let mut path = Vec::new();
        for (i, line) in self.flatten().iter().enumerate() {
            for stroke in crate::figure::sketch(line, seed.wrapping_add(i as u32 * 101)) {
                path.extend(stroke.first().map(|&p| Seg::Move(p)));
                path.extend(stroke.iter().skip(1).map(|&p| Seg::Line(p)));
            }
        }
        Connector::Path(path)
    }

    /// 去掉起点一侧落在 `rect` 里面的部分。整条线都在里面时原样返回。
    pub(crate) fn outside(self, rect: crate::Rect) -> Connector {
        let inside = |p: (f32, f32)| {
            p.0 > rect.x && p.0 < rect.right() && p.1 > rect.y && p.1 < rect.bottom()
        };
        // 在 [0, 1] 里二分找穿出边框的位置，`at` 给出参数对应的点。
        let exit = |at: &dyn Fn(f32) -> (f32, f32)| {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..20 {
                let mid = (lo + hi) / 2.0;
                if inside(at(mid)) { lo = mid } else { hi = mid }
            }
            hi
        };
        let mix =
            |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        match self {
            Connector::Curve(p) if inside(p[0]) && !inside(p[3]) => {
                // de Casteljau 分割，留下后半段。
                let split = |t: f32| {
                    let (a, b, c) = (mix(p[0], p[1], t), mix(p[1], p[2], t), mix(p[2], p[3], t));
                    let (d, e) = (mix(a, b, t), mix(b, c, t));
                    [mix(d, e, t), e, c, p[3]]
                };
                let t = exit(&|t| split(t)[0]);
                Connector::Curve(split(t))
            }
            Connector::Polyline {
                mut points,
                rounded,
            } if points.iter().any(|&p| !inside(p)) => {
                while points.len() > 1 && inside(points[1]) {
                    points.remove(0);
                }
                if points.len() > 1 && inside(points[0]) {
                    let (a, b) = (points[0], points[1]);
                    points[0] = mix(a, b, exit(&|t| mix(a, b, t)));
                }
                Connector::Polyline { points, rounded }
            }
            other => other,
        }
    }

    /// 把连线展平成若干段折线，曲线按固定段数取点。供画虚线这类只认折线的场合用。
    pub fn flatten(&self) -> Vec<Vec<(f32, f32)>> {
        const CUBIC_STEPS: usize = 24;
        const QUAD_STEPS: usize = 12;
        match self {
            Connector::Curve([a, b, c, d]) => {
                let points = (0..=CUBIC_STEPS)
                    .map(|i| {
                        let t = i as f32 / CUBIC_STEPS as f32;
                        let u = 1.0 - t;
                        let (w0, w1, w2, w3) =
                            (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        (
                            w0 * a.0 + w1 * b.0 + w2 * c.0 + w3 * d.0,
                            w0 * a.1 + w1 * b.1 + w2 * c.1 + w3 * d.1,
                        )
                    })
                    .collect();
                vec![points]
            }
            Connector::Polyline { points, .. } => vec![points.clone()],
            Connector::Path(segments) => {
                let mut paths: Vec<Vec<(f32, f32)>> = Vec::new();
                let mut current: Vec<(f32, f32)> = Vec::new();
                for segment in segments {
                    match *segment {
                        Seg::Move(p) => {
                            if current.len() > 1 {
                                paths.push(std::mem::take(&mut current));
                            }
                            current = vec![p];
                        }
                        Seg::Line(p) => current.push(p),
                        Seg::Quad(control, p) => {
                            let start = current.last().copied().unwrap_or(control);
                            for i in 1..=QUAD_STEPS {
                                let t = i as f32 / QUAD_STEPS as f32;
                                let u = 1.0 - t;
                                current.push((
                                    u * u * start.0 + 2.0 * u * t * control.0 + t * t * p.0,
                                    u * u * start.1 + 2.0 * u * t * control.1 + t * t * p.1,
                                ));
                            }
                        }
                    }
                }
                if current.len() > 1 {
                    paths.push(current);
                }
                paths
            }
        }
    }
}
