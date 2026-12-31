//! 窗口标签栏。加号留在滚动区外，关闭操作复用窗口的未保存确认流程。

use super::{Action, App, Pending, message, theme, tr};
use eframe::egui::{self, Button, RichText, Ui, vec2};
use mm_session::{Args, CommandError};
use serde_json::{Value, json};

enum TabAction {
    Activate(usize),
    New,
    Close(usize),
    Group(usize, &'static str),
}

impl App {
    pub(super) fn tab_panel(&mut self, ui: &mut Ui) {
        if !self.session.tab_bar_visible() {
            return;
        }
        egui::Panel::top("tabs")
            .frame(
                egui::Frame::new()
                    .fill(theme::of(ui).chrome)
                    .inner_margin(egui::Margin::symmetric(8, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| self.tab_bar(ui));
            });
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let current = self.session.tab_index();
        let count = self.session.tabs().count();
        let mut action = None;
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = (ui.available_width() - 36.0).max(0.0);
        let id = ui.scope_id().with("active-tab");
        let reveal = ui.data_mut(|data| {
            let changed = data.get_temp::<(usize, usize)>(id) != Some((current, count));
            data.insert_temp(id, (current, count));
            changed
        });
        egui::ScrollArea::horizontal()
            .max_width(width)
            .min_scrolled_width(0.0)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, tab) in self.session.tabs().enumerate() {
                        let active = i == current;
                        let row = tab_button(ui, tab, i, count, active, &mut action);
                        if active && reveal {
                            row.scroll_to_me(None);
                        }
                    }
                });
            });
        if icon_button(ui, "+", tr("新建标签页"), 28.) {
            action = Some(TabAction::New);
        }
        if self.note_draft.is_some() || self.relationship_draft.is_some() || self.pending.is_some()
        {
            return;
        }
        match action {
            Some(TabAction::Activate(i)) => self.perform(Action::ActivateTab(i)),
            Some(TabAction::New) => self.perform(Action::NewHomeTab),
            Some(TabAction::Close(i)) => {
                if i != current {
                    self.perform(Action::ActivateTab(i));
                }
                if self.session.tab_index() == i {
                    self.perform(Action::CloseWindow);
                    // 关闭后台页时留在正在看的文档。
                    if i != current && self.session.tabs().count() < count {
                        self.perform(Action::ActivateTab(current - usize::from(i < current)));
                    }
                }
            }
            Some(TabAction::Group(i, action)) => {
                self.commit_edit();
                self.run("window.tabMenu", json!({"action":action,"index":i}));
            }
            None => {}
        }
    }

    pub(super) fn tab_menu_command(&mut self, args: &Args) -> Result<Value, CommandError> {
        if self.is_editing() || self.rename.is_some() || self.pending.is_some() {
            return Err(CommandError::BadArgs(tr("请先结束编辑").into()));
        }
        let old = self.session.tab_index();
        let count = self.session.tabs().count();
        let target = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or(old);
        let result = self.session.run("window.tabMenu", args)?;
        // 命令先激活目标、再关闭。按相同顺序同步视图，保留幸存页的选择和缩放。
        self.sync_tab_ui(old, target, count);
        let action = args.get("action").and_then(Value::as_str);
        if result["needsConfirmation"] == true {
            if action == Some("close") {
                self.pending = Some(Pending::CloseTab);
            } else {
                self.confirm_close_group(target, action == Some("closeRight"), 0);
            }
        } else if result["closed"] == true {
            self.after_close(target);
        } else if action == Some("closeOthers") {
            self.tabs.clear();
        } else if action == Some("closeRight") {
            self.tabs.truncate(target + 1);
        }
        Ok(result)
    }

    /// 和退出一样逐页询问。全部确认后才实际关闭，取消时没有任何页被移除。
    pub(super) fn confirm_close_group(&mut self, keep: usize, right_only: bool, start: usize) {
        let dirty = self
            .session
            .tabs()
            .enumerate()
            .skip(start)
            .find(|(i, tab)| (*i > keep || (!right_only && *i < keep)) && tab.is_dirty())
            .map(|(i, _)| i);
        if let Some(i) = dirty {
            if self
                .run("file.newTab", json!({"activateIndex":i}))
                .is_some()
            {
                self.pending = Some(Pending::CloseGroup { keep, right_only });
            }
        } else {
            let action = if right_only {
                "closeRight"
            } else {
                "closeOthers"
            };
            self.run(
                "window.tabMenu",
                json!({"action":action,"index":keep,"discardChanges":true}),
            );
        }
    }
}

fn icon_button(ui: &mut Ui, glyph: &str, label: &str, size: f32) -> bool {
    let button = ui.add_sized(
        vec2(size, size),
        Button::new(RichText::new(glyph).size(18.)).frame(false),
    );
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    button.on_hover_text(label).clicked()
}

fn tab_button(
    ui: &mut Ui,
    tab: &mm_session::Session,
    i: usize,
    count: usize,
    active: bool,
    action: &mut Option<TabAction>,
) -> egui::Response {
    let colors = theme::of(ui);
    let name = tab
        .path()
        .and_then(|p| p.file_name())
        .map(|f| f.to_string_lossy())
        .unwrap_or_else(|| tr("未命名").into());
    let label = format!("{} · {name}", i + 1);
    let frame = egui::Frame::new()
        .corner_radius(7)
        .fill(if active {
            colors.accent_soft
        } else {
            colors.group
        })
        .inner_margin(egui::Margin::symmetric(3, 2));
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let color = if active { colors.accent } else { colors.label };
                let title = RichText::new(&label).color(color);
                let dirty = tab.is_dirty();
                let response = ui.add_sized(
                    vec2(if dirty { 104. } else { 116. }, 24.),
                    Button::new(title).frame(false).truncate(),
                );
                // 单独留出圆点的位置，长文件名被截断时仍能辨认未保存状态。
                if dirty {
                    let (rect, _) = ui.allocate_exact_size(vec2(11., 24.), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, color);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            ui.is_enabled(),
                            format!("{label} ●"),
                        )
                    });
                }
                if response.clicked() {
                    *action = Some(TabAction::Activate(i));
                }
                response.on_hover_text(label).context_menu(|ui| {
                    if ui.button(tr("关闭标签页")).clicked() {
                        *action = Some(TabAction::Close(i));
                        ui.close();
                    }
                    if ui
                        .add_enabled(count > 1, Button::new(tr("关闭其他标签页")))
                        .clicked()
                    {
                        *action = Some(TabAction::Group(i, "closeOthers"));
                        ui.close();
                    }
                    if ui
                        .add_enabled(i + 1 < count, Button::new(tr("关闭右侧标签页")))
                        .clicked()
                    {
                        *action = Some(TabAction::Group(i, "closeRight"));
                        ui.close();
                    }
                });
                if icon_button(ui, "×", &message("关闭标签页 {}", &[&(i + 1)]), 24.) {
                    *action = Some(TabAction::Close(i));
                }
            });
        })
        .response
}
