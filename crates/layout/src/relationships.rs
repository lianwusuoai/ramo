//! 联系的曲线、箭头和标题只排一次。显式控制点优先，自动绕行是本地算法。
use crate::rel_lines::{self, Piece};
use crate::{Color, LinePattern, Placed, Rect, TextMeasurer};
use mm_model::{Document, TopicKey};
use std::collections::HashMap;
pub(crate) type Point = (f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    pub id: String,
    pub points: [Point; 4],
    pub centers: [Point; 2],
    pub stroke: Color,
    pub width: f32,
    pub pattern: LinePattern,
    /// 折线形状的各个拐点；曲线和直线按 `points` 画，这里为 `None`。
    pub bends: Option<Vec<Point>>,
    /// 端头，拆成若干凸多边形。
    pub arrows: Vec<Vec<Point>>,
    pub title: Option<(String, Rect)>,
    /// 标题字号与颜色（联系样式 fo:font-size、fo:color；默认 13 与 #3c4043）。
    pub title_size: f32,
    pub title_color: Color,
    pub bounds: Rect,
    /// 两端的主题；接在外框上的一端为 `None`。
    pub ends: [Option<TopicKey>; 2],
    /// 起点、终点旁边写的字，字号和颜色跟标题一样。
    pub end_texts: Vec<(String, Rect)>,
    /// 写在线上的笔记，和提示有笔记的小圆点的圆心。
    pub note: Option<(String, Point)>,
    /// 有跳线时按这些小段画；没有时为空，按 `bends` 或 `points` 画。
    pub pieces: Vec<Piece>,
}

/// 有笔记的小圆点的半径。
pub const NOTE_DOT: f32 = 5.;

fn center(r: Rect) -> Point {
    (r.x + r.w / 2., r.center_y())
}
pub(crate) fn offset(p: Point, d: Point, k: f32) -> Point {
    (p.0 + d.0 * k, p.1 + d.1 * k)
}
fn diff(p: Point, q: Point) -> Point {
    (p.0 - q.0, p.1 - q.1)
}
pub(crate) fn distance(p: Point, q: Point) -> f32 {
    (p.0 - q.0).hypot(p.1 - q.1)
}
fn edge(r: Rect, d: Point) -> Point {
    let k = (d.0.abs() / r.w.max(1.))
        .max(d.1.abs() / r.h.max(1.))
        .max(1e-6);
    offset(center(r), d, 0.5 / k)
}

pub fn cubic_point([a, b, c, d]: [Point; 4], t: f32) -> Point {
    let u = 1. - t;
    let axis = |p: f32, q: f32, r: f32, s: f32| {
        u * u * u * p + 3. * t * u * u * q + 3. * t * t * u * r + t * t * t * s
    };
    (axis(a.0, b.0, c.0, d.0), axis(a.1, b.1, c.1, d.1))
}

pub(crate) fn arrow(tip: Point, ctrl: Point, width: f32) -> [Point; 3] {
    let d = diff(ctrl, tip);
    let scale = (width * 2. + 6.) / distance(ctrl, tip).max(0.01);
    let base = offset(tip, d, scale);
    let perp = (-d.1, d.0);
    [
        tip,
        offset(base, perp, scale * 0.43),
        offset(base, perp, -scale * 0.43),
    ]
}

/// 关系线的端头（docs/format/03 §3.2）。`ctrl` 是线朝来的方向。
/// 比例是本软件的取值；没有单独画法的类别按实心三角画，未经原版确认。
fn head(class: Option<&str>, tip: Point, ctrl: Point, width: f32) -> Vec<Vec<Point>> {
    let name = class.and_then(|c| c.rsplit('.').next()).unwrap_or("none");
    let [tip, left, right] = arrow(tip, ctrl, width);
    let base = offset(left, diff(right, left), 0.5);
    let along = diff(base, tip);
    let half = diff(left, base);
    match name {
        "none" => vec![],
        "spearhead" => {
            let notch = offset(tip, along, 0.7);
            vec![vec![tip, left, notch], vec![tip, notch, right]]
        }
        "dot" => {
            let r = distance(left, right) / 2.;
            let c = offset(tip, along, r / distance(base, tip).max(0.01));
            let round = (0..16).map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 16.;
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            });
            vec![round.collect()]
        }
        "square" => vec![vec![
            offset(tip, half, 1.),
            left,
            right,
            offset(tip, half, -1.),
        ]],
        "diamond" => {
            let middle = offset(tip, along, 0.5);
            vec![vec![
                tip,
                offset(middle, half, 0.8),
                base,
                offset(middle, half, -0.8),
            ]]
        }
        // 贴着目标的一小横。
        "attached" => {
            let bar = offset((0., 0.), along, 0.18);
            let (a, b) = (offset(tip, half, 1.), offset(tip, half, -1.));
            vec![vec![a, b, offset(b, bar, 1.), offset(a, bar, 1.)]]
        }
        "antiTriangle" => vec![vec![offset(tip, half, 1.), base, offset(tip, half, -1.)]],
        "doublearrow" => vec![
            vec![tip, left, right],
            [tip, left, right].map(|p| offset(p, along, 1.)).to_vec(),
        ],
        _ => vec![vec![tip, left, right]],
    }
}

pub(crate) fn around(p: Point, w: f32, h: f32) -> Rect {
    Rect {
        x: p.0 - w / 2.,
        y: p.1 - h / 2.,
        w,
        h,
    }
}

// 只计真正相交的线段。共享端点、相切或共线不重复计分。
fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    fn side(a: Point, b: Point, p: Point) -> f32 {
        let (x, y) = diff(b, a);
        let (u, v) = diff(p, a);
        x * v - y * u
    }
    side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0.
}

// 先避开文字，再减少与已排联系的交叉，最后考虑长度。
fn route(
    a: Rect,
    b: Rect,
    obstacles: &[Rect],
    title_width: f32,
    related: bool,
    placed: &[Relationship],
) -> [Point; 4] {
    let delta = diff(center(b), center(a));
    let p = edge(a, delta);
    let q = edge(b, (-delta.0, -delta.1));
    let mut best = [
        p,
        offset(p, diff(q, p), 1. / 3.),
        offset(q, diff(p, q), 1. / 3.),
        q,
    ];
    let span = distance(center(a), center(b));
    let margin = span + title_width + 155.;
    let area = a.union(&b);
    let search = around(center(area), area.w + margin * 2., area.h + margin * 2.);
    let local: Vec<_> = obstacles
        .iter()
        .copied()
        .filter(|r| r.intersects(&search))
        .collect();
    let obstacles = local.as_slice();
    let segments: Vec<_> = placed
        .iter()
        .filter(|r| r.bounds.intersects(&search))
        .flat_map(|r| {
            // 额外错开半个采样步，避免两条曲线恰好在采样顶点相交时漏判。
            (0..29).map(move |i| {
                (
                    cubic_point(r.points, i as f32 / 30.),
                    cubic_point(r.points, (i + 2) as f32 / 30.),
                )
            })
        })
        .collect();
    let cost = |points: [Point; 4]| {
        let mut result = 0.;
        let mut prev = points[0];
        let mut prior_middle = prev;
        let mut crossed = false;
        for i in 1..=32 {
            let pt = cubic_point(points, i as f32 / 32.);
            result += distance(prev, pt);
            let seg = around(prev, 1., 1.).union(&around(pt, 1., 1.));
            if obstacles
                .iter()
                .any(|r| seg.intersects(r) && *r != a && *r != b)
            {
                result += 10000.;
            }
            if i < 32
                && [a, b]
                    .iter()
                    .any(|r| pt.0 > r.x && pt.0 < r.right() && pt.1 > r.y && pt.1 < r.bottom())
            {
                result += 10000.;
            }
            if i == 16
                && title_width > 0.
                && obstacles
                    .iter()
                    .any(|r| r.intersects(&around(pt, title_width + 12., 26.)))
            {
                result += 20000.;
            }
            if !segments.is_empty() {
                let middle = offset(prev, diff(pt, prev), 0.5);
                let hit = segments
                    .iter()
                    .any(|&(c, d)| crosses(prev, pt, c, d) || crosses(prior_middle, middle, c, d));
                // 同一个交点可能命中两个相邻区间，只计一次。
                if hit && !crossed {
                    result += span.clamp(100., 600.) * 1.5;
                }
                crossed = hit;
                prior_middle = middle;
            }
            prev = pt;
        }
        result
    };
    let mut score = cost(best) + if related { 2000. } else { 0. };
    let dirs = [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)];

    if span < 0.01 {
        return best;
    }
    let lengths = [
        (span * 0.4).clamp(38., 130.),
        span * 0.8 + 60.,
        span + title_width + 105.,
    ];
    // 先找两端对称的弧线。狭窄通道才尝试两个不同的控制柄长度。
    for asymmetric in [false, true] {
        if asymmetric && score < 10000. {
            break;
        }
        for dir in dirs {
            for other in dirs {
                // 交错障碍需要从相反方向进出。仅在普通候选仍有明显碰撞时
                // 额外尝试 S 形路径，避免无障碍时替换更自然的短弧。
                if score < 10000. && dir.0 * other.0 + dir.1 * other.1 < 0. {
                    continue;
                }
                for length in lengths {
                    for last in lengths {
                        if (length != last) != asymmetric {
                            continue;
                        }
                        let start = edge(a, dir);
                        let end = edge(b, other);
                        let candidate = [
                            start,
                            offset(start, dir, length),
                            offset(end, other, last),
                            end,
                        ];
                        // 父子间已有一条分支线，联系从同一外侧进出。
                        let c = cost(candidate) + if related && dir != other { 1500. } else { 0. };
                        if c < score {
                            best = candidate;
                            score = c;
                        }
                    }
                }
            }
        }
    }
    best
}

pub(crate) fn layout(
    doc: &Document,
    sheet: usize,
    nodes: &[Placed],
    boundaries: &[crate::Boundary],
    measure: &dyn TextMeasurer,
) -> Vec<Relationship> {
    let extra = &doc.sheets()[sheet].extra;
    let Some(elements) = mm_style::Elements::new(doc, sheet) else {
        return vec![];
    };
    let Some(rels) = extra
        .get("relationships")
        .and_then(|v| v.as_array())
        .filter(|v| !v.is_empty())
    else {
        return vec![];
    };
    let rects: HashMap<_, _> = nodes.iter().map(|n| (n.topic, n.rect)).collect();
    let mut obstacles: Vec<_> = nodes.iter().map(Placed::occupied).collect();
    let mut result = Vec::new();
    for rel in rels {
        let key = |name: &str| doc.find(rel.get(name)?.as_str()?);
        // 关系线的一端可以是外框。
        let rect = |name: &str| match key(name) {
            Some(topic) => rects.get(&topic).copied(),
            None => {
                let id = rel.get(name)?.as_str().filter(|id| !id.is_empty())?;
                boundaries.iter().find(|b| b.id == id).map(|b| b.body)
            }
        };
        let parent = |name: &str| doc.topic(key(name)?)?.parent();
        let child_of = |a: &str, b: &str| parent(a).is_some_and(|p| Some(p) == key(b));
        let related = child_of("end1Id", "end2Id") || child_of("end2Id", "end1Id");
        let (Some(a), Some(b)) = (rect("end1Id"), rect("end2Id")) else {
            continue;
        };
        let centers = [center(a), center(b)];
        let name = rel
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                rel.get("attributedTitle")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.get("text")?.as_str())
                    .collect()
            });
        let show = !name.is_empty()
            && extra.get("showRelationshipTitle").and_then(|v| v.as_bool()) != Some(false);
        let look = elements.style("relationship", rel);
        let title_size = look.font_size.unwrap_or(13.);
        let title_color = look.text_color.unwrap_or(Color::rgb(60, 64, 67));
        let title_h = title_size + 9.;
        let tw = if show {
            measure.measure(&name, title_size).w + 14.
        } else {
            0.
        };
        // 画布 relationshipAutoColor 为 follow-target-topic 时，没写线色的联系取
        // 终点主题的分支线色（字段见 docs/format/02，跟随的具体规则未经原版确认）。
        let follow = (extra.get("relationshipAutoColor").and_then(|v| v.as_str())
            == Some("follow-target-topic"))
        .then(|| key("end2Id"))
        .flatten()
        .and_then(|k| nodes.iter().find(|n| n.topic == k))
        .map(|n| n.style.line_color);
        let stroke = crate::ElementStyle::of(rel)
            .line_color
            .or(follow)
            .or(look.line_color)
            .unwrap_or(Color::rgb(0, 137, 123));
        let width = look.line_width.filter(|w| *w > 0.).unwrap_or(2.);
        let delta = diff(centers[1], centers[0]);
        let ctrl = |idx: usize| {
            let cp = rel
                .get("controlPoints")?
                .get(if idx == 0 { "0" } else { "1" })?;
            let pair = if let (Some(x), Some(y)) = (
                cp.get("x").and_then(|v| v.as_f64()),
                cp.get("y").and_then(|v| v.as_f64()),
            ) {
                (x as f32, y as f32)
            } else {
                let angle = delta.1.atan2(delta.0) + cp.get("angle")?.as_f64()? as f32;
                let amount = cp.get("amount")?.as_f64()? as f32 * delta.0.hypot(delta.1);
                (amount * angle.cos(), amount * angle.sin())
            };
            (pair.0.is_finite() && pair.1.is_finite()).then(|| offset(centers[idx], pair, 1.))
        };
        let points = match (ctrl(0), ctrl(1)) {
            (None, None) => route(a, b, &obstacles, tw, related, &result),
            (c1, c2) => {
                let first = c1.unwrap_or_else(|| offset(centers[0], delta, 1. / 3.));
                let last = c2.unwrap_or_else(|| offset(centers[1], delta, -1. / 3.));
                let explicit = [
                    edge(a, diff(first, centers[0])),
                    first,
                    last,
                    edge(b, diff(last, centers[1])),
                ];
                // 原版升级文档常带极坐标的默认弧度。量字不同可能让原曲线穿过节点。
                // 手动拖出的 x/y 控制柄保留精确位置。
                let manual = ["0", "1"]
                    .iter()
                    .any(|i| rel["controlPoints"][i].get("x").is_some());
                if !manual
                    && (1..64).any(|i| {
                        let (x, y) = cubic_point(explicit, i as f32 / 64.);
                        obstacles
                            .iter()
                            .any(|r| x > r.x && x < r.right() && y > r.y && y < r.bottom())
                    })
                {
                    route(a, b, &obstacles, tw, related, &result)
                } else {
                    explicit
                }
            }
        };
        // 直线形联系（shape-class 末段 straight）：两个控制点落在端点连线的三分点上，
        // 曲线退化为直线。没拖过控制点时端点取两个中心连线上的，不用绕行曲线的，
        // 否则会接到主题背面、从主题上穿过去。
        let points = if look.shape_name() == Some("straight") {
            let dragged = ["0", "1"]
                .iter()
                .any(|i| rel["controlPoints"][i].get("x").is_some());
            let [p, q] = if dragged {
                [points[0], points[3]]
            } else {
                [edge(a, delta), edge(b, (-delta.0, -delta.1))]
            };
            let d = diff(q, p);
            [p, offset(p, d, 1. / 3.), offset(p, d, 2. / 3.), q]
        } else {
            points
        };
        let [p, u, v, q] = points;
        // 折线：angled 直接连起控制点，zigzag 只走横竖两个方向（未经原版确认）。
        let kind = look.shape_name().unwrap_or("curved");
        let bends = if kind.ends_with("zigzag") {
            let sideways = (u.0 - p.0).abs() >= (u.1 - p.1).abs();
            Some(if sideways {
                let x = (u.0 + v.0) / 2.;
                vec![p, (x, p.1), (x, q.1), q]
            } else {
                let y = (u.1 + v.1) / 2.;
                vec![p, (p.0, y), (q.0, y), q]
            })
        } else {
            kind.ends_with("angled").then(|| vec![p, u, v, q])
        };
        let (from, to) = bends.as_ref().map_or((u, v), |b| (b[1], b[2]));
        let mut arrows = head(look.arrow_begin.as_deref(), p, from, width);
        arrows.extend(head(look.arrow_end.as_deref(), q, to, width));
        let mut bounds = around(p, 24., 24.);
        for i in 1..=32 {
            bounds = bounds.union(&around(cubic_point(points, i as f32 / 32.), 24., 24.));
        }
        for &vertex in arrows.iter().flatten().chain(bends.iter().flatten()) {
            bounds = bounds.union(&around(vertex, width, width));
        }
        let title = show.then(|| {
            let mut rect = around(cubic_point(points, 0.5), tw, title_h);
            for t in [0.5, 0.4, 0.6, 0.3, 0.7] {
                let trial = around(cubic_point(points, t), tw, title_h);
                if !obstacles.iter().any(|r| trial.intersects(r)) {
                    rect = trial;
                    break;
                }
            }
            for _ in 0..=obstacles.len() {
                let Some(hit) = obstacles.iter().find(|r| rect.intersects(r)) else {
                    break;
                };
                rect.y = hit.y - rect.h - 4.;
            }
            obstacles.push(rect);
            bounds = bounds.union(&rect);
            (name, rect)
        });
        // 手绘线：按展平后的路线抖动，只描一遍。
        let bends = if look.sketch {
            let line = bends.unwrap_or_else(|| {
                (0..=24)
                    .map(|i| cubic_point(points, i as f32 / 24.0))
                    .collect()
            });
            crate::figure::sketch(&line, result.len() as u32)
                .into_iter()
                .next()
        } else {
            bends
        };
        result.push(Relationship {
            id: rel
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .into(),
            points,
            centers,
            stroke,
            width,
            pattern: look.line_pattern.unwrap_or(LinePattern::Dash),
            bends,
            arrows,
            title,
            title_size,
            title_color,
            bounds,
            ends: [key("end1Id"), key("end2Id")],
            end_texts: Vec::new(),
            note: None,
            pieces: Vec::new(),
        });
        if let Some(note) = crate::rel_note(rel)
            && let Some(line) = result.last_mut()
        {
            // 有标题时放在标题右边，没有就放在线的正中。
            let at = match (&line.title, line.bends.as_deref()) {
                (Some((_, r)), _) => (r.x + r.w + NOTE_DOT + 2., r.center_y()),
                (None, Some([_, a, b, _])) => ((a.0 + b.0) / 2., (a.1 + b.1) / 2.),
                _ => cubic_point(line.points, 0.5),
            };
            line.bounds = line.bounds.union(&around(at, NOTE_DOT * 2., NOTE_DOT * 2.));
            line.note = Some((note.to_owned(), at));
        }
        let texts = crate::end_texts(rel);
        if texts != ["", ""]
            && let Some(line) = result.last_mut()
        {
            line.end_texts =
                rel_lines::place_end_texts(texts, &line.route(), [a, b], title_size, measure);
            for (_, rect) in &line.end_texts {
                obstacles.push(*rect);
                line.bounds = line.bounds.union(rect);
            }
        }
    }
    if let Some(style) = crate::jump_of(extra) {
        rel_lines::jumps(&mut result, style);
    }
    result
}

#[cfg(test)]
mod route_tests {
    use super::*;
    #[test]
    fn route_detours_around_an_existing_line_at_the_exact_midpoint() {
        let a = around((-105., 0.), 10., 10.);
        let b = around((105., 0.), 10., 10.);
        let vertical = Relationship {
            id: "v".into(),
            points: [(0., -30.), (0., -10.), (0., 10.), (0., 30.)],
            centers: [(0., -30.), (0., 30.)],
            stroke: Color::rgb(0, 0, 0),
            width: 1.,
            pattern: LinePattern::Solid,
            bends: None,
            arrows: vec![],
            title: None,
            title_size: 13.,
            title_color: Color::rgb(60, 64, 67),
            bounds: around((0., 0.), 1., 60.),
            ends: [None, None],
            end_texts: vec![],
            note: None,
            pieces: vec![],
        };
        let points = route(a, b, &[], 0., false, &[vertical]);
        let mut prev = points[0];
        for i in 1..=99 {
            let next = cubic_point(points, i as f32 / 99.);
            assert!(!crosses(prev, next, (0., -30.), (0., 30.)), "{points:?}");
            prev = next;
        }
    }

    #[test]
    fn opposite_exits_can_thread_staggered_obstacles() {
        let a = around((-150., 0.), 20., 20.);
        let b = around((150., 0.), 20., 20.);
        let blocks = [
            around((-90., 140.), 42., 320.),
            around((90., -140.), 42., 320.),
        ];
        let line = route(a, b, &blocks, 0., false, &[]);
        for i in 1..100 {
            let p = cubic_point(line, i as f32 / 100.);
            assert!(
                !blocks.iter().any(|r| r.intersects(&around(p, 1., 1.))),
                "{line:?}"
            );
        }
    }

    #[test]
    fn exits_can_take_unequal_turns_in_a_narrow_gap() {
        let a = around((0., 0.), 20., 20.);
        let b = around((300., 0.), 20., 20.);
        let blocks = [
            around((35., 120.), 50., 140.),
            around((265., 60.), 50., 100.),
            around((150., -40.), 50., 220.),
            around((245., -140.), 50., 220.),
        ];
        let line = route(a, b, &blocks, 0., false, &[]);
        for i in 1..100 {
            let p = cubic_point(line, i as f32 / 100.);
            assert!(
                !blocks.iter().any(|r| r.intersects(&around(p, 1., 1.))),
                "{line:?}"
            );
        }
    }
    #[test]
    fn crossing_excludes_shared_endpoints_and_collinear_edges() {
        let a = (0., 0.);
        let b = (10., 10.);
        assert!(crosses(a, b, (0., 10.), (10., 0.)));
        assert!(!crosses(a, b, b, (10., 0.)));
        assert!(!crosses(a, b, (2., 2.), (12., 12.)));
    }
}
