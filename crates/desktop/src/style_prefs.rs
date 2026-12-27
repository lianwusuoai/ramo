//! 偏好设置里的「新建导图」一节，以及换风格后「自己改过的样式怎么办」的小窗。

use crate::App;
use crate::i18n::{message, tr, tr_parts};
use eframe::egui;
use mm_session::commands::{PALETTES, SKELETONS};
use serde_json::{Value, json};

/// 换风格后要问的事：几个主题、哪一类样式。
pub(crate) struct Ask {
    topics: u64,
    scope: String,
    sheet: usize,
}

impl Ask {
    /// 命令结果里带着「要问一句」时才有。
    pub(crate) fn from_result(result: &Value, sheet: usize) -> Option<Ask> {
        let own = result.get("ownStyles")?;
        (own["asked"] == true).then(|| Ask {
            topics: own["topics"].as_u64().unwrap_or_default(),
            scope: own["scope"].as_str().unwrap_or("colors").to_string(),
            sheet: result["sheetIndex"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .unwrap_or(sheet),
        })
    }
}

fn combo(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    now: &str,
    list: &[(&str, &str)],
) -> Option<String> {
    let mut picked = None;
    ui.horizontal(|ui| {
        let name = ui.label(label);
        let shown = list
            .iter()
            .find(|(v, _)| *v == now)
            .map_or(now, |(_, n)| *n);
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .width(190.0)
            .show_ui(ui, |ui| {
                for (value, name) in list {
                    if ui.selectable_label(*value == now, *name).clicked() && *value != now {
                        picked = Some((*value).to_string());
                    }
                }
            })
            .response
            .labelled_by(name.id);
    });
    picked
}

/// 「新建导图」一节。
pub(crate) fn preferences(app: &mut App, ui: &mut egui::Ui) -> bool {
    let style = tr("新建导图的风格");
    let font_label = tr("新建导图的中文字体");
    let changing = tr("换风格时，自己改过的样式");
    let show_style = app.matches_setting(
        "pref.lastTheme",
        &[style, tr("沿用上次的风格"), tr("软件默认")],
    ) || app.matches_setting(
        "theme.defaultForNew",
        &[tr("指定风格"), tr("骨架"), tr("配色")],
    );
    let show_font = app.matches_setting("pref.cjkFont", &[font_label, tr("跟随风格")]);
    let show_action = app.matches_setting(
        "pref.themeChangeAction",
        &[changing, tr("每次询问"), tr("保留"), tr("改成新风格")],
    );
    let pref = |app: &App, key: &str| app.session.preference_value(key).cloned();
    if show_style {
        let on = |v: &Value| v["enabled"] == true;
        let last = pref(app, "lastTheme") == Some(Value::Bool(true));
        let fixed = pref(app, "defaultThemeForNew").unwrap_or_default();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(style);
            app.reset_button(ui, "pref.lastTheme", style);
        });
        let now = if last {
            "last"
        } else if on(&fixed) {
            "fixed"
        } else {
            "plain"
        };
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                ("plain", tr("软件默认")),
                ("last", tr("沿用上次的风格")),
                ("fixed", tr("指定风格")),
            ] {
                if ui.selectable_label(now == mode, label).clicked() && now != mode {
                    app.run("pref.lastTheme", json!({"enabled": mode == "last"}));
                    app.run("theme.defaultForNew", json!({"enabled": mode == "fixed"}));
                }
            }
        });
        if now == "fixed" {
            let names: Vec<_> = SKELETONS.iter().map(|s| tr_parts(s.name)).collect();
            let shapes = SKELETONS.iter().zip(&names);
            let shapes: Vec<_> = shapes.map(|(s, n)| (s.id, n.as_str())).collect();
            let colors: Vec<_> = PALETTES.iter().map(|p| (p.id, tr(p.name))).collect();
            for (key, label, list) in [
                ("skeleton", tr("骨架"), shapes),
                ("colorTheme", tr("配色"), colors),
            ] {
                let current = fixed[key].as_str().unwrap_or_default();
                if let Some(value) = combo(ui, key, label, current, &list) {
                    app.run("theme.defaultForNew", json!({"enabled": true, key: value}));
                }
            }
        }
    }
    if show_font {
        let font = pref(app, "cjkFont");
        let font = font.as_ref().and_then(Value::as_str).unwrap_or_default();
        let families = crate::fonts::families();
        let mut fonts = vec![("", tr("跟随风格"))];
        fonts.extend(families.iter().map(|f| (f.as_str(), f.as_str())));
        if let Some(value) = combo(ui, "cjk-font", tr("新建导图的中文字体"), font, &fonts)
        {
            app.run("pref.cjkFont", json!({"font": value}));
        }
        app.reset_button(ui, "pref.cjkFont", font_label);
    }
    if show_action {
        let action = pref(app, "themeChangeAction");
        let action = action.as_ref().and_then(Value::as_str);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(changing);
            app.reset_button(ui, "pref.themeChangeAction", changing);
        });
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                ("keepCustom", tr("保留")),
                ("overwrite", tr("改成新风格")),
                ("ask", tr("每次询问")),
            ] {
                let current = action.unwrap_or("keepCustom") == mode;
                if ui.selectable_label(current, label).clicked() {
                    app.run("pref.themeChangeAction", json!({"action": mode}));
                }
            }
        });
    }
    show_action || show_font || show_style
}

impl App {
    /// 「每次询问」的小窗。返回还要不要继续开着。
    pub(crate) fn own_style_window(&mut self, ctx: &egui::Context, ask: Ask) -> Option<Ask> {
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("own-styles")).show(ctx, |ui| {
            ui.heading(tr("自己改过的样式怎么办？"));
            ui.label(message("有 {} 个主题的样式是单独改过的。", &[&ask.topics]));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("保留")).clicked() {
                    answer = Some(false);
                }
                if ui.button(tr("改成新风格")).clicked() {
                    answer = Some(true);
                }
            });
        });
        if answer == Some(true) {
            let args = json!({"sheet": ask.sheet, "scope": ask.scope});
            self.run("theme.clearOwnStyles", args);
        }
        (answer.is_none() && !response.should_close()).then_some(ask)
    }
}
