//! 主题属性和公式引用。窗口只收集输入，不直接写文档。
use crate::App;
use crate::file_tools::Tool;
use crate::i18n::{message, tr};
use eframe::egui;
use mm_layout::{fields, formula};
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Properties {
    topic: String,
    epoch: u64,
    name: String,
    value: String,
    alias: String,
    query: String,
    next: String,
    results: Option<(u64, Value)>,
    trace: Option<(u64, Value)>,
}

impl App {
    pub(crate) fn open_properties(&mut self) {
        self.commit_edit();
        if let Some(t) = self.selected_topic() {
            let alias = formula::alias_of(&t.extra).unwrap_or_default().to_owned();
            self.tool = Some(Tool::Properties(Box::new(Properties {
                topic: t.id.clone(),
                epoch: self.epoch,
                alias,
                ..Default::default()
            })));
        }
    }
    pub(crate) fn properties_window(
        &mut self,
        ctx: &egui::Context,
        mut p: Box<Properties>,
    ) -> Option<Box<Properties>> {
        let rev = self.session.doc().revision();
        let key = self.session.doc().find(&p.topic)?;
        if self.epoch != p.epoch || self.session.doc().sheet_of(key) != Some(self.sheet) {
            return None;
        }
        let t = self.session.doc().topic(key)?;
        let title = crate::listed_title(t.title_str());
        let items: Vec<_> = fields::list(&t.extra)
            .map(|(name, v)| (name.to_owned(), fields::text(v)))
            .collect();
        let mut display = fields::Display::of(&self.session.doc().sheets()[self.sheet].extra);
        let sheet = &self.session.doc().sheets()[self.sheet].extra;
        let options = mm_layout::numbers::extension(sheet, fields::FIELDS)
            .and_then(|c| c.get("options")?.as_object())
            .cloned()
            .unwrap_or_default();
        let mut open = true;
        let mut step = None;
        let mut go = None;
        let window = egui::Window::new(tr("自定义属性"))
            .id(egui::Id::unique("properties"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(420.)
            .vscroll(true);
        window.show(ctx, |ui| {
            ui.strong(title);
            for (name, value) in &items {
                ui.horizontal(|ui| {
                    if ui.small_button(tr("删除")).on_hover_text(name).clicked() {
                        step = Some((
                            "fields.set",
                            json!({"topic":p.topic,"name":name,"remove":true}),
                        ));
                    }
                    if ui
                        .add(
                            egui::Button::selectable(false, format!("{name}   {value}")).truncate(),
                        )
                        .clicked()
                    {
                        p.name = name.clone();
                        p.value = value.clone();
                        p.results = None;
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut p.name)
                            .desired_width(125.)
                            .hint_text(tr("属性名")),
                    )
                    .changed()
                {
                    p.results = None;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut p.value)
                        .desired_width(160.)
                        .hint_text(tr("属性值")),
                );
                // 规定了可选值的，直接挑。
                let limits = options.iter().find(|(n, _)| fields::same_name(n, &p.name));
                if let Some((_, values)) = limits {
                    ui.menu_button("▾", |ui| {
                        for value in values.as_array().into_iter().flatten() {
                            let value = fields::text(value);
                            if ui.button(&value).clicked() {
                                p.value = value;
                                ui.close();
                            }
                        }
                    });
                }
                if ui
                    .add_enabled(!p.name.trim().is_empty(), egui::Button::new(tr("保存")))
                    .clicked()
                {
                    step = Some((
                        "fields.set",
                        json!({"topic":p.topic,"name":p.name,"value":p.value}),
                    ));
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(tr("公式别名"));
                ui.add(egui::TextEdit::singleline(&mut p.alias).desired_width(170.))
                    .labelled_by(label.id);
                if ui.button(tr("保存别名")).clicked() {
                    step = Some(("formula.alias", json!({"topic":p.topic,"name":p.alias})));
                }
            });
            if ui.button(tr("追踪公式引用")).clicked() {
                step = Some(("formula.trace", json!({"topic":p.topic})));
            }
            if let Some((_, trace)) = p.trace.as_ref().filter(|(r, _)| *r == rev) {
                for (id, label) in [("uses", tr("引用了")), ("usedBy", tr("被引用"))] {
                    ui.horizontal_wrapped(|ui| {
                        let rows = trace[id].as_array().map_or(&[][..], Vec::as_slice);
                        ui.label(format!("{label} ({})", rows.len()));
                        let doc = self.session.doc();
                        for tid in rows.iter().filter_map(Value::as_str) {
                            if let Some(other) = doc.find(tid).and_then(|k| doc.topic(k))
                                && ui
                                    .small_button(crate::listed_title(other.title_str()))
                                    .clicked()
                            {
                                go = Some(tid.to_owned());
                            }
                        }
                    });
                }
            }
            ui.separator();
            ui.strong(tr("当前画布"));
            ui.horizontal_wrapped(|ui| {
                for (option, name) in [("all", tr("全部显示")), ("none", tr("隐藏"))] {
                    if ui.button(name).clicked() {
                        step = Some(("fields.display", json!({"sheet":self.sheet,"show":option})));
                    }
                }
                if ui.checkbox(&mut display.empty, tr("显示空属性")).changed() {
                    step = Some((
                        "fields.display",
                        json!({"sheet":self.sheet,"empty":display.empty}),
                    ));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("只显示这些属性"));
                let mut only = display.only.unwrap_or_default();
                for (name, _) in &items {
                    let selected = only.iter().any(|n| fields::same_name(n, name));
                    if ui.selectable_label(selected, name).clicked() {
                        if selected {
                            only.retain(|n| !fields::same_name(n, name));
                        } else {
                            only.push(name.clone());
                        }
                        step = Some(("fields.display", json!({"sheet":self.sheet,"show":only})));
                    }
                }
            });
            ui.separator();
            ui.label(tr("查找并替换属性值，属性名留空时查全部"));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut p.query)
                            .desired_width(135.)
                            .hint_text(tr("查找")),
                    )
                    .changed()
                {
                    p.results = None;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut p.next)
                        .desired_width(135.)
                        .hint_text(tr("替换")),
                );
                if ui
                    .add_enabled(!p.query.is_empty(), egui::Button::new(tr("查找")))
                    .clicked()
                {
                    step = Some((
                        "fields.find",
                        json!({"sheet":self.sheet,"name":p.name,"query":p.query}),
                    ));
                }
            });
            if let Some((_, out)) = p.results.as_ref().filter(|(r, _)| *r == rev)
                && let Some(matches) = out["matches"].as_array()
            {
                ui.label(message("预览 {} 处修改，可一次撤销", &[&matches.len()]));
                for row in matches.iter().take(20) {
                    let value = fields::text(&row["value"]);
                    let title = row["title"].as_str().unwrap_or_default();
                    let name = row["name"].as_str().unwrap_or_default();
                    ui.add(egui::Label::new(format!("{title} · {name}  {value}")).truncate());
                }
                if ui
                    .add_enabled(!matches.is_empty(), egui::Button::new(tr("全部替换")))
                    .clicked()
                {
                    step = Some((
                        "fields.replace",
                        json!({"sheet":self.sheet,"name":p.name,"query":p.query,"replace":p.next}),
                    ));
                }
            }
        });
        if let Some((id, args)) = step
            && let Some(out) = self.run(id, args)
        {
            match id {
                "formula.trace" => p.trace = Some((rev, out)),
                "fields.find" => p.results = Some((rev, out)),
                _ => {
                    p.results = None;
                    p.trace = None;
                }
            }
        }
        if let Some(topic) = go {
            self.unfold_to(&topic);
            self.jump_to(&topic);
            return None;
        }
        open.then_some(p)
    }
}
