//! 文件打不开或内容有损坏时，在右下角问要不要试着找回。

use crate::App;
use crate::i18n::{message, tr};
use eframe::egui;
use mm_session::{Access, Generation};
use serde_json::json;
use std::path::PathBuf;

impl App {
    /// 刚试着打开过 `path`。坏了就记下来，下一帧提示。
    pub(crate) fn note_damage(&mut self, path: PathBuf, opened: bool) {
        let package = self.session.package();
        let broken = if opened {
            matches!(self.session.access(), Access::ReadOnly(_))
                && !package.is_encrypted()
                && package.generation() != Generation::LegacyXml
        } else {
            // 文件不在或没有权限读时，修复也帮不上忙。
            std::fs::File::open(&path).is_ok() && path.is_file()
        };
        self.damaged = broken.then_some(path);
    }

    pub(crate) fn damaged_notice(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.damaged.clone() else {
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut choice = None;
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(360.0);
            ui.label(message(
                "「{}」打不开，可能已损坏。可以试着找回里面的内容，原文件不会改动。",
                &[&name],
            ));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("修复打开（试用）")).clicked() {
                    choice = Some(true);
                }
                if ui.button(tr("先不管")).clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => self.guarded(crate::Pending::Repair(path)),
            Some(false) => self.damaged = None,
            None => {}
        }
    }

    pub(crate) fn repair_open(&mut self, path: PathBuf) {
        self.damaged = None;
        let args = json!({ "path": path.display().to_string(), "discardChanges": true });
        let Some(report) = self.run("file.repairOpen", args) else {
            return;
        };
        self.document_replaced();
        let topics = report["recoveredTopics"].as_u64().unwrap_or(0);
        self.status = Some(message("已找回 {} 个主题，原文件没有改动", &[&topics]));
        if report["losses"].as_array().is_some_and(|l| !l.is_empty()) {
            self.show_result("file.repairOpen", &json!({ "losses": report["losses"] }));
        }
    }
}
