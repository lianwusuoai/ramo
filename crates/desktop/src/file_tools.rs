//! 几个独立的小窗口：输入密码、设置密码、打印、截图分享、甘特图。
//! 窗口只收集选项，实际工作都交给引擎命令。

use crate::App;
use crate::i18n::{message, tr};
use crate::theme;
use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};
use std::path::PathBuf;

const DAY: i64 = 86_400_000;
const ROW: f32 = 28.0;
const NAMES: f32 = 200.0;

/// 同一时间只开一个的小窗口。
pub(crate) enum Tool {
    Unlock(Unlock),
    Lock(Lock),
    Print(Print),
    Shot(Shot),
}

/// 打开加密文件时输入密码。
pub(crate) struct Unlock {
    path: PathBuf,
    hint: Option<String>,
    password: String,
    error: Option<String>,
    focus: bool,
}

/// 给当前文件设置、修改或移除密码。
#[derive(Default)]
pub(crate) struct Lock {
    protected: bool,
    current: String,
    password: String,
    again: String,
    hint: String,
    error: Option<String>,
}

pub(crate) struct Print {
    printers: Vec<String>,
    printer: String,
    copies: u32,
    duplex: String,
    size: String,
    orientation: String,
    margins: String,
    all: bool,
    background: bool,
    monochrome: bool,
}

pub(crate) struct Shot {
    frame: &'static str,
    aspect: &'static str,
    shadow: bool,
    image: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
}

/// 甘特图窗口的数据，文档改动或换画布后重新取。
pub(crate) struct Gantt {
    stamp: (u64, u64, usize),
    view: Value,
    drag: Option<Drag>,
}

struct Drag {
    topic: String,
    /// 拖条的右端只改截止日期，拖中间整体平移。
    resize: bool,
    moved: f32,
}

/// 开关偏好的取值：命令返回的字符串，缺了就用后备值。
fn field(value: &Value, key: &str, fallback: &str) -> String {
    value[key].as_str().unwrap_or(fallback).to_string()
}

fn secret(ui: &mut egui::Ui, name: &str, text: &mut String) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(name));
        ui.add(
            egui::TextEdit::singleline(text)
                .password(true)
                .desired_width(220.0),
        )
        .labelled_by(label.id)
    })
    .inner
}

fn warn(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}

fn pick(ui: &mut egui::Ui, name: &str, value: &mut String, options: &[(&str, &str)]) {
    ui.horizontal(|ui| {
        ui.add_sized(vec2(96.0, 20.0), egui::Label::new(name));
        if let Some(v) = theme::segmented(ui, Some(value.as_str()), options) {
            *value = v.to_string();
        }
    });
}

impl App {
    /// 打开的是还没解锁的加密文件时，问一次密码。
    /// 菜单、拖放、最近文件、双击文件都会走到这里。
    pub(crate) fn ask_password_if_locked(&mut self) {
        if self.asked_password == Some(self.epoch)
            || self.session.is_readable()
            || !self.session.package().is_encrypted()
        {
            return;
        }
        let Some(path) = self.session.path().map(PathBuf::from) else {
            return;
        };
        self.asked_password = Some(self.epoch);
        self.tool = Some(Tool::Unlock(Unlock {
            path,
            hint: self
                .session
                .package()
                .password_hint()
                .filter(|h| !h.is_empty())
                .map(String::from),
            password: String::new(),
            error: None,
            focus: true,
        }));
    }

    pub(crate) fn open_lock(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::Lock(Lock {
            protected: self.session.active_encryption().is_some(),
            ..Lock::default()
        }));
    }

    pub(crate) fn open_print(&mut self) {
        self.commit_edit();
        let Some(printer) = self.run("print.printer", json!({})) else {
            return;
        };
        let Some(page) = self.run("print.pageSize", json!({})) else {
            return;
        };
        let on = |app: &mut App, id: &str| {
            app.run(id, json!({}))
                .is_some_and(|v| v["enabled"].as_bool() == Some(true))
        };
        let background = on(self, "print.background");
        let monochrome = on(self, "print.monochrome");
        let mut printers = vec!["System Default".to_string()];
        printers.extend(
            printer["availablePrinters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_str().map(String::from)),
        );
        // 上次选的打印机可能已经拔掉了。
        let chosen = field(&printer, "printer", "System Default");
        let chosen = if printers.contains(&chosen) {
            chosen
        } else {
            "System Default".to_string()
        };
        self.tool = Some(Tool::Print(Print {
            printer: chosen,
            printers,
            copies: printer["copies"].as_u64().unwrap_or(1).min(999) as u32,
            duplex: field(&printer, "duplex", "none"),
            size: field(&page, "size", "A4"),
            orientation: field(&page, "orientation", "landscape"),
            margins: field(&page, "margins", "normal"),
            all: false,
            background,
            monochrome,
        }));
    }

    pub(crate) fn open_shot(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::Shot(Shot {
            frame: "medium",
            aspect: "auto",
            shadow: true,
            image: None,
            texture: None,
        }));
    }

    pub(crate) fn tool_open(&self) -> bool {
        self.tool.is_some()
    }

    pub(crate) fn tool_window(&mut self, ctx: &egui::Context) {
        let Some(tool) = self.tool.take() else {
            return;
        };
        let next = match tool {
            Tool::Unlock(form) => self.unlock_window(ctx, form).map(Tool::Unlock),
            Tool::Lock(form) => self.lock_window(ctx, form).map(Tool::Lock),
            Tool::Print(form) => self.print_window(ctx, form).map(Tool::Print),
            Tool::Shot(form) => self.shot_window(ctx, form).map(Tool::Shot),
        };
        // 窗口里的动作可能已经打开了另一个窗口。
        if self.tool.is_none() {
            self.tool = next;
        }
    }

    fn unlock_window(&mut self, ctx: &egui::Context, mut form: Unlock) -> Option<Unlock> {
        // 换了标签或文件，这个窗口就不再对应当前文档。
        if self.session.path() != Some(form.path.as_path()) || self.session.is_readable() {
            return None;
        }
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unlock")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(tr("输入密码"));
            let name = form.path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(message("「{}」已加密，输入密码后才能打开。", &[&name]));
            if let Some(hint) = &form.hint {
                ui.weak(message("密码提示：{}", &[hint]));
            }
            ui.add_space(theme::GRID);
            let input = secret(ui, tr("密码"), &mut form.password);
            if form.focus {
                input.request_focus();
                form.focus = false;
            }
            warn(ui, &form.error);
            ui.add_space(theme::GRID);
            let entered = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let ready = !form.password.is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(tr("打开")))
                    .clicked()
                    || (entered && ready)
                {
                    choice = Some(true);
                }
                if ui.button(tr("取消")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => {
                let opened = self.run(
                    "file.openEncrypted",
                    json!({
                        "path": form.path.display().to_string(),
                        "password": form.password,
                        "discardChanges": true,
                    }),
                );
                if opened.is_some() {
                    self.document_replaced();
                    return None;
                }
                form.error = self.status.take();
                form.password.clear();
                form.focus = true;
                Some(form)
            }
            Some(false) => {
                self.status = Some(tr("文件还没有解锁，重新打开它可以再次输入密码").into());
                None
            }
            None => Some(form),
        }
    }

    fn lock_window(&mut self, ctx: &egui::Context, mut form: Lock) -> Option<Lock> {
        let mut args = None;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("lock")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(if form.protected {
                tr("修改或移除密码")
            } else {
                tr("设置密码")
            });
            ui.label(tr("保存后文件内容会加密。忘记密码就无法找回，请自己记好。"));
            if !form.protected {
                ui.weak(tr(
                    "加密后的文件能不能在原版 Xmind 里打开还没有验证，建议留一份没加密的副本。",
                ));
            }
            ui.add_space(theme::GRID);
            if form.protected {
                secret(ui, tr("当前密码"), &mut form.current);
            }
            secret(ui, tr("新密码"), &mut form.password);
            secret(ui, tr("再输一次"), &mut form.again);
            ui.horizontal(|ui| {
                let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("密码提示")));
                ui.add(egui::TextEdit::singleline(&mut form.hint).desired_width(220.0))
                    .labelled_by(label.id)
                    .on_hover_text(tr("提示不加密，任何人都能看到"));
            });
            warn(ui, &form.error);
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!form.password.is_empty(), egui::Button::new(tr("确定")))
                    .clicked()
                {
                    if form.password == form.again {
                        args = Some(json!({"password": form.password, "hint": form.hint}));
                    } else {
                        form.error = Some(tr("两次输入的密码不一样").into());
                    }
                }
                if form.protected && ui.button(tr("移除密码")).clicked() {
                    args = Some(json!({"remove": true}));
                }
                close = ui.button(tr("取消")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if close {
            return None;
        }
        let Some(mut args) = args else {
            return Some(form);
        };
        if form.protected {
            args["currentPassword"] = json!(form.current);
        }
        let removing = args["remove"] == true;
        if self.run("file.setPassword", args).is_none() {
            form.error = self.status.take();
            return Some(form);
        }
        self.status = Some(
            if removing {
                tr("密码已移除，保存后生效")
            } else {
                tr("密码已设置，保存后生效")
            }
            .into(),
        );
        None
    }

    fn print_window(&mut self, ctx: &egui::Context, mut form: Print) -> Option<Print> {
        // 直接打印、存成 PDF、交给系统的 PDF 程序。
        #[derive(Clone, Copy)]
        enum Out {
            Printer,
            Save,
            Reader,
        }
        let mut out = None;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("print")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr("打印"));
            ui.add_space(theme::GRID);
            let mut scope = if form.all { "all" } else { "current" }.to_string();
            pick(
                ui,
                tr("范围"),
                &mut scope,
                &[("current", tr("当前画布")), ("all", tr("全部画布"))],
            );
            form.all = scope == "all";
            ui.horizontal(|ui| {
                let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("纸张")));
                egui::ComboBox::from_id_salt("paper")
                    .selected_text(&form.size)
                    .show_ui(ui, |ui| {
                        for size in ["A3", "A4", "A5", "B5", "Letter", "Legal", "Tabloid"] {
                            ui.selectable_value(&mut form.size, size.to_string(), size);
                        }
                    })
                    .response
                    .labelled_by(label.id);
            });
            pick(
                ui,
                tr("方向"),
                &mut form.orientation,
                &[("landscape", tr("横向")), ("portrait", tr("纵向"))],
            );
            pick(
                ui,
                tr("页边距"),
                &mut form.margins,
                &[
                    ("none", tr("无")),
                    ("narrow", tr("窄")),
                    ("normal", tr("普通")),
                    ("wide", tr("宽")),
                ],
            );
            ui.checkbox(&mut form.background, tr("打印背景颜色"));
            ui.checkbox(&mut form.monochrome, tr("黑白打印"));
            if cfg!(not(target_os = "windows")) {
                ui.separator();
                ui.horizontal(|ui| {
                    let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("打印机")));
                    let shown = |name: &str| match name {
                        "System Default" => tr("系统默认打印机").to_string(),
                        other => other.to_string(),
                    };
                    egui::ComboBox::from_id_salt("printer")
                        .width(220.0)
                        .selected_text(shown(&form.printer))
                        .show_ui(ui, |ui| {
                            for name in &form.printers {
                                ui.selectable_value(&mut form.printer, name.clone(), shown(name));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                });
                ui.horizontal(|ui| {
                    let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("份数")));
                    ui.add(egui::DragValue::new(&mut form.copies).range(1..=999))
                        .labelled_by(label.id);
                });
                pick(
                    ui,
                    tr("双面"),
                    &mut form.duplex,
                    &[
                        ("none", tr("单面")),
                        ("longEdge", tr("长边翻页")),
                        ("shortEdge", tr("短边翻页")),
                    ],
                );
                if form.printers.len() == 1 {
                    ui.weak(tr("没有找到打印机，可以先存为 PDF"));
                }
            }
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                if cfg!(not(target_os = "windows"))
                    && ui
                        .add_enabled(form.printers.len() > 1, egui::Button::new(tr("打印")))
                        .clicked()
                {
                    out = Some(Out::Printer);
                }
                if ui
                    .button(tr("用 PDF 阅读器打开"))
                    .on_hover_text(tr("在系统的 PDF 程序里预览和打印"))
                    .clicked()
                {
                    out = Some(Out::Reader);
                }
                if ui.button(tr("存为 PDF…")).clicked() {
                    out = Some(Out::Save);
                }
                close = ui.button(tr("取消")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if close {
            return None;
        }
        let Some(out) = out else {
            return Some(form);
        };
        let settings = [
            (
                "print.printer",
                json!({"printer": form.printer, "copies": form.copies, "duplex": form.duplex}),
            ),
            (
                "print.pageSize",
                json!({"size": form.size, "orientation": form.orientation, "margins": form.margins}),
            ),
            ("print.background", json!({"enabled": form.background})),
            ("print.monochrome", json!({"enabled": form.monochrome})),
        ];
        for (id, args) in settings {
            if self.run(id, args).is_none() {
                return Some(form);
            }
        }
        let mut args = json!({
            "scope": if form.all { "all" } else { "current" },
            "sheet": self.sheet,
            "overwrite": true,
        });
        let mut file = None;
        match out {
            Out::Printer => args["spool"] = json!(true),
            Out::Save => {
                let Some(path) = self.dialogs.save(tr("导图.pdf"), "pdf") else {
                    return Some(form);
                };
                file = Some(path);
            }
            Out::Reader => {
                let dir = std::env::temp_dir().join(format!("ramo-print-{}", std::process::id()));
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    self.status = Some(message("无法打开：{e}", &[&e]));
                    return Some(form);
                }
                file = Some(dir.join("print.pdf"));
            }
        }
        if let Some(path) = &file {
            args["path"] = json!(path.display().to_string());
        }
        if self.run("print.map", args).is_none() {
            return Some(form);
        }
        self.status = match (out, file) {
            (Out::Reader, Some(path)) => match self.dialogs.launch(&path) {
                Ok(()) => None,
                Err(e) => Some(message("无法打开：{e}", &[&e])),
            },
            (_, Some(path)) => Some(message("已导出到 {}", &[&path.display()])),
            _ => Some(tr("已交给打印机").into()),
        };
        None
    }

    fn shot_window(&mut self, ctx: &egui::Context, mut form: Shot) -> Option<Shot> {
        let options = |app: &App, form: &Shot| {
            json!({
                "sheet": app.sheet, "frame": form.frame,
                "aspectRatio": form.aspect, "shadow": form.shadow,
            })
        };
        if form.image.is_none() {
            let args = options(self, &form);
            let image = self
                .run("tools.mapShot", args)
                .and_then(|r| crate::command_ui::data_url_image(&r))?;
            form.texture = Some(ctx.load_texture("map-shot", image.clone(), Default::default()));
            form.image = Some(image);
        }
        let mut save = false;
        let mut copy = false;
        let mut close = false;
        let mut changed = false;
        egui::Modal::new(egui::Id::unique("map-shot")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(tr("截图分享"));
            if let Some(texture) = &form.texture {
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::new(texture)
                            .max_size(vec2(520.0, 300.0))
                            .maintain_aspect_ratio(true),
                    );
                });
            }
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                ui.label(tr("画框"));
                if let Some(v) = theme::segmented(
                    ui,
                    Some(form.frame),
                    &[
                        ("none", tr("无")),
                        ("small", tr("小")),
                        ("medium", tr("中")),
                        ("large", tr("大")),
                    ],
                ) {
                    changed |= form.frame != v;
                    form.frame = v;
                }
                changed |= ui.checkbox(&mut form.shadow, tr("阴影")).changed();
            });
            ui.horizontal(|ui| {
                ui.label(tr("比例"));
                if let Some(v) = theme::segmented(
                    ui,
                    Some(form.aspect),
                    &[
                        ("auto", tr("自动")),
                        ("1:1", "1:1"),
                        ("4:3", "4:3"),
                        ("16:9", "16:9"),
                        ("3:4", "3:4"),
                        ("9:16", "9:16"),
                    ],
                ) {
                    changed |= form.aspect != v;
                    form.aspect = v;
                }
            });
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                copy = ui.button(tr("拷贝图片")).clicked();
                save = ui.button(tr("保存图片…")).clicked();
                close = ui.button(tr("关闭")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if close {
            return None;
        }
        if copy {
            self.copy_image = form.image.take();
            self.status = Some(tr("已拷贝为图片").into());
            return None;
        }
        if save && let Some(path) = self.dialogs.save(tr("导图.png"), "png") {
            let mut args = options(self, &form);
            args["path"] = json!(path.display().to_string());
            args["overwrite"] = json!(true);
            if self.run("tools.mapShot", args).is_some() {
                self.status = Some(message("已导出到 {}", &[&path.display()]));
                return None;
            }
        }
        if changed {
            form.image = None;
        }
        Some(form)
    }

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
                drag: None,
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
        let selected = self.selected.clone();
        egui::Window::new(tr("甘特图"))
            .open(&mut open)
            .default_size(vec2(760.0, 360.0))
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
                egui::ScrollArea::both().show(ui, |ui| {
                    let size = vec2(NAMES + right, ROW * (bars.len() as f32 + 1.0));
                    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
                    let painter = ui.painter_at(area.intersect(ui.clip_rect()));
                    let font = egui::FontId::proportional(theme::size::CAPTION);
                    let x = |v: f32| area.left() + NAMES + v - table;
                    let y = |row: usize| area.top() + ROW * (row as f32 + 1.0);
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
                                    edit = Some(json!({
                                        "topic": id, "start": from, "due": to,
                                        "duration": to - from,
                                    }));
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
                        if name.clicked() || body.clicked() {
                            chosen = Some(id.to_string());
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
                });
            });
        self.gantt = Some(gantt);
        if let Some(args) = edit {
            self.run("gantt.edit", args);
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
