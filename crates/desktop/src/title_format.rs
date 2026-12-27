//! 标题里部分文字的格式：编辑时选中几个字，上方出现一排按钮；按住 Ctrl（Mac 是 Command）
//! 点带链接的字打开网页。

use crate::App;
use crate::i18n::{message, tr};
use crate::theme;
use eframe::egui;
use mm_layout::Placed;
use serde_json::json;
use std::ops::Range;

/// 按钮：显示的字、`text.part` 的格式名、读屏软件念的名字。
const BUTTONS: [(&str, &str, &str); 5] = [
    ("B", "bold", "粗体"),
    ("I", "italic", "斜体"),
    ("S", "strike", "删除线"),
    ("▆", "highlight", "高亮"),
    ("🔗", "link", "链接"),
];

/// 画布坐标 (x, y) 处的字带着哪个网址。
pub(crate) fn link_at(node: &Placed, x: f32, y: f32) -> Option<&str> {
    let spans = node.spans.as_deref()?.iter();
    let mut spans = spans.filter(|s| s.link.is_some());
    let (x, y) = (x - node.rect.x, y - node.rect.y);
    let inside = |r: mm_layout::Rect| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom();
    spans.find(|s| inside(s.rect))?.link.as_deref()
}

/// 悬停在带链接的字上时的说明。
pub(crate) fn link_hint(url: &str) -> String {
    let key = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    message("按住 {} 点击打开 {}", &[&key, &url])
}

/// 选中文字上方的按钮条。返回点了哪种格式，以及指针在不在条上（在的话不算离开编辑框）。
pub(crate) fn bar(ui: &egui::Ui, editor: egui::Rect) -> (Option<&'static str>, bool) {
    let mut picked = None;
    let at = editor.left_top() - egui::vec2(0.0, 40.0);
    let shown = egui::Area::new(egui::Id::unique("title-format"))
        .order(egui::Order::Foreground)
        .fixed_pos(at.max(ui.clip_rect().min))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GRID;
                    for (label, format, name) in BUTTONS {
                        let text = egui::RichText::new(label);
                        let text = match format {
                            "bold" => text.strong(),
                            "italic" => text.italics(),
                            "strike" => text.strikethrough(),
                            "highlight" => text.color(egui::Color32::from_rgb(0xE0, 0xC0, 0x20)),
                            _ => text,
                        };
                        let button =
                            ui.add(egui::Button::new(text).min_size(egui::vec2(26.0, 24.0)));
                        let name = tr(name);
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                        });
                        if button.on_hover_text(name).clicked() {
                            picked = Some(format);
                        }
                    }
                });
            });
        });
    let over = ui.ctx().pointer_latest_pos();
    let over = over.is_some_and(|p| shown.response.rect.expand(4.0).contains(p));
    (picked, over)
}

impl App {
    /// 先存下正在打的字，再给选中的部分换格式，然后接着编辑。
    pub(crate) fn format_part(&mut self, topic: &str, range: Range<usize>, format: &str) {
        self.commit_edit();
        let args = json!({
            "topic": topic, "fromChar": range.start, "toChar": range.end, "format": format,
        });
        if format == "link" {
            self.invoke("text.part", &args.to_string());
        } else if self.run("text.part", args).is_some() {
            self.start_edit(topic, None);
            if let Some(edit) = self.editing.as_mut() {
                edit.caret = Some(range.end);
            }
        }
    }
}
