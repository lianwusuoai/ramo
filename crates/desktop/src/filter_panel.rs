//! 左边的过滤面板和画布上方的提示条。点一下标签、负责人就能过滤，复杂的在下面组条件。

use crate::condition_form::{ConditionForm, told};
use crate::filter_facets::Facets;
use crate::i18n::{message, tr};
use crate::times::{Recent, ago};
use crate::{App, panel, theme};
use eframe::egui;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Panel {
    form: ConditionForm,
    /// 表单和引擎上次对齐时的条件。引擎那边变了（例如 AI 改的）就重新读。
    synced: Option<Value>,
    title: String,
    label: String,
    facets: Option<((u64, u64, usize), Facets)>,
}

/// 这一帧画面板要用的数据，和点出来的操作。
struct Frame {
    closed: Vec<String>,
    hits: Option<usize>,
    hide: bool,
    descendants: bool,
    saved: Vec<Value>,
    recent: Vec<Recent>,
    /// 点了哪个主题，要跳过去。
    jump: Option<String>,
    changed: bool,
    steps: Vec<(&'static str, Value)>,
    /// 有没有上一个、下一个过滤。
    history: (bool, bool),
    lines: Lines,
}

/// 画布上联系线的几种文字和颜色，和现在挑了哪种。
#[derive(Default)]
struct Lines {
    texts: Vec<String>,
    colors: Vec<mm_layout::Color>,
    text: String,
    color: Option<mm_layout::Color>,
}

/// 一类最多列几种，再多就用搜索。
const MAX_CHOICES: usize = 24;

impl Lines {
    fn of(app: &App) -> Self {
        let view = app.session.view();
        let mut out = Self {
            text: view.rel_text.clone(),
            color: view.rel_color,
            ..Self::default()
        };
        for rel in app.layout.iter().flat_map(|l| &l.relationships) {
            if !out.colors.contains(&rel.stroke) && out.colors.len() < MAX_CHOICES {
                out.colors.push(rel.stroke);
            }
            for (text, _) in rel.title.iter().chain(&rel.end_texts) {
                if !out.texts.contains(text) && out.texts.len() < MAX_CHOICES {
                    out.texts.push(text.clone());
                }
            }
        }
        out
    }
}

impl Frame {
    /// 能收起来的一栏，收没收起来记在偏好里。
    fn section(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        name: &str,
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let shut = self.closed.iter().any(|c| c == id);
        let response = egui::CollapsingHeader::new(name)
            .id_salt(("filter", id))
            .open(Some(!shut))
            .show(ui, |ui| body(self, ui));
        if response.header_response.clicked() {
            let mut next = self.closed.clone();
            next.retain(|c| c != id);
            if !shut {
                next.push(id.to_owned());
            }
            let args = json!({"enabled": true, "closed": next});
            self.steps.push(("view.navPanel.filter", args));
        }
    }

    fn change(&mut self, command: &str, args: Value) {
        let args = json!({"command": command, "args": args});
        self.steps.push(("edit.applyToMatching", args));
    }
}

impl Panel {
    fn top(&self, ui: &mut egui::Ui, frame: &mut Frame) {
        if frame.history != (false, false) {
            ui.horizontal(|ui| {
                for (name, step, on) in [
                    (tr("上一个过滤"), "back", frame.history.0),
                    (tr("下一个过滤"), "forward", frame.history.1),
                ] {
                    if ui.add_enabled(on, egui::Button::new(name)).clicked() {
                        frame.steps.push(("view.filter", json!({"step": step})));
                    }
                }
            });
        }
        let Some(hits) = frame.hits else {
            ui.weak(tr("点一下就只看符合的主题，可以点几个"));
            return;
        };
        ui.strong(message("匹配 {} 个主题", &[&hits]));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("全部选中")).clicked() {
                frame
                    .steps
                    .push(("select.matching", json!({"if": self.synced})));
            }
            if ui.button(tr("清除过滤")).clicked() {
                frame.steps.push(("view.filter", json!({"clear": true})));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (mode, name, on) in [
                ("hide", tr("隐藏其余"), frame.hide),
                ("dim", tr("其余变淡"), !frame.hide),
            ] {
                if ui.radio(on, name).clicked() {
                    frame.steps.push(("view.filter", json!({"mode": mode})));
                }
            }
        });
        let mut on = frame.descendants;
        if ui.checkbox(&mut on, tr("连下级一起显示")).changed() {
            frame
                .steps
                .push(("view.filter", json!({"descendants": on})));
        }
    }

    fn choices(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let Some((_, facets)) = &self.facets else {
            return;
        };
        let form = &mut self.form;
        for (id, name, list) in [
            ("labels", tr("标签"), &facets.labels),
            ("markers", tr("标记"), &facets.markers),
            ("assignees", tr("负责人"), &facets.assignees),
        ] {
            if list.is_empty() {
                continue;
            }
            frame.section(ui, id, name, |frame, ui| {
                ui.horizontal_wrapped(|ui| {
                    for choice in list {
                        let on = form.has(&choice.leaf);
                        let clicked = if id == "markers" {
                            panel::marker_button(ui, &choice.name, on).clicked()
                        } else {
                            let text = format!("{} {}", choice.name, choice.count);
                            ui.selectable_label(on, text).clicked()
                        };
                        if clicked {
                            form.toggle(&choice.leaf);
                            frame.changed = true;
                        }
                    }
                });
            });
        }
        let tasks = [
            ("notDone", None),
            ("done", None),
            ("overdue", None),
            ("dueWithin", Some(7.0)),
        ];
        let recent = [("changedWithin", Some(1.0)), ("changedWithin", Some(7.0))];
        for (id, name, leaves) in [
            ("tasks", tr("任务"), &tasks[..]),
            ("recent", tr("最近改动"), &recent[..]),
        ] {
            frame.section(ui, id, name, |frame, ui| {
                ui.horizontal_wrapped(|ui| {
                    for (when, value) in leaves {
                        let mut leaf = json!({"when": when});
                        if let Some(value) = value {
                            leaf["value"] = json!(value);
                        }
                        if ui.selectable_label(form.has(&leaf), told(&leaf)).clicked() {
                            form.toggle(&leaf);
                            frame.changed = true;
                        }
                    }
                });
                if id == "recent" {
                    for row in &frame.recent {
                        let text = egui::Button::selectable(false, &row.title).truncate();
                        if ui.add(text).on_hover_text(ago(row.at)).clicked() {
                            frame.jump = Some(row.topic.clone());
                        }
                    }
                }
            });
        }
    }
}

impl Panel {
    /// 只看某几条联系线。主题照常显示。
    fn lines(&self, ui: &mut egui::Ui, frame: &mut Frame) {
        let lines = std::mem::take(&mut frame.lines);
        let narrowed = !lines.text.is_empty() || lines.color.is_some();
        if lines.colors.is_empty() && !narrowed {
            return;
        }
        frame.section(ui, "lines", tr("联系线"), |frame, ui| {
            ui.horizontal_wrapped(|ui| {
                for text in &lines.texts {
                    let on = text.trim().to_lowercase() == lines.text;
                    if ui.selectable_label(on, text.replace('\n', " ")).clicked() {
                        let text = if on { "" } else { text.as_str() };
                        frame
                            .steps
                            .push(("view.relationships", json!({"text": text})));
                    }
                }
            });
            // 只有一种颜色就没什么可挑的。
            if lines.colors.len() > 1 || lines.color.is_some() {
                ui.horizontal_wrapped(|ui| {
                    for color in &lines.colors {
                        let on = lines.color == Some(*color);
                        let hex = color.to_hex();
                        if panel::swatch(ui, tr("联系线"), &hex, on) {
                            let hex = if on { "" } else { hex.as_str() };
                            frame
                                .steps
                                .push(("view.relationships", json!({"color": hex})));
                        }
                    }
                });
            }
            if narrowed && ui.button(tr("显示全部联系线")).clicked() {
                frame
                    .steps
                    .push(("view.relationships", json!({"show": "all"})));
            }
        });
    }

    fn saved(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        frame.section(ui, "saved", tr("存好的过滤"), |frame, ui| {
            for entry in &frame.saved {
                let title = entry["title"].as_str().unwrap_or_default();
                ui.horizontal(|ui| {
                    let on = self.synced.as_ref() == Some(&entry["condition"]);
                    let button = ui.selectable_label(on, title);
                    if button.on_hover_text(told(&entry["condition"])).clicked() {
                        frame.steps.push(("view.filter", json!({"saved": title})));
                    }
                    let name = format!("{} {title}", tr("删除"));
                    let drop = ui.small_button("×");
                    drop.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if drop.on_hover_text(name.as_str()).clicked() {
                        frame.steps.push(("filter.remove", json!({"title": title})));
                    }
                });
            }
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.title)
                    .hint_text(tr("给这组条件起个名字"))
                    .desired_width(150.0);
                ui.add(field);
                let ready = frame.hits.is_some() && !self.title.trim().is_empty();
                let button = egui::Button::new(tr("保存"));
                if ui.add_enabled(ready, button).clicked() {
                    let args = json!({"title": self.title.trim()});
                    frame.steps.push(("filter.save", args));
                    self.title.clear();
                }
            });
        });
    }

    fn change_all(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        frame.section(ui, "change", tr("改全部符合的主题"), |frame, ui| {
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.label)
                    .hint_text(tr("标签"))
                    .desired_width(130.0);
                ui.add(field);
                let ready = !self.label.trim().is_empty();
                let button = egui::Button::new(tr("添加标签"));
                if ui.add_enabled(ready, button).clicked() {
                    frame.change("insert.label", json!({"label": self.label.trim()}));
                    self.label.clear();
                }
            });
            if let Some(picked) = panel::color_row(ui, tr("填充颜色"), None, false) {
                frame.change("style.fillColor", json!({"value": picked}));
            }
        });
    }
}

impl App {
    /// 别处改了过滤（用了存好的条件、AI 改的、切了画布），表单跟着变。
    fn sync_filter_form(&mut self) {
        let doc = self.session.doc();
        let sheet = doc.sheets().get(self.sheet).map(|s| &s.id);
        let active = self.session.view().filter.as_ref();
        let current = active
            .filter(|f| Some(&f.sheet) == sheet)
            .map(|f| f.condition.clone());
        let stamp = (self.epoch, doc.revision(), self.sheet);
        let panel = &mut self.filtering.panel;
        if panel.synced != current {
            panel.form = current
                .as_ref()
                .and_then(ConditionForm::read)
                .unwrap_or_default();
            panel.synced = current;
        }
        if panel.facets.as_ref().is_none_or(|(s, _)| *s != stamp) {
            panel.facets = Some((stamp, Facets::of(doc, self.sheet)));
        }
    }

    /// 每帧都查的命令，结果不影响状态栏。
    fn run_quietly(&mut self, id: &str) -> Value {
        let args = mm_session::Args::new();
        self.session.run(id, &args).unwrap_or_default()
    }

    pub(crate) fn filter_panel(&mut self, ui: &mut egui::Ui) {
        self.sync_filter_form();
        let recent = self.recent_topics();
        let saved = self.run_quietly("filter.list");
        let closed = self.session.preference_value("filterPanelClosed");
        let active = self.session.view().filter.as_ref();
        let mut frame = Frame {
            closed: closed
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            hits: self.session.filtered(self.sheet).map(|s| s.hits.len()),
            hide: active.is_none_or(|f| f.hide),
            descendants: active.is_some_and(|f| f.descendants),
            saved: saved["filters"].as_array().cloned().unwrap_or_default(),
            recent,
            jump: None,
            changed: false,
            steps: Vec::new(),
            history: self.session.view().filter_steps(),
            lines: Lines::of(self),
        };
        let mut panel = std::mem::take(&mut self.filtering.panel);
        panel.top(ui, &mut frame);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("filter-panel")
            .auto_shrink(false)
            .show(ui, |ui| {
                panel.choices(ui, &mut frame);
                panel.lines(ui, &mut frame);
                ui.add_space(theme::GRID);
                // 表单表达不了的条件照念，改了表单就换成表单里的。
                if let Some(condition) = &panel.synced
                    && ConditionForm::read(condition).is_none()
                {
                    ui.label(told(condition));
                }
                frame.changed |= panel.form.show(ui);
                ui.separator();
                panel.saved(ui, &mut frame);
                if frame.hits.is_some_and(|n| n > 0) {
                    panel.change_all(ui, &mut frame);
                }
            });
        let condition = panel.synced.clone();
        let next = panel.form.ready();
        if frame.changed && next != panel.synced {
            let mode = if frame.hide { "hide" } else { "dim" };
            let args = match &next {
                Some(c) => json!({"if": c, "mode": mode, "descendants": frame.descendants}),
                None => json!({"clear": true}),
            };
            frame.steps.push(("view.filter", args));
            panel.synced = next;
        }
        self.filtering.panel = panel;
        if let Some(topic) = &frame.jump {
            self.commit_edit();
            self.jump_to(topic);
        }
        for (id, mut args) in frame.steps {
            self.commit_edit();
            if id == "edit.applyToMatching" {
                args["if"] = json!(condition);
            }
            if let Some(done) = self.run(id, args)
                && id == "edit.applyToMatching"
            {
                self.status = Some(message("改了 {} 个主题", &[&done["count"]]));
            }
        }
    }

    /// 面板关着时也要看得出正在过滤，免得以为主题丢了。
    pub(crate) fn filter_bar(&mut self, ui: &mut egui::Ui) {
        if self.session.view().navigation == Some("filter") {
            return;
        }
        let Some(shown) = self.session.filtered(self.sheet) else {
            return;
        };
        let filter = self.session.view().filter.as_ref();
        let text = filter.map(|f| told(&f.condition)).unwrap_or_default();
        let mut step = None;
        egui::Panel::top("filter").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(tr("清除过滤")).clicked() {
                    step = Some(("view.filter", json!({"clear": true})));
                }
                if ui.button(tr("过滤…")).clicked() {
                    step = Some(("view.navPanel.filter", json!({"enabled": true})));
                }
                ui.label(message("匹配 {} 个主题", &[&shown.hits.len()]));
                ui.add(egui::Label::new(text).truncate());
            });
        });
        if let Some((id, args)) = step {
            self.run(id, args);
        }
    }
}
