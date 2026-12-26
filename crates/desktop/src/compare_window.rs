//! 和另一份导图对比，勾选要采用的改动。

use crate::i18n::{self, message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;

pub(crate) struct CompareForm {
    path: PathBuf,
    epoch: u64,
    /// 文档改了就重比。
    report: Option<(u64, Result<Value, String>)>,
    picked: HashSet<String>,
    error: Option<String>,
}

impl App {
    pub(crate) fn open_compare(&mut self) {
        self.commit_edit();
        if let Some(path) = self.dialogs.open() {
            self.compare = Some(CompareForm {
                path,
                epoch: self.epoch,
                report: None,
                picked: HashSet::new(),
                error: None,
            });
        }
    }

    pub(crate) fn compare_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.compare.take() else {
            return;
        };
        if form.epoch != self.epoch {
            return;
        }
        let path = form.path.display().to_string();
        let revision = self.session.doc().revision();
        if form.report.as_ref().is_none_or(|(at, _)| *at != revision) {
            form.picked.clear();
            let args = json!({"path": path});
            let args = args.as_object().cloned().unwrap_or_default();
            let report = self.session.run("tools.compareMaps", &args);
            form.report = Some((revision, report.map_err(|e| i18n::explain(&e.to_string()))));
        }
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let (mut take, mut go) = (false, None);
        let mut open = true;
        egui::Window::new(tr("对比两份导图"))
            .id(egui::Id::unique("compare"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                let name = form.path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(message("和 {} 比", &[&name])).on_hover_text(&path);
                let report = match &form.report {
                    Some((_, Ok(report))) => report,
                    Some((_, Err(why))) => {
                        ui.colored_label(ui.visuals().error_fg_color, why);
                        return;
                    }
                    None => return,
                };
                if let Some(error) = &form.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.weak(tr("对比主题、顺序和附件，不含自由位置、外框和概要范围"));
                let missing = report["unreadable"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                if !missing.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, tr("附件无法核对，已暂停采用"));
                    egui::ScrollArea::vertical()
                        .id_salt("missing_files")
                        .max_height(90.)
                        .show(ui, |ui| {
                            for entry in missing {
                                let side = if entry["side"] == "here" {
                                    tr("本导图")
                                } else {
                                    name.as_ref()
                                };
                                ui.label(format!(
                                    "{side} · {}",
                                    entry["path"].as_str().unwrap_or_default()
                                ));
                            }
                        });
                }
                let editable = editable && missing.is_empty();
                let rows = report["changes"].as_array().map(Vec::as_slice);
                let rows = rows.unwrap_or_default();
                if rows.is_empty() {
                    if missing.is_empty() {
                        ui.strong(tr("内容一样"));
                    }
                    return;
                }
                let ids: Vec<&str> = rows.iter().filter_map(|r| r["id"].as_str()).collect();
                form.picked.retain(|id| ids.contains(&id.as_str()));
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (kind, title) in [
                            ("onlyThere", tr("对方多出来的")),
                            ("changed", tr("改过的")),
                            ("onlyHere", tr("只有这边有的（采用就是删掉）")),
                        ] {
                            let mut some = false;
                            for row in rows.iter().filter(|r| r["kind"] == kind) {
                                if !std::mem::replace(&mut some, true) {
                                    ui.add_space(theme::GRID);
                                    theme::section_title(ui, title);
                                }
                                let id = row["id"].as_str().unwrap_or_default();
                                let mut on = form.picked.contains(id);
                                ui.horizontal_wrapped(|ui| {
                                    let text = describe(row);
                                    let tick = ui
                                        .add_enabled(editable, egui::Checkbox::new(&mut on, &text));
                                    if tick.changed() {
                                        if on {
                                            form.picked.insert(id.to_owned());
                                        } else {
                                            form.picked.remove(id);
                                        }
                                    }
                                    if let Some(topic) = row["topic"].as_str()
                                        && crate::organize_window::named_button(
                                            ui,
                                            tr("看"),
                                            tr("看"),
                                            &text,
                                        )
                                    {
                                        go = Some(topic.to_owned());
                                    }
                                });
                            }
                        }
                    });
                if report["total"].as_u64().unwrap_or(0) > rows.len() as u64 {
                    ui.weak(message(
                        "一共 {} 处，先列了 {} 处",
                        &[&report["total"], &rows.len()],
                    ));
                }
                theme::hairline(ui);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(editable, |ui| {
                        if ui.button(tr("全选")).clicked() {
                            form.picked = ids.iter().map(|id| (*id).to_owned()).collect();
                        }
                        let ready = !form.picked.is_empty();
                        let label = message("采用选中的 {} 处", &[&form.picked.len()]);
                        take = ui.add_enabled(ready, egui::Button::new(label)).clicked();
                    });
                });
                ui.weak(tr("只改这份导图，对方的文件不动；不满意可以撤销"));
            });
        if take && let Some((_, Ok(report))) = &form.report {
            // 按列出来的顺序，上级在前。
            let ids: Vec<&Value> = report["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| &r["id"])
                .filter(|id| id.as_str().is_some_and(|id| form.picked.contains(id)))
                .collect();
            let args = json!({"path": path, "ids": ids,"preview":report["preview"]});
            let args = args.as_object().cloned().unwrap_or_default();
            form.error = match self.session.run("tools.takeChanges", &args) {
                Ok(_) => {
                    form.picked.clear();
                    None
                }
                Err(error) => {
                    form.report = None;
                    form.picked.clear();
                    Some(i18n::explain(&error.to_string()))
                }
            };
        }
        if let Some(id) = go {
            self.unfold_to(&id);
            self.jump_to(&id);
        }
        if open {
            self.compare = Some(form);
        }
    }
}

fn describe(row: &Value) -> String {
    let text = |name: &str| crate::listed_title(row[name].as_str().unwrap_or_default());
    let mut notes = Vec::new();
    let title = match row["kind"].as_str() {
        Some("onlyThere") => text("there"),
        Some("onlyHere") => text("here"),
        _ => {
            for change in row["changes"].as_array().into_iter().flatten() {
                match change.as_str() {
                    Some("order") => notes.push(tr("同级顺序").to_owned()),
                    Some("place") => notes.push(match row["movedTo"].as_str() {
                        Some(to) => message("挪到「{}」下面", &[&crate::listed_title(to)]),
                        None => tr("位置").to_owned(),
                    }),
                    Some("content") => notes.push(tr("笔记、标记或样式").to_owned()),
                    _ => {}
                }
            }
            if row["here"] == row["there"] {
                text("here")
            } else {
                format!("{} → {}", text("here"), text("there"))
            }
        }
    };
    if let Some(n) = row["topics"].as_u64().filter(|n| *n > 1) {
        notes.push(message("共 {} 个主题", &[&n]));
    }
    if notes.is_empty() {
        title
    } else {
        format!("{title} · {}", notes.join(" · "))
    }
}
