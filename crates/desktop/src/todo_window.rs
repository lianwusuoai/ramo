//! 所有导图的待办：一份按日期分组的清单，一张能拖着改日期的月历。
//!
//! 打开着的这份可以直接打勾、改日期；别的导图只看，点了跳过去。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui::{self, Sense, Stroke, StrokeKind, vec2};
use mm_session::library::{self, Library, Todo, Todos};
use mm_session::{day_text, parse_day};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

const CELL: egui::Vec2 = vec2(98.0, 76.0);
/// 一格里最多写几条。
const IN_CELL: usize = 3;

pub(crate) struct TodoView {
    calendar: bool,
    done: bool,
    /// 月历显示哪个月：那个月 1 号是第几天。
    month: i64,
    others: Option<(Todos, bool)>,
    coming: Option<Receiver<(Todos, bool)>>,
    stop: Arc<AtomicBool>,
    /// 正在拖的主题。
    held: Option<String>,
    /// 在清单里点开、只看这一天。
    day: Option<i64>,
}

impl Drop for TodoView {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `day` 所在月份的 1 号，往后挪 `by` 个月。
fn month_start(day: i64, by: i64) -> i64 {
    let text = day_text(day);
    let mut parts = text.split('-').filter_map(|p| p.parse::<i64>().ok());
    let (y, m) = (parts.next().unwrap_or(1970), parts.next().unwrap_or(1));
    let months = (y * 12 + m - 1 + by).max(1970 * 12);
    let first = format!("{}-{:02}-01", months / 12, months % 12 + 1);
    parse_day(&first).unwrap_or(day)
}

impl App {
    pub(crate) fn open_todos(&mut self, ctx: &egui::Context, calendar: bool) {
        self.commit_edit();
        let mut view = TodoView {
            calendar,
            done: false,
            month: month_start(mm_layout::dates::today() as i64, 0),
            others: None,
            coming: None,
            stop: Arc::default(),
            held: None,
            day: None,
        };
        self.read_todos(ctx, &mut view);
        self.todos = Some(view);
    }

    /// 别的导图在后台读，不卡界面。
    fn read_todos(&self, ctx: &egui::Context, view: &mut TodoView) {
        view.stop.store(true, Ordering::Relaxed);
        view.stop = Arc::default();
        let (send, coming) = channel();
        let (files, folders) = self.session.search_scope();
        let own = self.session.path().map(std::path::PathBuf::from);
        let (stop, wake) = (view.stop.clone(), ctx.clone());
        let started = std::thread::Builder::new()
            .name("all-todos".into())
            .spawn(move || {
                let (mut files, cut) = library::collect(&files, &folders);
                files.retain(|f| {
                    own.as_ref()
                        .is_none_or(|own| !mm_session::map_link::same_file(own, f))
                });
                let found =
                    Library::default().tasks(&files, true, &|| stop.load(Ordering::Relaxed));
                if send.send((found, cut)).is_ok() {
                    wake.request_repaint();
                }
            })
            .is_ok();
        view.coming = started.then_some(coming);
        if !started {
            view.others = Some((Todos::default(), true));
        }
    }

    pub(crate) fn todo_window(&mut self, ctx: &egui::Context) {
        if let Some(calendar) = self.open_todo.take() {
            self.open_todos(ctx, calendar);
        }
        let Some(mut view) = self.todos.take() else {
            return;
        };
        if let Some(found) = view.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            view.others = Some(found);
            view.coming = None;
        }
        let mut todos = self.session.tasks_here(true);
        if let Some((others, _)) = &view.others {
            todos.extend(others.todos.iter().cloned());
        }
        todos.retain(|t| view.done || !t.done);
        library::sort_todos(&mut todos);
        let today = mm_layout::dates::today() as i64;
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let mut open = true;
        let mut act = Act::default();
        let mut again = false;
        egui::Window::new(tr("所有导图的待办"))
            .id(egui::Id::unique("all-todos"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(CELL.x * 7.0 + 40.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let pages = [(false, tr("清单")), (true, tr("月历"))];
                    if let Some(page) = theme::segmented(ui, Some(view.calendar), &pages) {
                        view.calendar = page;
                    }
                    ui.checkbox(&mut view.done, tr("做完的也显示"));
                    if ui.button(tr("重新读取")).clicked() {
                        again = true;
                    }
                    if view.coming.is_some() {
                        ui.spinner();
                    }
                });
                if let Some((others, cut)) = &view.others {
                    if !others.unreadable.is_empty() {
                        ui.weak(message(
                            "{} 个文件打不开（加密或损坏），没有算进来",
                            &[&others.unreadable.len()],
                        ));
                    }
                    if *cut {
                        ui.weak(tr("文件太多或文件夹太深，没有全部读到"));
                    }
                }
                theme::hairline(ui);
                if view.calendar {
                    let start = self
                        .session
                        .preference_value("weekStart")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("system");
                    calendar(ui, &mut view, &todos, today, editable, &mut act, start);
                } else {
                    list(ui, &todos, today, editable, &mut act);
                }
            });
        if again {
            self.read_todos(ctx, &mut view);
        }
        if let Some((id, args)) = act.step {
            self.run(id, args);
        }
        if let Some(todo) = act.go {
            if todo.path.as_os_str().is_empty() {
                self.unfold_to(&todo.topic);
                self.jump_to(&todo.topic);
            } else {
                self.go_to(todo.path, Some(todo.topic));
                // 换了打开的导图，哪些算「别的」也跟着变。
                self.read_todos(ctx, &mut view);
            }
        }
        if open {
            self.todos = Some(view);
        }
    }
}

#[derive(Default)]
struct Act {
    step: Option<(&'static str, Value)>,
    go: Option<Todo>,
}

fn map_name(todo: &Todo) -> String {
    match todo.path.file_stem() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => tr("本导图").into(),
    }
}

fn list(ui: &mut egui::Ui, todos: &[Todo], today: i64, editable: bool, act: &mut Act) {
    if todos.is_empty() {
        ui.label(message(
            "还没有待办。选中主题，从「{}」菜单里加",
            &[&tr("插入")],
        ));
        return;
    }
    let group = |t: &Todo| match t.due.map(|d| d - today) {
        _ if t.done => 5,
        Some(..0) => 0,
        Some(0) => 1,
        Some(1..=7) => 2,
        Some(_) => 3,
        None => 4,
    };
    let names = [
        tr("过期了"),
        tr("今天"),
        tr("7 天内"),
        tr("以后"),
        tr("没定日期"),
        tr("做完的"),
    ];
    egui::ScrollArea::vertical()
        .max_height(440.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (at, name) in names.iter().enumerate() {
                let these: Vec<&Todo> = todos.iter().filter(|t| group(t) == at).collect();
                if these.is_empty() {
                    continue;
                }
                ui.add_space(theme::GRID);
                theme::section_title(ui, &format!("{name}  {}", these.len()));
                for todo in these {
                    ui.push_id((&todo.path, &todo.topic), |ui| {
                        row(ui, todo, today, editable, act);
                    });
                }
            }
        });
}

fn row(ui: &mut egui::Ui, todo: &Todo, today: i64, editable: bool, act: &mut Act) {
    let title = crate::listed_title(&todo.title);
    let here = todo.path.as_os_str().is_empty();
    ui.horizontal(|ui| {
        let mut done = todo.done;
        let tick = ui.add_enabled(here && editable, egui::Checkbox::without_text(&mut done));
        tick.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, here && editable, done, &title)
        });
        if tick.changed() {
            let id = if done { "todo.check" } else { "todo.uncheck" };
            act.step = Some((id, json!({"topic": todo.topic})));
        }
        if !here {
            tick.on_disabled_hover_text(tr("在别的导图里，点标题打开它再改"));
        }
        let mut notes = Vec::new();
        if let Some(p) = todo.priority.filter(|p| *p > 0) {
            notes.push(format!("P{p}"));
        }
        if !todo.under.is_empty() {
            notes.push(crate::listed_title(&todo.under));
        }
        notes.push(map_name(todo));
        let button = egui::Button::new(&title).frame(false).truncate();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(due) = todo.due {
                let text = egui::RichText::new(day_text(due));
                ui.label(if due < today && !todo.done {
                    text.color(ui.visuals().error_fg_color)
                } else {
                    text.weak()
                });
                if !todo.done && due > today {
                    ui.weak(message("剩余天数 {}", &[&(due - today)]));
                }
            }
            let width = ui.available_width() * 0.45;
            ui.allocate_ui_with_layout(
                vec2(width, 18.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(width);
                    let notes = egui::RichText::new(notes.join(" · ")).weak();
                    ui.add(egui::Label::new(notes).truncate());
                },
            );
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if ui.add(button).clicked() {
                    act.go = Some(todo.clone());
                }
            });
        });
    });
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("monday", "周一"),
    ("tuesday", "周二"),
    ("wednesday", "周三"),
    ("thursday", "周四"),
    ("friday", "周五"),
    ("saturday", "周六"),
    ("sunday", "周日"),
];

fn calendar(
    ui: &mut egui::Ui,
    view: &mut TodoView,
    todos: &[Todo],
    today: i64,
    editable: bool,
    act: &mut Act,
    start: &str,
) {
    let t = theme::of(ui);
    let index = WEEKDAYS.iter().position(|(id, _)| *id == start);
    let first_day = index.unwrap_or(0);
    ui.horizontal_wrapped(|ui| {
        for (label, by) in [(tr("上个月"), -1), (tr("下个月"), 1)] {
            if ui.button(label).clicked() {
                view.month = month_start(view.month, by);
                view.day = None;
            }
        }
        if ui.button(tr("回到今天")).clicked() {
            view.month = month_start(today, 0);
            view.day = None;
        }
        let text = day_text(view.month);
        ui.strong(text.get(..7).unwrap_or(&text));
        let current = index.map_or("默认", |i| WEEKDAYS[i].1);
        let spoken = message("每周从 {} 开始", &[&tr(current)]);
        let list = egui::ComboBox::from_id_salt("first-weekday")
            .selected_text(&spoken)
            .show_ui(ui, |ui| {
                for (id, key) in std::iter::once(("system", "默认")).chain(WEEKDAYS) {
                    if ui.selectable_label(id == start, tr(key)).clicked() {
                        act.step = Some(("pref.weekStart", json!({"day":id})));
                    }
                }
            });
        list.response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &spoken));
    });
    let mut cells = Vec::new();
    // 1970-01-01 是星期四，按周首日回退到月初所在行的第一格。
    let first = view.month - (view.month + 3 - first_day as i64).rem_euclid(7);
    let next = month_start(view.month, 1);
    let mut dropped = None;
    let mut chip = |ui: &mut egui::Ui, todo: &Todo, held: &mut Option<String>| {
        let movable = editable && todo.path.as_os_str().is_empty() && !todo.done;
        let sense = if movable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let mine = held.as_deref() == Some(todo.topic.as_str()) && movable;
        let mut text = egui::RichText::new(crate::listed_title(&todo.title)).size(11.0);
        if todo.done {
            text = text.strikethrough().weak();
        } else if todo.due.is_some_and(|d| d < today) {
            text = text.color(ui.visuals().error_fg_color);
        } else if !todo.path.as_os_str().is_empty() {
            text = text.weak();
        }
        if mine {
            text = text.background_color(t.accent_soft);
        }
        let body = ui
            .add(
                egui::Label::new(text)
                    .truncate()
                    .selectable(false)
                    .sense(sense),
            )
            .on_hover_text(format!(
                "{} · {}",
                crate::listed_title(&todo.title),
                map_name(todo)
            ));
        if body.drag_started() {
            *held = Some(todo.topic.clone());
        }
        if body.drag_stopped() && mine {
            dropped = ui.input(|i| i.pointer.latest_pos()).zip(held.take());
        }
        if body.clicked() {
            act.go = Some(todo.clone());
        }
    };
    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
    ui.horizontal(|ui| {
        let mut week = WEEKDAYS;
        week.rotate_left(first_day);
        for (_, name) in week {
            ui.add_sized(
                vec2(CELL.x, 16.0),
                egui::Label::new(egui::RichText::new(tr(name)).weak()),
            );
        }
    });
    let pointer = ui.input(|i| i.pointer.latest_pos());
    for week in 0..6 {
        if first + week * 7 >= next {
            break;
        }
        ui.horizontal(|ui| {
            for day in first + week * 7..first + week * 7 + 7 {
                let (rect, _) = ui.allocate_exact_size(CELL, Sense::hover());
                cells.push((day, rect));
                let inside = (view.month..next).contains(&day);
                let fill = if inside { t.control } else { t.group };
                ui.painter().rect_filled(rect, 4.0, fill);
                let over = view.held.is_some() && pointer.is_some_and(|p| rect.contains(p));
                if over || day == today {
                    let width = if over { 2.0 } else { 1.0 };
                    let edge = Stroke::new(width, t.accent);
                    ui.painter()
                        .rect_stroke(rect, 4.0, edge, StrokeKind::Inside);
                }
                let mut cell = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("day", day))
                        .max_rect(rect.shrink(4.0))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let ui = &mut cell;
                let text = day_text(day);
                let number =
                    egui::RichText::new(text.get(8..).unwrap_or_default().trim_start_matches('0'))
                        .size(11.0);
                ui.label(if day == today {
                    number.strong()
                } else {
                    number.weak()
                });
                let these: Vec<&Todo> = todos.iter().filter(|t| t.due == Some(day)).collect();
                // 放不下就留一行写还有几个。
                let shown = if these.len() > IN_CELL {
                    IN_CELL - 1
                } else {
                    IN_CELL
                };
                for todo in these.iter().take(shown) {
                    ui.push_id((&todo.path, &todo.topic), |ui| {
                        chip(ui, todo, &mut view.held);
                    });
                }
                if these.len() > IN_CELL {
                    let more = message("还有 {} 个", &[&(these.len() - shown)]);
                    let more = egui::Label::new(egui::RichText::new(more).size(11.0).weak());
                    if ui.add(more.sense(Sense::click())).clicked() {
                        view.day = (view.day != Some(day)).then_some(day);
                    }
                }
            }
        });
    }
    if let Some(day) = view.day {
        theme::section_title(ui, &day_text(day));
        ui.horizontal_wrapped(|ui| {
            for todo in todos.iter().filter(|t| t.due == Some(day)) {
                ui.push_id((&todo.path, &todo.topic), |ui| {
                    chip(ui, todo, &mut view.held);
                });
            }
        });
    }
    let loose: Vec<&Todo> = todos
        .iter()
        .filter(|t| t.due.is_none() && !t.done)
        .collect();
    if !loose.is_empty() {
        ui.add_space(theme::GRID);
        theme::section_title(ui, &format!("{}  {}", tr("没定日期"), loose.len()));
        egui::ScrollArea::vertical()
            .max_height(70.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.horizontal_wrapped(|ui| {
                    for todo in loose {
                        ui.push_id((&todo.path, &todo.topic), |ui| {
                            chip(ui, todo, &mut view.held);
                        });
                    }
                });
            });
    }
    if editable {
        ui.weak(tr("把这份导图里的任务拖到别的日子，截止日期就改了"));
    }
    if let Some((at, topic)) = dropped
        && let Some((day, _)) = cells.iter().find(|(_, r)| r.contains(at))
    {
        act.step = Some((
            "task.setDue",
            json!({"topic": topic, "date": day_text(*day)}),
        ));
    }
}
