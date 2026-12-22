//! 检查更新、抓网页预览（都要联网，放在后台线程），以及把千枝设为 .xmind 的默认打开程序。

use crate::App;
use crate::i18n::{self, message, tr};
use eframe::egui;
use serde_json::json;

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

    /// 在后台问一次，不挡住界面。
    pub(crate) fn check_updates(&mut self) {
        if self.updates.is_some() {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // 窗口可能已经关了，发不出去就算了。
            let _ = send.send(mm_session::commands::latest_release().map_err(|e| e.to_string()));
        });
        self.updates = Some(receive);
        self.status = Some(tr("正在检查更新…").into());
    }

    pub(crate) fn receive_updates(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(receiver) = &self.updates else {
            return;
        };
        let answer = match receiver.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(tr("检查更新中断了").to_string()),
            Ok(answer) => answer,
        };
        self.updates = None;
        self.status = Some(match answer {
            Ok(found) if found["newer"] == true => {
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
