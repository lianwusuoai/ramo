//! 直接用麦克风录一段语音备注。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

/// 停下录音，把文件写完整。
pub type Stop = Box<dyn FnOnce() -> std::io::Result<()>>;

pub(crate) struct Recording {
    topic: String,
    path: PathBuf,
    since: Instant,
    stop: Stop,
}

impl App {
    pub(crate) fn start_recording(&mut self) {
        if self.recording.is_some() {
            return;
        }
        let Some(topic) = self.selected_id() else {
            self.status = Some(tr("请先选中一个主题").into());
            return;
        };
        self.commit_edit();
        let name = format!("{}.{}", tr("语音备注"), mm_platform::recorder::EXTENSION);
        let started = self
            .temp_files
            .put(&name, &[])
            .and_then(|path| Ok((self.dialogs.record(&path)?, path)));
        match started {
            Ok((stop, path)) => {
                self.status = None;
                self.recording = Some(Recording {
                    topic,
                    path,
                    since: Instant::now(),
                    stop,
                });
            }
            Err(e) => {
                let why = crate::i18n::explain(&e.to_string());
                self.status = Some(message("不能录音：{}", &[&why]));
            }
        }
    }

    /// 录音时窗口上方的一条：时长、停止、丢掉。
    pub(crate) fn recording_bar(&mut self, ui: &mut egui::Ui) {
        let Some(recording) = &self.recording else {
            return;
        };
        let seconds = recording.since.elapsed().as_secs();
        let doc = self.session.doc();
        let topic = doc.find(&recording.topic).and_then(|k| doc.topic(k));
        let title = topic.map(|t| t.title_str().to_owned());
        let replaces = topic.is_some_and(|t| {
            t.extra
                .get("extensions")
                .and_then(|e| e.as_array())
                .is_some_and(|e| e.iter().any(|e| e["provider"] == "org.xmind.ui.audionotes"))
        });
        let mut keep = None;
        egui::Panel::top("recording").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::of(ui).danger, "●");
                ui.label(message(
                    "正在给「{}」录音 {}",
                    &[
                        &title.as_deref().unwrap_or_default(),
                        &format!("{}:{:02}", seconds / 60, seconds % 60),
                    ],
                ));
                if replaces {
                    ui.weak(tr("停止后会换掉它原来的录音"));
                }
                if ui.button(tr("停止并插入")).clicked() {
                    keep = Some(true);
                }
                if ui.button(tr("丢掉这段")).clicked() {
                    keep = Some(false);
                }
            });
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        // 主题没了（删掉、换了文件）就停下，不留着麦克风。
        if title.is_none() {
            keep = Some(false);
        }
        if let Some(keep) = keep {
            self.finish_recording(keep);
        }
    }

    pub(crate) fn finish_recording(&mut self, keep: bool) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        let length = recording.since.elapsed().as_millis() as u64;
        let stopped = (recording.stop)();
        if !keep {
            return;
        }
        if let Err(e) = stopped {
            let why = crate::i18n::explain(&e.to_string());
            self.status = Some(message("不能录音：{}", &[&why]));
            return;
        }
        let empty = std::fs::metadata(&recording.path).map_or(true, |m| m.len() == 0);
        if empty {
            self.status = Some(tr("没有录到声音，请检查麦克风权限").into());
            return;
        }
        self.run(
            "insert.audioNote",
            json!({
                "topic": recording.topic,
                "path": recording.path.display().to_string(),
                "title": tr("语音备注"),
                "durationMs": length,
            }),
        );
    }
}
