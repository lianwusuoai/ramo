//! 标记的画法。
//!
//! 原版的标记图标是它的内置素材，不在文件里，也不能拷贝。这里的图形是本软件自己画的，
//! 只按标记 ID 的含义（优先级几、进度多少、什么颜色的旗子）来画。
//! 用简单的几何图元表示，导出和窗口照着画，结果一致。
//!
//! 优先级用色块加数字、任务进度用扇形，这两个思路参考了 MindCraft（MIT 许可，
//! Copyright (c) 2026 MindCraft Contributors）；图形和配色是重新做的。

use crate::Color;

/// 一个图元。坐标在边长为 1 的方格里，方格就是标记占的位置。
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Circle {
        center: (f32, f32),
        radius: f32,
        fill: Option<Color>,
        /// 描边的颜色和线宽。
        stroke: Option<(Color, f32)>,
    },
    /// 凸多边形。
    Polygon {
        points: Vec<(f32, f32)>,
        fill: Color,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        color: Color,
        width: f32,
    },
    /// 在方格正中的文字，`size` 是字号。
    Text {
        text: String,
        size: f32,
        color: Color,
    },
}

/// 一个标记的画法。
#[derive(Clone, Debug, PartialEq)]
pub struct MarkerArt {
    pub prims: Vec<Prim>,
    /// 本软件不认识这个标记，画的是占位的圆圈。
    pub placeholder: bool,
}

const WHITE: Color = Color::rgb(255, 255, 255);
const CENTER: (f32, f32) = (0.5, 0.5);
/// 图形本身的半径。外面留一圈白边，标记互相叠着时能分开。
const R: f32 = 0.375;

fn tint(name: &str) -> Option<Color> {
    Some(match name {
        "red" => Color::rgb(0xe5, 0x48, 0x4d),
        "orange" => Color::rgb(0xf2, 0x8c, 0x38),
        "yellow" => Color::rgb(0xe3, 0xb0, 0x0c),
        "green" => Color::rgb(0x2f, 0xa3, 0x6b),
        "blue" => Color::rgb(0x3b, 0x82, 0xf6),
        "purple" => Color::rgb(0x8b, 0x5c, 0xf6),
        "gray" | "grey" => Color::rgb(0x8a, 0x8f, 0x98),
        "dark-blue" => Color::rgb(0x1e, 0x4f, 0xb5),
        "dark-green" => Color::rgb(0x1c, 0x6b, 0x45),
        "dark-purple" => Color::rgb(0x5b, 0x34, 0xb0),
        "dark-gray" => Color::rgb(0x4a, 0x4f, 0x57),
        _ => return None,
    })
}

fn disc(fill: Color) -> Prim {
    Prim::Circle {
        center: CENTER,
        radius: R,
        fill: Some(fill),
        stroke: None,
    }
}

/// 以方格中心为圆心、`radius` 为半径、从正上方顺时针转 `turn` 圈的点。
fn on_circle(turn: f32, radius: f32) -> (f32, f32) {
    let angle = std::f32::consts::TAU * turn;
    (0.5 + angle.sin() * radius, 0.5 - angle.cos() * radius)
}

fn priority(level: u8) -> Vec<Prim> {
    let fill = match level {
        1 => "red",
        2 => "orange",
        3 => "yellow",
        4 => "green",
        5 => "blue",
        6 => "purple",
        _ => "gray",
    };
    vec![
        disc(tint(fill).unwrap_or(Color::BLACK)),
        Prim::Text {
            text: level.to_string(),
            size: 0.5,
            color: WHITE,
        },
    ]
}

/// 任务进度，`eighths` 是完成了八分之几。
fn progress(eighths: u8) -> Vec<Prim> {
    let ink = Color::rgb(0x2f, 0xa3, 0x6b);
    if eighths >= 8 {
        let stroke = |from, to| Prim::Line {
            from,
            to,
            color: WHITE,
            width: 0.09,
        };
        return vec![
            disc(ink),
            stroke((0.32, 0.5), (0.45, 0.63)),
            stroke((0.45, 0.63), (0.69, 0.37)),
        ];
    }
    let mut prims = vec![Prim::Circle {
        center: CENTER,
        radius: R,
        fill: Some(WHITE),
        stroke: Some((ink, 0.07)),
    }];
    // 同一凸扇区一次填充，避免相邻三角形各自抗锯齿产生放射状白缝。
    let slices = u16::from(eighths) * 4;
    for start in (0..slices).step_by(16) {
        let end = (start + 16).min(slices);
        let points = std::iter::once(CENTER)
            .chain((start..=end).map(|i| on_circle(f32::from(i) / 32., R)))
            .collect();
        prims.push(Prim::Polygon { points, fill: ink });
    }
    prims
}

/// 彩色圆底上的白色图形：把画满方格的图形缩小一圈放进圆里。
fn on_disc(fill: Color, glyph: fn(Color) -> Vec<Prim>) -> Vec<Prim> {
    const K: f32 = 0.6;
    let at = |(x, y): (f32, f32)| (0.5 + (x - 0.5) * K, 0.5 + (y - 0.5) * K);
    let mut prims = vec![disc(fill)];
    prims.extend(glyph(WHITE).into_iter().map(|prim| match prim {
        Prim::Circle {
            center,
            radius,
            fill,
            stroke,
        } => Prim::Circle {
            center: at(center),
            radius: radius * K,
            fill,
            stroke: stroke.map(|(c, w)| (c, w * K)),
        },
        Prim::Polygon { points, fill } => Prim::Polygon {
            points: points.into_iter().map(at).collect(),
            fill,
        },
        Prim::Line {
            from,
            to,
            color,
            width,
        } => Prim::Line {
            from: at(from),
            to: at(to),
            color,
            width: width * K,
        },
        text => text,
    }));
    prims
}

fn flag(color: Color) -> Vec<Prim> {
    vec![
        Prim::Line {
            from: (0.3, 0.16),
            to: (0.3, 0.86),
            color,
            width: 0.08,
        },
        Prim::Polygon {
            points: vec![(0.3, 0.18), (0.82, 0.36), (0.3, 0.56)],
            fill: color,
        },
    ]
}

fn star(color: Color) -> Vec<Prim> {
    // 五角星不是凸的：拆成中间的五边形和五个尖角。
    let inner: Vec<(f32, f32)> = (0..5)
        .map(|i| on_circle((f32::from(i as u8) + 0.5) / 5.0, R * 0.42))
        .collect();
    let mut prims = vec![Prim::Polygon {
        points: inner.clone(),
        fill: color,
    }];
    for i in 0..5usize {
        let tip = on_circle(i as f32 / 5.0, R * 1.05);
        prims.push(Prim::Polygon {
            points: vec![inner[(i + 4) % 5], tip, inner[i]],
            fill: color,
        });
    }
    prims
}

fn person(color: Color) -> Vec<Prim> {
    let shoulders: Vec<(f32, f32)> = (0..=8)
        .map(|i| {
            let turn = -0.25 + f32::from(i as u8) / 16.0;
            let (x, y) = on_circle(turn, 0.3);
            (x, y + 0.36)
        })
        .collect();
    vec![
        Prim::Circle {
            center: (0.5, 0.33),
            radius: 0.15,
            fill: Some(color),
            stroke: None,
        },
        Prim::Polygon {
            points: shoulders,
            fill: color,
        },
    ]
}

fn tag(color: Color) -> Vec<Prim> {
    vec![
        Prim::Polygon {
            points: vec![
                (0.16, 0.3),
                (0.62, 0.3),
                (0.86, 0.5),
                (0.62, 0.7),
                (0.16, 0.7),
            ],
            fill: color,
        },
        Prim::Circle {
            center: (0.66, 0.5),
            radius: 0.05,
            fill: Some(WHITE),
            stroke: None,
        },
    ]
}

/// 主题右侧的信息图标（笔记、链接、附件、评论、语音），用 `ink` 描线。
/// 图形是本项目自己画的。不是信息图标时返回 `None`。
pub fn info_art(id: &str, ink: Color) -> Option<Vec<Prim>> {
    let line = |from, to| Prim::Line {
        from,
        to,
        color: ink,
        width: 0.08,
    };
    let path = |points: &[(f32, f32)]| -> Vec<Prim> {
        points.windows(2).map(|p| line(p[0], p[1])).collect()
    };
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=10)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 10.0).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    Some(match id {
        "mm-email" | "mm-grid-file" | "mm-photo" => {
            let mut out = path(&[
                (0.09, 0.18),
                (0.91, 0.18),
                (0.91, 0.82),
                (0.09, 0.82),
                (0.09, 0.18),
            ]);
            match id {
                "mm-email" => out.extend(path(&[(0.09, 0.2), (0.5, 0.55), (0.91, 0.2)])),
                "mm-grid-file" => out.extend([
                    line((0.09, 0.42), (0.91, 0.42)),
                    line((0.4, 0.42), (0.4, 0.82)),
                    line((0.09, 0.62), (0.91, 0.62)),
                ]),
                _ => {
                    out.extend(path(&[(0.1, 0.7), (0.36, 0.44), (0.7, 0.8)]));
                    out.push(Prim::Circle {
                        center: (0.7, 0.38),
                        radius: 0.09,
                        fill: Some(ink),
                        stroke: None,
                    });
                }
            }
            out
        }
        "mm-web" => {
            let mut out = vec![
                Prim::Circle {
                    center: (0.5, 0.5),
                    radius: 0.41,
                    fill: None,
                    stroke: Some((ink, 0.08)),
                },
                line((0.1, 0.5), (0.9, 0.5)),
            ];
            for sign in [-1., 1.] {
                out.extend(path(&[
                    (0.5, 0.09),
                    (0.5 + sign * 0.14, 0.29),
                    (0.5 + sign * 0.16, 0.5),
                    (0.5 + sign * 0.14, 0.71),
                    (0.5, 0.91),
                ]));
            }
            out
        }
        "mm-document" => {
            let mut out = path(&[
                (0.18, 0.09),
                (0.6, 0.09),
                (0.82, 0.31),
                (0.82, 0.91),
                (0.18, 0.91),
                (0.18, 0.09),
            ]);
            out.extend([
                line((0.31, 0.47), (0.69, 0.47)),
                line((0.31, 0.68), (0.6, 0.68)),
            ]);
            out
        }
        "mm-play" => vec![Prim::Polygon {
            points: vec![(0.24, 0.1), (0.88, 0.5), (0.24, 0.9)],
            fill: ink,
        }],
        // 三行字。
        "mm-note" => vec![
            line((0.12, 0.25), (0.88, 0.25)),
            line((0.12, 0.5), (0.88, 0.5)),
            line((0.12, 0.75), (0.6, 0.75)),
        ],
        // 方框和指向右上的箭头：打开外部地址。
        "mm-link" => {
            let mut out = path(&[
                (0.46, 0.2),
                (0.14, 0.2),
                (0.14, 0.88),
                (0.82, 0.88),
                (0.82, 0.56),
            ]);
            out.push(line((0.42, 0.6), (0.88, 0.12)));
            out.extend(path(&[(0.6, 0.12), (0.88, 0.12), (0.88, 0.4)]));
            out
        }
        // 圆点加向右的箭头：跳到别的主题。
        "mm-topic-link" => {
            let mut out = path(&arc(0.5, 0.5, 0.4, 40.0, 320.0));
            out.push(line((0.36, 0.5), (0.94, 0.5)));
            out.extend(path(&[(0.76, 0.33), (0.94, 0.5), (0.76, 0.67)]));
            out
        }
        // 书签带子。
        "mm-bookmark" => path(&[
            (0.24, 0.1),
            (0.76, 0.1),
            (0.76, 0.9),
            (0.5, 0.68),
            (0.24, 0.9),
            (0.24, 0.1),
        ]),
        // 两个叠着的方框：同一个主题放在几处。
        "mm-sync" => {
            let mut out = path(&[
                (0.1, 0.1),
                (0.64, 0.1),
                (0.64, 0.64),
                (0.1, 0.64),
                (0.1, 0.1),
            ]);
            out.extend(path(&[
                (0.8, 0.36),
                (0.9, 0.36),
                (0.9, 0.9),
                (0.36, 0.9),
                (0.36, 0.8),
            ]));
            out
        }
        // 回形针。
        "mm-attachment" => {
            let mut points = vec![(0.72, 0.26), (0.72, 0.66)];
            points.extend(arc(0.5, 0.66, 0.22, 0.0, 180.0));
            points.push((0.28, 0.26));
            points.extend(arc(0.43, 0.26, 0.15, 180.0, 360.0));
            points.push((0.58, 0.62));
            points.extend(arc(0.5, 0.62, 0.08, 0.0, 180.0));
            points.push((0.42, 0.32));
            path(&points)
        }
        // 对话框。
        "mm-comment" => path(&[
            (0.1, 0.16),
            (0.9, 0.16),
            (0.9, 0.7),
            (0.5, 0.7),
            (0.3, 0.9),
            (0.3, 0.7),
            (0.1, 0.7),
            (0.1, 0.16),
        ]),
        // 三段声波。
        "mm-audio" => vec![
            line((0.18, 0.38), (0.18, 0.62)),
            line((0.39, 0.16), (0.39, 0.84)),
            line((0.6, 0.3), (0.6, 0.7)),
            line((0.81, 0.4), (0.81, 0.6)),
        ],
        _ => return None,
    })
}

/// 按标记 ID 给出画法。不认识的 ID 画一个空心圆圈，并标明是占位。
pub fn marker_art(id: &str) -> MarkerArt {
    // 本软件自创的内部标记：已取消任务（不属于原版标记体系）。
    if id == "mm-task-cancelled" {
        let gray = Color::rgb(0x8a, 0x8f, 0x98);
        return MarkerArt {
            prims: vec![
                disc(gray),
                Prim::Line {
                    from: (0.34, 0.34),
                    to: (0.66, 0.66),
                    color: WHITE,
                    width: 0.09,
                },
                Prim::Line {
                    from: (0.66, 0.34),
                    to: (0.34, 0.66),
                    color: WHITE,
                    width: 0.09,
                },
            ],
            placeholder: false,
        };
    }
    let known = match id.split_once('-') {
        Some(("priority", level)) => level.parse::<u8>().ok().map(priority),
        Some(("task", step)) => match step {
            "start" => Some(0),
            "oct" => Some(1),
            "quarter" => Some(2),
            "3oct" => Some(3),
            "half" => Some(4),
            "5oct" => Some(5),
            "3quar" => Some(6),
            "7oct" => Some(7),
            "done" => Some(8),
            _ => None,
        }
        .map(progress),
        Some(("flag", color)) => tint(color).map(|c| on_disc(c, flag)),
        Some(("star", color)) => tint(color).map(|c| on_disc(c, star)),
        Some(("people", color)) => tint(color).map(|c| on_disc(c, person)),
        Some(("tag", color)) => tint(color).map(tag),
        _ => None,
    }
    .or_else(|| crate::marker_set::art(id));
    let placeholder = known.is_none();
    let mut prims = vec![Prim::Circle {
        center: CENTER,
        radius: 0.5,
        fill: Some(WHITE),
        stroke: None,
    }];
    prims.extend(known.unwrap_or_else(|| {
        vec![Prim::Circle {
            center: CENTER,
            radius: R * 0.8,
            fill: None,
            stroke: Some((Color::rgb(0x8a, 0x8f, 0x98), 0.08)),
        }]
    }));
    MarkerArt { prims, placeholder }
}

#[cfg(test)]
mod tests {
    use super::{Prim, marker_art};

    /// 内置标记表里的每个标记都有自己的画法，不画占位圆圈；
    /// 图形都落在标记方格里，多边形不退化。
    #[test]
    fn every_builtin_marker_has_its_own_art() {
        let ids = [
            "smiley-laugh",
            "smiley-smile",
            "smiley-cry",
            "smiley-surprise",
            "smiley-boring",
            "smiley-angry",
            "smiley-embarrass",
            "smiley-think",
            "smiley-love",
            "smiley-sad",
            "smiley-cry-laugh",
            "smiley-adore",
            "smiley-devil",
            "smiley-upset",
            "arrow-left",
            "arrow-right",
            "arrow-up",
            "arrow-down",
            "arrow-left-right",
            "arrow-up-down",
            "arrow-refresh",
            "arrow-up-right",
            "arrow-down-right",
            "arrow-down-left",
            "arrow-up-left",
            "c_symbol_quote",
            "c_symbol_apostrophe",
            "symbol-question",
            "symbol-attention",
            "symbol-pause",
            "symbol-wrong",
            "symbol-about",
            "symbol-plus",
            "symbol-minus",
            "symbol-divide",
            "symbol-equality",
            "symbol-right",
            "symbol-code",
            "symbol-not-equality",
            "c_symbol_broken_heart",
            "c_symbol_contact",
            "symbol-no-entry",
            "symbol-notice",
            "symbol-rss",
            "symbol_forward",
            "symbol-share",
            "symbol-comment",
            "c_symbol_heart",
            "c_symbol_like",
            "c_symbol_dislike",
            "symbol-pin",
            "symbol-idea",
            "symbol-lightning",
            "c_symbol_hourglass",
            "c_symbol_telephone",
            "c_symbol_pen",
            "c_symbol_music",
            "symbol-entertainment",
            "symbol-100",
            "c_symbol_flight",
            "symbol-run",
            "symbol-exclam",
            "symbol-info",
            "c_simbol-plus",
            "c_simbol-minus",
            "c_simbol-question",
            "c_simbol-info",
            "c_simbol-wrong",
            "c_simbol-right",
            "c_simbol-pause",
            "c_symbol_drink",
            "c_symbol_line_graph",
            "c_symbol_medals",
            "c_symbol_thermometer",
            "c_symbol_money",
            "c_symbol_bar_chart",
            "c_simbol-exclam",
            "c_symbol_pie_chart",
            "c_symbol_shopping_cart",
            "c_symbol_exercise",
            "c_symbol_trophy",
            "symbol-unlock",
            "c_symbol_lock",
            "symbol-diamond",
            "week-sun",
            "week-mon",
            "week-tue",
            "week-wed",
            "week-thu",
            "week-fri",
            "week-sat",
            "half-star-green",
            "half-star-red",
            "half-star-yellow",
            "half-star-purple",
            "half-star-blue",
            "half-star-gray",
        ];
        let inside = |p: (f32, f32)| (-0.01..=1.01).contains(&p.0) && (-0.01..=1.01).contains(&p.1);
        for id in ids {
            let art = marker_art(id);
            assert!(!art.placeholder, "{id} 还是占位图形");
            assert!(art.prims.len() >= 2, "{id} 没有画东西");
            for prim in &art.prims {
                match prim {
                    Prim::Polygon { points, .. } => {
                        assert!(points.len() >= 3, "{id} 有退化的多边形");
                        assert!(points.iter().all(|p| inside(*p)), "{id} 画出了方格");
                    }
                    Prim::Line { from, to, .. } => {
                        assert!(inside(*from) && inside(*to), "{id} 画出了方格");
                    }
                    Prim::Circle { center, radius, .. } => {
                        assert!(inside(*center) && *radius <= 0.5, "{id} 画出了方格");
                    }
                    Prim::Text { .. } => {}
                }
            }
        }
        assert!(marker_art("no-such-marker").placeholder);
    }
}

/// 主题链接只看地址本身，绝不访问文件或网站。保持原来的图标标识和点击范围。
pub fn topic_info_art(
    id: &str,
    ink: Color,
    doc: &mm_model::Document,
    key: mm_model::TopicKey,
) -> Option<Vec<Prim>> {
    if id != "mm-link" {
        return info_art(id, ink);
    }
    let href = doc
        .topic(key)
        .and_then(|t| t.extra.get("href")?.as_str())
        .unwrap_or_default();
    info_art(link_symbol(href), ink)
}

fn link_symbol(href: &str) -> &'static str {
    let clean = href.trim().split(['?', '#']).next().unwrap_or_default();
    let (scheme, tail) = clean.split_once(':').unwrap_or(("", clean));
    if scheme.eq_ignore_ascii_case("mailto") {
        return "mm-email";
    }
    let site = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
    // 不能把 example.zip 这样的域名当成文件。
    let path = if site {
        tail.trim_start_matches('/')
            .split_once('/')
            .map_or("", |(_, p)| p)
    } else {
        clean
    };
    let suffix = path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|v| v.rsplit_once('.'))
        .map_or("", |(_, s)| s);
    if suffix.len() <= 8 {
        match suffix.to_ascii_lowercase().as_str() {
            "xmind" | "mm" | "mmap" => return "mm-topic-link",
            "jpg" | "jpeg" | "gif" | "webp" | "png" | "bmp" | "svg" | "heic" => return "mm-photo",
            "xls" | "xlsx" | "ods" | "csv" | "tsv" => return "mm-grid-file",
            "pdf" | "doc" | "docx" | "txt" | "md" | "ppt" | "pptx" | "odt" | "rtf" => {
                return "mm-document";
            }
            "mp4" | "mov" | "mp3" | "m4a" | "wav" | "ogg" | "webm" => return "mm-play",
            _ => {}
        }
    }
    if site { "mm-web" } else { "mm-link" }
}

#[cfg(test)]
mod link_symbols {
    use super::*;
    #[test]
    fn link_icons_use_the_path_not_the_query_or_hostname() {
        for (href, symbol) in [
            ("https://sample.pdf?next=/dir/image.png", "mm-web"),
            ("HTTPS://example.org/1.XLSX?download", "mm-grid-file"),
            ("mailto:a@b.com", "mm-email"),
            ("file:///tmp/slides.pdf#page=1", "mm-document"),
            ("C:\\a\\b.PNG", "mm-photo"),
            ("../files/idea.xmind#topic", "mm-topic-link"),
            ("music.ogg", "mm-play"),
            ("custom:unknown", "mm-link"),
        ] {
            assert_eq!(link_symbol(href), symbol);
            assert!(info_art(symbol, Color::rgb(12, 34, 56)).is_some());
        }
    }
}
