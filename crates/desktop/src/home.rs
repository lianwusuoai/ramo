//! 主页：新建空白导图、从模板或图库新建、打开最近的文件。
//!
//! 模板和图库的条目来自引擎命令 `home.templates`、`home.library`，点卡片调用
//! `file.newFromTemplate`、`file.newFromLibrary`（当前文档有内容时开新标签页，不覆盖）。
//! 卡片上的缩略图按条目的结构现场画成示意图，是本软件自己的画法。

use crate::i18n::tr;
use crate::{Action, App, theme};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use mm_session::commands::Args;
use serde_json::Value;

/// 主页的分页。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HomeTab {
    #[default]
    New,
    Library,
    Mine,
}

/// 「我的导图」的名单和读过的缩略图。
#[derive(Default)]
pub(crate) struct Covers {
    /// 名单隔一会儿才重新查一次磁盘，网络盘慢时主页也不卡。
    listed: Option<(std::time::Instant, Value)>,
    /// 没有缩略图的记成 `None`，不反复读文件。
    pictures: std::collections::HashMap<CoverKey, Option<egui::TextureHandle>>,
    /// 正在后台读的那一份，一次一份。
    reading: Option<std::sync::mpsc::Receiver<(CoverKey, Option<egui::ColorImage>)>>,
}

/// 文件路径和修改时间，改过的文件重新读。
type CoverKey = (String, u64);

impl Covers {
    /// 收下读好的缩略图。
    fn collect(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(reading) = &self.reading else {
            return;
        };
        match reading.try_recv() {
            Ok((key, image)) => {
                let look = egui::TextureOptions::LINEAR;
                let picture = image.map(|i| ctx.load_texture("cover", i, look));
                self.pictures.insert(key, picture);
                self.reading = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.reading = None,
        }
    }

    fn read(&mut self, ctx: &egui::Context, key: &CoverKey) {
        if self.reading.is_some() || self.pictures.contains_key(key) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (ctx, job) = (ctx.clone(), key.clone());
        let started = std::thread::Builder::new()
            .name("home-cover".into())
            .spawn(move || {
                let bytes = mm_session::commands::map_cover(job.0.as_ref());
                let image = bytes.and_then(|b| crate::image_loader::decode(&b, 480));
                let _ = tx.send((job, image));
                ctx.request_repaint();
            });
        match started {
            Ok(_) => self.reading = Some(rx),
            Err(_) => {
                self.pictures.insert(key.clone(), None);
            }
        }
    }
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

/// 「我的导图」的一张卡片：缩略图、文件名和所在文件夹。
fn paint_map(
    ui: &egui::Ui,
    rect: Rect,
    title: &str,
    folder: &str,
    picture: Option<&egui::TextureHandle>,
    missing: bool,
) {
    let t = theme::of(ui);
    let painter = ui.painter().with_clip_rect(rect.shrink(1.));
    painter.rect_filled(rect, 8.0, t.group);
    let room = Rect::from_min_max(rect.min + Vec2::splat(7.), rect.max - Vec2::new(7., 48.));
    painter.rect_filled(room, 6.0, Color32::WHITE);
    match picture {
        Some(picture) => {
            let size = picture.resolution_vec2();
            let scale = (room.width() / size.x).min(room.height() / size.y).min(1.);
            let at = Rect::from_center_size(room.center(), size * scale);
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
            painter.image(picture.id(), at, whole, Color32::WHITE);
        }
        None => paint_preview(&painter, room.shrink(8.), "", 3, t.accent),
    }
    let line = |y: f32, text: &str, size: f32, color: Color32| {
        let font = egui::FontId::proportional(size);
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.);
        let galley = painter.layout_job(job);
        let at = Pos2::new(rect.left() + 12., rect.bottom() - y - galley.size().y / 2.);
        painter.galley(at, galley, color);
    };
    line(32., title, 14., if missing { t.secondary } else { t.label });
    let below = if missing {
        tr("文件不在原处了")
    } else {
        folder
    };
    line(14., below, theme::size::CAPTION, t.secondary);
}

/// 按结构画一张示意图：中心主题加几条分支。
fn paint_preview(
    painter: &egui::Painter,
    rect: Rect,
    structure: &str,
    branches: usize,
    accent: Color32,
) {
    let ink = accent.gamma_multiply(0.78);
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
    if s.starts_with("tree") {
        root = node(Pos2::new(rect.left() + 26., rect.top() + 12.), root_w);
        let x = root.center().x;
        for i in 0..n {
            let y = root.bottom()
                + 10.
                + i as f32 * (rect.height() - 34.) / n.saturating_sub(1).max(1) as f32;
            let leaf = node(Pos2::new(rect.right() - 28., y), 38.);
            painter.line_segment([root.center_bottom(), Pos2::new(x, y)], stroke);
            painter.line_segment([Pos2::new(x, y), leaf.left_center()], stroke);
            leaves.push(leaf);
        }
    } else if s.starts_with("logic") || s.starts_with("brace") {
        root = node(Pos2::new(rect.left() + 26.0, c.y), root_w);
        for i in 0..n {
            let y = c.y + spread(i, n, rect.height() - 28.0);
            let leaf = node(Pos2::new(rect.right() - 30.0, y), 30.0);
            if s.starts_with("brace") {
                let x = root.right() + 14.0;
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [
                        root.right_center(),
                        Pos2::new(x, c.y),
                        Pos2::new(x, y),
                        leaf.left_center(),
                    ],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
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
        painter.rect_filled(leaf, 3.0, accent.gamma_multiply(0.58));
    }
    painter.rect_filled(root, 4.0, accent);
}

impl App {
    /// 一张卡片（模板或图库条目）。点了返回 `true`。
    fn home_card(&self, ui: &mut egui::Ui, card: &Card, prefix: &str, size: Vec2) -> bool {
        let t = theme::of(ui);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let name = if card.id == "blank" {
            tr("双分支导图")
        } else {
            tr(&card.title)
        };
        let label = format!("{prefix}·{name}");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label.as_str())
        });
        if ui.is_rect_visible(rect) {
            let painter = &ui.painter().with_clip_rect(rect.shrink(4.));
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
                Rect::from_min_max(rect.min + Vec2::splat(7.), rect.max - Vec2::new(7., 52.));
            let rgb = match card.id.as_str() {
                "meeting-notes" | "study-roadmap" => [12, 159, 147],
                "swot" | "decision-tree" => [228, 123, 48],
                "weekly-plan" | "launch-checklist" => [131, 99, 220],
                "reading-notes" | "knowledge-base" => [215, 84, 116],
                "okr" => [36, 151, 101],
                "product-roadmap" => [22, 151, 195],
                "brainstorm" | "sprint-retro" => [196, 104, 196],
                _ => [57, 120, 230],
            };
            let accent = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            painter.rect_filled(preview, 7.0, accent.gamma_multiply(0.11));
            paint_preview(
                painter,
                Rect::from_center_size(
                    preview.center(),
                    egui::vec2((preview.width() * 0.86).min(210.), preview.height() * 0.91),
                ),
                &card.structure,
                card.branches,
                accent,
            );
            painter.text(
                Pos2::new(rect.left() + 14., rect.bottom() - 34.),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(14.),
                t.label,
            );
            painter.text(
                Pos2::new(rect.left() + 14., rect.bottom() - 15.),
                egui::Align2::LEFT_CENTER,
                tr(&card.category),
                egui::FontId::proportional(theme::size::CAPTION),
                t.secondary,
            );
        }
        response.on_hover_text(name).clicked()
    }

    /// 「我的导图」：钉住的和最近的，点一下就打开。返回要打开的文件。
    fn my_maps(&mut self, ui: &mut egui::Ui, compact: bool) -> Option<std::path::PathBuf> {
        let t = theme::of(ui);
        let fresh = |at: &std::time::Instant| at.elapsed().as_secs() < 3;
        let listed = match self.covers.listed.take().filter(|(at, _)| fresh(at)) {
            Some(listed) => listed,
            None => {
                let listed = self.session.run("home.maps", &Args::new()).ok()?;
                (std::time::Instant::now(), listed)
            }
        };
        let listed = &self.covers.listed.insert(listed).1.clone();
        let query = self.home_query.trim().to_lowercase();
        let word = |map: &Value, key: &str| map[key].as_str().unwrap_or_default().to_string();
        let maps: Vec<&Value> = listed["maps"]
            .as_array()?
            .iter()
            .filter(|m| {
                let named = |key| word(m, key).to_lowercase().contains(&query);
                query.is_empty() || named("title") || named("folder")
            })
            .collect();
        if maps.is_empty() {
            let hint = if query.is_empty() {
                tr("打开过的导图会出现在这里，常用的可以钉住")
            } else {
                tr("没有匹配的条目")
            };
            ui.label(egui::RichText::new(hint).color(t.secondary));
            return None;
        }
        let (mut open, mut pin) = (None, None);
        self.covers.collect(ui.ctx());
        let gap = if compact { 10. } else { 18. };
        let size = Vec2::new(
            if compact { 164. } else { 216. },
            if compact { 134. } else { 172. },
        );
        egui::ScrollArea::vertical()
            .id_salt("my-maps")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                let cols = ((ui.available_width() + gap) / (size.x + gap))
                    .floor()
                    .max(1.) as usize;
                for row in maps.chunks(cols) {
                    ui.horizontal(|ui| {
                        for map in row {
                            let path = word(map, "path");
                            let cover = (path.clone(), map["modified"].as_u64().unwrap_or(0));
                            let (rect, response) =
                                ui.allocate_exact_size(size, egui::Sense::click());
                            let missing = map["missing"] == true;
                            let pinned = map["pinned"] == true;
                            let title = word(map, "title");
                            let label = format!("{}·{title}", tr("我的导图"));
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, !missing, &label)
                            });
                            if ui.is_rect_visible(rect) {
                                if !missing {
                                    self.covers.read(ui.ctx(), &cover);
                                }
                                let picture =
                                    self.covers.pictures.get(&cover).and_then(Option::as_ref);
                                paint_map(ui, rect, &title, &word(map, "folder"), picture, missing);
                                let edge = if response.hovered() {
                                    t.accent
                                } else {
                                    t.separator
                                };
                                ui.painter().rect_stroke(
                                    rect,
                                    8.0,
                                    Stroke::new(1.0, edge),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            // 右上角的图钉。
                            let spot = Rect::from_min_size(
                                rect.right_top() + Vec2::new(-34., 8.),
                                Vec2::splat(26.),
                            );
                            let name = if pinned { tr("取下") } else { tr("钉住") };
                            let mark = egui::Button::new(if pinned { "★" } else { "☆" });
                            let button = ui.put(spot, mark).on_hover_text(name);
                            button.widget_info(|| {
                                let label = format!("{name} {title}");
                                egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                            });
                            if button.clicked() {
                                pin = Some((path.clone(), !pinned));
                            } else if response.on_hover_text(&path).clicked() && !missing {
                                open = Some(path.into());
                            }
                        }
                    });
                }
            });
        if let Some((path, on)) = pin {
            self.run("home.pin", serde_json::json!({"path": path, "enabled": on}));
            self.covers.listed = None;
        }
        open
    }

    /// 首页只处理文件和标签页快捷键，避免输入搜索词时操作背后的画布。
    pub(crate) fn home_shortcuts(&mut self, ctx: &egui::Context) {
        let Some((key, modifiers)) = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if !modifiers.is_none() => Some((*key, *modifiers)),
                _ => None,
            })
        }) else {
            return;
        };
        for entry in self.menus().iter().flat_map(|m| m.entries()) {
            if entry.enabled
                && matches!(
                    entry.action,
                    Action::NewHomeTab
                        | Action::CloseWindow
                        | Action::NextTab
                        | Action::PrevTab
                        | Action::ToggleTabBar
                        | Action::New
                        | Action::Open
                )
                && let Some(shortcut) = entry.shortcut
                && shortcut.key == key
                && modifiers.matches_exact(shortcut.modifiers)
                && ctx.input_mut(|i| i.consume_shortcut(&shortcut.egui()))
            {
                self.perform(entry.action.clone());
                break;
            }
        }
    }

    /// 首页占用整个内容区。小窗保留固定操作栏，只让模板区滚动。
    pub(crate) fn home_page(&mut self, ui: &mut egui::Ui) {
        let t = theme::of(ui);
        let compact = ui.available_width() < 760. || ui.available_height() < 500.;
        let margin = if compact { 12 } else { 36 };
        let mut action = None;
        let mut create = None;
        // 最近文件等弹窗要先处理 Esc，不能同时关掉底下的首页。
        let mut close = ui.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Frame::new()
            .inner_margin(margin)
            .fill(t.chrome)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal_wrapped(|ui| {
                    let brand = egui::Id::unique("home-brand");
                    let icon = ui
                        .ctx()
                        .data_mut(|d| d.get_temp::<egui::TextureHandle>(brand))
                        .or_else(|| {
                            let raw = crate::app_icon()?;
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [raw.width as usize, raw.height as usize],
                                &raw.rgba,
                            );
                            let tex =
                                ui.ctx()
                                    .load_texture("千枝", img, egui::TextureOptions::LINEAR);
                            ui.ctx().data_mut(|d| d.insert_temp(brand, tex.clone()));
                            Some(tex)
                        });
                    if let Some(texture) = icon {
                        ui.image((texture.id(), Vec2::splat(if compact { 32. } else { 48. })));
                    }
                    ui.label(
                        egui::RichText::new(tr("千枝 · Ramo"))
                            .size(if compact { 16. } else { 22. })
                            .strong(),
                    );
                    let mut actions = |ui: &mut egui::Ui| {
                        if ui.button(tr("返回编辑")).clicked() {
                            close = true;
                        }
                        if ui.button(tr("搜索所有导图")).clicked() {
                            action = Some(Action::SearchMaps);
                        }
                        if ui.button(tr("最近文件")).clicked() {
                            action = Some(Action::OpenRecent);
                        }
                        if ui.button(tr("打开文件…")).clicked() {
                            action = Some(Action::Open);
                        }
                    };
                    if compact {
                        actions(ui);
                    } else {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    self.language_picker(ui);
                });
                ui.add_space(if compact { 6. } else { 12. });
                theme::hairline(ui);
                ui.add_space(if compact { 6. } else { 24. });
                self.welcome_bar(ui);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(tr("新建导图"))
                                    .color(t.on_accent)
                                    .strong(),
                            )
                            .fill(t.accent)
                            .min_size(egui::vec2(if compact { 84. } else { 122. }, 32.)),
                        )
                        .clicked()
                    {
                        action = Some(Action::New);
                    }
                    if let Some(tab) = theme::segmented(
                        ui,
                        Some(self.home_tab),
                        &[
                            (HomeTab::New, tr("模板")),
                            (HomeTab::Library, tr("图库")),
                            (HomeTab::Mine, tr("我的导图")),
                        ],
                    ) {
                        self.home_tab = tab;
                        self.home_query.clear();
                    }
                    let search = egui::TextEdit::singleline(&mut self.home_query)
                        .hint_text(if self.home_tab == HomeTab::Mine {
                            tr("搜索我的导图")
                        } else {
                            tr("搜索模板或图库")
                        })
                        .desired_width(if compact { 162. } else { 230. });
                    if compact {
                        ui.add(search);
                    } else {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(search);
                        });
                    }
                });
                if self.home_tab == HomeTab::Mine {
                    ui.add_space(if compact { 10. } else { 24. });
                    if let Some(path) = self.my_maps(ui, compact) {
                        action = Some(Action::OpenPath(path));
                    }
                    return;
                }
                let library = self.home_tab == HomeTab::Library;
                let (cmd, key, prefix) = if library {
                    ("home.library", "items", tr("图库"))
                } else {
                    ("home.templates", "templates", tr("模板"))
                };
                let query = self.home_query.trim().to_lowercase();
                let mut listed = self
                    .session
                    .run(cmd, &Args::new())
                    .map(|v| cards(&v, key))
                    .unwrap_or_default();
                if !query.is_empty() {
                    listed.retain(|card| {
                        let alias = if card.id == "blank" {
                            "双分支导图"
                        } else {
                            ""
                        };
                        [
                            alias,
                            &card.id,
                            &card.title,
                            &card.category,
                            &card.structure,
                        ]
                        .into_iter()
                        .any(|name| {
                            name.to_lowercase().contains(&query)
                                || tr(name).to_lowercase().contains(&query)
                        })
                    });
                }
                ui.add_space(if compact { 10. } else { 24. });
                if !compact {
                    ui.label(
                        egui::RichText::new(if library {
                            tr("精选图库")
                        } else {
                            tr("从模板开始")
                        })
                        .size(18.)
                        .strong(),
                    );
                    ui.add_space(10.);
                }
                let list_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt(prefix)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let gap = if compact { 10. } else { 18. };
                        let available = ui.available_width() - 10.;
                        let cols = (((available + gap) / (if compact { 170. } else { 230. } + gap))
                            .floor() as usize)
                            .clamp(1, if listed.len() == 9 { 3 } else { 4 });
                        let w = ((available + gap) / cols as f32 - gap).floor().min(420.);
                        let h = if compact {
                            134.
                        } else {
                            let rows = listed.len().div_ceil(cols).max(1) as f32;
                            ((list_height + gap) / rows - gap)
                                .min(w * 0.72)
                                .clamp(152., 224.)
                                .floor()
                        };
                        ui.spacing_mut().item_spacing = Vec2::splat(gap);
                        if listed.is_empty() {
                            ui.label(egui::RichText::new(tr("没有匹配的条目")).color(t.secondary));
                            if ui.button(tr("清除搜索")).clicked() {
                                self.home_query.clear();
                            }
                        }
                        for row in listed.chunks(cols) {
                            ui.horizontal(|ui| {
                                for card in row {
                                    if self.home_card(ui, card, prefix, Vec2::new(w, h)) {
                                        create = Some((
                                            if library {
                                                "file.newFromLibrary"
                                            } else {
                                                "file.newFromTemplate"
                                            },
                                            card.id.clone(),
                                        ));
                                    }
                                }
                            });
                        }
                    });
            });
        if let Some(a) = action {
            // 取消选文件或关闭最近列表时仍在主页。成功打开后由 document_replaced 离开。
            if matches!(a, Action::New) {
                self.show_home = false;
            }
            self.perform(a);
        } else if let Some((id, value)) = create {
            self.new_from(id, &value);
        } else if close {
            self.show_home = false;
        }
    }
}
