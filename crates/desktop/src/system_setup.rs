//! 检查更新、抓网页预览（都要联网，放在后台线程），以及把千枝设为 .xmind 的默认打开程序。

use crate::App;
use crate::i18n::{self, message, tr};
use eframe::egui;
use serde_json::{Value, json};
use std::sync::mpsc::Receiver;

/// 一次正在后台进行的更新检查。
pub(crate) struct UpdateCheck {
    /// 自动检查：没有新版本就不出声。
    quiet: bool,
    answer: Receiver<Result<Value, String>>,
}

fn ask_latest() -> Receiver<Result<Value, String>> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // 窗口可能已经关了，发不出去就算了。
        let _ = send.send(mm_session::commands::latest_release().map_err(|e| e.to_string()));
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

    /// 用户点了「检查更新」：在后台问一次，不挡住界面，查到什么都告诉用户。
    pub(crate) fn check_updates(&mut self) {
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
                && let (Some(latest), Some(url)) = (found["latest"].as_str(), found["url"].as_str())
                && self.session.skipped_update() != Some(latest)
            {
                self.new_version = Some((latest.to_owned(), url.to_owned()));
            }
            return;
        }
        self.status = Some(match answer {
            Ok(found) if found["newer"] == true => {
                self.new_version = None;
                self.open_url = found["url"].as_str().map(str::to_owned);
                message(
                    "有新版本 {}，已打开下载页面",
                    &[&found["latest"].as_str().unwrap_or_default()],
                )
            }
            Ok(_) => tr("已经是最新版本").into(),
            Err(e) => message("检查更新失败：{e}", &[&i18n::explain(&e)]),
        });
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
        let Some((latest, url)) = self.new_version.clone() else {
            return;
        };
        let mut close = false;
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.label(message("千枝有新版本 {}", &[&latest]));
            ui.horizontal(|ui| {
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
