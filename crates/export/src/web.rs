//! 导出成单个网页：主题写成嵌套列表，自带样式和脚本，不联网。
//!
//! 统一用向右展开的排法，由浏览器排版，所以能折叠；不复刻原来的结构（本软件自定）。
//! 颜色、字号、粗细取自样式计算的结果。没有脚本时仍能看到全部文字。

use mm_layout::{Align, Color, LinePattern, Shape, TopicStyle};
use mm_model::{Document, Topic, TopicKey};
use serde_json::Value;
use std::fmt::Write;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebPage {
    pub html: String,
    pub topics: usize,
    pub images: usize,
    /// 找不到或格式不能在网页里显示的图片。
    pub skipped_images: usize,
    /// 附件不放进网页。
    pub skipped_attachments: usize,
}

const CSS: &str = include_str!("web.css");
const SCRIPT: &str = include_str!("web.js");

type Image<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

struct Writer<'a> {
    doc: &'a Document,
    image: Image<'a>,
    notes: bool,
    page: WebPage,
}

/// 换行原样留着（样式里按原样显示），别的控制字符去掉。
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() || !crate::xml_allows(c) => {}
            c => out.push(c),
        }
    }
    out
}

fn css_color(c: Color) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        c.r,
        c.g,
        c.b,
        f32::from(c.a) / 255.0
    )
}

/// 主题盒子的样式。全是算出来的数字和颜色，不含文件里的原文。
fn box_style(style: &TopicStyle) -> String {
    let mut s = format!(
        "color:{};font-size:{:.1}px;font-weight:{};",
        css_color(style.text_color),
        style.font_size,
        style.weight.max(if style.bold { 600 } else { 1 })
    );
    if let Some(fill) = style.fill {
        let _ = write!(s, "background:{};", css_color(fill));
    }
    let underline = style.shape == Shape::Underline;
    if let Some(border) = style.border_color.filter(|_| style.border_width > 0.0) {
        let line = match style.border_pattern {
            LinePattern::None => "none",
            LinePattern::Solid => "solid",
            _ => "dashed",
        };
        let side = if underline { "border-bottom" } else { "border" };
        let _ = write!(
            s,
            "{side}:{:.1}px {line} {};",
            style.border_width,
            css_color(border)
        );
    }
    if underline {
        s.push_str("border-radius:0;");
    }
    if style.italic {
        s.push_str("font-style:italic;");
    }
    match (style.underline, style.strike) {
        (true, true) => s.push_str("text-decoration:underline line-through;"),
        (true, false) => s.push_str("text-decoration:underline;"),
        (false, true) => s.push_str("text-decoration:line-through;"),
        _ => {}
    }
    match style.align {
        Align::Center => s.push_str("text-align:center;"),
        Align::Right => s.push_str("text-align:right;"),
        _ => {}
    }
    s
}

/// 只认图片的开头几个字节，不信扩展名。SVG 可能带脚本，不放进网页。
fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

fn text_field<'a>(topic: &'a Topic, pointer: &str) -> Option<&'a str> {
    let mut parts = pointer.split('/');
    let mut value = topic.extra.get(parts.next()?)?;
    for part in parts {
        value = value.get(part)?;
    }
    value.as_str().filter(|s| !s.trim().is_empty())
}

impl Writer<'_> {
    fn picture(&mut self, topic: &Topic) {
        let Some(image) = topic.extra.get("image").filter(|v| v.is_object()) else {
            return;
        };
        let data = image
            .get("src")
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix("xap:"))
            .and_then(|entry| (self.image)(entry))
            .and_then(|bytes| Some((image_kind(&bytes)?, crate::base64(&bytes))));
        let Some((kind, data)) = data else {
            self.page.skipped_images += 1;
            return;
        };
        self.page.images += 1;
        let width = image
            .get("width")
            .and_then(Value::as_f64)
            .filter(|w| *w > 0.0)
            .map_or(String::new(), |w| format!(" width=\"{w:.0}\""));
        let _ = write!(
            self.page.html,
            "<img alt=\"\"{width} src=\"data:{kind};base64,{data}\">"
        );
    }

    fn body(&mut self, topic: &Topic) {
        self.picture(topic);
        let title = escape(topic.title_str());
        let href = text_field(topic, "href");
        match href {
            // 只放行这几种网址，`javascript:` 之类的当普通文字。
            Some(url)
                if ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|p| url.to_ascii_lowercase().starts_with(p)) =>
            {
                let shown = if title.is_empty() { escape(url) } else { title };
                let _ = write!(
                    self.page.html,
                    "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{shown}</a>",
                    escape(url)
                );
            }
            Some(url) if url.starts_with("xmind:#") => {
                let _ = write!(
                    self.page.html,
                    "<a href=\"#t-{}\">{title}</a>",
                    escape(&url[7..])
                );
            }
            other => {
                if other.is_some_and(|u| u.starts_with("xap:")) {
                    self.page.skipped_attachments += 1;
                }
                let _ = write!(self.page.html, "<span>{title}</span>");
            }
        }
        let labels: Vec<&str> = topic
            .extra
            .get("labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for label in labels {
            let _ = write!(self.page.html, "<i class=\"label\">{}</i>", escape(label));
        }
        if self.notes
            && let Some(note) = text_field(topic, "notes/plain/content")
        {
            let _ = write!(
                self.page.html,
                "<details class=\"note\"><summary>≡</summary><p>{}</p></details>",
                escape(note)
            );
        }
    }

    fn tree(&mut self, root: TopicKey, styles: &mm_layout::SheetStyles) {
        enum Step {
            Topic(TopicKey),
            Text(&'static str),
        }
        self.page.html.push_str("<ul class=\"tree\">");
        let mut stack = vec![Step::Topic(root)];
        while let Some(step) = stack.pop() {
            let key = match step {
                Step::Text(text) => {
                    self.page.html.push_str(text);
                    continue;
                }
                Step::Topic(key) => key,
            };
            let doc = self.doc;
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            self.page.topics += 1;
            let style = styles.topic(key);
            // 自由主题单独成树，不放在中心主题下面。
            let extra: Vec<(&str, TopicKey)> = topic
                .aux()
                .iter()
                .filter(|g| key != root || g.kind != "detached")
                .flat_map(|g| g.items.iter().map(|k| (g.kind.as_str(), *k)))
                .collect();
            let below = topic.children().len() + extra.len();
            let _ = write!(
                self.page.html,
                "<li{}{}><div class=\"t\" id=\"t-{}\" style=\"{}\">",
                if topic.folded && below > 0 {
                    " class=\"folded\""
                } else {
                    ""
                },
                style.map_or(String::new(), |s| format!(
                    " data-line=\"{}\" data-width=\"{:.1}\"",
                    css_color(s.line_color),
                    s.line_width.max(1.0)
                )),
                escape(&topic.id),
                style.map(box_style).unwrap_or_default(),
            );
            self.body(topic);
            self.page.html.push_str("</div>");
            if below > 0 {
                let _ = write!(
                    self.page.html,
                    "<button class=\"fold\" aria-label=\"{below}\">{below}</button><ul>"
                );
                stack.push(Step::Text("</ul></li>"));
                for (_, item) in extra.iter().rev() {
                    stack.push(Step::Topic(*item));
                }
                stack.extend(topic.children().iter().rev().map(|k| Step::Topic(*k)));
            } else {
                stack.push(Step::Text("</li>"));
            }
        }
        self.page.html.push_str("</ul>");
    }
}

/// 背景图片的 CSS：底色按不透明度盖一层在图上，效果和画布一样。SVG 转成 PNG 再放。
fn wallpaper(
    doc: &Document,
    sheet: usize,
    paper: mm_layout::Color,
    image: Image<'_>,
) -> Option<String> {
    let picture = mm_layout::Wallpaper::of(doc, sheet)?;
    let bytes = image(&picture.entry)?;
    let (kind, data) = match image_kind(&bytes) {
        Some(kind) => (kind, crate::base64(&bytes)),
        None => (
            "image/png",
            crate::base64(&crate::svg_png(&bytes, 2048).ok()?),
        ),
    };
    let place = match (picture.fit, picture.size) {
        (mm_layout::Fit::Cover, _) => "center/cover no-repeat fixed".to_owned(),
        (mm_layout::Fit::Contain, _) => "center/contain no-repeat fixed".to_owned(),
        (mm_layout::Fit::Tile, Some((w, h))) => format!("0 0/{w:.0}px {h:.0}px"),
        (mm_layout::Fit::Tile, None) => "0 0".to_owned(),
    };
    let paper = paper.over(mm_layout::Color::WHITE);
    let veil = css_color(paper.with_alpha(1.0 - picture.opacity));
    Some(format!(
        "linear-gradient({veil},{veil}),url(data:{kind};base64,{data}) {place},{}",
        css_color(paper)
    ))
}

/// 把几张画布写成一个网页。`image` 按文件包里的条目名给出图片内容。
pub fn web_page(doc: &Document, sheets: &[usize], notes: bool, image: Image<'_>) -> WebPage {
    let mut w = Writer {
        doc,
        image,
        notes,
        page: WebPage::default(),
    };
    let chosen: Vec<_> = sheets
        .iter()
        .filter_map(|&i| Some((i, doc.sheets().get(i)?, mm_layout::resolve(doc, i)?)))
        .collect();
    let name = chosen
        .first()
        .and_then(|(_, s, _)| doc.topic(s.root))
        .map(|t| escape(&t.title_str().replace(['\r', '\n'], " ")))
        .unwrap_or_default();
    // 只许用页面自带的样式、脚本和图片，不联网。
    let _ = write!(
        w.page.html,
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
         style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:\">\
         <title>{name}</title><style>{CSS}</style></head><body>\
         <nav><input id=\"find\" type=\"search\" placeholder=\"⌕\" aria-label=\"⌕\">\
         <output id=\"count\"></output><button id=\"open\">＋</button><button id=\"close\">－</button>"
    );
    if chosen.len() > 1 {
        for (i, (_, sheet, _)) in chosen.iter().enumerate() {
            let _ = write!(
                w.page.html,
                "<button class=\"tab\" data-sheet=\"{i}\">{}</button>",
                escape(sheet.title.as_deref().unwrap_or_default())
            );
        }
    }
    w.page.html.push_str("</nav>");
    for (index, sheet, styles) in &chosen {
        let _ = write!(
            w.page.html,
            "<main style=\"background:{}\"><div class=\"map\"><svg></svg>",
            wallpaper(doc, *index, styles.background, image)
                .unwrap_or_else(|| css_color(styles.background))
        );
        w.tree(sheet.root, styles);
        let floating: Vec<TopicKey> = doc
            .topic(sheet.root)
            .into_iter()
            .flat_map(Topic::aux)
            .filter(|g| g.kind == "detached")
            .flat_map(|g| g.items.iter().copied())
            .collect();
        for key in floating {
            w.tree(key, styles);
        }
        for link in sheet
            .extra
            .get("relationships")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let end = |name: &str| link.get(name).and_then(Value::as_str);
            if let (Some(from), Some(to)) = (end("end1Id"), end("end2Id")) {
                let _ = write!(
                    w.page.html,
                    "<span class=\"rel\" data-from=\"t-{}\" data-to=\"t-{}\">{}</span>",
                    escape(from),
                    escape(to),
                    escape(end("title").unwrap_or_default())
                );
            }
        }
        w.page.html.push_str("</div></main>");
    }
    let _ = writeln!(w.page.html, "<script>{SCRIPT}</script></body></html>");
    w.page
}
