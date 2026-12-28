//! 「属性名和可选值」窗口：整张画布用到的属性，改名、删掉、规定只能填哪些值。
use crate::App;
use crate::file_tools::Tool;
use crate::i18n::{message, tr};
use eframe::egui;
use mm_layout::fields;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct FieldNames {
    epoch: u64,
    /// 正在看的属性，和给它改的新名字、可选值（一行一个）。
    chosen: Option<String>,
    rename: String,
    options: String,
    /// 新规定一个还没用过的属性。
    fresh: String,
    found: Option<((u64, usize), Value)>,
    note: Option<String>,
}

fn lines(value: &Value) -> String {
    let list = value.as_array().into_iter().flatten();
    list.map(fields::text).collect::<Vec<_>>().join("\n")
}

impl App {
    pub(crate) fn open_field_names(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::FieldNames(Box::new(FieldNames {
            epoch: self.epoch,
            ..Default::default()
        })));
    }

    pub(crate) fn field_names_window(
        &mut self,
        ctx: &egui::Context,
        mut form: Box<FieldNames>,
    ) -> Option<Box<FieldNames>> {
        if form.epoch != self.epoch {
            return None;
        }
        let at = (self.session.doc().revision(), self.sheet);
        if form.found.as_ref().is_none_or(|(old, _)| *old != at) {
            if form.found.as_ref().is_some_and(|(old, _)| old.1 != at.1) {
                form.chosen = None;
            }
            let args = json!({"sheet": self.sheet});
            let args = args.as_object().cloned().unwrap_or_default();
            let found = self.session.run("fields.names", &args).unwrap_or_default();
            form.found = Some((at, found));
        }
        let editable = self.editable();
        let mut open = true;
        let mut step: Option<(&'static str, Value)> = None;
        let FieldNames {
            chosen,
            rename,
            options,
            fresh,
            found,
            note,
            ..
        } = &mut *form;
        let rows = found.as_ref().and_then(|(_, v)| v["names"].as_array());
        let rows = rows.map_or(&[][..], Vec::as_slice);
        egui::Window::new(tr("属性名和可选值"))
            .id(egui::Id::unique("field-names"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(420.)
            .vscroll(true)
            .show(ctx, |ui| {
                if rows.is_empty() {
                    ui.weak(tr("这张画布还没有自定义属性"));
                }
                for row in rows {
                    let name = row["name"].as_str().unwrap_or_default();
                    let mut text = format!("{name}   {}", message("{} 个主题", &[&row["topics"]]));
                    if !row["options"].is_null() {
                        text = format!("{text} · {}", tr("有可选值"));
                    }
                    let on = chosen.as_deref() == Some(name);
                    let line = ui.add(egui::Button::selectable(on, text).truncate());
                    if line.clicked() {
                        *chosen = (!on).then(|| name.to_owned());
                        *rename = name.to_owned();
                        *options = lines(&row["options"]);
                        *note = None;
                    }
                }
                ui.add_enabled_ui(editable, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(fresh)
                                .desired_width(170.)
                                .hint_text(tr("新属性名")),
                        );
                        let ready = !fresh.trim().is_empty();
                        let add = ui.add_enabled(ready, egui::Button::new(tr("规定可选值")));
                        if add.clicked() {
                            *rename = fresh.trim().to_owned();
                            *chosen = Some(rename.clone());
                            options.clear();
                            fresh.clear();
                        }
                    });
                    let Some(name) = chosen.as_deref() else {
                        return;
                    };
                    let row = rows.iter().find(|r| r["name"].as_str() == Some(name));
                    ui.separator();
                    ui.strong(name);
                    if let Some(row) = row {
                        ui.horizontal(|ui| {
                            let label = ui.label(tr("新名字"));
                            ui.add(egui::TextEdit::singleline(rename).desired_width(140.))
                                .labelled_by(label.id);
                            let new = rename.trim();
                            let ready = !new.is_empty() && new != name;
                            if ui
                                .add_enabled(ready, egui::Button::new(tr("全部改名")))
                                .clicked()
                            {
                                step = Some((
                                    "fields.rename",
                                    json!({"sheet": self.sheet, "name": name, "to": new}),
                                ));
                            }
                            if ui.button(tr("全部删掉")).clicked() {
                                step = Some((
                                    "fields.rename",
                                    json!({"sheet": self.sheet, "name": name, "remove": true}),
                                ));
                            }
                        });
                        let outside = row["outside"].as_u64().unwrap_or(0);
                        if outside > 0 {
                            ui.weak(message("{} 处填的不在可选值里", &[&outside]));
                        }
                    }
                    let label = ui.label(tr("只能填这些值，一行一个。空着就随便填"));
                    ui.add(
                        egui::TextEdit::multiline(options)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                    ui.horizontal(|ui| {
                        if let Some(row) = row
                            && ui.button(tr("用现有的值")).clicked()
                        {
                            let values = row["values"].as_array().into_iter().flatten();
                            let values = values.filter_map(|v| v["value"].as_str());
                            let values: Vec<&str> = values.filter(|v| !v.is_empty()).collect();
                            *options = values.join("\n");
                        }
                        if ui.button(tr("保存可选值")).clicked() {
                            step = Some((
                                "fields.options",
                                json!({"sheet": self.sheet, "name": name, "values": &*options}),
                            ));
                        }
                    });
                });
                if let Some(note) = &*note {
                    ui.weak(note);
                }
            });
        if let Some((id, args)) = step {
            let to = args["to"].as_str().map(str::to_owned);
            let removed = args["remove"] == true;
            form.note = match self.run(id, args) {
                Some(out) if id == "fields.rename" => {
                    form.chosen = if removed { None } else { to };
                    Some(message("改了 {} 个主题", &[&out["topics"]]))
                }
                Some(_) => Some(tr("可选值已保存").into()),
                None => self.status.clone(),
            };
        }
        open.then_some(form)
    }
}
