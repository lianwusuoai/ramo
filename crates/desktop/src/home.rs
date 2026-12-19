//! 主页：新建空白导图、从模板或图库新建、打开最近的文件。
//!
//! 模板和图库的条目来自引擎命令 `home.templates`、`home.library`，点卡片调用
//! `file.newFromTemplate`、`file.newFromLibrary`（当前文档有内容时开新标签页，不覆盖）。
//! 卡片上的缩略图按条目的结构现场画成示意图，是本软件自己的画法。

use crate::{Action, App, theme};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use mm_session::commands::Args;
use serde_json::{Value, json};

/// 主页的分页。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HomeTab {
    #[default]
    New,
    Library,
    Recent,
}

/// 一张模板或图库卡片。
struct Card {
    id: String,
    title: String,
    category: String,
    structure: String,
    branches: usize,
}

fn cards(result: &Value, key: &str) -> Vec<Card> {
    result
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(Card {
                        id: item.get("id")?.as_str()?.to_string(),
                        title: item.get("title")?.as_str()?.to_string(),
                        category: item
                            .get("category")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        structure: item
                            .get("structure")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        branches: item.get("branches").and_then(Value::as_u64).unwrap_or(3)
                            as usize,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 按结构画一张示意图：中心主题加几条分支。
fn paint_preview(
    painter: &egui::Painter,
    rect: Rect,
    structure: &str,
    branches: usize,
    accent: Color32,
) {
    let ink = accent.gamma_multiply(0.55);
    let stroke = Stroke::new(1.5, ink);
    let node = |center: Pos2, w: f32| Rect::from_center_size(center, Vec2::new(w, 9.0));
    let c = rect.center();
    let n = branches.clamp(1, 5);
    let spread = |i: usize, total: usize, span: f32| -> f32 {
        if total <= 1 {
            0.0
        } else {
            -span / 2.0 + span * i as f32 / (total - 1) as f32
        }
    };
    let root_w = 34.0;
    let mut root = node(c, root_w);
    let mut leaves: Vec<Rect> = Vec::new();
    let s = structure.trim_start_matches("org.xmind.ui.");
    if s.starts_with("logic") || s.starts_with("tree") || s.starts_with("brace") {
        root = node(Pos2::new(rect.left() + 26.0, c.y), root_w);
        for i in 0..n {
            let y = c.y + spread(i, n, rect.height() - 28.0);
            let leaf = node(Pos2::new(rect.right() - 30.0, y), 30.0);
            if s.starts_with("brace") {
                let x = root.right() + 14.0;
                painter.line_segment([Pos2::new(x, c.y - 4.0), Pos2::new(x + 6.0, y)], stroke);
            } else {
                let elbow = Pos2::new(root.right() + 12.0, y);
                painter.line_segment(
                    [Pos2::new(root.right(), c.y), Pos2::new(elbow.x, c.y)],
                    stroke,
                );
                painter.line_segment([Pos2::new(elbow.x, c.y), elbow], stroke);
                painter.line_segment([elbow, leaf.left_center()], stroke);
            }
            leaves.push(leaf);
        }
    } else if s.starts_with("org-chart") {
        root = node(Pos2::new(c.x, rect.top() + 18.0), root_w);
        let bar = root.bottom() + 10.0;
        let xs: Vec<f32> = (0..n)
            .map(|i| c.x + spread(i, n, rect.width() - 44.0))
            .collect();
        painter.line_segment([root.center_bottom(), Pos2::new(c.x, bar)], stroke);
        if let (Some(first), Some(last)) = (xs.first(), xs.last()) {
            painter.line_segment([Pos2::new(*first, bar), Pos2::new(*last, bar)], stroke);
        }
        for x in xs {
            let leaf = node(Pos2::new(x, rect.bottom() - 18.0), 22.0);
            painter.line_segment([Pos2::new(x, bar), leaf.center_top()], stroke);
            leaves.push(leaf);
        }
    } else if s.starts_with("timeline") {
        let vertical = s.contains("vertical");
        if vertical {
            root = node(Pos2::new(c.x, rect.top() + 14.0), root_w);
            painter.line_segment(
                [root.center_bottom(), Pos2::new(c.x, rect.bottom() - 8.0)],
                stroke,
            );
            for i in 0..n {
                let y = root.bottom() + 12.0 + (rect.height() - 40.0) * i as f32 / n as f32;
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let leaf = node(Pos2::new(c.x + side * 26.0, y + 4.0), 26.0);
                painter.line_segment([Pos2::new(c.x, y + 4.0), leaf.center()], stroke);
                leaves.push(leaf);
            }
        } else {
            root = node(Pos2::new(rect.left() + 26.0, c.y), root_w);
            painter.line_segment(
                [root.right_center(), Pos2::new(rect.right() - 8.0, c.y)],
                stroke,
            );
            for i in 0..n {
                let x = root.right() + 16.0 + (rect.width() - 70.0) * i as f32 / n.max(1) as f32;
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let leaf = node(Pos2::new(x + 10.0, c.y + side * 20.0), 22.0);
                painter.line_segment([Pos2::new(x + 10.0, c.y), leaf.center()], stroke);
                leaves.push(leaf);
            }
        }
    } else if s.starts_with("fishbone") {
        root = node(Pos2::new(rect.right() - 24.0, c.y), root_w);
        painter.line_segment(
            [Pos2::new(rect.left() + 10.0, c.y), root.left_center()],
            stroke,
        );
        for i in 0..n {
            let x = rect.left() + 26.0 + (rect.width() - 80.0) * i as f32 / n.max(1) as f32;
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let tip = Pos2::new(x, c.y + side * 26.0);
            painter.line_segment([Pos2::new(x + 14.0, c.y), tip], stroke);
            leaves.push(node(tip, 22.0));
        }
    } else {
        // 思维导图：左右两侧分支。
        for i in 0..n {
            let left = i % 2 == 1;
            let on_side = (n + usize::from(!left)) / 2;
            let k = i / 2;
            let y = c.y + spread(k, on_side.max(1), rect.height() - 30.0);
            let x = if left {
                rect.left() + 24.0
            } else {
                rect.right() - 24.0
            };
            let leaf = node(Pos2::new(x, y), 28.0);
            let from = if left {
                root.left_center()
            } else {
                root.right_center()
            };
            let to = if left {
                leaf.right_center()
            } else {
                leaf.left_center()
            };
            painter.line_segment([from, to], stroke);
            leaves.push(leaf);
        }
    }
    for leaf in leaves {
        painter.rect_filled(leaf, 3.0, accent.gamma_multiply(0.25));
    }
    painter.rect_filled(root, 4.0, accent);
}

impl App {
    /// 一张卡片（模板或图库条目）。点了返回 `true`。
    fn home_card(&self, ui: &mut egui::Ui, card: &Card, prefix: &str) -> bool {
        let t = theme::of(ui);
        let size = Vec2::new(168.0, 128.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let label = if prefix.is_empty() {
            card.title.clone()
        } else {
            format!("{prefix}·{}", card.title)
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label.as_str())
        });
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let hovered = response.hovered();
            painter.rect_filled(rect, 8.0, t.group);
            painter.rect_stroke(
                rect,
                8.0,
                Stroke::new(
                    if hovered { 1.5 } else { 1.0 },
                    if hovered { t.accent } else { t.separator },
                ),
                egui::StrokeKind::Inside,
            );
            let preview =
                Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(152.0, 76.0));
            painter.rect_filled(preview, 6.0, t.chrome);
            paint_preview(
                painter,
                preview.shrink(4.0),
                &card.structure,
                card.branches,
                t.accent,
            );
            painter.text(
                Pos2::new(rect.left() + 10.0, rect.top() + 94.0),
                egui::Align2::LEFT_CENTER,
                &card.title,
                egui::FontId::proportional(theme::size::BODY),
                t.label,
            );
            painter.text(
                Pos2::new(rect.left() + 10.0, rect.top() + 112.0),
                egui::Align2::LEFT_CENTER,
                &card.category,
                egui::FontId::proportional(theme::size::CAPTION),
                t.secondary,
            );
        }
        response.clicked()
    }

    /// 主页窗口。
    pub(crate) fn home_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_home {
            return;
        }
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let mut action: Option<Action> = None;
        let mut close = false;
        let mut create: Option<(&'static str, String)> = None;
        let mut search = false;
        let tab = self.home_tab;
        let (command, key, prefix) = match tab {
            HomeTab::Library => ("home.library", "items", "图库"),
            _ => ("home.templates", "templates", "模板"),
        };
        let mut args = Args::new();
        if !self.home_query.trim().is_empty() {
            args.insert("query".into(), json!(self.home_query.trim()));
        }
        let recent: Vec<String> = if tab == HomeTab::Recent {
            self.session
                .run("file.openRecent", &Args::new())
                .ok()
                .and_then(|r| r.get("paths").cloned())
                .and_then(|p| p.as_array().cloned())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let listed = if tab == HomeTab::Recent {
            Vec::new()
        } else {
            self.session
                .run(command, &args)
                .map(|result| cards(&result, key))
                .unwrap_or_default()
        };
        let response = egui::Modal::new(egui::Id::unique("home")).show(ctx, |ui| {
            ui.set_width(720.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("本地主页")
                        .size(theme::size::TITLE)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("返回编辑").clicked() {
                        close = true;
                    }
                    if ui.button("最近文件").clicked() {
                        action = Some(Action::OpenRecent);
                    }
                    if ui.button("打开文件…").clicked() {
                        action = Some(Action::Open);
                    }
                });
            });
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                if let Some(next) = theme::segmented(
                    ui,
                    Some(self.home_tab),
                    &[
                        (HomeTab::New, "新建"),
                        (HomeTab::Library, "图库"),
                        (HomeTab::Recent, "最近"),
                    ],
                ) {
                    self.home_tab = next;
                }
                if tab != HomeTab::Recent {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.home_query)
                            .hint_text("搜索模板或图库")
                            .desired_width(200.0),
                    );
                }
            });
            ui.add_space(theme::GRID);
            theme::hairline(ui);
            ui.add_space(theme::GRID);
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| match tab {
                    HomeTab::Recent => {
                        if ui.button("搜索导图与文件夹").clicked() {
                            search = true;
                        }
                        ui.add_space(theme::GRID);
                        if recent.is_empty() {
                            ui.label(egui::RichText::new("暂无最近文件").color(t.tertiary));
                        }
                        for path in &recent {
                            let name = std::path::Path::new(path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(path);
                            if ui
                                .add(egui::Button::new(name).frame(false))
                                .on_hover_text(path)
                                .clicked()
                            {
                                action = Some(Action::OpenPath(path.into()));
                            }
                        }
                    }
                    _ => {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(theme::GRID * 1.5);
                            if tab == HomeTab::New {
                                let blank = Card {
                                    id: String::new(),
                                    title: "新建导图".into(),
                                    category: "空白".into(),
                                    structure: "org.xmind.ui.map.clockwise".into(),
                                    branches: 4,
                                };
                                if self.home_card(ui, &blank, "") {
                                    action = Some(Action::New);
                                }
                            }
                            for card in &listed {
                                if self.home_card(ui, card, prefix) {
                                    let id = if tab == HomeTab::Library {
                                        "file.newFromLibrary"
                                    } else {
                                        "file.newFromTemplate"
                                    };
                                    create = Some((id, card.id.clone()));
                                }
                            }
                        });
                        if listed.is_empty() && !self.home_query.trim().is_empty() {
                            ui.label(egui::RichText::new("没有找到匹配的条目").color(t.tertiary));
                        }
                    }
                });
        });
        if let Some(a) = action {
            self.show_home = false;
            self.perform(a);
        } else if let Some((id, value)) = create {
            self.new_from(id, &value);
        } else if search {
            self.run("home.search", json!({}));
        } else if close || response.should_close() {
            self.show_home = false;
        }
    }
}
