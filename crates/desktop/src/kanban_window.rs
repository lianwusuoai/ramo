//! 看板窗口：一列一种状态（或优先级、标签），拖动卡片换列。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui::{self, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

const WIDTH: f32 = 210.0;

pub(crate) struct Kanban {
    stamp: (u64, u64, usize, Option<&'static str>),
    columns: Value,
    /// 正在拖的卡片：主题 ID 和原来的列。
    drag: Option<(String, String)>,
    /// 正在往哪一列加卡片，和已经打的字。
    adding: Option<(String, String)>,
}

/// 列名。标签列直接用标签本身。
fn column_name(by: &str, id: &str) -> String {
    match (by, id) {
        ("status", "todo") => tr("未开始").into(),
        ("status", "doing") => tr("进行中").into(),
        ("status", "done") => tr("已完成").into(),
        ("status", _) => tr("已取消").into(),
        ("priority", "none") => tr("没有优先级").into(),
        ("priority", n) => message("优先级 {}", &[&n]),
        ("marker", "none") => tr("没有标记").into(),
        (_, "none") => tr("没有标签").into(),
        (_, label) => label.to_owned(),
    }
}

impl App {
    pub(crate) fn kanban_window(&mut self, ctx: &egui::Context) {
        let Some(by) = self.session.view().kanban else {
            self.kanban = None;
            return;
        };
        let stamp = (
            self.epoch,
            self.session.doc().revision(),
            self.sheet,
            Some(by),
        );
        if self.kanban.as_ref().is_none_or(|k| k.stamp != stamp) {
            // 只读取数据，不动状态栏里的提示。
            let args = json!({"sheet": self.sheet, "enabled": true, "by": by});
            let args = args.as_object().cloned().unwrap_or_default();
            let Ok(mut data) = self.session.run("kanban.open", &args) else {
                return;
            };
            let adding = self.kanban.take().and_then(|k| k.adding);
            self.kanban = Some(Kanban {
                stamp,
                columns: data["columns"].take(),
                drag: None,
                adding,
            });
        }
        let Some(mut board) = self.kanban.take() else {
            return;
        };
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let selected = self.selected.clone();
        let mut open = true;
        let mut step: Option<(&'static str, Value)> = None;
        let mut chosen = None;
        let mut regroup = None;
        egui::Window::new(tr("看板"))
            .open(&mut open)
            .default_size(vec2(WIDTH * 4.0 + 60.0, 440.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("分列方式"));
                    let choices = [
                        ("status", tr("状态")),
                        ("priority", tr("优先级")),
                        ("label", tr("标签")),
                        ("marker", tr("标记")),
                    ];
                    regroup = theme::segmented(ui, Some(by), &choices);
                    ui.weak(tr("拖动卡片换列，双击在导图里找到它"));
                });
                ui.add_space(theme::GRID);
                let columns = board.columns.as_array().map_or(&[][..], Vec::as_slice);
                let height = (ui.available_height() - 16.0).max(160.0);
                let mut rects: Vec<(&str, Rect)> = Vec::new();
                let mut dropped = None;
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for column in columns {
                            let id = column["id"].as_str().unwrap_or_default();
                            let cards = column["cards"].as_array().map_or(&[][..], Vec::as_slice);
                            let name = column_name(by, id);
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(WIDTH, height), Sense::hover());
                            rects.push((id, rect));
                            let over = board.drag.is_some()
                                && ui
                                    .input(|i| i.pointer.latest_pos())
                                    .is_some_and(|p| rect.contains(p));
                            ui.painter().rect_filled(rect, 8.0, t.control);
                            if over {
                                ui.painter().rect_stroke(
                                    rect,
                                    8.0,
                                    Stroke::new(1.5, t.accent),
                                    StrokeKind::Inside,
                                );
                            }
                            let mut inside = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt(("column", id))
                                    .max_rect(rect.shrink(8.0))
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            let ui = &mut inside;
                            ui.horizontal(|ui| {
                                if by == "marker" && id != "none" {
                                    // 标记没有名字，直接画出来。
                                    let (at, seen) =
                                        ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                    crate::canvas::paint_marker(ui.painter(), at.min, 20.0, id);
                                    seen.on_hover_text(id);
                                } else {
                                    ui.strong(&name);
                                }
                                ui.weak(cards.len().to_string());
                                if !editable {
                                    return;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let plus = ui.small_button("＋");
                                        plus.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                true,
                                                message("在「{}」里加任务", &[&name]),
                                            )
                                        });
                                        if plus.clicked() {
                                            board.adding = Some((id.to_owned(), String::new()));
                                        }
                                    },
                                );
                            });
                            if let Some((into, title)) = &mut board.adding
                                && into == id
                            {
                                let edit = ui.add(
                                    egui::TextEdit::singleline(title)
                                        .hint_text(tr("任务名称，回车添加"))
                                        .desired_width(f32::INFINITY),
                                );
                                if edit.lost_focus() {
                                    if ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        && !title.trim().is_empty()
                                    {
                                        step = Some((
                                            "kanban.add",
                                            json!({"title": title, "by": by, "column": id}),
                                        ));
                                    }
                                    board.adding = None;
                                } else if !edit.has_focus() {
                                    edit.request_focus();
                                }
                            }
                            egui::ScrollArea::vertical()
                                .id_salt(("cards", id))
                                .auto_shrink(false)
                                .show(ui, |ui| {
                                    for card in cards {
                                        let topic = card["topic"].as_str().unwrap_or_default();
                                        let movable =
                                            editable && (by != "status" || card["summary"] != true);
                                        let held =
                                            board.drag.as_ref().is_some_and(|(id, _)| id == topic);
                                        let on = selected.as_deref() == Some(topic);
                                        let body = card_ui(ui, &t, card, id, on, held, movable);
                                        if body.drag_started() {
                                            board.drag = Some((topic.to_owned(), id.to_owned()));
                                        }
                                        if body.drag_stopped() {
                                            dropped = ui
                                                .input(|i| i.pointer.latest_pos())
                                                .zip(board.drag.take());
                                        }
                                        if body.clicked() {
                                            chosen = Some((topic.to_owned(), false));
                                        }
                                        if body.double_clicked() {
                                            chosen = Some((topic.to_owned(), true));
                                        }
                                    }
                                });
                        }
                    });
                });
                if let Some((at, (topic, from))) = dropped
                    && let Some((to, _)) = rects.iter().find(|(_, r)| r.contains(at))
                    && *to != from
                {
                    step = Some((
                        "kanban.move",
                        json!({"topic": topic, "by": by, "column": to, "from": from}),
                    ));
                }
            });
        self.kanban = Some(board);
        if let Some((id, mut args)) = step {
            if id == "kanban.add" {
                args["sheet"] = json!(self.sheet);
            }
            self.run(id, args);
        }
        if let Some((id, show)) = chosen {
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
            open &= !show;
        }
        if let Some(by) = regroup {
            self.run("kanban.open", json!({"by": by, "enabled": true}));
        }
        if !open {
            self.run("kanban.open", json!({"enabled": false}));
        }
    }
}

fn card_ui(
    ui: &mut egui::Ui,
    t: &theme::Tokens,
    card: &Value,
    column: &str,
    selected: bool,
    held: bool,
    movable: bool,
) -> egui::Response {
    let title = card["title"].as_str().unwrap_or_default();
    let mut notes = Vec::new();
    if let Some(parent) = card["parent"].as_str() {
        notes.push(parent.to_owned());
    }
    if let Some(p) = card["priority"].as_u64().filter(|p| *p > 0) {
        notes.push(format!("P{p}"));
    }
    if let Some(p) = card["progress"].as_f64().filter(|p| *p > 0.0 && *p < 1.0) {
        notes.push(format!("{:.0}%", p * 100.0));
    }
    if let Some(due) = card["due"].as_str() {
        notes.push(due.to_owned());
    }
    let width = ui.available_width();
    let font = |size| egui::FontId::proportional(size);
    let painter = ui.painter();
    let title_text = painter.layout(
        title.to_owned(),
        font(theme::size::BODY),
        t.label,
        width - 20.0,
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        notes.join(" · "),
        font(theme::size::CAPTION),
        t.secondary,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 20.0);
    let note = painter.layout_job(job);
    let height = title_text.size().y + note.size().y + 18.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let sense = if movable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let topic = card["topic"].as_str().unwrap_or_default();
    let body = ui.interact(rect, ui.scope_id().with((column, topic)), sense);
    body.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            message("卡片 {}", &[&title]),
        )
    });
    // 拖的时候卡片跟着指针走，画在最上层。
    let moved = if held { body.total_drag_delta() } else { None };
    let painter = if held {
        ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("kanban-held"),
        ))
    } else {
        ui.painter().clone()
    };
    let at = rect.translate(moved.unwrap_or_default());
    painter.rect_filled(at, 6.0, t.popover);
    let edge = if selected || held {
        Stroke::new(1.5, t.accent)
    } else {
        Stroke::new(1.0, t.separator)
    };
    painter.rect_stroke(at, 6.0, edge, StrokeKind::Inside);
    let text_top = at.top() + 7.0;
    let note_top = text_top + title_text.size().y + 3.0;
    painter.galley(pos2(at.left() + 10.0, text_top), title_text, t.label);
    painter.galley(pos2(at.left() + 10.0, note_top), note, t.secondary);
    if movable && body.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    ui.add_space(6.0);
    body
}
