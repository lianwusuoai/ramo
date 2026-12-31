//! 检查更新、在线升级、抓网页预览（都要联网，放在后台线程），以及把千枝设为 .xmind 的默认打开程序。

use crate::i18n::{self, message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

const RELEASES_PAGE: &str = "https://github.com/wang5333/ramo/releases";

/// 一次正在后台进行的更新检查。
pub(crate) struct UpdateCheck {
    /// 自动检查：没有新版本就不出声。
    quiet: bool,
    answer: Receiver<Result<Value, String>>,
}

/// 一次正在后台进行的在线升级下载与安装。
pub(crate) struct UpdateInstall {
    latest: String,
    answer: Receiver<Result<Value, String>>,
}

/// 软件更新对话框的展示状态。
#[derive(Clone, Debug)]
pub(crate) enum UpdateDialog {
    Checking,
    UpToDate {
        current: String,
    },
    Available {
        info: Value,
        warning: Option<String>,
    },
    Installing {
        latest: String,
    },
    Downloaded {
        hint: String,
        path: PathBuf,
    },
    Error {
        message: String,
        url: String,
    },
}

fn ask_latest() -> Receiver<Result<Value, String>> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // 窗口可能已经关了，发不出去就算了。
        let _ = send.send(mm_session::commands::latest_release().map_err(|e| e.to_string()));
    });
    receive
}

fn start_install_worker(info: Value) -> Receiver<Result<Value, String>> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(
            mm_session::commands::install_update_from_plan(&info, false).map_err(|e| e.to_string()),
        );
    });
    receive
}

impl App {
    pub(crate) fn make_default_app(&mut self) {
        let Some(result) = self.run("app.setDefaultApp", json!({})) else {
            return;
        };
        match result["guide"].as_str() {
            // 说明比较长，放进窗口里慢慢看。
            Some(guide) => {
                self.result_view = Some((
                    tr("默认用千枝打开 .xmind").to_string(),
                    vec![(0, tr(guide).to_string())],
                ));
            }
            None => self.status = Some(tr("以后双击 .xmind 文件会用千枝打开").into()),
        }
    }

    /// 用户点了「检查更新」：打开更新弹窗并在后台查询最新版本。
    pub(crate) fn check_updates(&mut self) {
        if self.update_install.is_some() {
            if let Some(install) = &self.update_install {
                self.update_dialog = Some(UpdateDialog::Installing {
                    latest: install.latest.clone(),
                });
            }
            return;
        }
        self.update_dialog = Some(UpdateDialog::Checking);
        match &mut self.updates {
            // 自动检查正好在路上，用它的结果就行。
            Some(check) => check.quiet = false,
            None => {
                self.updates = Some(UpdateCheck {
                    quiet: false,
                    answer: ask_latest(),
                });
            }
        }
        self.status = Some(tr("正在检查更新…").into());
    }

    /// 启动时自动检查，每天最多一次。只有桌面程序的入口调用，测试和命令行不会因此联网。
    pub fn auto_check_updates(&mut self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        if self.session.claim_update_check(now.as_secs()) {
            self.watch_updates(ask_latest());
        }
    }

    /// 等一次自动检查的结果。有新版本才出声，没联上网、已是最新都不打扰。
    pub fn watch_updates(&mut self, answer: Receiver<Result<Value, String>>) {
        self.updates = Some(UpdateCheck {
            quiet: true,
            answer,
        });
    }

    /// 测试辅助：模拟用户手动触发检查更新并等待注入的返回结果。
    pub fn watch_manual_updates(&mut self, answer: Receiver<Result<Value, String>>) {
        self.update_dialog = Some(UpdateDialog::Checking);
        self.updates = Some(UpdateCheck {
            quiet: false,
            answer,
        });
    }

    /// 测试辅助：注入后台在线升级任务的返回通道。
    pub fn watch_update_install(
        &mut self,
        latest: impl Into<String>,
        answer: Receiver<Result<Value, String>>,
    ) {
        let latest = latest.into();
        self.update_dialog = Some(UpdateDialog::Installing {
            latest: latest.clone(),
        });
        self.update_install = Some(UpdateInstall { latest, answer });
    }

    fn begin_online_upgrade(&mut self, info: Value) {
        self.auto_save_now();
        if self.session.tabs().any(mm_session::Session::is_dirty) {
            let warn = tr("有未保存的导图，请先保存后再在线升级").to_string();
            self.status = Some(warn.clone());
            self.update_dialog = Some(UpdateDialog::Available {
                info,
                warning: Some(warn),
            });
            return;
        }
        let latest = info["latest"].as_str().unwrap_or_default().to_owned();
        self.new_version = None;
        self.update_dialog = Some(UpdateDialog::Installing {
            latest: latest.clone(),
        });
        self.status = Some(message("正在下载并校验千枝 {}，请稍候…", &[&latest]));
        self.update_install = Some(UpdateInstall {
            latest,
            answer: start_install_worker(info),
        });
    }

    pub(crate) fn receive_updates(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(check) = &self.updates else {
            return;
        };
        let quiet = check.quiet;
        let answer = match check.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(tr("检查更新中断了").to_string()),
            Ok(answer) => answer,
        };
        self.updates = None;
        if quiet {
            if let Ok(found) = answer
                && found["newer"] == true
                && let Some(latest) = found["latest"].as_str()
                && found["url"].as_str().is_some()
                && self.session.skipped_update() != Some(latest)
            {
                self.new_version = Some(found);
            }
            return;
        }
        match answer {
            Ok(found) if found["newer"] == true => {
                self.new_version = None;
                let latest = found["latest"].as_str().unwrap_or_default().to_owned();
                self.status = Some(message("千枝有新版本 {}", &[&latest]));
                self.update_dialog = Some(UpdateDialog::Available {
                    info: found,
                    warning: None,
                });
            }
            Ok(found) => {
                let current = found["current"]
                    .as_str()
                    .unwrap_or(mm_session::display_version())
                    .to_owned();
                self.status = Some(tr("已经是最新版本").into());
                self.update_dialog = Some(UpdateDialog::UpToDate { current });
            }
            Err(e) => {
                let msg = message("检查更新失败：{e}", &[&i18n::explain(&e)]);
                self.status = Some(msg.clone());
                self.update_dialog = Some(UpdateDialog::Error {
                    message: msg,
                    url: RELEASES_PAGE.to_owned(),
                });
            }
        }
    }

    pub(crate) fn receive_update_install(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(install) = &self.update_install else {
            return;
        };
        let answer = match install.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(tr("在线升级中断了").to_string()),
            Ok(answer) => answer,
        };
        self.update_install = None;
        match answer {
            Ok(result) if result["restartRequired"] == true => {
                self.update_dialog = None;
                self.status = Some(tr("更新包已校验就绪，正在重启升级…").into());
                self.quit = true;
            }
            Ok(result) if result["upToDate"] == true => {
                let current = result["version"]
                    .as_str()
                    .unwrap_or(mm_session::display_version())
                    .to_owned();
                self.status = Some(tr("已经是最新版本").into());
                self.update_dialog = Some(UpdateDialog::UpToDate { current });
            }
            Ok(result) => {
                let path = result["downloadedPath"]
                    .as_str()
                    .map(PathBuf::from)
                    .unwrap_or_default();
                let hint = result["hint"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{}{}", tr("已下载并校验安装包："), path.display()));
                self.status = Some(hint.clone());
                self.update_dialog = Some(UpdateDialog::Downloaded { hint, path });
            }
            Err(e) => {
                let msg = message("在线升级失败：{e}", &[&i18n::explain(&e)]);
                self.status = Some(msg.clone());
                self.update_dialog = Some(UpdateDialog::Error {
                    message: msg,
                    url: RELEASES_PAGE.to_owned(),
                });
            }
        }
    }

    pub(crate) fn update_dialog(&mut self, ctx: &egui::Context) {
        let Some(state) = self.update_dialog.clone() else {
            return;
        };
        let mut close = false;
        let mut recheck = false;
        let mut start_upgrade: Option<Value> = None;
        let mut open_url: Option<String> = None;
        let mut skip_version: Option<String> = None;
        let mut reveal_path: Option<PathBuf> = None;

        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let response = egui::Modal::new(egui::Id::unique("software_update")).show(ctx, |ui| {
            ui.set_min_width(340.0);
            ui.set_max_width(480.0);
            ui.heading(tr("软件更新"));
            ui.add_space(6.0);
            match &state {
                UpdateDialog::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("正在检查更新…"));
                    });
                    ui.add_space(8.0);
                    if ui.button(tr("关闭")).clicked() {
                        close = true;
                    }
                }
                UpdateDialog::UpToDate { current } => {
                    ui.label(message("当前已是最新版本 {}", &[current]));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("重新检查")).clicked() {
                            recheck = true;
                        }
                        if ui.button(tr("关闭")).clicked() {
                            close = true;
                        }
                    });
                }
                UpdateDialog::Available { info, warning } => {
                    let latest = info["latest"].as_str().unwrap_or_default();
                    let current = info["current"]
                        .as_str()
                        .unwrap_or(mm_session::display_version());
                    let url = info["url"].as_str().unwrap_or(RELEASES_PAGE);
                    let notes = info["notes"].as_str().unwrap_or_default();
                    let has_download = info.get("download").is_some_and(Value::is_object);

                    ui.label(
                        egui::RichText::new(message(
                            "发现新版本 {}（当前 {}）",
                            &[&latest, &current],
                        ))
                        .strong(),
                    );
                    if !notes.is_empty() {
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(notes).wrap());
                            });
                    }
                    if let Some(warn) = warning {
                        ui.add_space(6.0);
                        ui.colored_label(t.accent, warn);
                    }
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if has_download
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(tr("立即在线升级")).color(t.on_accent),
                                    )
                                    .fill(t.accent),
                                )
                                .clicked()
                        {
                            start_upgrade = Some(info.clone());
                        }
                        if ui.button(tr("前往发布页")).clicked() {
                            open_url = Some(url.to_owned());
                        }
                        if ui.button(tr("跳过这一版")).clicked() {
                            skip_version = Some(latest.to_owned());
                            close = true;
                        }
                        if ui.button(tr("关闭")).clicked() {
                            close = true;
                        }
                    });
                }
                UpdateDialog::Installing { latest } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(message("正在下载并校验千枝 {}，请稍候…", &[latest]));
                    });
                }
                UpdateDialog::Downloaded { hint, path } => {
                    ui.add(egui::Label::new(hint).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if !path.as_os_str().is_empty() && ui.button(tr("显示文件")).clicked() {
                            reveal_path = Some(path.clone());
                        }
                        if ui.button(tr("关闭")).clicked() {
                            close = true;
                        }
                    });
                }
                UpdateDialog::Error { message: err, url } => {
                    ui.add(egui::Label::new(err).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("重新检查")).clicked() {
                            recheck = true;
                        }
                        if ui.button(tr("前往发布页")).clicked() {
                            open_url = Some(url.clone());
                        }
                        if ui.button(tr("关闭")).clicked() {
                            close = true;
                        }
                    });
                }
            }
        });

        let installing = matches!(state, UpdateDialog::Installing { .. });
        if let Some(url) = open_url {
            self.open_url = Some(url);
        }
        if let Some(version) = skip_version {
            self.run("pref.updateReminder", json!({"skip": version}));
        }
        if let Some(path) = reveal_path {
            let _ = self.dialogs.reveal(&path);
        }
        if let Some(info) = start_upgrade {
            self.begin_online_upgrade(info);
        } else if recheck {
            self.check_updates();
        } else if close || (response.should_close() && !installing) {
            self.update_dialog = None;
        }
    }

    /// 右下角的提示，从上往下叠放。不抢焦点，不挡住正在做的事。
    pub(crate) fn notices(&mut self, ctx: &egui::Context) {
        egui::Area::new(egui::Id::unique("notices"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -44.0])
            .show(ctx, |ui| {
                self.damaged_notice(ui);
                self.changed_file_notice(ui);
                self.auto_save_offer(ui);
                self.new_version_notice(ui);
                self.updated_notice(ui);
            });
    }

    fn new_version_notice(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.new_version.clone() else {
            return;
        };
        let latest = info["latest"].as_str().unwrap_or_default().to_owned();
        let url = info["url"].as_str().unwrap_or(RELEASES_PAGE).to_owned();
        let has_download = info.get("download").is_some_and(Value::is_object);
        let mut close = false;
        let mut upgrade = false;
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.label(message("千枝有新版本 {}", &[&latest]));
            ui.horizontal(|ui| {
                if has_download && ui.button(tr("立即在线升级")).clicked() {
                    upgrade = true;
                    close = true;
                }
                if ui.button(tr("查看并下载")).clicked() {
                    self.open_url = Some(url);
                    close = true;
                }
                if ui.button(tr("跳过这一版")).clicked() {
                    self.run("pref.updateReminder", json!({"skip": latest}));
                    close = true;
                }
                close |= ui.button(tr("以后再说")).clicked();
            });
        });
        if close {
            self.new_version = None;
        }
        if upgrade {
            self.begin_online_upgrade(info);
        }
    }

    pub(crate) fn fetch_preview(&mut self) {
        if self.page_fetch.is_some() {
            return;
        }
        let Some((topic, url)) = self.selected_topic().and_then(|t| {
            let href = t.extra.get("href")?.as_str()?;
            Some((t.id.clone(), href.to_owned()))
        }) else {
            return;
        };
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(mm_session::commands::fetch_page(&url).map_err(|e| e.to_string()));
        });
        self.page_fetch = Some((topic, receive));
        self.status = Some(tr("正在获取网页预览…").into());
    }

    pub(crate) fn receive_preview(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some((topic, receiver)) = &self.page_fetch else {
            return;
        };
        let answer = match receiver.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(tr("获取中断了").to_string()),
            Ok(answer) => answer,
        };
        let topic = topic.clone();
        self.page_fetch = None;
        let page = match answer {
            Ok(page) => page,
            Err(e) => {
                self.status = Some(message("没有取到网页预览：{e}", &[&i18n::explain(&e)]));
                return;
            }
        };
        // 等网络的时候，用户可能已经换了文件、删了主题或改了链接。
        let doc = self.session.doc();
        let same = doc
            .find(&topic)
            .filter(|key| doc.is_live(*key))
            .and_then(|key| doc.topic(key)?.extra.get("href")?.as_str())
            == Some(page.url.as_str());
        if !same {
            self.status = Some(tr("主题或链接已经变了，没有写入网页预览").into());
            return;
        }
        self.commit_edit();
        self.session.offer_page(page);
        if let Some(result) = self.run("link.refresh", json!({"topic": topic, "fetch": true})) {
            let pictured = result["linkPreview"]["imageUrl"]
                .as_str()
                .is_some_and(|u| u.starts_with("xap:"));
            self.status = Some(
                tr(if pictured {
                    "已加上网页预览图"
                } else {
                    "已取到网页标题，这个网页没有可用的预览图"
                })
                .into(),
            );
        }
    }
}
