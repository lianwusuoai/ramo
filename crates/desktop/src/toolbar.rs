//! 窗口工具栏：一条统一的工具栏，按用途分组——撤销重做、常用插入、视图、
//! 导出与演说、审阅和检查器。图标为本项目原创（见 `icons.rs`），文字可选
//! （「视图 → 显示 → 工具栏显示图标和文字」）。
//!
//! 每个按钮都是一个 [`Action`]，和菜单、快捷键走同一条路；可用与否取自菜单里
//! 同一个动作的状态，所以按钮和菜单永远一致。按钮的无障碍名称是「工具栏·<名称>」。

use crate::i18n::{message, tr};
use crate::icons::{self, Icon};
use crate::{Action, App, MenuItem, theme};
use eframe::egui::{self, vec2};
use serde_json::json;

/// 工具栏上的一个按钮。
struct Tool {
    icon: Icon,
    label: &'static str,
    action: Action,
}

const fn tool(icon: Icon, label: &'static str, action: Action) -> Tool {
    Tool {
        icon,
        label,
        action,
    }
}

/// 工具栏按钮的外观状态。
#[derive(Clone, Copy)]
struct Look {
    enabled: bool,
    active: bool,
    show_text: bool,
}

/// 画一个工具栏按钮：图标在上，文字（可选）在下。返回点击响应。
fn tool_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    look: Look,
    badge: u64,
) -> egui::Response {
    let t = theme::of(ui);
    let font = egui::FontId::proportional(theme::size::CAPTION);
    let text_width = if look.show_text {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(label.to_owned(), font.clone(), t.label)
                .size()
                .x
        })
    } else {
        0.0
    };
    let size = if look.show_text {
        vec2((text_width + 12.0).max(44.0), 44.0)
    } else {
        vec2(icons::BOX + 4.0, icons::BOX)
    };
    let sense = if look.enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            look.enabled,
            message("工具栏·{label}", &[&label]),
        )
    });
    let painter = ui.painter();
    let icon_box = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + icons::BOX / 2.0),
        vec2(icons::BOX + 4.0, icons::BOX),
    );
    if look.active {
        painter.rect_filled(icon_box, 6.0, t.accent_soft);
    } else if look.enabled && response.is_pointer_button_down_on() {
        painter.rect_filled(icon_box, 6.0, t.control_active);
    } else if look.enabled && response.hovered() {
        painter.rect_filled(icon_box, 6.0, t.control_hover);
    }
    let color = if !look.enabled {
        t.tertiary
    } else if look.active {
        t.accent
    } else {
        t.label
    };
    icons::paint_in(painter, rect, color, icon);
    if look.show_text {
        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 1.0),
            egui::Align2::CENTER_BOTTOM,
            label,
            font,
            if look.enabled {
                t.secondary
            } else {
                t.tertiary
            },
        );
    }
    if badge > 0 {
        let center = icon_box.right_top() + vec2(-5.0, 5.0);
        painter.circle_filled(center, 7.0, t.danger);
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            badge.min(99).to_string(),
            egui::FontId::proportional(9.0),
            egui::Color32::WHITE,
        );
    }
    response.on_hover_text(label)
}

/// 两组按钮之间的细竖线。
fn divider(ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 20.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1.0, t.separator),
    );
}

impl App {
    fn floating_toolbar_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("浮动工具栏"), |ui| {
            let current = self.session.floating_toolbar_mode();
            for &(mode, label) in &[
                ("always", tr("始终")),
                ("reclick", tr("再次点击")),
                ("never", tr("从不")),
            ] {
                let selected = current == mode;
                if ui.selectable_label(selected, label).clicked() {
                    self.run("pref.floatingToolbar", json!({"mode": mode}));
                    ui.close();
                    break;
                }
            }
        });
    }
    fn appearance_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("外观"), |ui| {
            let modes: [(&str, &str); 3] = [
                ("auto", tr("跟随系统")),
                ("default", tr("浅色")),
                ("dark", tr("深色")),
            ];
            for (mode, label) in modes {
                let clicked = ui
                    .selectable_label(self.session.appearance() == mode, label)
                    .clicked();
                if clicked {
                    self.run("pref.appearance", json!({"mode": mode}));
                    self.apply_appearance(ui.ctx());
                    ui.close();
                    break;
                }
            }
        });
    }

    /// 下拉按钮：点开后列出某个菜单（或二级菜单）里的全部项，和菜单栏同源。
    fn tool_menu(
        &mut self,
        ui: &mut egui::Ui,
        icon: Icon,
        label: &'static str,
        items: Vec<MenuItem>,
        look: Look,
    ) {
        let mut chosen = None;
        let size = if look.show_text {
            let color = theme::of(ui).label;
            let width = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        label.to_owned(),
                        egui::FontId::proportional(theme::size::CAPTION),
                        color,
                    )
                    .size()
                    .x
            });
            vec2((width + 12.).max(44.), 44.)
        } else {
            vec2(icons::BOX + 4.0, icons::BOX)
        };
        let button = egui::Button::new("").frame(false).min_size(size);
        let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            crate::menu_items(ui, &items, &mut chosen);
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                look.enabled,
                message("工具栏·{label}", &[&label]),
            )
        });
        let t = theme::of(ui);
        let icon_box = egui::Rect::from_center_size(
            egui::pos2(
                response.rect.center().x,
                response.rect.top() + icons::BOX / 2.0,
            ),
            vec2(icons::BOX + 4.0, icons::BOX),
        );
        if response.hovered() {
            ui.painter().rect_filled(icon_box, 6.0, t.control_hover);
        }
        icons::paint_in(ui.painter(), response.rect, t.label, icon);
        // 下拉提示的小三角。
        let tip = icon_box.right_bottom() + vec2(-5.0, -6.0);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                tip + vec2(-2.5, -1.5),
                tip + vec2(2.5, -1.5),
                tip + vec2(0.0, 1.5),
            ],
            t.secondary,
            egui::Stroke::NONE,
        ));
        if look.show_text {
            ui.painter().text(
                egui::pos2(response.rect.center().x, response.rect.bottom() - 1.0),
                egui::Align2::CENTER_BOTTOM,
                label,
                egui::FontId::proportional(theme::size::CAPTION),
                t.secondary,
            );
        }
        response.on_hover_text(label);
        if let Some(action) = chosen {
            self.perform(action);
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let menus = self.menus();
        let show_text = self.session.toolbar_text();
        let busy = self.editing.is_some() || self.rename.is_some() || self.pending.is_some();
        let enabled_of = |action: &Action| {
            menus
                .iter()
                .flat_map(|m| m.entries())
                .find(|e| e.action == *action)
                .is_none_or(|e| e.enabled)
                && !busy
        };
        let outliner = self.session.view().outliner;
        let panel = self.panel_open();
        let reviews = self.pending_reviews();
        let insert_items = menus
            .iter()
            .find(|m| m.title == tr("插入"))
            .map(|m| m.items.clone())
            .unwrap_or_default();
        let export_items = menus
            .iter()
            .flat_map(|m| m.items.iter())
            .find_map(|item| match item {
                MenuItem::Submenu(name, items) if *name == tr("导出") => Some(items.clone()),
                _ => None,
            })
            .unwrap_or_default();

        let groups: [&[Tool]; 3] = [
            &[
                tool(Icon::Undo, tr("撤销"), Action::Undo),
                tool(Icon::Redo, tr("重做"), Action::Redo),
            ],
            &[
                tool(
                    Icon::Topic,
                    tr("主题"),
                    Action::AddSibling { before: false },
                ),
                tool(Icon::Subtopic, tr("子主题"), Action::AddChild),
            ],
            &[
                tool(Icon::Relationship, tr("联系"), Action::Run("rel.add")),
                tool(Icon::Summary, tr("概要"), Action::Run("topic.addSummary")),
                tool(Icon::Boundary, tr("外框"), Action::Run("boundary.add")),
                tool(Icon::Callout, tr("标注"), Action::Run("topic.addCallout")),
                tool(Icon::Marker, tr("标记"), Action::MarkerPanel),
            ],
        ];
        let hidden = self.session.menu_choices("toolbar", "hide");
        let shown = |action: &Action| {
            crate::my_menus::menu_key(action).is_none_or(|key| !hidden.contains(&key))
        };
        let added = self.added_items(&menus, "toolbar");
        let gap = if ui.available_width() > 1100. { 7. } else { 3. };
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.add_space(theme::GRID / 2.0);
            for (index, group) in groups.iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::GRID / 2.0);
                    divider(ui);
                    ui.add_space(theme::GRID / 2.0);
                }
                for item in group.iter().filter(|t| shown(&t.action)) {
                    let look = Look {
                        enabled: enabled_of(&item.action),
                        active: item.action == Action::Run("rel.add") && self.link_from.is_some(),
                        show_text,
                    };
                    if tool_button(ui, item.icon, item.label, look, 0).clicked() {
                        clicked = Some(item.action.clone());
                    }
                }
            }
            let look = Look {
                enabled: !busy,
                active: false,
                show_text,
            };
            self.tool_menu(ui, Icon::Insert, tr("插入"), insert_items, look);

            ui.add_space(theme::GRID / 2.0);
            divider(ui);
            ui.add_space(theme::GRID / 2.0);
            for (icon, label, action, active) in [
                (Icon::Map, tr("导图"), Action::MindMap, !outliner),
                (Icon::Outline, tr("大纲"), Action::Outliner, outliner),
            ] {
                if !shown(&action) {
                    continue;
                }
                let look = Look {
                    enabled: !busy,
                    active,
                    show_text,
                };
                if tool_button(ui, icon, label, look, 0).clicked() {
                    clicked = Some(action);
                }
            }
            for (icon, label, action) in [
                (Icon::ZoomOut, tr("缩小"), Action::ZoomOut),
                (Icon::Fit, tr("适应窗口"), Action::FitScreen),
                (Icon::ZoomIn, tr("放大"), Action::ZoomIn),
            ] {
                if !shown(&action) {
                    continue;
                }
                let look = Look {
                    enabled: enabled_of(&action),
                    active: false,
                    show_text,
                };
                if tool_button(ui, icon, label, look, 0).clicked() {
                    clicked = Some(action);
                }
            }

            ui.add_space(theme::GRID / 2.0);
            divider(ui);
            ui.add_space(theme::GRID / 2.0);
            self.tool_menu(ui, Icon::Export, tr("导出"), export_items, look);
            for (icon, label, action, badge, active) in [
                (Icon::Pitch, tr("演说"), Action::PitchWindowed, 0, false),
                (
                    Icon::Review,
                    tr("审阅"),
                    Action::AgentReview,
                    reviews,
                    self.show_review,
                ),
                (
                    Icon::Inspector,
                    tr("格式面板"),
                    Action::TogglePanel,
                    0,
                    panel,
                ),
            ] {
                if !shown(&action) {
                    continue;
                }
                let look = Look {
                    enabled: enabled_of(&action),
                    active,
                    show_text,
                };
                if tool_button(ui, icon, label, look, badge).clicked() {
                    clicked = Some(action);
                }
            }

            ui.add_space(theme::GRID);
            divider(ui);
            ui.add_space(theme::GRID / 2.0);
            for item in &added {
                let MenuItem::Entry(entry) = item else {
                    continue;
                };
                let label = entry.label.trim_end_matches('…');
                let button = egui::Button::new(label);
                if ui
                    .add_enabled(entry.enabled && !busy, button)
                    .on_hover_text(entry.label)
                    .clicked()
                {
                    clicked = Some(entry.action.clone());
                }
            }
            self.appearance_menu(ui);
            self.floating_toolbar_menu(ui);
            self.raster_menu(ui);
        });
        if let Some(action) = clicked {
            self.perform(action);
        }
    }
}
