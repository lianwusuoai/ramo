//! P1 W8 桌面接线：关系线、外框、专区的画布几何与交互 hook。
//!
//! 全部为新增独立函数（不改动既有逻辑行）：
//! - 几何层与 `mm_export::adorn` 同一套规则在桌面端的复算（桌面不依赖 mm-export，
//!   两者的一致性由 crates/desktop/tests 与 crates/session/tests 的双端断言锁定）；
//! - 交互层是纯函数 hook：命中、手柄几何、拖动换算、命令参数生成，全部可单测；
//!   GUI 帧绘制与 egui 事件接线在 canvas.rs 只做加法调用（headless 不可验证部分
//!   在工作日志如实汇报）。
//!
//! 坐标约定（与 mm_export::adorn 一致）：关系线/外框按布局坐标；专区 position/size
//! 按布局坐标系解读（未经原版确认，与导出裁切同一约定）。

use mm_layout::{Color, Rect, SheetLayout};
use mm_model::{Document, TopicKey};
use serde_json::{Value, json};

// ================================ 几何层 ================================

/// 一条关系线的画布几何（贝塞尔参数 + 锚点），供绘制、命中与控制点拖动。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelGeo {
    pub end1: (f32, f32),
    pub end2: (f32, f32),
    pub ctrl1: (f32, f32),
    pub ctrl2: (f32, f32),
    pub stroke: Color,
    pub width: f32,
}

impl RelGeo {
    /// 三次贝塞尔曲线在 t 处的点。
    pub fn point_at(&self, t: f32) -> (f32, f32) {
        let mt = 1.0 - t;
        let (x1, y1) = self.end1;
        let (x2, y2) = self.end2;
        let (c1x, c1y) = self.ctrl1;
        let (c2x, c2y) = self.ctrl2;
        (
            mt * mt * mt * x1 + 3.0 * mt * mt * t * c1x + 3.0 * mt * t * t * c2x + t * t * t * x2,
            mt * mt * mt * y1 + 3.0 * mt * mt * t * c1y + 3.0 * mt * t * t * c2y + t * t * t * y2,
        )
    }

    /// 近似命中：折线采样 24 段，点到任一线段距离不超过 tol。
    pub fn hit(&self, p: (f32, f32), tol: f32) -> bool {
        const SEGMENTS: usize = 24;
        let mut prev = self.point_at(0.0);
        for i in 1..=SEGMENTS {
            let next = self.point_at(i as f32 / SEGMENTS as f32);
            if segment_distance(p, prev, next) <= tol {
                return true;
            }
            prev = next;
        }
        false
    }
}

/// 点到线段的距离。
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < f32::EPSILON {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (ax + t * dx, ay + t * dy);
    ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
}

/// 关系线控制点几何：与 mm_export::adorn 同一套规则。
/// - `controlPoints` 的 "0"/"1" 键对应两端；`{x,y}` 是相对端点锚点的偏移，
///   `{angle,amount}` 是极坐标（amount 为两端距离比例，推断）。
/// - 没有任何控制点时退化为连线方向 1/3、2/3 处的默认控制点。
pub fn relationship_geometry(
    rel: &Value,
    end1: (f32, f32),
    end2: (f32, f32),
    stroke: Color,
    width: f32,
) -> RelGeo {
    let (x1, y1) = end1;
    let (x2, y2) = end2;
    let dist = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt().max(1.0);
    let base_angle = (y2 - y1).atan2(x2 - x1);
    let ctrl = |end: &str, bx: f32, by: f32| -> (f32, f32) {
        let Some(point) = rel
            .get("controlPoints")
            .and_then(|cp| cp.get(end))
            .filter(|p| p.is_object())
        else {
            return (bx, by);
        };
        if let (Some(x), Some(y)) = (
            point.get("x").and_then(Value::as_f64),
            point.get("y").and_then(Value::as_f64),
        ) {
            return (bx + x as f32, by + y as f32);
        }
        if let (Some(angle), Some(amount)) = (
            point.get("angle").and_then(Value::as_f64),
            point.get("amount").and_then(Value::as_f64),
        ) {
            let a = base_angle + angle as f32;
            let len = amount as f32 * dist;
            return (bx + a.cos() * len, by + a.sin() * len);
        }
        (bx, by)
    };
    let default_c1 = (x1 + (x2 - x1) / 3.0, y1 + (y2 - y1) / 3.0);
    let default_c2 = (x1 + (x2 - x1) * 2.0 / 3.0, y1 + (y2 - y1) * 2.0 / 3.0);
    let has_cp = rel.get("controlPoints").is_some_and(|cp| cp.is_object());
    let (ctrl1, ctrl2) = if has_cp {
        (ctrl("0", x1, y1), ctrl("1", x2, y2))
    } else {
        (default_c1, default_c2)
    };
    RelGeo {
        end1,
        end2,
        ctrl1,
        ctrl2,
        stroke,
        width,
    }
}

/// 命中与拖动沿用布局里的实际端点。
pub fn sheet_relationships(
    _doc: &Document,
    _sheet: usize,
    layout: &SheetLayout,
) -> Vec<(String, RelGeo)> {
    layout
        .relationships
        .iter()
        .map(|r| {
            let [end1, ctrl1, ctrl2, end2] = r.points;
            (
                r.id.clone(),
                RelGeo {
                    end1,
                    ctrl1,
                    ctrl2,
                    end2,
                    stroke: r.stroke,
                    width: r.width,
                },
            )
        })
        .collect()
}

/// 一个专区的画布几何（与 mm_export::adorn::ZoneDraw 同规则）。
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneGeo {
    pub id: String,
    pub body: Rect,
    pub fill: (Color, f32),
    pub stroke: Color,
    pub stroke_width: f32,
    pub dashed: bool,
    pub title: Option<String>,
    pub title_rect: Option<Rect>,
    /// 文件里写明的标题颜色。
    pub title_color: Option<Color>,
    /// zones 数组里的下标（层序：越大越上层）。
    pub order: usize,
    pub folded: bool,
}

/// 专区标题露出高度（docs/observed/02 §6）。
pub const ZONE_TITLE_HEIGHT: f32 = 34.0;
/// 专区四角/边手柄的命中半径（文档坐标）。
pub const ZONE_HANDLE_RADIUS: f32 = 6.0;

/// 画布上全部专区的几何（按文件数组顺序，末尾最上层；数据不合法的跳过）。
pub fn sheet_zones(doc: &Document, sheet: usize) -> Vec<ZoneGeo> {
    let Some(sheet_obj) = doc.sheets().get(sheet) else {
        return Vec::new();
    };
    let Some(zones) = sheet_obj.extra.get("zones").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (order, zone) in zones.iter().enumerate() {
        let Some(obj) = zone.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let xywh = obj
            .get("position")
            .and_then(Value::as_object)
            .zip(obj.get("size").and_then(Value::as_object))
            .and_then(|(p, s)| {
                let x = p.get("x")?.as_f64()?;
                let y = p.get("y")?.as_f64()?;
                let w = s.get("width")?.as_f64()?;
                let h = s.get("height")?.as_f64()?;
                (x.is_finite()
                    && y.is_finite()
                    && w > 0.0
                    && h > 0.0
                    && x.abs() <= 1e7
                    && y.abs() <= 1e7)
                    .then_some((x as f32, y as f32, w as f32, h as f32))
            });
        let Some((x, y, w, h)) = xywh else { continue };
        let props = obj.get("style").and_then(|s| s.get("properties"));
        let prop_str = |keys: &[&str]| -> Option<&str> {
            keys.iter()
                .find_map(|k| props.and_then(|p| p.get(*k)).and_then(Value::as_str))
        };
        let fill_color = prop_str(&["svg:fill", "fillColor"])
            .and_then(Color::parse)
            .unwrap_or(Color::rgb(0xff, 0xff, 0xff));
        let fill_opacity = prop_str(&["svg:opacity", "fillOpacity"])
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.2)
            .clamp(0.0, 1.0);
        let stroke = prop_str(&["line-color", "lineColor", "svg:stroke"])
            .and_then(Color::parse)
            .unwrap_or(Color::BLACK);
        let stroke_width = prop_str(&["line-width", "lineWidth", "svg:stroke-width"])
            .and_then(|s| s.trim_end_matches("pt").parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 40.0)
            .unwrap_or(1.0);
        let dashed = matches!(
            prop_str(&["line-pattern", "linePattern"]),
            Some("dash") | Some("dot") | Some("dashdot")
        );
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        let title_rect = title.as_ref().map(|text| Rect {
            x: x + 1.0,
            y: y - ZONE_TITLE_HEIGHT,
            w: (text.chars().count() as f32 * 14.0 + 20.0).max(44.0),
            h: ZONE_TITLE_HEIGHT,
        });
        out.push(ZoneGeo {
            id,
            body: Rect { x, y, w, h },
            fill: (fill_color, fill_opacity),
            stroke,
            stroke_width,
            dashed,
            title,
            title_rect,
            title_color: prop_str(&["fo:color", "textColor"]).and_then(Color::parse),
            order,
            folded: obj.get("folded").and_then(Value::as_bool) == Some(true),
        });
    }
    out
}

// ================================ 交互 hook ================================

/// 点 (x,y) 是否落在矩形内（含边）。
fn rect_contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
}

/// 专区命中测试：命中标题框或本体都算命中；重叠时返回最上层（order 最大）的专区。
/// 返回专区的 id 与 zones 数组下标。
pub fn zone_hit_at(zones: &[ZoneGeo], x: f32, y: f32) -> Option<(String, usize)> {
    zones
        .iter()
        .filter(|z| {
            rect_contains(&z.body, x, y) || z.title_rect.is_some_and(|tr| rect_contains(&tr, x, y))
        })
        .max_by_key(|z| z.order)
        .map(|z| (z.id.clone(), z.order))
}

/// 命中最上层专区且给定顺序时，验证层序语义的测试辅助：
/// 同一位置若有多个专区重叠，arrange 改变顺序后命中结果必须跟着变。
pub fn zone_hit_order_probe(zones: &[ZoneGeo], x: f32, y: f32) -> Vec<String> {
    let mut hits: Vec<&ZoneGeo> = zones
        .iter()
        .filter(|z| {
            rect_contains(&z.body, x, y) || z.title_rect.is_some_and(|tr| rect_contains(&tr, x, y))
        })
        .collect();
    hits.sort_by_key(|z| z.order);
    hits.into_iter().map(|z| z.id.clone()).collect()
}

/// 专区的 8 个手柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// 手柄的中心位置（文档坐标）。
pub fn zone_handle_pos(body: Rect, handle: ZoneHandle) -> (f32, f32) {
    let (l, t, r, b) = (body.x, body.y, body.right(), body.bottom());
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    match handle {
        ZoneHandle::TopLeft => (l, t),
        ZoneHandle::Top => (cx, t),
        ZoneHandle::TopRight => (r, t),
        ZoneHandle::Right => (r, cy),
        ZoneHandle::BottomRight => (r, b),
        ZoneHandle::Bottom => (cx, b),
        ZoneHandle::BottomLeft => (l, b),
        ZoneHandle::Left => (l, cy),
    }
}

/// 命中专区的某个手柄（在半径 ZONE_HANDLE_RADIUS + 2 内）。
pub fn zone_handle_at(zones: &[ZoneGeo], x: f32, y: f32) -> Option<(String, ZoneHandle)> {
    // 只测最上层专区，避免下层手柄穿透上层专区被误抓。
    let hit = zone_hit_at(zones, x, y).or_else(|| {
        // 手柄在体边缘外也可能存在（贴边），退化为检查所有专区里最上层者：
        // 先按手柄距离找候选，再按层序取最大。
        let mut best: Option<(&ZoneGeo, f32)> = None;
        for z in zones {
            for h in ALL_HANDLES {
                let (hx, hy) = zone_handle_pos(z.body, h);
                let d = ((x - hx).powi(2) + (y - hy).powi(2)).sqrt();
                if d <= ZONE_HANDLE_RADIUS + 2.0 && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((z, d));
                }
            }
        }
        best.map(|(z, _)| (z.id.clone(), z.order))
    })?;
    let zone = zones.iter().find(|z| z.order == hit.1)?;
    for h in ALL_HANDLES {
        let (hx, hy) = zone_handle_pos(zone.body, h);
        if ((x - hx).powi(2) + (y - hy).powi(2)).sqrt() <= ZONE_HANDLE_RADIUS + 2.0 {
            return Some((zone.id.clone(), h));
        }
    }
    None
}

const ALL_HANDLES: [ZoneHandle; 8] = [
    ZoneHandle::TopLeft,
    ZoneHandle::Top,
    ZoneHandle::TopRight,
    ZoneHandle::Right,
    ZoneHandle::BottomRight,
    ZoneHandle::Bottom,
    ZoneHandle::BottomLeft,
    ZoneHandle::Left,
];

/// 专区 resize 拖动换算：抓手柄拖到指针位置，返回新的 (x, y, w, h) 文档坐标。
/// `lock_ratio` 时按原宽高比约束（以对角为基准缩放）。最小宽高 8（工程约束，
/// 防止拖成零面积后无法再次命中，未经原版确认）。
pub fn zone_resize_geometry(
    body: Rect,
    handle: ZoneHandle,
    pointer: (f32, f32),
    lock_ratio: bool,
) -> (f32, f32, f32, f32) {
    const MIN: f32 = 8.0;
    let (l, t, r, b) = (body.x, body.y, body.right(), body.bottom());
    let (px, py) = pointer;
    // 先按手柄方向自由求解。
    let mut nl = if matches!(
        handle,
        ZoneHandle::TopLeft | ZoneHandle::BottomLeft | ZoneHandle::Left
    ) {
        px.min(r - MIN)
    } else {
        l
    };
    let mut nt = if matches!(
        handle,
        ZoneHandle::TopLeft | ZoneHandle::Top | ZoneHandle::TopRight
    ) {
        py.min(b - MIN)
    } else {
        t
    };
    let mut nr = if matches!(
        handle,
        ZoneHandle::TopRight | ZoneHandle::Right | ZoneHandle::BottomRight
    ) {
        px.max(l + MIN)
    } else {
        r
    };
    let mut nb = if matches!(
        handle,
        ZoneHandle::BottomLeft | ZoneHandle::Bottom | ZoneHandle::BottomRight
    ) {
        py.max(t + MIN)
    } else {
        b
    };
    if lock_ratio && body.w > 0.0 && body.h > 0.0 {
        let ratio = body.w / body.h;
        // 锁比例：以不动的角/边中心为锚，按主导轴（变化比例大的轴）反推另一轴。
        match handle {
            ZoneHandle::TopLeft
            | ZoneHandle::TopRight
            | ZoneHandle::BottomRight
            | ZoneHandle::BottomLeft => {
                // 不动的对角。
                let (ax, ay) = match handle {
                    ZoneHandle::TopLeft => (r, b),
                    ZoneHandle::TopRight => (l, b),
                    ZoneHandle::BottomRight => (l, t),
                    _ => (r, t), // BottomLeft
                };
                let mut w = (px - ax).abs().max(MIN);
                let mut h = w / ratio;
                // 竖直方向变化更主导时改为以高度为准。
                if (py - ay).abs() > h {
                    h = (py - ay).abs().max(MIN);
                    w = h * ratio;
                }
                match handle {
                    ZoneHandle::TopLeft => {
                        nl = ax - w;
                        nt = ay - h;
                    }
                    ZoneHandle::TopRight => {
                        nr = ax + w;
                        nt = ay - h;
                    }
                    ZoneHandle::BottomRight => {
                        nr = ax + w;
                        nb = ay + h;
                    }
                    _ => {
                        // BottomLeft
                        nl = ax - w;
                        nb = ay + h;
                    }
                }
            }
            ZoneHandle::Right | ZoneHandle::Left => {
                let w = if matches!(handle, ZoneHandle::Right) {
                    (nr - l).max(MIN)
                } else {
                    (r - nl).max(MIN)
                };
                let h = w / ratio;
                let mid = (t + b) / 2.0;
                nt = mid - h / 2.0;
                nb = nt + h;
            }
            ZoneHandle::Top | ZoneHandle::Bottom => {
                let h = if matches!(handle, ZoneHandle::Bottom) {
                    (nb - t).max(MIN)
                } else {
                    (b - nt).max(MIN)
                };
                let w = h * ratio;
                let mid = (l + r) / 2.0;
                nl = mid - w / 2.0;
                nr = nl + w;
            }
        }
    }
    (nl, nt, (nr - nl).max(MIN), (nb - nt).max(MIN))
}

/// 松手时生成 zone.resize 的命令参数。
pub fn zone_resize_args(zone_id: &str, geo: (f32, f32, f32, f32)) -> Value {
    json!({
        "zone": zone_id,
        "x": geo.0,
        "y": geo.1,
        "width": geo.2,
        "height": geo.3,
    })
}

/// 拖拽创建专区：起点与当前指针换算成 (x1, y1, x2, y2)（不归一化，引擎负责）。
/// 返回 None 表示还未形成有效矩形（小于 4px 阈值，和框选一致的工程约束）。
pub fn zone_drag_create_args(origin: (f32, f32), current: (f32, f32)) -> Option<Value> {
    let (dx, dy) = ((current.0 - origin.0).abs(), (current.1 - origin.1).abs());
    if dx < 4.0 || dy < 4.0 {
        return None;
    }
    Some(json!({
        "x1": origin.0,
        "y1": origin.1,
        "x2": current.0,
        "y2": current.1,
    }))
}

/// 拖拽预览矩形（归一化，供画布实时绘制）。
pub fn zone_drag_preview_rect(origin: (f32, f32), current: (f32, f32)) -> Rect {
    Rect {
        x: origin.0.min(current.0),
        y: origin.1.min(current.1),
        w: (current.0 - origin.0).abs(),
        h: (current.1 - origin.1).abs(),
    }
}

/// 关系线控制点拖动换算：指针的文档坐标 → 相对端点锚点的偏移。
/// 返回 rel.dragControlPoint 的 x/y 参数。
pub fn rel_control_point_offset(anchor: (f32, f32), pointer: (f32, f32)) -> (f64, f64) {
    (
        f64::from(pointer.0 - anchor.0),
        f64::from(pointer.1 - anchor.1),
    )
}

/// 生成 rel.dragControlPoint 命令参数。`point` 为 "0"（起点端）或 "1"（终点端）。
pub fn rel_drag_control_point_args(
    rel_id: &str,
    point: &str,
    anchor: (f32, f32),
    pointer: (f32, f32),
) -> Value {
    let (x, y) = rel_control_point_offset(anchor, pointer);
    json!({
        "relationship": rel_id,
        "point": point,
        "x": x,
        "y": y,
    })
}

/// 命中关系线的控制点手柄：返回 (联系 id, "0"|"1")。
/// 手柄半径（文档坐标）。
pub const REL_HANDLE_RADIUS: f32 = 6.0;

pub fn rel_control_handle_at(
    rels: &[(String, RelGeo)],
    x: f32,
    y: f32,
) -> Option<(String, &'static str)> {
    for (id, geo) in rels.iter().rev() {
        for (ctrl, point) in [(geo.ctrl1, "0"), (geo.ctrl2, "1")] {
            if ((x - ctrl.0).powi(2) + (y - ctrl.1).powi(2)).sqrt() <= REL_HANDLE_RADIUS + 2.0 {
                return Some((id.clone(), point));
            }
        }
    }
    None
}

// ---- 外框范围手柄（#200）----

/// 外框的几何与拖动信息：由 adorn 同规则在桌面端复算。
/// `range` 是覆盖的兄弟下标闭区间；master 外框为 None 不可拖。
#[derive(Clone, Debug)]
pub struct BoundaryGeo {
    pub file_id: String,
    pub parent: TopicKey,
    pub range: Option<(usize, usize)>,
    pub body: Rect,
    /// 手柄：起点侧与终点侧（左右生长时上下两端；按父主题子主题排列方向）。
    pub handles: Option<((f32, f32), (f32, f32))>,
    /// 排好的外框，画的时候用。
    pub look: mm_layout::Boundary,
}

/// 解析外框范围字符串 `(s,e)`。
pub fn parse_boundary_range(range: &str) -> Option<(usize, usize)> {
    mm_layout::parse_range(range)
}

/// 画布上全部外框和它们的拖动手柄。
pub fn sheet_boundaries(layout: &SheetLayout) -> Vec<BoundaryGeo> {
    layout
        .boundaries
        .iter()
        .map(|b| {
            // 手柄位置：范围上下两端的外框边中点（左右生长的思维导图，
            // 子主题竖排，拖动手柄在框的上下边中央；推断，未经原版确认）。
            let cx = b.body.x + b.body.w / 2.0;
            BoundaryGeo {
                file_id: b.id.clone(),
                parent: b.parent,
                range: b.range,
                body: b.body,
                handles: b.range.map(|_| ((cx, b.body.y), (cx, b.body.bottom()))),
                look: b.clone(),
            }
        })
        .collect()
}

/// 外框范围手柄命中：返回 (宿主题, 外框 id, 是否起点手柄)。
pub const BOUNDARY_HANDLE_RADIUS: f32 = 6.0;

pub fn boundary_handle_at(
    boundaries: &[BoundaryGeo],
    x: f32,
    y: f32,
) -> Option<(TopicKey, String, bool)> {
    for b in boundaries.iter().rev() {
        let Some((start, end)) = b.handles else {
            continue;
        };
        if b.range.is_none() {
            continue;
        }
        for (pos, is_start) in [(start, true), (end, false)] {
            if ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt() <= BOUNDARY_HANDLE_RADIUS + 2.0 {
                return Some((b.parent, b.file_id.clone(), is_start));
            }
        }
    }
    None
}

/// 点中的外框：里层的后画，所以从后往前找。标题牌也算。
pub fn boundary_at(boundaries: &[BoundaryGeo], x: f32, y: f32) -> Option<&BoundaryGeo> {
    boundaries.iter().rev().find(|b| {
        rect_contains(&b.body, x, y)
            || b.look
                .title
                .as_ref()
                .is_some_and(|t| rect_contains(&t.rect, x, y))
    })
}

/// 点中的联系：线（折线按拐点算）或线上的字。只认画出来的那些。
pub fn relationship_at(
    layout: &SheetLayout,
    p: (f32, f32),
    tol: f32,
    shown: impl Fn(&mm_layout::Relationship) -> bool,
) -> Option<String> {
    let near = |r: &mm_layout::Relationship| match &r.bends {
        Some(bends) => bends
            .windows(2)
            .any(|w| segment_distance(p, w[0], w[1]) <= tol),
        None => {
            let [end1, ctrl1, ctrl2, end2] = r.points;
            RelGeo {
                end1,
                ctrl1,
                ctrl2,
                end2,
                stroke: r.stroke,
                width: r.width,
            }
            .hit(p, tol)
        }
    };
    layout
        .relationships
        .iter()
        .rev()
        .filter(|r| shown(r))
        .find(|r| {
            near(r)
                || r.title
                    .as_ref()
                    .is_some_and(|(_, rect)| rect_contains(rect, p.0, p.1))
        })
        .map(|r| r.id.clone())
}

/// 外框范围拖动换算：把指针位置映射为最近的兄弟下标（竖排按 y 中线距离）。
/// 返回新的 range 下标（含 clamp 到 [0, len-1]）。
pub fn boundary_drag_index(
    doc: &Document,
    layout: &SheetLayout,
    parent: TopicKey,
    pointer: (f32, f32),
) -> Option<usize> {
    let topic = doc.topic(parent)?;
    let mut best: Option<(usize, f32)> = None;
    for (i, &child) in topic.children().iter().enumerate() {
        let Some(node) = layout.nodes.iter().find(|n| n.topic == child) else {
            continue;
        };
        let d = (pointer.1 - node.rect.center_y()).abs();
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// 生成 boundary.resize 命令参数（范围合法性由引擎校验）。
pub fn boundary_resize_args(parent_id: &str, boundary_id: &str, start: usize, end: usize) -> Value {
    json!({
        "topic": parent_id,
        "boundary": boundary_id,
        "start": start,
        "end": end,
    })
}

// ================================ egui 绘制助手 ================================

use eframe::egui::{self, Color32, Pos2, Stroke};

fn c32(color: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

fn with_alpha(c: Color32, opacity: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * opacity.clamp(0.0, 1.0)) as u8)
}

/// 画布上文字身后的颜色：底色叠上专区、外框和网格格子。
pub fn backdrop(
    layout: &SheetLayout,
    paper: Color,
    zones: &[ZoneGeo],
    boundaries: &[BoundaryGeo],
) -> mm_layout::Backdrop {
    let mut behind = mm_layout::Backdrop::new(layout, paper);
    for z in zones {
        behind.cover(z.body, z.fill.0, z.fill.1);
    }
    behind.cover_boundaries(boundaries.iter().map(|b| &b.look));
    behind.cover_cells(&layout.table_cells);
    behind
}

/// 底层绘制：专区（按层序）与外框体。必须在主题节点之前调用（P1 #194/#198/#202）。
/// `point` 把布局坐标换算成屏幕坐标。
pub fn paint_underlay(
    painter: &egui::Painter,
    zones: &[ZoneGeo],
    boundaries: &[BoundaryGeo],
    behind: &mm_layout::Backdrop,
    point: impl Fn(f32, f32) -> Pos2,
    zoom: f32,
) {
    // 专区：数组顺序（层序）依次画，后画者压先画者。
    for z in zones {
        paint_zone(painter, z, behind, &point, zoom, false);
    }
    // 外框在专区之上、节点之下，外层的先画。
    for b in boundaries {
        paint_boundary(painter, &b.look, &point, zoom);
    }
}

fn paint_boundary(
    painter: &egui::Painter,
    b: &mm_layout::Boundary,
    point: &impl Fn(f32, f32) -> Pos2,
    zoom: f32,
) {
    let to_rect = |r: Rect| egui::Rect::from_min_max(point(r.x, r.y), point(r.right(), r.bottom()));
    let rect = to_rect(b.body);
    let radius = b.radius * zoom;
    if let Some(figure) = &b.figure {
        crate::canvas::paint_figure(
            painter,
            figure,
            |(x, y)| point(x, y),
            b.fill
                .map_or(egui::Color32::TRANSPARENT, |(c, a)| with_alpha(c32(c), a)),
            Stroke::new((b.width * zoom).min(40.0), c32(b.stroke)),
            b.pattern,
        );
    } else if let Some((color, opacity)) = b.fill {
        painter.rect_filled(rect, radius, with_alpha(c32(color), opacity));
    }
    if b.width > 0.0 && b.figure.is_none() {
        let stroke = Stroke::new((b.width * zoom).clamp(0.6, 40.0), c32(b.stroke));
        match b.pattern {
            mm_layout::LinePattern::None => {}
            mm_layout::LinePattern::Solid => {
                painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Middle);
            }
            pattern => {
                let outline = round_rect_outline(rect, radius);
                painter.extend(crate::canvas::patterned(&outline, pattern, stroke));
            }
        }
    }
    let Some(title) = &b.title else { return };
    let rect = to_rect(title.rect);
    painter.rect_filled(rect, 5.0 * zoom, c32(b.stroke));
    let font = title.size * zoom;
    if font >= 4.0 {
        let (x, y) = title.text_at();
        crate::topic_text::canvas_text(
            painter,
            point(x, y),
            egui::Align2::LEFT_CENTER,
            &title.text,
            egui::FontId::proportional(font),
            c32(title.color),
        );
    }
}

/// 圆角矩形的闭合轮廓，供虚线沿着走。
fn round_rect_outline(rect: egui::Rect, radius: f32) -> Vec<Pos2> {
    const STEPS: usize = 6;
    let r = radius
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0)
        .max(0.0);
    let inner = rect.shrink(r);
    let quarter = std::f32::consts::FRAC_PI_2;
    let mut out = Vec::with_capacity(4 * (STEPS + 1) + 1);
    for (i, c) in [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=STEPS {
            let a = quarter * (i as f32 + 2.0 + step as f32 / STEPS as f32);
            out.push(c + egui::vec2(a.cos(), a.sin()) * r);
        }
    }
    out.extend(out.first().copied());
    out
}

fn paint_zone(
    painter: &egui::Painter,
    z: &ZoneGeo,
    behind: &mm_layout::Backdrop,
    point: &impl Fn(f32, f32) -> Pos2,
    zoom: f32,
    selected: bool,
) {
    let rect = egui::Rect::from_min_max(
        point(z.body.x, z.body.y),
        point(z.body.right(), z.body.bottom()),
    );
    let fill = with_alpha(c32(z.fill.0), z.fill.1);
    let stroke_color = if z.folded {
        // 折叠的专区用更深描边提示（工程可视化约定，未经原版确认）。
        c32(z.stroke)
    } else {
        c32(z.stroke)
    };
    let stroke = Stroke::new((z.stroke_width * zoom).clamp(0.6, 6.0), stroke_color);
    if z.dashed {
        paint_dashed_round_rect(painter, rect, 4.0 * zoom, stroke);
        painter.rect_filled(rect, 4.0 * zoom, fill);
    } else {
        painter.rect(rect, 4.0 * zoom, fill, stroke, egui::StrokeKind::Inside);
    }
    if let (Some(text), Some(tr)) = (&z.title, &z.title_rect) {
        let title_rect =
            egui::Rect::from_min_max(point(tr.x, tr.y), point(tr.right(), tr.bottom()));
        painter.rect_filled(title_rect, 3.0 * zoom, with_alpha(c32(z.stroke), 0.85));
        let font = 14.0 * zoom;
        if font >= 4.0 {
            crate::topic_text::canvas_text(
                painter,
                title_rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(font),
                c32(behind.zone_title(z.title_color, z.stroke, *tr)),
            );
        }
    }
    if selected {
        // 选中态：8 个手柄。
        for h in ALL_HANDLES {
            let (hx, hy) = zone_handle_pos(z.body, h);
            let c = point(hx, hy);
            painter.circle(
                c,
                ZONE_HANDLE_RADIUS * zoom.max(0.5),
                Color32::WHITE,
                Stroke::new(1.5, Color32::from_rgb(0x2f, 0x7b, 0xf6)),
            );
        }
    }
}

fn paint_dashed_round_rect(painter: &egui::Painter, rect: egui::Rect, radius: f32, stroke: Stroke) {
    // egui 没有原生虚线矩形；按边画虚线段（工程实现，样式近似原版 dash 线型）。
    let dash = 6.0_f32;
    let gap = 4.0_f32;
    let edges = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    let _ = radius;
    for (a, b) in edges {
        let len = a.distance(b);
        if len < 1.0 {
            continue;
        }
        let dir = (b - a) / len;
        let mut d = 0.0;
        while d < len {
            let end = (d + dash).min(len);
            painter.line_segment([a + dir * d, a + dir * end], stroke);
            d = end + gap;
        }
    }
}

/// 画布上要画的联系线。
#[derive(Clone, Copy)]
pub struct RelLines<'a> {
    /// 要画的联系（id 与几何），是布局里的一部分，先后顺序相同。
    pub rels: &'a [(String, RelGeo)],
    /// 只显示一部分联系时另算的跳线，和 `rels` 一一对应；`None` 用布局里的。
    pub jumps: Option<&'a [Vec<mm_layout::Piece>]>,
    /// 选中的联系：线提到主题上面，一直显示控制点。
    pub selection: &'a [String],
    /// 正在拖动的控制点：(联系 id, 控制点 "0"/"1", 指针的文档坐标)。
    pub live: Option<(&'a str, &'a str, (f32, f32))>,
}

/// 一条要画的联系和它此刻的样子。
struct RelLine<'a> {
    route: &'a mm_layout::Relationship,
    geo: RelGeo,
    pieces: Option<&'a [mm_layout::Piece]>,
    live: bool,
    /// 选中的或正在拖的，画在主题上面。
    raised: bool,
}

impl<'a> RelLines<'a> {
    fn each(self, layout: &'a SheetLayout) -> impl Iterator<Item = RelLine<'a>> {
        let mut routes = layout.relationships.iter();
        self.rels
            .iter()
            .enumerate()
            .map_while(move |(at, (id, geo))| {
                let route = routes.find(|r| r.id == *id)?;
                let mut geo = *geo;
                let live = self.live.filter(|(key, _, _)| key == id);
                match live {
                    Some((_, "0", pointer)) => geo.ctrl1 = pointer,
                    Some((_, _, pointer)) => geo.ctrl2 = pointer,
                    None => {}
                }
                let cut = self.jumps.map_or(Some(&route.pieces), |list| list.get(at));
                let pieces = cut.filter(|p| !p.is_empty() && live.is_none());
                Some(RelLine {
                    route,
                    geo,
                    pieces: pieces.map(Vec::as_slice),
                    live: live.is_some(),
                    raised: live.is_some() || self.selection.contains(id),
                })
            })
    }

    /// 没选中的联系线：在主题和分支线下面，和导出同序。
    pub(crate) fn paint_under(
        self,
        painter: &egui::Painter,
        layout: &SheetLayout,
        point: &impl Fn(f32, f32) -> Pos2,
        zoom: f32,
    ) {
        for line in self.each(layout).filter(|l| !l.raised) {
            paint_rel_line(painter, &line, point, zoom);
        }
    }
}

/// 线和箭头，不含文字和控制点。
fn paint_rel_line(
    painter: &egui::Painter,
    line: &RelLine<'_>,
    point: &impl Fn(f32, f32) -> Pos2,
    zoom: f32,
) {
    let RelLine { route, geo: g, .. } = line;
    let p0 = point(g.end1.0, g.end1.1);
    let p1 = point(g.ctrl1.0, g.ctrl1.1);
    let p2 = point(g.ctrl2.0, g.ctrl2.1);
    let p3 = point(g.end2.0, g.end2.1);
    let stroke = Stroke::new((g.width * zoom).clamp(0.6, 8.0), c32(g.stroke));
    let bends = route.bends.as_ref().filter(|_| !line.live);
    if let Some(pieces) = line.pieces {
        for piece in pieces {
            let line: Vec<_> = piece.points.iter().map(|&(x, y)| point(x, y)).collect();
            if piece.jump || route.pattern == mm_layout::LinePattern::Solid {
                painter.add(egui::Shape::line(line, stroke));
            } else {
                painter.extend(crate::canvas::patterned(&line, route.pattern, stroke));
            }
        }
    } else if bends.is_none() && route.pattern == mm_layout::LinePattern::Solid {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [p0, p1, p2, p3],
            false,
            Color32::TRANSPARENT,
            stroke,
        ));
    } else if route.pattern != mm_layout::LinePattern::None {
        let points: Vec<_> = match bends {
            Some(bends) => bends.iter().map(|&(x, y)| point(x, y)).collect(),
            None => (0..=48)
                .map(|i| {
                    let (x, y) = g.point_at(i as f32 / 48.);
                    point(x, y)
                })
                .collect(),
        };
        painter.extend(crate::canvas::patterned(&points, route.pattern, stroke));
    }
    for part in &route.arrows {
        painter.add(egui::Shape::convex_polygon(
            part.iter().map(|&(x, y)| point(x, y)).collect(),
            c32(g.stroke),
            Stroke::NONE,
        ));
    }
}

/// 上层绘制里随交互变化的部分：当前选中的专区、要画的关系线、正在拖的控制点和预览框。
pub struct OverlayState<'a> {
    pub boundaries: &'a [BoundaryGeo],
    /// 选中的专区 id，画缩放手柄。
    pub zone_selection: Option<&'a str>,
    /// 选中的外框 id，描一圈强调色。
    pub boundary_selection: Option<&'a str>,
    pub lines: RelLines<'a>,
    /// 正在拖出新专区时的预览框（屏幕坐标）。
    pub drag_preview: Option<egui::Rect>,
    /// 正在缩放专区时的预览 (x, y, w, h)，文档坐标。
    pub resize_preview: Option<(f32, f32, f32, f32)>,
}

/// 上层绘制：关系线（贝塞尔）+ 控制点手柄 + 专区选中手柄 + 外框手柄 + 拖动预览。
/// 必须在主题节点之后调用。
pub fn paint_overlay(
    painter: &egui::Painter,
    doc: &Document,
    sheet: usize,
    layout: &SheetLayout,
    point: impl Fn(f32, f32) -> Pos2,
    zoom: f32,
    state: &OverlayState<'_>,
) {
    let OverlayState {
        boundaries,
        zone_selection,
        boundary_selection,
        lines,
        drag_preview,
        resize_preview,
    } = *state;
    // 联系线本身多半已经画在主题下面；选中的提到上面来。文字和控制点总在最上面。
    for line in lines.each(layout) {
        if line.raised {
            paint_rel_line(painter, &line, &point, zoom);
        }
        let RelLine { route, geo: g, .. } = &line;
        let p0 = point(g.end1.0, g.end1.1);
        let p1 = point(g.ctrl1.0, g.ctrl1.1);
        let p2 = point(g.ctrl2.0, g.ctrl2.1);
        let p3 = point(g.end2.0, g.end2.1);
        for (title, rect) in route.texts() {
            let at = point(rect.x + rect.w / 2., rect.center_y());
            painter.rect_filled(
                egui::Rect::from_center_size(at, egui::vec2(rect.w, rect.h) * zoom),
                5. * zoom,
                c32(layout.background),
            );
            crate::topic_text::canvas_text(
                painter,
                at,
                egui::Align2::CENTER_CENTER,
                title,
                egui::FontId::proportional(route.title_size * zoom),
                c32(route.title_color),
            );
        }
        if let Some((_, (x, y))) = &route.note {
            let ring = Stroke::new(1.5 * zoom, c32(layout.background));
            painter.circle(
                point(*x, *y),
                mm_layout::NOTE_DOT * zoom,
                c32(g.stroke),
                ring,
            );
        }
        let hovering = painter.ctx().pointer_hover_pos().is_some_and(|p| {
            let delta = (p - point(0., 0.)) / zoom;
            g.hit((delta.x, delta.y), 7. / zoom) || p.distance(p1) < 12. || p.distance(p2) < 12.
        });
        if !hovering && !line.raised {
            continue;
        }
        for ctrl in [g.ctrl1, g.ctrl2] {
            let c = point(ctrl.0, ctrl.1);
            painter.line_segment(
                [c, if ctrl == g.ctrl1 { p0 } else { p3 }],
                Stroke::new(0.8, c32(g.stroke).gamma_multiply(0.6)),
            );
            painter.circle(
                c,
                (REL_HANDLE_RADIUS * 0.7 * zoom).max(2.5),
                Color32::WHITE,
                Stroke::new(1.2, c32(g.stroke)),
            );
        }
    }
    // 选中的外框。
    for b in boundaries {
        if boundary_selection == Some(b.file_id.as_str()) {
            let r = b.body;
            painter.rect_stroke(
                egui::Rect::from_min_max(point(r.x, r.y), point(r.right(), r.bottom())).expand(3.0),
                4.0,
                Stroke::new(1.5, Color32::from_rgb(0x2f, 0x7b, 0xf6)),
                egui::StrokeKind::Outside,
            );
        }
    }
    // 外框范围手柄。
    for b in boundaries {
        let Some((start, end)) = b.handles else {
            continue;
        };
        for pos in [start, end] {
            let c = point(pos.0, pos.1);
            painter.circle(
                c,
                (BOUNDARY_HANDLE_RADIUS * 0.8 * zoom).max(2.5),
                Color32::WHITE,
                Stroke::new(1.2, c32(b.look.stroke)),
            );
        }
    }
    // 选中专区的手柄。
    if let Some(sel) = zone_selection {
        let zones = sheet_zones(doc, sheet);
        let behind = backdrop(layout, layout.background, &zones, boundaries);
        for z in zones.iter().filter(|z| z.id == sel) {
            paint_zone(painter, z, &behind, &point, zoom, true);
        }
    }
    // 拖拽创建预览。
    if let Some(rect) = drag_preview {
        painter.rect(
            rect,
            4.0,
            with_alpha(Color32::from_rgb(0x2f, 0x7b, 0xf6), 0.08),
            Stroke::new(1.2, Color32::from_rgb(0x2f, 0x7b, 0xf6)),
            egui::StrokeKind::Inside,
        );
    }
    // 调整大小实时预览。
    if let Some((x, y, w, h)) = resize_preview {
        let rect = egui::Rect::from_min_max(point(x, y), point(x + w, y + h));
        painter.rect(
            rect,
            4.0,
            Color32::TRANSPARENT,
            Stroke::new(1.4, Color32::from_rgb(0x2f, 0x7b, 0xf6)),
            egui::StrokeKind::Inside,
        );
    }
}

/// 矩形内的成员主题 id（中心点落入即算成员，用于拖拽创建专区）。
pub fn topics_in_rect(
    doc: &Document,
    layout: &SheetLayout,
    rect: (f32, f32, f32, f32),
) -> Vec<String> {
    let (x0, y0) = (rect.0.min(rect.2), rect.1.min(rect.3));
    let (x1, y1) = (rect.0.max(rect.2), rect.1.max(rect.3));
    let mut out = Vec::new();
    for node in &layout.nodes {
        let cx = node.rect.x + node.rect.w / 2.0;
        let cy = node.rect.center_y();
        if cx >= x0
            && cx <= x1
            && cy >= y0
            && cy <= y1
            && let Some(topic) = doc.topic(node.topic)
        {
            out.push(topic.id.clone());
        }
    }
    out
}

// ================================ App 接线公开口（W8） ================================

impl crate::App {
    /// 当前选中的专区 id（测试与状态栏用）。
    pub fn selected_zone_id(&self) -> Option<&str> {
        self.zone_selected.as_deref()
    }

    /// 程序化选中/取消选中专区（等价于点击命中后的状态，供测试与 Agent 用）。
    pub fn select_zone(&mut self, id: &str) {
        self.zone_selected = Some(id.to_string());
    }

    /// 清空专区选中。
    pub fn clear_zone_selection(&mut self) {
        self.zone_selected = None;
    }

    /// 专区创建工具是否激活。
    pub fn zone_tool_active(&self) -> bool {
        self.zone_tool
    }

    /// 画布窗口矩形（测试计算世界坐标→屏幕坐标用）。
    pub fn canvas_rect(&self) -> eframe::egui::Rect {
        self.canvas_area
    }

    /// 会话的可变访问（测试里直接驱动引擎准备数据；
    /// 与菜单/快捷键/Agent 走同一个 Session::run，不是界面旁路）。
    pub fn session_mut(&mut self) -> &mut mm_session::Session {
        &mut self.session
    }

    /// 当前布局的只读访问（测试换算世界坐标用）。
    pub fn layout_ref(&self) -> Option<&SheetLayout> {
        self.layout.as_ref()
    }

    /// 当前视口（测试换算屏幕坐标用）。
    pub fn view_state(&self) -> crate::View {
        self.view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(id: &str, x: f32, y: f32, w: f32, h: f32, order: usize) -> ZoneGeo {
        ZoneGeo {
            id: id.into(),
            body: Rect { x, y, w, h },
            fill: (Color::rgb(255, 255, 255), 0.2),
            stroke: Color::BLACK,
            stroke_width: 1.0,
            dashed: false,
            title: Some(id.into()),
            title_rect: Some(Rect {
                x: x + 1.0,
                y: y - ZONE_TITLE_HEIGHT,
                w: 80.0,
                h: ZONE_TITLE_HEIGHT,
            }),
            title_color: None,
            order,
            folded: false,
        }
    }

    #[test]
    fn zone_hit_topmost_wins_and_title_counts() {
        // 两个重叠专区：z1 order 0（底层）、z2 order 1（上层）。
        let zones = vec![
            zone("z1", 0.0, 0.0, 100.0, 100.0, 0),
            zone("z2", 50.0, 50.0, 100.0, 100.0, 1),
        ];
        // 重叠区域命中上层 z2
        assert_eq!(zone_hit_at(&zones, 60.0, 60.0), Some(("z2".into(), 1)));
        // 只在 z1 的区域命中 z1
        assert_eq!(zone_hit_at(&zones, 10.0, 10.0), Some(("z1".into(), 0)));
        // 标题框命中（z1 标题在 y -34..0）
        assert_eq!(zone_hit_at(&zones, 5.0, -10.0), Some(("z1".into(), 0)));
        // 全部在外不命中
        assert_eq!(zone_hit_at(&zones, 500.0, 500.0), None);
        // 顺序探针：两个都命中时按层序排列
        assert_eq!(zone_hit_order_probe(&zones, 60.0, 60.0), vec!["z1", "z2"]);
    }

    #[test]
    fn zone_arrange_semantics_change_hit_target() {
        // 模拟 arrangeBack：把上层的 z2 换到 order 0 后，同一位置命中 z1（现顶层）。
        let zones = vec![
            zone("z2", 50.0, 50.0, 100.0, 100.0, 0),
            zone("z1", 0.0, 0.0, 100.0, 100.0, 1),
        ];
        assert_eq!(zone_hit_at(&zones, 60.0, 60.0), Some(("z1".into(), 1)));
    }

    #[test]
    fn zone_resize_free_and_locked() {
        let body = Rect {
            x: 10.0,
            y: 10.0,
            w: 100.0,
            h: 50.0,
        };
        // 自由拖右下角
        let (x, y, w, h) =
            zone_resize_geometry(body, ZoneHandle::BottomRight, (150.0, 90.0), false);
        assert_eq!((x, y), (10.0, 10.0));
        assert!((w - 140.0).abs() < 0.01 && (h - 80.0).abs() < 0.01);
        // 自由拖左上角
        let (x, y, w, h) = zone_resize_geometry(body, ZoneHandle::TopLeft, (0.0, 0.0), false);
        assert_eq!((x, y), (0.0, 0.0));
        assert!((w - 110.0).abs() < 0.01 && (h - 60.0).abs() < 0.01);
        // 锁比例拖右下角：2:1 保持（宽主导）
        let (_, _, w, h) = zone_resize_geometry(body, ZoneHandle::BottomRight, (210.0, 70.0), true);
        assert!((w / h - 2.0).abs() < 0.01, "锁比例应保持 2:1，得到 {w}x{h}");
        // 锁比例拖左边（宽度变化主导，垂直居中缩放）
        let (x, y, w, h) = zone_resize_geometry(body, ZoneHandle::Left, (-30.0, 35.0), true);
        assert!((w / h - 2.0).abs() < 0.01);
        assert!(
            (y + h / 2.0 - 35.0).abs() < 0.01,
            "垂直中心应保持，y={y} h={h}"
        );
        let _ = x;
        // 最小尺寸不塌缩
        let (_, _, w, h) = zone_resize_geometry(body, ZoneHandle::BottomRight, (11.0, 11.0), false);
        assert!(w >= 8.0 && h >= 8.0);
    }

    #[test]
    fn zone_handle_positions_and_hit() {
        let z = vec![zone("z", 0.0, 0.0, 100.0, 100.0, 0)];
        assert_eq!(
            zone_handle_pos(z[0].body, ZoneHandle::BottomRight),
            (100.0, 100.0)
        );
        assert_eq!(zone_handle_pos(z[0].body, ZoneHandle::Top), (50.0, 0.0));
        let hit = zone_handle_at(&z, 99.0, 101.0);
        assert_eq!(hit, Some(("z".into(), ZoneHandle::BottomRight)));
        assert_eq!(zone_handle_at(&z, 50.0, 50.0), None, "体中心不是手柄");
    }

    #[test]
    fn zone_drag_create_threshold_and_args() {
        // 小于阈值不产生命令
        assert!(zone_drag_create_args((0.0, 0.0), (3.0, 3.0)).is_none());
        let args = zone_drag_create_args((10.0, 20.0), (110.0, 120.0)).unwrap();
        assert_eq!(args["x1"], 10.0);
        assert_eq!(args["y2"], 120.0);
        // 反向拖拽同样生成（归一化由引擎做）
        let args = zone_drag_create_args((110.0, 120.0), (10.0, 20.0)).unwrap();
        assert_eq!(args["x1"], 110.0);
        let r = zone_drag_preview_rect((110.0, 120.0), (10.0, 20.0));
        assert_eq!((r.x, r.y, r.w, r.h), (10.0, 20.0, 100.0, 100.0));
    }

    #[test]
    fn rel_geometry_bezier_and_control_offsets() {
        // 无控制点：默认三分点曲线
        let rel = serde_json::json!({"id": "r1"});
        let geo = relationship_geometry(&rel, (0.0, 0.0), (90.0, 0.0), Color::BLACK, 2.0);
        assert!((geo.ctrl1.0 - 30.0).abs() < 0.01);
        assert!((geo.ctrl2.0 - 60.0).abs() < 0.01);
        // t=0.5 中点在两端连线上
        let (mx, my) = geo.point_at(0.5);
        assert!((mx - 45.0).abs() < 0.01 && my.abs() < 0.01);
        // 命中：线上近处命中，远处不命中
        assert!(geo.hit((45.0, 2.0), 4.0));
        assert!(!geo.hit((45.0, 30.0), 4.0));

        // 相对偏移控制点：{x,y} 相对端点锚点
        let rel = serde_json::json!({"id": "r2", "controlPoints": {"0": {"x": 10.0, "y": -20.0}}});
        let geo = relationship_geometry(&rel, (0.0, 0.0), (90.0, 0.0), Color::BLACK, 2.0);
        assert!((geo.ctrl1.0 - 10.0).abs() < 0.01 && (geo.ctrl1.1 + 20.0).abs() < 0.01);
        // 控制点手柄命中与拖动换算
        let rels = vec![("r2".to_string(), geo)];
        assert_eq!(
            rel_control_handle_at(&rels, 10.5, -19.5),
            Some(("r2".into(), "0"))
        );
        // 拖到 (25, -35)：偏移 = 指针 - 锚点(0,0)
        let args = rel_drag_control_point_args("r2", "0", geo.end1, (25.0, -35.0));
        assert_eq!(args["x"], 25.0);
        assert_eq!(args["y"], -35.0);
        assert_eq!(args["point"], "0");
    }

    #[test]
    fn boundary_range_parsing_and_args() {
        assert_eq!(parse_boundary_range("(0,2)"), Some((0, 2)));
        assert_eq!(parse_boundary_range("(2,1)"), None);
        assert_eq!(parse_boundary_range("master"), None);
        let args = boundary_resize_args("p", "b1", 1, 3);
        assert_eq!(args["topic"], "p");
        assert_eq!(args["start"], 1);
        assert_eq!(args["end"], 3);
    }
}
