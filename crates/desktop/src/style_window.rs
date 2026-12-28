//! 风格编辑器：左边样图，右边按类别调样式，满意了存成自己的风格。

use crate::App;
use crate::i18n::tr;
use crate::panel::{SHAPES, choice, color_row};
use eframe::egui;
use serde_json::{Map, Value, json};

/// 可以调的类别：显示名、预览命令的类别、风格里的类。
const PARTS: &[(&str, &str, &str)] = &[
    ("画布", "map", "map"),
    ("中心主题", "central", "centralTopic"),
    ("分支主题", "main", "mainTopic"),
    ("子主题", "sub", "subTopic"),
    ("自由主题", "floating", "floatingTopic"),
    ("标注", "callout", "calloutTopic"),
    ("概要", "summaryTopic", "summaryTopic"),
    ("外框", "boundary", "boundary"),
    ("联系线", "relationship", "relationship"),
];

/// 编辑器里还没存的改动。
pub(crate) struct StyleForm {
    name: String,
    part: usize,
    /// `{类: {键: 值}}`，和命令的 `properties` 一样。
    changes: Map<String, Value>,
    /// 样图和它画的那套风格。
    shown: Option<(egui::TextureHandle, Value)>,
    sample: Sample,
}

/// 样图跟不跟得上改动。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sample {
    /// 有改动还没画。
    Stale,
    Fresh,
    /// 这份改动画过了，没画成；等下一次改动再试，不能每帧重画。
    Failed,
}

impl Sample {
    /// 要不要画。画成没画成都只试一次。
    fn refresh(&mut self, draw: impl FnOnce() -> bool) {
        if *self == Sample::Stale {
            *self = if draw() {
                Sample::Fresh
            } else {
                Sample::Failed
            };
        }
    }
}

fn unbase64(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut held) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6) | u32::from(v);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
}

/// 把整套风格写成命令要的 `{类: {键: 值}}`。
fn whole(theme: &Value) -> Value {
    let classes = PARTS.iter().map(|(_, _, class)| *class).chain(["global"]);
    let picked = classes.filter_map(|class| {
        let props = theme.get(class)?.get("properties")?;
        Some((class.to_string(), props.clone()))
    });
    Value::Object(picked.collect())
}

impl App {
    pub(crate) fn open_style_editor(&mut self) {
        self.commit_edit();
        self.tool = Some(crate::file_tools::Tool::Style(StyleForm {
            name: tr("我的风格").to_string(),
            part: 1,
            changes: Map::new(),
            shown: None,
            sample: Sample::Stale,
        }));
    }

    fn style_sample(&mut self, ctx: &egui::Context, form: &mut StyleForm) -> bool {
        let (_, category, _) = PARTS[form.part.min(PARTS.len() - 1)];
        let args = json!({
            "sheet": self.sheet, "category": category, "properties": form.changes,
        });
        let Some(result) = self.run("theme.themeEditor.preview", args) else {
            return false;
        };
        let bytes = unbase64(result["data"].as_str().unwrap_or_default());
        let Ok(picture) = image::load_from_memory(&bytes) else {
            return false;
        };
        let pixels = picture.to_rgba8();
        let size = [pixels.width() as usize, pixels.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
        let texture = ctx.load_texture("style-sample", image, egui::TextureOptions::LINEAR);
        form.shown = Some((texture, result["theme"].clone()));
        true
    }

    pub(crate) fn style_window(
        &mut self,
        ctx: &egui::Context,
        mut form: StyleForm,
    ) -> Option<StyleForm> {
        let mut sample = form.sample;
        sample.refresh(|| self.style_sample(ctx, &mut form));
        form.sample = sample;
        let (mut save, mut close) = (false, false);
        let mut change: Option<(&'static str, Option<String>)> = None;
        let response = egui::Modal::new(egui::Id::unique("style-editor")).show(ctx, |ui| {
            ui.set_width(720.0);
            ui.heading(tr("风格编辑器"));
            ui.horizontal_top(|ui| {
                if let Some((texture, _)) = &form.shown {
                    let size = egui::vec2(430.0, 340.0);
                    let image = egui::Image::new(texture).fit_to_exact_size(size);
                    ui.add_sized(size, image).on_hover_text(tr("样图"));
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, (label, _, _)) in PARTS.iter().enumerate() {
                            ui.selectable_value(&mut form.part, i, tr(label));
                        }
                    });
                    ui.separator();
                    let class = PARTS[form.part.min(PARTS.len() - 1)].2;
                    change = class_controls(ui, class, form.shown.as_ref().map(|s| &s.1));
                });
            });
            ui.add_space(8.0);
            if form.sample == Sample::Failed {
                let danger = crate::theme::of(ui).danger;
                ui.colored_label(danger, tr("样图没画出来，换个改动再试。"));
            }
            ui.horizontal(|ui| {
                let label = ui.label(tr("名称"));
                ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(200.0))
                    .labelled_by(label.id);
                let ready = !form.name.trim().is_empty() && form.sample == Sample::Fresh;
                let button = egui::Button::new(tr("存为我的风格并使用"));
                save = ui.add_enabled(ready, button).clicked();
                close = ui.button(tr("取消")).clicked();
            });
        });
        if let Some((key, value)) = change {
            let class = PARTS[form.part.min(PARTS.len() - 1)].2;
            let part = form.changes.entry(class).or_insert_with(|| json!({}));
            part[key] = value.map_or(Value::Null, Value::String);
            form.sample = Sample::Stale;
            ctx.request_repaint();
        }
        if let Some((_, theme)) = form.shown.as_ref().filter(|_| save) {
            let args = json!({
                "sheet": self.sheet, "name": form.name.trim(), "properties": whole(theme),
            });
            close = self.run("theme.customTheme", args).is_some();
        }
        (!close && !response.should_close()).then_some(form)
    }
}

type Change = Option<(&'static str, Option<String>)>;

/// 一类的可调项，返回改了哪个键；值为 `None` 是恢复默认。
fn class_controls(ui: &mut egui::Ui, class: &str, theme: Option<&Value>) -> Change {
    let props = theme.and_then(|t| t.get(class)?.get("properties"));
    let now = |key: &str| props.and_then(|p| p.get(key)?.as_str());
    let color = |key: &str| now(key).and_then(|c| egui::Color32::from_hex(c).ok());
    let mut change = None;
    let mut row = |ui: &mut egui::Ui, label: &str, key: &'static str| {
        let picked = ui
            .push_id(key, |ui| color_row(ui, label, color(key), false))
            .inner;
        if let Some(value) = picked {
            change = Some((key, value));
        }
    };
    match class {
        "map" => row(ui, tr("背景颜色"), "svg:fill"),
        "boundary" => {
            row(ui, tr("填充颜色"), "svg:fill");
            row(ui, tr("线条颜色"), "line-color");
        }
        "relationship" => {
            row(ui, tr("线条颜色"), "line-color");
            row(ui, tr("文字颜色"), "fo:color");
        }
        _ => {
            row(ui, tr("填充颜色"), "svg:fill");
            row(ui, tr("文字颜色"), "fo:color");
            row(ui, tr("边框颜色"), "border-line-color");
            let shape = now("shape-class").map(|s| s.trim_start_matches("org.xmind.topicShape."));
            if let Some(value) = choice(ui, tr("形状"), shape, SHAPES, "默认") {
                let value = value.map(|v| {
                    if v.starts_with("ramo.") {
                        v
                    } else {
                        format!("org.xmind.topicShape.{v}")
                    }
                });
                change = Some(("shape-class", value));
            }
        }
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 画不出样图时不能每帧重来，等下一次改动才再试。
    #[test]
    fn a_failed_sample_waits_for_the_next_change() {
        let (mut sample, mut tries) = (Sample::Stale, 0);
        for _ in 0..5 {
            sample.refresh(|| {
                tries += 1;
                false
            });
        }
        assert_eq!((sample, tries), (Sample::Failed, 1));
        sample = Sample::Stale;
        sample.refresh(|| true);
        assert_eq!(sample, Sample::Fresh);
    }

    #[test]
    fn sample_pictures_survive_the_text_encoding() {
        let cases = [("", vec![]), ("YQ==", vec![97]), ("YWI=", vec![97, 98])];
        for (text, bytes) in cases {
            assert_eq!(unbase64(text), bytes);
        }
        assert_eq!(unbase64("AP8+P4A="), [0, 255, 62, 63, 128]);
    }
}
