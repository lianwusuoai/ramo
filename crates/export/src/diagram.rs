//! 维恩图、洋葱图、漏斗图和金字塔。画布固定 360×270，按 `scale` 放大。

use std::fmt::Write;

const W: f32 = 360.0;
const H: f32 = 270.0;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";
const COLORS: [&str; 8] = [
    "#3B82F6", "#F59E0B", "#10B981", "#EC4899", "#8B5CF6", "#06B6D4", "#EF4444", "#84CC16",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramKind {
    Venn,
    Onion,
    Funnel,
    Pyramid,
}

/// 图里的一块。
#[derive(Clone, Debug)]
pub struct DiagramPart {
    pub name: String,
    /// 标题里带的数，漏斗图按它定宽窄。
    pub number: Option<f64>,
}

impl DiagramKind {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "venn" => Self::Venn,
            "onion" => Self::Onion,
            "funnel" => Self::Funnel,
            "pyramid" => Self::Pyramid,
            _ => return None,
        })
    }

    /// 最少和最多几块。
    pub fn limits(self) -> (usize, usize) {
        match self {
            Self::Venn => (2, 6),
            Self::Onion => (2, 6),
            Self::Funnel | Self::Pyramid => (2, 8),
        }
    }
}

/// 中文算一个字宽，其余算半个多一点。
fn width_of(text: &str) -> f32 {
    let one = |c: char| if c.is_ascii() { 0.56 } else { 1.0 };
    text.chars().map(one).sum()
}

/// 放进 `room` 宽里：先缩小，最小 9，再放不下就截断。
fn label(out: &mut String, at: (f32, f32), room: f32, text: &str, color: &str) {
    let text = text.replace(['\r', '\n'], " ");
    let size = (room / width_of(&text).max(0.1)).clamp(9.0, 15.0);
    let mut shown = text.clone();
    while width_of(&shown) * size > room && shown.chars().count() > 1 {
        shown = shown.trim_end_matches('…').to_owned();
        shown.pop();
        shown.push('…');
        if shown.chars().count() <= 2 {
            break;
        }
    }
    let _ = write!(
        out,
        r#"<text x="{:.1}" y="{:.1}" font-size="{size:.1}" fill="{color}" text-anchor="middle">{}</text>"#,
        at.0,
        at.1 + size * 0.36,
        crate::escape(&shown)
    );
}

pub fn diagram_svg(kind: DiagramKind, parts: &[DiagramPart], scale: f32) -> String {
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {W} {H}" font-family="{FONT}">"#,
        W * scale,
        H * scale
    );
    let color = |i: usize| COLORS[i % COLORS.len()];
    let count = parts.len().max(1) as f32;
    match kind {
        DiagramKind::Venn => {
            let (cx, cy) = (W / 2.0, H / 2.0);
            // 两个圆左右排，三个以上围一圈。
            let (r, away) = match parts.len() {
                0..=2 => (82.0, 52.0),
                3 => (76.0, 50.0),
                _ => (62.0, 62.0),
            };
            let turn = if parts.len() == 2 { 180.0 } else { -90.0f32 };
            let spot = |i: usize, d: f32| {
                let a = (turn + 360.0 / count * i as f32).to_radians();
                (cx + a.cos() * d, cy + a.sin() * d)
            };
            for i in 0..parts.len() {
                let (x, y) = spot(i, away);
                let _ = write!(
                    out,
                    r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r}" fill="{c}" fill-opacity="0.42" stroke="{c}" stroke-width="1.5"/>"#,
                    c = color(i)
                );
            }
            for (i, part) in parts.iter().enumerate() {
                label(
                    &mut out,
                    spot(i, away + r * 0.36),
                    r * 1.1,
                    &part.name,
                    "#111827",
                );
            }
        }
        DiagramKind::Onion => {
            // 第一个下级在最里面。圆都贴着底边，每一圈的上沿留出写字的地方。
            let step = (H - 16.0) / count;
            for i in (0..parts.len()).rev() {
                let d = step * (i + 1) as f32;
                let _ = write!(
                    out,
                    r##"<circle cx="{}" cy="{:.1}" r="{:.1}" fill="{}" stroke="#ffffff" stroke-width="2"/>"##,
                    W / 2.0,
                    H - 8.0 - d / 2.0,
                    d / 2.0,
                    color(i)
                );
            }
            for (i, part) in parts.iter().enumerate() {
                let d = step * (i + 1) as f32;
                let (down, room) = match i {
                    0 => (d / 2.0, d * 0.86),
                    // 弦长：离圆的上沿 h 处有多宽。
                    _ => (
                        step / 2.0,
                        2.0 * (step / 2.0 * (d - step / 2.0)).sqrt() * 0.86,
                    ),
                };
                label(
                    &mut out,
                    (W / 2.0, H - 8.0 - d + down),
                    room,
                    &part.name,
                    "#ffffff",
                );
            }
        }
        DiagramKind::Funnel | DiagramKind::Pyramid => {
            let gap = 3.0;
            let step = (H - 16.0) / count;
            let full = W - 24.0;
            let numbers: Option<Vec<f64>> = parts.iter().map(|p| p.number).collect();
            let numbers = numbers.filter(|n| {
                kind == DiagramKind::Funnel
                    && n.iter().all(|v| *v >= 0.0)
                    && n.iter().any(|v| *v > 0.0)
            });
            let most = numbers.iter().flatten().copied().fold(0.0, f64::max);
            // 第 i 块上沿的宽度。
            let wide = |i: usize| -> f32 {
                match (&numbers, kind) {
                    (Some(n), _) => {
                        let v = n.get(i).or(n.last()).copied().unwrap_or(0.0);
                        full * ((v / most) as f32).max(0.06)
                    }
                    (None, DiagramKind::Pyramid) => full * i as f32 / count,
                    _ => full * (1.0 - 0.72 * i as f32 / count),
                }
            };
            for (i, part) in parts.iter().enumerate() {
                let (top, low) = (wide(i), wide(i + 1));
                let (y, c) = (8.0 + step * i as f32, W / 2.0);
                let _ = write!(
                    out,
                    r#"<path d="M{:.1} {y:.1}H{:.1}L{:.1} {:.1}H{:.1}Z" fill="{}"/>"#,
                    c - top / 2.0,
                    c + top / 2.0,
                    c + low / 2.0,
                    y + step - gap,
                    c - low / 2.0,
                    color(i)
                );
                let text = match part.number.filter(|_| kind == DiagramKind::Funnel) {
                    Some(n) => format!("{} {n}", part.name),
                    None => part.name.clone(),
                };
                let middle = (top + low) / 2.0;
                let at = (c, y + (step - gap) / 2.0);
                // 太窄写不下时，字写在图形上会伸出去，换成深色。
                let need = width_of(&text) * 11.0;
                if middle >= need {
                    label(&mut out, at, middle * 0.92, &text, "#ffffff");
                } else {
                    let left = c + middle / 2.0 + 6.0;
                    let room = W - left - 4.0;
                    label(
                        &mut out,
                        (left + room.min(need * 1.2) / 2.0, at.1),
                        room,
                        &text,
                        "#374151",
                    );
                }
            }
        }
    }
    out.push_str("</svg>");
    out
}
