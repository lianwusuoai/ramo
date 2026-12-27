//! 本地版本列表始终绑定打开时的标签，恢复只生成新副本。
use crate::App;
use crate::i18n::{message, tr};
use eframe::egui;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn age(seconds: u64) -> String {
    match seconds {
        0..60 => tr("刚刚").into(),
        60..3600 => message("{} 分钟前", &[&(seconds / 60)]),
        3600..86400 => message("{} 小时前", &[&(seconds / 3600)]),
        _ => message("{} 天前", &[&(seconds / 86400)]),
    }
}

impl App {
    pub(crate) fn versions_window(&mut self, ctx: &egui::Context) {
        let Some((epoch, path, list)) = &self.local_versions else {
            return;
        };
        if *epoch != self.epoch || path.as_deref() != self.session.path() {
            self.local_versions = None;
            return;
        }
        let mut open = true;
        let mut action = None;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        egui::Window::new(tr("本机保存历史"))
            .open(&mut open)
            .default_width(480.)
            .show(ctx, |ui| {
                ui.label(tr(
                    "覆盖保存前自动保留上一个版本，最多 10 份。仅限不超过 32 MiB 的普通文件。",
                ));
                ui.weak(tr(
                    "比较范围包括主题增删、标题、父主题和属性。恢复会新建未保存的副本。",
                ));
                ui.separator();
                if list["count"] == 0 {
                    ui.label(tr("尚无历史版本"));
                }
                egui::ScrollArea::vertical()
                    .max_height(460.)
                    .show(ui, |ui| {
                        for (i, v) in list["versions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                        {
                            ui.push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(format!(
                                        "#{}  {}",
                                        i + 1,
                                        age(now.saturating_sub(
                                            v["time"].as_u64().unwrap_or_default()
                                        ))
                                    ));
                                    ui.weak(format!(
                                        "{} KiB",
                                        v["bytes"].as_u64().unwrap_or_default().div_ceil(1024)
                                    ));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button(tr("恢复为副本")).clicked() {
                                                action = Some(("copy", v["id"].clone()));
                                            }
                                            if ui.button(tr("比较")).clicked() {
                                                action = Some(("compare", v["id"].clone()));
                                            }
                                        },
                                    );
                                });
                                if let Some((id, revision, d)) = &self.version_diff
                                    && id == &v["id"]
                                {
                                    if *revision != self.session.doc().revision() {
                                        ui.label(tr("当前内容已变动，请重新比较"));
                                    } else {
                                        ui.label(message(
                                            "从此版本到当前  ·  新增 {}   移除 {}   修改 {}",
                                            &[&d["added"], &d["removed"], &d["changed"]],
                                        ));
                                        let resources = d["resourceChanges"].as_u64().map_or_else(
                                            || tr("超过比较上限").to_owned(),
                                            |n| n.to_string(),
                                        );
                                        ui.label(message(
                                            "画布变化 {}   子主题排序 {} 组   资源变化 {resources}",
                                            &[
                                                &d["changedSheets"],
                                                &d["reorderedGroups"],
                                                &resources,
                                            ],
                                        ));
                                        for line in d["details"].as_array().into_iter().flatten() {
                                            let before =
                                                line["before"].as_str().unwrap_or_default();
                                            let after = line["after"].as_str().unwrap_or_default();
                                            let kind = line["kind"].as_str().unwrap_or_default();
                                            let title = match kind {
                                                "改名" => format!("{before} → {after}"),
                                                "移除" => before.to_owned(),
                                                _ => after.to_owned(),
                                            };
                                            ui.label(format!("{}   {title}", tr(kind)));
                                        }
                                        if d["details"][99].is_object() {
                                            ui.weak(tr("最多列出前 100 项"));
                                        }
                                    }
                                }
                                ui.separator();
                            });
                        }
                    });
            });
        if let Some((kind, id)) = action
            && let Some(result) = self.run("file.localHistory", json!({"action":kind,"version":id}))
        {
            if kind == "copy" {
                open = false;
                self.status = Some(tr("旧版本已恢复为副本，原件保持不变").into());
            } else {
                self.version_diff = Some((id, self.session.doc().revision(), result));
            }
        }
        if !open {
            self.local_versions = None;
            self.version_diff = None;
        }
    }
}
