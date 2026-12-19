//! 其余内置标记的画法：表情、箭头、符号、星期、半星等。
//!
//! 图形全部是本软件原创的几何图标，只按标记 ID 的字面含义来画（「向上的箭头」「灯泡」
//! 「周一」），不参照原版素材。风格和优先级、旗子一致：圆形底色加白色图形，
//! 或者白底加彩色图形；线宽、圆角比例统一，在 16 像素下也能分辨。

use crate::Color;
use crate::marker::Prim;

const C: (f32, f32) = (0.5, 0.5);
/// 底色圆的半径，和 marker.rs 一致。
const R: f32 = 0.375;
const WHITE: Color = Color::rgb(255, 255, 255);
const W: f32 = 0.075;

const BLUE: Color = Color::rgb(0x3b, 0x82, 0xf6);
const RED: Color = Color::rgb(0xe5, 0x48, 0x4d);
const ORANGE: Color = Color::rgb(0xf2, 0x8c, 0x38);
const YELLOW: Color = Color::rgb(0xf5, 0xc0, 0x2a);
const GREEN: Color = Color::rgb(0x2f, 0xa3, 0x6b);
const PURPLE: Color = Color::rgb(0x8b, 0x5c, 0xf6);
const TEAL: Color = Color::rgb(0x14, 0x9c, 0x8f);
const INDIGO: Color = Color::rgb(0x4f, 0x5b, 0xd5);
const GRAY: Color = Color::rgb(0x8a, 0x8f, 0x98);
const INK: Color = Color::rgb(0x3a, 0x2a, 0x10);
const PINK: Color = Color::rgb(0xf4, 0x72, 0xb6);

fn disc(fill: Color) -> Prim {
    Prim::Circle {
        center: C,
        radius: R,
        fill: Some(fill),
        stroke: None,
    }
}

fn dot(center: (f32, f32), radius: f32, fill: Color) -> Prim {
    Prim::Circle {
        center,
        radius,
        fill: Some(fill),
        stroke: None,
    }
}

fn ring(center: (f32, f32), radius: f32, color: Color, width: f32) -> Prim {
    Prim::Circle {
        center,
        radius,
        fill: None,
        stroke: Some((color, width)),
    }
}

fn line(from: (f32, f32), to: (f32, f32), color: Color, width: f32) -> Prim {
    Prim::Line {
        from,
        to,
        color,
        width,
    }
}

fn poly(points: &[(f32, f32)], fill: Color) -> Prim {
    Prim::Polygon {
        points: points.to_vec(),
        fill,
    }
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32, fill: Color) -> Prim {
    poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], fill)
}

fn text(t: &str, size: f32, color: Color) -> Prim {
    Prim::Text {
        text: t.to_string(),
        size,
        color,
    }
}

/// 圆心 `center`、半径 `radius` 上，从正上方顺时针转 `turn` 圈的点。
fn on(center: (f32, f32), radius: f32, turn: f32) -> (f32, f32) {
    let a = std::f32::consts::TAU * turn;
    (center.0 + a.sin() * radius, center.1 - a.cos() * radius)
}

/// 一段圆弧，拆成短线段。`from`、`to` 以圈为单位，顺时针。
fn arc(center: (f32, f32), radius: f32, from: f32, to: f32, color: Color, width: f32) -> Vec<Prim> {
    let steps = 10;
    (0..steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            let b = from + (to - from) * (i + 1) as f32 / steps as f32;
            line(on(center, radius, a), on(center, radius, b), color, width)
        })
        .collect()
}

/// 实心扇形（凸的小三角拼成）。
fn sector(center: (f32, f32), radius: f32, from: f32, to: f32, fill: Color) -> Vec<Prim> {
    let steps = 12;
    (0..steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            let b = from + (to - from) * (i + 1) as f32 / steps as f32;
            poly(
                &[center, on(center, radius, a), on(center, radius, b)],
                fill,
            )
        })
        .collect()
}

/// 箭头：从 `from` 指向 `to`，带三角形箭头。
fn arrow(from: (f32, f32), to: (f32, f32), color: Color) -> Vec<Prim> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let head = 0.16;
    let base = (to.0 - ux * head, to.1 - uy * head);
    let (px, py) = (-uy * head * 0.62, ux * head * 0.62);
    vec![
        line(from, base, color, W),
        poly(
            &[to, (base.0 + px, base.1 + py), (base.0 - px, base.1 - py)],
            color,
        ),
    ]
}

/// 心形：两个圆加一个倒三角。
fn heart(cx: f32, cy: f32, s: f32, fill: Color) -> Vec<Prim> {
    let r = 0.11 * s;
    vec![
        dot((cx - r * 0.95, cy - r * 0.35), r, fill),
        dot((cx + r * 0.95, cy - r * 0.35), r, fill),
        poly(
            &[
                (cx - r * 1.95, cy - r * 0.05),
                (cx + r * 1.95, cy - r * 0.05),
                (cx, cy + r * 2.0),
            ],
            fill,
        ),
    ]
}

/// 五角星的五边形和五个尖角（都是凸多边形）。
fn star_parts(center: (f32, f32), radius: f32) -> Vec<Vec<(f32, f32)>> {
    let inner: Vec<(f32, f32)> = (0..5)
        .map(|i| on(center, radius * 0.42, (i as f32 + 0.5) / 5.0))
        .collect();
    let mut parts = vec![inner.clone()];
    for i in 0..5 {
        parts.push(vec![
            inner[(i + 4) % 5],
            on(center, radius, i as f32 / 5.0),
            inner[i],
        ]);
    }
    parts
}

/// 凸多边形裁到 x <= `cut` 的一侧（结果仍是凸的）。
fn clip_left(points: &[(f32, f32)], cut: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let (ina, inb) = (a.0 <= cut, b.0 <= cut);
        if ina {
            out.push(a);
        }
        if ina != inb {
            let t = (cut - a.0) / (b.0 - a.0);
            out.push((cut, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

fn tint(name: &str) -> Option<Color> {
    Some(match name {
        "green" => GREEN,
        "red" => RED,
        "yellow" => YELLOW,
        "purple" => PURPLE,
        "blue" => BLUE,
        "gray" => GRAY,
        _ => return None,
    })
}

fn half_star(color: Color) -> Vec<Prim> {
    let pale = Color::rgb(0xe4, 0xe6, 0xea);
    let parts = star_parts(C, 0.4);
    let mut prims: Vec<Prim> = parts.iter().map(|p| poly(p, pale)).collect();
    for part in &parts {
        let left = clip_left(part, 0.5);
        if left.len() >= 3 {
            prims.push(poly(&left, color));
        }
    }
    prims
}

// ---- 表情 ----

fn face(fill: Color, features: Vec<Prim>) -> Vec<Prim> {
    let mut prims = vec![disc(fill)];
    prims.extend(features);
    prims
}

fn eyes() -> Vec<Prim> {
    vec![dot((0.39, 0.42), 0.045, INK), dot((0.61, 0.42), 0.045, INK)]
}

fn closed_eyes() -> Vec<Prim> {
    let mut v = arc((0.39, 0.45), 0.06, -0.22, 0.22, INK, 0.05);
    v.extend(arc((0.61, 0.45), 0.06, -0.22, 0.22, INK, 0.05));
    v
}

fn smile() -> Vec<Prim> {
    arc(C, 0.17, 0.32, 0.68, INK, 0.055)
}

fn frown() -> Vec<Prim> {
    arc((0.5, 0.78), 0.17, -0.18, 0.18, INK, 0.055)
}

fn open_mouth() -> Vec<Prim> {
    sector((0.5, 0.56), 0.16, 0.25, 0.75, INK)
}

fn smiley(kind: &str) -> Option<Vec<Prim>> {
    let mut f = Vec::new();
    let fill = match kind {
        "laugh" => {
            f.extend(closed_eyes());
            f.extend(open_mouth());
            YELLOW
        }
        "smile" => {
            f.extend(eyes());
            f.extend(smile());
            YELLOW
        }
        "cry" => {
            f.extend(eyes());
            f.extend(frown());
            f.push(poly(&[(0.37, 0.5), (0.33, 0.6), (0.41, 0.6)], BLUE));
            f.push(dot((0.37, 0.61), 0.04, BLUE));
            YELLOW
        }
        "surprise" => {
            f.extend(eyes());
            f.push(ring((0.5, 0.64), 0.07, INK, 0.05));
            YELLOW
        }
        "boring" => {
            f.push(line((0.33, 0.43), (0.45, 0.43), INK, 0.05));
            f.push(line((0.55, 0.43), (0.67, 0.43), INK, 0.05));
            f.push(line((0.4, 0.64), (0.6, 0.64), INK, 0.055));
            YELLOW
        }
        "angry" => {
            f.extend(eyes());
            f.push(line((0.32, 0.32), (0.45, 0.37), INK, 0.05));
            f.push(line((0.68, 0.32), (0.55, 0.37), INK, 0.05));
            f.extend(frown());
            ORANGE
        }
        "embarrass" => {
            f.extend(eyes());
            f.push(dot((0.32, 0.54), 0.05, PINK));
            f.push(dot((0.68, 0.54), 0.05, PINK));
            f.push(line((0.43, 0.64), (0.57, 0.64), INK, 0.05));
            YELLOW
        }
        "think" => {
            f.extend(eyes());
            f.push(line((0.55, 0.32), (0.67, 0.3), INK, 0.05));
            f.push(line((0.42, 0.65), (0.6, 0.61), INK, 0.055));
            YELLOW
        }
        "love" => {
            f.extend(heart(0.38, 0.42, 0.55, RED));
            f.extend(heart(0.62, 0.42, 0.55, RED));
            f.extend(smile());
            YELLOW
        }
        "sad" => {
            f.extend(eyes());
            f.extend(frown());
            YELLOW
        }
        "cry-laugh" => {
            f.extend(closed_eyes());
            f.extend(open_mouth());
            f.push(dot((0.27, 0.52), 0.045, BLUE));
            f.push(dot((0.73, 0.52), 0.045, BLUE));
            YELLOW
        }
        "adore" => {
            f.push(dot((0.39, 0.43), 0.07, INK));
            f.push(dot((0.61, 0.43), 0.07, INK));
            f.push(dot((0.41, 0.41), 0.025, WHITE));
            f.push(dot((0.63, 0.41), 0.025, WHITE));
            f.extend(smile());
            YELLOW
        }
        "devil" => {
            f.push(poly(&[(0.24, 0.2), (0.36, 0.22), (0.3, 0.32)], PURPLE));
            f.push(poly(&[(0.76, 0.2), (0.64, 0.22), (0.7, 0.32)], PURPLE));
            f.push(line((0.33, 0.37), (0.45, 0.42), WHITE, 0.05));
            f.push(line((0.67, 0.37), (0.55, 0.42), WHITE, 0.05));
            f.extend(arc(C, 0.17, 0.3, 0.7, WHITE, 0.055));
            PURPLE
        }
        "upset" => {
            f.extend(eyes());
            f.push(line((0.32, 0.34), (0.44, 0.31), INK, 0.05));
            f.push(line((0.68, 0.34), (0.56, 0.31), INK, 0.05));
            f.extend(frown());
            YELLOW
        }
        _ => return None,
    };
    // 「恶魔」的角在圆外，先画角再画脸会被盖住：脸放最前。
    Some(face(fill, f))
}

// ---- 箭头 ----

fn arrows(kind: &str) -> Option<Vec<Prim>> {
    let (a, b) = (0.28, 0.72);
    let d = 0.31;
    let e = 0.69;
    let glyph = match kind {
        "left" => arrow((b, 0.5), (a, 0.5), WHITE),
        "right" => arrow((a, 0.5), (b, 0.5), WHITE),
        "up" => arrow((0.5, b), (0.5, a), WHITE),
        "down" => arrow((0.5, a), (0.5, b), WHITE),
        "up-right" => arrow((d, e), (e, d), WHITE),
        "down-right" => arrow((d, d), (e, e), WHITE),
        "down-left" => arrow((e, d), (d, e), WHITE),
        "up-left" => arrow((e, e), (d, d), WHITE),
        "left-right" => {
            let mut v = arrow((0.5, 0.5), (a, 0.5), WHITE);
            v.extend(arrow((0.5, 0.5), (b, 0.5), WHITE));
            v
        }
        "up-down" => {
            let mut v = arrow((0.5, 0.5), (0.5, a), WHITE);
            v.extend(arrow((0.5, 0.5), (0.5, b), WHITE));
            v
        }
        "refresh" => {
            let mut v = arc(C, 0.19, 0.08, 0.86, WHITE, W);
            let tip = on(C, 0.19, 0.08);
            v.push(poly(
                &[
                    (tip.0 + 0.1, tip.1),
                    (tip.0 - 0.04, tip.1 - 0.1),
                    (tip.0 - 0.04, tip.1 + 0.1),
                ],
                WHITE,
            ));
            v
        }
        _ => return None,
    };
    let mut prims = vec![disc(BLUE)];
    prims.extend(glyph);
    Some(prims)
}

// ---- 通用小图形（符号类共用） ----

fn plus(ink: Color) -> Vec<Prim> {
    vec![
        line((0.5, 0.3), (0.5, 0.7), ink, 0.09),
        line((0.3, 0.5), (0.7, 0.5), ink, 0.09),
    ]
}

fn minus(ink: Color) -> Vec<Prim> {
    vec![line((0.3, 0.5), (0.7, 0.5), ink, 0.09)]
}

fn cross(ink: Color) -> Vec<Prim> {
    vec![
        line((0.35, 0.35), (0.65, 0.65), ink, 0.09),
        line((0.65, 0.35), (0.35, 0.65), ink, 0.09),
    ]
}

fn check(ink: Color) -> Vec<Prim> {
    vec![
        line((0.32, 0.52), (0.45, 0.65), ink, 0.09),
        line((0.45, 0.65), (0.69, 0.37), ink, 0.09),
    ]
}

fn pause(ink: Color) -> Vec<Prim> {
    vec![
        rect(0.38, 0.32, 0.46, 0.68, ink),
        rect(0.54, 0.32, 0.62, 0.68, ink),
    ]
}

fn exclam(ink: Color) -> Vec<Prim> {
    vec![
        line((0.5, 0.29), (0.5, 0.58), ink, 0.09),
        dot((0.5, 0.69), 0.05, ink),
    ]
}

fn info(ink: Color) -> Vec<Prim> {
    vec![
        dot((0.5, 0.31), 0.05, ink),
        line((0.5, 0.43), (0.5, 0.7), ink, 0.09),
    ]
}

fn question(ink: Color) -> Vec<Prim> {
    let mut v = arc((0.5, 0.4), 0.11, -0.25, 0.4, ink, 0.08);
    let end = on((0.5, 0.4), 0.11, 0.4);
    v.push(line(end, (0.5, 0.57), ink, 0.08));
    v.push(dot((0.5, 0.69), 0.05, ink));
    v
}

fn equals(ink: Color) -> Vec<Prim> {
    vec![
        line((0.32, 0.43), (0.68, 0.43), ink, 0.08),
        line((0.32, 0.57), (0.68, 0.57), ink, 0.08),
    ]
}

/// 彩色圆底 + 白色图形。
fn badge(bg: Color, glyph: Vec<Prim>) -> Vec<Prim> {
    let mut v = vec![disc(bg)];
    v.extend(glyph);
    v
}

/// 白色圆底（带细边）+ 彩色图形。
fn plate(ink: Color, glyph: Vec<Prim>) -> Vec<Prim> {
    let mut v = vec![Prim::Circle {
        center: C,
        radius: R,
        fill: Some(WHITE),
        stroke: Some((ink, 0.05)),
    }];
    v.extend(glyph);
    v
}

fn lock(ink: Color, open: bool) -> Vec<Prim> {
    let mut v = if open {
        arc((0.42, 0.42), 0.1, -0.25, 0.25, ink, 0.06)
    } else {
        arc((0.5, 0.42), 0.1, -0.25, 0.25, ink, 0.06)
    };
    let x = if open { 0.32 } else { 0.4 };
    v.push(line((x, 0.42), (x, 0.5), ink, 0.06));
    if !open {
        v.push(line((0.6, 0.42), (0.6, 0.5), ink, 0.06));
    }
    v.push(rect(0.33, 0.49, 0.67, 0.72, ink));
    v.push(dot((0.5, 0.59), 0.03, WHITE));
    v
}

fn bars(ink: Color) -> Vec<Prim> {
    vec![
        rect(0.3, 0.52, 0.39, 0.7, ink),
        rect(0.45, 0.36, 0.54, 0.7, ink),
        rect(0.6, 0.44, 0.69, 0.7, ink),
    ]
}

fn line_graph(ink: Color) -> Vec<Prim> {
    vec![
        line((0.29, 0.7), (0.71, 0.7), ink, 0.04),
        line((0.29, 0.62), (0.42, 0.47), ink, 0.06),
        line((0.42, 0.47), (0.54, 0.56), ink, 0.06),
        line((0.54, 0.56), (0.7, 0.34), ink, 0.06),
    ]
}

fn pie(ink: Color) -> Vec<Prim> {
    let mut v = vec![ring(C, 0.2, ink, 0.06)];
    v.extend(sector(C, 0.2, 0.0, 0.3, ink));
    v
}

fn symbols(id: &str) -> Option<Vec<Prim>> {
    Some(match id {
        // 学术
        "c_symbol_quote" => badge(TEAL, vec![text("“", 0.62, WHITE)]),
        "c_symbol_apostrophe" => badge(TEAL, vec![text("‘", 0.62, WHITE)]),
        "symbol-question" => plate(TEAL, question(TEAL)),
        "symbol-attention" => {
            let mut v = vec![poly(&[(0.5, 0.14), (0.88, 0.8), (0.12, 0.8)], ORANGE)];
            v.push(line((0.5, 0.36), (0.5, 0.58), WHITE, 0.08));
            v.push(dot((0.5, 0.68), 0.045, WHITE));
            v
        }
        "symbol-pause" => plate(TEAL, pause(TEAL)),
        "symbol-wrong" => plate(RED, cross(RED)),
        "symbol-about" => plate(TEAL, info(TEAL)),
        "symbol-plus" => plate(TEAL, plus(TEAL)),
        "symbol-minus" => plate(TEAL, minus(TEAL)),
        "symbol-divide" => {
            let mut v = minus(TEAL);
            v.push(dot((0.5, 0.36), 0.05, TEAL));
            v.push(dot((0.5, 0.64), 0.05, TEAL));
            plate(TEAL, v)
        }
        "symbol-equality" => plate(TEAL, equals(TEAL)),
        "symbol-right" => plate(GREEN, check(GREEN)),
        "symbol-code" => plate(
            INDIGO,
            vec![
                line((0.4, 0.36), (0.28, 0.5), INDIGO, 0.065),
                line((0.28, 0.5), (0.4, 0.64), INDIGO, 0.065),
                line((0.6, 0.36), (0.72, 0.5), INDIGO, 0.065),
                line((0.72, 0.5), (0.6, 0.64), INDIGO, 0.065),
                line((0.54, 0.32), (0.46, 0.68), INDIGO, 0.05),
            ],
        ),
        "symbol-not-equality" => {
            let mut v = equals(TEAL);
            v.push(line((0.58, 0.3), (0.42, 0.7), TEAL, 0.06));
            plate(TEAL, v)
        }
        // 社交
        "c_symbol_broken_heart" => {
            let mut v = heart(0.5, 0.5, 1.45, RED);
            v.push(line((0.52, 0.3), (0.45, 0.45), WHITE, 0.045));
            v.push(line((0.45, 0.45), (0.55, 0.55), WHITE, 0.045));
            v.push(line((0.55, 0.55), (0.49, 0.7), WHITE, 0.045));
            v
        }
        "c_symbol_contact" => badge(
            PURPLE,
            vec![
                dot((0.5, 0.4), 0.09, WHITE),
                poly(
                    &[
                        (0.31, 0.7),
                        (0.36, 0.56),
                        (0.5, 0.52),
                        (0.64, 0.56),
                        (0.69, 0.7),
                    ],
                    WHITE,
                ),
            ],
        ),
        "symbol-no-entry" => badge(RED, vec![rect(0.28, 0.45, 0.72, 0.55, WHITE)]),
        "symbol-notice" => {
            // 铃铛
            let mut v = vec![disc(ORANGE)];
            v.extend(sector((0.5, 0.52), 0.18, -0.25, 0.25, WHITE));
            v.push(rect(0.32, 0.52, 0.68, 0.62, WHITE));
            v.push(dot((0.5, 0.68), 0.04, WHITE));
            v.push(dot((0.5, 0.31), 0.03, WHITE));
            v
        }
        "symbol-rss" => {
            let mut v = vec![disc(ORANGE), dot((0.35, 0.65), 0.05, WHITE)];
            v.extend(arc((0.33, 0.67), 0.16, 0.0, 0.25, WHITE, 0.06));
            v.extend(arc((0.33, 0.67), 0.3, 0.0, 0.25, WHITE, 0.06));
            v
        }
        "symbol_forward" => {
            let mut v = vec![disc(PURPLE)];
            v.extend(arc((0.6, 0.7), 0.27, 0.75, 1.0, WHITE, W));
            v.extend(arrow((0.58, 0.43), (0.72, 0.43), WHITE));
            v
        }
        "symbol-share" => badge(
            PURPLE,
            vec![
                line((0.34, 0.5), (0.64, 0.34), WHITE, 0.05),
                line((0.34, 0.5), (0.64, 0.66), WHITE, 0.05),
                dot((0.34, 0.5), 0.07, WHITE),
                dot((0.64, 0.34), 0.07, WHITE),
                dot((0.64, 0.66), 0.07, WHITE),
            ],
        ),
        "symbol-comment" => badge(
            PURPLE,
            vec![
                rect(0.29, 0.32, 0.71, 0.6, WHITE),
                poly(&[(0.36, 0.59), (0.48, 0.59), (0.36, 0.71)], WHITE),
            ],
        ),
        // 符号
        "c_symbol_heart" => heart(0.5, 0.5, 1.45, RED),
        "c_symbol_like" => badge(
            BLUE,
            vec![
                rect(0.29, 0.47, 0.37, 0.7, WHITE),
                poly(
                    &[
                        (0.41, 0.47),
                        (0.52, 0.28),
                        (0.58, 0.31),
                        (0.55, 0.45),
                        (0.7, 0.45),
                        (0.7, 0.7),
                        (0.41, 0.7),
                    ],
                    WHITE,
                ),
            ],
        ),
        "c_symbol_dislike" => badge(
            GRAY,
            vec![
                rect(0.29, 0.3, 0.37, 0.53, WHITE),
                poly(
                    &[
                        (0.41, 0.53),
                        (0.52, 0.72),
                        (0.58, 0.69),
                        (0.55, 0.55),
                        (0.7, 0.55),
                        (0.7, 0.3),
                        (0.41, 0.3),
                    ],
                    WHITE,
                ),
            ],
        ),
        "symbol-pin" => badge(
            RED,
            vec![
                dot((0.5, 0.4), 0.13, WHITE),
                poly(&[(0.41, 0.48), (0.59, 0.48), (0.5, 0.74)], WHITE),
                dot((0.5, 0.4), 0.05, RED),
            ],
        ),
        "symbol-idea" => badge(
            YELLOW,
            vec![
                dot((0.5, 0.43), 0.15, WHITE),
                rect(0.43, 0.54, 0.57, 0.64, WHITE),
                rect(0.45, 0.66, 0.55, 0.7, WHITE),
            ],
        ),
        "symbol-lightning" => badge(
            ORANGE,
            vec![
                poly(&[(0.55, 0.22), (0.36, 0.53), (0.52, 0.53)], WHITE),
                poly(&[(0.48, 0.47), (0.64, 0.47), (0.45, 0.78)], WHITE),
            ],
        ),
        "c_symbol_hourglass" => badge(
            TEAL,
            vec![
                rect(0.33, 0.27, 0.67, 0.32, WHITE),
                rect(0.33, 0.68, 0.67, 0.73, WHITE),
                poly(&[(0.37, 0.32), (0.63, 0.32), (0.5, 0.5)], WHITE),
                poly(&[(0.5, 0.5), (0.63, 0.68), (0.37, 0.68)], WHITE),
            ],
        ),
        "c_symbol_telephone" => {
            let mut v = vec![disc(GREEN)];
            v.extend(arc((0.58, 0.42), 0.22, 0.5, 0.78, WHITE, 0.09));
            v.push(dot((0.38, 0.36), 0.06, WHITE));
            v.push(dot((0.64, 0.63), 0.06, WHITE));
            v
        }
        "c_symbol_pen" => badge(
            INDIGO,
            vec![
                poly(&[(0.6, 0.27), (0.73, 0.4), (0.43, 0.7), (0.3, 0.57)], WHITE),
                poly(&[(0.3, 0.57), (0.43, 0.7), (0.27, 0.73)], WHITE),
            ],
        ),
        "c_symbol_music" => badge(
            PINK,
            vec![
                dot((0.4, 0.66), 0.075, WHITE),
                dot((0.63, 0.6), 0.075, WHITE),
                line((0.46, 0.66), (0.46, 0.33), WHITE, 0.05),
                line((0.69, 0.6), (0.69, 0.27), WHITE, 0.05),
                line((0.46, 0.33), (0.69, 0.27), WHITE, 0.08),
            ],
        ),
        "symbol-entertainment" => badge(
            PURPLE,
            vec![
                rect(0.27, 0.4, 0.73, 0.64, WHITE),
                line((0.35, 0.52), (0.45, 0.52), PURPLE, 0.04),
                line((0.4, 0.47), (0.4, 0.57), PURPLE, 0.04),
                dot((0.6, 0.49), 0.03, PURPLE),
                dot((0.66, 0.56), 0.03, PURPLE),
            ],
        ),
        "symbol-100" => badge(RED, vec![text("100", 0.34, WHITE)]),
        "c_symbol_flight" => badge(
            BLUE,
            vec![
                line((0.5, 0.24), (0.5, 0.74), WHITE, 0.08),
                poly(&[(0.5, 0.4), (0.76, 0.56), (0.5, 0.52)], WHITE),
                poly(&[(0.5, 0.4), (0.5, 0.52), (0.24, 0.56)], WHITE),
                poly(&[(0.5, 0.64), (0.6, 0.74), (0.4, 0.74)], WHITE),
            ],
        ),
        "symbol-run" => badge(
            GREEN,
            vec![
                dot((0.56, 0.28), 0.06, WHITE),
                line((0.53, 0.37), (0.46, 0.55), WHITE, 0.06),
                line((0.46, 0.55), (0.56, 0.72), WHITE, 0.055),
                line((0.46, 0.55), (0.34, 0.7), WHITE, 0.055),
                line((0.51, 0.42), (0.63, 0.5), WHITE, 0.05),
                line((0.51, 0.42), (0.38, 0.45), WHITE, 0.05),
            ],
        ),
        "symbol-exclam" => plate(ORANGE, exclam(ORANGE)),
        "symbol-info" => plate(BLUE, info(BLUE)),
        "c_simbol-plus" => badge(GREEN, plus(WHITE)),
        "c_simbol-minus" => badge(RED, minus(WHITE)),
        "c_simbol-question" => badge(BLUE, question(WHITE)),
        "c_simbol-info" => badge(BLUE, info(WHITE)),
        "c_simbol-wrong" => badge(RED, cross(WHITE)),
        "c_simbol-right" => badge(GREEN, check(WHITE)),
        "c_simbol-pause" => badge(ORANGE, pause(WHITE)),
        "c_simbol-exclam" => badge(ORANGE, exclam(WHITE)),
        "c_symbol_drink" => badge(
            TEAL,
            vec![
                poly(
                    &[(0.3, 0.32), (0.7, 0.32), (0.62, 0.72), (0.38, 0.72)],
                    WHITE,
                ),
                line((0.55, 0.32), (0.66, 0.2), WHITE, 0.04),
            ],
        ),
        "c_symbol_line_graph" => plate(BLUE, line_graph(BLUE)),
        "c_symbol_medals" => {
            let mut v = vec![
                poly(
                    &[(0.34, 0.14), (0.46, 0.14), (0.54, 0.4), (0.44, 0.44)],
                    BLUE,
                ),
                poly(
                    &[(0.54, 0.14), (0.66, 0.14), (0.56, 0.44), (0.46, 0.4)],
                    RED,
                ),
                dot((0.5, 0.62), 0.2, YELLOW),
            ];
            v.push(ring((0.5, 0.62), 0.12, WHITE, 0.04));
            v
        }
        "c_symbol_thermometer" => plate(
            RED,
            vec![
                line((0.5, 0.28), (0.5, 0.6), GRAY, 0.11),
                line((0.5, 0.45), (0.5, 0.6), RED, 0.07),
                dot((0.5, 0.66), 0.09, RED),
            ],
        ),
        "c_symbol_money" => badge(GREEN, vec![text("$", 0.56, WHITE)]),
        "c_symbol_bar_chart" => plate(INDIGO, bars(INDIGO)),
        "c_symbol_pie_chart" => plate(ORANGE, pie(ORANGE)),
        "c_symbol_shopping_cart" => badge(
            BLUE,
            vec![
                line((0.24, 0.32), (0.32, 0.32), WHITE, 0.05),
                poly(
                    &[(0.32, 0.36), (0.74, 0.36), (0.68, 0.56), (0.37, 0.56)],
                    WHITE,
                ),
                dot((0.4, 0.67), 0.05, WHITE),
                dot((0.64, 0.67), 0.05, WHITE),
            ],
        ),
        "c_symbol_exercise" => badge(
            ORANGE,
            vec![
                line((0.36, 0.5), (0.64, 0.5), WHITE, 0.06),
                rect(0.27, 0.36, 0.35, 0.64, WHITE),
                rect(0.65, 0.36, 0.73, 0.64, WHITE),
            ],
        ),
        "c_symbol_trophy" => {
            let mut v = vec![disc(YELLOW)];
            v.push(poly(
                &[(0.34, 0.28), (0.66, 0.28), (0.6, 0.52), (0.4, 0.52)],
                WHITE,
            ));
            v.extend(arc((0.34, 0.37), 0.07, 0.5, 1.0, WHITE, 0.04));
            v.extend(arc((0.66, 0.37), 0.07, 0.0, 0.5, WHITE, 0.04));
            v.push(rect(0.47, 0.52, 0.53, 0.64, WHITE));
            v.push(rect(0.38, 0.64, 0.62, 0.71, WHITE));
            v
        }
        "symbol-unlock" => badge(GREEN, lock(WHITE, true)),
        "c_symbol_lock" => badge(GRAY, lock(WHITE, false)),
        "symbol-diamond" => badge(
            INDIGO,
            vec![
                poly(
                    &[(0.36, 0.33), (0.64, 0.33), (0.73, 0.43), (0.27, 0.43)],
                    WHITE,
                ),
                poly(&[(0.27, 0.45), (0.73, 0.45), (0.5, 0.73)], WHITE),
            ],
        ),
        _ => return None,
    })
}

fn weekday(day: &str) -> Option<Vec<Prim>> {
    let (label, weekend) = match day {
        "sun" => ("日", true),
        "mon" => ("一", false),
        "tue" => ("二", false),
        "wed" => ("三", false),
        "thu" => ("四", false),
        "fri" => ("五", false),
        "sat" => ("六", true),
        _ => return None,
    };
    let top = if weekend { RED } else { BLUE };
    Some(vec![
        rect(0.16, 0.2, 0.84, 0.84, WHITE),
        rect(0.16, 0.2, 0.84, 0.38, top),
        line((0.16, 0.2), (0.16, 0.84), GRAY, 0.03),
        line((0.84, 0.2), (0.84, 0.84), GRAY, 0.03),
        line((0.16, 0.84), (0.84, 0.84), GRAY, 0.03),
        Prim::Text {
            text: label.to_string(),
            size: 0.4,
            color: Color::rgb(0x33, 0x33, 0x33),
        },
    ])
}

/// 这些标记的画法；不认识返回 `None`。
pub(crate) fn art(id: &str) -> Option<Vec<Prim>> {
    if let Some(kind) = id.strip_prefix("smiley-") {
        return smiley(kind);
    }
    if let Some(kind) = id.strip_prefix("arrow-") {
        return arrows(kind);
    }
    if let Some(day) = id.strip_prefix("week-") {
        return weekday(day);
    }
    if let Some(color) = id.strip_prefix("half-star-") {
        return tint(color).map(half_star);
    }
    symbols(id)
}
