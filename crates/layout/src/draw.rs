//! 画主题外形和分支线要用的几何。导出和窗口都从这里取，画出来才一致。

use crate::Rect;
use mm_style::Shape;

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

/// 主题外形的轮廓。还不会画的形状按圆角矩形画。
pub fn outline(shape: Shape, rect: Rect) -> Outline {
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.center_y());
    match shape {
        Shape::Rect => Outline::RoundRect { radius: 0.0 },
        Shape::RoundedRect | Shape::Other => Outline::RoundRect {
            radius: (rect.h * 0.25).min(8.0),
        },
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
        _ => (w, h),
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
