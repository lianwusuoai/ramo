//! 查找栏保留当前预览和一页结果。查找顺序、匹配条件和实际替换都由引擎负责。

use crate::App;
use crate::i18n::{message, tr};
use eframe::egui;
use mm_format_xmind::Access;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Search {
    pub(super) focus: bool,
    text: String,
    replacement: String,
    case_sensitive: bool,
    exact: bool,
    notes: bool,
    more: bool,
    accents: bool,
    spaces: bool,
    word: bool,
    preserve: bool,
    unfinished: bool,
    branch: Option<String>,
    rows: Option<Vec<Value>>,
    versions: Vec<(String, u64)>,
    offset: usize,
    hide_sheet: bool,
    hide_map: bool,
    confirm: bool,
    jump: Option<String>,
    hit: Option<Hit>,
}

struct Hit {
    id: String,
    revision: u64,
    index: usize,
    count: usize,
    preview: String,
    protected: bool,
}

fn skipped_notes(result: &Value) -> String {
    match result["skippedNotes"].as_u64() {
        Some(n) if n > 0 => message("  已跳过 {n} 条没有纯文本的笔记", &[&n]),
        _ => String::new(),
    }
}

impl Search {
    fn args(&self) -> Value {
        let mut args = json!({
            "text": self.text,
            "caseSensitive": self.case_sensitive,
            "exact": self.exact,
            "includeNotes": self.notes,
            "ignoreAccents":self.accents,"ignoreCjkSpaces":self.spaces,
            "wholeWord":self.word,"preserveStyles":self.preserve,"unfinished":self.unfinished
        });
        if let Some(id) = &self.branch {
            args["branch"] = json!(id);
        }
        args
    }

    fn find(&mut self, app: &mut App, mut index: usize) {
        self.jump = None;
        self.hit = None;
        let mut args = self.args();
        args["occurrence"] = json!(index);
        let Some(mut result) = app.run("doc.search", args.clone()) else {
            return;
        };
        let count = result["count"].as_u64().unwrap_or_default() as usize;
        let skipped = skipped_notes(&result);
        if count == 0 {
            app.status = Some(message("没有找到「{}」{skipped}", &[&self.text, &skipped]));
            return;
        }
        // 替换掉最后一处后，回到开头。
        if index >= count {
            index = 0;
            args["occurrence"] = json!(0);
            let Some(first) = app.run("doc.search", args) else {
                return;
            };
            result = first;
        }
        if !skipped.is_empty() {
            app.status = Some(skipped);
        }
        let row = &result["match"];
        let Some(id) = row["id"].as_str() else { return };
        if let Some(sheet) = app
            .session
            .doc()
            .sheets()
            .iter()
            .position(|s| row["sheet"] == s.id)
        {
            app.switch_sheet(sheet);
        }
        app.layout_stamp = None;
        app.center_root = false;
        app.reveal = Some(id.into());
        app.select_one(Some(id.into()));
        let kind = if row["field"] == "note" {
            tr("笔记")
        } else {
            tr("标题")
        };
        let part = |name: &str| row[name].as_str().unwrap_or_default();
        self.hit = Some(Hit {
            id: id.into(),
            revision: app.session.doc().revision(),
            index,
            count,
            preview: format!(
                "{kind}  {}【{}】{}",
                part("before"),
                part("matched"),
                part("after")
            )
            .replace(['\r', '\n'], " "),
            protected: row["protected"] == true,
        });
    }

    fn replace(&mut self, app: &mut App, all: bool) {
        let mut args = self.args();
        args["replacement"] = json!(self.replacement);
        let index = self.hit.as_ref().map_or(0, |hit| hit.index);
        if all {
            args["all"] = json!(true);
        } else {
            args["occurrence"] = json!(index);
        }
        let Some(result) = app.run("edit.findReplace", args) else {
            return;
        };
        let replaced = result["replaced"].as_u64().unwrap_or_default();
        self.clear();
        if let Some(next) = result["nextOccurrence"].as_u64() {
            self.find(app, next as usize);
        }
        app.status = Some(message(
            "已替换 {replaced} 处{}",
            &[&replaced, &skipped_notes(&result)],
        ));
    }
}

impl App {
    pub(super) fn close_search_preview(&mut self) {
        self.layout_stamp = None;
        let mut cursor = self.selected_key();
        let mut visible = None;
        while let Some(parent) = cursor.and_then(|k| self.session.doc().topic(k)?.parent()) {
            if self.session.doc().topic(parent).is_some_and(|n| n.folded) && self.foldable(parent) {
                visible = Some(parent);
            }
            cursor = Some(parent);
        }
        if let Some(id) = visible.and_then(|k| self.id_of(k)) {
            self.select_one(Some(id.clone()));
            self.reveal = Some(id);
        }
    }
    pub(super) fn search_bar(&mut self, ui: &mut egui::Ui) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        let previous_target = search.target().map(str::to_owned);
        if search.rows.is_some()
            && !self
                .session
                .tabs()
                .map(|tab| {
                    let doc = tab.doc();
                    (
                        doc.sheets().first().map_or("", |s| s.id.as_str()),
                        doc.revision(),
                    )
                })
                .eq(search.versions.iter().map(|(id, rev)| (id.as_str(), *rev)))
        {
            search.clear();
        }
        if search
            .hit
            .as_ref()
            .is_some_and(|h| h.revision != self.session.doc().revision())
        {
            search.clear();
        }
        let mut close = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut next = false;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(tr("查找"));
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut search.text)
                        .desired_width(220.0)
                        .hint_text(tr("在所有画布中查找")),
                )
                .labelled_by(label.id);
            if search.focus {
                input.request_focus();
                search.focus = false;
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            next = ui.button(tr("下一个")).clicked() || enter;
            if next {
                input.request_focus();
            }
            let case = ui.checkbox(&mut search.case_sensitive, tr("区分大小写"));
            let exact = ui
                .checkbox(&mut search.exact, tr("精确匹配"))
                .on_hover_text(tr("只匹配整个标题或整条笔记"));
            let notes = ui
                .checkbox(&mut search.notes, tr("包含笔记"))
                .on_hover_text(tr("仅搜索笔记的纯文本内容"));
            if input.changed() || case.changed() || exact.changed() || notes.changed() {
                search.clear();
            }
            if ui.toggle_value(&mut search.more, tr("更多选项")).changed() && !search.more {
                search.clear();
                search.branch = None;
                search.unfinished = false;
                search.preserve = false;
                search.word = false;
                search.spaces = false;
                search.accents = false;
            }
            close |= ui.button(tr("关闭")).clicked();
        });
        if close {
            self.close_search_preview();
            return;
        }
        if search.more {
            search.options(ui, self);
        }
        if next && !search.text.is_empty() {
            let index = search.hit.as_ref().map_or(0, |h| (h.index + 1) % h.count);
            search.find(self, index);
        }
        let editable = matches!(self.session.access(), Access::Editable);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(tr("换成"));
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut search.replacement)
                        .desired_width(220.0)
                        .hint_text(tr("留空即删除匹配文字")),
                )
                .labelled_by(label.id);
            if input.changed() {
                search.confirm = false;
            }
            let single = editable && search.hit.as_ref().is_some_and(|h| !h.protected);
            if ui
                .add_enabled(single, egui::Button::new(tr("替换")))
                .clicked()
                || (single && input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                search.replace(self, false);
            }
            if ui
                .add_enabled(
                    editable && !search.text.is_empty(),
                    egui::Button::new(tr("全部替换")),
                )
                .on_hover_text(tr("替换所有画布中的匹配，一次撤销"))
                .clicked()
            {
                search.replace(self, true);
            }
            if let Some(hit) = &search.hit {
                ui.label(format!("{} / {}", hit.index + 1, hit.count));
                if hit.protected {
                    ui.label(tr("富文本只可查找"));
                }
                ui.add(egui::Label::new(&hit.preview).truncate());
            }
        });
        if search.more {
            search.results(ui, self);
        }
        if previous_target.as_deref() != search.target() {
            self.layout_stamp = None;
        }
        self.search = Some(search);
    }
}

const PAGE: usize = 100;
impl Search {
    pub(super) fn target(&self) -> Option<&str> {
        self.hit
            .as_ref()
            .map(|h| h.id.as_str())
            .or(self.jump.as_deref())
    }

    fn clear(&mut self) {
        self.hit = None;
        self.jump = None;
        self.rows = None;
        self.confirm = false;
    }

    fn options(&mut self, ui: &mut egui::Ui, app: &mut App) {
        ui.horizontal_wrapped(|ui| {
            let mut changed = ui.checkbox(&mut self.accents, tr("忽略重音")).changed();
            changed |= ui
                .checkbox(&mut self.spaces, tr("忽略中日韩文字间空格"))
                .changed();
            changed |= ui.checkbox(&mut self.word, tr("整词")).changed();
            changed |= ui
                .checkbox(&mut self.unfinished, tr("仅未完成任务"))
                .changed();
            changed |= ui
                .checkbox(&mut self.preserve, tr("保留标题格式替换"))
                .changed();
            let mut branch = self.branch.is_some();
            if ui
                .add_enabled(
                    branch || app.selected_id().is_some(),
                    egui::Checkbox::new(&mut branch, tr("仅当前分支")),
                )
                .changed()
            {
                self.branch = if branch { app.selected_id() } else { None };
                changed = true;
            }
            if changed {
                self.clear();
                app.layout_stamp = None;
            }
            if let Some(t) = self
                .branch
                .as_deref()
                .and_then(|id| app.session.doc().find(id))
                .and_then(|k| app.session.doc().topic(k))
            {
                ui.label(t.title_str().chars().take(24).collect::<String>());
            }
            if ui
                .add_enabled(
                    !self.text.is_empty() || self.unfinished,
                    egui::Button::new(tr("查找结果")),
                )
                .clicked()
            {
                self.list(app, 0);
            }
        });
    }

    fn list(&mut self, app: &mut App, offset: usize) {
        let mut args = self.args();
        args["allTabs"] = json!(self.branch.is_none());
        args["limit"] = json!(PAGE + 1);
        args["offset"] = json!(offset);
        self.offset = offset;
        self.confirm = false;
        self.versions = app
            .session
            .tabs()
            .map(|tab| {
                let doc = tab.doc();
                (
                    doc.sheets()
                        .first()
                        .map_or_else(String::new, |s| s.id.clone()),
                    doc.revision(),
                )
            })
            .collect();
        self.rows = app.run("doc.search", args).and_then(|v| {
            if let Value::Array(a) = v {
                Some(a)
            } else {
                None
            }
        });
    }

    fn results(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let Some(rows) = &self.rows else {
            return;
        };
        let mut page = None;
        let mut picked = None;
        let mut replace = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(if self.branch.is_some() {
                tr("分支")
            } else {
                tr("所有打开的导图")
            });
            if rows.is_empty() {
                ui.label(tr("无匹配结果"));
            }
            if self.branch.is_none() {
                let mut map = !self.hide_map;
                ui.checkbox(&mut map, tr("导图"));
                self.hide_map = !map;
            }
            let mut sheet = !self.hide_sheet;
            ui.checkbox(&mut sheet, tr("画布"));
            self.hide_sheet = !sheet;
            if self.offset > 0 && ui.button("‹").clicked() {
                page = Some(self.offset.saturating_sub(PAGE));
            }
            if rows.len() > PAGE && ui.button("›").clicked() {
                page = Some(self.offset + PAGE);
            }
            if !self.text.is_empty()
                && self.branch.is_none()
                && !rows.is_empty()
                && app.session.tabs().count() > 1
            {
                if self.confirm {
                    ui.label(tr("每份导图分别撤销"));
                    replace = ui.button(tr("确认")).clicked();
                    if ui.button(tr("取消")).clicked() {
                        self.confirm = false;
                    }
                } else if ui.button(tr("替换所有打开的导图")).clicked() {
                    self.confirm = true;
                }
            }
        });
        egui::ScrollArea::both()
            .id_salt("search_rows")
            .max_height(148.)
            .show(ui, |ui| {
                egui::Grid::new("hit_table").striped(true).show(ui, |ui| {
                    for (i, row) in rows.iter().take(PAGE).enumerate() {
                        let tab = row["tab"]
                            .as_u64()
                            .map_or(app.session.tab_index(), |n| n as usize);
                        ui.label((self.offset + i + 1).to_string());
                        if !self.hide_map && self.branch.is_none() {
                            ui.label(format!(
                                "{} · {}",
                                tab + 1,
                                row["map"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .chars()
                                    .take(18)
                                    .collect::<String>()
                            ));
                        }
                        if !self.hide_sheet {
                            let name = row["page"]
                                .as_str()
                                .or_else(|| {
                                    app.session
                                        .doc()
                                        .sheets()
                                        .iter()
                                        .find(|s| s.id == row["sheet"])
                                        .and_then(|s| s.title.as_deref())
                                })
                                .unwrap_or_default();
                            ui.label(name.chars().take(20).collect::<String>());
                        }
                        let title = row["title"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| tr("主题"));
                        if ui
                            .link(title.chars().take(64).collect::<String>())
                            .clicked()
                        {
                            picked = Some((tab, row.clone()));
                        }
                        ui.end_row();
                    }
                });
            });
        if let Some(offset) = page {
            self.list(app, offset);
        }
        if replace {
            self.replace_tabs(app);
        }
        if let Some((tab, row)) = picked {
            if tab != app.session.tab_index()
                && app
                    .run("file.newTab", json!({"activateIndex":tab}))
                    .is_none()
            {
                self.clear();
                return;
            }
            let Some(id) = row["id"].as_str() else {
                return;
            };
            if let Some(key) = app.session.doc().find(id)
                && let Some(sheet) = app.session.doc().sheet_of(key)
                && app.session.doc().sheets()[sheet].id == row["sheet"]
            {
                app.switch_sheet(sheet);
                app.select_one(Some(id.into()));
                app.reveal = Some(id.into());
                app.center_root = false;
                app.layout_stamp = None;
                self.hit = None;
                self.jump = Some(id.into());
                self.confirm = false;
            } else {
                self.list(app, 0);
            }
        }
    }

    fn replace_tabs(&mut self, app: &mut App) {
        let original = app.session.tab_index();
        let mut args = self.args();
        args["all"] = json!(true);
        args["replacement"] = json!(self.replacement);
        let mut replaced = 0;
        let mut failed = Vec::new();
        for tab in 0..app.session.tabs().count() {
            if app
                .run("file.newTab", json!({"activateIndex":tab}))
                .is_some()
                && let Some(done) = app.run("edit.findReplace", args.clone())
            {
                replaced += done["replaced"].as_u64().unwrap_or(0);
            } else {
                failed.push((tab + 1).to_string());
            }
        }
        app.run("file.newTab", json!({"activateIndex":original}));
        self.clear();
        let error = if failed.is_empty() {
            String::new()
        } else {
            message(" 未替换的标签页 {}", &[&failed.join(", ")])
        };
        app.status = Some(message("已替换 {replaced} 处{}", &[&replaced, &error]));
    }
}

/// 只为这一次预览展开祖先，不写文档，关闭查找时自然恢复。
pub(super) fn preview(
    app: &App,
    shown: Option<std::sync::Arc<mm_session::commands::Shown>>,
) -> Option<std::sync::Arc<mm_session::commands::Shown>> {
    let doc = app.session.doc();
    let Some(key) = app
        .search
        .as_ref()
        .and_then(Search::target)
        .and_then(|id| doc.find(id))
        .filter(|k| doc.sheet_of(*k) == Some(app.sheet))
    else {
        return shown;
    };
    let mut cursor = doc.topic(key).and_then(|n| n.parent());
    let mut open = std::collections::HashSet::new();
    while let Some(k) = cursor {
        let Some(parent) = doc.topic(k) else {
            break;
        };
        if parent.folded {
            open.insert(k);
        }
        cursor = parent.parent();
    }
    if open.is_empty() || shown.as_ref().is_some_and(|s| open.is_subset(&s.open)) {
        return shown;
    }
    let mut view = shown.map_or_else(
        || mm_session::commands::Shown {
            kept: doc.walk(doc.sheets()[app.sheet].root).collect(),
            ..Default::default()
        },
        |s| s.with(doc, &[key]),
    );
    view.open.extend(open);
    Some(std::sync::Arc::new(view))
}
