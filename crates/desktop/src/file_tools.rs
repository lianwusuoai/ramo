//! 几个独立的小窗口：输入密码、设置密码、打印、截图分享。
//! 窗口只收集选项，实际工作都交给引擎命令。

use crate::App;
use crate::i18n::{message, tr};
use crate::theme;
use eframe::egui::{self, vec2};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 同一时间只开一个的小窗口。
pub(crate) enum Tool {
    Unlock(Unlock),
    Lock(Lock),
    Print(Print),
    Shot(Shot),
    Rules(crate::rules_window::RulesForm),
    Table(crate::table_window::TableForm),
    Shortcuts(crate::shortcut_window::ShortcutForm),
    /// 自定义工具栏和右键菜单，存着搜索的字。
    Menus(String),
    LabelBook(Box<crate::label_window::Tags>),
    Properties(Box<crate::properties_window::Properties>),
    FieldNames(Box<crate::field_names_window::FieldNames>),
    Crop(Box<crate::crop_window::Crop>),
    Grid(Box<crate::grid_window::GridEdit>),
    /// 花费和工时汇总。
    Totals,
    Style(crate::style_window::StyleForm),
    OwnStyles(crate::style_prefs::Ask),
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
    /// 本机留着几个没加密的历史版本，以及要不要一起删掉。
    versions: usize,
    clear: bool,
    error: Option<String>,
}

struct Preview {
    command: &'static str,
    args: Value,
    page: usize,
    total: usize,
    texture: egui::TextureHandle,
}

impl App {
    fn print_preview(
        &mut self,
        ctx: &egui::Context,
        command: &'static str,
        mut args: Value,
        page: usize,
    ) -> Option<Box<Preview>> {
        args["previewPage"] = json!(page);
        let value = self.run(command, args.clone())?;
        let bytes = crate::command_ui::base64_decode(value["jpeg"].as_str()?)?;
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
            .ok()?
            .into_rgba8();
        let raw = egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        let texture = ctx.load_texture(
            "print-preview",
            shot_preview(&raw, ctx.input(|i| i.max_texture_side)),
            Default::default(),
        );
        Some(Box::new(Preview {
            command,
            args,
            page,
            total: value["pagesPerCopy"].as_u64()? as usize,
            texture,
        }))
    }
    fn preview_window(&mut self, ctx: &egui::Context, mut form: Print) -> Option<Print> {
        let preview = form.preview.take()?;
        let mut next = preview.page;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("print_preview")).show(ctx, |ui| {
            let available = ctx.content_rect().size();
            ui.set_width((available.x - 48.).clamp(190., 820.));
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr("打印预览"));
                if ui
                    .add_enabled(next > 1, egui::Button::new(tr("上一页")))
                    .clicked()
                {
                    next = next.saturating_sub(1);
                }
                ui.label(format!("{} / {}", preview.page, preview.total));
                if ui
                    .add_enabled(next < preview.total, egui::Button::new(tr("下一页")))
                    .clicked()
                {
                    next += 1;
                }
                close = ui.button(tr("返回设置")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Image::new(&preview.texture)
                        .fit_to_exact_size(vec2(
                            ui.available_width(),
                            (available.y - 144.).max(64.),
                        ))
                        .maintain_aspect_ratio(true),
                );
            });
        });
        if !close {
            form.preview = if next == preview.page {
                Some(preview)
            } else {
                self.print_preview(ctx, preview.command, preview.args, next)
            };
        }
        Some(form)
    }
}

pub(crate) struct Print {
    preview: Option<Box<Preview>>,
    printers: Vec<String>,
    printer: String,
    copies: u32,
    duplex: String,
    size: String,
    orientation: String,
    margins: String,
    /// current、all、branch 或 gantt。
    scope: &'static str,
    scale: String,
    percent: u32,
    columns: u32,
    rows: u32,
    watermark: bool,
    watermark_text: String,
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

// 只缩小上传给显卡的预览，拷贝与导出仍然使用原图。
fn shot_preview(image: &egui::ColorImage, limit: usize) -> egui::ColorImage {
    let [w, h] = image.resolution();
    let long = w.max(h);
    if long <= limit || w == 0 || h == 0 {
        return image.clone();
    }
    let width = (w * limit / long).max(1);
    let height = (h * limit / long).max(1);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let sy = (y * h + h / 2) / height;
        for x in 0..width {
            let sx = (x * w + w / 2) / width;
            pixels.push(image.pixels()[sy * w + sx]);
        }
    }
    egui::ColorImage::new([width, height], pixels)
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
            versions: self.session.plain_versions(),
            ..Lock::default()
        }));
    }

    /// `scope` 是一开始选中的范围。
    pub(crate) fn open_print(&mut self, scope: &'static str) {
        self.commit_edit();
        let Some(printer) = self.run("print.printer", json!({})) else {
            return;
        };
        let Some(page) = self.run("print.pageSize", json!({})) else {
            return;
        };
        // 缩放、分页和水印存在同一份打印设置里，读出来接着上次的用。
        let saved = self
            .session
            .preference_value("printConfig")
            .cloned()
            .unwrap_or_default();
        let count = |key: &str, fallback: u64| saved[key].as_u64().unwrap_or(fallback) as u32;
        // print.background、print.monochrome 不带参数会切换开关，读取时直接用保存的值。
        let background = saved["background"].as_bool().unwrap_or(true);
        let monochrome = saved["monochrome"].as_bool().unwrap_or(false);
        let split = saved["splitEnabled"] == true;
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
            preview: None,
            printer: chosen,
            printers,
            copies: printer["copies"].as_u64().unwrap_or(1).min(999) as u32,
            duplex: field(&printer, "duplex", "none"),
            size: field(&page, "size", "A4"),
            orientation: field(&page, "orientation", "landscape"),
            margins: field(&page, "margins", "normal"),
            scope,
            scale: field(&saved, "scaleMode", "fit"),
            percent: count("scalePercent", 100).clamp(10, 400),
            columns: if split {
                count("splitColumns", 1).clamp(1, 20)
            } else {
                1
            },
            rows: if split {
                count("splitRows", 1).clamp(1, 20)
            } else {
                1
            },
            watermark: saved["watermark"]["enabled"] == true,
            watermark_text: field(&saved["watermark"], "text", ""),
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
            Tool::Properties(form) => self.properties_window(ctx, form).map(Tool::Properties),
            Tool::Menus(query) => self.my_menus_window(ctx, query).map(Tool::Menus),
            Tool::FieldNames(form) => self.field_names_window(ctx, form).map(Tool::FieldNames),
            Tool::Grid(form) => self.grid_window(ctx, form).map(Tool::Grid),
            Tool::Crop(form) => self.crop_window(ctx, form).map(Tool::Crop),
            Tool::LabelBook(form) => self.labels_window(ctx, form).map(Tool::LabelBook),
            Tool::Rules(form) => self.rules_window(ctx, form).map(Tool::Rules),
            Tool::Table(form) => self.table_window(ctx, form).map(Tool::Table),
            Tool::Shortcuts(form) => self.shortcut_window(ctx, form).map(Tool::Shortcuts),
            Tool::Totals => self.totals_window(ctx).then_some(Tool::Totals),
            Tool::Style(form) => self.style_window(ctx, form).map(Tool::Style),
            Tool::OwnStyles(ask) => self.own_style_window(ctx, ask).map(Tool::OwnStyles),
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
            if form.versions > 0 {
                ui.add_space(theme::GRID);
                ui.checkbox(
                    &mut form.clear,
                    message(
                        "同时删除本机的 {} 个历史版本，它们没有加密",
                        &[&form.versions],
                    ),
                );
            }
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
        if form.clear
            && !removing
            && self
                .run("file.localHistory", json!({"action": "clear"}))
                .is_none()
        {
            return None;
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
        if form.preview.is_some() {
            return self.preview_window(ctx, form);
        }
        // 直接打印、存成 PDF、交给系统的 PDF 程序。
        #[derive(Clone, Copy)]
        enum Out {
            Preview,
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
            ui.horizontal(|ui| {
                ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("范围")));
                let mut scopes = vec![("current", tr("当前画布")), ("all", tr("全部画布"))];
                if self.selected.is_some() {
                    scopes.push(("branch", tr("选中的分支")));
                }
                if self.zone_selected.is_some() {
                    scopes.push(("zone", tr("选中的专区")));
                }
                scopes.push(("gantt", tr("甘特图")));
                if let Some(scope) = theme::segmented(ui, Some(form.scope), &scopes) {
                    form.scope = scope;
                }
            });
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
            pick(
                ui,
                tr("缩放"),
                &mut form.scale,
                &[
                    ("fit", tr("适合纸张")),
                    ("actual", tr("实际大小")),
                    ("custom", tr("自定义")),
                ],
            );
            if form.scale == "custom" {
                ui.horizontal(|ui| {
                    let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("比例")));
                    ui.add(
                        egui::DragValue::new(&mut form.percent)
                            .range(10..=400)
                            .suffix("%"),
                    )
                    .labelled_by(label.id);
                });
            }
            ui.horizontal(|ui| {
                let label = ui.add_sized(vec2(96.0, 20.0), egui::Label::new(tr("拆成多页")));
                ui.add(egui::DragValue::new(&mut form.columns).range(1..=20))
                    .labelled_by(label.id);
                ui.label("×");
                ui.add(egui::DragValue::new(&mut form.rows).range(1..=20))
                    .labelled_by(label.id);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut form.watermark, tr("加水印"));
                if form.watermark {
                    ui.add(
                        egui::TextEdit::singleline(&mut form.watermark_text)
                            .hint_text(tr("水印文字"))
                            .desired_width(200.0),
                    );
                }
            });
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
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("打印预览")).clicked() {
                    out = Some(Out::Preview);
                }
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
            (
                "print.scale",
                json!({"mode": form.scale, "percent": form.percent}),
            ),
            (
                "print.split",
                json!({"columns": form.columns, "rows": form.rows}),
            ),
            (
                "print.watermark",
                json!({"enabled": form.watermark, "text": form.watermark_text}),
            ),
        ];
        for (id, args) in settings {
            if self.run(id, args).is_none() {
                return Some(form);
            }
        }
        let mut args = json!({"overwrite": true});
        let command = match form.scope {
            "branch" => {
                args["topic"] = json!(self.selected);
                "print.branch"
            }
            scope => {
                args["sheet"] = json!(self.sheet);
                if scope == "gantt" {
                    "print.gantt"
                } else if scope == "zone" {
                    args["zone"] = json!(self.zone_selected);
                    "print.zone"
                } else {
                    args["scope"] = json!(scope);
                    "print.map"
                }
            }
        };
        let mut file = None;
        match out {
            Out::Preview => {
                form.preview = self.print_preview(ctx, command, args, 1);
                return Some(form);
            }
            Out::Printer => args["spool"] = json!(true),
            Out::Save => {
                let Some(path) = self.dialogs.save(tr("导图.pdf"), "pdf") else {
                    return Some(form);
                };
                file = Some(path);
            }
            Out::Reader => {
                // 先占好一份空的，导出时盖上去。
                match self.temp_files.put("print.pdf", &[]) {
                    Ok(path) => file = Some(path),
                    Err(e) => {
                        self.status = Some(message("无法打开：{e}", &[&e]));
                        return Some(form);
                    }
                }
            }
        }
        if let Some(path) = &file {
            args["path"] = json!(path.display().to_string());
        }
        if self.run(command, args).is_none() {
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
            let preview = shot_preview(&image, ctx.input(|i| i.max_texture_side));
            form.texture = Some(ctx.load_texture("map-shot", preview, Default::default()));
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
}

#[test]
fn large_map_preview_preserves_copy_size() {
    for (size, expected) in [([70, 42], [10, 6]), ([1, 40], [1, 10]), ([7, 7], [7, 7])] {
        let img = egui::ColorImage::filled(size, egui::Color32::BLUE);
        let preview = shot_preview(&img, 10);
        assert_eq!(preview.resolution(), expected);
        assert_eq!(preview.pixels().len(), expected[0] * expected[1]);
        assert_eq!(img.resolution(), size);
    }
}
