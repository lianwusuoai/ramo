//! 快速记录小窗。程序开着时用菜单或全局快捷键叫出来；也可以单独运行
//! `Ramo --quick`，只开这个小窗，记完就退出（登录后自动启动走的就是它）。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::{Value, json};
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const SIZE: [f32; 2] = [420.0, 210.0];

/// 小窗里正在写的内容。关掉再打开还在。
#[derive(Default)]
pub(crate) struct Quick {
    pub open: bool,
    text: String,
    /// 记到正在编辑的导图里，而不是快速记录本。
    here: bool,
    error: Option<String>,
    focus: bool,
}

enum Did {
    Nothing,
    Save,
    Close,
}

/// 小窗的内容。`map` 是当前导图的名字，单独运行时没有。
fn draw(ui: &mut egui::Ui, quick: &mut Quick, map: Option<&str>, book: Option<&Path>) -> Did {
    let mut did = Did::Nothing;
    let command = egui::Modifiers::COMMAND;
    let save_key = ui.input_mut(|i| i.consume_key(command, egui::Key::Enter));
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        did = Did::Close;
    }
    egui::CentralPanel::default().show(ui, |ui| {
        egui::Panel::bottom("quick-actions")
            .show_separator_line(false)
            .show(ui, |ui| {
                if let Some(error) = &quick.error {
                    ui.colored_label(theme::of(ui).danger, error);
                }
                ui.horizontal(|ui| {
                    if let Some(map) = map {
                        ui.selectable_value(&mut quick.here, false, tr("记录本"))
                            .on_hover_text(
                                book.map(|b| b.display().to_string()).unwrap_or_default(),
                            );
                        ui.selectable_value(&mut quick.here, true, tr("当前导图"))
                            .on_hover_text(map);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !quick.text.trim().is_empty();
                        let button = egui::Button::new(tr("记下"));
                        if ui.add_enabled(ready, button).clicked() || (ready && save_key) {
                            did = Did::Save;
                        }
                        let keys = egui::KeyboardShortcut::new(command, egui::Key::Enter);
                        ui.weak(ui.ctx().format_shortcut(&keys));
                    });
                });
            });
        let edit = ui.add_sized(
            ui.available_size(),
            egui::TextEdit::multiline(&mut quick.text).hint_text(tr("一行一条，记下就走")),
        );
        if std::mem::take(&mut quick.focus) {
            edit.request_focus();
        }
    });
    did
}

fn viewport() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(tr("快速记录"))
        .with_inner_size(SIZE)
        .with_min_inner_size([300.0, 160.0])
        .with_always_on_top()
}

impl App {
    pub(crate) fn show_quick(&mut self, open: bool, draft: &str) {
        self.quick.open = open;
        self.quick.focus = open;
        if !draft.is_empty() {
            self.quick.text = draft.to_owned();
        }
    }

    pub(crate) fn quick_window(&mut self, ctx: &egui::Context) {
        if self
            .quick_pressed
            .as_ref()
            .is_some_and(|p| p.swap(false, Ordering::Relaxed))
        {
            self.show_quick(true, "");
            ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of("quick"),
                egui::ViewportCommand::Focus,
            );
        }
        if !self.quick.open {
            return;
        }
        let map = self.window_title();
        let book = self.session.quick_note_file();
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let quick = &mut self.quick;
        quick.here &= editable;
        let did = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("quick"),
            viewport(),
            |ui, class| {
                let did = draw(ui, quick, editable.then_some(map.as_str()), book.as_deref());
                let closing = class != egui::ViewportClass::EmbeddedWindow
                    && ui.input(|i| i.viewport().close_requested());
                if closing { Did::Close } else { did }
            },
        );
        match did {
            Did::Nothing => {}
            Did::Close => {
                self.run("app.openQuickEntry", json!({"enabled": false}));
            }
            Did::Save => {
                let (command, args) = if self.quick.here {
                    (
                        "tools.quickEntry",
                        json!({"text": self.quick.text, "sheet": self.sheet}),
                    )
                } else {
                    ("home.quickNote", json!({"text": self.quick.text}))
                };
                match self.run(command, args) {
                    Some(_) => {
                        self.quick.text.clear();
                        self.quick.error = None;
                        self.run("app.openQuickEntry", json!({"enabled": false}));
                        self.status = Some(tr("已记下").into());
                    }
                    None => self.quick.error = self.status.take(),
                }
            }
        }
    }

    /// 按偏好登记或取消全局快捷键。
    pub fn sync_quick_hotkey(&mut self, ctx: &egui::Context) {
        let wanted = self.session.preference_value("quickHotkey") == Some(&json!(true));
        if wanted == self.quick_hotkey.is_some() || (wanted && self.quick_hotkey_failed) {
            self.quick_hotkey_failed &= wanted;
            return;
        }
        if !wanted {
            self.quick_hotkey = None;
            return;
        }
        let pressed = Arc::new(AtomicBool::new(false));
        let (flag, ctx) = (Arc::clone(&pressed), ctx.clone());
        match mm_platform::hotkey::Hotkey::register(move || {
            flag.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }) {
            Ok(key) => {
                self.quick_hotkey = Some(key);
                self.quick_pressed = Some(pressed);
            }
            Err(e) => {
                // 不反复重试；关掉再打开开关时会再试一次。
                self.quick_hotkey_failed = true;
                self.status = Some(crate::i18n::explain(&e.to_string()));
            }
        }
    }
}

/// 单独运行的小窗。
struct Alone {
    app: App,
    quick: Quick,
}

impl eframe::App for Alone {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _language = self.app.language_scope();
        let book = self.app.session.quick_note_file();
        let mut close = false;
        match draw(ui, &mut self.quick, None, book.as_deref()) {
            Did::Nothing => {}
            Did::Close => close = true,
            Did::Save => {
                let args = json!({"text": self.quick.text});
                match self.app.run("home.quickNote", args) {
                    Some(_) => close = true,
                    None => self.quick.error = self.app.status.take(),
                }
            }
        }
        if close {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// 命令行带 `--quick` 时只开小窗。
pub fn run_alone(app: App, name: &str) -> eframe::Result {
    let language = app.language_scope();
    let mut viewport = viewport();
    if let Some(icon) = crate::app_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    drop(language);
    let options = eframe::NativeOptions {
        wgpu_options: crate::graphics_options(),
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        name,
        options,
        Box::new(move |cc| {
            cc.egui_ctx
                .options_mut(|o| o.fallback_theme = egui::Theme::Light);
            crate::theme::install(&cc.egui_ctx);
            let quick = Quick {
                focus: true,
                ..Quick::default()
            };
            Ok(Box::new(Alone { app, quick }))
        }),
    )
}

/// 登录系统后自动打开快速记录小窗，或取消。
pub(crate) fn start_at_login(on: bool) -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    #[cfg(target_os = "windows")]
    {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut command = std::process::Command::new("reg");
        if on {
            let value = format!("\"{}\" --quick", program.display());
            command.args(["add", key, "/v", "RamoQuick", "/t", "REG_SZ", "/d"]);
            command.arg(value).arg("/f");
        } else {
            command.args(["delete", key, "/v", "RamoQuick", "/f"]);
        }
        // 不要闪出黑色的命令行窗口（CREATE_NO_WINDOW）。
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let done = command.output()?;
        // 本来就没有时删除会报错，不算失败。
        if on && !done.status.success() {
            return Err(std::io::Error::other(tr("没能写入开机启动项")));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| std::io::Error::other(tr("没能写入开机启动项")))?;
        let (path, content) = login_item(&home, &program);
        if on {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(path, content)
        } else {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }
}

/// 开机启动项放在哪、写什么。
#[cfg(not(target_os = "windows"))]
fn login_item(home: &Path, program: &Path) -> (PathBuf, String) {
    let program = program.display().to_string();
    if cfg!(target_os = "macos") {
        let program = program.replace('&', "&amp;").replace('<', "&lt;");
        (
            home.join("Library/LaunchAgents/io.github.wang5333.ramo.quick.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\n\
                 <key>Label</key><string>io.github.wang5333.ramo.quick</string>\n\
                 <key>ProgramArguments</key><array><string>{program}</string>\
                 <string>--quick</string></array>\n\
                 <key>RunAtLoad</key><true/>\n\
                 </dict></plist>\n"
            ),
        )
    } else {
        // Exec 里的引号、反斜杠、美元号和反引号要转义，百分号要写两遍。
        let mut quoted = String::new();
        for c in program.chars() {
            match c {
                '"' | '\\' | '$' | '`' => quoted.extend(['\\', c]),
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        (
            home.join(".config/autostart/ramo-quick.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName=Ramo Quick Note\n\
                 Exec=\"{quoted}\" --quick\nX-GNOME-Autostart-enabled=true\n"
            ),
        )
    }
}

/// 偏好设置里的三个开关。
pub(crate) fn preferences(app: &mut App, ui: &mut egui::Ui) {
    crate::style_prefs::preferences(app, ui);
    let on = |app: &App, key: &str| app.session.preference_value(key) == Some(&Value::Bool(true));
    let mut spelling = app.session.checks_spelling();
    if ui
        .checkbox(&mut spelling, tr("编辑时检查拼写（用系统词典）"))
        .changed()
    {
        app.run("pref.spellCheck", json!({"enabled": spelling}));
    }
    let mut login = on(app, "quickEntryAtLogin");
    if ui
        .checkbox(&mut login, tr("登录系统后打开快速记录小窗"))
        .changed()
    {
        app.run("pref.quickEntryAtLogin", json!({"enabled": login}));
    }
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        let mut hotkey = on(app, "quickHotkey");
        let keys = if cfg!(target_os = "macos") {
            "⌃⌥N"
        } else {
            "Ctrl+Alt+Space"
        };
        if ui
            .checkbox(&mut hotkey, message("随时按 {} 打开快速记录", &[&keys]))
            .changed()
        {
            app.run("pref.quickHotkey", json!({"enabled": hotkey}));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::login_item;
    use std::path::Path;

    #[test]
    fn login_item_quotes_odd_program_paths() {
        let (path, content) =
            login_item(Path::new("/home/a"), Path::new("/opt/我的 $软件/100%/Ramo"));
        assert_eq!(
            path,
            Path::new("/home/a/.config/autostart/ramo-quick.desktop")
        );
        assert!(content.contains("Exec=\"/opt/我的 \\$软件/100%%/Ramo\" --quick\n"));
    }
}
