//! 右侧面板里的骨架、贴纸、插画三页。

use crate::i18n::{tr, tr_parts};
use crate::panel::Pick;
use crate::{App, theme};
use eframe::egui;
use mm_session::commands::{SKELETONS, Skeleton, art_categories, art_items, art_svg};
use serde_json::json;

/// 一格素材的边长。
const TILE: f32 = 52.0;
/// 骨架缩略图的大小。
const CARD: egui::Vec2 = egui::vec2(88.0, 56.0);

/// 面板页归在哪个标签下：骨架在「配色」里，贴纸和插画在「标记」里。
pub(crate) fn tab_of(page: Option<&'static str>) -> Option<&'static str> {
    match page {
        Some("skeleton") => Some("colorTheme"),
        Some("sticker" | "illustration") => Some("marker"),
        page => page,
    }
}

fn corner(shape: &str, height: f32) -> f32 {
    match shape {
        "rect" => 0.0,
        "ellipserect" => height / 2.0,
        _ => 3.0,
    }
}

fn table(painter: &egui::Painter, rect: egui::Rect, stroke: egui::Stroke) {
    let area = rect.shrink2(egui::vec2(16.0, 12.0));
    painter.rect_stroke(area, 0.0, stroke, egui::StrokeKind::Middle);
    painter.hline(area.x_range(), area.center().y, stroke);
    for i in 1..3 {
        let x = area.left() + area.width() * i as f32 / 3.0;
        painter.vline(x, area.y_range(), stroke);
    }
}

/// 骨架的示意图：一个中心和四个分支，方向、形状、线形照骨架的来。
fn sketch(ui: &egui::Ui, rect: egui::Rect, s: &Skeleton) {
    let t = theme::of(ui);
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.5, t.accent);
    let id = s.id;
    if ["treeTable", "matrix", "grid"]
        .iter()
        .any(|p| id.starts_with(p))
    {
        return table(painter, rect, stroke);
    }
    let both = id.starts_with("mindMap");
    let down = id.starts_with("org") || id == "timeline-horizontal";
    let root = if both {
        rect.center()
    } else if down {
        egui::pos2(rect.center().x, rect.top() + 14.0)
    } else {
        egui::pos2(rect.left() + 18.0, rect.center().y)
    };
    let root = if id == "fishbone-right" {
        egui::pos2(rect.right() - 18.0, root.y)
    } else {
        root
    };
    for i in 0..4 {
        let step = i as f32;
        let at = if both {
            let x = if i % 2 == 0 { 30.0 } else { -30.0 };
            root + egui::vec2(x, if i < 2 { -17.0 } else { 17.0 })
        } else if down {
            egui::pos2(rect.left() + 13.0 + step * 20.5, rect.bottom() - 14.0)
        } else {
            let x = if root.x > rect.center().x {
                rect.left() + 18.0
            } else {
                rect.right() - 18.0
            };
            egui::pos2(x, rect.top() + 10.0 + step * 12.0)
        };
        let mid = root.lerp(at, 0.5);
        let bend = if down {
            [egui::pos2(root.x, mid.y), egui::pos2(at.x, mid.y)]
        } else {
            [egui::pos2(mid.x, root.y), egui::pos2(mid.x, at.y)]
        };
        if s.line == "straight" {
            painter.line_segment([root, at], stroke);
        } else if s.line.contains("lbow") {
            painter.add(egui::Shape::line(vec![root, bend[0], bend[1], at], stroke));
        } else {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [root, bend[0], bend[1], at],
                false,
                egui::Color32::TRANSPARENT,
                stroke,
            ));
        }
        let tile = egui::Rect::from_center_size(at, egui::vec2(17.0, 7.0));
        if s.shapes[1] == "underline" {
            painter.rect_filled(tile, 0.0, t.group);
            painter.hline(tile.x_range(), tile.bottom(), stroke);
        } else {
            let round = corner(s.shapes[1], tile.height());
            painter.rect(tile, round, t.group, stroke, egui::StrokeKind::Middle);
        }
    }
    let tile = egui::Rect::from_center_size(root, egui::vec2(24.0, 11.0));
    painter.rect_filled(tile, corner(s.shapes[0], tile.height()), t.accent);
}

impl App {
    /// 「配色」「标记」两个标签下面的第二排切换。
    pub(crate) fn sub_tabs(&mut self, ui: &mut egui::Ui) {
        let page = self.session.view().format_panel;
        let pages: &[(&str, &str)] = match tab_of(page) {
            Some("colorTheme") => &[("skeleton", "骨架"), ("colorTheme", "配色")],
            Some("marker") => &[
                ("marker", "标记"),
                ("sticker", "贴纸"),
                ("illustration", "插画"),
            ],
            _ => return,
        };
        let named: Vec<_> = pages.iter().map(|(id, name)| (*id, tr(name))).collect();
        ui.add_space(theme::GRID);
        let command = match theme::segmented(ui, page, &named) {
            Some("skeleton") => "view.formatPanel.skeleton",
            Some("colorTheme") => "view.formatPanel.colorTheme",
            Some("sticker") => "view.stickerPanel",
            Some("illustration") => "view.illustrationPanel",
            Some(_) => "view.markerPanel",
            None => return,
        };
        self.run(command, json!({"enabled": true}));
    }

    pub(crate) fn skeleton_controls(&self, ui: &mut egui::Ui) -> Pick {
        let mut pick = None;
        theme::section_title(ui, tr("骨架"));
        ui.label(tr("换结构、形状和线形，颜色不变。"));
        ui.add_space(theme::GRID);
        let sheet = self.session.doc().sheets().get(self.sheet);
        let current = sheet
            .and_then(|s| s.extra.get("theme")?.get("skeletonId")?.as_str())
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            for s in SKELETONS {
                let name = tr_parts(s.name);
                let (rect, response) = ui.allocate_exact_size(CARD, egui::Sense::click());
                let on = current == s.id;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &name)
                });
                if ui.is_rect_visible(rect) {
                    let t = theme::of(ui);
                    if on || response.hovered() {
                        let fill = if on { t.accent_soft } else { t.control_hover };
                        ui.painter().rect_filled(rect, 6.0, fill);
                    }
                    sketch(ui, rect, s);
                }
                if response.on_hover_text(name).clicked() {
                    let args = json!({"sheet": self.sheet, "skeleton": s.id});
                    pick = Some(("theme.skeleton", args));
                }
            }
        });
        pick
    }

    /// 贴纸或插画：点一下放进选中的主题。
    pub(crate) fn art_controls(&mut self, ui: &mut egui::Ui, stickers: bool) -> Pick {
        let Some(id) = self.selected_key().and_then(|k| self.id_of(k)) else {
            theme::empty_state(ui, tr("请单选一个主题"), tr("选中后点图案就放进主题"));
            return None;
        };
        let categories = art_categories(stickers);
        let slot = egui::Id::unique(("art-category", stickers));
        let first = categories.first().map_or("", |c| c.0);
        let mut chosen = ui
            .data(|d| d.get_temp::<&'static str>(slot))
            .unwrap_or(first);
        ui.horizontal_wrapped(|ui| {
            for (category, label) in categories {
                ui.selectable_value(&mut chosen, category, tr(label));
            }
        });
        ui.data_mut(|d| d.insert_temp(slot, chosen));
        ui.add_space(theme::GRID);
        self.art.receive(ui.ctx());
        let side = crate::image_loader::side_for(TILE * ui.ctx().pixels_per_point());
        let kind = if stickers { "s" } else { "i" };
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            for (asset, name) in art_items(stickers, chosen) {
                let name = tr_parts(name);
                let size = egui::Vec2::splat(TILE);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &name)
                });
                if ui.is_rect_visible(rect) {
                    if response.hovered() {
                        let fill = theme::of(ui).control_hover;
                        ui.painter().rect_filled(rect, 6.0, fill);
                    }
                    let entry = format!("{kind}/{asset}.svg");
                    self.art.want(&entry, side);
                    if let Some(texture) = self.art.best(&entry, side) {
                        egui::Image::new(texture).paint_at(ui, rect.shrink(4.0));
                    }
                }
                if response.on_hover_text(name).clicked() {
                    pick = Some(if stickers {
                        ("insert.sticker", json!({"topic": id, "sticker": asset}))
                    } else {
                        let args = json!({"topic": id, "illustration": asset});
                        ("insert.illustration", args)
                    });
                }
            }
        });
        self.art.dispatch(ui.ctx(), |entry| {
            let (kind, name) = entry.split_once('/')?;
            art_svg(kind == "s", name.strip_suffix(".svg")?)
        });
        pick
    }
}
