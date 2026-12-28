//! 各种结构的排位。
//!
//! 每个主题按自己所属的结构给子主题排位，父结构只负责摆放子主题的整个分支盒，
//! 所以不同结构可以在一张图里混用。规则和数值来自 docs/format/05-布局规则.md，
//! 那份说明是读原版代码得出的，没有用原版样本核对过。
//!
//! 做法分三遍，都是顺序扫描（节点按先序排列，子主题的下标一定比父主题大）：
//! 1. 自顶向下：确定每个主题属于哪个结构。
//! 2. 自底向上：每个主题算出子主题相对自己的偏移，以及自己整个分支的包围盒。
//! 3. 自顶向下：把偏移累加成画布坐标，并生成分支线。
//!
//! 向左的结构不单独实现：都按向右算，再整支左右翻转。

use crate::tidy::Tree;
use crate::{Connector, Kind, LineClass, LinePattern, Link, Placed, Rect, Seg, Side, Structure};
use mm_model::Document;
use mm_style::compact::ChildAlign;

/// 主题怎样给自己的子主题排位。方向都是翻转之前的。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    /// 分支分列左右。只用在中心主题上。
    /// `clockwise` 为真时前段分支在右侧从上往下、后段在左侧从下往上（右上→右下→左下→左上）；
    /// 为假（逆时针）时镜像：前段在左、后段在右（左上→左下→右下→右上）。
    /// 原版核心对逆时针没有单独分支，这里是按「顺时针的左右镜像」做的延伸实现，
    /// 目的是让设置顺逆时针在画面上确实可区分；右侧主分支数（right-number）
    /// 在两种方向下都表示「画面右侧的分支个数」。
    Map {
        unbalanced: bool,
        symmetric: bool,
        clockwise: bool,
    },
    /// 子主题在右侧排成一列。
    Logic,
    /// 和逻辑图一样排，连线是一个大括号。
    Brace,
    /// 子主题在下方（或上方）排成一行。
    Org { up: bool },
    /// 子主题在下方（或上方）依次往远处排，向右缩进。
    /// `aligned` 表示主干贴着父主题的边缘，否则在父主题正中。
    /// `reverse` 表示离父主题最近的是最后一个子主题。
    Tree {
        up: bool,
        aligned: bool,
        reverse: bool,
    },
    /// 和树形图一样往下排，但子主题在主干两侧交替。
    Sided { up: bool },
    /// 时间轴：子主题的中心都压在一条轴线上。
    Axis { vertical: bool, symmetric: bool },
    /// 侧挂的水平时间轴：子主题在轴线上下交替。
    SidedAxis,
    /// 离轴的水平时间轴：子主题的中心都压在轴线上，但所有子主题的子树统一
    /// 挂在同一侧（`above` 为真挂上方）。与 SidedAxis 的差别是不再上下交替。
    OneSidedAxis { above: bool },
    /// 鱼骨图的鱼头：子主题是斜着的大骨，上下交替。
    FishHead,
    /// 鱼骨图的大骨：子主题沿着斜骨排在它和脊线之间。
    Bone,
    /// 表格族里由表格求解器定位的主题（矩阵主表头、矩阵内容、树型表格节点、网格子格）。
    /// 不产生排位偏移，最终矩形由 crate::table 在第三遍之后统一写入。
    Table,
}

impl Family {
    /// 兄弟主题往哪边排，外框据此决定标题和首尾的空留在谁那里。
    /// `left` 表示这个子主题挂在父主题左侧。
    fn stacks_toward(self, left: bool) -> Side {
        match self {
            Family::Map { clockwise, .. } if left == clockwise => Side::Up,
            Family::Org { .. }
            | Family::Axis {
                vertical: false, ..
            }
            | Family::SidedAxis
            | Family::OneSidedAxis { .. }
            | Family::FishHead => Side::Right,
            Family::Tree { up, reverse, .. } if up != reverse => Side::Up,
            Family::Sided { up: true } => Side::Up,
            _ => Side::Down,
        }
    }

    /// 子主题没有自己指定结构时用什么。
    fn inherited(self) -> Family {
        match self {
            Family::Map { .. }
            | Family::Logic
            | Family::Axis { .. }
            | Family::SidedAxis
            | Family::OneSidedAxis { .. }
            | Family::FishHead
            | Family::Bone
            | Family::Table => Family::Logic,
            // 说明里没有写括号图的子主题默认用什么。这里沿用括号图，未经原版确认。
            Family::Brace => Family::Brace,
            Family::Org { up } => Family::Org { up },
            Family::Tree { .. } | Family::Sided { .. } => Family::Tree {
                up: false,
                aligned: false,
                reverse: false,
            },
        }
    }

    /// 子主题朝左还是朝右是否由本结构决定。组织结构图不管，子主题可以自己选。
    fn decides_side(self) -> bool {
        !matches!(self, Family::Org { .. })
    }

    /// 有些结构不让子主题自己选结构。返回第 `ordinal` 个子主题必须用的结构，
    /// 以及它要不要左右、上下翻转。
    fn forces(self, ordinal: usize) -> Option<(Family, bool, bool)> {
        let odd = ordinal % 2 == 1;
        match self {
            // 水平时间轴：轴上的主题把子主题挂在上方或下方，第一个在上。
            Family::Axis {
                vertical: false, ..
            } => Some((
                Family::Tree {
                    up: !odd,
                    aligned: false,
                    reverse: !odd,
                },
                false,
                false,
            )),
            Family::Axis {
                vertical: true,
                symmetric: true,
            } => Some((
                Family::Map {
                    unbalanced: true,
                    symmetric: true,
                    clockwise: true,
                },
                false,
                false,
            )),
            // 竖直时间轴：子主题排在右侧或左侧，第一个在右。
            Family::Axis {
                vertical: true,
                symmetric: false,
            } => Some((Family::Logic, odd, false)),
            // 离轴水平时间轴：轴上主题把子主题统一挂在上方或下方。
            // 挂上方的树要回退整列，使第 1 个子主题离轴最远。
            Family::OneSidedAxis { above } => Some((
                Family::Tree {
                    up: above,
                    aligned: false,
                    reverse: above,
                },
                false,
                false,
            )),
            // 鱼骨：第一根大骨在上。
            Family::FishHead => Some((Family::Bone, false, odd)),
            _ => None,
        }
    }
}

/// 解析文件里的结构名称。第二项表示这个结构是朝左的。
fn parse(class: &str) -> Option<(Structure, Family, bool, bool)> {
    if class == "ramo.radial" {
        return parse_basic("org.xmind.ui.map").map(|(s, f, left)| (s, f, left, false));
    }
    let axis = |vertical, symmetric| Family::Axis {
        vertical,
        symmetric,
    };
    let extra = match class.strip_prefix("org.xmind.ui.")? {
        "timeline.horizontal" => Some((
            Structure::TimelineHorizontal,
            axis(false, false),
            false,
            false,
        )),
        "timeline.horizontal.rtl" => Some((
            Structure::TimelineHorizontalRtl,
            axis(false, false),
            true,
            false,
        )),
        "timeline.horizontal.up" => Some((
            Structure::TimelineHorizontalUp,
            Family::OneSidedAxis { above: true },
            false,
            false,
        )),
        "timeline.horizontal.down" => Some((
            Structure::TimelineHorizontalDown,
            Family::OneSidedAxis { above: false },
            false,
            false,
        )),
        "timeline.through.vertical" => {
            Some((Structure::TimelineThrough, axis(true, false), false, false))
        }
        "timeline.through.vertical.btt" => {
            Some((Structure::TimelineThroughUp, axis(true, false), false, true))
        }
        "timeline.through.symmetric.vertical" => {
            Some((Structure::TimelineSymmetric, axis(true, true), false, false))
        }
        "timeline.through.symmetric.vertical.btt" => Some((
            Structure::TimelineSymmetricUp,
            axis(true, true),
            false,
            true,
        )),
        "timeline.sided.horizontal" => {
            Some((Structure::TimelineSided, Family::SidedAxis, false, false))
        }
        "timeline.sided.horizontal.rtl" => {
            Some((Structure::TimelineSidedRtl, Family::SidedAxis, true, false))
        }
        "fishbone.leftHeaded" => Some((
            Structure::FishboneLeftHeaded,
            Family::FishHead,
            false,
            false,
        )),
        "fishbone.rightHeaded" => Some((
            Structure::FishboneRightHeaded,
            Family::FishHead,
            true,
            false,
        )),
        _ => None,
    };
    extra
        .or_else(|| {
            crate::table::parse(class).map(|structure| (structure, Family::Table, false, false))
        })
        .or_else(|| parse_basic(class).map(|(s, f, left)| (s, f, left, false)))
}

fn parse_basic(class: &str) -> Option<(Structure, Family, bool)> {
    let name = class.strip_prefix("org.xmind.ui.")?;
    let balanced = |clockwise: bool| Family::Map {
        unbalanced: false,
        symmetric: false,
        clockwise,
    };
    let tree = |up, aligned| Family::Tree {
        up,
        aligned,
        reverse: false,
    };
    Some(match name {
        // 逆时针在原版核心里没有单独的排法；本软件把它实现为顺时针的左右镜像，
        // 让两个方向在画面上确实不同（详见 Family::Map 的注释）。
        // floating 系列原版核心没有注册，按普通导图排。
        "map" | "map.clockwise" | "map.floating" | "map.floating.clockwise" => {
            (Structure::MindMap, balanced(true), false)
        }
        "map.anticlockwise" | "map.floating.anticlockwise" => {
            (Structure::MindMap, balanced(false), false)
        }
        "map.unbalanced" => (
            Structure::MindMapUnbalanced,
            Family::Map {
                unbalanced: true,
                symmetric: false,
                clockwise: true,
            },
            false,
        ),
        "map.unbalanced.symmetric" => (
            Structure::MindMapUnbalanced,
            Family::Map {
                unbalanced: true,
                symmetric: true,
                clockwise: true,
            },
            false,
        ),
        "logic.right" | "logic-chart.right" => (Structure::LogicRight, Family::Logic, false),
        "logic.left" | "logic-chart.left" => (Structure::LogicLeft, Family::Logic, true),
        "brace.right" => (Structure::BraceRight, Family::Brace, false),
        "brace.left" => (Structure::BraceLeft, Family::Brace, true),
        "org-chart.down" => (Structure::OrgDown, Family::Org { up: false }, false),
        "org-chart.up" => (Structure::OrgUp, Family::Org { up: true }, false),
        "tree.right" => (Structure::TreeRight, tree(false, false), false),
        "tree.left" => (Structure::TreeLeft, tree(false, false), true),
        "tree.right.btt" => (Structure::TreeRightUp, tree(true, false), false),
        "tree.left.btt" => (Structure::TreeLeftUp, tree(true, false), true),
        // 「分支右对齐」的主干在父主题右边缘，子主题向左伸。
        "tree.branch-aligned.left" => (Structure::TreeAlignedLeft, tree(false, true), false),
        "tree.branch-aligned.right" => (Structure::TreeAlignedRight, tree(false, true), true),
        "tree.branch-aligned.left.btt" => (Structure::TreeAlignedLeftUp, tree(true, true), false),
        "tree.branch-aligned.right.btt" => (Structure::TreeAlignedRightUp, tree(true, true), true),
        "timeline.vertical" => (
            Structure::TimelineVertical,
            Family::Sided { up: false },
            false,
        ),
        "timeline.vertical.btt" => (
            Structure::TimelineVerticalUp,
            Family::Sided { up: true },
            false,
        ),
        _ => return None,
    })
}

/// 以主题锚点（盒子中心）为原点的包围盒。
#[derive(Clone, Copy, Debug, Default)]
struct Bounds {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl Bounds {
    fn flipped(self) -> Bounds {
        Bounds {
            l: -self.r,
            r: -self.l,
            ..self
        }
    }

    fn flopped(self) -> Bounds {
        Bounds {
            t: -self.b,
            b: -self.t,
            ..self
        }
    }

    fn turned(self, flip: bool, flop: bool) -> Bounds {
        let bounds = if flip { self.flipped() } else { self };
        if flop { bounds.flopped() } else { bounds }
    }

    fn include(&mut self, other: Bounds, dx: f32, dy: f32) {
        self.l = self.l.min(other.l + dx);
        self.r = self.r.max(other.r + dx);
        self.t = self.t.min(other.t + dy);
        self.b = self.b.max(other.b + dy);
    }

    /// 沿某个方向看的 (近端, 远端)。
    fn along(self, dir: Side) -> (f32, f32) {
        match dir {
            Side::Left => (-self.r, -self.l),
            Side::Down => (self.t, self.b),
            Side::Up => (-self.b, -self.t),
            _ => (self.l, self.r),
        }
    }
}

fn unit(dir: Side) -> (f32, f32) {
    match dir {
        Side::Left => (-1.0, 0.0),
        Side::Down => (0.0, 1.0),
        Side::Up => (0.0, -1.0),
        _ => (1.0, 0.0),
    }
}

fn turned(dir: Side, flip: bool, flop: bool) -> Side {
    match dir {
        Side::Left if flip => Side::Right,
        Side::Right if flip => Side::Left,
        Side::Up if flop => Side::Down,
        Side::Down if flop => Side::Up,
        other => other,
    }
}

/// 父子间距和兄弟间距，按正在排子主题的那个主题的类别取（docs/format/05 §1.1，
/// 紧凑模式查紧凑表）。
pub(crate) fn spacing(style: &crate::TopicStyle) -> (f32, f32) {
    let (major, minor) = match (style.kind, style.compact) {
        (Kind::Central, false) => (50.0, 35.0),
        (Kind::Main, false) => (26.0, 6.0),
        (Kind::Sub | Kind::Floating | Kind::Summary | Kind::Callout, false) => (26.0, 8.0),
        (Kind::Central, true) => (28.0, 10.0),
        (Kind::Floating, true) => (24.0, 5.0),
        (Kind::Main | Kind::Sub | Kind::Summary | Kind::Callout, true) => (22.0, 5.0),
    };
    (
        style.parent_gap.map_or(major, f32::from),
        style.sibling_gap.map_or(minor, f32::from),
    )
}

/// 弯线、直线的父子间距要翻倍。
fn doubles_major(class: LineClass) -> bool {
    matches!(class, LineClass::Curve | LineClass::Straight)
}

/// 折线不做「子主题多时往外推」。
fn pushes_outward(class: LineClass) -> bool {
    !matches!(class, LineClass::Elbow | LineClass::RoundedElbow)
}

/// 连线拐点离父主题多远。
const FOLD_DISTANCE: f32 = 12.0;
/// 括号图在括号和子主题之间留的空。
const BRACE_GAP: f32 = 16.0;
/// 时间轴上相邻主题的间距（中心主题的父子间距翻倍）。
const AXIS_GAP: f32 = 100.0;
/// 鱼骨图斜骨与脊线成 60 度：离开脊线 1，朝鱼头横移这么多。
const BONE_SLOPE: f32 = 0.577_35;

/// 把子主题排成一列（或一行）要用的参数。
struct Column {
    /// 子主题列在父主题的哪一边。
    primary: Side,
    /// 兄弟往哪边排。
    secondary: Side,
    major: f32,
    minor: f32,
    /// 首末子主题锚点之间至少隔多远。
    min_baseline: f32,
    /// 父主题自己的 [`Kid::rise`]。
    parent_rise: f32,
    /// 离父主题锚点这么近的子主题会被拉到齐平。
    snap: Option<f32>,
    /// 用分支盒的近边对齐，而不是主题盒的近边。
    branch_edge: bool,
    outward: bool,
    /// 父主题对着列里的哪一个。
    align: ChildAlign,
}

/// 一个子主题：主题盒的半宽半高，以及它在父主题坐标系里的分支包围盒。
#[derive(Clone, Copy)]
struct Kid {
    half: (f32, f32),
    bounds: Bounds,
    /// 连线接在盒子中线下方多远：下划线式的主题接在底边上，其余为 0。
    rise: f32,
}

fn half_along(half: (f32, f32), dir: Side) -> f32 {
    match dir {
        Side::Down | Side::Up => half.1,
        _ => half.0,
    }
}

/// 通用的「一列」排位。返回每个子主题锚点相对父主题锚点的偏移。
#[cfg(test)]
fn column(parent_half: (f32, f32), kids: &[Kid], c: &Column) -> Vec<(f32, f32)> {
    column_with_gap(parent_half, kids, c).0
}

// 普通水平树的列间距只依赖主题样式和分支高度。分开存两个加数，
// 编辑宽度时严格沿用原顺序相加，不能对上一次位置不断叠加差值。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Gap {
    major: f32,
    push: f32,
}

fn column_with_gap(parent_half: (f32, f32), kids: &[Kid], c: &Column) -> (Vec<(f32, f32)>, Gap) {
    if kids.is_empty() {
        return (Vec::new(), Gap::default());
    }
    let lengths: Vec<(f32, f32)> = kids.iter().map(|k| k.bounds.along(c.secondary)).collect();
    let total: f32 = lengths.iter().map(|(a, b)| b - a).sum();
    let vertical = matches!(c.secondary, Side::Down | Side::Up);
    let push = match (c.outward, vertical) {
        (true, true) if kids.len() >= 8 => 0.15 * (total.clamp(400.0, 800.0) - 400.0),
        (true, false) if kids.len() >= 7 => 0.09 * (total.clamp(1000.0, 1600.0) - 1000.0),
        _ => 0.0,
    };
    let line = half_along(parent_half, c.primary) + c.major + push;
    // 分支盒比主题盒更靠近父主题的部分，取最大的，让所有主题盒的近边对齐。
    let align = kids
        .iter()
        .map(|k| -half_along(k.half, c.primary) - k.bounds.along(c.primary).0)
        .fold(0.0f32, f32::max);

    let mut along: Vec<f32> = Vec::with_capacity(kids.len());
    let mut cursor = 0.0;
    for (near, far) in &lengths {
        along.push(cursor - near);
        cursor += far - near + c.minor;
    }
    // 竖排时按连线的高度对齐，不按盒子中线（docs/format/06 §1.4）。
    let rise = |i: usize| if vertical { kids[i].rise } else { 0.0 };
    let parent_rise = if vertical { c.parent_rise } else { 0.0 };
    let last = along.len() - 1;
    let span = along[last] + rise(last) - along[0] - rise(0);
    if last > 0 && span < c.min_baseline {
        let extra = (c.min_baseline - span) / last as f32;
        for (i, s) in along.iter_mut().enumerate() {
            *s += extra * i as f32;
        }
    }
    // 父主题对齐首末子主题锚点的中点，不是整列包围盒的中心。
    // 往上（左）排的列倒着数，「第一个」始终指画面上最靠上（左）的。
    let backwards = matches!(c.secondary, Side::Up | Side::Left);
    let middle = match (c.align, backwards) {
        (ChildAlign::Middle, _) => (along[0] + rise(0) + along[last] + rise(last)) / 2.0,
        (ChildAlign::First, false) | (ChildAlign::Last, true) => along[0] + rise(0),
        _ => along[last] + rise(last),
    } - parent_rise;
    for s in &mut along {
        *s -= middle;
    }
    if let Some(snap) = c.snap.filter(|_| c.align == ChildAlign::Middle) {
        let mut near: Vec<f32> = along
            .iter()
            .enumerate()
            .map(|(i, s)| s + rise(i) - parent_rise)
            .filter(|s| s.abs() < snap)
            .collect();
        near.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        let clear = match near.as_slice() {
            [_] => true,
            [a, b, ..] => b.abs() - a.abs() >= 5.0,
            [] => false,
        };
        if clear {
            let shift = near[0];
            for s in &mut along {
                *s -= shift;
            }
        }
    }

    let (px, py) = unit(c.primary);
    let (sx, sy) = unit(c.secondary);
    let spots = kids
        .iter()
        .zip(along)
        .map(|(kid, s)| {
            let p = if c.branch_edge {
                line - kid.bounds.along(c.primary).0
            } else {
                line + align + half_along(kid.half, c.primary)
            };
            (p * px + s * sx, p * py + s * sy)
        })
        .collect();
    (
        spots,
        Gap {
            major: c.major,
            push,
        },
    )
}

/// 切口 i 在外框或概要内部时，分支 i 必须与上一支同侧。
/// 按起点记最远终点，线性合并交叠的范围（布局规则 §2.3）。
fn group_cuts(
    extra: &mm_model::Extra,
    n: usize,
    shown: impl Fn((usize, usize)) -> Option<(usize, usize)>,
) -> Vec<bool> {
    let mut ends = vec![0usize; n + 1];
    for key in ["summaries", "boundaries"] {
        let Some(items) = extra.get(key).and_then(|v| v.as_array()) else {
            continue;
        };
        for item in items {
            if let Some(range) = item.get("range").and_then(|v| v.as_str())
                && let Some(inner) = range.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
                && let Some((start, end)) = inner.split_once(',')
                && let (Ok(s), Ok(e)) = (start.trim().parse::<usize>(), end.trim().parse::<usize>())
                && let Some((s, e)) = shown((s, e))
                && s < e
                && e < n
            {
                ends[s + 1] = ends[s + 1].max(e);
            }
        }
    }
    let mut max_end = 0;
    ends.into_iter()
        .enumerate()
        .map(|(i, e)| {
            max_end = max_end.max(e);
            i > 0 && i <= max_end
        })
        .collect()
}

/// 按主分支顺序列出不拆开外框或概要的所有右侧数量。
pub fn map_cuts(topic: &mm_model::Topic) -> Vec<usize> {
    let children = topic.children();
    let cuts = group_cuts(&topic.extra, children.len(), Some);
    cuts.iter()
        .enumerate()
        .filter_map(|(i, &banned)| (!banned).then_some(i))
        .collect()
}

/// 从两端按高度分配，连续同组的主分支一次放完。
fn right_count(heights: &[f32], minor: f32, cuts: &[bool]) -> usize {
    let n = heights.len();
    let mut right = 0;
    let mut left = n;
    let mut sum_right = 0.0f32;
    let mut sum_left = 0.0f32;
    while right < left {
        if sum_right <= sum_left {
            loop {
                sum_right += heights[right];
                if right > 0 {
                    sum_right += minor;
                }
                right += 1;
                if right >= left || !cuts[right] {
                    break;
                }
            }
        } else {
            loop {
                left -= 1;
                sum_left += heights[left];
                if left < n - 1 {
                    sum_left += minor;
                }
                if right >= left || !cuts[left] {
                    break;
                }
            }
        }
    }
    let limit = 180.0 * ((n.max(1) as f32).ln() + 1.0);
    if n >= 2 && !cuts[2] && heights[0] < limit && heights[1] < limit {
        right.max(2)
    } else {
        right
    }
}

/// 不平衡导图记在中心主题上的「右侧放几个」。
fn right_number(doc: &Document, root: mm_model::TopicKey) -> Option<usize> {
    let extensions = doc.topic(root)?.extra.get("extensions")?.as_array()?;
    let extension = extensions.iter().find(|e| {
        e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.map.unbalanced")
    })?;
    let entry = extension
        .get("content")?
        .as_array()?
        .iter()
        .find(|c| c.get("name").and_then(|n| n.as_str()) == Some("right-number"))?;
    let content = entry.get("content")?;
    let number = match content.as_str() {
        Some(text) => text.trim().parse::<i64>().ok()?,
        None => content.as_i64()?,
    };
    // 负数的含义没有查明，按平衡导图排。
    usize::try_from(number).ok()
}

/// 父主题到子主题的线怎么画。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// 从中心主题内部出发。
    Radial,
    /// 从父主题的侧边到子主题的近边。
    Side,
    /// 括号。
    Brace,
    /// 从父主题的底边（或顶边）到子主题的顶边（或底边）。
    Vertical,
    /// 先沿主干竖着走，再横着拐进子主题。
    Trunk,
    /// 时间轴的一段：从前一个主题到这一个。
    AxisH,
    AxisV,
    /// 侧挂时间轴：从轴线垂直连到主题。
    Hang,
    /// 鱼骨图的大骨：从主题斜着连到脊线。
    Bone,
    /// 鱼骨图的小骨：从大骨水平连到主题。
    Rib,
}

pub(crate) struct Arranged {
    pub horizontal: Vec<Gap>,
    pub structure: Structure,
    pub unsupported: Option<String>,
    pub links: Vec<Link>,
    pub table_cells: Vec<crate::table::TableCell>,
    pub solved: Solved,
}

/// 第二遍（子主题偏移和分支盒）的结果，按 `nodes` 下标对齐。
/// 下一次只改动了个别分支时，没动的分支直接沿用，见 [`Reuse`]。
/// 第二遍里一个主题的结果只取决于它自己的子树、它在第一遍得到的结构和翻转，
/// 以及父主题替它定的偏移和翻转，所以分支没动、祖先也没重算时，结果和重算一样。
#[derive(Clone, Default)]
pub(crate) struct Solved {
    offset: Vec<(f32, f32)>,
    bounds: Vec<Bounds>,
    placed_on: Vec<Side>,
    /// 父主题第二遍定下的最终翻转（第一遍的值可能被父主题改写）。
    flip: Vec<bool>,
    flop: Vec<bool>,
}

impl Solved {
    pub(crate) fn len(&self) -> usize {
        self.bounds.len()
    }

    /// 和 `nodes` 做同样的拼接：删掉 `removed`，在 `at` 处插入 `inserted` 个占位。
    /// 占位都在被标记重算的子树里，第二遍会重新算出它们。
    pub(crate) fn splice(&mut self, removed: std::ops::Range<usize>, at: usize, inserted: usize) {
        fn redo<T: Clone>(
            v: &mut Vec<T>,
            removed: std::ops::Range<usize>,
            at: usize,
            n: usize,
            fill: T,
        ) {
            v.drain(removed);
            v.splice(at..at, std::iter::repeat_n(fill, n));
        }
        redo(&mut self.offset, removed.clone(), at, inserted, (0.0, 0.0));
        redo(
            &mut self.bounds,
            removed.clone(),
            at,
            inserted,
            Bounds::default(),
        );
        redo(
            &mut self.placed_on,
            removed.clone(),
            at,
            inserted,
            Side::Center,
        );
        redo(&mut self.flip, removed.clone(), at, inserted, false);
        redo(&mut self.flop, removed, at, inserted, false);
    }
}

/// 沿用上一次第二遍的结果：`dirty` 里每个主题的整棵子树和它的全部祖先重算，其余照抄。
pub(crate) struct Reuse {
    pub solved: Solved,
    /// 上一次的列间距（与 `nodes` 对齐；为空表示上一次不记）。
    pub horizontal: Vec<Gap>,
    pub dirty: Vec<usize>,
}

/// 标注相对父锚点的偏移。没有 position 或偏移为 (0,0) 时返回 `None`，表示默认位置：
/// 父主题正上方、间隔 5。原版缩略图里 (0,0) 的标注都画在父主题上方
/// （样本 7b64fac480…，Xmind 生成的缩略图）；被自己的子主题挡住时才到下方，
/// 后一种情况这里仍按向上避让处理，未经原版确认。
/// 概要括号（向右时 tip_x > brace_x，向左时镜像）。形状按概要条目的
/// shape-class 末段（docs/format/03 §3.5）：
/// - `square`：方括号，两端水平短臂 + 竖线 + 中点尖端；
/// - `straight`：一条竖线 + 中点尖端；
/// - `angle`：两条直线从两端汇到尖端；
/// - `curly`：花括号，二次曲线；
/// - 其余（含未写、`round`）：圆角方括号。
///
/// 具体比例是本软件的画法，未经原版确认。
fn summary_brace(
    shape: Option<&str>,
    brace_x: f32,
    tip_x: f32,
    top: f32,
    bottom: f32,
    ref_y: f32,
) -> Connector {
    let mid_x = (brace_x + tip_x) / 2.;
    match shape {
        Some("square") => Connector::Path(vec![
            Seg::Move((brace_x, top)),
            Seg::Line((mid_x, top)),
            Seg::Line((mid_x, bottom)),
            Seg::Line((brace_x, bottom)),
            Seg::Move((mid_x, ref_y)),
            Seg::Line((tip_x, ref_y)),
        ]),
        Some("straight") => Connector::Path(vec![
            Seg::Move((mid_x, top)),
            Seg::Line((mid_x, bottom)),
            Seg::Move((mid_x, ref_y)),
            Seg::Line((tip_x, ref_y)),
        ]),
        Some("angle") => Connector::Polyline {
            points: vec![(brace_x, top), (tip_x, ref_y), (brace_x, bottom)],
            rounded: false,
        },
        Some("curly") => Connector::Path(vec![
            Seg::Move((brace_x, top)),
            Seg::Quad((mid_x, top), (mid_x, (top + ref_y) / 2.)),
            Seg::Quad((mid_x, ref_y), (tip_x, ref_y)),
            Seg::Quad((mid_x, ref_y), (mid_x, (ref_y + bottom) / 2.)),
            Seg::Quad((mid_x, bottom), (brace_x, bottom)),
        ]),
        _ => {
            // 圆角方括号，在三分之二处拐弯，中点伸出尖端（docs/format/06 §3.3）。
            let mid_x = brace_x + (tip_x - brace_x) * 2. / 3.;
            let r = 8f32.min((bottom - top) / 2.);
            Connector::Path(vec![
                Seg::Move((brace_x, top)),
                Seg::Quad((mid_x, top), (mid_x, top + r)),
                Seg::Line((mid_x, bottom - r)),
                Seg::Quad((mid_x, bottom), (brace_x, bottom)),
                Seg::Move((mid_x, ref_y)),
                Seg::Line((tip_x, ref_y)),
            ])
        }
    }
}

/// 主题在嵌在分支里的矩阵中的位置。
#[derive(Clone, Copy, PartialEq, Eq)]
enum InGrid {
    No,
    /// 表格标题。单元格自己是表格时也记作标题。
    Title,
    /// 行标题（按列的矩阵里是列标题）。
    Row,
    Cell,
}

fn callout_offset(doc: &Document, topic: mm_model::TopicKey) -> Option<(f32, f32)> {
    doc.topic(topic)
        .and_then(crate::tidy::floating_position)
        .filter(|&(x, y)| x != 0.0 || y != 0.0)
}

pub(crate) fn arrange(
    doc: &Document,
    tree: &mut Tree,
    mut links: Vec<Link>,
    reuse: Option<Reuse>,
    measurer: &dyn crate::TextMeasurer,
) -> Arranged {
    links.clear();
    let n = tree.nodes.len();
    let mut structure = Structure::MindMap;
    let mut unsupported = None;
    if n == 0 {
        return Arranged {
            horizontal: Vec::new(),
            structure,
            unsupported,
            links: Vec::new(),
            table_cells: Vec::new(),
            solved: Solved::default(),
        };
    }

    // 每个主题是父主题的第几个可见子主题，以及前一个兄弟是谁。
    let mut ordinal = vec![0usize; n];
    let mut previous: Vec<Option<usize>> = vec![None; n];
    for kids in &tree.children {
        // 附属主题不参与序数（编号计数、交替分侧都只看普通子主题）。
        // 逐个累加，不为每个主题分配临时数组（十万主题时这一步原本要 4 ms）。
        let mut last = None;
        let mut i = 0;
        for &kid in kids {
            if tree.nodes[kid].aux.is_some() {
                continue;
            }
            ordinal[kid] = i;
            previous[kid] = last;
            last = Some(kid);
            i += 1;
        }
    }

    // 第一遍：每个主题属于哪个结构，是否整支左右翻转（flip）、上下翻转（flop），
    // 都是相对父主题的坐标系说的。
    let mut family = vec![Family::Logic; n];
    let mut flip = vec![false; n];
    let mut flop = vec![false; n];
    // 表格求解器定位的主题（矩阵主表头与内容、树型表格节点、网格子格）。
    let mut is_table_member = vec![false; n];
    // 嵌在分支里的矩阵（值为是否按行），以及主题在表格里的位置。
    let mut embedded: std::collections::HashMap<usize, bool> = Default::default();
    let mut in_grid = vec![InGrid::No; n];
    let mut matrix_extra = std::collections::HashMap::new();
    for index in 0..n {
        let class = doc
            .topic(tree.nodes[index].topic)
            .and_then(|t| t.structure.as_deref());
        // 嵌在分支里的表格只会排矩阵。树型表格、网格，以及位置由上级定死的矩阵
        // 显式报告降级，按继承结构展开内容。
        let mut parsed = class.and_then(parse);
        let mut collapsed = false;
        if index != 0
            && let Some((kind, Family::Table, _, _)) = parsed
        {
            let matrix = matches!(kind, Structure::Matrix | Structure::MatrixColumn);
            let free = tree.nodes[index].parent.is_none_or(|p| {
                in_grid[p] != InGrid::Title && family[p].forces(ordinal[index]).is_none()
            });
            // 折叠起来只剩标题，本来就没有格子可画，不算降级。
            collapsed = matrix && tree.nodes[index].hidden > 0;
            if matrix
                && !collapsed
                && free
                && tree.nodes[index].aux.is_none()
                && family[0] != Family::Table
                && crate::table::embeddable(doc, tree, index)
            {
                embedded.insert(index, kind == Structure::Matrix);
            } else {
                parsed = None;
            }
        }
        if index != 0
            && class == Some("org.xmind.ui.spreadsheet")
            && let Some(extra) = crate::table::matrix_balance_extra(doc, &tree.nodes[index])
        {
            let mut branch = index;
            while let Some(parent) = tree.nodes[branch].parent {
                if matches!(family[parent], Family::Map { .. }) {
                    *matrix_extra.entry(branch).or_insert(0.) += extra;
                    break;
                }
                branch = parent;
            }
        }
        if class.is_some() && parsed.is_none() && !collapsed && unsupported.is_none() {
            unsupported = class.map(str::to_string);
        }
        let up = tree.nodes[index].parent;
        let grid_parent = up
            .filter(|_| tree.nodes[index].aux.is_none())
            .map_or(InGrid::No, |p| in_grid[p]);
        if grid_parent == InGrid::Row {
            // 标签已经写在表头里（docs/format/05 §9.2）。
            in_grid[index] = InGrid::Cell;
            tree.nodes[index].labels.clear();
        }
        if embedded.contains_key(&index) {
            // 标题总在最上面：上级上下翻转了，这里就翻回来。
            family[index] = Family::Table;
            in_grid[index] = InGrid::Title;
            let mut at = up;
            while let Some(p) = at {
                flop[index] ^= flop[p];
                at = tree.nodes[p].parent;
            }
            continue;
        }
        if grid_parent == InGrid::Title {
            family[index] = Family::Table;
            in_grid[index] = InGrid::Row;
            continue;
        }
        match tree.nodes[index].parent {
            None => {
                if index != 0 {
                    // 独立分支没有指定结构时按锚点左右生长（docs/format/05 §0.5）。
                    if let Some((_, f, left, up)) = parsed {
                        family[index] = f;
                        flip[index] = left;
                        flop[index] = up;
                    } else {
                        flip[index] = doc
                            .topic(tree.nodes[index].topic)
                            .and_then(crate::tidy::floating_position)
                            .is_some_and(|(x, _)| x < 0.0);
                    }
                    continue;
                }
                let (s, f, left, up) = parsed.unwrap_or((
                    Structure::MindMap,
                    Family::Map {
                        unbalanced: false,
                        symmetric: false,
                        clockwise: true,
                    },
                    false,
                    false,
                ));
                structure = s;
                family[index] = f;
                flip[index] = left;
                flop[index] = up;
                if f == Family::Table {
                    is_table_member[index] = true;
                }
            }
            Some(parent) => {
                if let Some((f, left, up)) = family[parent].forces(ordinal[index]) {
                    family[index] = f;
                    flip[index] = left;
                    flop[index] = up;
                    continue;
                }
                // 表格族的后代由表格求解器定位：矩阵到孙主题（内容格成员），
                // 树型表格到全部后代，网格只到一级子格；更深的后代继承普通结构、
                // 按格内父主题的相对偏移排位（见 crate::table 的简化说明）。
                if family[parent] == Family::Table && in_grid[parent] == InGrid::No {
                    let member = match structure {
                        Structure::Matrix | Structure::MatrixColumn => tree.nodes[index].depth <= 2,
                        Structure::TreeTable
                        | Structure::TreeTableTop
                        | Structure::TreeTableRight
                        | Structure::TreeTableBottom => true,
                        Structure::Grid | Structure::GridBrainstorming => {
                            tree.nodes[index].depth <= 1
                        }
                        _ => false,
                    };
                    if member {
                        family[index] = Family::Table;
                        is_table_member[index] = true;
                        continue;
                    }
                }
                // 让普通分支也能使用水平时间轴，兄弟分支可以各排一条。其余中心结构仍沿用上级布局。
                let own = parsed.filter(|(_, f, _, _)| {
                    matches!(
                        class,
                        Some("org.xmind.ui.timeline.horizontal" | "ramo.radial")
                    ) || !matches!(
                        f,
                        Family::Map { .. }
                            | Family::Axis { .. }
                            | Family::SidedAxis
                            | Family::OneSidedAxis { .. }
                            | Family::FishHead
                    )
                });
                family[index] = own.map_or(family[parent].inherited(), |(_, f, _, _)| f);
                flip[index] =
                    !family[parent].decides_side() && own.is_some_and(|(_, _, left, _)| left);
            }
        }
    }

    // 矩阵格子里的主题不再挂标签：标签已经用作列名（docs/format/05 §9）。
    if matches!(structure, Structure::Matrix | Structure::MatrixColumn) {
        for (node, member) in tree.nodes.iter_mut().zip(&is_table_member) {
            if *member && node.depth == 2 {
                node.labels.clear();
            }
        }
    }

    let wraps = crate::boundaries::wraps(doc, &tree.nodes, &tree.children);

    // 没有反向分支、批注、外框或附属物时，后代均向外生长，列近边对齐量恒为零。
    let radial = |topic| {
        doc.topic(topic)
            .is_some_and(|topic| topic.structure.as_deref() == Some("ramo.radial"))
    };
    let mut horizontal = if !radial(tree.nodes[0].topic)
        && wraps.is_empty()
        && matches!(family[0], Family::Map { .. })
        && tree.nodes.iter().enumerate().all(|(i, node)| {
            node.note.is_none()
                && node.labels.is_empty()
                && node.aux.is_none()
                && !flip[i]
                && !flop[i]
                && (i == 0 || (node.parent.is_some() && family[i] == Family::Logic))
        }) {
        vec![Gap::default(); n]
    } else {
        Vec::new()
    };
    // 第二遍：子主题的偏移和每个分支的包围盒。
    // 只改了个别分支时（见 Reuse），只重算 redo 标记的主题，其余沿用上一次的结果。
    let reused = reuse.and_then(|r| reuse_plan(tree, r, family[0], horizontal.len()));
    let (mut offset, mut bounds, mut placed_on, redo) = match reused {
        Some((solved, old_horizontal, redo)) => {
            for i in 0..n {
                // 父主题不重算时，父主题替它定的偏移、翻转、列间距都照抄；
                // 父主题重算时保留第一遍的值，由父主题重新改写。
                if tree.nodes[i].parent.is_some_and(|p| !redo[p]) {
                    flip[i] = solved.flip[i];
                    flop[i] = solved.flop[i];
                    if let Some(gap) = horizontal.get_mut(i) {
                        *gap = old_horizontal[i];
                    }
                }
            }
            (solved.offset, solved.bounds, solved.placed_on, Some(redo))
        }
        None => (
            vec![(0.0f32, 0.0f32); n],
            vec![Bounds::default(); n],
            // 子主题在父主题的哪一边（翻转之前）。
            vec![Side::Center; n],
            None,
        ),
    };
    // 每个内嵌表格的格子，坐标以表格标题的中心为原点。
    let mut grids: Vec<(usize, Vec<crate::table::TableCell>)> = Vec::new();
    // 上下翻转的结构（鱼骨图下半边）里「底边」换了方向，仍按盒子中线对齐。
    let upright = family[0] != Family::FishHead && !flop.contains(&true);
    for index in (0..n).rev() {
        if redo.as_ref().is_some_and(|r| !r[index]) {
            continue;
        }
        // 嵌在分支里的表格就地排好，整个表格当作这个主题的分支盒。
        let grid = embedded.get(&index).map(|&by_row| {
            let boxes = |cell: usize| {
                let b = bounds[cell].turned(flip[cell], flop[cell]);
                Rect {
                    x: b.l,
                    y: b.t,
                    w: b.r - b.l,
                    h: b.b - b.t,
                }
            };
            let grid = crate::table::embed(doc, tree, index, by_row, measurer, &boxes);
            for &(k, spot) in &grid.spots {
                offset[k] = spot;
            }
            // 单元格的偏移和别的主题一样，相对它的父主题（行标题）记。
            for &(k, spot) in &grid.spots {
                if let Some(row) = tree.nodes[k].parent.filter(|&p| p != index) {
                    offset[k] = (spot.0 - offset[row].0, spot.1 - offset[row].1);
                }
            }
            grids.push((index, grid.cells));
            grid.outer
        });
        let node = &tree.nodes[index];
        let half = (node.rect.w / 2.0, node.rect.h / 2.0);
        if grid.is_none()
            && tree.children[index].is_empty()
            && node.note.is_none()
            && node.labels.is_empty()
        {
            bounds[index] = Bounds {
                l: -half.0,
                t: -half.1,
                r: half.0,
                b: half.1,
            };
            continue;
        }
        // 概要与标注不占普通子主题位次，位置由第三遍后的附属物规则计算。
        let kids: Vec<usize> = tree.children[index]
            .iter()
            .copied()
            // 表格里的主题已经排好了。
            .filter(|&k| tree.nodes[k].aux.is_none() && grid.is_none())
            .collect();
        let (table_major, minor) = spacing(&node.style);
        let class = node.style.line_class;
        let major = if node.style.parent_gap.is_none() && doubles_major(class) {
            table_major * 2.0
        } else {
            table_major
        };
        // 子主题的分支盒加上外框要占的空（docs/format/06 §3.2 的 outerPadding）。
        let own_family = family[index];
        let roomy = |b: Bounds, k: usize, flip: bool, flop: bool| {
            let mut b = b.turned(flip, flop);
            if let Some(wrap) = wraps.get(&k) {
                let [l, t, r, down] = wrap.margins(own_family.stacks_toward(flip));
                b.l -= l;
                b.t -= t;
                b.r += r;
                b.b += down;
            }
            b
        };
        let kid = |k: usize, flip: bool, flop: bool| Kid {
            half: (tree.nodes[k].rect.w / 2.0, tree.nodes[k].rect.h / 2.0),
            bounds: roomy(bounds[k], k, flip, flop),
            rise: if upright {
                tree.nodes[k].anchor_rise()
            } else {
                0.0
            },
        };
        let parent_rise = if upright { node.anchor_rise() } else { 0.0 };
        let align = doc
            .topic(node.topic)
            .map(|t| mm_style::compact::child_align(&t.extra))
            .unwrap_or_default();

        let mut placed: Vec<(usize, (f32, f32), Side)> = Vec::with_capacity(kids.len());
        match family[index] {
            Family::Map { .. } if radial(node.topic) => {
                // 用每个完整分支包围盒的外接圆定安全半径，避免相邻分支挤在一起。
                let count = kids.len().max(1) as f32;
                let radius = kids
                    .iter()
                    .map(|&c| {
                        let b = kid(c, false, flop[c]).bounds;
                        b.l.abs().max(b.r.abs()).hypot(b.t.abs().max(b.b.abs()))
                    })
                    .fold(0., f32::max);
                let mut ring = half.0.hypot(half.1) + radius + table_major;
                if kids.len() > 1 {
                    ring = ring.max((radius + minor / 2.) / (std::f32::consts::PI / count).sin());
                }
                for (order, &c) in kids.iter().enumerate() {
                    let angle = std::f32::consts::TAU * order as f32 / count;
                    let (y, x) = angle.sin_cos();
                    flip[c] = x < -0.00001;
                    let side = if flip[c] { Side::Left } else { Side::Right };
                    placed.push((c, (ring * x, ring * y), side));
                }
            }
            Family::Map {
                unbalanced,
                symmetric,
                clockwise,
            } => {
                let heights: Vec<f32> = kids
                    .iter()
                    .map(|&k| {
                        bounds[k].b - bounds[k].t + matrix_extra.get(&k).copied().unwrap_or(0.)
                    })
                    .collect();
                let fixed = if unbalanced {
                    right_number(doc, node.topic)
                } else {
                    None
                };
                let cuts = doc
                    .topic(node.topic)
                    .map(|t| {
                        group_cuts(&t.extra, kids.len(), |range| {
                            crate::only::shown_range(doc, &tree.nodes, index, &kids, range)
                        })
                    })
                    .unwrap_or_else(|| vec![false; kids.len() + 1]);
                // k 是前段分支的个数。顺时针时前段在右、后段在左；逆时针互为镜像，
                // 平衡模式直接取两侧互换（前 n−k 个在左）。right-number（文件里的
                // 右侧主分支数）在两种方向下都表示画面右侧的分支个数：逆时针时
                // 右侧是后段，所以前段个数 = 总数 − right-number。
                let k = if let Some(fixed) = fixed {
                    let m = (fixed..=kids.len())
                        .find(|&i| !cuts[i])
                        .unwrap_or(fixed.min(kids.len()));
                    if clockwise {
                        m
                    } else {
                        kids.len().saturating_sub(m)
                    }
                } else {
                    let balanced = right_count(&heights, minor, &cuts);
                    if clockwise {
                        balanced
                    } else {
                        kids.len() - balanced
                    }
                };
                let (first_side, second_side) = if clockwise {
                    (Side::Right, Side::Left)
                } else {
                    (Side::Left, Side::Right)
                };
                // 绕向：右上→右下→左下→左上为顺时针。镜像后同侧分支的堆叠方向翻转。
                for (part, side) in [(&kids[..k], first_side), (&kids[k..], second_side)] {
                    let secondary = if (side == Side::Right) == clockwise {
                        Side::Down
                    } else {
                        Side::Up
                    };
                    let left = side == Side::Left;
                    let items: Vec<Kid> = part.iter().map(|&c| kid(c, left, flop[c])).collect();
                    let (spots, gap) = column_with_gap(
                        half,
                        &items,
                        &Column {
                            primary: side,
                            secondary,
                            // 中心主题的间距不随线型翻倍。
                            major: table_major,
                            minor,
                            min_baseline: if symmetric { 0.0 } else { 130.0 },
                            parent_rise,
                            snap: Some(if node.style.kind == Kind::Central {
                                50.0
                            } else {
                                25.0
                            }),
                            branch_edge: false,
                            outward: pushes_outward(class),
                            align,
                        },
                    );
                    for (&c, spot) in part.iter().zip(spots) {
                        if !horizontal.is_empty() {
                            horizontal[c] = gap;
                        }
                        flip[c] = left;
                        placed.push((c, spot, side));
                    }
                }
            }
            Family::Logic | Family::Brace | Family::Org { .. } | Family::Table => {
                let (primary, secondary) = match family[index] {
                    Family::Org { up: true } => (Side::Up, Side::Right),
                    Family::Org { up: false } => (Side::Down, Side::Right),
                    _ => (Side::Right, Side::Down),
                };
                let brace = family[index] == Family::Brace;
                // 表格定位主题自己由求解器摆放（offset 不用），但它的非表格后代
                // 按普通 logic 列排开，格内分支由此成形。
                let items: Vec<Kid> = kids
                    .iter()
                    .map(|&c| {
                        let item = kid(c, flip[c], flop[c]);
                        // 括号图按盒子中线对齐（docs/format/05 §4）。
                        Kid {
                            rise: if brace { 0.0 } else { item.rise },
                            ..item
                        }
                    })
                    .collect();
                let (spots, gap) = column_with_gap(
                    half,
                    &items,
                    &Column {
                        primary,
                        secondary,
                        major: if brace {
                            table_major + BRACE_GAP
                        } else {
                            major
                        },
                        minor,
                        min_baseline: 0.0,
                        parent_rise: if brace { 0.0 } else { parent_rise },
                        snap: (!brace).then_some(15.0),
                        branch_edge: brace,
                        outward: !brace && pushes_outward(class),
                        align,
                    },
                );
                for (&c, spot) in kids.iter().zip(spots) {
                    if !horizontal.is_empty() {
                        horizontal[c] = gap;
                    }
                    placed.push((c, spot, primary));
                }
            }
            Family::Tree {
                up,
                aligned,
                reverse,
            } => {
                let dir = if up { Side::Up } else { Side::Down };
                let trunk = if aligned { -half.0 } else { 0.0 };
                let mut order = kids.clone();
                if reverse {
                    order.reverse();
                }
                let items: Vec<Kid> = order.iter().map(|&c| kid(c, flip[c], flop[c])).collect();
                let indent = trunk
                    + table_major
                    + items
                        .iter()
                        .map(|k| -k.half.0 - k.bounds.l)
                        .fold(0.0f32, f32::max);
                let mut cursor = half.1 + table_major;
                for (&c, item) in order.iter().zip(&items) {
                    let (near, far) = item.bounds.along(dir);
                    let s = cursor - near;
                    cursor += far - near + minor;
                    placed.push((c, (indent + item.half.0, s * unit(dir).1), Side::Right));
                }
            }
            Family::Sided { up } => {
                let dir = if up { Side::Up } else { Side::Down };
                let start = half.1 + table_major;
                // 下标 0 是右侧，1 是左侧。
                let mut branch_floor = [start; 2];
                let mut node_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let left = side == 1;
                    flip[c] = left;
                    let item = kid(c, left, flop[c]);
                    let (near, far) = item.bounds.along(dir);
                    let s = (branch_floor[side] - near).max(node_floor[side] + item.half.1);
                    branch_floor[side] = s + far + minor;
                    node_floor[1 - side] = s + minor;
                    let reach = if left {
                        item.bounds.r - item.half.0
                    } else {
                        -item.half.0 - item.bounds.l
                    };
                    let x = table_major + reach.max(0.0) + item.half.0;
                    placed.push((
                        c,
                        (if left { -x } else { x }, s * unit(dir).1),
                        if left { Side::Left } else { Side::Right },
                    ));
                }
            }
            Family::Axis {
                vertical: false, ..
            } => {
                // 上下各一条跑道：两侧的子树可以沿轴穿插，轴上的主题本身依次排开。
                let start = half.0 + AXIS_GAP;
                let mut lane = [start; 2];
                let mut node_floor = start;
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let item = kid(c, flip[c], flop[c]);
                    let x = (lane[side] - item.bounds.l).max(node_floor + item.half.0);
                    lane[side] = x + item.bounds.r + AXIS_GAP;
                    node_floor = x + item.half.0 + AXIS_GAP;
                    lane[1 - side] = lane[1 - side].max(node_floor);
                    placed.push((c, (x, 0.0), Side::Right));
                }
            }
            Family::Axis { vertical: true, .. } => {
                let mut floor = half.1 + AXIS_GAP;
                for (i, &c) in kids.iter().enumerate() {
                    let item = kid(c, flip[c], flop[c]);
                    // 第一个按主题盒留间距，之后按分支盒堆叠。
                    let near = if i == 0 { -item.half.1 } else { item.bounds.t };
                    let y = floor - near;
                    floor = y + item.bounds.b + AXIS_GAP;
                    placed.push((c, (0.0, y), Side::Down));
                }
            }
            Family::SidedAxis => {
                // 和两侧交替的竖直时间轴一样，只是转了 90 度。第一个在上。
                let gap = table_major / 2.0;
                let start = half.0 + gap;
                let mut branch_floor = [start; 2];
                let mut node_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let above = side == 0;
                    let item = kid(c, flip[c], flop[c]);
                    let x =
                        (branch_floor[side] - item.bounds.l).max(node_floor[side] + item.half.0);
                    branch_floor[side] = x + item.bounds.r + minor;
                    node_floor[1 - side] = x + minor;
                    let reach = if above {
                        item.bounds.b - item.half.1
                    } else {
                        -item.half.1 - item.bounds.t
                    };
                    let y = gap + reach.max(0.0) + item.half.1;
                    placed.push((
                        c,
                        (x, if above { -y } else { y }),
                        if above { Side::Up } else { Side::Down },
                    ));
                }
            }
            Family::OneSidedAxis { above } => {
                // 离轴排布：所有轴上主题的中心都压在轴线上（垂直偏移为 0），
                // 沿轴依次排开，相邻主题按「分支盒不重叠」让位。子主题的子树由
                // forces() 统一挂向同一侧（见 Family::OneSidedAxis 的注释）。
                let start = half.0 + AXIS_GAP;
                let mut floor = start;
                for &c in kids.iter() {
                    let item = kid(c, flip[c], flop[c]);
                    let x = floor - item.bounds.l;
                    floor = x + item.bounds.r + AXIS_GAP;
                    placed.push((c, (x, 0.0), if above { Side::Up } else { Side::Down }));
                }
            }
            Family::FishHead => {
                // 关节是大骨和脊线相交的点。每侧记两个下限：分支盒的和关节的。
                let start = half.0 + table_major;
                let mut branch_floor = [start; 2];
                let mut joint_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let below = side == 1;
                    flop[c] = below;
                    let item = kid(c, flip[c], below);
                    let away = if below { Side::Down } else { Side::Up };
                    // 分支盒、主题盒朝脊线的边离锚点多远。
                    let branch_reach = -item.bounds.along(away).0;
                    let rise = table_major + branch_reach - item.half.1;
                    let lean = BONE_SLOPE * rise;
                    let joint = joint_floor[side].max(branch_floor[side] - lean - item.bounds.l);
                    let x = joint + lean;
                    branch_floor[side] = x + item.bounds.r + minor;
                    joint_floor[side] = branch_floor[side];
                    joint_floor[1 - side] = joint_floor[1 - side].max(joint + minor);
                    let y = table_major + branch_reach;
                    placed.push((c, (x, if below { y } else { -y }), Side::Right));
                }
            }
            Family::Bone => {
                // 按在脊线上方的大骨算：子主题排在它下方，越往下越靠近鱼头。
                let mut depth = table_major;
                for &c in &kids {
                    let item = kid(c, flip[c], flop[c]);
                    let y = half.1 + depth - item.bounds.t;
                    let bone_x = -BONE_SLOPE * (y - half.1);
                    placed.push((c, (bone_x + table_major - item.bounds.l, y), Side::Right));
                    depth += item.bounds.b - item.bounds.t + minor;
                }
            }
        }

        let mut own = Bounds {
            l: -half.0,
            t: -half.1,
            r: half.0,
            b: half.1,
        };
        // 标签和笔记卡片不改变分支锚点，但相邻子树必须为它们留位。
        for r in node
            .labels
            .iter()
            .map(|(_, r)| r)
            .chain(node.note.as_ref().map(|n| &n.rect))
        {
            own.b = own.b.max(r.bottom() - half.1);
            own.r = own.r.max(r.right() - half.0);
        }
        if let Some(outer) = grid {
            own = Bounds {
                l: outer.x,
                t: outer.y,
                r: outer.right(),
                b: outer.bottom(),
            };
        }
        for (c, spot, side) in placed {
            offset[c] = spot;
            placed_on[c] = side;
            own.include(roomy(bounds[c], c, flip[c], flop[c]), spot.0, spot.1);
        }
        // 没有 position 的标注默认放在父主题正上方、间隔 5，多个依次向上叠放。
        // 把这块位置算进分支盒，相邻分支就会让出空间，标注不必被推到远处、
        // 拉出穿过别的主题的长引线。原版用 marginsForChildTopicById 给子分支留边，
        // 推断与此相当，未经原版确认（见 docs/format/06-主题盒子排版.md §5 第 7 条）。
        let mut top = -half.1;
        for &c in &tree.children[index] {
            if tree.nodes[c].aux.as_deref() != Some("callout") {
                continue;
            }
            let h = tree.nodes[c].rect.h;
            match callout_offset(doc, tree.nodes[c].topic) {
                None => {
                    let center = top - 5.0 - h / 2.0;
                    own.include(bounds[c], 0.0, center);
                    top = center - h / 2.0;
                }
                // 指定了偏移的标注按偏移留位；和父主题相交时按 §3.4 推到上方或下方。
                Some((px, py)) => {
                    let clear = half.1 + 5.0 + h / 2.0;
                    let cy = if py.abs() >= clear {
                        py
                    } else if py < 0.0 {
                        -clear
                    } else {
                        clear
                    };
                    own.include(bounds[c], px, cy);
                }
            }
        }
        bounds[index] = own;
    }

    // 表格族：第二遍的分支盒尺寸喂给求解器，把格内主题的锚点直接写到
    // 画布坐标（表格只用在画布根上，没有翻转坐标系），第三遍的后代按它累加。
    let mut table_anchor: Vec<Option<(f32, f32)>> = vec![None; n];
    let mut table_cells = Vec::new();
    if family[0] == Family::Table
        && let Some(plan) = crate::table::plan(
            doc,
            tree,
            &|i| {
                let b = bounds[i].turned(flip[i], flop[i]);
                Rect {
                    x: b.l,
                    y: b.t,
                    w: b.r - b.l,
                    h: b.b - b.t,
                }
            },
            structure,
        )
    {
        for (index, rect) in plan.rects {
            table_anchor[index] = Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        }
        table_cells = plan.cells;
    }

    // 第三遍：画布坐标。中心主题的锚点在原点。
    let mut anchor = vec![(0.0f32, 0.0f32); n];
    let mut flipped = vec![false; n];
    let mut flopped = vec![false; n];
    let mut route = vec![Route::Side; n];
    for index in 0..n {
        if let Some(parent) = tree.nodes[index].parent {
            // 内嵌表格里面不跟着外面翻转，列总是从左往右读。
            let inside = tree.nodes[index].aux.is_none()
                && matches!(in_grid[parent], InGrid::Title | InGrid::Row);
            let turn = (!inside && flipped[parent], !inside && flopped[parent]);
            flipped[index] = turn.0 ^ flip[index];
            flopped[index] = turn.1 ^ flop[index];
            if inside {
                let (dx, dy) = offset[index];
                anchor[index] = (anchor[parent].0 + dx, anchor[parent].1 + dy);
                placed_on[index] = Side::Right;
            } else if family[index] != Family::Table || in_grid[index] == InGrid::Title {
                let (dx, dy) = offset[index];
                let dx = if flipped[parent] { -dx } else { dx };
                let dy = if flopped[parent] { -dy } else { dy };
                anchor[index] = (anchor[parent].0 + dx, anchor[parent].1 + dy);
            }
            // 表格定位主题没有排位偏移：锚点已由表格求解器直接写好（见上）。
            tree.nodes[index].side = turned(placed_on[index], turn.0, turn.1);
            route[index] = match family[parent] {
                Family::Map { .. } => Route::Radial,
                Family::Logic => Route::Side,
                Family::Brace => Route::Brace,
                Family::Org { .. } => Route::Vertical,
                Family::Tree { .. } | Family::Sided { .. } => Route::Trunk,
                Family::Axis {
                    vertical: false, ..
                } => Route::AxisH,
                Family::Axis { vertical: true, .. } => Route::AxisV,
                Family::SidedAxis => Route::Hang,
                Family::OneSidedAxis { .. } => Route::AxisH,
                Family::Table => Route::Side,
                Family::FishHead => Route::Bone,
                Family::Bone => Route::Rib,
            };
        } else {
            flipped[index] = flip[index];
            flopped[index] = flop[index];
            if index != 0
                && let Some(pos) = doc
                    .topic(tree.nodes[index].topic)
                    .and_then(crate::tidy::floating_position)
            {
                anchor[index] = pos;
            }
        }
        let own = match family[index] {
            Family::Org { up: true }
            | Family::Tree { up: true, .. }
            | Family::Sided { up: true } => Side::Up,
            Family::Org { .. }
            | Family::Tree { .. }
            | Family::Sided { .. }
            | Family::Bone
            | Family::Axis { vertical: true, .. } => Side::Down,
            _ => Side::Right,
        };
        let node = &mut tree.nodes[index];
        node.grow = turned(own, flipped[index], flopped[index]);
        node.horizontal_order = match family[index] {
            Family::Org { .. }
            | Family::Axis {
                vertical: false, ..
            }
            | Family::SidedAxis
            | Family::OneSidedAxis { .. }
            | Family::FishHead => Some(turned(Side::Right, flipped[index], false)),
            _ => None,
        };

        if let Some((ax, ay)) = table_anchor[index] {
            anchor[index] = (ax, ay);
        }
        node.rect.x = anchor[index].0 - node.rect.w / 2.0;
        node.rect.y = anchor[index].1 - node.rect.h / 2.0;
    }

    free_main_branches(doc, tree, &family, &mut anchor);
    separate_floating_branches(doc, tree, &mut anchor);

    // 概要与标注的后处理（docs/format/06 §3.3、§3.4）：
    // 位置依赖普通主题的排布结果，所以在第三遍后统一改写。
    // 附属主题的子树随它一起平移。
    let mut aux_links: Vec<(usize, Connector, crate::Color, f32, LinePattern)> = Vec::new();
    for index in 0..n {
        let Some(kind) = tree.nodes[index].aux.clone() else {
            continue;
        };
        let Some(parent) = tree.nodes[index].parent else {
            continue;
        };
        let end_index = index
            + 1
            + tree.nodes[index + 1..]
                .iter()
                .take_while(|n| n.depth > tree.nodes[index].depth)
                .count();
        let visible = &tree.children[parent];
        // 概要条目自己的样式（style.summary.shape / style.summary.line 写在
        // summaries[] 条目上，不在概要主题上）。
        let summary_entry = (kind == "summary")
            .then(|| {
                let topic_id = doc.topic(tree.nodes[index].topic)?.id.clone();
                doc.topic(tree.nodes[parent].topic)?
                    .extra
                    .get("summaries")?
                    .as_array()?
                    .iter()
                    .find(|e| e.get("topicId").and_then(|v| v.as_str()) == Some(&*topic_id))
                    .cloned()
            })
            .flatten();
        let summary_look = summary_entry
            .as_ref()
            .and_then(|e| {
                let sheet = doc.sheet_of(tree.nodes[0].topic)?;
                Some(mm_style::Elements::new(doc, sheet)?.style("summary", e))
            })
            .unwrap_or_default();
        let range = if kind == "summary" {
            // 范围 = summaries 条目里 range "(start,end)" 按父主题子主题序数。
            summary_entry
                .as_ref()
                .and_then(|e| e.get("range").and_then(|v| v.as_str()).map(str::to_string))
                .and_then(|range| {
                    let inner = range.trim_matches(|c| c == '(' || c == ')');
                    let (a, b) = inner.split_once(',')?;
                    Some((
                        a.trim().parse::<usize>().ok()?,
                        b.trim().parse::<usize>().ok()?,
                    ))
                })
                .filter(|(start, end)| start <= end)
                .and_then(|range| {
                    crate::only::shown_range(doc, &tree.nodes, parent, visible, range)
                })
                .filter(|&(start, end)| {
                    start <= end
                        && start < visible.len()
                        && tree.nodes[visible[start]].aux.is_none()
                })
        } else {
            None
        };
        let (dx, dy, connector) = match range {
            Some((start, end)) => {
                let end = end.min(visible.len() - 1);
                let members = &visible[start..=end.max(start).min(visible.len() - 1)];
                let (mut top, mut bottom) = (f32::MAX, f32::MIN);
                let (mut left, mut right) = (f32::MAX, f32::MIN);
                // 范围包住被概要主题的整棵可见分支（与导出层 range_union 一致），
                // 否则概要会压到被概要主题的子孙上。显式栈遍历。
                // 被外框框住的部分左右再加上外框占的宽度，括号画在外框外面。
                let mut stack: Vec<(usize, f32)> = members.iter().map(|&m| (m, 0.0)).collect();
                while let Some((m, outer)) = stack.pop() {
                    let pad = outer + wraps.get(&m).map_or(0.0, |w| w.pad);
                    let r = tree.nodes[m].occupied();
                    top = top.min(r.y);
                    bottom = bottom.max(r.bottom());
                    left = left.min(r.x - pad);
                    right = right.max(r.right() + pad);
                    stack.extend(tree.children[m].iter().map(|&c| (c, pad)));
                }
                // 朝向按被概要主题实际所在的一侧判断，不能看父主题的 grow：
                // 导图根主题的 grow 恒为右，左半边的主分支也会被概要。
                // 只区分左右；上下生长结构（组织结构图等）仍按右侧放置，
                // 原版在这些结构里的概要位置未经原版确认。
                let leftward = members
                    .first()
                    .is_some_and(|&m| tree.nodes[m].side == Side::Left);
                // 概要的子树要向范围外生长。以概要锚点为轴镜像，连线稍后统一生成。
                if matches!(tree.nodes[index].grow, Side::Left | Side::Right)
                    && (tree.nodes[index].grow == Side::Left) != leftward
                {
                    let axis = anchor[index].0;
                    // 表格整个平移过去，里面的列不镜像。
                    let mut table: Option<(usize, f32)> = None;
                    for i in index..end_index {
                        let n = &mut tree.nodes[i];
                        table = table.filter(|&(depth, _)| n.depth > depth);
                        if let Some((_, shift)) = table {
                            anchor[i].0 += shift;
                            n.rect.x += shift;
                            continue;
                        }
                        if in_grid[i] == InGrid::Title {
                            table = Some((n.depth, 2. * (axis - anchor[i].0)));
                        }
                        n.grow = turned(n.grow, true, false);
                        n.side = turned(n.side, true, false);
                        n.horizontal_order = n.horizontal_order.map(|s| turned(s, true, false));
                        flipped[i] = !flipped[i];
                        anchor[i].0 = 2. * axis - anchor[i].0;
                        n.rect.x = anchor[i].0 - n.rect.w / 2.;
                    }
                }
                // 括号与参考位置（规范坐标向右生长，向左时镜像；lw 取概要线宽，最小 1）。
                let lw = summary_look
                    .line_width
                    .unwrap_or(tree.nodes[index].style.line_width)
                    .max(1.0);
                let ref_y = (top - 2.0 - lw / 2.0 + bottom + 2.0 + lw / 2.0) / 2.0;
                let rect = tree.nodes[index].rect;
                // 概要主题分支盒靠范围一侧的边 = 参考 x：用节点盒近似（简化，见文件头注释）。
                // 括线：范围外缘竖线 + 尖端横线（angle 形状的简化路径）。
                let (target_x, brace_x, tip_x) = if leftward {
                    let ref_x = left - 2.5 * lw - 40.0;
                    let brace_x = left - 9.0 - lw / 2.0;
                    (ref_x - rect.w, brace_x, brace_x - lw - 22.0 - lw)
                } else {
                    let ref_x = right + 2.5 * lw + 40.0;
                    let brace_x = right + 9.0 + lw / 2.0;
                    (ref_x, brace_x, brace_x + lw + 22.0 + lw)
                };
                let mut target = (target_x, ref_y - rect.h / 2.0);
                // 多组概要和相邻分支可能占用同一高度。按水平方向依次避开，
                // 未定位的后续概要不参与碰撞。
                let mut area = tree.nodes[index..end_index]
                    .iter()
                    .map(Placed::occupied)
                    .reduce(|a, b| a.union(&b))
                    .unwrap_or(rect);
                area.x += target.0 - rect.x;
                area.y += target.1 - rect.y;
                let mut obstacles: Vec<_> = tree
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(i, n)| *i < index || (*i >= end_index && n.aux.is_none()))
                    .map(|(_, n)| n.occupied())
                    .filter(|r| r.y < area.bottom() && r.bottom() > area.y)
                    .collect();
                obstacles.sort_by(|a, b| {
                    if leftward {
                        b.right().total_cmp(&a.right())
                    } else {
                        a.x.total_cmp(&b.x)
                    }
                });
                for r in obstacles {
                    if area.intersects(&r) {
                        let dx = if leftward {
                            r.x - area.right() - 8.
                        } else {
                            r.right() - area.x + 8.
                        };
                        target.0 += dx;
                        area.x += dx;
                    }
                }
                let connector = summary_brace(
                    summary_look.shape_name(),
                    brace_x,
                    tip_x,
                    top - 2. - lw / 2.,
                    bottom + 2. + lw / 2.,
                    ref_y,
                );
                (target.0 - rect.x, target.1 - rect.y, Some(connector))
            }
            None => {
                // 缺少对应范围的概要仍须可见，借用标注的避让，不绘制虚构的括号或引线。
                // 标注：position 是相对父锚点的偏移，缺省放父节点正上方、
                // 水平居中、间隔 5；与父节点及可见后代的外盒碰撞时推开 5。
                let parent_rect = tree.nodes[parent].rect;
                let rect = tree.nodes[index].rect;
                let explicit = callout_offset(doc, tree.nodes[index].topic);
                let (mut tx, mut ty) = match explicit {
                    Some((px, py)) => (
                        parent_rect.x + parent_rect.w / 2.0 + px - rect.w / 2.0,
                        parent_rect.y + parent_rect.h / 2.0 + py - rect.h / 2.0,
                    ),
                    None => (
                        parent_rect.x + (parent_rect.w - rect.w) / 2.0,
                        parent_rect.y - rect.h - 5.0,
                    ),
                };
                // 防重叠：对所有已排好的普通主题外盒（不含标注自己与其子树）。
                // 先前已定位的标注也是障碍（aux 节点的 rect 此时已是最终坐标），
                // 否则同父多个标注会叠在同一默认位置。
                let area = tree.nodes[index..end_index]
                    .iter()
                    .map(Placed::occupied)
                    .reduce(|a, b| a.union(&b))
                    .unwrap_or(rect);
                let footprint = |x: f32, y: f32| Rect {
                    x: x + (area.x - rect.x),
                    y: y + (area.y - rect.y),
                    ..area
                };
                let mut guard = 0;
                'outer: loop {
                    guard += 1;
                    if guard > 64 {
                        break;
                    }
                    let me = footprint(tx, ty);
                    for (j, other) in tree.nodes.iter().enumerate() {
                        if (index..end_index).contains(&j) {
                            continue;
                        }
                        // 概要/标注等尚未处理的 aux 节点仍是初始位置，不能当障碍；
                        // 但已处理过的（j < index，rect 已被本轮平移到位）必须避让。
                        if other.aux.is_some() && j >= index {
                            continue;
                        }
                        if me.intersects(&other.occupied()) {
                            let above = ty + rect.h / 2.0 < parent_rect.y + parent_rect.h / 2.0;
                            if above || explicit.is_none() {
                                ty += other.occupied().y - me.bottom() - 5.0;
                            } else {
                                ty += other.occupied().bottom() - me.y + 5.0;
                            }
                            continue 'outer;
                        }
                    }
                    break;
                }
                let above = ty + rect.h / 2. < parent_rect.center_y();
                // 密排的兄弟主题会挡住竖直引线，优先改从父主题外侧水平引出。
                // 空间足够时保持原始位置和默认的上方引线。
                let from_x = tx + rect.w * 0.5;
                let to_x = parent_rect.x + parent_rect.w * 0.5;
                let corridor = Rect {
                    x: from_x.min(to_x) - 1.,
                    y: ty.min(parent_rect.y),
                    w: (from_x - to_x).abs() + 2.,
                    h: (ty + rect.h).max(parent_rect.bottom()) - ty.min(parent_rect.y),
                };
                let clear = |r: Rect| {
                    !tree.nodes.iter().enumerate().any(|(j, other)| {
                        j != parent
                            && !(index..end_index).contains(&j)
                            && (j < index || other.aux.is_none())
                            && other.parent != Some(index)
                            && r.intersects(&other.occupied())
                    })
                };
                let mut side = None;
                if !clear(corridor) {
                    let right = tree.nodes[parent].side != Side::Left;
                    for toward_right in [right, !right] {
                        let slot = Rect {
                            x: if toward_right {
                                parent_rect.right()
                            } else {
                                parent_rect.x - rect.w - 12.
                            },
                            y: parent_rect.center_y() - rect.h * 0.5,
                            w: rect.w + 12.,
                            h: rect.h,
                        };
                        let x = slot.x + if toward_right { 12. } else { 0. };
                        let candidate = footprint(x, slot.y);
                        if clear(slot) && clear(candidate) && !candidate.intersects(&parent_rect) {
                            tx = x;
                            ty = slot.y;
                            let ends = if toward_right {
                                (tx, parent_rect.right())
                            } else {
                                (tx + rect.w, parent_rect.x)
                            };
                            side = Some(vec![
                                (ends.0, parent_rect.center_y()),
                                (ends.1, parent_rect.center_y()),
                            ]);
                            break;
                        }
                    }
                }
                let connector = Connector::Polyline {
                    points: side.unwrap_or_else(|| {
                        // 父主题中心在标注左右两侧之外时，从标注靠近父主题的侧边中点引出，
                        // 免得引线贴着标注自己的底边或顶边穿进框内。
                        let to_x = parent_rect.x + parent_rect.w / 2.0;
                        let start = if to_x < tx {
                            (tx, ty + rect.h / 2.0)
                        } else if to_x > tx + rect.w {
                            (tx + rect.w, ty + rect.h / 2.0)
                        } else {
                            (tx + rect.w / 2.0, if above { ty + rect.h } else { ty })
                        };
                        vec![
                            start,
                            (
                                parent_rect.x + parent_rect.w / 2.0,
                                if above {
                                    parent_rect.y
                                } else {
                                    parent_rect.bottom()
                                },
                            ),
                        ]
                    }),
                    rounded: false,
                };
                (
                    tx - rect.x,
                    ty - rect.y,
                    (kind != "summary").then_some(connector),
                )
            }
        };
        if dx.abs() > 0.001 || dy.abs() > 0.001 {
            // 平移附属主题与其全部后代（显式栈）。
            let mut stack = vec![index];
            while let Some(m) = stack.pop() {
                tree.nodes[m].rect.x += dx;
                tree.nodes[m].rect.y += dy;
                for &c in &tree.children[m] {
                    stack.push(c);
                }
            }
        }
        if let Some(shape) = connector {
            let style = &tree.nodes[index].style;
            aux_links.push((
                index,
                if summary_look.sketch {
                    shape.sketched(index as u32)
                } else {
                    shape
                },
                summary_look.line_color.unwrap_or(style.line_color),
                summary_look.line_width.unwrap_or(style.line_width).max(1.0),
                summary_look.line_pattern.unwrap_or(LinePattern::Solid),
            ));
        }
    }

    links.reserve(n.saturating_sub(1));
    for (index, &route) in route.iter().enumerate().skip(1) {
        let Some(parent) = tree.nodes[index].parent else {
            continue;
        };
        // 表格内部（两端都由求解器定位）不画连线；格内主题的子树连线保留。
        if (is_table_member[index] && is_table_member[parent])
            || matches!(in_grid[parent], InGrid::Title | InGrid::Row)
        {
            continue;
        }
        // 附属主题的引导线/括线由后处理单独生成。
        if tree.nodes[index].aux.is_some() {
            continue;
        }
        let aligned = matches!(family[parent], Family::Tree { aligned: true, .. });
        let siblings = &tree.children[parent];
        let shape = link_shape(
            &tree.nodes[parent],
            &tree.nodes[previous[index].unwrap_or(parent)],
            &tree.nodes[index],
            route,
            aligned,
            siblings.first() == Some(&index),
            siblings.last() == Some(&index),
        );
        if let Some(shape) = shape {
            let style = &tree.nodes[index].style;
            links.push(Link {
                node: index,
                color: style.line_color,
                width: style.line_width,
                pattern: style.line_pattern,
                shape: if style.line_sketch {
                    shape.sketched(index as u32)
                } else {
                    shape
                },
            });
        }
    }
    // 侧挂时间轴的底线、鱼骨图的脊线：从主题画到它整个分支的尽头。
    for index in 0..n {
        if !matches!(family[index], Family::SidedAxis | Family::FishHead) {
            continue;
        }
        let Some(&last) = tree.children[index].last() else {
            continue;
        };
        let rect = tree.nodes[index].rect;
        let (from, to) = if flipped[index] {
            (rect.x, anchor[index].0 - bounds[index].r)
        } else {
            (rect.right(), anchor[index].0 + bounds[index].r)
        };
        let style = &tree.nodes[last].style;
        links.push(Link {
            node: last,
            color: style.line_color,
            width: style.line_width,
            pattern: style.line_pattern,
            shape: Connector::Polyline {
                points: vec![(from, rect.center_y()), (to, rect.center_y())],
                rounded: false,
            },
        });
    }

    for (node, shape, color, width, pattern) in aux_links {
        // 概要、标注这类附属连线不跟随分支线样式；概要条目自己写了线型时按它画。
        links.push(Link {
            node,
            color,
            width,
            pattern,
            shape,
        });
    }

    // 先画外层的表格，再画单元格里的表格。
    grids.sort_by_key(|(title, _)| *title);
    for (title, cells) in grids {
        let rect = tree.nodes[title].rect;
        let center = (rect.x + rect.w / 2.0, rect.center_y());
        table_cells.extend(cells.into_iter().map(|mut cell| {
            cell.rect.x += center.0;
            cell.rect.y += center.1;
            cell
        }));
    }

    Arranged {
        horizontal,
        structure,
        unsupported,
        links,
        table_cells,
        solved: Solved {
            offset,
            bounds,
            placed_on,
            flip,
            flop,
        },
    }
}

/// 检查上一次的结果还能不能沿用，能的话标出要重算的主题：
/// `dirty` 每一项的整棵子树（先序下标连续）和它的全部祖先。
fn reuse_plan(
    tree: &Tree,
    reuse: Reuse,
    root_family: Family,
    horizontal_len: usize,
) -> Option<(Solved, Vec<Gap>, Vec<bool>)> {
    let n = tree.nodes.len();
    let Reuse {
        solved,
        horizontal,
        dirty,
    } = reuse;
    // 表格由求解器整体摆放；列间距记不记要和上一次一致才能照抄。
    if solved.len() != n || root_family == Family::Table || horizontal.len() != horizontal_len {
        return None;
    }
    let mut redo = vec![false; n];
    for &d in &dirty {
        let depth = tree.nodes.get(d)?.depth;
        let end = d
            + 1
            + tree.nodes[d + 1..]
                .iter()
                .take_while(|x| x.depth > depth)
                .count();
        redo[d..end].fill(true);
        let mut up = tree.nodes[d].parent;
        while let Some(p) = up {
            redo[p] = true;
            up = tree.nodes[p].parent;
        }
    }
    Some((solved, horizontal, redo))
}

/// 高度未变，左右分配、纵坐标及列间距都不变。沿先序从精确中心重建横坐标。
pub(crate) fn reflow_width(nodes: &mut [Placed], links: &mut [Link], gaps: &[Gap]) -> Option<()> {
    let mut centers = vec![0.0; nodes.len()];
    nodes[0].rect.x = -nodes[0].rect.w / 2.0;
    for i in 1..nodes.len() {
        let p = nodes[i].parent?;
        let half = nodes[i].rect.w / 2.0;
        let dx = nodes[p].rect.w / 2.0 + gaps[i].major + gaps[i].push + half;
        centers[i] = centers[p] + if nodes[i].side == Side::Left { -dx } else { dx };
        nodes[i].rect.x = centers[i] - half;
        let route = if p == 0 { Route::Radial } else { Route::Side };
        let shape = link_shape(&nodes[p], &nodes[p], &nodes[i], route, false, false, false)?;
        links.get_mut(i - 1)?.shape = if nodes[i].style.line_sketch {
            shape.sketched(i as u32)
        } else {
            shape
        };
    }
    Some(())
}

/// 各版本的量字与分支间距不同，导入的自由分支可能压住主树。
/// 只有它的可见主题确实碰撞才整体挪到最近一侧。画布明确开启层叠时保留手工堆叠。
/// 调整只影响本次布局，不写回文件中的 position。
/// 主分支自由定位（docs/format/05 §1.3）：画布 topicPositioning 为 "free" 时，
/// 导图族中心主题下带 position 的主分支用 position 作为相对中心锚点的偏移，
/// 整个分支跟着平移；不开时 position 被忽略。拖到中心另一侧时子树不镜像（简化）。
fn free_main_branches(
    doc: &Document,
    tree: &mut Tree,
    family: &[Family],
    anchor: &mut [(f32, f32)],
) {
    let free = doc
        .sheet_of(tree.nodes[0].topic)
        .and_then(|i| doc.sheets()[i].extra.get("topicPositioning"))
        .and_then(|v| v.as_str())
        == Some("free");
    if !free || !matches!(family.first(), Some(Family::Map { .. })) {
        return;
    }
    let root = anchor[0];
    for &child in &tree.children[0].clone() {
        if tree.nodes[child].aux.is_some() {
            continue;
        }
        let Some((px, py)) = doc
            .topic(tree.nodes[child].topic)
            .and_then(crate::tidy::floating_position)
        else {
            continue;
        };
        let (dx, dy) = (root.0 + px - anchor[child].0, root.1 + py - anchor[child].1);
        let mut stack = vec![child];
        while let Some(m) = stack.pop() {
            anchor[m].0 += dx;
            anchor[m].1 += dy;
            tree.nodes[m].rect.x += dx;
            tree.nodes[m].rect.y += dy;
            stack.extend_from_slice(&tree.children[m]);
        }
    }
}

fn separate_floating_branches(doc: &Document, tree: &mut Tree, anchor: &mut [(f32, f32)]) {
    if tree.nodes.iter().skip(1).all(|n| n.parent.is_some()) {
        return;
    }
    let indices: std::collections::HashMap<_, _> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.topic, i))
        .collect();
    let mut start = 0;
    // 灵活自由主题：放在哪就是哪，不推开（字段见 docs/format/02，规则未经原版确认）。
    let flexible = doc
        .sheet_of(tree.nodes[0].topic)
        .and_then(|i| doc.sheets()[i].extra.get("floatingTopicFlexible"))
        .and_then(|v| v.as_bool())
        == Some(true);
    let overlap = doc
        .sheet_of(tree.nodes[0].topic)
        .and_then(|i| doc.sheets()[i].extra.get("topicOverlapping"))
        .and_then(|v| v.as_str())
        == Some("overlap");
    let mut occupied: Option<Rect> = None;
    let mut branches: Vec<Rect> = Vec::new();
    while start < tree.nodes.len() {
        let end = start
            + 1
            + tree.nodes[start + 1..]
                .iter()
                .take_while(|n| n.parent.is_some())
                .count();
        let (previous, rest) = tree.nodes.split_at_mut(start);
        let group = &mut rest[..end - start];
        // 嵌套自由主题的坐标按所属主题的锚点解释（本地近似）。
        let owner = doc
            .topic(group[0].topic)
            .and_then(|t| t.parent())
            .and_then(|key| indices.get(&key))
            .copied()
            .filter(|&i| i > 0 && i < start);
        if let Some(i) = owner {
            let (x, y) = anchor[i];
            for (node, point) in group.iter_mut().zip(&mut anchor[start..end]) {
                node.rect.x += x;
                node.rect.y += y;
                point.0 += x;
                point.1 += y;
            }
        }
        // 概要与标注稍后才有最终坐标。
        let mut bounds = group
            .iter()
            .filter(|node| node.aux.is_none())
            .map(Placed::occupied)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
        if !flexible
            && let Some(area) = occupied
            && area.intersects(&bounds)
            && previous.iter().any(|node| {
                node.aux.is_none()
                    && (!overlap || group.len() > 1 || owner.is_some() || node.parent.is_some())
                    && node.occupied().intersects(&bounds)
                    && group.iter().any(|child| {
                        child.aux.is_none() && child.occupied().intersects(&node.occupied())
                    })
            })
        {
            // 主树整体留空（包括连线）。嵌套说明竖直避让时，其他自由
            // 分支只在同列才是障碍，不能把另一侧的说明也推到整张图以外。
            let area = if owner.is_some() && group.len() == 1 {
                branches
                    .iter()
                    .enumerate()
                    .filter(|&(i, r)| i == 0 || (r.x < bounds.right() && bounds.x < r.right()))
                    .map(|(_, r)| *r)
                    .reduce(|a, b| a.union(&b))
                    .unwrap_or(area)
            } else {
                area
            };
            let gap = 16.;
            let (dx, dy) = [
                (0., area.bottom() + gap - bounds.y),
                (0., area.y - gap - bounds.bottom()),
                (area.right() + gap - bounds.x, 0.),
                (area.x - gap - bounds.right(), 0.),
            ]
            .into_iter()
            // 单个浮动标签优先沿竖轴避让，保留横向分布的边缘和间距。
            .filter(|d| group.len() > 1 || d.0 == 0.)
            .min_by(|a, b| (a.0.abs() + a.1.abs()).total_cmp(&(b.0.abs() + b.1.abs())))
            .unwrap_or_default();
            for (node, point) in group.iter_mut().zip(&mut anchor[start..end]) {
                node.rect.x += dx;
                node.rect.y += dy;
                point.0 += dx;
                point.1 += dy;
            }
            bounds.x += dx;
            bounds.y += dy;
        }
        branches.push(bounds);
        occupied = Some(occupied.map_or(bounds, |old| old.union(&bounds)));
        start = end;
    }
}

/// 圆角折线拐角的半径。原版的数值没有量到，取与主题圆角相同的 8（未经原版确认）。
const CORNER_RADIUS: f32 = 8.0;

fn link_shape(
    parent: &Placed,
    before: &Placed,
    node: &Placed,
    route: Route,
    aligned: bool,
    first: bool,
    last: bool,
) -> Option<Connector> {
    let class = parent.style.line_class;
    let left = node.side == Side::Left;
    let sign = if left { -1.0 } else { 1.0 };
    let parent_cx = parent.rect.x + parent.rect.w / 2.0;
    let node_cx = node.rect.x + node.rect.w / 2.0;
    // 子主题朝向父主题的那条边。
    let near_x = if left { node.rect.right() } else { node.rect.x };
    let parent_edge = if left {
        parent.rect.x
    } else {
        parent.rect.right()
    };
    let rounded = class == LineClass::RoundedElbow;

    let shape = match route {
        Route::Radial => {
            let (y1, y2) = (parent.rect.center_y(), node.anchor_y());
            let x1 = radial_start(parent, sign, y2 - y1);
            let (dx, dy) = (near_x - x1, y2 - y1);
            let line = match class {
                LineClass::Curve | LineClass::Other => Connector::Curve([
                    (x1, y1),
                    (x1 + dx * 0.2, y1 + dy * 0.9),
                    (x1 + dx * 0.6, y2),
                    (near_x, y2),
                ]),
                LineClass::Straight => Connector::Polyline {
                    points: vec![(x1, y1), (near_x, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = parent_edge + sign * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![(x1, y1), (fold, y1), (fold, y2), (near_x, y2)],
                        rounded,
                    }
                }
            };
            // 框里的一段反正看不见；没有填充的主题挡不住线头，原版缩略图里也去掉了。
            // 椭圆、菱形比外接矩形小，裁到矩形会留缝，有填充时保留原样。
            let hides = parent.style.fill.is_some_and(|c| c.a == 255);
            let boxy = matches!(
                parent.style.shape,
                crate::Shape::Rect | crate::Shape::RoundedRect
            );
            if hides && !boxy {
                line
            } else {
                line.outside(parent.rect)
            }
        }
        Route::Side => {
            let (y1, y2) = (parent.anchor_y(), node.anchor_y());
            match class {
                LineClass::Curve | LineClass::Other => {
                    let mid = (parent_edge + near_x) / 2.0;
                    Connector::Curve([(parent_edge, y1), (mid, y1), (mid, y2), (near_x, y2)])
                }
                LineClass::Straight => Connector::Polyline {
                    points: vec![(parent_edge, y1), (near_x, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = parent_edge + sign * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![(parent_edge, y1), (fold, y1), (fold, y2), (near_x, y2)],
                        rounded,
                    }
                }
            }
        }
        Route::Brace => {
            if !first && !last {
                return None;
            }
            let tip = (parent_edge + sign * FOLD_DISTANCE, parent.rect.center_y());
            let end_x = near_x - sign * BRACE_GAP;
            let mid = (tip.0 + end_x) / 2.0;
            let mut path = Vec::new();
            // 只有一个子主题时，括号的两端在它的上边和下边。
            let half = |path: &mut Vec<Seg>, end_y: f32| {
                let bend = ((end_x - tip.0).abs() / 2.0).min((end_y - tip.1).abs() / 4.0);
                let toward = if end_y < tip.1 { -bend } else { bend };
                path.extend([
                    Seg::Move(tip),
                    Seg::Quad((mid, tip.1), (mid, tip.1 + toward)),
                    Seg::Line((mid, end_y - toward)),
                    Seg::Quad((mid, end_y), (end_x, end_y)),
                ]);
            };
            match (first, last) {
                (true, true) => {
                    half(&mut path, node.rect.y);
                    half(&mut path, node.rect.bottom());
                }
                _ => half(&mut path, node.rect.center_y()),
            }
            Connector::Path(path)
        }
        Route::Vertical => {
            let up = node.side == Side::Up;
            let dir = if up { -1.0 } else { 1.0 };
            let y1 = if up {
                parent.rect.y
            } else {
                parent.rect.bottom()
            };
            let y2 = if up { node.rect.bottom() } else { node.rect.y };
            match class {
                LineClass::Curve | LineClass::Other => {
                    let mid = (y1 + y2) / 2.0;
                    Connector::Curve([
                        (parent_cx, y1),
                        (parent_cx, mid),
                        (node_cx, mid),
                        (node_cx, y2),
                    ])
                }
                LineClass::Straight => Connector::Polyline {
                    points: vec![(parent_cx, y1), (node_cx, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = y1 + dir * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![
                            (parent_cx, y1),
                            (parent_cx, fold),
                            (node_cx, fold),
                            (node_cx, y2),
                        ],
                        rounded,
                    }
                }
            }
        }
        Route::Trunk => {
            let up = node.rect.center_y() < parent.rect.center_y();
            let y1 = if up {
                parent.rect.y
            } else {
                parent.rect.bottom()
            };
            // 主干贴边时，在子主题伸出去的反方向那条边上。
            let trunk = match (aligned, left) {
                (false, _) => parent_cx,
                (true, false) => parent.rect.x,
                (true, true) => parent.rect.right(),
            };
            let y2 = node.anchor_y();
            if matches!(class, LineClass::Curve | LineClass::Other) {
                // 沿主干走到离子主题「横向距离 × tan30°」的地方再弯过去（docs/format/05 §1.6）。
                let rise = (near_x - trunk).abs() * BONE_SLOPE;
                let turn = if up {
                    (y2 + rise).min(y1)
                } else {
                    (y2 - rise).max(y1)
                };
                return Some(Connector::Path(vec![
                    Seg::Move((trunk, y1)),
                    Seg::Line((trunk, turn)),
                    Seg::Quad((trunk, y2), (near_x, y2)),
                ]));
            }
            Connector::Polyline {
                points: vec![(trunk, y1), (trunk, y2), (near_x, y2)],
                rounded: class != LineClass::Elbow && class != LineClass::Straight,
            }
        }
        Route::AxisH => {
            let (y1, y2) = (before.rect.center_y(), node.rect.center_y());
            let points = if node_cx >= before.rect.x + before.rect.w / 2.0 {
                vec![(before.rect.right(), y1), (node.rect.x, y2)]
            } else {
                vec![(before.rect.x, y1), (node.rect.right(), y2)]
            };
            Connector::Polyline {
                points,
                rounded: false,
            }
        }
        Route::AxisV => {
            let x1 = before.rect.x + before.rect.w / 2.0;
            let points = if node.rect.center_y() >= before.rect.center_y() {
                vec![(x1, before.rect.bottom()), (node_cx, node.rect.y)]
            } else {
                vec![(x1, before.rect.y), (node_cx, node.rect.bottom())]
            };
            Connector::Polyline {
                points,
                rounded: false,
            }
        }
        Route::Hang => {
            let axis = parent.rect.center_y();
            let edge = if node.rect.center_y() < axis {
                node.rect.bottom()
            } else {
                node.rect.y
            };
            Connector::Polyline {
                points: vec![(node_cx, axis), (node_cx, edge)],
                rounded: false,
            }
        }
        Route::Bone => {
            let spine = parent.rect.center_y();
            let edge = if node.rect.center_y() < spine {
                node.rect.bottom()
            } else {
                node.rect.y
            };
            let joint = node_cx - sign * BONE_SLOPE * (spine - edge).abs();
            Connector::Polyline {
                points: vec![(joint, spine), (node_cx, edge)],
                rounded: false,
            }
        }
        Route::Rib => {
            let y = node.rect.center_y();
            let edge = if y > parent.rect.center_y() {
                parent.rect.bottom()
            } else {
                parent.rect.y
            };
            let bone = parent_cx - sign * BONE_SLOPE * (y - edge).abs();
            Connector::Polyline {
                points: vec![(bone, y), (near_x, y)],
                rounded: false,
            }
        }
    };
    Some(shape.round_corners(CORNER_RADIUS))
}

/// 中心主题连线的起点（docs/format/05 §1.6）：藏在主题背后，子主题离得越远越靠近中心，
/// 看上去是从中心散开的。
fn radial_start(parent: &Placed, sign: f32, dy: f32) -> f32 {
    let half = parent.rect.w / 2.0;
    let center = parent.rect.x + half;
    let t = half * 2.0 / 3.0;
    if t < 1.0 {
        return center + sign * half;
    }
    let dy = dy.abs();
    let x = if dy < 100.0 {
        t
    } else {
        let s = ((0.1 * t + 0.09) * 600.0 - (t - 0.1) * 100.0) / (0.9 * t - 0.19);
        (t - 0.1) * (100.0 + s) / (dy + s) + 0.1
    };
    center + sign * x
}

#[cfg(test)]
mod tests {
    //! 用 docs/format/05 里的数值例子核对排位公式。

    use super::*;

    fn leaf(w: f32, h: f32) -> Kid {
        Kid {
            half: (w / 2.0, h / 2.0),
            bounds: Bounds {
                l: -w / 2.0,
                t: -h / 2.0,
                r: w / 2.0,
                b: h / 2.0,
            },
            rise: 0.0,
        }
    }

    fn params(primary: Side, secondary: Side, major: f32, minor: f32) -> Column {
        Column {
            primary,
            secondary,
            major,
            minor,
            min_baseline: 0.0,
            parent_rise: 0.0,
            snap: Some(15.0),
            branch_edge: false,
            outward: false,
            align: ChildAlign::Middle,
        }
    }

    #[test]
    fn logic_column_matches_the_documented_example() {
        let kids = [leaf(80.0, 30.0); 3];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Right, Side::Down, 26.0, 6.0),
        );
        assert_eq!(spots, [(116.0, -36.0), (116.0, 0.0), (116.0, 36.0)]);
    }

    #[test]
    fn underlined_children_align_by_their_lines() {
        let line = Kid {
            rise: 15.0,
            ..leaf(80.0, 30.0)
        };
        let base = params(Side::Right, Side::Down, 26.0, 6.0);
        // 只有一个下划线子主题：底线和父主题的中线齐平，连线是直的。
        assert_eq!(column((50.0, 20.0), &[line], &base), [(116.0, -15.0)]);
        // 父子都是下划线式：底线连成一条。
        let same = Column {
            parent_rise: 15.0,
            ..base
        };
        assert_eq!(column((50.0, 15.0), &[line], &same), [(116.0, 0.0)]);
    }

    #[test]
    fn org_row_matches_the_documented_example() {
        let kids = [leaf(80.0, 30.0); 3];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Down, Side::Right, 50.0, 35.0),
        );
        assert_eq!(spots, [(-115.0, 85.0), (0.0, 85.0), (115.0, 85.0)]);
    }

    #[test]
    fn mind_map_halves_match_the_documented_example() {
        let heights = [30.0; 3];
        assert_eq!(right_count(&heights, 35.0, &[false; 4]), 2);
        let mut right = params(Side::Right, Side::Down, 50.0, 35.0);
        right.min_baseline = 130.0;
        right.snap = Some(50.0);
        let spots = column((50.0, 20.0), &[leaf(80.0, 30.0); 2], &right);
        assert_eq!(spots, [(140.0, -65.0), (140.0, 65.0)]);
    }

    #[test]
    fn brace_column_aligns_branch_edges_and_keeps_a_gap() {
        let mut brace = params(Side::Right, Side::Down, 50.0 + BRACE_GAP, 35.0);
        brace.branch_edge = true;
        brace.snap = None;
        let spots = column((50.0, 20.0), &[leaf(80.0, 30.0); 3], &brace);
        assert_eq!(spots, [(156.0, -65.0), (156.0, 0.0), (156.0, 65.0)]);
    }

    #[test]
    fn a_child_near_the_parent_line_snaps_onto_it() {
        // 居中后三个锚点在 -21、5、21，只有第二个离父主题的中线不到 15，被拉平。
        let kids = [leaf(80.0, 30.0), leaf(80.0, 10.0), leaf(80.0, 10.0)];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Right, Side::Down, 26.0, 6.0),
        );
        let ys: Vec<f32> = spots.iter().map(|s| s.1).collect();
        assert_eq!(ys, [-26.0, 0.0, 16.0]);
    }
}
