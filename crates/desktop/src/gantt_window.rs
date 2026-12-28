//! 甘特图窗口：左边是任务和各列数据，右边是时间条，底下改选中任务的细节。
//! 日期、依赖、进度的改动都走 `gantt.*` 命令，可以撤销。

use crate::App;
use crate::i18n::{message, tr};
use crate::theme;
use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;
const ROW: f32 = 28.0;
const NAMES: f32 = 180.0;

/// 可以显示的列：命令里的名字、显示名、宽度。任务名总是显示。
const COLUMNS: &[(&str, &str, f32)] = &[
    ("start", "开始", 72.0),
    ("due", "截止", 72.0),
    ("duration", "天数", 44.0),
    ("progress", "进度", 48.0),
    ("priority", "优先级", 48.0),
    ("assignees", "负责人", 80.0),
    ("status", "状态", 60.0),
    ("dependencies", "前置任务", 90.0),
];

const STATUSES: &[(&str, &str)] = &[
    ("todo", "未完成"),
    ("done", "已完成"),
    ("cancelled", "已取消"),
];

/// 要执行的命令和参数。
type Change = (&'static str, Value);

/// 甘特图窗口的数据，文档改动或换画布后重新取。
pub(crate) struct Gantt {
    stamp: (u64, u64, usize),
    view: Value,
    /// 每个任务的完整字段。
    rows: Value,
    columns: Value,
    drag: Option<Drag>,
    form: Option<Form>,
    /// 正在从哪个任务往外拉依赖线。
    linking: Option<String>,
    /// 用键盘换了任务，下一帧把焦点移过去。
    focus: Option<String>,
}

struct Drag {
    topic: String,
    /// 拖条的右端只改截止日期，拖中间整体平移。
    resize: bool,
    moved: f32,
}

/// 选中任务的细节，改完才写进文档。
struct Form {
    topic: String,
    progress: f32,
    assignees: String,
}

fn names(row: &Value) -> String {
    row["assignees"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn title<'a>(id: &Value, rows: &'a [Value]) -> &'a str {
    rows.iter()
        .find(|r| r["topic"] == *id)
        .and_then(|r| r["title"].as_str())
        .unwrap_or_default()
}

fn cell_text(column: &str, row: &Value, rows: &[Value]) -> String {
    let value = &row[column];
    match column {
        "start" | "due" => value.as_i64().map_or_else(String::new, |ms| {
            let (y, m, d) = mm_session::civil_date(mm_layout::dates::civil_ms(ms).div_euclid(DAY));
            format!("{y:04}-{m:02}-{d:02}")
        }),
        "duration" => value
            .as_f64()
            .map_or_else(String::new, |ms| format!("{:.0}", ms / DAY as f64)),
        "progress" => value
            .as_f64()
            .map_or_else(String::new, |p| format!("{:.0}%", p * 100.0)),
        "assignees" => names(row),
        "status" => STATUSES
            .iter()
            .find(|(id, _)| value == id)
            .map_or_else(String::new, |(_, name)| tr(name).to_owned()),
        "dependencies" => value
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| title(&d["id"], rows))
            .collect::<Vec<_>>()
            .join(", "),
        _ => value.as_i64().map_or_else(String::new, |n| n.to_string()),
    }
}

fn columns_menu(ui: &mut egui::Ui, current: &Value) -> Option<Change> {
    let on = |id: &str| {
        current
            .as_array()
            .is_some_and(|all| all.iter().any(|c| c == id))
    };
    let mut change = None;
    ui.menu_button(tr("显示哪些列"), |ui| {
        for (id, name, _) in COLUMNS {
            let mut shown = on(id);
            if ui.checkbox(&mut shown, tr(name)).changed() {
                let columns: Vec<&str> = std::iter::once("title")
                    .chain(
                        COLUMNS
                            .iter()
                            .map(|(c, _, _)| *c)
                            .filter(|c| if c == id { shown } else { on(c) }),
                    )
                    .collect();
                change = Some(("gantt.columns", json!({ "columns": columns })));
            }
        }
    });
    change
}

/// 任务的右键菜单。
fn task_menu(ui: &mut egui::Ui, id: &str, row: &Value, rows: &[Value]) -> Option<Change> {
    let mut change = None;
    let mut item = |ui: &mut egui::Ui, label: &str, command, args| {
        if ui.button(label).clicked() {
            change = Some((command, args));
        }
    };
    if row["summary"] != true {
        for (label, command, days) in [
            ("提前一天", "gantt.quickEditStart", -1),
            ("推后一天", "gantt.quickEditStart", 1),
            ("缩短一天", "gantt.quickEditDuration", -1),
            ("延长一天", "gantt.quickEditDuration", 1),
        ] {
            item(
                ui,
                tr(label),
                command,
                json!({"topic": id, "delta": days * DAY}),
            );
        }
        ui.separator();
    }
    for (status, name) in STATUSES {
        if row["status"] != *status {
            item(
                ui,
                tr(name),
                "gantt.edit",
                json!({"topic": id, "status": status}),
            );
        }
    }
    ui.separator();
    item(
        ui,
        tr("按子任务汇总日期和进度"),
        "gantt.summaryTask",
        json!({"topic": id}),
    );
    for link in row["dependencies"].as_array().into_iter().flatten() {
        item(
            ui,
            &message("取消依赖「{}」", &[&title(&link["id"], rows)]),
            "gantt.linkTasks",
            json!({"from": link["id"], "to": id, "unlink": true}),
        );
    }
    change
}

/// 选中任务的进度、优先级和负责人。
fn task_form(ui: &mut egui::Ui, form: &mut Option<Form>, row: &Value) -> Option<Change> {
    let topic = row["topic"].as_str()?;
    if form.as_ref().is_none_or(|f| f.topic != topic) {
        *form = Some(Form {
            topic: topic.to_owned(),
            progress: row["progress"].as_f64().unwrap_or(0.0) as f32 * 100.0,
            assignees: names(row),
        });
    }
    let form = form.as_mut()?;
    let mut change = None;
    let mut set = |key: &str, value: Value| {
        change = Some(("gantt.editByPanel", json!({"topic": topic, key: value})));
    };
    ui.horizontal_wrapped(|ui| {
        ui.strong(row["title"].as_str().unwrap_or_default());
        let label = ui.label(tr("进度"));
        let slider = ui
            .add(
                egui::Slider::new(&mut form.progress, 0.0..=100.0)
                    .step_by(5.0)
                    .suffix("%"),
            )
            .labelled_by(label.id);
        // 拖的过程不写，松手才记一步。
        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
            set("progress", json!(form.progress.round()));
        }
        let label = ui.label(tr("优先级"));
        let now = row["priority"].as_u64().unwrap_or(0);
        egui::ComboBox::from_id_salt("gantt-priority")
            .width(48.0)
            .selected_text(now.to_string())
            .show_ui(ui, |ui| {
                for value in 0..=9u64 {
                    if ui
                        .selectable_label(value == now, value.to_string())
                        .clicked()
                    {
                        set("priority", json!(value));
                    }
                }
            })
            .response
            .labelled_by(label.id);
        let label = ui.label(tr("负责人"));
        let people = ui
            .add(
                egui::TextEdit::singleline(&mut form.assignees)
                    .hint_text(tr("多个人用逗号隔开"))
                    .desired_width(180.0),
            )
            .labelled_by(label.id);
        if people.lost_focus() && form.assignees != names(row) {
            let people: Vec<&str> = form
                .assignees
                .split([',', '，', '、'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            set("assignees", json!(people));
        }
    });
    change
}

impl App {
    /// 甘特图窗口。左边是任务名，右边是时间条：拖中间改日期，拖右端改截止日期。
    pub(crate) fn gantt_window(&mut self, ctx: &egui::Context) {
        if !self.session.view().gantt_open {
            self.gantt = None;
            return;
        }
        let stamp = (self.epoch, self.session.doc().revision(), self.sheet);
        if self.gantt.as_ref().is_none_or(|g| g.stamp != stamp) {
            // 只读取数据，不动状态栏里的提示。
            let args = [
                ("sheet".to_string(), json!(self.sheet)),
                ("enabled".to_string(), json!(true)),
            ];
            let Ok(mut data) = self.session.run("gantt.open", &args.into_iter().collect()) else {
                return;
            };
            self.gantt = Some(Gantt {
                stamp,
                view: data["view"].take(),
                rows: data["rows"].take(),
                columns: data["columns"].take(),
                drag: None,
                form: None,
                linking: None,
                focus: None,
            });
        }
        let Some(mut gantt) = self.gantt.take() else {
            return;
        };
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let mut open = true;
        let mut chosen = None;
        let mut edit = None;
        let mut print = false;
        let mut step = None;
        let selected = self.selected.clone();
        egui::Window::new(tr("甘特图"))
            .open(&mut open)
            .default_size(vec2(920.0, 420.0))
            .show(ctx, |ui| {
                let view = &gantt.view;
                let bars = view["bars"].as_array().map_or(&[][..], Vec::as_slice);
                if bars.is_empty() {
                    ui.label(tr("这张画布还没有任务"));
                    ui.weak(tr(
                        "先选中主题，用「插入」菜单添加任务并填写日期，再回到这里。",
                    ));
                    return;
                }
                ui.horizontal(|ui| {
                    edit = columns_menu(ui, &gantt.columns);
                    if ui.button(tr("甘特图风险")).clicked() {
                        self.open_project("project.risks");
                    }
                    for (label, file, extension, id) in [
                        ("导出图片…", "甘特图.png", "png", "gantt.exportImage"),
                        ("导出 PDF…", "甘特图.pdf", "pdf", "gantt.exportPdf"),
                        ("导出网页…", "甘特图.html", "html", "gantt.exportWeb"),
                    ] {
                        if ui.button(tr(label)).clicked()
                            && let Some(path) = self.dialogs.save(tr(file), extension)
                        {
                            edit = Some((
                                id,
                                json!({"path": path.display().to_string(), "sheet": self.sheet,
                                       "overwrite": true}),
                            ));
                        }
                    }
                    print = ui.button(tr("打印…")).clicked();
                    ui.weak(tr("拖动时间条改日期，从右侧圆点拖到另一个任务建立依赖"));
                });
                let details = gantt.rows.as_array().map_or(&[][..], Vec::as_slice);
                let detail = |id: &str| details.iter().find(|r| r["topic"] == id);
                let shown: Vec<&(&str, &str, f32)> = gantt
                    .columns
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| COLUMNS.iter().find(|(id, _, _)| *id == c))
                    .collect();
                let cells: f32 = shown.iter().map(|c| c.2).sum();
                let left = NAMES + cells;
                let number = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
                let table = number(&view["scale"]["tableWidth"]);
                let day = number(&view["scale"]["dayPx"]).max(0.1);
                let rows = view["rows"].as_array().map_or(&[][..], Vec::as_slice);
                let ticks = view["ticks"].as_array().map_or(&[][..], Vec::as_slice);
                let right = ticks
                    .iter()
                    .map(|v| number(&v["x"]))
                    .chain(bars.iter().map(|b| number(&b["x"]) + number(&b["width"])))
                    .fold(table, f32::max)
                    - table
                    + 40.0;
                let height = (ui.available_height() - 74.0).max(ROW * 3.0);
                let mut linking = gantt.linking.take();
                let mut dropped = None;
                let focus = gantt.focus.take();
                egui::ScrollArea::both().max_height(height).show(ui, |ui| {
                    let size = vec2(left + right, ROW * (bars.len() as f32 + 1.0));
                    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
                    let painter = ui.painter_at(area.intersect(ui.clip_rect()));
                    let font = egui::FontId::proportional(theme::size::CAPTION);
                    let x = |v: f32| area.left() + left + v - table;
                    let y = |row: usize| area.top() + ROW * (row as f32 + 1.0);
                    let mut at = area.left() + NAMES;
                    for (_, name, width) in &shown {
                        painter.text(
                            pos2(at + 4.0, area.top() + ROW / 2.0),
                            egui::Align2::LEFT_CENTER,
                            tr(name),
                            font.clone(),
                            t.secondary,
                        );
                        at += width;
                    }
                    let mut bar_rects = Vec::with_capacity(bars.len());
                    let mut label_end = f32::MIN;
                    for tick in ticks {
                        let at = x(number(&tick["x"]));
                        painter.vline(at, area.y_range(), Stroke::new(1.0, t.separator));
                        // 刻度太密时隔几个写一次日期。
                        if at > label_end {
                            let text = tick["date"].as_str().unwrap_or_default();
                            let drawn = painter.text(
                                pos2(at + 3.0, area.top() + ROW / 2.0),
                                egui::Align2::LEFT_CENTER,
                                text,
                                font.clone(),
                                t.secondary,
                            );
                            label_end = drawn.right() + 6.0;
                        }
                    }
                    for link in view["dependencies"].as_array().into_iter().flatten() {
                        let row = |key: &str| {
                            rows.iter()
                                .position(|r| r["topic"] == link[key])
                                .unwrap_or(0)
                        };
                        let from = pos2(x(number(&link["fromX"])), y(row("from")) + ROW / 2.0);
                        let to = pos2(x(number(&link["toX"])), y(row("to")) + ROW / 2.0);
                        let turn = from.x + 8.0;
                        painter.add(egui::Shape::line(
                            vec![from, pos2(turn, from.y), pos2(turn, to.y), to],
                            Stroke::new(1.0, t.secondary),
                        ));
                    }
                    for (i, (bar, row)) in bars.iter().zip(rows).enumerate() {
                        let id = bar["id"].as_str().unwrap_or_default();
                        let title = row["title"].as_str().unwrap_or_default();
                        let line = egui::Rect::from_min_size(
                            pos2(area.left(), y(i)),
                            vec2(area.width(), ROW),
                        );
                        let name_rect = line.with_max_x(area.left() + NAMES - 8.0);
                        let name = ui
                            .interact(name_rect, ui.scope_id().with(("name", id)), Sense::click())
                            .on_hover_text(title);
                        name.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, title)
                        });
                        if selected.as_deref() == Some(id) {
                            painter.rect_filled(line, 4.0, t.control_active);
                        }
                        let indent = (number(&row["depth"]) * 10.0).min(60.0);
                        painter
                            .with_clip_rect(name_rect.intersect(painter.clip_rect()))
                            .text(
                                pos2(name_rect.left() + 6.0 + indent, line.center().y),
                                egui::Align2::LEFT_CENTER,
                                title,
                                egui::FontId::proportional(theme::size::BODY),
                                t.label,
                            );

                        let mut at = area.left() + NAMES;
                        for (column, _, width) in &shown {
                            let cell =
                                egui::Rect::from_min_size(pos2(at, line.top()), vec2(*width, ROW));
                            at += width;
                            let text = detail(id)
                                .map(|r| cell_text(column, r, details))
                                .unwrap_or_default();
                            painter
                                .with_clip_rect(cell.shrink(2.0).intersect(painter.clip_rect()))
                                .text(
                                    pos2(cell.left() + 4.0, cell.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    text,
                                    font.clone(),
                                    t.secondary,
                                );
                        }

                        let summary = bar["summary"] == true;
                        let mut rect = egui::Rect::from_min_size(
                            pos2(x(number(&bar["x"])), line.top() + 6.0),
                            vec2(number(&bar["width"]), ROW - 12.0),
                        );
                        let (start, due) = (
                            bar["startMs"].as_i64().unwrap_or(0),
                            bar["dueMs"].as_i64().unwrap_or(0),
                        );
                        if let Some(drag) = &gantt.drag
                            && drag.topic == id
                        {
                            if drag.resize {
                                rect.max.x = (rect.max.x + drag.moved).max(rect.min.x + 4.0);
                            } else {
                                rect = rect.translate(vec2(drag.moved, 0.0));
                            }
                        }
                        let sense = if editable && !summary {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        };
                        let body = ui.interact(rect, ui.scope_id().with(("bar", id)), sense);
                        body.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Slider,
                                true,
                                message("{} 的时间条", &[&title]),
                            )
                        });
                        if body.drag_started() {
                            let press = ui.input(|i| i.pointer.press_origin());
                            gantt.drag = Some(Drag {
                                topic: id.to_string(),
                                resize: press.is_some_and(|p| p.x > rect.right() - 7.0),
                                moved: 0.0,
                            });
                        }
                        if let Some(drag) = &mut gantt.drag
                            && drag.topic == id
                        {
                            drag.moved += body.drag_delta().x;
                            if body.drag_stopped() {
                                // 按整天取整，最短一天。
                                let shift = (drag.moved / day).round() as i64 * DAY;
                                let (from, to) = if drag.resize {
                                    (start, (due + shift).max(start + DAY))
                                } else {
                                    (start + shift, due + shift)
                                };
                                if shift != 0 && from >= 0 {
                                    edit = Some((
                                        "gantt.edit",
                                        json!({
                                            "topic": id, "start": from, "due": to,
                                            "duration": to - from,
                                        }),
                                    ));
                                }
                                gantt.drag = None;
                            }
                        }
                        if editable && !summary && body.hovered() {
                            let near_end = ui
                                .input(|i| i.pointer.hover_pos())
                                .is_some_and(|p| p.x > rect.right() - 7.0);
                            ui.ctx().set_cursor_icon(if near_end {
                                egui::CursorIcon::ResizeHorizontal
                            } else {
                                egui::CursorIcon::Grab
                            });
                        }
                        bar_rects.push((id, rect));
                        if editable && !summary {
                            // 圆点平时不显示，指到这一行才出来，免得满屏都是点。
                            let dot = pos2(rect.right() + 9.0, rect.center().y);
                            let handle = ui.interact(
                                egui::Rect::from_center_size(dot, vec2(14.0, ROW - 6.0)),
                                ui.scope_id().with(("link", id)),
                                Sense::drag(),
                            );
                            handle.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Slider,
                                    true,
                                    message("从 {} 连到后续任务", &[&title]),
                                )
                            });
                            if handle.drag_started() {
                                linking = Some(id.to_string());
                            }
                            let active = linking.as_deref() == Some(id);
                            if active || handle.hovered() || body.hovered() || name.hovered() {
                                painter.circle_filled(dot, 4.0, t.accent);
                            }
                            if active && let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                                painter.line_segment([dot, p], Stroke::new(1.5, t.accent));
                                dropped = handle.drag_stopped().then_some((id, p));
                            }
                        }
                        if name.clicked() || body.clicked() {
                            chosen = Some(id.to_string());
                            name.request_focus();
                        }
                        if name.has_focus() {
                            // 上下键换任务，不让焦点跑到别的按钮上。
                            ui.memory_mut(|m| {
                                m.set_focus_lock_filter(
                                    name.id,
                                    egui::EventFilter {
                                        vertical_arrows: true,
                                        ..Default::default()
                                    },
                                );
                            });
                            let pressed = |key| {
                                ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key))
                            };
                            if let Some(direction) =
                                [(egui::Key::ArrowUp, "up"), (egui::Key::ArrowDown, "down")]
                                    .into_iter()
                                    .find_map(|(key, name)| pressed(key).then_some(name))
                            {
                                step = Some((i, direction));
                            }
                        }
                        if focus.as_deref() == Some(id) {
                            name.request_focus();
                        }
                        if editable {
                            let menu = |ui: &mut egui::Ui| {
                                let menu = detail(id).and_then(|r| task_menu(ui, id, r, details));
                                if menu.is_some() {
                                    edit = menu;
                                    ui.close();
                                }
                            };
                            name.union(body).context_menu(menu);
                        }
                        let color = match bar["status"].as_str() {
                            Some("done") => Color32::from_rgb(0x4C, 0xA9, 0x6B),
                            Some("cancelled") => t.tertiary,
                            _ if summary => t.secondary,
                            _ => Color32::from_rgb(0x4A, 0x86, 0xD8),
                        };
                        painter.rect_filled(rect, 4.0, color.gamma_multiply(0.45));
                        let done = number(&bar["progress"]).clamp(0.0, 1.0);
                        painter.rect_filled(
                            rect.with_max_x(rect.left() + rect.width() * done),
                            4.0,
                            color,
                        );
                        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, color), StrokeKind::Inside);
                    }
                    if let Some((from, at)) = dropped {
                        linking = None;
                        let to = bar_rects.iter().find(|(id, r)| {
                            *id != from
                                && r.expand2(vec2(6.0, (ROW - r.height()) / 2.0)).contains(at)
                        });
                        if let Some((to, _)) = to {
                            edit = Some(("gantt.linkTasks", json!({"from": from, "to": to})));
                        }
                    }
                });
                if ui.input(|i| i.pointer.any_down()) {
                    gantt.linking = linking;
                }
                if editable && let Some(row) = selected.as_deref().and_then(detail) {
                    ui.separator();
                    if let Some(change) = task_form(ui, &mut gantt.form, row) {
                        edit = Some(change);
                    }
                }
            });
        if let Some((row, direction)) = step
            && let Some(next) = self.run(
                "gantt.navigate",
                json!({"sheet": self.sheet, "row": row, "direction": direction}),
            )
        {
            chosen = next["topic"].as_str().map(str::to_owned);
            gantt.focus.clone_from(&chosen);
        }
        self.gantt = Some(gantt);
        if let Some((id, args)) = edit {
            let path = args["path"].as_str().map(str::to_owned);
            if self.run(id, args).is_some() {
                if let Some(path) = path {
                    self.status = Some(message("已导出到 {}", &[&path]));
                }
                // 列设置不改文档，要自己重新取一次。
                if id == "gantt.columns" {
                    self.gantt = None;
                }
            }
        }
        if print {
            self.open_print("gantt");
        }
        if let Some(id) = chosen {
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
        if !open {
            self.run("gantt.open", json!({ "enabled": false }));
        }
    }
}
