//! 桌面端入口：开窗口，把每一帧交给 [`mm_desktop::App`]。

// Windows 上不要额外弹出控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use mm_agent::bridge::{Bridge, endpoint_file};
use mm_desktop::i18n::{message, tr};
use mm_desktop::{Action, App};
use std::cell::OnceCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// 用户可见的产品名。crate 名、命令行 `mm`、MCP 的 serverInfo 名和工具名不随之改名，
/// 以免影响已接入的 Agent。
const PRODUCT_NAME: &str = "千枝 · Ramo";

struct Shell {
    app: App,
    recovery: Option<mm_session::recovery::Recovery>,
    show_drafts: bool,
    draft_error: Option<String>,
    title: String,
    /// 系统「打开文件」事件（macOS 双击 `.xmind`、拖到程序坞图标）送来的路径。
    opened: Receiver<PathBuf>,
    /// macOS 顶部菜单栏。挂不上时为 `None`，窗口里照常画菜单栏。
    #[cfg(target_os = "macos")]
    menu: Option<mm_desktop::native_menu::NativeMenu>,
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _language = self.app.language_scope();
        let ctx = ui.ctx().clone();
        // 一个窗口同一时间只开一份文档：连着来了几份时打开最后一份。
        // 走和「文件 → 打开」相同的 OpenPath，有未保存的修改会先问。
        if let Some(path) = self.opened.try_iter().last() {
            self.app.perform(Action::OpenPath(path));
        }
        // 点窗口的关闭按钮：有未保存的修改就先拦下来问。
        if ctx.input(|i| i.viewport().close_requested())
            && !self.app.should_close_window()
            && !self.app.request_quit()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &self.menu {
            self.app.observe_full_screen(&ctx);
            for action in menu.take_actions() {
                self.app.perform(action);
            }
        }
        self.app.sync_quick_hotkey(&ctx);
        self.app.ui(ui);
        if self.app.should_quit() || self.app.should_close_window() {
            mm_session::finish_writing();
        }
        if let Some(drafts) = &mut self.recovery {
            if self.app.should_quit() || self.app.should_close_window() {
                self.app.clean_copies();
                if let Err(e) = drafts.finish() {
                    eprintln!("无法清理本次临时草稿 {e}");
                }
            } else {
                match drafts.tick(self.app.session(), std::time::Instant::now()) {
                    Ok(Some(delay)) => ctx.request_repaint_after(delay),
                    Ok(None) => {}
                    Err(e) => {
                        self.draft_error =
                            Some(message("自动恢复副本写入失败，请及时保存。{e}", &[&e]));
                        ctx.request_repaint_after(std::time::Duration::from_secs(10));
                    }
                }
            }
            if self.show_drafts && !drafts.available().is_empty() {
                let mut selected = None;
                egui::Window::new(tr("恢复未保存的导图"))
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .resizable(false)
                    .collapsible(false)
                    .show(&ctx, |ui| {
                        ui.label(tr("上次退出时有未保存的内容。恢复后会打开独立副本。"));
                        egui::ScrollArea::vertical()
                            .max_height(220.)
                            .show(ui, |ui| {
                                for id in drafts.available() {
                                    ui.horizontal(|ui| {
                                        if ui.button(tr("恢复草稿")).clicked() {
                                            selected = Some(id.clone());
                                        }
                                        ui.weak(id.trim_start_matches("cache-"));
                                    });
                                }
                            });
                        if ui.button(tr("下次启动再提醒")).clicked() {
                            self.show_drafts = false;
                        }
                    });
                if let Some(id) = selected {
                    if let Err(e) = self.app.restore_draft(drafts, &id) {
                        self.draft_error = Some(message("无法打开草稿。{e}", &[&e]));
                    }
                    ctx.request_repaint();
                }
            }
        }
        if let Some(msg) = &self.draft_error {
            let mut open = true;
            egui::Window::new(tr("草稿恢复提示"))
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(msg);
                });
            if !open {
                self.draft_error = None;
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.menu {
            menu.update(&self.app);
        }
        if self.app.should_quit() || self.app.should_close_window() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // 窗口标题：文档名 + 产品名（任务栏、窗口切换器里能认出是哪个软件）。
        let title = format!("{} — {}", self.app.window_title(), tr(PRODUCT_NAME));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// 启动窗口失败时，在原生对话框保留诊断信息。命令行工具和 MCP 服务不走这里。
fn window_failure(error: &eframe::Error) {
    let mut app = App::default();
    app.use_system_language();
    let _language = app.language_scope();
    let report = format!(
        "{}\n\n{error}",
        tr("千枝无法打开窗口。请确认已登录图形桌面，重试后仍有问题请提供以下错误信息。")
    );
    eprintln!("{report}");
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(PRODUCT_NAME)
        .set_description(report)
        .show();
}

fn main() -> ExitCode {
    // 安装包里的 `mm` 是指向本程序的链接：用这个名字启动就是命令行工具，不碰窗口。
    #[cfg(not(windows))]
    if mm_cli::called_as_mm() {
        return mm_cli::main();
    }
    match window() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            window_failure(&e);
            ExitCode::FAILURE
        }
    }
}

fn window() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(served) = mm_desktop::help::serve_agent_if_asked(&args) {
        if let Err(e) = served {
            eprintln!("MCP 服务中断：{e}");
        }
        return Ok(());
    }
    let mut app = App::default();
    app.use_system_language();
    if let Some(path) = endpoint_file().filter(|path| path.is_absolute()) {
        app.load_preferences(path.with_file_name("preferences.json"));
    }
    // 小窗不算「打开过新版本」，更新说明留给主窗口。
    if args.iter().any(|a| a == "--quick") {
        return mm_desktop::quick::run_alone(app, tr("快速记录"));
    }
    if let Some(path) = endpoint_file().filter(|path| path.is_absolute()) {
        let crash = path.with_file_name("crash.log");
        mm_desktop::help::log_crashes(crash.clone());
        app.greet(Some(crash));
    }
    // 命令行和 Windows 的文件关联（双击、「打开方式」）把文件路径放在参数里，在这里打开。
    // macOS 上双击文件、拖到程序坞图标或 `open -a` 发来的是「打开文件」事件而不是参数，
    // 由 mm-platform 接住（必须在窗口库启动前注册，冷启动那一次才收得到），
    // 经通道交给界面；其他系统上不注册，通道一直是空的。
    let (open_tx, opened) = channel::<PathBuf>();
    let waker: Rc<OnceCell<egui::Context>> = Rc::default();
    {
        let waker = Rc::clone(&waker);
        mm_platform::install_open_files_handler(move |paths| {
            for path in paths {
                let _ = open_tx.send(path);
            }
            if let Some(ctx) = waker.get() {
                ctx.request_repaint();
            }
        });
    }
    if let Some(path) = mm_desktop::file_from_args(std::env::args_os()) {
        app.perform(Action::OpenPath(path));
    } else {
        // 偏好已加载，新空白页的画布和中心主题采用启动语言。
        app.perform(Action::New);
        // 和原版一样：不带文件启动时先显示主页，可以直接选模板。
        app.perform(Action::OpenHome);
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1200.0, 800.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);
    // 多屏测试及固定工作区可在窗口首次显示前指定逻辑坐标。
    if let Ok(position) = std::env::var("RAMO_WINDOW_POSITION")
        && let Some((x, y)) = position.split_once(',')
        && let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>())
    {
        viewport = viewport.with_position([x as f32, y as f32]);
    }
    if let Some(icon) = mm_desktop::app_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        wgpu_options: mm_desktop::graphics_options(),
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        PRODUCT_NAME,
        options,
        Box::new(move |cc| {
            let mut app = app;
            let _language = app.language_scope();
            cc.egui_ctx
                .options_mut(|o| o.fallback_theme = egui::Theme::Light);
            let _ = waker.set(cc.egui_ctx.clone());
            // 给 AI Agent 开一个本机通道。开不起来不影响正常使用。
            let wake = cc.egui_ctx.clone();
            if let Ok(mut bridge) = Bridge::listen(move || wake.request_repaint())
                && let Some(path) = endpoint_file()
                && bridge.publish(&path).is_ok()
            {
                app.attach_agent(bridge);
            }
            #[cfg(target_os = "macos")]
            let menu = {
                let wake = cc.egui_ctx.clone();
                let menu = mm_desktop::native_menu::NativeMenu::install(&app, move || {
                    wake.request_repaint()
                })
                .ok();
                app.use_native_menu(menu.is_some());
                menu
            };
            App::sweep_old_copies();
            app.auto_check_updates();
            let (recovery, draft_error) = match endpoint_file()
                .filter(|p| p.is_absolute())
                .map(|p| mm_session::recovery::Recovery::open_window(p.with_file_name("Recovery")))
            {
                Some(Ok(r)) => (Some(r), None),
                _ => (
                    None,
                    Some(
                        tr("未能启用自动恢复，可能有另一个窗口正在使用恢复目录。请及时保存。")
                            .to_string(),
                    ),
                ),
            };
            Ok(Box::new(Shell {
                recovery,
                show_drafts: true,
                draft_error,
                app,
                title: String::new(),
                opened,
                #[cfg(target_os = "macos")]
                menu,
            }))
        }),
    )
}
