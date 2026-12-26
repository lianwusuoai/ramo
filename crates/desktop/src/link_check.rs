//! 在后台读取本地图，问题列表只负责定位。重新指定目标复用导图链接窗口。
use crate::{
    App,
    i18n::{message, tr},
};
use eframe::egui;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
};

pub(super) struct Window {
    epoch: u64,
    revision: u64,
    folder: Option<PathBuf>,
    stop: Arc<AtomicBool>,
    rx: Receiver<Value>,
    report: Option<Value>,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl App {
    pub(super) fn start_check(&mut self, folder: Option<PathBuf>) {
        self.commit_edit();
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let path = self.session.path().map(PathBuf::from);
        let doc = self.session.doc().clone();
        let scope = folder.clone();
        let revision = doc.revision();
        if std::thread::Builder::new()
            .name("map-links".into())
            .spawn(move || {
                let report = mm_session::library::check_maps(
                    &doc,
                    path.as_deref(),
                    scope.as_deref(),
                    &|| cancel.load(Ordering::Relaxed),
                );
                let _ = tx.send(report);
            })
            .is_err()
        {
            self.status = Some(tr("无法启动检查").into());
            return;
        }
        self.link_check = Some(Window {
            epoch: self.epoch,
            revision,
            folder,
            stop,
            rx,
            report: None,
        });
    }
    pub(super) fn check_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.link_check.take() else {
            return;
        };
        if w.epoch != self.epoch {
            return;
        }
        if w.report.is_none() {
            match w.rx.try_recv() {
                Ok(report) => w.report = Some(report),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80))
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = Some(tr("无法启动检查").into());
                    return;
                }
            }
        }
        let mut open = true;
        let (mut folder, mut refresh, mut next) = (false, false, None);
        egui::Window::new(tr("检查跨图链接"))
            .id(egui::Id::unique("link_check"))
            .default_width(480.)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    folder = ui.button(tr("另查文件夹…")).clicked();
                    refresh = ui.button(tr("重新检查")).clicked();
                });
                if let Some(dir) = &w.folder {
                    ui.add(egui::Label::new(dir.display().to_string()).truncate());
                }
                ui.weak(tr("当前图包含未保存的修改，其他图检查已保存版本"));
                if self.session.doc().revision() != w.revision {
                    ui.label(tr("导图已修改，请重新检查"));
                    return;
                }
                let Some(report) = &w.report else {
                    ui.spinner();
                    return;
                };
                ui.strong(message(
                    "{} 份导图 · {} 个链接 · {} 处需核对",
                    &[&report["files"], &report["links"], &report["total"]],
                ));
                if report["incomplete"] == true {
                    ui.colored_label(ui.visuals().warn_fg_color, tr("未全部列出，请缩小检查范围"));
                }
                egui::ScrollArea::vertical()
                    .max_height(360.)
                    .show(ui, |ui| {
                        for (i, row) in report["issues"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                        {
                            ui.push_id(i, |ui| {
                                ui.separator();
                                let label = match row["reason"].as_str() {
                                    Some("missingFile") => "文件找不到",
                                    Some("missingTopic") => "目标主题已删除",
                                    _ => "未能检查",
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(tr(label));
                                    if let Some(id) = row["topic"].as_str() {
                                        ui.label(crate::listed_title(
                                            row["title"].as_str().unwrap_or_default(),
                                        ));
                                        let current = row["current"] == true;
                                        let locate = ui.button(tr("定位")).clicked();
                                        let fix = current
                                            && self.editable()
                                            && ui.button(tr("重新链接…")).clicked();
                                        if locate || fix {
                                            next = Some((
                                                id.to_owned(),
                                                current,
                                                fix,
                                                row["source"].as_str().map(PathBuf::from),
                                            ));
                                        }
                                    }
                                });
                                for key in ["sheet", "source", "targetTitle", "path"] {
                                    if let Some(s) = row[key].as_str() {
                                        ui.add(egui::Label::new(s).truncate()).on_hover_text(s);
                                    }
                                }
                            });
                        }
                    });
            });
        if !open {
            return;
        }
        if folder && let Some(dir) = self.dialogs.pick_folder() {
            self.start_check(Some(dir));
            return;
        }
        if refresh {
            self.start_check(w.folder.clone());
            return;
        }
        if let Some((id, current, fix, path)) = next {
            if current {
                self.unfold_to(&id);
                self.jump_to(&id);
                if fix && self.selected() == Some(&id) {
                    self.open_map_links(true);
                }
            } else if let Some(path) = path {
                self.go_to(path, Some(id));
            }
            return;
        }
        self.link_check = Some(w);
    }
}
