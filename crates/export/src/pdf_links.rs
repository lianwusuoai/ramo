//! PDF 页面上能点的区域：主题带网址时点主题打开网页，带主题链接时跳到那个主题。
//!
//! 只写进 http、https 和 mailto。本机文件路径在别人的电脑上打不开，还会泄露目录，
//! 不写；`javascript:` 之类的也不写。

use mm_layout::{Rect, SheetLayout};
use mm_model::{Document, TopicKey};
use std::collections::HashMap;

/// 一页 PDF：画面，加上画面上能点的区域。
#[derive(Clone, Debug, Default)]
pub struct PdfPage {
    pub svg: String,
    pub links: Vec<PdfLink>,
}

/// 坐标都是所在页 SVG 的坐标，还没乘导出倍数。
#[derive(Clone, Debug, PartialEq)]
pub struct PdfLink {
    pub rect: Rect,
    pub to: PdfTarget,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PdfTarget {
    Url(String),
    /// 第几页（从 0 起）上的一点。
    Place {
        page: usize,
        x: f32,
        y: f32,
    },
}

impl From<String> for PdfPage {
    fn from(svg: String) -> Self {
        Self {
            svg,
            links: Vec::new(),
        }
    }
}

/// 画好的一张画布：SVG、布局，以及布局坐标到 SVG 坐标的平移量。
pub struct DrawnSheet<'a> {
    pub svg: String,
    pub layout: &'a SheetLayout,
    pub offset: (f32, f32),
}

/// 找出各页上能点的区域。跳转目标可以在别的页；目标被折叠时跳到看得见的上级。
pub fn linked_pages(doc: &Document, sheets: Vec<DrawnSheet>) -> Vec<PdfPage> {
    let place = |rect: Rect, (dx, dy): (f32, f32)| Rect {
        x: rect.x + dx,
        y: rect.y + dy,
        ..rect
    };
    let mut shown: HashMap<TopicKey, (usize, Rect)> = HashMap::new();
    for (page, sheet) in sheets.iter().enumerate() {
        for node in &sheet.layout.nodes {
            shown.insert(node.topic, (page, place(node.rect, sheet.offset)));
        }
    }
    let target = |href: &str| -> Option<PdfTarget> {
        let lower = href.to_ascii_lowercase();
        if ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            return Some(PdfTarget::Url(href.trim().to_string()));
        }
        let mut key = doc.find(href.strip_prefix("xmind:#")?)?;
        loop {
            if let Some((page, rect)) = shown.get(&key) {
                return Some(PdfTarget::Place {
                    page: *page,
                    x: rect.x,
                    y: rect.y,
                });
            }
            key = doc.topic(key)?.parent()?;
        }
    };
    sheets
        .iter()
        .map(|sheet| PdfPage {
            svg: sheet.svg.clone(),
            links: sheet
                .layout
                .nodes
                .iter()
                .flat_map(|node| {
                    let topic = doc.topic(node.topic);
                    let href = topic.and_then(|t| t.extra.get("href")?.as_str());
                    // 标题里部分文字的链接排在后面，压在整个主题的链接上。
                    let parts = node.spans.iter().flatten();
                    let parts =
                        parts.filter_map(|s| Some((node.absolute(s.rect), s.link.as_deref()?)));
                    href.map(|href| (node.rect, href))
                        .into_iter()
                        .chain(parts)
                        .filter_map(|(rect, href)| {
                            Some(PdfLink {
                                rect: place(rect, sheet.offset),
                                to: target(href)?,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        })
        .collect()
}
