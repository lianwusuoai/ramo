//! 右侧面板里的配色页：按深浅分组，每套画成一张小导图。

use crate::i18n::{tr, tr_parts};
use crate::panel::{Pick, parse_hex};
use crate::{App, theme};
use eframe::egui;
use mm_session::commands::{PALETTE_GROUPS, PALETTES, Palette};
use serde_json::{Value, json};

const CARD: egui::Vec2 = egui::vec2(88.0, 74.0);
/// 卡片里留给名字的高度。
const NAME: f32 = 18.0;

/// 一个中心、四个分支，颜色全部照配色来。
fn sketch(ui: &egui::Ui, rect: egui::Rect, palette: &Palette) {
    let color = |hex: &str| parse_hex(hex).unwrap_or(egui::Color32::GRAY);
    let painter = ui.painter();
    painter.rect(
        rect,
        5.0,
        color(palette.paper),
        egui::Stroke::new(1.0, theme::of(ui).group),
        egui::StrokeKind::Inside,
    );
    for (i, line) in palette.lines.split(' ').enumerate() {
        let x = if i % 2 == 0 { 28.0 } else { -28.0 };
        let y = if i < 2 { -13.0 } else { 13.0 };
        let at = rect.center() + egui::vec2(x, y);
        let stroke = egui::Stroke::new(2.0, color(line));
        painter.line_segment([rect.center(), at], stroke);
        let tile = egui::Rect::from_center_size(at, egui::vec2(20.0, 9.0));
        painter.rect(
            tile,
            2.5,
            color(palette.main),
            stroke,
            egui::StrokeKind::Middle,
        );
    }
    let center = egui::Rect::from_center_size(rect.center(), egui::vec2(26.0, 13.0));
    painter.rect_filled(center, 3.0, color(palette.ink));
}

impl App {
    /// 画布现在用的是哪套内置配色。分支线单独换过就不算。
    fn current_palette(&self) -> Option<&'static Palette> {
        let sheet = self.session.doc().sheets().get(self.sheet)?;
        let map = sheet.extra.get("theme")?.pointer("/map/properties")?;
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        PALETTES.iter().find(|p| {
            text("svg:fill") == Some(p.paper) && text("multi-line-colors") == Some(p.lines)
        })
    }

    pub(crate) fn palette_controls(&self, ui: &mut egui::Ui) -> Pick {
        let mut pick = None;
        theme::section_title(ui, tr("画布配色"));
        let current = self.current_palette();
        let slot = egui::Id::unique("palette-group");
        let mut group = ui
            .data(|d| d.get_temp::<&'static str>(slot))
            .or(current.map(Palette::group))
            .unwrap_or(PALETTE_GROUPS[0]);
        ui.horizontal_wrapped(|ui| {
            for name in PALETTE_GROUPS {
                if ui.selectable_value(&mut group, name, tr(name)).clicked() {
                    ui.data_mut(|d| d.insert_temp(slot, name));
                }
            }
        });
        ui.add_space(theme::GRID);
        ui.horizontal_wrapped(|ui| {
            for palette in PALETTES.iter().filter(|p| p.group() == group) {
                let name = tr_parts(palette.name);
                // 分组已经写在上面，卡片上只写色系。
                let short = tr(palette.name.split('·').next().unwrap_or(palette.name));
                let on = current.is_some_and(|c| c.id == palette.id);
                let (rect, response) = ui.allocate_exact_size(CARD, egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &name)
                });
                if ui.is_rect_visible(rect) {
                    let t = theme::of(ui);
                    if on || response.hovered() {
                        let fill = if on { t.accent_soft } else { t.control_hover };
                        ui.painter().rect_filled(rect, 6.0, fill);
                    }
                    let mut picture = rect.shrink(3.0);
                    picture.max.y = rect.bottom() - NAME;
                    sketch(ui, picture, palette);
                    let at = egui::pos2(rect.center().x, rect.bottom() - NAME / 2.0);
                    let font = egui::TextStyle::Small.resolve(ui.style());
                    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                    painter.text(
                        at,
                        egui::Align2::CENTER_CENTER,
                        short,
                        font,
                        ui.visuals().text_color(),
                    );
                }
                if response.on_hover_text(name).clicked() {
                    pick = Some((
                        "map.background",
                        json!({"sheet": self.sheet, "palette": palette.id}),
                    ));
                }
            }
        });
        ui.add_space(theme::GRID);
        ui.label(tr("手动设置的背景和主题颜色优先。"));
        pick
    }
}
