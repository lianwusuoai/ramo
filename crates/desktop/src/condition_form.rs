//! 组条件的几行控件，规则窗口和过滤面板共用。条件怎样判断在 `mm-style`，这里只管填写和念出来。

use crate::i18n::{message, tr};
use crate::panel;
use eframe::egui;
use mm_layout::conditions::{self, CONDITIONS, Wants};
use serde_json::{Value, json};

/// 条件在界面上的说法；`{}` 是要填的值。
pub(crate) fn condition_name(id: &str) -> &'static str {
    match id {
        "titleContains" => tr("标题包含 {}"),
        "titleIs" => tr("标题是 {}"),
        "textContains" => tr("标题、标签或笔记里有 {}"),
        "notesContain" => tr("笔记里有 {}"),
        "label" => tr("有标签 {}"),
        "labelIn" => tr("标签属于分类 {}"),
        "hasLabel" => tr("有标签"),
        "marker" => tr("有标记 {}"),
        "hasMarker" => tr("有标记"),
        "assignee" => tr("负责人是 {}"),
        "hasAssignee" => tr("有负责人"),
        "hasTask" => tr("是任务"),
        "done" => tr("任务已完成"),
        "notDone" => tr("任务未完成"),
        "cancelled" => tr("任务已取消"),
        "overdue" => tr("任务已逾期"),
        "dueWithin" => tr("{} 天内到期"),
        "dueBefore" => tr("到期早于 {}"),
        "dueAfter" => tr("到期晚于 {}"),
        "startBefore" => tr("开始早于 {}"),
        "startAfter" => tr("开始晚于 {}"),
        "progressBelow" => tr("进度低于 {}%"),
        "priorityAtMost" => tr("优先级为 {} 或更高"),
        "costOver" => tr("花费超过 {}"),
        "hoursOver" => tr("工时超过 {}"),
        "level" => tr("第 {} 层主题"),
        "levelAtMost" => tr("前 {} 层主题"),
        "field" => tr("填了属性"),
        "fieldIs" => tr("属性等于 {}"),
        "fieldContains" => tr("属性包含 {}"),
        "fieldOver" => tr("属性大于 {}"),
        "fieldBelow" => tr("属性小于 {}"),
        "fieldBefore" => tr("属性日期早于 {}"),
        "fieldAfter" => tr("属性日期晚于 {}"),
        "hasNotes" => tr("有笔记"),
        "hasLink" => tr("有链接"),
        "hasImage" => tr("有图片"),
        "leaf" => tr("没有下级"),
        "changedWithin" => tr("{} 天内改过"),
        "createdWithin" => tr("{} 天内新建"),
        // 更新的版本写的条件。
        _ => tr("看不懂的条件"),
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string().trim_end_matches(".0").to_owned(),
        _ => String::new(),
    }
}

/// 把条件念成一句话。
pub(crate) fn told(rule: &Value) -> String {
    // 套得太深的只念到这里，条件本身照常生效。
    tell(rule.get("if").unwrap_or(rule), 6)
}

fn tell(rule: &Value, depth: usize) -> String {
    if depth == 0 {
        return "…".into();
    }
    let list = |items: &Value, word: &str| -> String {
        let parts: Vec<String> = items
            .as_array()
            .into_iter()
            .flatten()
            .map(|part| tell(part, depth - 1))
            .collect();
        parts.join(&format!(" {word} "))
    };
    if let Some(inner) = rule.get("not").filter(|n| !n.is_boolean()) {
        return message("不符合「{}」", &[&tell(inner, depth - 1)]);
    }
    if rule.is_array() {
        return list(rule, tr("并且"));
    }
    if let Some(items) = rule.get("all") {
        return list(items, tr("并且"));
    }
    if let Some(items) = rule.get("any") {
        return list(items, tr("或者"));
    }
    let id = rule["when"].as_str().unwrap_or_default();
    let value = plain(&rule["value"]);
    let mut text = match (id, value.as_str()) {
        ("changedWithin", "1") => tr("过去 24 小时内改过").to_owned(),
        ("createdWithin", "1") => tr("过去 24 小时内新建").to_owned(),
        ("dueWithin", "1") => tr("一天内到期").to_owned(),
        _ => condition_name(id).replacen("{}", &value, 1),
    };
    if let Some(name) = rule["name"].as_str().filter(|n| !n.is_empty()) {
        text = format!("{name}  {text}");
    }
    if rule["not"] == true {
        text = message("不符合「{}」", &[&text]);
    }
    text
}

#[derive(Clone)]
pub(crate) struct Row {
    when: &'static str,
    name: String,
    value: String,
    not: bool,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            when: CONDITIONS[0].0,
            name: String::new(),
            value: String::new(),
            not: false,
        }
    }
}

impl Row {
    fn wants(&self) -> Wants {
        conditions::wants(self.when).unwrap_or(Wants::Nothing)
    }

    fn write(&self) -> Value {
        let mut out = json!({"when": self.when});
        if self.wants().named() {
            out["name"] = json!(self.name.trim());
        }
        let value = self.value.trim();
        match (self.wants().value(), value.parse::<f64>()) {
            (Wants::Nothing, _) => {}
            (Wants::Number, Ok(number)) if number.is_finite() => out["value"] = json!(number),
            _ => out["value"] = json!(value),
        }
        if self.not {
            out["not"] = json!(true);
        }
        out
    }

    /// 要填的都填了。
    fn ready(&self) -> bool {
        (self.wants().value() == Wants::Nothing || !self.value.trim().is_empty())
            && (!self.wants().named() || !self.name.trim().is_empty())
    }

    fn read(rule: &Value) -> Option<Self> {
        let id = rule["when"].as_str()?;
        Some(Self {
            when: CONDITIONS.iter().find(|(c, _)| *c == id)?.0,
            name: plain(&rule["name"]),
            value: plain(&rule["value"]),
            not: rule["not"] == true,
        })
    }

    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let said = |id: &str| condition_name(id).replacen("{}", "…", 1);
        let label = ui.label(tr("条件"));
        egui::ComboBox::from_id_salt("condition-kind")
            .selected_text(said(self.when))
            .width(ui.available_width().min(240.0))
            .truncate()
            .height(320.0)
            .show_ui(ui, |ui| {
                for (id, _) in CONDITIONS {
                    if ui.selectable_label(self.when == *id, said(id)).clicked() {
                        self.when = id;
                        self.value.clear();
                        changed = true;
                    }
                }
            })
            .response
            .labelled_by(label.id);
        let wants = self.wants();
        if wants.named() {
            changed |= ui
                .add(egui::TextEdit::singleline(&mut self.name).hint_text(tr("属性名")))
                .changed();
        }
        if self.when == "marker" {
            egui::ScrollArea::vertical()
                .id_salt("markers")
                .max_height(96.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                        for (_, items) in mm_session::commands::marker_groups() {
                            for item in items {
                                if panel::marker_button(ui, item, self.value == *item).clicked() {
                                    self.value = item.to_string();
                                    changed = true;
                                }
                            }
                        }
                    });
                });
        } else if wants.value() != Wants::Nothing {
            let hint = match wants.value() {
                Wants::Number => tr("填数字"),
                Wants::Date => tr("填日期，如 2026-12-27 或 +7"),
                _ => tr("填文字"),
            };
            changed |= ui
                .add(egui::TextEdit::singleline(&mut self.value).hint_text(hint))
                .changed();
        }
        changed
    }
}

/// 几行条件，之间要么全是「并且」，要么全是「或者」。更复杂的套法走命令。
#[derive(Clone)]
pub(crate) struct ConditionForm {
    rows: Vec<Row>,
    any: bool,
}

impl Default for ConditionForm {
    fn default() -> Self {
        Self {
            rows: vec![Row::default()],
            any: false,
        }
    }
}

impl ConditionForm {
    /// 填好的条件。没填完的行先不算，一行都没有时返回 `None`。
    pub fn ready(&self) -> Option<Value> {
        self.join(|row| row.ready())
    }

    /// 全部条件，没填的也带上，好让引擎说清楚缺什么。
    pub fn whole(&self) -> Option<Value> {
        self.join(|_| true)
    }

    fn join(&self, keep: impl Fn(&Row) -> bool) -> Option<Value> {
        let mut rows: Vec<Value> = self
            .rows
            .iter()
            .filter(|r| keep(r))
            .map(Row::write)
            .collect();
        match rows.len() {
            0 => None,
            1 => rows.pop(),
            _ => Some(json!({ if self.any { "any" } else { "all" }: rows })),
        }
    }

    /// 有没有这一个条件。
    pub fn has(&self, leaf: &Value) -> bool {
        self.rows.iter().any(|r| r.write() == *leaf)
    }

    /// 有就去掉，没有就加上。没填完的行顺手清掉。
    pub fn toggle(&mut self, leaf: &Value) {
        let had = self.has(leaf);
        self.rows.retain(|r| r.ready() && r.write() != *leaf);
        if !had {
            self.rows.extend(Row::read(leaf));
        }
        if self.rows.is_empty() {
            self.rows.push(Row::default());
        }
    }

    /// 只读得出这几行控件表达得了的条件。
    pub fn read(rule: &Value) -> Option<Self> {
        let (list, any) = match (rule["all"].as_array(), rule["any"].as_array()) {
            (Some(list), _) => (list.clone(), false),
            (_, Some(list)) => (list.clone(), true),
            _ => (vec![rule.clone()], false),
        };
        let rows = list.iter().map(Row::read).collect::<Option<Vec<_>>>()?;
        (!rows.is_empty()).then_some(Self { rows, any })
    }

    /// 画出全部条件行，返回这一帧有没有改动。
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let mut drop = None;
        let many = self.rows.len() > 1;
        for (i, row) in self.rows.iter_mut().enumerate() {
            ui.push_id(("condition", i), |ui| {
                changed |= row.show(ui);
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut row.not, tr("反过来")).changed();
                    if many && ui.small_button(tr("去掉这个条件")).clicked() {
                        drop = Some(i);
                    }
                });
            });
            ui.add_space(4.0);
        }
        if let Some(i) = drop {
            self.rows.remove(i);
            changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("再加一个条件")).clicked() {
                self.rows.push(Row::default());
                changed = true;
            }
            if many {
                for (any, name) in [(false, tr("都要符合")), (true, tr("符合一个就行"))] {
                    changed |= ui.radio_value(&mut self.any, any, name).changed();
                }
            }
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_condition_has_its_own_name() {
        let mut names: Vec<&str> = CONDITIONS
            .iter()
            .map(|(id, _)| condition_name(id))
            .collect();
        assert!(!names.contains(&condition_name("更新版本的条件")));
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CONDITIONS.len());
        for (id, wants) in CONDITIONS {
            let blank = condition_name(id).contains("{}");
            assert_eq!(blank, wants.value() != Wants::Nothing, "{id}");
        }
    }

    #[test]
    fn rows_survive_writing_and_reading() {
        for rule in [
            json!({"when": "label", "value": "急"}),
            json!({"any": [
                {"when": "level", "value": 2.0},
                {"when": "fieldOver", "name": "预算", "value": 3.0, "not": true},
            ]}),
        ] {
            let form = ConditionForm::read(&rule).unwrap();
            assert_eq!(form.ready().unwrap(), rule);
        }
        assert!(ConditionForm::read(&json!({"all": [{"any": []}]})).is_none());
        assert!(ConditionForm::default().ready().is_none(), "没填完不算");
        let (a, b) = (
            json!({"when": "label", "value": "急"}),
            json!({"when": "done"}),
        );
        let mut form = ConditionForm::default();
        form.toggle(&a);
        assert_eq!(form.ready().unwrap(), a);
        form.toggle(&b);
        assert!(form.has(&a) && form.has(&b));
        form.toggle(&a);
        form.toggle(&b);
        assert!(form.ready().is_none(), "都去掉就没有条件了");
    }
}
