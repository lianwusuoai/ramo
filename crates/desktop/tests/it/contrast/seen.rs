//! 读出画面上每段文字的颜色，以及它底下真正压着的颜色。

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    pub ink: Color,
    pub under: Color,
}

pub(super) type Texts = BTreeMap<String, Seen>;

impl Seen {
    /// WCAG 2 对比度。
    pub fn ratio(self) -> f32 {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let light = |c: Color| 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b);
        let (a, b) = (light(self.ink), light(self.under));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// 从下往上叠起来的色块。
#[derive(Default)]
struct Stack(Vec<(egui::Rect, Color)>);

impl Stack {
    fn under(&self, at: Pos2) -> Color {
        self.0
            .iter()
            .filter(|(r, _)| r.contains(at))
            .fold(Color::WHITE, |under, (_, c)| c.over(under))
    }
}

fn color(c: egui::Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color { r, g, b, a }
}

/// 画布上每段文字。
pub(super) fn on_canvas(h: &Harness<'_, App>) -> Texts {
    use egui::Shape;
    let area = h.state().canvas_rect();
    let (mut stack, mut out) = (Stack::default(), Texts::new());
    let mut queue: Vec<&Shape> = Vec::new();
    for clipped in h.output().shapes.iter().filter(|s| s.clip_rect == area) {
        queue.push(&clipped.shape);
        while let Some(shape) = queue.pop() {
            match shape {
                Shape::Vec(list) => queue.extend(list.iter().rev()),
                // 画布底色铺满窗口；画面外的字拖进来以后压着的也是它。
                Shape::Rect(r) if r.rect == area => {
                    stack.0.push((egui::Rect::EVERYTHING, color(r.fill)));
                }
                Shape::Rect(r) => stack.0.push((r.rect, color(r.fill))),
                Shape::Circle(c) => {
                    let place = egui::Rect::from_center_size(c.center, egui::Vec2::splat(c.radius));
                    stack.0.push((place, color(c.fill)));
                }
                Shape::Text(t) => {
                    let ink = color(t.galley.job.sections[0].format.color);
                    // 空白的表头没有笔画，谈不上看不看得清。
                    if ink.a > 0 && !t.galley.text().trim().is_empty() {
                        let under = stack.under(t.visual_bounding_rect().center());
                        out.insert(t.galley.text().to_string(), Seen { ink, under });
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// 导出的 SVG 里每段文字。
pub(super) fn in_svg(h: &mut Harness<'_, App>) -> Texts {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("mm-contrast-{}-{n}.svg", std::process::id()));
    run(h, "file.export.svg", json!({ "path": path }));
    let svg = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    let (mut stack, mut out) = (Stack::default(), Texts::new());
    let (mut ink, mut icon) = (Color::BLACK, false);
    for piece in svg.split('<').skip(1) {
        let (tag, body) = piece.split_once('>').unwrap();
        // 标记图标在缩放过的分组里，坐标不是画布坐标，里面也没有要查的文字。
        icon = (icon && tag != "/g") || (tag.starts_with("g ") && tag.contains("scale("));
        if icon {
            continue;
        }
        let attr = |name: &str| {
            let key = format!(" {name}=\"");
            let at = tag.find(&key)? + key.len();
            tag[at..].split('"').next()
        };
        let num = |name: &str| attr(name).and_then(|v| v.parse::<f32>().ok());
        let fill = attr("fill").and_then(Color::parse);
        let solid = fill.map(|c| c.with_alpha(num("fill-opacity").unwrap_or(1.0)));
        match tag.split([' ', '/']).next().unwrap_or("") {
            "rect" => {
                let place = match (num("x"), num("y"), num("width"), num("height")) {
                    (Some(x), Some(y), Some(w), Some(h)) => {
                        egui::Rect::from_min_size(Pos2::new(x, y), egui::vec2(w, h))
                    }
                    // 铺满整张图的底色。
                    _ => egui::Rect::EVERYTHING,
                };
                stack.0.extend(solid.map(|c| (place, c)));
            }
            "circle" => {
                let place = egui::Rect::from_center_size(
                    Pos2::new(num("cx").unwrap(), num("cy").unwrap()),
                    egui::Vec2::splat(num("r").unwrap()),
                );
                stack.0.extend(solid.map(|c| (place, c)));
            }
            kind @ ("text" | "tspan") => {
                if kind == "text" {
                    ink = fill.unwrap();
                }
                if let (Some(x), Some(y), false) = (num("x"), num("y"), body.trim().is_empty()) {
                    let under = stack.under(Pos2::new(x + 1.0, y - 3.0));
                    out.insert(body.to_string(), Seen { ink, under });
                }
            }
            _ => {}
        }
    }
    out
}
