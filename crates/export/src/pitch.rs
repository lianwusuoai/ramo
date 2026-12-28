//! 演说序列：PDF（`export.pdf content=pitch`）与 PowerPoint（`export.powerpoint`）
//! 共用同一套「先序遍历、每主题一页、子主题列表」的幻灯片序列，排版各自实现。
//!
//! 版式为本软件自定、未经原版确认：1280×720 页、标题左上、面包屑副标题、
//! 子主题按层级缩进成列表，导图缩略图嵌在右侧。

use mm_model::{Document, TopicKey};

const ACCENT: &str = "#4A86E8";

/// 一页幻灯片。
#[derive(Clone, Debug)]
pub struct PitchPage {
    pub topic: TopicKey,
    /// 是否封面（中心主题页）。
    pub cover: bool,
    /// 大标题（主题标题）。
    pub title: String,
    /// 面包屑路径（封面为空；其余是「根 › … › 父」）。
    pub breadcrumb: String,
    /// 子主题列表：`(层级, 标题)`，层级从 0 起。
    pub bullets: Vec<(usize, String)>,
}

/// 主题自己那一页放几层下级，存在这个扩展里：`{"levels": 0..=9}`。
pub const SLIDE: &str = "ramo.slide";

/// 单独定过这一页放几层下级时的层数，0 是只有标题。
pub fn slide_levels(extra: &mm_model::Extra) -> Option<usize> {
    let levels = mm_layout::numbers::extension(extra, SLIDE)?.get("levels")?;
    levels.as_u64().map(|n| n.min(9) as usize)
}

/// 演说序列：先序遍历所有主题（含根），每主题一页。
pub fn pitch_pages(doc: &Document, sheet_idx: usize) -> Vec<PitchPage> {
    let Some(sheet) = doc.sheets().get(sheet_idx) else {
        return Vec::new();
    };
    pitch_pages_from(doc, sheet.root, sheet.root)
}

/// 从任意主题构建演说序列（分支导出用）；`sheet_root` 决定封面判定。
pub fn pitch_pages_from(doc: &Document, root: TopicKey, sheet_root: TopicKey) -> Vec<PitchPage> {
    let mut slides = Vec::new();
    // (key, 祖先标题链——不含自身)
    let mut stack: Vec<(TopicKey, Vec<String>)> = vec![(root, Vec::new())];
    while let Some((key, ancestors)) = stack.pop() {
        let Some(t) = doc.topic(key) else { continue };
        // 一层对应 `max_depth` 为 0。
        let bullets = match slide_levels(&t.extra) {
            Some(0) => Vec::new(),
            Some(n) => collect_bullets(doc, key, n - 1),
            None => collect_bullets(doc, key, 8),
        };
        let cover = key == sheet_root;
        slides.push(PitchPage {
            topic: key,
            cover,
            title: t.title_str().to_string(),
            breadcrumb: if cover {
                String::new()
            } else {
                ancestors.join(" › ")
            },
            bullets,
        });
        let mut chain = ancestors;
        chain.push(t.title_str().to_string());
        for &child in t.children().iter().rev() {
            stack.push((child, chain.clone()));
        }
    }
    slides
}

/// 子主题列表：深度优先，最多 `max_depth` 层、60 条（超出截断，防超长页）。
fn collect_bullets(doc: &Document, key: TopicKey, max_depth: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut stack: Vec<(TopicKey, usize)> = Vec::new();
    if let Some(t) = doc.topic(key) {
        for &child in t.children().iter().rev() {
            stack.push((child, 0));
        }
    }
    while let Some((k, d)) = stack.pop() {
        if out.len() >= 60 {
            break;
        }
        let Some(t) = doc.topic(k) else { continue };
        out.push((d, t.title_str().replace(['\r', '\n'], " ")));
        if d < max_depth {
            for &child in t.children().iter().rev() {
                stack.push((child, d + 1));
            }
        }
    }
    out
}

fn esc(t: &str) -> String {
    crate::escape(&t.replace(['\r', '\n'], " "))
}

/// 文字截断：按字符数近似宽度，超过 `max_chars` 加省略号。
fn truncate(title: &str, max_chars: usize) -> String {
    let count = title.chars().count();
    if count <= max_chars {
        return title.to_string();
    }
    let cut: String = title.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{cut}…")
}

fn text_el(
    x: f32,
    y: f32,
    size: f32,
    color: &str,
    weight: &str,
    anchor: &str,
    content: &str,
) -> String {
    let weight_attr = if weight.is_empty() {
        String::new()
    } else {
        format!(" font-weight=\"{weight}\"")
    };
    let anchor_attr = if anchor.is_empty() {
        String::new()
    } else {
        format!(" text-anchor=\"{anchor}\"")
    };
    format!(
        "<text x=\"{x}\" y=\"{y}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"{size}\" fill=\"{color}\"{weight_attr}{anchor_attr}>{content}</text>"
    )
}

/// 一张幻灯片的 SVG（1280×720）。
/// `background` 为画布背景色十六进制；`thumb_svg` 为导图缩略 SVG，
/// 缩放后放在右边的卡片里。
pub fn pitch_page_svg(slide: &PitchPage, background: &str, thumb_svg: Option<&str>) -> String {
    const W: f32 = 1280.0;
    const H: f32 = 720.0;
    let mut out = String::with_capacity(4096);
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{W}\" height=\"{H}\" viewBox=\"0 0 {W} {H}\">"
    ));
    out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{W}\" height=\"{H}\" fill=\"{background}\"/>"
    ));

    if slide.cover {
        // 封面：标题居中大字。
        out.push_str(&format!(
            "<rect x=\"0\" y=\"{}\" width=\"{W}\" height=\"4\" fill=\"{ACCENT}\"/>",
            H * 0.42
        ));
        out.push_str(&text_el(
            W / 2.0,
            H * 0.42 - 24.0,
            52.0,
            "#202124",
            "bold",
            "middle",
            &esc(&truncate(&slide.title, 40)),
        ));
    } else {
        // 面包屑 + 标题。
        if !slide.breadcrumb.is_empty() {
            out.push_str(&text_el(
                64.0,
                64.0,
                20.0,
                "#80868B",
                "",
                "",
                &esc(&truncate(&slide.breadcrumb, 60)),
            ));
        }
        out.push_str(&text_el(
            64.0,
            118.0,
            38.0,
            "#202124",
            "bold",
            "",
            &esc(&truncate(&slide.title, 30)),
        ));
        out.push_str(&format!(
            "<rect x=\"64\" y=\"138\" width=\"120\" height=\"4\" fill=\"{ACCENT}\"/>"
        ));
        // 列表：有缩略图时列表占左半，否则占全宽。
        let bullet_x = 80.0_f32;
        let has_thumb = thumb_svg.is_some();
        let max_chars = if has_thumb { 24 } else { 44 };
        let mut y = 192.0_f32;
        let line_h = 34.0_f32;
        for (depth, text) in &slide.bullets {
            if y > H - 48.0 {
                out.push_str(&text_el(bullet_x, y, 16.0, "#80868B", "", "", "…"));
                break;
            }
            let indent = *depth as f32 * 28.0;
            let size = if *depth == 0 { 22.0 } else { 18.0 };
            let color = if *depth == 0 { "#3C4043" } else { "#5F6368" };
            out.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"3\" fill=\"{ACCENT}\"/>",
                bullet_x + indent - 14.0,
                y - size * 0.32
            ));
            out.push_str(&text_el(
                bullet_x + indent,
                y,
                size,
                color,
                "",
                "",
                &esc(&truncate(text, max_chars - depth * 2)),
            ));
            y += line_h;
        }
    }

    // 缩略图：整张导图放进右边的卡片，太大就缩小，居中。
    if let Some(thumb) = thumb_svg
        && !slide.cover
        && let Some(inner) = fit_svg(thumb, (720.0, 130.0), (500.0, 480.0))
    {
        out.push_str(&format!(
            "<rect x=\"700\" y=\"110\" width=\"540\" height=\"520\" rx=\"8\" fill=\"#FFFFFF\" stroke=\"#E1E3E6\" stroke-width=\"1\"/>{inner}"
        ));
    }
    out.push_str("</svg>");
    out
}

/// 把一张 SVG 放进 `at` 起、`room` 大的地方：只缩小不放大，居中，字体等属性照旧。
fn fit_svg(svg: &str, at: (f32, f32), room: (f32, f32)) -> Option<String> {
    let start = svg.find("<svg")?;
    let end = start + svg[start..].find('>')?;
    let (tag, rest) = (&svg[start..end], &svg[end..]);
    let attr = |name: &str| {
        let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
        tag[from..].split('"').next()
    };
    let view = attr("viewBox")?;
    let mut sides = view.split_whitespace().skip(2).map(str::parse::<f32>);
    let (w, h) = (sides.next()?.ok()?, sides.next()?.ok()?);
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let scale = (room.0 / w).min(room.1 / h).min(1.0);
    let (wide, tall) = (w * scale, h * scale);
    let (x, y) = (at.0 + (room.0 - wide) / 2.0, at.1 + (room.1 - tall) / 2.0);
    let font = attr("font-family").map_or(String::new(), |f| format!(" font-family=\"{f}\""));
    Some(format!(
        "<svg x=\"{x:.1}\" y=\"{y:.1}\" width=\"{wide:.1}\" height=\"{tall:.1}\" viewBox=\"{view}\"{font}{rest}"
    ))
}

#[cfg(test)]
mod tests {
    use super::fit_svg;

    #[test]
    fn the_map_fills_its_card_whatever_its_size() {
        let fit = |w: u32, h: u32| {
            let map =
                format!("<svg width=\"1\" viewBox=\"0 0 {w} {h}\" font-family=\"a\"><g/></svg>");
            fit_svg(&map, (720.0, 130.0), (500.0, 480.0)).unwrap()
        };
        assert_eq!(
            fit(5000, 1000),
            "<svg x=\"720.0\" y=\"320.0\" width=\"500.0\" height=\"100.0\" \
             viewBox=\"0 0 5000 1000\" font-family=\"a\"><g/></svg>"
        );
        assert!(fit(100, 80).starts_with("<svg x=\"920.0\" y=\"330.0\" width=\"100.0\""));
        assert!(fit_svg("不是图", (0.0, 0.0), (1.0, 1.0)).is_none());
    }
}
