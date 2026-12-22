//! 直接用麦克风录一段语音备注。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// 停下录音，把文件写完整。
pub type Stop = Box<dyn FnOnce() -> std::io::Result<()>>;

pub(crate) struct Recording {
    topic: String,
    path: PathBuf,
    since: Instant,
    /// 停下之后固定的时长。
    ended: Option<Duration>,
    /// 还在录就有；停下之后为空，文件已经写完整。
    stop: Option<Stop>,
}

impl Recording {
    fn length(&self) -> Duration {
        self.ended.unwrap_or_else(|| self.since.elapsed())
    }
}

enum Step {
    Insert,
    SaveAs,
    Discard,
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
                    ended: None,
                    stop: Some(stop),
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
        let seconds = recording.length().as_secs();
        let doc = self.session.doc();
        let topic = doc
            .find(&recording.topic)
            .filter(|k| doc.is_live(*k))
            .and_then(|k| doc.topic(k));
        // 切到别的标签页或删了主题时，录音照样留着，等用户决定。
        let title = topic.map(|t| t.title_str().to_owned());
        let replaces = topic.is_some_and(|t| {
            t.extra
                .get("extensions")
                .and_then(|e| e.as_array())
                .is_some_and(|e| e.iter().any(|e| e["provider"] == "org.xmind.ui.audionotes"))
        });
        let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
        let mut step = None;
        egui::Panel::top("recording").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::of(ui).danger, "●");
                match &title {
                    Some(title) => {
                        ui.label(message("正在给「{}」录音 {}", &[title, &clock]));
                        if replaces {
                            ui.weak(tr("停止后会换掉它原来的录音"));
                        }
                        if ui.button(tr("停止并插入")).clicked() {
                            step = Some(Step::Insert);
                        }
                    }
                    None => {
                        ui.label(message("录音 {}：要插入的主题不在这份导图里", &[&clock]));
                    }
                }
                if (title.is_none() || recording.stop.is_none())
                    && ui.button(tr("录音另存为…")).clicked()
                {
                    step = Some(Step::SaveAs);
                }
                if ui.button(tr("丢掉这段")).clicked() {
                    step = Some(Step::Discard);
                }
            });
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        if let Some(step) = step {
            self.finish_recording(step);
        }
    }

    /// 停下录音并处理。插入或保存没成时录音留着，那一条不消失，可以换个办法再试。
    fn finish_recording(&mut self, step: Step) {
        let Some(mut recording) = self.recording.take() else {
            return;
        };
        recording.ended.get_or_insert(recording.since.elapsed());
        let stopped = recording.stop.take().map_or(Ok(()), |stop| stop());
        if matches!(step, Step::Discard) {
            return;
        }
        if let Err(e) = stopped {
            let why = crate::i18n::explain(&e.to_string());
            self.status = Some(message("不能录音：{}", &[&why]));
            return;
        }
        if std::fs::metadata(&recording.path).map_or(true, |m| m.len() == 0) {
            self.status = Some(tr("没有录到声音，请检查麦克风权限").into());
            return;
        }
        let done = if matches!(step, Step::Insert) {
            let args = json!({
                "topic": recording.topic,
                "path": recording.path.display().to_string(),
                "title": tr("语音备注"),
                "durationMs": recording.length().as_millis() as u64,
            });
            self.run("insert.audioNote", args).is_some()
        } else {
            let target = self
                .dialogs
                .save(tr("语音备注"), mm_platform::recorder::EXTENSION);
            match target.map(|to| std::fs::copy(&recording.path, to)) {
                Some(Ok(_)) => true,
                Some(Err(e)) => {
                    self.status = Some(crate::i18n::explain(&e.to_string()));
                    false
                }
                None => false,
            }
        };
        if !done {
            self.recording = Some(recording);
        }
    }

    /// 录音还没处理时不能退出，免得悄悄丢掉。
    pub(crate) fn refuse_while_recording(&self) -> Result<(), mm_session::CommandError> {
        if self.recording.is_none() {
            return Ok(());
        }
        Err(mm_session::CommandError::BadArgs(
            tr("还有一段录音没处理，请先停止").into(),
        ))
    }
}
