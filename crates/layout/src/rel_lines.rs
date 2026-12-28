//! 联系线的附加画法：两端各写几个字，交叉处画跳线。存法见 `mm_style::rel`。

use crate::relationships::{Point, Relationship, around, cubic_point, distance, offset};
use crate::{Jump, LinePattern, Rect, TextMeasurer};

/// 联系线实际画出来的一段。
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub points: Vec<Point>,
    /// 跨过别的线的那段弧：不管线型，都画成实线才看得出形状。
    pub jump: bool,
}

impl Relationship {
    /// 整条线展平后的折线。
    pub fn route(&self) -> Vec<Point> {
        match &self.bends {
            Some(bends) => bends.clone(),
            None => (0..=48)
                .map(|i| cubic_point(self.points, i as f32 / 48.0))
                .collect(),
        }
    }

    /// 线上的所有文字：标题和两端的字。
    pub fn texts(&self) -> impl Iterator<Item = &(String, Rect)> {
        self.title.iter().chain(&self.end_texts)
    }
}

/// 沿折线走过 `at` 的位置。
fn along(line: &[Point], at: f32) -> Point {
    let mut left = at;
    for pair in line.windows(2) {
        let step = distance(pair[0], pair[1]);
        if left <= step {
            let d = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            return offset(pair[0], d, left / step.max(0.001));
        }
        left -= step;
    }
    line.last().copied().unwrap_or_default()
}

fn length(line: &[Point]) -> f32 {
    line.windows(2).map(|p| distance(p[0], p[1])).sum()
}

/// 两端的字骑在线上，尽量靠近端点，又不压住端点的主题和箭头。
pub(crate) fn place_end_texts(
    texts: [&str; 2],
    route: &[Point],
    ends: [Rect; 2],
    size: f32,
    measure: &dyn TextMeasurer,
) -> Vec<(String, Rect)> {
    let total = length(route);
    let mut out = Vec::new();
    for (i, text) in texts.into_iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let (w, h) = (measure.measure(text, size).w + 10.0, size + 6.0);
        let tip = if i == 0 { 0.0 } else { total };
        let end = along(route, tip);
        // 第一处不碰主题又让出箭头的位置；线太短就停在四分之一处。
        let spot = (0..=40).map(|n| n as f32 * total * 0.45 / 40.0).find(|d| {
            let at = along(route, (tip - d).abs());
            let arrow = around(end, 20.0, 20.0);
            let near = around(at, w + 6.0, h + 6.0);
            !around(at, w, h).intersects(&arrow) && !near.intersects(&ends[i])
        });
        let at = along(route, (tip - spot.unwrap_or(total * 0.25)).abs());
        out.push((text.to_string(), around(at, w, h)));
    }
    out
}

/// 两条线段的交点在第一条上的比例。
fn hit(a: Point, b: Point, c: Point, d: Point) -> Option<f32> {
    let (r, s) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
    let cross = r.0 * s.1 - r.1 * s.0;
    if cross.abs() < 1e-6 {
        return None;
    }
    let q = (c.0 - a.0, c.1 - a.1);
    let t = (q.0 * s.1 - q.1 * s.0) / cross;
    let u = (q.0 * r.1 - q.1 * r.0) / cross;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// 找交叉最多比对这么多次，约十几毫秒。上千条互相缠绕的联系到这里就停，
/// 后面的线照常画，只是不加跳线。
const WORK_LIMIT: usize = 4_000_000;

/// 一段折线的外框：左、上、右、下。
type Extent = [f32; 4];

fn extent(points: &[Point]) -> Extent {
    let empty = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    points.iter().fold(empty, |e, p| {
        [e[0].min(p.0), e[1].min(p.1), e[2].max(p.0), e[3].max(p.1)]
    })
}

fn apart(a: &Extent, b: &Extent) -> bool {
    a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1]
}

struct Track {
    line: Vec<Point>,
    whole: Extent,
    steps: Vec<Extent>,
}

/// 给画出来的这些联系算跳线：后面的遇到前面的就跳过去。
/// 结果和 `lines` 一一对应，不用跳的为空。不画线的联系不算。
pub fn jump_pieces(lines: &[&Relationship], style: Jump) -> Vec<Vec<Piece>> {
    let tracks: Vec<Track> = lines
        .iter()
        .map(|r| {
            let line = match r.pattern {
                LinePattern::None => Vec::new(),
                _ => r.route(),
            };
            Track {
                whole: extent(&line),
                steps: line.windows(2).map(extent).collect(),
                line,
            }
        })
        .collect();
    let mut out = vec![Vec::new(); lines.len()];
    let mut work = 0;
    for (i, own) in tracks.iter().enumerate() {
        let mut cuts: Vec<f32> = Vec::new();
        for other in &tracks[..i] {
            work += 1;
            if apart(&own.whole, &other.whole) {
                continue;
            }
            let mut walked = 0.0;
            for (a, near) in own.line.windows(2).zip(&own.steps) {
                let step = distance(a[0], a[1]);
                work += 1;
                if !apart(near, &other.whole) {
                    work += other.steps.len();
                    for (b, far) in other.line.windows(2).zip(&other.steps) {
                        if !apart(near, far)
                            && let Some(t) = hit(a[0], a[1], b[0], b[1])
                        {
                            cuts.push(walked + t * step);
                        }
                    }
                }
                walked += step;
            }
            // 没比完的这条也不加，免得只跳过一部分。
            if work > WORK_LIMIT {
                return out;
            }
        }
        let radius = 5.0 + lines[i].width;
        let total = length(&own.line);
        // 贴着端点的交叉让给箭头。
        cuts.retain(|c| *c > radius * 2.0 && *c < total - radius * 2.0);
        if cuts.is_empty() {
            continue;
        }
        cuts.sort_by(f32::total_cmp);
        let mut spans: Vec<(f32, f32)> = Vec::new();
        for c in cuts {
            match spans.last_mut() {
                // 挨着的几处一起跨。
                Some(last) if c - radius <= last.1 => last.1 = c + radius,
                _ => spans.push((c - radius, c + radius)),
            }
        }
        out[i] = pieces(&own.line, &spans, radius, style);
    }
    out
}

/// 整张画布的跳线，导出用这一份。
pub(crate) fn jumps(list: &mut [Relationship], style: Jump) {
    let lines: Vec<&Relationship> = list.iter().collect();
    let cuts = jump_pieces(&lines, style);
    for (line, cut) in list.iter_mut().zip(cuts) {
        for p in cut.iter().flat_map(|p| &p.points) {
            line.bounds = line.bounds.union(&around(*p, 4.0, 4.0));
        }
        line.pieces = cut;
    }
}

/// 折线上 `a` 到 `b` 之间的一段。
fn part(line: &[Point], a: f32, b: f32) -> Piece {
    let mut points = vec![along(line, a)];
    let mut walked = 0.0;
    for pair in line.windows(2) {
        walked += distance(pair[0], pair[1]);
        if walked > a && walked < b {
            points.push(pair[1]);
        }
    }
    points.push(along(line, b));
    Piece {
        points,
        jump: false,
    }
}

fn pieces(line: &[Point], spans: &[(f32, f32)], radius: f32, style: Jump) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut from = 0.0;
    for &(a, b) in spans {
        out.push(part(line, from, a));
        if style == Jump::Arc {
            let (p, q) = (along(line, a), along(line, b));
            let d = (q.0 - p.0, q.1 - p.1);
            let len = distance(p, q).max(0.001);
            // 一律往上拱；竖线往右拱。
            let mut up = (d.1 / len, -d.0 / len);
            if up.1 > 0.001 || (up.1.abs() <= 0.001 && up.0 < 0.0) {
                up = (-up.0, -up.1);
            }
            let arc = (0..=10).map(|i| {
                let angle = std::f32::consts::PI * i as f32 / 10.0;
                let base = offset(p, d, (1.0 - angle.cos()) / 2.0);
                offset(base, up, radius * angle.sin())
            });
            out.push(Piece {
                points: arc.collect(),
                jump: true,
            });
        }
        from = b;
    }
    out.push(part(line, from, length(line)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    fn straight(a: Point, b: Point) -> Relationship {
        let third = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        Relationship {
            id: String::new(),
            points: [a, third(1.0 / 3.0), third(2.0 / 3.0), b],
            centers: [a, b],
            stroke: Color::BLACK,
            width: 2.0,
            pattern: LinePattern::Dash,
            bends: None,
            arrows: vec![],
            title: None,
            title_size: 13.0,
            title_color: Color::BLACK,
            bounds: around(third(0.5), 1.0, 1.0),
            ends: [None, None],
            end_texts: vec![],
            note: None,
            pieces: vec![],
        }
    }

    /// 三千条缠在一起的联系：前面的照样有跳线，到了上限就停，不会卡住。
    #[test]
    fn thousands_of_tangled_lines_stop_at_the_limit() {
        let list: Vec<Relationship> = (0..3000)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::PI / 3000.0;
                let (y, x) = angle.sin_cos();
                let shift = (i % 7) as f32 * 40.0;
                straight(
                    (x * 900.0 + shift, y * 900.0),
                    (shift - x * 900.0, -y * 900.0),
                )
            })
            .collect();
        let lines: Vec<&Relationship> = list.iter().collect();
        let start = std::time::Instant::now();
        let cuts = jump_pieces(&lines, Jump::Arc);
        let took = start.elapsed();
        assert!(took.as_secs_f32() < 2.0, "{took:?}");
        assert!(!cuts[1].is_empty() && !cuts[20].is_empty());
        assert!(cuts[2999].is_empty());
    }

    /// 不画线的联系没有可跨的东西。
    #[test]
    fn a_line_without_ink_is_not_jumped_over() {
        let mut under = straight((0.0, -100.0), (0.0, 100.0));
        let over = straight((-100.0, 0.0), (100.0, 0.0));
        assert_eq!(jump_pieces(&[&under, &over], Jump::Arc)[1].len(), 3);
        under.pattern = LinePattern::None;
        assert!(jump_pieces(&[&under, &over], Jump::Arc)[1].is_empty());
    }
}
