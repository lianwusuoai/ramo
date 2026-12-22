//! 格式面板里联系、外框、专区和概要的样式。
//!
//! 在画布上点中哪个，面板就改哪个。每次点击调用一条 `style.*` 命令，能撤销。
//! 只列画布和导出真的画得出来的取值。

use crate::i18n::tr;
use crate::panel::{DEFAULT, FONT_SIZES, LINE_PATTERNS, Pick, choice, color_row, color32};
use crate::{App, theme};
use eframe::egui;
use mm_format_xmind::Access;
use mm_model::TopicKey;
use serde_json::{Value, json};

type Options = &'static [(&'static str, &'static str)];

const REL_SHAPES: Options = &[
    ("曲线", "curved"),
    ("直线", "straight"),
    ("折线", "angled"),
    ("直角折线", "zigzag"),
];
const ARROWS: Options = &[
    ("无", "none"),
    ("三角", "triangle"),
    ("尖箭头", "spearhead"),
    ("圆点", "dot"),
    ("方块", "square"),
    ("菱形", "diamond"),
    ("反向三角", "antiTriangle"),
    ("短横", "attached"),
    ("双三角", "doublearrow"),
];
const BOUNDARY_SHAPES: Options = &[
    ("圆角矩形", "roundedRect"),
    ("矩形", "rect"),
    ("扇贝边", "scallops"),
    ("波浪边", "waves"),
    ("切角", "polygon"),
    ("圆切角", "roundedPolygon"),
    ("内凹", "tension"),
    ("十字角", "cross"),
];
const SUMMARY_SHAPES: Options = &[
    ("圆角括号", "round"),
    ("方括号", "square"),
    ("花括号", "curly"),
    ("尖角", "angle"),
    ("直线", "straight"),
];
/// 专区只画得出这两种线。
const ZONE_PATTERNS: Options = &[("实线", "solid"), ("虚线", "dash")];
const WIDTHS: Options = &[
    ("1", "1"),
    ("2", "2"),
    ("3", "3"),
    ("4", "4"),
    ("6", "6"),
    ("8", "8"),
];
const OPACITIES: Options = &[
    ("10%", "0.1"),
    ("20%", "0.2"),
    ("40%", "0.4"),
    ("60%", "0.6"),
    ("80%", "0.8"),
    ("100%", "1"),
];

/// 正在改的对象：它自己写了哪些样式，和命令要带的定位参数。
struct Element<'a> {
    props: Option<&'a Value>,
    target: Value,
}

impl Element<'_> {
    /// 自己写的样式值，去掉类名前缀和单位。没写就是「默认」。
    fn own(&self, key: &str) -> Option<&str> {
        let text = self.props?.get(key)?.as_str()?;
        if text.starts_with("org.xmind.") {
            // 形状名本身可能带点（flexible.curved），只去掉前三段。
            return text.splitn(4, '.').nth(3);
        }
        Some(text.strip_suffix("pt").unwrap_or(text))
    }

    /// 一条命令，空字符串表示恢复默认。
    fn set(&self, command: &'static str, param: &str, value: Option<String>) -> Pick {
        let mut args = self.target.clone();
        args[param] = json!(value.unwrap_or_default());
        Some((command, args))
    }

    fn list(
        &self,
        ui: &mut egui::Ui,
        pick: &mut Pick,
        label: &str,
        key: &str,
        options: &[(&str, &str)],
        (command, param): (&'static str, &str),
    ) {
        if let Some(value) = choice(ui, tr(label), self.own(key), options, DEFAULT) {
            *pick = self.set(command, param, value);
        }
    }

    fn color(
        &self,
        ui: &mut egui::Ui,
        pick: &mut Pick,
        label: &str,
        current: Option<mm_layout::Color>,
        (command, param): (&'static str, &str),
    ) {
        if let Some(value) = color_row(ui, tr(label), current.map(color32), false) {
            *pick = self.set(command, param, value);
        }
    }

    /// 标题的字号和颜色。
    fn title(
        &self,
        ui: &mut egui::Ui,
        pick: &mut Pick,
        color: mm_layout::Color,
        command: &'static str,
    ) {
        theme::section_title(ui, tr("文字"));
        theme::group(ui, |ui| {
            let sizes: Vec<String> = FONT_SIZES.iter().map(u32::to_string).collect();
            let sizes: Vec<(&str, &str)> = sizes.iter().map(|n| (n.as_str(), n.as_str())).collect();
            let size = self.own("fo:font-size");
            if let Some(value) = choice(ui, tr("字号"), size, &sizes, DEFAULT) {
                *pick = self.set(command, "fontSize", value.map(|n| format!("{n}pt")));
            }
            self.color(ui, pick, "文字颜色", Some(color), (command, "color"));
        });
    }
}

fn style(item: &Value) -> Option<&Value> {
    item.get("style")?.get("properties")
}

fn by_id<'a>(list: Option<&'a Value>, id: &str) -> Option<&'a Value> {
    list?.as_array()?.iter().find(|v| v["id"] == id)
}

/// 底部的删除按钮。
fn delete_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add_space(theme::GRID);
    let button = egui::Button::new(tr(label));
    ui.add_sized(egui::vec2(ui.available_width(), 24.0), button)
        .clicked()
}

/// 这些样式已经画出来，但还没有和原版画面逐项对照，按发布范围要写明是试用。
fn trial_note(ui: &mut egui::Ui) {
    let text = tr("试用：画面可能和 Xmind 略有不同");
    ui.label(egui::RichText::new(text).small().weak());
}

impl App {
    /// 没选中主题、但选中了画布上别的对象时的面板。`None` 表示什么都没选中。
    pub(crate) fn element_controls(&self, ui: &mut egui::Ui) -> Option<Pick> {
        if self.selection_count() > 0 {
            return None;
        }
        if let [id] = self.relationships.as_slice() {
            return self.relationship_controls(ui, id);
        }
        if let Some((topic, id)) = &self.boundary_selected {
            return self.boundary_controls(ui, topic, id);
        }
        self.zone_controls(ui, self.zone_selected.as_deref()?)
    }

    fn relationship_controls(&self, ui: &mut egui::Ui, id: &str) -> Option<Pick> {
        let sheet = self.session.doc().sheets().get(self.sheet)?;
        let item = by_id(sheet.extra.get("relationships"), id)?;
        let look = self.layout.as_ref()?;
        let look = look.relationships.iter().find(|r| r.id == id)?;
        let element = Element {
            props: style(item),
            target: json!({ "sheet": self.sheet, "relationship": id }),
        };
        let mut pick: Pick = None;
        theme::section_title(ui, tr("联系"));
        trial_note(ui);
        theme::group(ui, |ui| {
            let line = "style.rel.line";
            element.list(
                ui,
                &mut pick,
                "形状",
                "shape-class",
                REL_SHAPES,
                ("style.rel.shape", "value"),
            );
            element.list(ui, &mut pick, "粗细", "line-width", WIDTHS, (line, "width"));
            element.list(
                ui,
                &mut pick,
                "线样式",
                "line-pattern",
                LINE_PATTERNS,
                (line, "pattern"),
            );
            for (label, key, param) in [
                ("起点", "arrow-begin-class", "begin"),
                ("终点", "arrow-end-class", "end"),
            ] {
                let to = ("style.rel.arrows", param);
                element.list(ui, &mut pick, label, key, ARROWS, to);
            }
            element.color(
                ui,
                &mut pick,
                "线条颜色",
                Some(look.stroke),
                (line, "color"),
            );
        });
        if look.title.is_some() {
            element.title(ui, &mut pick, look.title_color, "style.rel.text");
        }
        if delete_button(ui, "删除联系") {
            pick = Some(("rel.delete", element.target.clone()));
        }
        Some(pick)
    }

    fn boundary_controls(&self, ui: &mut egui::Ui, topic: &str, id: &str) -> Option<Pick> {
        let doc = self.session.doc();
        let item = by_id(doc.topic(doc.find(topic)?)?.extra.get("boundaries"), id)?;
        let look = self.layout.as_ref()?;
        let look = look.boundaries.iter().find(|b| b.id == id)?;
        let element = Element {
            props: style(item),
            target: json!({ "topic": topic, "boundary": id }),
        };
        let mut pick: Pick = None;
        theme::section_title(ui, tr("外框"));
        trial_note(ui);
        theme::group(ui, |ui| {
            let (border, fill) = ("style.boundary.border", "style.boundary.fill");
            element.list(
                ui,
                &mut pick,
                "形状",
                "shape-class",
                BOUNDARY_SHAPES,
                ("style.boundary.shape", "value"),
            );
            element.list(
                ui,
                &mut pick,
                "粗细",
                "line-width",
                WIDTHS,
                (border, "width"),
            );
            element.list(
                ui,
                &mut pick,
                "线样式",
                "line-pattern",
                LINE_PATTERNS,
                (border, "pattern"),
            );
            element.list(
                ui,
                &mut pick,
                "不透明度",
                "svg:opacity",
                OPACITIES,
                (fill, "opacity"),
            );
            let current = look.fill.map(|(c, _)| c);
            element.color(ui, &mut pick, "填充颜色", current, (fill, "color"));
            let stroke = Some(look.stroke);
            element.color(ui, &mut pick, "边框颜色", stroke, (border, "color"));
        });
        if let Some(title) = &look.title {
            element.title(ui, &mut pick, title.color, "style.boundary.text");
        }
        if delete_button(ui, "删除外框") {
            pick = Some(("boundary.delete", element.target.clone()));
        }
        Some(pick)
    }

    fn zone_controls(&self, ui: &mut egui::Ui, id: &str) -> Option<Pick> {
        let doc = self.session.doc();
        let item = by_id(doc.sheets().get(self.sheet)?.extra.get("zones"), id)?;
        let look = crate::relzone_canvas::sheet_zones(doc, self.sheet)
            .into_iter()
            .find(|z| z.id == id)?;
        let element = Element {
            props: style(item),
            target: json!({ "sheet": self.sheet, "zone": id }),
        };
        let mut pick: Pick = None;
        theme::section_title(ui, tr("专区"));
        trial_note(ui);
        theme::group(ui, |ui| {
            let (border, fill) = ("style.zone.border", "style.zone.fill");
            element.list(
                ui,
                &mut pick,
                "粗细",
                "line-width",
                WIDTHS,
                (border, "width"),
            );
            element.list(
                ui,
                &mut pick,
                "线样式",
                "line-pattern",
                ZONE_PATTERNS,
                (border, "pattern"),
            );
            element.list(
                ui,
                &mut pick,
                "不透明度",
                "svg:opacity",
                OPACITIES,
                (fill, "opacity"),
            );
            let (color, _) = look.fill;
            element.color(ui, &mut pick, "填充颜色", Some(color), (fill, "color"));
            let stroke = Some(look.stroke);
            element.color(ui, &mut pick, "边框颜色", stroke, (border, "color"));
        });
        Some(pick)
    }

    /// 选中概要主题时，主题样式下面多出来的括号样式。
    pub(crate) fn summary_controls(&self, ui: &mut egui::Ui, key: TopicKey) -> Pick {
        let doc = self.session.doc();
        let (parent, index, _, _) = doc.summary_range(key).ok()?;
        let item = doc.topic(parent)?.extra.get("summaries")?.get(index)?;
        let element = Element {
            props: style(item),
            target: json!({ "topic": self.id_of(key)? }),
        };
        let mut pick: Pick = None;
        theme::section_title(ui, tr("概要括号"));
        trial_note(ui);
        theme::group(ui, |ui| {
            let line = "style.summary.line";
            element.list(
                ui,
                &mut pick,
                "括号形状",
                "shape-class",
                SUMMARY_SHAPES,
                ("style.summary.shape", "value"),
            );
            element.list(ui, &mut pick, "粗细", "line-width", WIDTHS, (line, "width"));
            element.list(
                ui,
                &mut pick,
                "括号线样式",
                "line-pattern",
                LINE_PATTERNS,
                (line, "pattern"),
            );
            let current = element.own("line-color").and_then(mm_layout::Color::parse);
            element.color(ui, &mut pick, "括号颜色", current, (line, "color"));
        });
        pick
    }

    /// 删除选中的联系或外框。
    pub(crate) fn delete_element(&mut self) {
        if !matches!(self.session.access(), Access::Editable) || self.selection_count() > 0 {
            return;
        }
        if let [id] = self.relationships.as_slice() {
            let args = json!({ "sheet": self.sheet, "relationship": id });
            self.run("rel.delete", args);
        } else if let Some((topic, id)) = &self.boundary_selected {
            let args = json!({ "topic": topic, "boundary": id });
            self.run("boundary.delete", args);
        }
    }

    /// 能不能用删除键删掉选中的联系或外框。
    pub(crate) fn element_deletable(&self) -> bool {
        self.selection_count() == 0
            && (self.relationships.len() == 1 || self.boundary_selected.is_some())
    }
}
