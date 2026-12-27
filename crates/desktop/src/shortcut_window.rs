//! 「快捷键」窗口：整套切换、搜索、按下新键录入、单项恢复（F优71、F优73、F缺18）。

use crate::drag_shortcut_hooks::parse_shortcut_text;
use crate::file_tools::Tool;
use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use egui::{Key, Modifiers};
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct ShortcutForm {
    query: String,
    /// 正在等用户按新键的命令。
    recording: Option<String>,
    /// 要存成的名字。
    name: String,
    note: Option<String>,
}

/// 录下的键写成 `pref.shortcuts` 认的文字；不能当快捷键的返回空。
/// 不带 ⌘、Ctrl、⌥ 的只收功能键，字母和回车留给打字和编辑。
fn key_text(key: Key, modifiers: Modifiers) -> Option<String> {
    let held = modifiers.command || modifiers.ctrl || modifiers.alt;
    let function = key.name().len() > 1 && key.name().starts_with('F');
    let special = matches!(
        key,
        Key::Insert | Key::Home | Key::End | Key::PageUp | Key::PageDown
    );
    if !held && !function && !special {
        return None;
    }
    let mut out = String::new();
    // Windows 和 Linux 上 Ctrl 就是主修饰键，两个标记会同时亮。
    if modifiers.command {
        out.push_str("Cmd+");
    } else if modifiers.ctrl {
        out.push_str("Ctrl+");
    }
    if modifiers.ctrl && modifiers.mac_cmd {
        out.push_str("Ctrl+");
    }
    if modifiers.alt {
        out.push_str("Alt+");
    }
    if modifiers.shift {
        out.push_str("Shift+");
    }
    [key.name(), key.symbol_or_name()]
        .into_iter()
        .map(|name| format!("{out}{name}"))
        .find(|text| parse_shortcut_text(text).is_some_and(|(_, k)| k == key))
}

impl App {
    pub(crate) fn open_shortcuts(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::Shortcuts(ShortcutForm::default()));
    }

    /// 菜单里能改键的项：命令、显示名、现在的键。
    fn shortcut_rows(&self, ctx: &egui::Context) -> Vec<(String, String, String)> {
        let mut rows: Vec<(String, String, String)> = Vec::new();
        for menu in self.menus() {
            for entry in menu.entries() {
                let Some(id) = crate::menu::shortcut_id(&entry.action) else {
                    continue;
                };
                let keys = entry.shortcut.map(|s| ctx.format_shortcut(&s.egui()));
                let keys = keys.unwrap_or_default();
                match rows.iter_mut().find(|r| r.0 == id) {
                    Some(row) if row.2.is_empty() => row.2 = keys,
                    Some(_) => {}
                    None => {
                        let label = entry.label.trim_end_matches('…').to_owned();
                        rows.push((id.to_owned(), label, keys));
                    }
                }
            }
        }
        rows
    }

    fn record_key(
        &mut self,
        ctx: &egui::Context,
        form: &mut ShortcutForm,
        rows: &[(String, String, String)],
    ) {
        let Some(id) = form.recording.clone() else {
            return;
        };
        let pressed = ctx.input_mut(|i| {
            let hit = i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                // 这三组键被窗口框架换成了剪贴板事件。
                egui::Event::Copy => Some((Key::C, Modifiers::COMMAND)),
                egui::Event::Cut => Some((Key::X, Modifiers::COMMAND)),
                egui::Event::Paste(_) => Some((Key::V, Modifiers::COMMAND)),
                _ => None,
            });
            if hit.is_some() {
                i.events.clear();
            }
            hit
        });
        let Some((key, modifiers)) = pressed else {
            return;
        };
        form.recording = None;
        if key == Key::Escape {
            return;
        }
        let Some(keys) = key_text(key, modifiers) else {
            form.note = Some(tr("这个键留给打字和编辑，请加上 Ctrl、⌘ 或 Alt").into());
            return;
        };
        let args = json!({ "action": "set", "command": id, "shortcut": keys });
        let Some(result) = self.run("pref.shortcuts", args) else {
            form.note = self.status.clone();
            return;
        };
        // 被占用的原主按菜单上的名字说。
        let taken = result["conflicts"].as_array().into_iter().flatten();
        let taken = taken
            .filter_map(Value::as_str)
            .find_map(|c| rows.iter().find(|r| r.0 == c));
        form.note = taken.map(|row| message("这个键原来是「{}」的，现在归这一项", &[&row.1]));
    }
}

impl App {
    pub(crate) fn shortcut_window(
        &mut self,
        ctx: &egui::Context,
        mut form: ShortcutForm,
    ) -> Option<ShortcutForm> {
        let rows = self.shortcut_rows(ctx);
        let recording = form.recording.is_some();
        self.record_key(ctx, &mut form, &rows);
        let list = json!({ "action": "list" });
        let sets = self.run("pref.shortcutSets", list).unwrap_or_default();
        let mut step: Option<(&'static str, Value)> = None;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("shortcuts")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(260., 480.));
            ui.heading(tr("快捷键"));
            self.shortcut_sets(ui, &mut form, &sets, &mut step);
            ui.add_space(theme::GRID);
            let hint = tr("搜索名称、命令或快捷键");
            ui.add(egui::TextEdit::singleline(&mut form.query).hint_text(hint));
            if let Some(note) = &form.note {
                ui.weak(note);
            }
            let room = (ctx.content_rect().height() - 255.0).clamp(40.0, 340.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| self.shortcut_list(ui, &mut form, &rows, &mut step));
            ui.add_space(theme::GRID);
            close = ui.button(tr("关闭")).clicked();
        });
        if let Some((id, args)) = step {
            form.note = match self.run(id, args) {
                None => self.status.clone(),
                Some(result) => result["skipped"]
                    .as_array()
                    .filter(|items| !items.is_empty())
                    .map(|items| message("已跳过 {} 项无效快捷键", &[&items.len()])),
            };
        }
        // 正在录键时，Esc 是取消录入，不关窗口。
        let leave = close || (response.should_close() && !recording && form.recording.is_none());
        (!leave).then_some(form)
    }

    fn shortcut_sets(
        &mut self,
        ui: &mut egui::Ui,
        form: &mut ShortcutForm,
        sets: &Value,
        step: &mut Option<(&'static str, Value)>,
    ) {
        const ID: &str = "pref.shortcutSets";
        let all = sets["sets"].as_array().cloned().unwrap_or_default();
        let current = sets["current"].as_str();
        let title = |set: &Value| {
            let raw = set["title"].as_str().unwrap_or_default().to_owned();
            match set["id"].as_str() {
                Some("default") => tr("默认（Xmind 习惯）").to_owned(),
                Some("freeplane") => tr("Freeplane、FreeMind 习惯").to_owned(),
                Some("mindmanager") => tr("MindManager 习惯").to_owned(),
                _ if raw == "切换前的快捷键" => tr("切换前的快捷键").to_owned(),
                _ => raw,
            }
        };
        let now = all.iter().find(|s| s["id"].as_str() == current);
        let shown = now.map_or_else(|| tr("自己改过的").to_owned(), title);
        ui.horizontal(|ui| {
            egui::ComboBox::from_label(tr("整套切换"))
                .selected_text(shown)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for set in &all {
                        let picked = set["id"].as_str() == current;
                        if ui.selectable_label(picked, title(set)).clicked() && !picked {
                            *step = Some((ID, json!({ "action": "apply", "name": set["id"] })));
                        }
                    }
                });
            let own = now.filter(|s| s["builtIn"] == json!(false));
            if let Some(own) = own
                && ui.button(tr("删除")).clicked()
            {
                *step = Some((ID, json!({ "action": "delete", "name": own["id"] })));
            }
        });
        ui.horizontal_wrapped(|ui| {
            let hint = tr("起个名字，存成一套");
            let edit = egui::TextEdit::singleline(&mut form.name).hint_text(hint);
            ui.add(edit.desired_width(160.0));
            let named = !form.name.trim().is_empty();
            if ui
                .add_enabled(named, egui::Button::new(tr("保存")))
                .clicked()
            {
                *step = Some((ID, json!({ "action": "save", "name": form.name.trim() })));
                form.name.clear();
            }
            if ui.button(tr("导出…")).clicked()
                && let Some(path) = self.dialogs.save(tr("快捷键"), "json")
            {
                let path = path.display().to_string();
                *step = Some((
                    ID,
                    json!({ "action": "export", "path": path, "overwrite": true }),
                ));
            }
            if ui.button(tr("导入…")).clicked()
                && let Some(path) = self.dialogs.open_file(tr("快捷键"), &["json"])
            {
                let path = path.display().to_string();
                *step = Some((ID, json!({ "action": "import", "path": path })));
            }
        });
    }
}

impl App {
    fn shortcut_list(
        &self,
        ui: &mut egui::Ui,
        form: &mut ShortcutForm,
        rows: &[(String, String, String)],
        step: &mut Option<(&'static str, Value)>,
    ) {
        let custom = self.session.preference_value("customShortcuts");
        let query = form.query.trim().to_lowercase();
        let hit = |text: &String| text.to_lowercase().contains(&query);
        let mut found = false;
        for (id, label, keys) in rows {
            if ![id, label, keys].into_iter().any(hit) {
                continue;
            }
            found = true;
            ui.horizontal(|ui| {
                ui.label(label);
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    let recording = form.recording.as_ref() == Some(id);
                    let face = match (recording, keys.is_empty()) {
                        (true, _) => tr("请按新键…"),
                        (_, true) => tr("无"),
                        _ => keys.as_str(),
                    };
                    let button = ui.add(egui::Button::new(face).selected(recording));
                    let spoken = format!("{label}：{face}");
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken)
                    });
                    if button.clicked() {
                        form.recording = (!recording).then(|| id.clone());
                        form.note = None;
                        // 不让搜索框接着收字。
                        button.surrender_focus();
                    }
                    if custom.is_some_and(|c| c.get(id).is_some()) {
                        let reset = ui.button(tr("恢复默认"));
                        let spoken = format!("{} {label}", tr("恢复默认"));
                        reset.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken)
                        });
                        if reset.clicked() {
                            let args = json!({ "action": "reset", "command": id });
                            *step = Some(("pref.shortcuts", args));
                        }
                    }
                });
            });
        }
        if !found {
            ui.label(tr("无匹配结果"));
        }
    }
}
