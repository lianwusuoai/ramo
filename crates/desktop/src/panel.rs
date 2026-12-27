//! 右侧的格式面板。
//!
//! 选中主题时改这个主题的样式和结构；没选中时改画布（背景色、中心主题的结构）。
//! 每个控件都只调用一条已登记的命令，一次点击就是一步撤销，不直接改文档。
//! 颜色用一排预设色块，不用连续取色器：取色器拖动时每帧都会变，会产生几十步撤销。

use crate::i18n::{message, tr};
use crate::look_panel::tab_of;
use crate::{App, theme};
use eframe::egui;
use mm_format_xmind::Access;
use mm_model::TopicKey;
use serde_json::{Value, json};

/// 预设颜色。本项目自己挑的，浅色一排、深色一排。
const SWATCHES: [&str; 16] = [
    "#FFFFFF", "#F1F3F5", "#FDE2E1", "#FFE8CC", "#FFF3BF", "#DDF4D9", "#D6EAFE", "#E5DEFF",
    "#C0392B", "#E67E22", "#D4A80F", "#2E8B57", "#2670B8", "#7D4CB0", "#3C4A5A", "#000000",
];

/// 结构：显示名和 structure.set 接受的 ID（docs/format/02 §3）。
const STRUCTURES: &[(&str, &str)] = &[
    ("思维导图", "map"),
    ("放射图", "ramo.radial"),
    ("思维导图（顺时针）", "map.clockwise"),
    ("思维导图（逆时针）", "map.anticlockwise"),
    ("思维导图（向右）", "map.unbalanced"),
    ("逻辑图（向右）", "logic.right"),
    ("逻辑图（向左）", "logic.left"),
    ("括号图（向右）", "brace.right"),
    ("括号图（向左）", "brace.left"),
    ("组织结构图（向下）", "org-chart.down"),
    ("组织结构图（向上）", "org-chart.up"),
    ("树形图（向右）", "tree.right"),
    ("树形图（向左）", "tree.left"),
    ("时间轴（水平）", "timeline.horizontal"),
    ("时间轴（垂直）", "timeline.vertical"),
    ("鱼骨图（头向右）", "fishbone.rightHeaded"),
    ("鱼骨图（头向左）", "fishbone.leftHeaded"),
    ("矩阵（按行）", "spreadsheet"),
    ("矩阵（按列）", "spreadsheet.column"),
    ("网格", "grid"),
    ("网格（头脑风暴）", "grid.brainstorming.root"),
    ("树型表格", "treetable"),
];

/// 选了某个结构时调用的命令。矩阵、网格、树型表格有各自的命令（会补齐它们需要的设置）。
fn structure_pick(topic: &str, value: &str) -> (&'static str, serde_json::Value) {
    let family = |command, variant: &str| (command, json!({ "topic": topic, "variant": variant }));
    match value {
        "spreadsheet" => family("structure.matrix", "row"),
        "spreadsheet.column" => family("structure.matrix", "column"),
        "grid" => family("structure.grid", "standard"),
        "grid.brainstorming.root" => family("structure.grid", "brainstorming"),
        "treetable" => family("structure.treeTable", "leftTitle"),
        other => (
            "structure.set",
            json!({ "topic": topic, "structure": other }),
        ),
    }
}

pub(crate) const SHAPES: &[(&str, &str)] = &[
    ("圆角矩形", "roundedRect"),
    ("矩形", "rect"),
    ("椭圆", "ellipse"),
    ("圆形", "circle"),
    ("下划线", "underline"),
    ("菱形", "diamond"),
    ("平行四边形", "parallelogram"),
    ("向左块箭头", "fatLeftArrow"),
    ("向右块箭头", "fatRightArrow"),
    ("V 形箭头", "ramo.chevron"),
    ("梯形", "trapezoid"),
    ("倒梯形", "trapezoid.inverse"),
    ("六边形", "hexagon"),
    ("椭圆矩形", "ellipserect"),
    ("云", "simpleCloud"),
];

pub(crate) const FONT_SIZES: &[u32] = &[
    9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 32, 40, 48, 56, 64,
];

/// 分支线形状。中文名是我们自己起的，括号里是文件里的 ID。
const BRANCH_SHAPES: &[(&str, &str)] = &[
    ("圆角折线（roundedElbow）", "roundedElbow"),
    ("折线（elbow）", "elbow"),
    ("直线（straight）", "straight"),
    ("曲线（curve）", "curve"),
    ("弯线（bight）", "bight"),
    ("折角线（fold）", "fold"),
    ("圆角折角线（roundedfold）", "roundedfold"),
    ("括号线（brace）", "brace"),
];

pub(crate) const LINE_PATTERNS: &[(&str, &str)] = &[
    ("实线", "solid"),
    ("虚线", "dash"),
    ("点线", "dot"),
    ("点划线", "dash-dot"),
    ("双点划线", "dash-dot-dot"),
    ("圆点", "round-dot"),
    ("手绘实线", "handdrawn-solid"),
    ("手绘虚线", "handdrawn-dash"),
    ("无", "none"),
];

/// 跟随风格（清除主题自己的设置）。
pub(crate) const DEFAULT: &str = "默认";
const FOLLOW_PARENT: &str = "跟随上级";

/// 面板里点了什么：一条命令和它的参数。
pub(crate) type Pick = Option<(&'static str, Value)>;

fn parse_hex(hex: &str) -> Option<egui::Color32> {
    let digits = hex.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok();
    Some(egui::Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?))
}

/// 一个可点的色块。无障碍标签写成「<名称> <颜色>」，测试和读屏都靠它找到。
fn swatch(ui: &mut egui::Ui, name: &str, hex: &str, current: bool) -> bool {
    let size = egui::vec2(19.0, 19.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let label = format!("{name} {hex}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let fill = parse_hex(hex).unwrap_or(egui::Color32::TRANSPARENT);
    let t = theme::of(ui);
    let painter = ui.painter();
    let inner = rect.shrink(2.0);
    painter.rect_filled(inner, 5.0, fill);
    painter.rect_stroke(
        inner,
        5.0,
        egui::Stroke::new(1.0, egui::Color32::from_black_alpha(36)),
        egui::StrokeKind::Inside,
    );
    if current {
        painter.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(2.0, t.accent),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        painter.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.0, t.secondary),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_text(hex).clicked()
}

/// 一组色块，外加「默认」和（可选的）「无」。返回选中的值：`Some(None)` 表示清除。
pub(crate) fn color_row(
    ui: &mut egui::Ui,
    name: &str,
    current: Option<egui::Color32>,
    allow_none: bool,
) -> Option<Option<String>> {
    let mut picked = None;
    let t = theme::of(ui);
    // 标题一行：左边名称，右边「无」「默认」两个小按钮（无障碍名称带上名称，
    // 例如「边框颜色：无」，免得几行同名）。
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).color(t.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let small = |text: &str| {
                egui::Button::new(egui::RichText::new(text).size(theme::size::CAPTION))
                    .min_size(egui::vec2(0.0, 18.0))
            };
            let default = ui.add(small(tr(DEFAULT)));
            default.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("{name}：{}", tr(DEFAULT)),
                )
            });
            if default.clicked() {
                picked = Some(None);
            }
            if allow_none {
                let none = ui.add(small(tr("无")));
                none.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        message("{name}：无", &[&name]),
                    )
                });
                if none.clicked() {
                    picked = Some(Some("none".to_string()));
                }
            }
        });
    });
    for row in SWATCHES.chunks(8) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
            for hex in row {
                if swatch(ui, name, hex, current == parse_hex(hex)) {
                    picked = Some(Some((*hex).to_string()));
                }
            }
        });
    }
    picked
}

/// 下拉框。`options` 是（显示名，值）；返回选中的值，`Some(None)` 表示选了「默认」。
pub(crate) fn choice(
    ui: &mut egui::Ui,
    label: &str,
    current: Option<&str>,
    options: &[(&str, &str)],
    default_label: &str,
) -> Option<Option<String>> {
    let shown = match current {
        None => tr(default_label).to_string(),
        Some(value) => options
            .iter()
            .find(|(_, v)| *v == value)
            .map_or_else(|| value.to_string(), |(name, _)| tr(name).to_string()),
    };
    let mut picked = None;
    egui::ComboBox::from_label(label)
        .selected_text(shown)
        .width(160.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(current.is_none(), tr(default_label))
                .clicked()
            {
                picked = Some(None);
            }
            for (name, value) in options {
                if ui
                    .selectable_label(current == Some(*value), tr(name))
                    .clicked()
                {
                    picked = Some(Some((*value).to_string()));
                }
            }
        });
    picked
}

pub(crate) fn color32(color: mm_layout::Color) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

/// 配色列表的高度：露出三行多一点，其余往下滚，不把后面的设置挤出面板。
const PALETTE_LIST: f32 = 84.0;

impl App {
    /// 主题自身样式里的一个键（不含风格给的值）。
    fn own_style(&self, key: TopicKey, prop: &str) -> Option<String> {
        self.session
            .doc()
            .topic(key)?
            .extra
            .get("style")?
            .get("properties")?
            .get(prop)?
            .as_str()
            .map(str::to_string)
    }

    pub(crate) fn set_panel_open(&mut self, enabled: bool) {
        let command = match self.session.view().format_panel {
            Some("map") => "view.formatPanel.map",
            Some("colorTheme") => "view.formatPanel.colorTheme",
            Some("marker") => "view.markerPanel",
            Some("skeleton") => "view.formatPanel.skeleton",
            Some("sticker") => "view.stickerPanel",
            Some("illustration") => "view.illustrationPanel",
            Some("pitch") => "view.formatPanel.pitch",
            _ => "view.formatPanel.style",
        };
        self.run(command, json!({"enabled":enabled}));
    }

    pub(crate) fn format_panel(&mut self, ui: &mut egui::Ui) {
        if !self.panel_open() {
            ui.vertical_centered(|ui| {
                if ui
                    .button("◀")
                    .on_hover_text(tr("展开格式面板（⌘]）"))
                    .clicked()
                {
                    self.run("view.formatPanel.style", json!({"enabled":true}));
                }
            });
            return;
        }
        let editable = matches!(self.session.access(), Access::Editable);
        let mut pick: Pick = None;
        ui.add_space(theme::GRID);
        ui.horizontal_wrapped(|ui| {
            let tabs = [
                ("style", tr("样式")),
                ("map", tr("画布格式")),
                ("colorTheme", tr("配色")),
                ("marker", tr("标记")),
                ("pitch", tr("演说")),
            ];
            if let Some(name) =
                theme::segmented(ui, tab_of(self.session.view().format_panel), &tabs)
            {
                let command = match name {
                    "map" => "view.formatPanel.map",
                    "colorTheme" => "view.formatPanel.colorTheme",
                    "marker" => "view.markerPanel",
                    "pitch" => "view.formatPanel.pitch",
                    _ => "view.formatPanel.style",
                };
                self.run(command, json!({"enabled":true}));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let collapse = egui::Button::new(
                    egui::RichText::new("▶")
                        .size(10.0)
                        .color(theme::of(ui).secondary),
                )
                .frame(false);
                if ui
                    .add(collapse)
                    .on_hover_text(tr("收起格式面板（⌘]）"))
                    .clicked()
                {
                    self.set_panel_open(false);
                }
            });
        });
        ui.add_space(theme::GRID / 2.0);
        theme::hairline(ui);
        self.sub_tabs(ui);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                if self.session.view().format_panel == Some("map") {
                    ui.add_enabled_ui(editable, |ui| pick = self.sheet_controls(ui));
                    return;
                }
                if self.session.view().format_panel == Some("colorTheme") {
                    ui.add_enabled_ui(editable, |ui| pick = self.palette_controls(ui));
                    return;
                }
                if self.session.view().format_panel == Some("marker") {
                    ui.add_enabled_ui(editable, |ui| pick = self.marker_controls(ui));
                    return;
                }
                if self.session.view().format_panel == Some("skeleton") {
                    ui.add_enabled_ui(editable, |ui| pick = self.skeleton_controls(ui));
                    return;
                }
                if let Some(page @ ("sticker" | "illustration")) = self.session.view().format_panel
                {
                    ui.add_enabled_ui(editable, |ui| {
                        pick = self.art_controls(ui, page == "sticker");
                    });
                    return;
                }
                if self.session.view().format_panel == Some("pitch") {
                    // 演说设置不改导图，只读文件也能用。
                    pick = self.pitch_controls(ui);
                    return;
                }
                self.highlight_controls(ui);
                ui.add_enabled_ui(editable, |ui| match self.selected_key() {
                    Some(key) => pick = self.topic_controls(ui, key),
                    None => {
                        pick = match self.element_controls(ui) {
                            Some(pick) => pick,
                            None => self.sheet_controls(ui),
                        }
                    }
                });
            });
        if let Some((command, args)) = pick {
            self.commit_edit();
            self.run(command, args);
        }
    }

    fn palette_controls(&self, ui: &mut egui::Ui) -> Pick {
        let mut result = None;
        theme::section_title(ui, tr("画布配色"));
        egui::ScrollArea::vertical()
            .id_salt("palettes")
            .max_height(PALETTE_LIST)
            .show(ui, |ui| {
                for palette in mm_session::commands::PALETTES {
                    ui.horizontal(|ui| {
                        let mut chosen = ui.button(tr(palette.name)).clicked();
                        for hex in [palette.paper, palette.ink, palette.main]
                            .into_iter()
                            .chain(palette.lines.split_whitespace())
                        {
                            chosen |= swatch(ui, tr(palette.name), hex, false);
                        }
                        if chosen {
                            result = Some((
                                "map.background",
                                json!({"sheet":self.sheet,"palette":palette.id}),
                            ));
                        }
                    });
                }
            });
        ui.label(tr("手动设置的背景和主题颜色优先。"));
        result
    }

    fn marker_controls(&self, ui: &mut egui::Ui) -> Pick {
        if self.selection_count() != 1 {
            theme::empty_state(
                ui,
                tr("请单选一个主题"),
                tr("选中后可在这里添加、替换或移除标记"),
            );
            return None;
        }
        let key = self.selected_key()?;
        let id = self.id_of(key)?;
        let markers: Vec<&str> = self
            .session
            .doc()
            .topic(key)?
            .extra
            .get("markers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("markerId")?.as_str())
            .collect();

        for m in &markers {
            let in_group = mm_session::commands::marker_groups()
                .iter()
                .any(|(_, ids)| ids.iter().any(|i| i.as_str() == *m));
            if !in_group {
                if ui.button(message("移除 · {m}", &[&m])).clicked() {
                    return Some(("edit.removeMarker", json!({"topic": id, "marker": m})));
                }
                continue;
            }
            let chosen = ui
                .horizontal_wrapped(|ui| {
                    if ui.button(message("移除 · {m}", &[&m])).clicked() {
                        return Some((
                            "marker.copyCut",
                            json!({"topic": id,"action":"delete", "marker": m}),
                        ));
                    }
                    if ui.button(message("拷贝 · {m}", &[&m])).clicked() {
                        return Some((
                            "marker.copyCut",
                            json!({"topic": id, "action": "copy", "marker": m}),
                        ));
                    }
                    if ui.button(message("剪切 · {m}", &[&m])).clicked() {
                        return Some((
                            "marker.copyCut",
                            json!({"topic": id, "action": "cut", "marker": m}),
                        ));
                    }
                    None
                })
                .inner;
            if chosen.is_some() {
                return chosen;
            }
        }
        if self.session.has_marker_clipboard() && ui.button(tr("粘贴标记")).clicked() {
            return Some(("marker.copyCut", json!({"topic": id, "action": "paste"})));
        }

        let mut pick: Pick = None;
        for (group, items) in mm_session::commands::marker_groups() {
            let label = match *group {
                "priority" => tr("优先级"),
                "tag" => tr("标签"),
                "smiley" => tr("表情"),
                "task" => tr("任务"),
                "flag" => tr("旗标"),
                "star" => tr("星标"),
                "people" => tr("人物"),
                "arrow" => tr("箭头"),
                "academic" => tr("学术"),
                "social" => tr("社交"),
                "symbol" => tr("符号"),
                "week" => tr("周"),
                "halfStar" => tr("半星"),
                _ => tr("其他"),
            };
            // 和原版一样各组都展开，图标排成网格；悬停显示标记 ID。
            theme::section_title(ui, label);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                for item in items {
                    if marker_button(ui, item, markers.contains(&item.as_str())).clicked() {
                        pick = Some(("insert.marker", json!({"topic": id, "marker": item})));
                    }
                }
            });
        }

        pick
    }

    fn topic_controls(&self, ui: &mut egui::Ui, key: TopicKey) -> Pick {
        let id = self.id_of(key)?;
        let topic = self.session.doc().topic(key)?;
        let style = self
            .layout
            .as_ref()
            .and_then(|layout| layout.nodes.iter().find(|n| n.topic == key))
            .map(|node| node.style.clone());
        let mut pick = self.summary_controls(ui, key);

        theme::section_title(ui, tr("主题"));
        theme::group(ui, |ui| {
            let structure = topic
                .structure
                .as_deref()
                .map(|s| s.strip_prefix("org.xmind.ui.").unwrap_or(s));
            let is_root = self.is_root(key);
            let default_label = if is_root { DEFAULT } else { FOLLOW_PARENT };
            if let Some(value) = choice(ui, tr("结构"), structure, STRUCTURES, default_label) {
                match value {
                    Some(value) => pick = Some(structure_pick(&id, &value)),
                    None if !is_root => set_value(&mut pick, &id, "structure.followParent", None),
                    None => {}
                }
            }
            let shape = self
                .own_style(key, "shape-class")
                .map(|s| s.trim_start_matches("org.xmind.topicShape.").to_string());
            if let Some(value) = choice(ui, tr("形状"), shape.as_deref(), SHAPES, DEFAULT) {
                set_value(&mut pick, &id, "style.shape", value);
            }
            let fill = style.as_ref().and_then(|s| s.fill).map(color32);
            if let Some(value) = color_row(ui, tr("填充颜色"), fill, true) {
                set_value(&mut pick, &id, "style.fillColor", value);
            }
            let border = style.as_ref().and_then(|s| s.border_color).map(color32);
            if let Some(value) = color_row(ui, tr("边框颜色"), border, true) {
                set_value(&mut pick, &id, "style.borderColor", value);
            }
        });

        theme::section_title(ui, tr("文字"));
        theme::group(ui, |ui| {
            let size = self
                .own_style(key, "fo:font-size")
                .map(|s| s.trim_end_matches("pt").to_string());
            let sizes: Vec<(String, String)> = FONT_SIZES
                .iter()
                .map(|n| (n.to_string(), format!("{n}")))
                .collect();
            let sizes: Vec<(&str, &str)> = sizes
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            if let Some(value) = choice(ui, tr("字号"), size.as_deref(), &sizes, DEFAULT) {
                set_value(
                    &mut pick,
                    &id,
                    "text.fontSize",
                    value.map(|n| format!("{n}pt")),
                );
            }
            let (bold, italic) = style
                .as_ref()
                .map_or((false, false), |s| (s.bold, s.italic));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui
                    .add(
                        egui::Button::selectable(bold, egui::RichText::new(tr("粗体")).strong())
                            .min_size(egui::vec2(56.0, 24.0)),
                    )
                    .clicked()
                {
                    set_flag(&mut pick, &id, "text.bold", !bold);
                }
                if ui
                    .add(
                        egui::Button::selectable(italic, egui::RichText::new(tr("斜体")).italics())
                            .min_size(egui::vec2(56.0, 24.0)),
                    )
                    .clicked()
                {
                    set_flag(&mut pick, &id, "text.italic", !italic);
                }
            });
            ui.add_space(theme::GRID / 2.0);
            let text = style.as_ref().map(|s| color32(s.text_color));
            if let Some(value) = color_row(ui, tr("文字颜色"), text, false) {
                set_value(&mut pick, &id, "text.color", value);
            }
        });

        theme::section_title(ui, tr("分支线"));
        theme::group(ui, |ui| {
            let line_class = self.own_style(key, "line-class").map(|s| {
                s.trim_start_matches("org.xmind.branchConnection.")
                    .to_string()
            });
            if let Some(value) = choice(
                ui,
                tr("线形"),
                line_class.as_deref(),
                BRANCH_SHAPES,
                DEFAULT,
            ) {
                set_value(&mut pick, &id, "style.branchShape", value);
            }
            let pattern = self.own_style(key, "line-pattern");
            if let Some(value) =
                choice(ui, tr("线样式"), pattern.as_deref(), LINE_PATTERNS, DEFAULT)
            {
                set_value(&mut pick, &id, "style.branchPattern", value);
            }
        });
        theme::group(ui, |ui| {
            let choices = [
                "0", "4", "8", "12", "16", "24", "32", "48", "64", "96", "128", "192", "256",
                "384", "512",
            ]
            .map(|v| (v, v));
            for (label, prop, command) in [
                (tr("父子间距"), "ramo.parentGap", "style.parentGap"),
                (tr("同级间距"), "ramo.siblingGap", "style.siblingGap"),
                (tr("内边距"), "ramo.padding", "style.padding"),
            ] {
                let now = self.own_style(key, prop);
                if let Some(value) = choice(ui, label, now.as_deref(), &choices, DEFAULT) {
                    set_value(&mut pick, &id, command, value);
                }
            }
        });
        if self.selection_count() == 1 {
            theme::section_title(ui, tr("应用到其他主题"));
            theme::group(ui, |ui| {
                for (label, command) in [
                    (tr("更新样式至所有同级主题"), "style.updateSameLevel"),
                    (tr("更新样式至所有同类主题"), "style.updateSameType"),
                    (tr("更新样式至所有细分主题"), "style.updateSubtopics"),
                ] {
                    if ui
                        .add_sized(
                            egui::vec2(ui.available_width(), 24.0),
                            egui::Button::new(label),
                        )
                        .clicked()
                    {
                        pick = Some((command, json!({"topic":id})));
                    }
                }
            });
        }
        ui.add_space(theme::GRID);
        pick
    }

    fn sheet_controls(&self, ui: &mut egui::Ui) -> Pick {
        let mut pick: Pick = None;
        let sheet = self.sheet;
        ui.add_space(theme::GRID);
        if let Some(layout) = &self.layout {
            let t = theme::of(ui);
            let title = self
                .session
                .doc()
                .sheets()
                .get(sheet)
                .and_then(|s| self.session.doc().topic(s.root))
                .map_or("", |topic| topic.title_str());
            theme::group(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(message("导图 · {title}", &[&title]))
                            .size(15.)
                            .strong(),
                    )
                    .truncate(),
                );
                ui.label(
                    egui::RichText::new(message(
                        "{} 个可见主题   ·   {} 张画布",
                        &[&layout.nodes.len(), &self.session.doc().sheets().len()],
                    ))
                    .size(12.)
                    .color(t.secondary),
                );
            });
        }
        ui.add_space(theme::GRID);
        if let Some(root) = self
            .session
            .doc()
            .sheets()
            .get(sheet)
            .and_then(|p| self.session.doc().topic(p.root))
            && mm_session::commands::auto_balance(root).is_some()
        {
            let response = ui
                .add_sized(
                    [ui.available_width(), 30.],
                    egui::Button::new(tr("一键美化")),
                )
                .on_hover_text(tr("按分支高度平衡左右布局，应用海湾配色。可一步撤销。"));
            if response.clicked() {
                pick = Some((
                    "map.balance",
                    json!({"sheet":sheet,"enabled":true,"palette":"bay"}),
                ));
            }
            ui.add_space(theme::GRID);
        }
        theme::section_title(ui, tr("画布"));
        let background = self.layout.as_ref().map(|l| color32(l.background));
        if let Some(value) = color_row(ui, tr("背景颜色"), background, false) {
            let mut args = json!({ "sheet": sheet });
            if let (Some(value), Some(map)) = (value, args.as_object_mut()) {
                map.insert("value".into(), Value::String(value));
            }
            pick = Some(("map.background", args));
        }
        theme::hairline(ui);
        ui.add_space(theme::GRID);
        theme::section_title(ui, tr("彩虹分支"));
        let page = self.session.doc().sheets().get(sheet)?;
        if page
            .extra
            .get("style")
            .and_then(|v| v.pointer("/properties/multi-line-colors"))
            .is_some()
        {
            ui.label(tr("画布已有手动分支配色，暂不支持覆盖。"));
        } else {
            let current = page
                .extra
                .get("theme")
                .and_then(|v| v.pointer("/map/properties/multi-line-colors"))
                .and_then(Value::as_str);
            egui::ScrollArea::vertical()
                .id_salt("branch-palettes")
                .max_height(PALETTE_LIST)
                .show(ui, |ui| {
                    for palette in mm_session::commands::PALETTES {
                        ui.horizontal(|ui| {
                            let active = current == Some(palette.lines);
                            let label = message("分支·{}", &[&tr(palette.name)]);
                            let mut clicked = ui.selectable_label(active, &label).clicked();
                            for hex in palette.lines.split_whitespace() {
                                clicked |= swatch(ui, &label, hex, active);
                            }
                            if clicked {
                                pick = Some((
                                    "map.coloredBranch",
                                    json!({"sheet":sheet,"value":palette.id}),
                                ));
                            }
                        });
                    }
                });
            if ui
                .selectable_label(current == Some("none"), tr("关闭彩虹分支"))
                .clicked()
            {
                pick = Some(("map.coloredBranch", json!({"sheet":sheet,"value":"none"})));
            }
        }
        ui.separator();
        // 画布的结构就是中心主题的结构。
        let root = self.session.doc().sheets().get(sheet)?.root;
        let root_id = self.id_of(root)?;
        let structure = self
            .session
            .doc()
            .topic(root)?
            .structure
            .as_deref()
            .map(|s| s.strip_prefix("org.xmind.ui.").unwrap_or(s));
        if let Some(mut enabled) =
            mm_session::commands::auto_balance(self.session.doc().topic(root)?)
            && ui.checkbox(&mut enabled, tr("自动左右平衡")).on_hover_text(tr("把主分支拖到中心主题另一侧的空白处，可手动调整右侧数量，外框和概要内的分支会一起移动。")).changed()
        {
            pick = Some(("map.balance", json!({"sheet": sheet, "enabled": enabled})));
        }
        if let Some(Some(value)) = choice(ui, tr("画布结构"), structure, STRUCTURES, DEFAULT) {
            pick = Some(structure_pick(&root_id, &value));
        }
        pick
    }
}

/// 标记面板里的一个图标按钮：画标记本身，选中时有强调色底。无障碍名称是标记 ID。
pub(crate) fn marker_button(ui: &mut egui::Ui, marker: &str, selected: bool) -> egui::Response {
    let t = theme::of(ui);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, marker)
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 6.0, t.accent_soft);
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.5, t.accent),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            painter.rect_filled(rect, 6.0, t.control_hover);
        }
        crate::canvas::paint_marker(painter, rect.min + egui::vec2(4.0, 4.0), 20.0, marker);
    }
    response.on_hover_text(marker)
}

fn set_flag(pick: &mut Pick, id: &str, command: &'static str, enabled: bool) {
    *pick = Some((command, json!({ "topic": id, "enabled": enabled })));
}

fn set_value(pick: &mut Pick, id: &str, command: &'static str, value: Option<String>) {
    let mut args = json!({ "topic": id });
    if let (Some(value), Some(map)) = (value, args.as_object_mut()) {
        map.insert("value".into(), Value::String(value));
    }
    *pick = Some((command, args));
}

impl App {
    pub(super) fn zen_popover(&mut self, ctx: &egui::Context) {
        let (title, cmd, marker) = match self.session.view().zen_popup {
            Some("marker") => (tr("专注标记"), "zen.markerPopover", true),
            Some("style") => (tr("专注样式"), "zen.stylePopover", false),
            _ => return,
        };

        let mut open = true;
        let mut pick: Pick = None;

        egui::Window::new(title)
            .default_width(300.0)
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(
                            matches!(self.session.access(), Access::Editable),
                            |ui| {
                                if marker {
                                    pick = self.marker_controls(ui);
                                } else if self.selection_count() == 1
                                    && let Some(key) = self.selected_key()
                                {
                                    pick = self.topic_controls(ui, key);
                                } else {
                                    ui.label(tr("请单选一个主题"));
                                }
                            },
                        );
                    });
            });

        if let Some((command, args)) = pick {
            self.commit_edit();
            self.run(command, args);
        }

        if !open {
            self.run(cmd, json!({"enabled": false}));
        }
    }
}
