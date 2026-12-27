//! 界面外观：参照苹果人机界面规范（macOS）的原则自己定的一套颜色、字号和间距。
//!
//! 只取规范里的原则——系统风格的浅色/深色、一个强调色、克制的灰阶层次、
//! 8pt 网格、系统字体的字号层级、圆角与细分隔线——数值是本项目自己挑的，
//! 不照抄任何具体产品的外观。画布（导图本身）的颜色由文档的风格决定，不在这里。

use eframe::egui::{self, Color32, CornerRadius, Stroke, TextStyle, vec2};

/// 8pt 网格的一格。间距都取它的倍数（或半格）。
pub(crate) const GRID: f32 = 8.0;

/// 一套界面颜色。浅色、深色各一份，见 [`tokens`]。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tokens {
    /// 强调色：选中、主要按钮、焦点。
    pub accent: Color32,
    /// 强调色上的文字。
    pub on_accent: Color32,
    /// 选中项的淡底色。
    pub accent_soft: Color32,
    /// 主要文字。
    pub label: Color32,
    /// 次要文字（说明、分组标题）。
    pub secondary: Color32,
    /// 更弱的文字（占位、禁用）。
    pub tertiary: Color32,
    /// 细分隔线。
    pub separator: Color32,
    /// 工具栏、检查器这类「窗口装饰」的底色。
    pub chrome: Color32,
    /// 检查器里分组卡片的底色。
    pub group: Color32,
    /// 按钮、输入框的底色。
    pub control: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    /// 弹出层、对话框的底色。
    pub popover: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

const LIGHT: Tokens = Tokens {
    accent: Color32::from_rgb(0x1F, 0x6F, 0xEB),
    on_accent: Color32::WHITE,
    accent_soft: Color32::from_rgb(0xDC, 0xE8, 0xFC),
    label: Color32::from_rgb(0x1D, 0x1D, 0x1F),
    secondary: Color32::from_rgb(0x6E, 0x6E, 0x73),
    tertiary: Color32::from_rgb(0xA1, 0xA1, 0xA6),
    separator: Color32::from_rgb(0xDE, 0xDE, 0xE1),
    chrome: Color32::from_rgb(0xF5, 0xF5, 0xF7),
    group: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    control: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    control_hover: Color32::from_rgb(0xEE, 0xEE, 0xF0),
    control_active: Color32::from_rgb(0xE2, 0xE2, 0xE6),
    popover: Color32::from_rgb(0xFB, 0xFB, 0xFC),
    warning: Color32::from_rgb(0xB2, 0x6B, 0x00),
    danger: Color32::from_rgb(0xD1, 0x34, 0x38),
};

const DARK: Tokens = Tokens {
    accent: Color32::from_rgb(0x3D, 0x8B, 0xFF),
    on_accent: Color32::WHITE,
    accent_soft: Color32::from_rgb(0x1E, 0x33, 0x55),
    label: Color32::from_rgb(0xEC, 0xEC, 0xEE),
    secondary: Color32::from_rgb(0x9C, 0x9C, 0xA2),
    tertiary: Color32::from_rgb(0x6C, 0x6C, 0x72),
    separator: Color32::from_rgb(0x3A, 0x3A, 0x3E),
    chrome: Color32::from_rgb(0x26, 0x26, 0x29),
    group: Color32::from_rgb(0x2F, 0x2F, 0x33),
    control: Color32::from_rgb(0x3A, 0x3A, 0x3F),
    control_hover: Color32::from_rgb(0x45, 0x45, 0x4B),
    control_active: Color32::from_rgb(0x52, 0x52, 0x58),
    popover: Color32::from_rgb(0x2C, 0x2C, 0x30),
    warning: Color32::from_rgb(0xF0, 0xB2, 0x4A),
    danger: Color32::from_rgb(0xFF, 0x6B, 0x6B),
};

/// 当前界面（按 `ui.visuals().dark_mode`）用的颜色。
pub(crate) fn tokens(dark: bool) -> Tokens {
    if dark { DARK } else { LIGHT }
}

/// 从 `ui` 取当前颜色。
pub(crate) fn of(ui: &egui::Ui) -> Tokens {
    tokens(ui.visuals().dark_mode)
}

/// 字号层级（pt）。对应系统字体的正文、说明、小标题等层级。
pub(crate) mod size {
    pub const CAPTION: f32 = 11.0;
    pub const BODY: f32 = 13.0;
    pub const TITLE: f32 = 17.0;
}

fn visuals(dark: bool) -> egui::Visuals {
    let t = tokens(dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let radius = CornerRadius::same(6);
    let hairline = Stroke::new(1.0, t.separator);

    v.override_text_color = None;
    v.panel_fill = t.chrome;
    v.window_fill = t.popover;
    v.window_stroke = hairline;
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.faint_bg_color = t.group;
    v.extreme_bg_color = t.control;
    v.text_edit_bg_color = Some(t.control);
    v.hyperlink_color = t.accent;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.danger;
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 40 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 3],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 30 }),
    };
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.chrome;
    w.noninteractive.weak_bg_fill = t.chrome;
    w.noninteractive.bg_stroke = hairline;
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.label);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = t.control;
    w.inactive.weak_bg_fill = t.control;
    w.inactive.bg_stroke = Stroke::new(1.0, t.separator);
    w.inactive.fg_stroke = Stroke::new(1.0, t.label);
    w.inactive.corner_radius = radius;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = t.control_hover;
    w.hovered.weak_bg_fill = t.control_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, t.separator);
    w.hovered.fg_stroke = Stroke::new(1.0, t.label);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = t.control_active;
    w.active.weak_bg_fill = t.control_active;
    w.active.bg_stroke = Stroke::new(1.0, t.accent);
    w.active.fg_stroke = Stroke::new(1.0, t.label);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open.bg_fill = t.control_hover;
    w.open.weak_bg_fill = t.control_hover;
    w.open.bg_stroke = Stroke::new(1.0, t.separator);
    w.open.fg_stroke = Stroke::new(1.0, t.label);
    w.open.corner_radius = radius;
    v
}

fn style(base: &egui::Style, dark: bool) -> egui::Style {
    use egui::FontFamily::Proportional;
    let mut s = base.clone();
    s.visuals = visuals(dark);
    s.text_styles = [
        (
            TextStyle::Small,
            egui::FontId::new(size::CAPTION, Proportional),
        ),
        (TextStyle::Body, egui::FontId::new(size::BODY, Proportional)),
        (
            TextStyle::Button,
            egui::FontId::new(size::BODY, Proportional),
        ),
        (
            TextStyle::Heading,
            egui::FontId::new(size::TITLE, Proportional),
        ),
        (
            TextStyle::Monospace,
            egui::FontId::new(12.0, egui::FontFamily::Monospace),
        ),
    ]
    .into();
    let sp = &mut s.spacing;
    sp.item_spacing = vec2(GRID, GRID / 2.0);
    sp.button_padding = vec2(GRID, GRID / 2.0);
    sp.window_margin = egui::Margin::same(16);
    sp.menu_margin = egui::Margin::same(6);
    sp.indent = 2.0 * GRID;
    sp.interact_size = vec2(5.0 * GRID, 3.0 * GRID);
    sp.combo_width = 20.0 * GRID;
    sp.text_edit_width = 30.0 * GRID;
    sp.icon_spacing = GRID / 2.0 + 2.0;
    s
}

/// 把这套外观装到浅色和深色两套样式上。只在第一次调用时生效。
pub(crate) fn install(ctx: &egui::Context) {
    let id = egui::Id::unique("ramo-hig-style");
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    crate::fonts::install(ctx);
    let motion = if mm_platform::reduce_motion() {
        0.0
    } else {
        0.14
    };
    for (theme, dark) in [(egui::Theme::Light, false), (egui::Theme::Dark, true)] {
        ctx.style_mut_of(theme, |s| {
            *s = style(s, dark);
            s.animation_time = s.animation_time.min(motion);
        });
    }
}

/// 小窗口第一次打开的位置：让开菜单栏和工具栏。
pub(crate) const BELOW_BARS: [f32; 2] = [16.0, 88.0];

/// 检查器、对话框里的分组标题：小号、次要颜色、加粗。
pub(crate) fn section_title(ui: &mut egui::Ui, text: &str) {
    let t = of(ui);
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(text)
            .size(size::CAPTION)
            .strong()
            .color(t.secondary),
    );
}

/// 圆角分组卡片：浅底、细边框，内容四周留一格。
pub(crate) fn group<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = of(ui);
    egui::Frame::new()
        .fill(t.group)
        .stroke(Stroke::new(1.0, t.separator))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// 弹窗按上一帧的大小居中。大小刚变过就再画一帧，不然停在没居中的地方，
/// 等鼠标一动才跳回来，第一下点空。
pub(crate) fn settle(ctx: &egui::Context, window: &egui::Response) {
    let id = window.id.with("settled");
    let before = ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or(id, egui::Rect::NOTHING);
        std::mem::replace(slot, window.rect)
    });
    if before != window.rect {
        ctx.request_repaint();
    }
}

/// 细分隔线（1px，分隔线颜色），上下各留半格。
pub(crate) fn hairline(ui: &mut egui::Ui) {
    let t = of(ui);
    ui.add_space(GRID / 2.0);
    let rect = ui.available_rect_before_wrap();
    let y = rect.top();
    ui.painter()
        .hline(rect.x_range(), y, Stroke::new(1.0, t.separator));
    ui.add_space(GRID / 2.0 + 1.0);
}

/// 分段控件：一排互斥的选项，选中的一段用强调色。返回被点的那一项。
/// 每一段的无障碍名称就是它的文字，测试和读屏都靠它找到。
pub(crate) fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    current: Option<T>,
    options: &[(T, &str)],
) -> Option<T> {
    let t = of(ui);
    let mut picked = None;
    egui::Frame::new()
        .fill(t.control_active.gamma_multiply(0.6))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal_wrapped(|ui| {
                for &(value, label) in options {
                    let selected = current == Some(value);
                    let text = egui::RichText::new(label).size(12.0).color(if selected {
                        t.label
                    } else {
                        t.secondary
                    });
                    let button = egui::Button::selectable(selected, text)
                        .fill(if selected {
                            t.group
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0, t.separator)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(5))
                        .min_size(vec2(0.0, 2.5 * GRID));
                    if ui.add(button).clicked() {
                        picked = Some(value);
                    }
                }
            });
        });
    picked
}

/// 空状态：居中的一句说明加一句下一步提示（灰色，不抢眼）。
pub(crate) fn empty_state(ui: &mut egui::Ui, title: &str, hint: &str) {
    let t = of(ui);
    ui.add_space(GRID * 3.0);
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(size::BODY)
                .color(t.secondary),
        );
        if !hint.is_empty() {
            ui.add_space(GRID / 2.0);
            ui.label(
                egui::RichText::new(hint)
                    .size(size::CAPTION)
                    .color(t.tertiary),
            );
        }
    });
    ui.add_space(GRID * 3.0);
}
