//! 文字身后的颜色：画布底色上依次叠着专区、网格格子和外框的半透明填充。
//!
//! 标签、任务行、折叠数字、表头这些字的颜色是软件定的。它们原来是写死的，只在
//! 浅色画布上配过，画布一深就看不清。现在桌面画布和导出都到这里取颜色，
//! 两边不再各记一套。文件里写明的颜色是用户的数据，不经过这里调整。

use crate::{Boundary, Color, Placed, Rect, SheetLayout, TableCell};

/// 标签的文字和框线。
pub const LABEL_INK: Color = Color::rgb(0x85, 0x8b, 0x95);
pub const LABEL_LINE: Color = Color::rgb(0xb9, 0xbe, 0xc6);
/// 笔记卡片的文字和底色。卡片自带底色，不受画布影响。
pub const NOTE_INK: Color = Color::rgb(0x5c, 0x56, 0x44);
pub const NOTE_PAPER: Color = Color::rgb(0xff, 0xfb, 0xe8);
/// 专区标题没写颜色时的文字。
pub const ZONE_TITLE_INK: Color = Color::rgb(0x33, 0x33, 0x33);
/// 专区标题垫着专区的线色，这是它的不透明度。
const ZONE_TITLE_OPACITY: f32 = 0.85;
/// 突出任务的光圈填充。
pub const HIGHLIGHT: Color = Color {
    r: 0xf5,
    g: 0x9e,
    b: 0x0b,
    a: 64,
};
/// 折叠数字，写在白色小圆上。
const BADGE_INK: Color = Color::rgb(0x1f, 0x2a, 0x44);

/// 一张画布上文字身后的颜色。
#[derive(Clone, Debug)]
pub struct Backdrop {
    /// 真正画出来的底色。导出可以另选底色，专注模式也有自己的底色。
    paper: Color,
    /// 排版时用的画布底色，主题文字是照它挑的。
    designed: Color,
    patches: Vec<(Rect, Color)>,
    labels: std::sync::Arc<crate::labels::Book>,
}

impl Backdrop {
    /// 画布、导出共用同一套标签颜色，没指定颜色时沿用原来的画法。
    pub fn label(&self, label: &str, at: (f32, f32)) -> (Option<Color>, Color) {
        let paint = self.labels.paint(label);
        (
            paint.fill,
            paint.ink().unwrap_or_else(|| self.ink(LABEL_INK, at)),
        )
    }

    /// `paper` 是真正画出来的底色。
    pub fn new(layout: &SheetLayout, paper: Color) -> Backdrop {
        Backdrop {
            paper: paper.over(Color::WHITE),
            designed: layout.background.over(Color::WHITE),
            patches: Vec::new(),
            labels: layout.label_book.clone(),
        }
    }

    /// 叠一块半透明填充，按绘制顺序调用。
    pub fn cover(&mut self, rect: Rect, color: Color, opacity: f32) {
        self.patches.push((rect, color.with_alpha(opacity)));
    }

    /// 叠上网格格子的填充。
    pub fn cover_cells(&mut self, cells: &[TableCell]) {
        for cell in cells {
            if let Some((color, opacity)) = cell.style.as_ref().and_then(|s| s.fill) {
                self.cover(cell.rect, color, opacity);
            }
        }
    }

    /// 叠上外框的填充。
    pub fn cover_boundaries<'a>(&mut self, boundaries: impl IntoIterator<Item = &'a Boundary>) {
        for b in boundaries {
            if let Some((color, opacity)) = b.fill {
                self.cover(b.body, color, opacity);
            }
        }
    }

    /// `(x, y)` 处文字身后的颜色。
    pub fn under(&self, (x, y): (f32, f32)) -> Color {
        self.patches
            .iter()
            .filter(|(r, _)| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom())
            .fold(self.paper, |under, (_, c)| c.over(under))
    }

    /// 直接落在画布上的字。`preferred` 是浅色画布上用的颜色。
    pub fn ink(&self, preferred: Color, at: (f32, f32)) -> Color {
        if self.paper.is_pale() {
            return preferred;
        }
        preferred.legible_on(self.under(at))
    }

    /// 主题标题、编号和信息图标的颜色。
    pub fn title(&self, node: &Placed) -> Color {
        let ink = node.style.text_color;
        // 这个颜色已经照画布底色挑过（见 mm_style），底下没有别的东西就不用再算。
        let same = self.paper == self.designed;
        if !node.style.own_text_color
            || (self.paper.is_pale() && (same || self.designed.is_pale()))
            || (same && self.patches.is_empty() && !node.highlighted)
        {
            return ink;
        }
        ink.legible_on(self.inside(node, node.style.fill))
    }

    /// 任务行：在主题盒子里，压着盒子的填充 `fill`（专注模式的填充不是主题自己的）。
    pub fn task(&self, node: &Placed, fill: Option<Color>) -> Color {
        let status = node.task.as_ref().and_then(|t| t.status.as_deref());
        let preferred = match status {
            Some("done") => Color::rgb(0x16, 0xa3, 0x4a),
            Some("cancelled") => Color::rgb(0x8a, 0x8f, 0x98),
            _ => Color::rgb(0x47, 0x55, 0x69),
        };
        if self.paper.is_pale() {
            return preferred;
        }
        preferred.legible_on(self.inside(node, fill))
    }

    /// 折叠数字。桌面在浅色画布上用分支线的颜色写，其余一律用深色：小圆是白的，
    /// 深色画布上的分支线往往也是白的。
    pub fn badge(&self, line: Color) -> Color {
        if self.paper.is_pale() {
            line
        } else {
            BADGE_INK
        }
    }

    /// 表格里没有对应主题的表头，`preferred` 是浅色画布上用的颜色。
    pub fn header(&self, layout: &SheetLayout, cell: &TableCell, preferred: Color) -> Color {
        // 内嵌表格的表头有自己的底色，深浅和画布无关。
        if let Some((ink, _)) = cell.text_look {
            return ink.legible_on(self.under(center(cell.rect)));
        }
        if self.paper.is_pale() {
            return preferred;
        }
        let ink = layout
            .nodes
            .iter()
            .find(|n| n.depth == 1)
            .map_or(preferred, |n| n.style.text_color);
        ink.legible_on(self.under(center(cell.rect)))
    }

    /// 专区标题。`written` 是文件里写明的颜色，照原样用。
    pub fn zone_title(&self, written: Option<Color>, line: Color, at: Rect) -> Color {
        written.unwrap_or_else(|| {
            if self.paper.is_pale() {
                return ZONE_TITLE_INK;
            }
            let under = line
                .with_alpha(ZONE_TITLE_OPACITY)
                .over(self.under(center(at)));
            ZONE_TITLE_INK.legible_on(under)
        })
    }

    /// 主题盒子里文字身后的颜色。
    fn inside(&self, node: &Placed, fill: Option<Color>) -> Color {
        let mut under = self.under(center(node.absolute(node.text)));
        if node.highlighted {
            under = HIGHLIGHT.over(under);
        }
        fill.map_or(under, |fill| fill.over(under))
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.center_y())
}
