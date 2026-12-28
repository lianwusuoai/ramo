//! 裁剪主题图片：在原图上拖框，或者直接填四边裁掉的百分比。确定后才改导图。

use crate::App;
use crate::file_tools::Tool;
use crate::i18n::tr;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};
use serde_json::json;

/// 图片显示区的大小。
const AREA: Vec2 = Vec2::new(480.0, 340.0);
/// 离边多近算抓住了这条边。
const GRAB: f32 = 12.0;

#[derive(Default)]
pub(crate) struct Crop {
    topic: String,
    epoch: u64,
    entry: String,
    /// 从左、上、右、下裁掉的比例。
    cut: [f64; 4],
    /// 正在拖哪几条边；都不是而在框里时四条一起，就是移动整个框。
    held: [bool; 4],
}

/// 按下的位置抓住了哪几条边。
fn grabbed(frame: Rect, at: Pos2) -> [bool; 4] {
    let near = |a: f32, b: f32| (a - b).abs() <= GRAB;
    let mut held = [
        near(at.x, frame.left()),
        near(at.y, frame.top()),
        near(at.x, frame.right()),
        near(at.y, frame.bottom()),
    ];
    // 框很窄时两条对边都够得着，只取更近的一条。
    for (a, b, near_first) in [
        (0, 2, at.x < frame.center().x),
        (1, 3, at.y < frame.center().y),
    ] {
        if held[a] && held[b] {
            held[a] = near_first;
            held[b] = !near_first;
        }
    }
    if !frame.expand(GRAB).contains(at) {
        return [false; 4];
    }
    if held == [false; 4] {
        return [true; 4];
    }
    held
}

/// 拖动 `by`（占整张图的比例）之后的裁剪。每个方向至少留下 2%。
fn dragged(cut: [f64; 4], held: [bool; 4], by: [f64; 2]) -> [f64; 4] {
    const LEAST: f64 = 0.02;
    let mut next = cut;
    for (axis, d) in by.into_iter().enumerate() {
        let (near, far) = (axis, axis + 2);
        match (held[near], held[far]) {
            (true, true) => {
                let d = d.clamp(-cut[near], cut[far]);
                next[near] = cut[near] + d;
                next[far] = cut[far] - d;
            }
            (true, false) => next[near] = (cut[near] + d).clamp(0.0, 1.0 - LEAST - cut[far]),
            (false, true) => next[far] = (cut[far] - d).clamp(0.0, 1.0 - LEAST - cut[near]),
            (false, false) => {}
        }
    }
    next
}

impl App {
    pub(crate) fn open_crop(&mut self) {
        self.commit_edit();
        if let Some(key) = self.selected_key()
            && let Some(now) = mm_session::commands::image_crop(&self.session, key)
            && let Some(topic) = self.id_of(key)
        {
            self.tool = Some(Tool::Crop(Box::new(Crop {
                topic,
                epoch: self.epoch,
                entry: now.entry,
                cut: now.cut,
                held: [false; 4],
            })));
        }
    }

    pub(crate) fn crop_window(
        &mut self,
        ctx: &egui::Context,
        mut form: Box<Crop>,
    ) -> Option<Box<Crop>> {
        self.session.doc().find(&form.topic)?;
        if self.epoch != form.epoch {
            return None;
        }
        let side = crate::image_loader::side_for(AREA.x.max(AREA.y) * ctx.pixels_per_point());
        self.images.want(&form.entry, side);
        let package = self.session.package();
        self.images
            .dispatch(ctx, |entry| package.entry_bytes(entry).ok().flatten());
        let texture = self.images.best(&form.entry, side).cloned();
        let mut open = true;
        let mut done = false;
        let window = egui::Window::new(tr("裁剪图片"))
            .id(egui::Id::unique("image-crop"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .resizable(false)
            .collapsible(false);
        window.show(ctx, |ui| {
            let (area, response) = ui.allocate_exact_size(AREA, egui::Sense::click_and_drag());
            if let Some(texture) = &texture {
                let size = texture.resolution_vec2();
                let scale = (area.width() / size.x).min(area.height() / size.y);
                let whole = Rect::from_center_size(area.center(), size * scale);
                form.drag(&response, whole);
                paint(ui.painter(), texture, whole, form.frame(whole));
                let over = response
                    .hover_pos()
                    .map(|at| grabbed(form.frame(whole), at));
                if let Some(held) = over.filter(|_| response.hovered()) {
                    ui.set_cursor_icon(cursor(held));
                }
            } else {
                ui.painter().text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    tr("正在读取图片…"),
                    egui::FontId::proportional(14.0),
                    crate::theme::of(ui).secondary,
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (i, name) in [tr("左边"), tr("上边"), tr("右边"), tr("下边")]
                    .into_iter()
                    .enumerate()
                {
                    let most = (98.0 - form.cut[(i + 2) % 4] * 100.0).max(0.0);
                    let mut percent = form.cut[i] * 100.0;
                    let label = ui.label(name);
                    let value = egui::DragValue::new(&mut percent)
                        .range(0.0..=most)
                        .max_decimals(1)
                        .suffix("%");
                    if ui.add(value).labelled_by(label.id).changed() {
                        form.cut[i] = percent / 100.0;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let ready = ui.add_enabled(texture.is_some(), egui::Button::new(tr("裁剪")));
                done = ready.clicked();
                if ui.button(tr("恢复原图")).clicked() {
                    form.cut = [0.0; 4];
                }
            });
        });
        if done {
            let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
            let [left, top, right, bottom] = form.cut.map(round);
            self.run(
                "image.crop",
                json!({"topic": form.topic, "left": left, "top": top, "right": right, "bottom": bottom}),
            );
            return None;
        }
        open.then_some(form)
    }
}

impl Crop {
    /// 留下的部分在屏幕上的位置。
    fn frame(&self, whole: Rect) -> Rect {
        let [l, t, r, b] = self.cut.map(|v| v as f32);
        Rect::from_min_max(
            whole.min + whole.size() * Vec2::new(l, t),
            whole.max - whole.size() * Vec2::new(r, b),
        )
    }

    fn drag(&mut self, response: &egui::Response, whole: Rect) {
        if response.drag_started()
            && let Some(at) = response.interact_pointer_pos()
        {
            // 拖动判定要先移开几个点，抓的是按下时的位置。
            self.held = grabbed(self.frame(whole), at - response.drag_delta());
        }
        if response.dragged() {
            let by = response.drag_delta() / whole.size();
            self.cut = dragged(self.cut, self.held, [f64::from(by.x), f64::from(by.y)]);
        }
    }
}

fn cursor(held: [bool; 4]) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match held {
        [true, true, true, true] => C::Move,
        [false, false, false, false] => C::Default,
        [true, true, ..] | [.., true, true] => C::ResizeNwSe,
        [true, _, _, true] | [_, true, true, _] => C::ResizeNeSw,
        [true, ..] | [_, _, true, _] => C::ResizeHorizontal,
        _ => C::ResizeVertical,
    }
}

fn paint(painter: &egui::Painter, texture: &egui::TextureHandle, whole: Rect, frame: Rect) {
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(texture.id(), whole, uv, Color32::WHITE);
    let shade = Color32::from_black_alpha(140);
    for part in [
        Rect::from_min_max(whole.min, Pos2::new(whole.right(), frame.top())),
        Rect::from_min_max(Pos2::new(whole.left(), frame.bottom()), whole.max),
        Rect::from_min_max(
            Pos2::new(whole.left(), frame.top()),
            Pos2::new(frame.left(), frame.bottom()),
        ),
        Rect::from_min_max(
            Pos2::new(frame.right(), frame.top()),
            Pos2::new(whole.right(), frame.bottom()),
        ),
    ] {
        painter.rect_filled(part, 0.0, shade);
    }
    painter.rect_stroke(
        frame,
        0.0,
        Stroke::new(2.0, Color32::WHITE),
        StrokeKind::Middle,
    );
    for corner in [
        frame.left_top(),
        frame.right_top(),
        frame.left_bottom(),
        frame.right_bottom(),
    ] {
        painter.circle(
            corner,
            5.0,
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_gray(90)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_edges_corners_and_the_whole_frame_stays_inside_the_picture() {
        let frame = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(300.0, 200.0));
        let corner = grabbed(frame, Pos2::new(98.0, 103.0));
        assert_eq!(corner, [true, true, false, false]);
        assert_eq!(grabbed(frame, Pos2::new(200.0, 150.0)), [true; 4]);
        assert_eq!(grabbed(frame, Pos2::new(20.0, 150.0)), [false; 4]);

        let start = [0.1, 0.2, 0.3, 0.0];
        let near = |a: [f64; 4], b: [f64; 4]| {
            assert!(
                a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9),
                "{a:?} {b:?}"
            );
        };
        near(dragged(start, corner, [0.1, -0.5]), [0.2, 0.0, 0.3, 0.0]);
        // 整个框往右下推，到边为止，大小不变。
        near(dragged(start, [true; 4], [0.9, 0.9]), [0.4, 0.2, 0.0, 0.0]);
        // 拖过头也留得下一条。
        let last = dragged(start, [true, false, false, false], [5.0, 0.0]);
        assert!(last[0] + last[2] <= 0.98 + 1e-9);
    }
}
