//! 按条件变色的规则窗口、花费工时汇总窗口，和同步主题的跳转。

use crate::file_tools::Tool;
use crate::i18n::{self, message, tr};
use crate::{App, panel, theme};
use eframe::egui;
use mm_layout::rules::{CONDITIONS, Wants};
use serde_json::{Value, json};

/// 条件在界面上的说法；`{}` 是要填的值。
fn condition_name(id: &str) -> &'static str {
    match id {
        "titleContains" => tr("标题包含 {}"),
        "label" => tr("有标签 {}"),
        "marker" => tr("有标记 {}"),
        "done" => tr("任务已完成"),
        "notDone" => tr("任务未完成"),
        "overdue" => tr("任务已逾期"),
        "dueWithin" => tr("{} 天内到期"),
        "progressBelow" => tr("进度低于 {}%"),
        "priorityAtMost" => tr("优先级为 {} 或更高"),
        "costOver" => tr("花费超过 {}"),
        "hoursOver" => tr("工时超过 {}"),
        _ => tr("第 {} 层主题"),
    }
}

fn told(id: &str, value: &str) -> String {
    condition_name(id).replacen("{}", value, 1)
}

pub(crate) struct RulesForm {
    when: &'static str,
    value: String,
    fill: Option<String>,
    border: Option<String>,
    error: Option<String>,
}

impl Default for RulesForm {
    fn default() -> Self {
        Self {
            when: CONDITIONS[0].0,
            value: String::new(),
            fill: Some("#FFE08A".into()),
            border: None,
            error: None,
        }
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
        let response = egui::Modal::new(egui::Id::unique("rules")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(tr("按条件变色"));
            ui.label(tr(
                "条件成立时主题自动变色，不成立就变回来。从上到下，先对上的生效。Xmind 里看不到这些颜色。",
            ));
            ui.add_space(theme::GRID);
            for (i, row) in rules.iter().enumerate() {
                let rule = &row["rule"];
                let value = match &rule["value"] {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string().trim_end_matches(".0").to_owned(),
                    _ => String::new(),
                };
                let name = told(rule["when"].as_str().unwrap_or_default(), &value);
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
            egui::ComboBox::from_label(tr("条件"))
                .selected_text(told(form.when, "…"))
                .width(220.0)
                .show_ui(ui, |ui| {
                    for (id, _) in CONDITIONS {
                        if ui
                            .selectable_label(form.when == *id, told(id, "…"))
                            .clicked()
                        {
                            form.when = id;
                            form.value.clear();
                            form.error = None;
                        }
                    }
                });
            let wants = CONDITIONS
                .iter()
                .find(|(id, _)| *id == form.when)
                .map_or(Wants::Text, |(_, w)| *w);
            if form.when == "marker" {
                egui::ScrollArea::vertical()
                    .id_salt("rule-markers")
                    .max_height(96.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                            for (_, items) in mm_session::commands::marker_groups() {
                                for item in items {
                                    if panel::marker_button(ui, item, form.value == *item).clicked()
                                    {
                                        form.value = item.to_string();
                                    }
                                }
                            }
                        });
                    });
            } else if wants != Wants::Nothing {
                ui.add(
                    egui::TextEdit::singleline(&mut form.value).hint_text(
                        if wants == Wants::Number {
                            tr("填数字")
                        } else {
                            tr("填文字")
                        },
                    ),
                );
            }
            let parse = |c: &Option<String>| {
                c.as_deref()
                    .and_then(|c| egui::Color32::from_hex(c).ok())
            };
            if let Some(picked) =
                panel::color_row(ui, tr("填充颜色"), parse(&form.fill), false)
            {
                form.fill = picked;
            }
            if let Some(picked) =
                panel::color_row(ui, tr("边框颜色"), parse(&form.border), false)
            {
                form.border = picked;
            }
            if let Some(error) = &form.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            let mut close = false;
            ui.horizontal(|ui| {
                if ui.button(tr("添加规则")).clicked() {
                    let mut args = json!({"when": form.when, "value": form.value});
                    if let Some(fill) = &form.fill {
                        args["fill"] = json!(fill);
                    }
                    if let Some(border) = &form.border {
                        args["borderColor"] = json!(border);
                    }
                    step = Some(("rules.add", args));
                }
                close = ui.button(tr("关闭")).clicked();
            });
            close
        });
        if let Some((id, mut args)) = step {
            args["sheet"] = json!(self.sheet);
            let args = args.as_object().cloned().unwrap_or_default();
            // 出错写在窗口里，状态栏被窗口挡着看不见。
            form.error = match self.session.run(id, &args) {
                Ok(_) => {
                    form.value.clear();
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
