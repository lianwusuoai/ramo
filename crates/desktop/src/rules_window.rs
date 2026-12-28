//! 按条件变样式的规则窗口、花费工时汇总窗口，和同步主题的跳转。

use crate::condition_form::{ConditionForm, told};
use crate::file_tools::Tool;
use crate::i18n::{self, message, tr};
use crate::{App, panel, theme};
use eframe::egui;
use serde_json::{Value, json};

pub(crate) struct RulesForm {
    condition: ConditionForm,
    fill: Option<String>,
    border: Option<String>,
    bold: bool,
    italic: bool,
    strike: bool,
    shape: Option<String>,
    pattern: Option<String>,
    marker: String,
    /// 只管选中的主题和它的下级。
    within: bool,
    error: Option<String>,
}

impl Default for RulesForm {
    fn default() -> Self {
        Self {
            condition: ConditionForm::default(),
            fill: Some("#FFE08A".into()),
            border: None,
            bold: false,
            italic: false,
            strike: false,
            shape: None,
            pattern: None,
            marker: String::new(),
            within: false,
            error: None,
        }
    }
}

impl RulesForm {
    /// `rules.add` 的参数。
    fn args(&self) -> Value {
        let mut args = json!({});
        if let Some(condition) = self.condition.whole() {
            args["if"] = condition;
        }
        for (name, value) in [
            ("fill", self.fill.as_deref()),
            ("borderColor", self.border.as_deref()),
            ("shape", self.shape.as_deref()),
            ("borderPattern", self.pattern.as_deref()),
            ("marker", Some(self.marker.as_str())),
        ] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                args[name] = json!(value);
            }
        }
        for (name, on) in [
            ("bold", self.bold),
            ("italic", self.italic),
            ("strike", self.strike),
        ] {
            if on {
                args[name] = json!(true);
            }
        }
        args
    }

    fn look(&mut self, ui: &mut egui::Ui) {
        let parse = |c: &Option<String>| c.as_deref().and_then(|c| egui::Color32::from_hex(c).ok());
        if let Some(picked) = panel::color_row(ui, tr("填充颜色"), parse(&self.fill), false) {
            self.fill = picked;
        }
        if let Some(picked) = panel::color_row(ui, tr("边框颜色"), parse(&self.border), false) {
            self.border = picked;
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.bold, tr("加粗"));
            ui.checkbox(&mut self.italic, tr("斜体"));
            ui.checkbox(&mut self.strike, tr("删除线"));
        });
        let shape = self.shape.as_deref();
        if let Some(picked) = panel::choice(ui, tr("形状"), shape, panel::SHAPES, "不变") {
            self.shape = picked;
        }
        let plain = &panel::LINE_PATTERNS[..6];
        let pattern = self.pattern.as_deref();
        if let Some(picked) = panel::choice(ui, tr("边框线型"), pattern, plain, "不变") {
            self.pattern = picked;
        }
        ui.label(tr("带上标记"));
        egui::ScrollArea::horizontal()
            .id_salt("rule-look-marker")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (_, items) in mm_session::commands::marker_groups() {
                        for item in items {
                            let on = self.marker == *item;
                            if panel::marker_button(ui, item, on).clicked() {
                                self.marker = if on { String::new() } else { item.to_string() };
                            }
                        }
                    }
                });
            });
    }
}

fn hex(value: &Value) -> Option<egui::Color32> {
    egui::Color32::from_hex(value.as_str()?).ok()
}

impl App {
    pub(crate) fn open_rules(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::Rules(RulesForm::default()));
    }

    pub(crate) fn rules_window(
        &mut self,
        ctx: &egui::Context,
        mut form: RulesForm,
    ) -> Option<RulesForm> {
        let listed = self
            .run("rules.list", json!({"sheet": self.sheet}))
            .unwrap_or_default();
        let rules = listed["rules"].as_array().cloned().unwrap_or_default();
        let mut step: Option<(&'static str, Value)> = None;
        let picked = self.selected_id();
        let doc = self.session.doc();
        let titles: Vec<Option<String>> = rules
            .iter()
            .map(|row| {
                let id = row["rule"]["within"].as_str()?;
                let topic = doc.find(id).and_then(|k| doc.topic(k));
                Some(
                    topic
                        .map_or(tr("已删除的主题"), |t| t.title_str())
                        .to_string(),
                )
            })
            .collect();
        let response = egui::Modal::new(egui::Id::unique("rules")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(tr("按条件变样式"));
            ui.label(tr(
                "条件成立时主题自动变样，不成立就变回来。从上到下，先对上的生效。Xmind 里看不到这些变化。",
            ));
            ui.add_space(theme::GRID);
            for (i, row) in rules.iter().enumerate() {
                let rule = &row["rule"];
                let name = told(rule);
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    if let Some(fill) = hex(&rule["fill"]) {
                        ui.painter().rect_filled(dot, 4.0, fill);
                    }
                    if let Some(border) = hex(&rule["border"]) {
                        ui.painter().rect_stroke(
                            dot,
                            4.0,
                            egui::Stroke::new(2.0, border),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.label(&name);
                    if let Some(title) = &titles[i] {
                        ui.add(egui::Label::new(message("只管「{}」", &[title])).truncate());
                    }
                    let hits = row["topics"].as_array().map_or(0, Vec::len);
                    ui.weak(message("{} 个主题", &[&hits]));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = ui.button(tr("删除"));
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("{} {name}", tr("删除")),
                            )
                        });
                        if button.clicked() {
                            step = Some(("rules.remove", json!({"index": i})));
                        }
                    });
                });
            }
            theme::hairline(ui);
            ui.add_space(theme::GRID);
            egui::ScrollArea::vertical()
                .id_salt("rule-form")
                .max_height(360.0)
                // 高度固定，窗口才不会在打开后挪动，让第一下点空。
                .auto_shrink(false)
                .show(ui, |ui| {
                    if form.condition.show(ui) {
                        form.error = None;
                    }
                    if picked.is_some() {
                        ui.checkbox(&mut form.within, tr("只管选中的主题和它的下级"));
                    }
                    ui.separator();
                    form.look(ui);
                });
            if let Some(error) = &form.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            let mut close = false;
            ui.horizontal(|ui| {
                if ui.button(tr("添加规则")).clicked() {
                    let mut args = form.args();
                    if let Some(id) = picked.as_ref().filter(|_| form.within) {
                        args["within"] = json!(id);
                    }
                    step = Some(("rules.add", args));
                }
                close = ui.button(tr("关闭")).clicked();
            });
            close
        });
        theme::settle(ctx, &response.response);
        if let Some((id, mut args)) = step {
            args["sheet"] = json!(self.sheet);
            let args = args.as_object().cloned().unwrap_or_default();
            // 出错写在窗口里，状态栏被窗口挡着看不见。
            form.error = match self.session.run(id, &args) {
                Ok(_) => {
                    form.condition = ConditionForm::default();
                    None
                }
                Err(e) => Some(i18n::explain(&e.to_string())),
            };
        }
        (!(response.inner || response.should_close())).then_some(form)
    }

    /// 花费和工时汇总表。返回要不要继续开着。
    pub(crate) fn totals_window(&mut self, ctx: &egui::Context) -> bool {
        let report = self
            .run("numbers.report", json!({"sheet": self.sheet}))
            .unwrap_or_default();
        let rows = report["rows"].as_array().cloned().unwrap_or_default();
        let number = |v: &Value| v.as_f64().map_or(String::new(), |n| format!("{n}"));
        let mut table = [
            tr("主题"),
            tr("花费"),
            tr("工时"),
            tr("花费合计"),
            tr("工时合计"),
        ]
        .join("\t");
        for row in &rows {
            let cells: Vec<String> = ["cost", "hours", "totalCost", "totalHours"]
                .iter()
                .map(|k| number(&row[*k]))
                .collect();
            let title = row["title"].as_str().unwrap_or_default();
            table.push_str(&format!(
                "\n{}\t{}",
                title.replace(['\t', '\n', '\r'], " "),
                cells.join("\t")
            ));
        }
        let response = egui::Modal::new(egui::Id::unique("totals")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(tr("花费和工时汇总"));
            if rows.is_empty() {
                ui.label(tr("还没有主题填过花费或工时"));
            }
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    egui::Grid::new("totals")
                        .num_columns(5)
                        .striped(true)
                        .show(ui, |ui| {
                            for line in table.lines() {
                                for cell in line.split('\t') {
                                    ui.add(egui::Label::new(cell).truncate());
                                }
                                ui.end_row();
                            }
                        });
                });
            let mut close = false;
            ui.horizontal(|ui| {
                if !rows.is_empty() && ui.button(tr("拷贝表格")).clicked() {
                    self.copy_text = Some(table.clone());
                    self.status = Some(tr("已拷贝，可以贴到表格软件里").into());
                }
                close = ui.button(tr("关闭")).clicked();
            });
            close
        });
        !(response.inner || response.should_close())
    }

    /// 选中的主题是不是同步主题。
    pub(crate) fn selected_synced(&self) -> bool {
        self.selected_topic()
            .is_some_and(|t| mm_layout::numbers::sync_group(&t.extra).is_some())
    }

    /// 跳到同步主题的下一处。
    pub(crate) fn next_place(&mut self) {
        let Some(topic) = self.selected_id() else {
            return;
        };
        let Some(places) = self.run("sync.places", json!({"topic": topic})) else {
            return;
        };
        if let Some(next) = places["next"].as_str().filter(|n| *n != topic) {
            self.unfold_to(next);
            self.jump_to(next);
        }
    }
}
