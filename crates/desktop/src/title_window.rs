//! 选区在打开时固定，预览与采用沿用同一组参数。只有界面主动复制时才写系统剪贴板。
use crate::{
    App,
    i18n::{self, message, tr},
};
use eframe::egui;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Form {
    epoch: u64,
    sheet: usize,
    revision: u64,
    topics: Vec<String>,
    prefix: String,
    suffix: String,
    first: bool,
    report: Option<Result<Value, String>>,
}

impl Form {
    fn args(&self) -> Value {
        json!({"topic":self.topics,"prefix":self.prefix,"suffix":self.suffix})
    }
}

impl App {
    pub(super) fn copy_topic_path(&mut self) {
        if let Some(id) = self.selected_id()
            && let Some(report) = self.run("topic.path", json!({"topic":id}))
            && let Some(text) = report["text"].as_str()
        {
            self.copy_text = Some(text.to_owned());
            self.status = Some(tr("已复制主题路径").into());
        }
    }
    pub(super) fn open_title_form(&mut self) {
        if !self.editable() {
            return;
        }
        self.commit_edit();
        let topics = if self.multiple.is_empty() {
            self.selected_id().into_iter().collect()
        } else {
            self.multiple_ids()
        };
        if topics.is_empty() {
            return;
        }
        self.title_form = Some(Form {
            epoch: self.epoch,
            sheet: self.sheet,
            revision: self.session.doc().revision(),
            topics,
            first: true,
            ..Default::default()
        });
    }

    pub(super) fn title_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.title_form.take() else {
            return;
        };
        if form.epoch != self.epoch
            || form.sheet != self.sheet
            || form.revision != self.session.doc().revision()
            || !self.editable()
        {
            self.status = Some(tr("标题或选区已变化，请重新预览").into());
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("title_affixes")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.heading(tr("批量添加标题前后缀"));
            ui.weak(message("已选 {} 个主题", &[&form.topics.len()]));
            ui.add_space(6.);
            let mut changed = false;
            ui.columns(2, |cols| {
                for (i, (label, value)) in [("前缀", &mut form.prefix), ("后缀", &mut form.suffix)]
                    .into_iter()
                    .enumerate()
                {
                    let label = cols[i].label(tr(label));
                    let field = cols[i]
                        .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
                        .labelled_by(label.id);
                    if form.first && i == 0 {
                        field.request_focus();
                    }
                    changed |= field.changed();
                }
            });
            form.first = false;
            if changed {
                form.report = if form.prefix.is_empty() && form.suffix.is_empty() {
                    None
                } else {
                    let args = form.args().as_object().cloned().unwrap_or_default();
                    Some(
                        self.session
                            .run("topic.previewAffixes", &args)
                            .map_err(|e| i18n::explain(&e.to_string())),
                    )
                };
            }
            ui.separator();
            match &form.report {
                None => {
                    ui.weak(tr("请填写前缀或后缀"));
                }
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                Some(Ok(report)) => {
                    ui.strong(message("预览 {} 处修改，可一次撤销", &[&report["total"]]));
                    let rows = report["changes"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    egui::ScrollArea::vertical().max_height(255.).show_rows(
                        ui,
                        ui.spacing().interact_size.y,
                        rows.len(),
                        |ui, range| {
                            for row in &rows[range] {
                                let before = row["before"].as_str().unwrap_or_default();
                                let after = row["after"].as_str().unwrap_or_default();
                                let text = format!("{before} → {after}");
                                let sheet = row["sheet"].as_str().unwrap_or_default();
                                let topic = row["topic"].as_str().unwrap_or_default();
                                ui.horizontal(|ui| {
                                    if row["synced"] == true {
                                        ui.weak(tr("同步主题"));
                                    }
                                    ui.add(egui::Label::new(&text).truncate())
                                        .on_hover_text(format!("{sheet} · {topic}\n{text}"));
                                });
                            }
                        },
                    );
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                cancel = ui.button(tr("取消")).clicked();
                apply = ui
                    .add_enabled(
                        matches!(form.report, Some(Ok(_))),
                        egui::Button::new(tr("应用修改")),
                    )
                    .clicked();
            });
        });
        if cancel || response.should_close() {
            return;
        }
        if apply && let Some(Ok(report)) = &form.report {
            let mut args = form.args();
            args["preview"] = report["preview"].clone();
            self.run("topic.applyAffixes", args);
            return;
        }
        self.title_form = Some(form);
    }
}
