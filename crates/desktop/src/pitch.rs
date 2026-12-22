use super::{App, egui, json};
use crate::i18n::tr;
use crate::pitch_slide;

fn pitch_key(ctx: &egui::Context) -> Option<&'static str> {
    ctx.input_mut(|i| {
        let mut action = None;
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.alt || modifiers.command || modifiers.ctrl || modifiers.mac_cmd {
                return true;
            }
            let command = match (*key, modifiers.shift) {
                (egui::Key::Space | egui::Key::ArrowRight | egui::Key::ArrowDown, false) => {
                    Some("pitch.next")
                }
                (egui::Key::ArrowLeft | egui::Key::ArrowUp, false) => Some("pitch.prev"),
                (egui::Key::Escape | egui::Key::Q, false) => Some("pitch.exit"),
                (egui::Key::Questionmark, _) | (egui::Key::Slash, true) => {
                    Some("pitch.showShortcuts")
                }
                (egui::Key::ArrowRight, true) => Some("pitch.skipBranch"),
                (egui::Key::ArrowLeft, true) => Some("pitch.backParent"),
                (egui::Key::A, false) => Some("pitch.toggleAnimation"),
                _ => None,
            };
            action = action.or(command);
            command.is_none()
        });
        action
    })
}

impl App {
    /// 渲染演说窗口
    pub(super) fn pitch_window(&mut self, ctx: &egui::Context) {
        if self.session.view().pitch.is_none() {
            self.pitch_since = None;
            return;
        }
        let since = *self.pitch_since.get_or_insert_with(std::time::Instant::now);
        // 图片按需解码；演说窗口盖住画布时画布不会替它排。
        let side = crate::image_loader::side_for(1600.0);
        let current = |app: &Self| {
            let pitch = app.session.view().pitch.as_ref()?;
            pitch.slides.get(pitch.index)?.image.clone()
        };
        let entry = current(self);
        if let Some(entry) = &entry {
            self.images.want(entry, side);
            let package = self.session.package();
            self.images
                .dispatch(ctx, |entry| package.entry_bytes(entry).ok().flatten());
        }
        let options = &self.session.view().pitch_options;
        let Some(pitch) = &self.session.view().pitch else {
            return;
        };
        let image = entry
            .as_deref()
            .and_then(|entry| self.images.best(entry, side));
        let (index, total) = (pitch.index, pitch.slides.len());
        let slide = &pitch.slides[index];
        let parent = slide
            .parent
            .and_then(|p| pitch.slides.get(p))
            .map(|p| p.title.as_str());

        let builder = egui::ViewportBuilder::default()
            .with_title(tr("演说"))
            .with_inner_size([960.0, 540.0])
            .with_min_inner_size([400.0, 260.0])
            .with_fullscreen(pitch.full_screen);

        let action = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("pitch"),
            builder,
            |ui, class| {
                let mut action = pitch_key(ui.ctx());
                let mut end = class != egui::ViewportClass::EmbeddedWindow
                    && ui.input(|i| i.viewport().close_requested());
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(egui::Color32::BLACK))
                    .show(ui, |ui| {
                        let area = ui.max_rect();
                        // 点一下画面也前进。先登记，按钮盖在它上面。
                        if ui
                            .interact(area, ui.scope_id().with("page"), egui::Sense::click())
                            .clicked()
                        {
                            action = action.or(Some("pitch.next"));
                        }
                        ui.scope(|ui| {
                            fade(ui, index, pitch.animation);
                            pitch_slide::draw(
                                ui,
                                area,
                                options,
                                slide,
                                pitch.revealed,
                                parent,
                                image,
                            );
                        });
                        // 全屏时开场几秒后、鼠标停下就收起按钮，不挡画面。
                        let still = ui.input(|i| i.pointer.time_since_last_movement());
                        let settled = still > 2.5 && since.elapsed().as_secs_f32() > 4.0;
                        if pitch.full_screen && !pitch.shortcuts && settled {
                            return;
                        }
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs(3));
                        egui::Area::new(ui.scope_id().with("bar"))
                            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -12.0])
                            .show(ui.ctx(), |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    if pitch.shortcuts {
                                        for (key, desc) in mm_session::commands::pitch_keys() {
                                            ui.label(format!("{}  {}", tr(key), tr(desc)));
                                        }
                                        ui.separator();
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        for (label, command) in [
                                            ("上一步", "pitch.prev"),
                                            ("下一步", "pitch.next"),
                                            ("跳过分支", "pitch.skipBranch"),
                                            ("返回上级", "pitch.backParent"),
                                            ("快捷键", "pitch.showShortcuts"),
                                        ] {
                                            if ui.button(tr(label)).clicked() {
                                                action = Some(command);
                                            }
                                        }
                                        if ui
                                            .selectable_label(pitch.animation, tr("动效"))
                                            .clicked()
                                        {
                                            action = Some("pitch.toggleAnimation");
                                        }
                                        ui.label(format!("{}/{}", index + 1, total));
                                        end |= ui.button(tr("退出演说")).clicked();
                                    });
                                });
                            });
                    });
                if end { Some("pitch.exit") } else { action }
            },
        );
        if let Some(cmd) = action {
            self.run(cmd, json!({}));
            ctx.request_repaint();
        }
    }
}

// 只在切换页时淡入，当前页开关动效始终保持可见。
fn fade_frame(
    prev: Option<(usize, f64)>,
    index: usize,
    enabled: bool,
    now: f64,
) -> ((usize, f64), f32) {
    match prev {
        None => ((index, f64::NEG_INFINITY), 1.0),
        Some((prev_index, prev_start)) => {
            if !enabled {
                ((index, f64::NEG_INFINITY), 1.0)
            } else {
                let start = if index != prev_index { now } else { prev_start };
                let opacity = ((now - start) / 0.18).clamp(0.0, 1.0) as f32;
                ((index, start), opacity)
            }
        }
    }
}

fn fade(ui: &mut egui::Ui, index: usize, enabled: bool) {
    let now = ui.input(|i| i.time);
    let key = egui::Id::unique("pitch-fade");
    let prev = ui.data_mut(|d| d.get_temp::<(usize, f64)>(key));
    let (state, opacity) = fade_frame(prev, index, enabled, now);
    ui.data_mut(|d| d.insert_temp(key, state));
    ui.multiply_opacity(opacity);
    if opacity < 1.0 {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::fade_frame;
    #[test]
    fn first_frame_is_visible() {
        let ((idx, start), opacity) = fade_frame(None, 0, true, 1.0);
        assert_eq!(idx, 0);
        assert!(start.is_infinite() && start < 0.0);
        assert!((opacity - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn page_change_starts_fade() {
        let prev = Some((0, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 5.0);
        assert_eq!(idx, 1);
        assert!((start - 5.0).abs() < f64::EPSILON);
        assert!(opacity.abs() < f32::EPSILON);
    }

    #[test]
    fn halfway_opacity() {
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.09);
        assert_eq!(idx, 1);
        assert!((start - 0.0).abs() < f64::EPSILON);
        assert!((opacity - 0.5).abs() < 0.01);
    }

    #[test]
    fn finished_opacity() {
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.18);
        assert_eq!(idx, 1);
        assert!((start - 0.0).abs() < f64::EPSILON);
        assert!((opacity - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn disable_during_fade() {
        // 先开启并换页，产生 prev
        let prev = Some((1, 0.0_f64));
        let ((idx, start), opacity) = fade_frame(prev, 1, true, 0.05);
        assert_eq!(idx, 1);
        assert!(opacity > 0.0 && opacity < 1.0);

        // 关闭动效：返回完全可见，不闪
        let ((idx2, start2), opacity2) = fade_frame(Some((1, start)), 1, false, 0.06);
        assert_eq!(idx2, 1);
        assert!(start2.is_infinite() && start2 < 0.0);
        assert!((opacity2 - 1.0).abs() < f32::EPSILON);

        // 再开启：prev 的 start 为 NEG_INFINITY，elapsed 极大，opacity 钳位到 1.0，不闪
        let ((idx3, start3), opacity3) = fade_frame(Some((1, start2)), 1, true, 0.07);
        assert_eq!(idx3, 1);
        assert!(start3.is_infinite() && start3 < 0.0);
        assert!((opacity3 - 1.0).abs() < f32::EPSILON);
    }
}
