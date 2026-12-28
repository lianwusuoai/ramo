//! 画一页幻灯片，以及格式面板里的演说设置。配色和版式都是千枝自己的。

use crate::i18n::tr;
use crate::{App, panel, theme};
use eframe::egui::{self, Align2, Color32, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use mm_session::commands::{PitchOptions, Slide};
use serde_json::json;
use std::sync::Arc;

pub(crate) const THEMES: &[(&str, &str)] = &[
    ("默认深蓝", "auto"),
    ("经典", "classic"),
    ("简约", "minimal"),
    ("深色", "dark"),
    ("浅色", "light"),
    ("缤纷", "vibrant"),
    ("学术", "academic"),
];
const RATIOS: &[(&str, &str)] = &[
    ("跟随窗口", "auto"),
    ("16:9", "16:9"),
    ("4:3", "4:3"),
    ("9:16", "9:16"),
    ("3:4", "3:4"),
    ("1:1", "1:1"),
];
const DELIVERIES: &[(&str, &str)] = &[
    ("一次全部出现", "allAtOnce"),
    ("逐条出现", "byBranch"),
    ("逐条出现并展开讲", "byTopic"),
];
const LAYOUTS: &[(&str, &str)] = &[
    ("自动", "auto"),
    ("只有标题", "title"),
    ("左右分栏", "split"),
    ("标题加列表", "list"),
    ("图片为主", "gallery"),
    ("大字", "focus"),
];
const LISTS: &[(&str, &str)] = &[
    ("自动", "auto"),
    ("圆点", "bullet"),
    ("编号", "numbered"),
    ("卡片", "card"),
    ("网格", "grid"),
    ("时间轴", "timeline"),
];
const PICTURES: &[(&str, &str)] = &[
    ("自动", "auto"),
    ("左边", "left"),
    ("右边", "right"),
    ("上边", "top"),
    ("下边", "bottom"),
    ("铺满背景", "background"),
];

struct Look {
    paper: Color32,
    title: Color32,
    text: Color32,
    card: Color32,
    accents: &'static [u32],
}

const LEVELS: &[(&str, &str)] = &[
    ("默认", "auto"),
    ("只有标题", "0"),
    ("一层", "1"),
    ("两层", "2"),
];

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn look(name: &str) -> Look {
    let (paper, title, text, card, accents): (_, _, _, _, &'static [u32]) = match name {
        "classic" => (0xFAF7F0, 0x2B2F36, 0x4A4F57, 0xEFE9DC, &[0xB23A2E]),
        "minimal" => (0xFFFFFF, 0x111111, 0x444444, 0xF3F3F3, &[0x111111]),
        "dark" => (0x141416, 0xFFFFFF, 0xC9CBD1, 0x24252A, &[0x7C9CFF]),
        "light" => (0xF3F7FC, 0x17324D, 0x3C5670, 0xFFFFFF, &[0x2F7DD1]),
        "vibrant" => (
            0xFFF6DF,
            0x3A2350,
            0x4B3A5C,
            0xFFFFFF,
            &[0xF05D5E, 0xF2A541, 0x3FA796, 0x5B6CD9, 0xB95CC4],
        ),
        "academic" => (0xFFFFFF, 0x1F3A2E, 0x37473F, 0xEAF1EC, &[0x2E6B4F]),
        _ => (0x141428, 0xFFFFFF, 0xD0D4E4, 0x22223C, &[0xF5C542]),
    };
    Look {
        paper: rgb(paper),
        title: rgb(title),
        text: rgb(text),
        card: rgb(card),
        accents,
    }
}

/// 幻灯片在窗口里的位置：按比例取最大的一块。
fn page_rect(area: Rect, ratio: &str) -> Rect {
    let Some((w, h)) = ratio
        .split_once(':')
        .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
    else {
        return area;
    };
    let scale = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), vec2(w, h) * scale)
}

/// 从 `size` 往小里试，直到这段文字放得进 `room`。
fn fit(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    room: Vec2,
    color: Color32,
    align: egui::Align,
) -> Arc<egui::Galley> {
    let mut size = size.max(8.0);
    loop {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            egui::FontId::proportional(size),
            color,
            room.x.max(1.0),
        );
        job.halign = align;
        let galley = painter.layout_job(job);
        if size <= 8.0 || (galley.size().y <= room.y && galley.size().x <= room.x + 1.0) {
            return galley;
        }
        size = (size * 0.88).max(8.0);
    }
}

/// 把文字放进 `rect`，垂直居中。同时登记无障碍名称，读屏能念出来。
fn put(ui: &egui::Ui, rect: Rect, text: &str, size: f32, color: Color32, align: egui::Align) {
    put_at(ui, rect, text, size, color, align, 0.5);
}

/// `down` 是文字在 `rect` 里靠下多少：0 贴顶，0.5 居中。
fn put_at(
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    align: egui::Align,
    down: f32,
) {
    if rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let galley = fit(&painter, text, size, rect.size(), color, align);
    let x = match align {
        egui::Align::Min => rect.left(),
        egui::Align::Center => rect.center().x,
        egui::Align::Max => rect.right(),
    };
    let top = rect.top() + (rect.height() - galley.size().y).max(0.0) * down;
    painter.galley(pos2(x, top), galley, color);
    ui.interact(
        rect,
        ui.scope_id()
            .with((rect.min.x as i32, rect.min.y as i32, text)),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// 按比例缩放，居中放进 `rect`；`cover` 时铺满并裁掉多余的。
fn picture(painter: &egui::Painter, texture: &egui::TextureHandle, rect: Rect, cover: bool) {
    let size = texture.resolution_vec2();
    if size.x < 1.0 || size.y < 1.0 {
        return;
    }
    let (x, y) = (rect.width() / size.x, rect.height() / size.y);
    let scale = if cover { x.max(y) } else { x.min(y) };
    let to = Rect::from_center_size(rect.center(), size * scale);
    painter
        .with_clip_rect(rect.intersect(painter.clip_rect()))
        .image(
            texture.id(),
            to,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
}

fn list(ui: &egui::Ui, rect: Rect, slide: &Slide, shown: usize, unit: f32, look: &Look) {
    let count = slide.items.len();
    if count == 0 || rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let accent = |i: usize| rgb(look.accents[i % look.accents.len()]);
    let items = || slide.items.iter().enumerate().take(shown);
    let painter = ui.painter();
    let gap = unit * 10.0;
    match slide.list {
        "timeline" if rect.width() > rect.height() => {
            let step = rect.width() / count as f32;
            let y = rect.top() + rect.height() * 0.3;
            painter.hline(rect.x_range(), y, Stroke::new(unit * 3.0, look.card));
            for (i, item) in items() {
                let x = rect.left() + step * (i as f32 + 0.5);
                painter.circle_filled(pos2(x, y), unit * 9.0, accent(i));
                let cell = Rect::from_min_max(
                    pos2(x - step / 2.0 + gap / 2.0, y + unit * 18.0),
                    pos2(x + step / 2.0 - gap / 2.0, rect.bottom()),
                );
                let cell = cell.with_max_y(cell.top() + cell.height().min(unit * 120.0));
                put_at(
                    ui,
                    cell,
                    item,
                    unit * 24.0,
                    look.text,
                    egui::Align::Center,
                    0.0,
                );
            }
        }
        "grid" => {
            let columns = (count as f32).sqrt().ceil().clamp(1.0, 4.0) as usize;
            let rows = count.div_ceil(columns);
            let cell = vec2(rect.width() / columns as f32, rect.height() / rows as f32);
            for (i, item) in items() {
                let at =
                    rect.min + vec2(cell.x * (i % columns) as f32, cell.y * (i / columns) as f32);
                let card = Rect::from_min_size(at, cell).shrink(gap / 2.0);
                painter.rect_filled(card, unit * 10.0, look.card);
                painter.rect_filled(
                    card.with_max_y(card.top() + unit * 5.0),
                    unit * 2.0,
                    accent(i),
                );
                put(
                    ui,
                    card.shrink(gap),
                    item,
                    unit * 26.0,
                    look.text,
                    egui::Align::Center,
                );
            }
        }
        style => {
            // 太多条就分栏，一栏放不下时字才变小。
            let fits = (rect.height() / (unit * 30.0)).floor().max(1.0) as usize;
            let columns = count.div_ceil(fits).clamp(1, 3);
            let rows = count.div_ceil(columns);
            let height = (rect.height() / rows as f32).min(
                unit * if rect.height() > rect.width() {
                    90.0
                } else {
                    62.0
                },
            );
            let width = rect.width() / columns as f32;
            let top = rect.top() + (rect.height() - height * rows as f32).max(0.0) * 0.3;
            for (i, item) in items() {
                let row = Rect::from_min_size(
                    pos2(
                        rect.left() + width * (i / rows) as f32,
                        top + height * (i % rows) as f32,
                    ),
                    vec2(width - gap, height),
                );
                let size = (height * 0.5).min(unit * 28.0);
                let mark = pos2(row.left() + unit * 14.0, row.center().y);
                match style {
                    "card" => {
                        let card = row.shrink2(vec2(0.0, (height * 0.08).min(gap / 2.0)));
                        painter.rect_filled(card, unit * 8.0, look.card);
                        painter.rect_filled(
                            card.with_max_x(card.left() + unit * 6.0),
                            unit * 3.0,
                            accent(i),
                        );
                    }
                    "numbered" => {
                        painter.text(
                            mark,
                            Align2::CENTER_CENTER,
                            i + 1,
                            egui::FontId::proportional(size),
                            accent(i),
                        );
                    }
                    "timeline" => {
                        if i + 1 < count && i % rows + 1 < rows {
                            painter.line_segment(
                                [mark, mark + vec2(0.0, height)],
                                Stroke::new(unit * 2.0, look.card),
                            );
                        }
                        painter.circle_filled(mark, unit * 7.0, accent(i));
                    }
                    _ => {
                        painter.circle_filled(mark, (size * 0.16).max(2.0), accent(i));
                    }
                }
                let text = Rect::from_min_max(
                    pos2(row.left() + unit * 36.0, row.top() + 1.0),
                    pos2(row.right() - unit * 4.0, row.bottom() - 1.0),
                );
                put(ui, text, item, size, look.text, egui::Align::Min);
            }
        }
    }
}

/// 在 `area` 里画一页。
pub(crate) fn draw(
    ui: &egui::Ui,
    area: Rect,
    options: &PitchOptions,
    slide: &Slide,
    shown: usize,
    parent: Option<&str>,
    image: Option<&egui::TextureHandle>,
) {
    let look = look(options.theme);
    let page = page_rect(area, options.aspect_ratio);
    let unit = page.width().min(page.height()) / 540.0;
    let painter = ui.painter().with_clip_rect(page.intersect(ui.clip_rect()));
    painter.rect_filled(page, 0.0, look.paper);
    let mut title_color = look.title;
    let mut inner = page.shrink(unit * 44.0);

    let position = match slide.image_position {
        "auto" if page.width() >= page.height() => "right",
        "auto" => "top",
        p => p,
    };
    let mut layout = match slide.layout {
        "auto" if slide.items.is_empty() => "title",
        "auto" => "list",
        l => l,
    };
    if layout == "gallery" && image.is_none() {
        layout = "list";
    }
    let mut text_look = Look { ..look };
    if let Some(texture) = image {
        let split = |rect: &mut Rect| {
            let gap = unit * 24.0;
            let (w, h) = (rect.width() * 0.42, rect.height() * 0.45);
            let mut frame = *rect;
            match position {
                "left" => {
                    frame.max.x = frame.min.x + w;
                    rect.min.x = frame.max.x + gap;
                }
                "top" => {
                    frame.max.y = frame.min.y + h;
                    rect.min.y = frame.max.y + gap;
                }
                "bottom" => {
                    frame.min.y = frame.max.y - h;
                    rect.max.y = frame.min.y - gap;
                }
                _ => {
                    frame.min.x = frame.max.x - w;
                    rect.max.x = frame.min.x - gap;
                }
            }
            frame
        };
        if layout == "gallery" {
            let frame = inner.with_max_y(inner.bottom() - unit * 80.0);
            picture(&painter, texture, frame, false);
            inner.min.y = frame.bottom() + unit * 12.0;
        } else if position == "background" {
            picture(&painter, texture, page, true);
            // 图片上盖一层暗色，字才看得清。
            painter.rect_filled(page, 0.0, Color32::from_black_alpha(150));
            title_color = Color32::WHITE;
            text_look.text = Color32::WHITE;
            text_look.card = Color32::from_black_alpha(120);
        } else {
            let frame = split(&mut inner);
            picture(&painter, texture, frame, false);
        }
    } else {
        decorate(&painter, page, unit, options.theme, &look);
    }

    if let Some(parent) = parent {
        let line = Rect::from_min_max(
            pos2(inner.left(), page.top() + unit * 14.0),
            pos2(inner.right(), page.top() + unit * 34.0),
        );
        put(
            ui,
            line,
            parent,
            unit * 14.0,
            text_look.text.gamma_multiply(0.75),
            egui::Align::Min,
        );
    }
    match layout {
        "split" => {
            let middle = inner.left() + inner.width() * 0.38;
            put(
                ui,
                inner.with_max_x(middle - unit * 16.0),
                &slide.title,
                unit * 44.0,
                title_color,
                egui::Align::Min,
            );
            painter.vline(
                middle,
                inner.shrink(unit * 40.0).y_range(),
                Stroke::new(unit * 3.0, rgb(look.accents[0])),
            );
            let rest = inner.with_min_x(middle + unit * 20.0);
            list(ui, rest, slide, shown, unit, &text_look);
        }
        "list" => {
            let head = inner.with_max_y(inner.top() + (inner.height() * 0.24).min(unit * 110.0));
            put(
                ui,
                head,
                &slide.title,
                unit * 42.0,
                title_color,
                egui::Align::Min,
            );
            let rule = head.bottom() + unit * 4.0;
            painter.rect_filled(
                Rect::from_min_size(pos2(inner.left(), rule), vec2(unit * 64.0, unit * 5.0)),
                unit * 2.0,
                rgb(look.accents[0]),
            );
            let rest = inner.with_min_y(rule + unit * 24.0);
            list(ui, rest, slide, shown, unit, &text_look);
        }
        layout => {
            let size = if layout == "focus" { 92.0 } else { 60.0 };
            put(
                ui,
                inner,
                &slide.title,
                unit * size,
                title_color,
                egui::Align::Center,
            );
        }
    }
    if options.branding
        && let Some(text) = &options.branding_text
    {
        let line = Rect::from_min_max(
            pos2(page.left() + unit * 44.0, page.bottom() - unit * 32.0),
            pos2(page.right() - unit * 20.0, page.bottom() - unit * 12.0),
        );
        put(
            ui,
            line,
            text,
            unit * 13.0,
            text_look.text.gamma_multiply(0.7),
            egui::Align::Max,
        );
    }
}

fn decorate(painter: &egui::Painter, page: Rect, unit: f32, theme: &str, look: &Look) {
    let accent = rgb(look.accents[0]);
    match theme {
        "classic" => {
            painter.rect_filled(page.with_max_x(page.left() + unit * 12.0), 0.0, accent);
        }
        "academic" => {
            painter.rect_filled(page.with_max_y(page.top() + unit * 10.0), 0.0, accent);
            painter.rect_stroke(
                page.shrink(unit * 22.0)
                    .with_min_y(page.top() + unit * 40.0),
                0.0,
                Stroke::new(unit, look.card),
                StrokeKind::Inside,
            );
        }
        "vibrant" => {
            let spots = [
                (page.right_top(), 90.0),
                (page.left_bottom(), 70.0),
                (page.left_bottom() + vec2(unit * 150.0, 0.0), 24.0),
                (page.left_top() + vec2(unit * 130.0, 0.0), 26.0),
            ];
            for (i, (at, r)) in spots.into_iter().enumerate() {
                painter.circle_filled(at, unit * r, rgb(look.accents[i]).gamma_multiply(0.85));
            }
        }
        _ => {}
    }
}

impl App {
    /// 格式面板的「演说」页。
    pub(crate) fn pitch_controls(&mut self, ui: &mut egui::Ui) -> panel::Pick {
        self.session.restore_pitch();
        let mut pick: panel::Pick = None;
        let options = &self.session.view().pitch_options;
        ui.add_space(theme::GRID);
        theme::section_title(ui, tr("整场演说"));
        let row = |ui: &mut egui::Ui,
                   label: &str,
                   current: &str,
                   choices: &[(&str, &str)],
                   first: &str| {
            ui.push_id(label, |ui| {
                // 「默认」就是第一项，不重复列一遍。
                let rest = &choices[1..];
                let own = Some(current).filter(|c| *c != choices[0].1);
                panel::choice(ui, label, own, rest, first)
                    .map(|v| v.unwrap_or_else(|| choices[0].1.to_owned()))
            })
            .inner
        };
        let all = [
            ("pitch.theme", "theme", tr("风格"), options.theme, THEMES),
            (
                "pitch.aspectRatio",
                "ratio",
                tr("画面比例"),
                options.aspect_ratio,
                RATIOS,
            ),
            (
                "pitch.delivery",
                "mode",
                tr("出现方式"),
                options.delivery,
                DELIVERIES,
            ),
            (
                "pitch.layout",
                "layout",
                tr("版式"),
                options.default_layout,
                LAYOUTS,
            ),
            (
                "pitch.listSlide",
                "style",
                tr("列表样式"),
                options.default_list_slide,
                LISTS,
            ),
            (
                "pitch.imagePosition",
                "position",
                tr("图片位置"),
                options.default_image_position,
                PICTURES,
            ),
        ];
        for (command, param, label, current, choices) in all {
            if let Some(value) = row(ui, label, current, choices, choices[0].0) {
                pick = Some((command, json!({ param: value })));
            }
        }
        let mut summary = options.summary_slide;
        if ui.checkbox(&mut summary, tr("结尾总结页")).clicked() {
            pick = Some(("pitch.summarySlide", json!({"enabled": summary})));
        }
        let id = ui.scope_id().with("pitch-signature");
        let saved = options.branding_text.clone().unwrap_or_default();
        let mut text = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| saved.clone());
        ui.horizontal(|ui| {
            let label = ui.label(tr("落款"));
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .hint_text(tr("例如公司名，留空不显示"))
                        .desired_width(150.0),
                )
                .labelled_by(label.id);
            if edit.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
            } else if edit.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(id));
                if text != saved {
                    pick = Some(("pitch.branding", json!({"enabled": true, "text": text})));
                }
            }
        });
        let Some(topic) = self.selected_id() else {
            ui.weak(tr("选中一个主题，可以单独设置它那一页"));
            return pick;
        };
        ui.add_space(theme::GRID);
        theme::section_title(ui, tr("选中的这一页"));
        ui.push_id("own", |ui| {
            let own = [
                (
                    "pitch.layout",
                    "layout",
                    tr("版式"),
                    options.layouts.get(&topic),
                    LAYOUTS,
                ),
                (
                    "pitch.listSlide",
                    "style",
                    tr("列表样式"),
                    options.list_slides.get(&topic),
                    LISTS,
                ),
                (
                    "pitch.imagePosition",
                    "position",
                    tr("图片位置"),
                    options.image_positions.get(&topic),
                    PICTURES,
                ),
            ];
            for (command, param, label, current, choices) in own {
                let current = current.copied().unwrap_or(choices[0].1);
                if let Some(value) = row(ui, label, current, choices, choices[0].0) {
                    pick = Some((command, json!({"topic": topic, param: value})));
                }
            }
            let levels = self
                .selected_key()
                .and_then(|k| self.session.slide_levels(k));
            let current = match levels {
                None => "auto",
                Some(0) => "0",
                Some(1) => "1",
                Some(_) => "2",
            };
            if let Some(value) = row(ui, tr("放几层下级"), current, LEVELS, LEVELS[0].0) {
                let mut args = json!({"topic": topic});
                if let Ok(n) = value.parse::<u8>() {
                    args["levels"] = json!(n);
                }
                pick = Some(("pitch.slideLevels", args));
            }
            let mut shown = !options.hidden_topics.contains(&topic);
            let is_root = self.selected_topic().is_some_and(|t| t.parent().is_none());
            if ui
                .add_enabled(!is_root, egui::Checkbox::new(&mut shown, tr("单独成页")))
                .clicked()
            {
                pick = Some((
                    "pitch.topicSlide",
                    json!({"topic": topic, "enabled": shown}),
                ));
            }
        });
        pick
    }
}
