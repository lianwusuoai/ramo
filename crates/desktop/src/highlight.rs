//! 高亮来自查询结果，不改文档。切换画布时清除，编辑后按相同条件重新查询。
use crate::App;
use crate::i18n::{message, tr};
use eframe::egui;
use mm_model::TopicKey;
use mm_session::Args;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) struct Highlight {
    command: &'static str,
    value: String,
    sheet: String,
    epoch: u64,
    revision: u64,
    keys: HashSet<TopicKey>,
}

impl App {
    pub(super) fn set_highlight(&mut self, command: &'static str, result: &Value) {
        let doc = self.session.doc();
        self.highlight = result["value"].as_str().map(|value| Highlight {
            command,
            value: value.into(),
            sheet: result["sheet"].as_str().unwrap_or_default().into(),
            epoch: self.epoch,
            revision: doc.revision(),
            keys: result["topics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| doc.find(id.as_str()?))
                .collect(),
        });
    }

    pub(super) fn is_dimmed(&self, key: TopicKey) -> bool {
        if let Some(branch) = &self.focus_branch {
            return !branch.keys.contains(&key);
        }
        self.highlight
            .as_ref()
            .is_some_and(|h| !h.keys.is_empty() && !h.keys.contains(&key))
            || self.filter_dims(key)
    }

    pub(super) fn highlight_bar(&mut self, ui: &mut egui::Ui) {
        let Some(active) = &self.highlight else {
            return;
        };
        let doc = self.session.doc();
        if active.epoch != self.epoch
            || doc
                .sheets()
                .get(self.sheet)
                .is_none_or(|s| s.id != active.sheet)
        {
            self.highlight = None;
            return;
        }
        let command = active.command;
        let (param, kind) = if command == "marker.highlight" {
            ("marker", tr("标记"))
        } else {
            ("label", tr("标签"))
        };
        if doc.revision() != active.revision {
            let mut args = Args::new();
            args.insert("sheet".into(), json!(self.sheet));
            args.insert(param.into(), json!(active.value));
            match self.session.run(command, &args) {
                Ok(result) => self.set_highlight(command, &result),
                Err(_) => self.highlight = None,
            }
        }
        let Some(active) = &self.highlight else {
            return;
        };
        let mut clear = false;
        egui::Panel::top("highlight").show(ui, |ui| {
            ui.horizontal(|ui| {
                clear = ui.button(tr("取消高亮")).clicked();
                ui.label(message("匹配 {} 个主题", &[&active.keys.len()]));
                ui.add(egui::Label::new(format!("{kind}  {}", active.value)).truncate());
            });
        });
        if clear {
            self.run(command, json!({}));
        }
    }

    pub(super) fn highlight_controls(&mut self, ui: &mut egui::Ui) {
        let Some(node) = self
            .selected_key()
            .and_then(|key| self.session.doc().topic(key))
        else {
            return;
        };
        let mut picked = None;
        if let Some(labels) = node.extra.get("labels").and_then(Value::as_array) {
            for label in labels.iter().filter_map(Value::as_str) {
                if ui
                    .button(message("高亮标签 · {label}", &[&label]))
                    .clicked()
                {
                    picked = Some(("label.highlight", json!({"label":label})));
                }
            }
        }
        if let Some(markers) = node.extra.get("markers").and_then(Value::as_array) {
            for marker in markers
                .iter()
                .filter_map(|item| item.get("markerId")?.as_str())
            {
                if ui
                    .button(message("高亮标记 · {marker}", &[&marker]))
                    .clicked()
                {
                    picked = Some(("marker.highlight", json!({"marker":marker})));
                }
            }
        }
        if let Some((id, args)) = picked {
            self.commit_edit();
            self.run(id, args);
        }
    }
}

/// 聚焦只改变阅读状态。每个标签页单独保存第一次进入时的视口和选区。
pub(super) struct Branch {
    root: String,
    revision: u64,
    keys: HashSet<TopicKey>,
    view: crate::View,
    selected: Option<String>,
    multiple: HashSet<TopicKey>,
}
impl App {
    pub(super) fn focused_on(&self, id: &str) -> bool {
        self.focus_branch.as_ref().is_some_and(|b| b.root == id)
    }
    pub(super) fn leave_branch(&mut self) {
        if let Some(b) = self.focus_branch.take() {
            self.view = b.view;
            self.session.sync_zoom(self.view.zoom);
            self.reveal = None;
            self.center_root = false;
            self.select_one(
                b.selected
                    .filter(|id| self.session.doc().find(id).is_some()),
            );
            self.multiple = b
                .multiple
                .into_iter()
                .filter(|&k| self.session.doc().topic(k).is_some())
                .collect();
        }
    }
    pub(super) fn focus_result(&mut self, result: &Value) {
        let Some(id) = result["topic"].as_str() else {
            self.leave_branch();
            return;
        };
        let doc = self.session.doc();
        let keys = result["topics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| doc.find(t.as_str()?))
            .collect();
        let first = self.focus_branch.get_or_insert_with(|| Branch {
            root: String::new(),
            revision: 0,
            keys: HashSet::new(),
            view: self.view,
            selected: self.selected.clone(),
            multiple: self.multiple.clone(),
        });
        first.keys = keys;
        first.root = id.into();
        first.revision = doc.revision();
    }
    pub(super) fn branch_bar(&mut self, ui: &mut egui::Ui) {
        let Some(branch) = &self.focus_branch else {
            return;
        };
        let id = branch.root.clone();
        let doc = self.session.doc();
        let Some(key) = doc
            .find(&id)
            .filter(|k| doc.sheet_of(*k) == Some(self.sheet))
        else {
            self.leave_branch();
            return;
        };
        let title = doc
            .topic(key)
            .map(|t| crate::listed_title(t.title_str()))
            .unwrap_or_default();
        if branch.revision != doc.revision() {
            let mut args = Args::new();
            args.insert("topic".into(), json!(id));
            if let Ok(r) = self.session.run("view.focusBranch", &args) {
                self.focus_result(&r)
            } else {
                self.leave_branch();
                return;
            }
        }
        let mut close = false;
        let mut fit = false;
        egui::Panel::top("focus_branch").show(ui, |ui| {
            ui.horizontal(|ui| {
                close = ui.button(tr("退出聚焦")).on_hover_text("Esc").clicked();
                fit = ui.button(tr("适应选中分支")).clicked();
                ui.add(egui::Label::new(title).truncate());
            });
        });
        if close {
            self.run("view.focusBranch", json!({}));
        } else if fit {
            self.run("view.fitMap", json!({"topic":id}));
        }
    }
}
