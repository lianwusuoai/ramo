//! 汇总源由用户明确勾选，只读当前已打开的项目。
use crate::{
    App,
    i18n::{message, tr},
};
use eframe::egui;
use serde_json::json;
use std::{collections::BTreeSet, path::PathBuf};

pub(crate) struct Overview {
    topic: String,
    epoch: u64,
    sources: BTreeSet<PathBuf>,
}
impl App {
    pub(crate) fn open_overview(&mut self) {
        if let Some(topic) = self.selected_id().or_else(|| self.root_id()) {
            self.overview = Some(Overview {
                topic,
                epoch: self.epoch,
                sources: BTreeSet::new(),
            });
        }
    }
    pub(crate) fn overview_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.overview.take().filter(|v| v.epoch == self.epoch) else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        egui::Window::new(tr("项目总览"))
            .open(&mut open)
            .default_width(370.)
            .show(ctx, |ui| {
                ui.label(tr("从打开的导图单向更新，保留手动改过的内容"));
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(275.)
                    .show(ui, |ui| {
                        let mut count = 0;
                        for (i, tab) in self.session.tabs().enumerate() {
                            if i == self.session.tab_index() {
                                continue;
                            }
                            let Some(path) = tab.overview_source() else {
                                continue;
                            };
                            count += 1;
                            ui.push_id(i, |ui| {
                                let mut checked = form.sources.contains(path);
                                let title = path.file_name().unwrap_or_default().to_string_lossy();
                                if ui
                                    .checkbox(&mut checked, title.as_ref())
                                    .on_hover_text(path.display().to_string())
                                    .changed()
                                {
                                    if checked {
                                        form.sources.insert(path.to_owned());
                                    } else {
                                        form.sources.remove(path);
                                    }
                                }
                            });
                        }
                        if count == 0 {
                            ui.label(tr("请打开其他已保存且未加密的导图"));
                        }
                    });
                ui.separator();
                apply = ui
                    .add_enabled(
                        !form.sources.is_empty(),
                        egui::Button::new(tr("生成或更新")),
                    )
                    .clicked();
            });
        let labels = [tr("进度"), tr("逾期任务数"), tr("下一步")];
        if apply
            && let Some(result) = self.run(
                "project.overview",
                json!({"topic":form.topic,"sources":form.sources,"labels":labels}),
            )
        {
            self.status = Some(message(
                "新增 {} · 更新 {} · 保留 {}",
                &[&result["added"], &result["updated"], &result["preserved"]],
            ));
            return;
        }
        if open {
            self.overview = Some(form);
        }
    }
}
