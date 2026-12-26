//! 帮我选：左边列看重什么、各有多重要，右边给候选打分，下面当场排名。
//!
//! 窗口不挡画布。拖重要程度时先在窗口里算，松手才记进导图，撤销一次就回到拖之前。

use crate::i18n::{self, message, tr};
use crate::{App, theme};
use eframe::egui::{self, vec2};
use mm_layout::decide::{Decision, MAX_SCORE, MAX_WEIGHT};
use mm_model::TopicKey;
use serde_json::json;

const STARS: usize = MAX_SCORE as usize;

pub(crate) struct DecideForm {
    /// 在哪个主题下面选。
    topic: String,
    epoch: u64,
    name: String,
    /// 正在拖的那一条和它现在的位置。
    dragging: Option<(usize, f64)>,
    error: Option<String>,
}

impl App {
    /// 选中的主题在做选择，或者能开始选：给出要做选择的主题。
    pub(crate) fn decision_topic(&self) -> Option<TopicKey> {
        let doc = self.session.doc();
        let key = self.selected_key()?;
        let topic = doc.topic(key)?;
        if Decision::of(doc, key).is_some() {
            return Some(key);
        }
        // 选中的是候选，就打开它所在的那次选择。
        if let Some(parent) = topic.parent()
            && Decision::of(doc, parent).is_some()
        {
            return Some(parent);
        }
        (topic.children().len() >= 2).then_some(key)
    }

    pub(crate) fn open_decide(&mut self) {
        self.commit_edit();
        if let Some(topic) = self.decision_topic().and_then(|k| self.id_of(k)) {
            self.decide = Some(DecideForm {
                topic,
                epoch: self.epoch,
                name: String::new(),
                dragging: None,
                error: None,
            });
        }
    }

    pub(crate) fn decide_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.decide.take() else {
            return;
        };
        let doc = self.session.doc();
        // 换了文件，或者这个主题删掉了，窗口就没有对象了。
        let Some(key) = doc.find(&form.topic).filter(|_| form.epoch == self.epoch) else {
            return;
        };
        let title = |k: TopicKey| {
            crate::listed_title(doc.topic(k).map(|t| t.title_str()).unwrap_or_default())
        };
        let heading = title(key);
        let mut decision = Decision::of(doc, key).unwrap_or(Decision {
            criteria: Vec::new(),
            choices: Vec::new(),
        });
        if let Some((at, weight)) = form.dragging
            && let Some(criterion) = decision.criteria.get_mut(at)
        {
            criterion.weight = weight;
        }
        let names: Vec<String> = decision.choices.iter().map(|c| title(c.topic)).collect();
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let mut step = None;
        let mut open = true;
        egui::Window::new(tr("帮我选"))
            .id(egui::Id::unique("decide"))
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.strong(&heading);
                ui.add_enabled_ui(editable, |ui| {
                    ui.label(tr("看重什么，各有多重要"));
                    for (i, criterion) in decision.criteria.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                vec2(110.0, 20.0),
                                egui::Label::new(&criterion.name).truncate(),
                            );
                            let mut weight = criterion.weight;
                            let slider = ui.add(
                                egui::Slider::new(&mut weight, 0.0..=MAX_WEIGHT)
                                    .step_by(1.0)
                                    .max_decimals(1),
                            );
                            slider.widget_info(|| {
                                egui::WidgetInfo::slider(true, weight, &criterion.name)
                            });
                            if slider.changed() {
                                form.dragging = Some((i, weight));
                            }
                            // 键盘改的没有「松手」，当场记下。
                            if !slider.dragged()
                                && let Some((at, weight)) = form.dragging
                                && at == i
                            {
                                form.dragging = None;
                                step = Some((
                                    "decide.criterion",
                                    json!({"topic": form.topic, "criterion": criterion.name,
                                           "weight": weight}),
                                ));
                            }
                            if ui.button("×").on_hover_text(tr("删掉这一条")).clicked() {
                                step = Some((
                                    "decide.criterion",
                                    json!({"topic": form.topic, "criterion": criterion.name,
                                           "remove": true}),
                                ));
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut form.name)
                                .hint_text(tr("例如：价格、空间、离家近"))
                                .desired_width(220.0),
                        );
                        let entered =
                            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (ui.button(tr("加一条")).clicked() || entered)
                            && !form.name.trim().is_empty()
                        {
                            step = Some((
                                "decide.criterion",
                                json!({"topic": form.topic, "criterion": form.name.trim()}),
                            ));
                            if entered {
                                field.request_focus();
                            }
                        }
                    });
                    if !decision.criteria.is_empty() {
                        theme::hairline(ui);
                        ui.label(tr("给每个候选打分，越满意分越高"));
                        egui::ScrollArea::both().max_height(220.0).show(ui, |ui| {
                            egui::Grid::new("scores").striped(true).show(ui, |ui| {
                                ui.label("");
                                for criterion in &decision.criteria {
                                    ui.add(egui::Label::new(&criterion.name).truncate());
                                }
                                ui.end_row();
                                for (choice, name) in decision.choices.iter().zip(&names) {
                                    ui.add_sized(
                                        vec2(110.0, 20.0),
                                        egui::Label::new(name).truncate(),
                                    );
                                    for (criterion, score) in
                                        decision.criteria.iter().zip(&choice.scores)
                                    {
                                        let label = format!("{name} · {}", criterion.name);
                                        if let Some(score) = stars(ui, *score, &label) {
                                            step = Some((
                                                "decide.score",
                                                json!({"topic": self.id_of(choice.topic),
                                                       "criterion": criterion.name,
                                                       "score": score}),
                                            ));
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                    }
                });
                if !decision.criteria.is_empty() {
                    theme::hairline(ui);
                    verdict(ui, &decision, &names);
                }
                if let Some(error) = &form.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if editable
                    && !decision.criteria.is_empty()
                    && ui.button(tr("不选了，清掉打分")).clicked()
                {
                    step = Some(("decide.clear", json!({"topic": form.topic})));
                }
            });
        if let Some((id, args)) = step {
            let adding = args.get("weight").is_none() && args.get("remove").is_none();
            let args = args.as_object().cloned().unwrap_or_default();
            form.error = match self.session.run(id, &args) {
                Ok(_) => {
                    if id == "decide.criterion" && adding {
                        form.name.clear();
                    }
                    None
                }
                Err(e) => Some(i18n::explain(&e.to_string())),
            };
            ctx.request_repaint();
        }
        if open {
            self.decide = Some(form);
        }
    }
}

/// 五个圆点：点第几个就是几分，再点一下同一个清掉。返回新的分数（`null` 是清掉）。
fn stars(ui: &mut egui::Ui, score: Option<f64>, label: &str) -> Option<serde_json::Value> {
    let cell = 16.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(cell * STARS as f32 + 8.0, 20.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), score.unwrap_or(0.0), label));
    let hovered = response
        .hover_pos()
        .map(|p| (((p.x - rect.left()) / cell) as usize + 1).min(STARS));
    let t = theme::of(ui);
    for i in 0..STARS {
        let at = egui::pos2(rect.left() + cell * (i as f32 + 0.5), rect.center().y);
        let full = (i as f64) < score.unwrap_or(0.0);
        let color = if full { t.accent } else { t.secondary };
        if full {
            ui.painter().circle_filled(at, 5.5, color);
        } else {
            let width = if hovered.is_some_and(|h| i < h) {
                2.0
            } else {
                1.0
            };
            ui.painter()
                .circle_stroke(at, 5.0, egui::Stroke::new(width, color));
        }
    }
    // 键盘：聚焦后按 1–5 打分，0 清掉。
    let mut picked = hovered.filter(|_| response.clicked()).map(|n| {
        if score == Some(n as f64) {
            json!(null)
        } else {
            json!(n)
        }
    });
    if response.has_focus() {
        let digits = [
            egui::Key::Num0,
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
        ];
        for (n, key) in digits.into_iter().enumerate() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                picked = Some(if n == 0 { json!(null) } else { json!(n) });
            }
        }
    }
    picked
}

/// 排名，和「这一条再看重一点，结果就会换」。
fn verdict(ui: &mut egui::Ui, decision: &Decision, names: &[String]) {
    let Some(totals) = decision.totals() else {
        ui.label(tr("至少有一条的重要程度要大于 0"));
        return;
    };
    let winners = decision.winners();
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by(|a, b| totals[*b].total_cmp(&totals[*a]));
    let t = theme::of(ui);
    for &i in &order {
        ui.horizontal(|ui| {
            let best = winners.contains(&i);
            let name = egui::RichText::new(&names[i]);
            ui.add_sized(
                vec2(110.0, 18.0),
                egui::Label::new(if best { name.strong() } else { name }).truncate(),
            );
            let (bar, _) = ui.allocate_exact_size(vec2(200.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 5.0, t.control_active);
            let mut filled = bar;
            filled.set_width(bar.width() * (totals[i] / MAX_SCORE) as f32);
            let color = if best {
                egui::Color32::from_rgb(0xf5, 0x9f, 0x00)
            } else {
                t.secondary
            };
            ui.painter().rect_filled(filled, 5.0, color);
            ui.label(format!("{:.1}", totals[i]));
        });
    }
    match winners[..] {
        [] => {}
        [one] => {
            ui.strong(message("现在是「{}」领先", &[&names[one]]));
        }
        _ => {
            ui.strong(tr("几个候选打平了"));
        }
    }
    let missing = decision.missing();
    if missing > 0 {
        ui.weak(message("还有 {} 格没打分，先按 0 分算", &[&missing]));
        return;
    }
    let flips = decision.flips();
    for flip in &flips {
        let criterion = &decision.criteria[flip.criterion];
        let winner = decision
            .choices
            .iter()
            .position(|c| c.topic == flip.winner)
            .map_or("", |i| names[i].as_str());
        let text = if flip.weight > criterion.weight {
            message(
                "「{}」再看重一点（到 {}），结果就变成「{}」",
                &[&criterion.name, &flip.weight, &winner],
            )
        } else {
            message(
                "「{}」没那么看重的话（到 {}），结果就变成「{}」",
                &[&criterion.name, &flip.weight, &winner],
            )
        };
        ui.label(text);
    }
    if flips.is_empty() && winners.len() == 1 && names.len() > 1 {
        ui.label(tr("单独改哪一条的重要程度，结果都不会变"));
    }
}
