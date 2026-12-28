//! 从 SVG 里取出轮廓，当主题形状用。颜色不取，填充和边框仍由主题自己的样式决定。

use crate::raster::parse_svg;
use mm_layout::custom_shape::{Contour, MAX_POINTS};
use resvg::tiny_skia::{PathSegment, Point};
use resvg::usvg;

type P = (f32, f32);

/// 返回能直接写进 `shape-class` 的值。
pub fn svg_shape(svg: &str) -> Result<String, String> {
    let tree = parse_svg(svg)?;
    let (mut faces, mut lines) = (Vec::new(), Vec::new());
    let mut stack: Vec<&usvg::Node> = tree.root().children().iter().rev().collect();
    while let Some(node) = stack.pop() {
        match node {
            usvg::Node::Group(group) => stack.extend(group.children().iter().rev()),
            usvg::Node::Text(text) => stack.extend(text.flattened().children().iter().rev()),
            usvg::Node::Path(path) if path.is_visible() => {
                let mut rings = flatten(path);
                if path.fill().is_none() {
                    lines.append(&mut rings);
                    continue;
                }
                // 最大的一圈是外形，落在它里面的是镂空，只描出来。
                rings.sort_by(|a, b| area(b).total_cmp(&area(a)));
                let mut rings = rings.into_iter().filter(|r| r.len() > 2);
                let Some(outer) = rings.next() else { continue };
                let (l, t, r, b) = bounds(std::iter::once(&outer));
                for mut ring in rings {
                    let hole = ring
                        .iter()
                        .all(|p| p.0 >= l && p.0 <= r && p.1 >= t && p.1 <= b);
                    if hole {
                        ring.extend(ring.first().copied());
                        lines.push(ring);
                    } else {
                        faces.push(ring);
                    }
                }
                faces.push(outer);
            }
            _ => {}
        }
    }
    let (l, t, r, b) = bounds(faces.iter().chain(&lines));
    let (w, h) = (r - l, b - t);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err("这个 SVG 里没有能当形状的图形".into());
    }
    let unit = |rings: Vec<Vec<P>>, least: usize| -> Vec<Vec<P>> {
        let ring = |ring: Vec<P>| {
            let mut out: Vec<P> = Vec::new();
            for (x, y) in ring {
                let at = ((x - l) / w, (y - t) / h);
                // 挨得太近的点看不出区别，去掉能省不少。
                let far = |p: &P| (p.0 - at.0).hypot(p.1 - at.1) > 0.004;
                if out.last().is_none_or(far) {
                    out.push(at);
                }
            }
            out
        };
        let rings = rings.into_iter().map(ring);
        rings.filter(|r| r.len() >= least).collect()
    };
    let contour = Contour::new(unit(faces, 3), unit(lines, 2));
    let count: usize = contour
        .faces
        .iter()
        .chain(&contour.lines)
        .map(Vec::len)
        .sum();
    if count == 0 {
        return Err("这个 SVG 里没有能当形状的图形".into());
    }
    if count > MAX_POINTS {
        return Err("这个 SVG 太复杂，请换一个简单些的图形".into());
    }
    Ok(contour.id())
}

fn bounds<'a>(rings: impl Iterator<Item = &'a Vec<P>>) -> (f32, f32, f32, f32) {
    let start = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    rings.flatten().fold(start, |(l, t, r, b), &(x, y)| {
        (l.min(x), t.min(y), r.max(x), b.max(y))
    })
}

fn area(ring: &[P]) -> f32 {
    let next = ring.iter().cycle().skip(1);
    let sum: f32 = ring
        .iter()
        .zip(next)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    sum.abs() / 2.0
}

/// 曲线切成短线。坐标已经换成整张图的。
fn flatten(path: &usvg::Path) -> Vec<Vec<P>> {
    let Some(data) = path.data().clone().transform(path.abs_transform()) else {
        return Vec::new();
    };
    let at = |p: Point| (p.x, p.y);
    let mix = |a: P, b: P, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut rings: Vec<Vec<P>> = Vec::new();
    for segment in data.segments() {
        if let PathSegment::MoveTo(p) = segment {
            rings.push(vec![at(p)]);
            continue;
        }
        let Some(ring) = rings.last_mut() else {
            continue;
        };
        let from = ring.last().copied().unwrap_or_default();
        let steps = (1..=12u8).map(|i| f32::from(i) / 12.0);
        match segment {
            PathSegment::LineTo(p) => ring.push(at(p)),
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (at(c), at(p));
                ring.extend(steps.map(|t| mix(mix(from, c, t), mix(c, p, t), t)));
            }
            PathSegment::CubicTo(c, d, p) => {
                let (c, d, p) = (at(c), at(d), at(p));
                ring.extend(steps.map(|t| {
                    let middle = mix(c, d, t);
                    let (a, b) = (
                        mix(mix(from, c, t), middle, t),
                        mix(middle, mix(d, p, t), t),
                    );
                    mix(a, b, t)
                }));
            }
            PathSegment::MoveTo(_) | PathSegment::Close => {}
        }
    }
    rings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">{body}</svg>"#
        )
    }

    #[test]
    fn outlines_holes_and_strokes_are_told_apart() {
        let ring = svg(
            r#"<path fill-rule="evenodd" d="M10 10H90V90H10ZM30 30H70V70H30Z"/><path d="M20 50H80" fill="none" stroke="red"/>"#,
        );
        let id = svg_shape(&ring).unwrap();
        assert_eq!(
            id,
            "ramo.svg:0 0,1000 0,1000 1000,0 1000|~250 250,750 250,750 750,250 750,250 250|~125 500,875 500"
        );
        assert!(svg_shape(&svg(r#"<circle cx="50" cy="50" r="40"/>"#)).is_ok());
        assert!(svg_shape(&svg("")).is_err());
        assert!(svg_shape("not svg").is_err());
    }
}
