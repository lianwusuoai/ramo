//! 用户自己的图形当主题形状。
//!
//! 轮廓直接写在样式的 `shape-class` 里（`ramo.svg:` 开头），复制样式、存命名样式、
//! 换台电脑打开都跟着走。其他软件不认识这个值，会用它自己的默认形状。
//!
//! 写法：坐标是 0 到 1000 的整数，点之间用逗号，一圈和一圈之间用 `|`；
//! 以 `~` 开头的是只描边的线。

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

pub const PREFIX: &str = "ramo.svg:";
/// 所有圈加起来最多几个点。
pub const MAX_POINTS: usize = 600;
/// 一次运行里最多记几种，防止坏文件占满内存。
const MAX_KINDS: usize = 4_096;

type P = (f32, f32);

/// 单位方格里的轮廓。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    pub faces: Vec<Vec<P>>,
    pub lines: Vec<Vec<P>>,
    /// 正中间放得下多大的字，占整个形状的几分之几。
    pub room: f32,
}

/// 一种自带图形的编号。样式要能随手复制，所以轮廓另外放在一张表里。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Custom(u32);

type Table = (HashMap<String, u32>, Vec<Arc<Contour>>);
static TABLE: RwLock<Option<Table>> = RwLock::new(None);

impl Custom {
    /// 认不出来时返回 `None`，画成默认形状。
    pub(crate) fn parse(id: &str) -> Option<Custom> {
        let body = id.strip_prefix(PREFIX)?;
        if let Some((names, _)) = &*TABLE.read().unwrap_or_else(PoisonError::into_inner)
            && let Some(&found) = names.get(body)
        {
            return Some(Custom(found));
        }
        let contour = Arc::new(Contour::parse(body)?);
        let mut table = TABLE.write().unwrap_or_else(PoisonError::into_inner);
        let (names, all) = table.get_or_insert_with(Table::default);
        if let Some(&found) = names.get(body) {
            return Some(Custom(found));
        }
        if all.len() >= MAX_KINDS {
            return None;
        }
        let next = u32::try_from(all.len()).ok()?;
        all.push(contour);
        names.insert(body.to_owned(), next);
        Some(Custom(next))
    }

    pub fn contour(self) -> Arc<Contour> {
        let table = TABLE.read().unwrap_or_else(PoisonError::into_inner);
        let all = table.as_ref().map(|(_, all)| all);
        all.and_then(|all| all.get(usize::try_from(self.0).ok()?).cloned())
            .unwrap_or_default()
    }
}

impl Contour {
    pub fn new(faces: Vec<Vec<P>>, lines: Vec<Vec<P>>) -> Self {
        let room = room(&faces);
        Self { faces, lines, room }
    }

    pub fn parse(body: &str) -> Option<Self> {
        let (mut faces, mut lines) = (Vec::new(), Vec::new());
        let mut total = 0;
        for ring in body.split('|') {
            let (open, ring) = match ring.strip_prefix('~') {
                Some(rest) => (true, rest),
                None => (false, ring),
            };
            let mut points = Vec::new();
            for point in ring.split(',') {
                let (x, y) = point.trim().split_once(' ')?;
                let unit = |s: &str| s.parse::<u16>().ok().filter(|n| *n <= 1000);
                points.push((f32::from(unit(x)?) / 1000.0, f32::from(unit(y)?) / 1000.0));
            }
            total += points.len();
            if total > MAX_POINTS || points.len() < if open { 2 } else { 3 } {
                return None;
            }
            if open {
                lines.push(points);
            } else {
                faces.push(points);
            }
        }
        (!faces.is_empty() || !lines.is_empty()).then(|| Self::new(faces, lines))
    }

    /// 写成 `shape-class` 的值。
    pub fn id(&self) -> String {
        let ring = |points: &Vec<P>| {
            let points: Vec<String> = points
                .iter()
                .map(|(x, y)| {
                    let unit = |v: f32| (v.clamp(0.0, 1.0) * 1000.0).round();
                    format!("{} {}", unit(*x), unit(*y))
                })
                .collect();
            points.join(",")
        };
        let faces = self.faces.iter().map(ring);
        let lines = self.lines.iter().map(|l| format!("~{}", ring(l)));
        let all: Vec<String> = faces.chain(lines).collect();
        format!("{PREFIX}{}", all.join("|"))
    }
}

/// 正中间放得下多大的方框。从大往小试，四边上的点都要落在某一圈里面。
fn room(faces: &[Vec<P>]) -> f32 {
    if faces.is_empty() {
        return 0.9; // 只有线的形状没有里外之分。
    }
    let inside = |p: P| faces.iter().any(|f| within(f, p));
    for step in 0..13u8 {
        let half = (0.95 - 0.05 * f32::from(step)) / 2.0;
        let fits = (0..=8u8).all(|i| {
            let along = -half + half * f32::from(i) / 4.0;
            [(along, -half), (along, half), (-half, along), (half, along)]
                .into_iter()
                .all(|(x, y)| inside((0.5 + x, 0.5 + y)))
        });
        if fits {
            return half * 2.0;
        }
    }
    0.6
}

fn within(ring: &[P], (x, y): P) -> bool {
    let mut inside = false;
    let mut last = ring.last().copied().unwrap_or_default();
    for &at in ring {
        if (at.1 > y) != (last.1 > y) && x < (last.0 - at.0) * (y - at.1) / (last.1 - at.1) + at.0 {
            inside = !inside;
        }
        last = at;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contour_survives_being_written_and_bad_ones_are_refused() {
        let id = "ramo.svg:0 0,1000 0,1000 1000,0 1000|~100 500,900 500";
        let contour = Custom::parse(id).unwrap().contour();
        assert_eq!((contour.faces.len(), contour.lines.len()), (1, 1));
        assert_eq!(contour.id(), id);
        assert!(contour.room > 0.9);
        assert_eq!(Custom::parse(id), Custom::parse(id));
        for bad in [
            "ramo.svg:",
            "ramo.svg:0 0,5 5",
            "ramo.svg:0 0,2000 0,5 5",
            "ramo.svg:0 0,nan 0,5 5",
            "rect",
        ] {
            assert_eq!(Custom::parse(bad), None, "{bad}");
        }
        let long = format!("ramo.svg:{}", vec!["1 1"; MAX_POINTS + 1].join(","));
        assert_eq!(Custom::parse(&long), None);
    }

    #[test]
    fn a_triangle_leaves_less_room_than_a_box() {
        let triangle = Custom::parse("ramo.svg:500 0,1000 1000,0 1000").unwrap();
        assert!(triangle.contour().room <= 0.6);
    }
}
