//! 平行方案：同一个主题做几版，并排看，一点就换。
//!
//! 窗口不挡画布，换了方案画布当场跟着变。每一步都是命令，都能撤销。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui::{self, vec2};
use mm_layout::numbers::{self, Numbers};
use mm_layout::variants::VARIANTS;
use serde_json::{Value, json};

const COLUMN: f32 = 190.0;

pub(crate) struct VariantForm {
    topic: String,
    epoch: u64,
    name: String,
    /// 正在改名的方案和新名字。
    renaming: Option<(String, String)>,
    /// 对比结果，文档变了才重算。
    report: Option<(u64, Value)>,
    error: Option<String>,
}

type Step = (&'static str, Value);

impl App {
    /// 选中的主题有几版方案，或者能开始做：给出那个主题。选中的是方案里的内容也算。
    pub(crate) fn variant_topic(&self) -> Option<mm_model::TopicKey> {
        let doc = self.session.doc();
        let selected = self.selected_key()?;
        let mut at = Some(selected);
        while let Some(key) = at {
            let topic = doc.topic(key)?;
            if numbers::extension(&topic.extra, VARIANTS).is_some() {
                return Some(key);
            }
            at = topic.parent();
        }
        (!doc.topic(selected)?.children().is_empty()).then_some(selected)
    }

    pub(crate) fn open_variants(&mut self) {
        self.commit_edit();
        if let Some(topic) = self.variant_topic().and_then(|k| self.id_of(k)) {
            self.variants = Some(VariantForm {
                topic,
                epoch: self.epoch,
                name: String::new(),
                renaming: None,
                report: None,
                error: None,
            });
        }
    }

    pub(crate) fn variant_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.variants.take() else {
            return;
        };
        let doc = self.session.doc();
        let Some(key) = doc.find(&form.topic).filter(|_| form.epoch == self.epoch) else {
            return;
        };
        let heading =
            crate::listed_title(doc.topic(key).map(|t| t.title_str()).unwrap_or_default());
        let currency = doc
            .sheet_of(key)
            .and_then(|i| doc.sheets().get(i))
            .and_then(|s| numbers::currency(&s.extra))
            .unwrap_or("¥")
            .to_owned();
        let has_versions = doc
            .topic(key)
            .is_some_and(|t| numbers::extension(&t.extra, VARIANTS).is_some());
        let revision = doc.revision();
        if !has_versions {
            form.report = None;
        } else if form.report.as_ref().is_none_or(|(at, _)| *at != revision) {
            let args = json!({"topic": form.topic});
            let args = args.as_object().cloned().unwrap_or_default();
            match self.session.run("variant.compare", &args) {
                Ok(report) => form.report = Some((revision, report)),
                Err(error) => {
                    form.report = None;
                    form.error = Some(crate::i18n::explain(&error.to_string()));
                }
            }
        }
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let mut step: Option<Step> = None;
        let mut open = true;
        egui::Window::new(tr("平行方案"))
            .id(egui::Id::unique("variants"))
            .open(&mut open)
            .default_width(2.0 * COLUMN + 40.0)
            .show(ctx, |ui| {
                ui.strong(&heading);
                if let Some((_, report)) = &form.report {
                    let settled = report["settled"] == true;
                    egui::ScrollArea::both().max_height(420.0).show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            for variant in report["variants"].as_array().into_iter().flatten() {
                                ui.allocate_ui_with_layout(
                                    vec2(COLUMN, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(COLUMN);
                                        ui.add_enabled_ui(editable, |ui| {
                                            let done = column(
                                                ui,
                                                &form.topic,
                                                variant,
                                                settled,
                                                &mut form.renaming,
                                            );
                                            step = step.take().or(done);
                                        });
                                        contents(ui, variant, &currency);
                                    },
                                );
                                ui.separator();
                            }
                        });
                    });
                    theme::hairline(ui);
                } else {
                    ui.label(tr("现在的内容会留作方案 A，再开一版 B 来改，随时能换回"));
                }
                ui.add_enabled_ui(editable, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.name)
                                .hint_text(tr("新方案的名字（可不填）"))
                                .desired_width(150.0),
                        );
                        for (label, empty) in [("照现在的再做一版", false), ("从空白做一版", true)]
                        {
                            if ui.button(tr(label)).clicked() {
                                step = Some((
                                    "variant.add",
                                    json!({"topic": form.topic, "name": form.name.trim(),
                                           "empty": empty}),
                                ));
                            }
                        }
                    });
                });
                if let Some(error) = &form.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            });
        if let Some((id, args)) = step {
            let args = args.as_object().cloned().unwrap_or_default();
            form.error = match self.session.run(id, &args) {
                Ok(out) => {
                    if id == "variant.add" {
                        form.name.clear();
                    }
                    if id == "variant.rename" {
                        form.renaming = None;
                    }
                    // 原来选中的可能已经收起来了，留在这个主题上。
                    if self.selected_key().is_none() {
                        self.select(Some(&form.topic));
                    }
                    out.get("unsyncedTopics").map(|n| {
                        message(
                            "收起来的内容里有 {} 个同步主题，换回来后不再跟着别处变",
                            &[n],
                        )
                    })
                }
                Err(error) => Some(crate::i18n::explain(&error.to_string())),
            };
        }
        if open {
            self.variants = Some(form);
        }
    }
}

/// 一版的名字和按钮。
fn column(
    ui: &mut egui::Ui,
    topic: &str,
    variant: &Value,
    settled: bool,
    renaming: &mut Option<(String, String)>,
) -> Option<Step> {
    let id = variant["id"].as_str().unwrap_or_default();
    let name = variant["name"].as_str().unwrap_or_default();
    let active = variant["active"] == true;
    let mut step = None;
    if let Some((_, text)) = renaming.as_mut().filter(|(at, _)| at == id) {
        let field = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(tr("改名"))
                .desired_width(COLUMN - 20.0),
        );
        if field.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                step = Some((
                    "variant.rename",
                    json!({"topic": topic, "variant": id, "name": text.trim()}),
                ));
            } else {
                *renaming = None;
            }
        } else if !field.has_focus() {
            field.request_focus();
        }
    } else {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(name).heading()).truncate());
            if active {
                ui.colored_label(
                    theme::of(ui).accent,
                    tr(if settled { "已选定" } else { "正在用" }),
                );
            }
        });
    }
    ui.horizontal(|ui| {
        let mut button = |label: &'static str| {
            let text = tr(label);
            let button = ui.small_button(text);
            button.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} · {text}"))
            });
            button.clicked()
        };
        if active {
            if button(if settled { "再想想" } else { "就用这版" }) {
                step = Some((
                    "variant.switch",
                    json!({"topic": topic, "variant": id, "settle": !settled}),
                ));
            }
        } else {
            if button("换成这版") {
                step = Some(("variant.switch", json!({"topic": topic, "variant": id})));
            }
            if button("扔掉") {
                step = Some(("variant.remove", json!({"topic": topic, "variant": id})));
            }
        }
        if button("改名") {
            *renaming = Some((id.to_owned(), name.to_owned()));
        }
    });
    step
}

/// 一版的合计和内容，只有它才有的标出来。
fn contents(ui: &mut egui::Ui, variant: &Value, currency: &str) {
    let sum = Numbers {
        cost: variant["cost"].as_f64(),
        hours: variant["hours"].as_f64(),
    };
    ui.weak(message("{} 个主题", &[&variant["topics"]]));
    if let Some(line) = numbers::line(sum, sum, currency) {
        ui.strong(line);
    }
    let accent = theme::of(ui).accent;
    for row in variant["outline"].as_array().into_iter().flatten() {
        ui.horizontal(|ui| {
            ui.add_space(row["depth"].as_u64().unwrap_or(0).min(6) as f32 * 12.0);
            let title = crate::listed_title(row["title"].as_str().unwrap_or_default());
            let mut text = egui::RichText::new(title);
            if row["onlyHere"] == true {
                text = text.color(accent);
            }
            let line = ui.add(egui::Label::new(text).truncate());
            if row["onlyHere"] == true {
                line.on_hover_text(tr("只有这一版有"));
            }
        });
    }
    let more = variant["more"].as_u64().unwrap_or(0);
    if more > 0 {
        ui.weak(message("还有 {} 个", &[&more]));
    }
}
