//! 生长回放：导图从中心主题一枝一枝长出来，画布下方一条播放栏。
//!
//! 每一帧都是一份只含已长出部分的布局，换进画布照常画，所以样式和平时完全一样。
//! 播放时画布只看不改；导图一有变化就退出回放。

use crate::canvas::View;
use crate::i18n::{message, tr};
use crate::{App, measure, theme, viewport_index};
use eframe::egui;
use mm_layout::{Growth, Metrics, growth_seconds, layout_branch};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

const SPEEDS: [(f32, &str); 4] = [(0.5, "0.5×"), (1.0, "1×"), (2.0, "2×"), (4.0, "4×")];

pub(crate) struct GrowthView {
    /// 排好的动画，第一帧才算，要用窗口的字体量字。
    growth: Option<Growth>,
    /// 只播这个主题和它的下级。
    topic: Option<String>,
    at: f32,
    playing: bool,
    speed: f32,
    aspect: &'static str,
    /// 开始时的文档版本、画布和文档序号，变了就退出。
    stamp: (u64, usize, u64),
    /// 退出后回到原来的位置和选中的主题。
    view: View,
    selected: Option<String>,
}

struct Recording {
    path: PathBuf,
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    result: Receiver<Result<Option<serde_json::Value>, mm_session::CommandError>>,
}

/// 正在后台导出的那一段。退出回放后照样录完。
#[derive(Default)]
pub(crate) struct GrowthExport(Option<Recording>);

impl App {
    pub(crate) fn start_growth(&mut self) {
        self.commit_edit();
        self.stop_growth();
        // 选中了带下级的主题，就只播这一支。
        let topic = self
            .selected_topic()
            .filter(|t| t.parent().is_some() && !t.children().is_empty())
            .map(|t| t.id.clone());
        let selected = self.selected().map(str::to_owned);
        self.select_one(None);
        self.growth = Some(GrowthView {
            growth: None,
            topic,
            at: 0.0,
            playing: true,
            speed: 1.0,
            aspect: "16:9",
            stamp: (self.session.doc().revision(), self.sheet, self.epoch),
            view: self.view,
            selected,
        });
    }

    pub(crate) fn stop_growth(&mut self) {
        let Some(player) = self.growth.take() else {
            return;
        };
        // 画布里还是回放的最后一帧，重新排版。
        self.layout = None;
        self.layout_stamp = None;
        if player.stamp.1 == self.sheet && player.stamp.2 == self.epoch {
            self.view = player.view;
            if self.selected.is_none() {
                self.select_one(player.selected);
            }
        }
    }

    /// 导图改了、换了画布、进了大纲，回放就结束。要赶在重新排版之前。
    pub(crate) fn check_growth(&mut self) {
        let now = (self.session.doc().revision(), self.sheet, self.epoch);
        let view = self.session.view();
        let away = view.outliner || view.zen.is_some() || view.review.is_some();
        if self.growth.as_ref().is_some_and(|p| p.stamp != now || away) {
            self.stop_growth();
        }
    }

    /// 把这一刻的画面换进画布。
    pub(crate) fn growth_frame(&mut self, ctx: &egui::Context) {
        let Some(player) = self.growth.as_mut() else {
            return;
        };
        if player.growth.is_none() {
            let doc = self.session.doc();
            let full = match player.topic.as_deref().and_then(|id| doc.find(id)) {
                Some(key) => {
                    let direct = measure::EguiMeasurer::new(ctx);
                    let measurer: &dyn mm_layout::TextMeasurer = match &self.dimensions {
                        Some(m) => m,
                        None => &direct,
                    };
                    layout_branch(doc, self.sheet, Some(key), measurer, &Metrics::default())
                }
                None => self.layout.take(),
            };
            let Some(full) = full else {
                self.stop_growth();
                return;
            };
            let seconds = growth_seconds(full.nodes.len());
            player.growth = Some(Growth::new(full, seconds));
        }
        let Some(growth) = &player.growth else {
            return;
        };
        if player.playing {
            let step = ctx.input(|i| i.stable_dt).min(0.1) * player.speed;
            player.at = (player.at + step).min(growth.seconds());
            player.playing = player.at < growth.seconds();
            ctx.request_repaint();
        }
        let frame = growth.frame(player.at);
        self.viewport_index = viewport_index::ViewportIndex::build(&frame);
        self.layout = Some(frame);
    }

    /// 回放时镜头由动画决定。返回真表示画布不用再管位置。
    pub(crate) fn growth_camera(&mut self, area: egui::Rect) -> bool {
        let Some((player, growth)) = self
            .growth
            .as_ref()
            .and_then(|p| Some((p, p.growth.as_ref()?)))
        else {
            return false;
        };
        let size = area.size().max(egui::vec2(1.0, 1.0));
        let camera = growth.camera(player.at, size.x / size.y);
        let zoom = size.x / camera.w;
        self.view.zoom = zoom;
        self.view.pan = -egui::vec2(camera.x + camera.w / 2.0, camera.y + camera.h / 2.0) * zoom;
        true
    }

    /// 专区、图例这类整张图的东西，长完才画。
    pub(crate) fn growth_unfinished(&self) -> bool {
        self.growth
            .as_ref()
            .is_some_and(|p| p.growth.as_ref().is_none_or(|g| !g.finished(p.at)))
    }

    pub(crate) fn growth_bar(&mut self, ui: &mut egui::Ui) {
        self.receive_growth_export();
        let Some(mut player) = self.growth.take() else {
            return;
        };
        let seconds = player.growth.as_ref().map_or(1.0, Growth::seconds);
        let busy = self.growth_export.0.is_some();
        let (mut close, mut export) = (false, None);
        egui::Panel::bottom("growth").show(ui, |ui| {
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                let label = if player.playing {
                    tr("暂停")
                } else if player.at >= seconds {
                    tr("重播")
                } else {
                    tr("播放")
                };
                if ui.button(label).clicked() {
                    player.toggle(seconds);
                }
                let right = 90.0;
                ui.spacing_mut().slider_width = (ui.available_width() - right).max(120.0);
                let slider =
                    ui.add(egui::Slider::new(&mut player.at, 0.0..=seconds).show_value(false));
                slider.widget_info(|| {
                    egui::WidgetInfo::slider(true, f64::from(player.at), tr("播放进度"))
                });
                if slider.changed() {
                    player.playing = false;
                }
                ui.label(format!("{:.0} / {seconds:.0} s", player.at));
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(speed) = theme::segmented(ui, Some(player.speed), &SPEEDS) {
                    player.speed = speed;
                }
                ui.separator();
                let shapes = [
                    ("16:9", tr("横屏")),
                    ("9:16", tr("竖屏")),
                    ("1:1", tr("方形")),
                ];
                if let Some(aspect) = theme::segmented(ui, Some(player.aspect), &shapes) {
                    player.aspect = aspect;
                }
                match &self.growth_export.0 {
                    Some(job) => {
                        let total = job.total.load(Ordering::Relaxed).max(1);
                        let done = job.done.load(Ordering::Relaxed);
                        ui.label(message("正在导出 {}%", &[&(done * 100 / total)]));
                        if ui.button(tr("停止导出")).clicked() {
                            job.stop.store(true, Ordering::Relaxed);
                        }
                    }
                    None => {
                        if ui.button(tr("导出视频…")).clicked() {
                            export = Some("mp4");
                        }
                        if ui.button(tr("导出动图…")).clicked() {
                            export = Some("gif");
                        }
                    }
                }
                if ui.button(tr("退出回放")).clicked() {
                    close = true;
                }
            });
            ui.add_space(theme::GRID);
        });
        if busy {
            // 进度是后台线程在走，隔一会儿看一眼。
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        let wanted = export.map(|kind| (kind, player.topic.clone(), player.aspect));
        if wanted.is_some() {
            player.playing = false;
        }
        self.growth = Some(player);
        if close {
            self.stop_growth();
        }
        if let Some((kind, topic, aspect)) = wanted {
            self.export_growth(ui.ctx(), kind, topic, aspect);
        }
    }

    fn export_growth(
        &mut self,
        ctx: &egui::Context,
        kind: &str,
        topic: Option<String>,
        aspect: &str,
    ) {
        let name = if kind == "gif" {
            tr("生长回放.gif")
        } else {
            tr("生长回放.mp4")
        };
        let Some(path) = self.dialogs.save(name, kind) else {
            return;
        };
        // 覆盖与否系统的保存对话框已经问过。
        let mut args = mm_session::Args::new();
        args.insert("path".into(), json!(path.display().to_string()));
        args.insert("sheet".into(), json!(self.sheet));
        args.insert("aspect".into(), json!(aspect));
        args.insert("overwrite".into(), json!(true));
        if let Some(topic) = topic {
            args.insert("topic".into(), json!(topic));
        }
        let job = match self.session.growth_job(&args) {
            Ok(job) => job,
            Err(e) => {
                self.status = Some(crate::i18n::explain(&e.to_string()));
                return;
            }
        };
        let (done, total) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(1)));
        let stop = Arc::new(AtomicBool::new(false));
        let (send, result) = channel();
        let (at, all, halt, wake) = (done.clone(), total.clone(), stop.clone(), ctx.clone());
        let started = std::thread::Builder::new()
            .name("growth-export".into())
            .spawn(move || {
                let outcome = job.run(&|n, of| {
                    at.store(n, Ordering::Relaxed);
                    all.store(of, Ordering::Relaxed);
                    !halt.load(Ordering::Relaxed)
                });
                if send.send(outcome).is_ok() {
                    wake.request_repaint();
                }
            });
        match started {
            Ok(_) => {
                self.growth_export.0 = Some(Recording {
                    path,
                    done,
                    total,
                    stop,
                    result,
                });
            }
            Err(e) => self.status = Some(message("无法导出：{e}", &[&e])),
        }
    }

    /// 导出完了告诉用户。每帧调用，便宜。
    pub(crate) fn receive_growth_export(&mut self) {
        let Some(job) = &self.growth_export.0 else {
            return;
        };
        let outcome = match job.result.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.status = Some(tr("导出没有完成，请再试一次").into());
                self.growth_export.0 = None;
                return;
            }
        };
        self.status = Some(match outcome {
            Ok(Some(done)) if done["codec"] == "mjpeg" => message(
                "已导出到 {}。这台电脑没有 ffmpeg，视频在手机上可能放不了；装好后再导出一次，或改用动图",
                &[&job.path.display()],
            ),
            Ok(Some(_)) => message("已导出到 {}", &[&job.path.display()]),
            Ok(None) => tr("已停止导出").into(),
            Err(e) => crate::i18n::explain(&e.to_string()),
        });
        self.growth_export.0 = None;
    }

    /// 回放时的按键。返回真表示已经处理，别的快捷键不再响应。
    pub(crate) fn growth_keys(&mut self, ctx: &egui::Context) -> bool {
        let Some(player) = self.growth.as_mut() else {
            return false;
        };
        let seconds = player.growth.as_ref().map_or(1.0, Growth::seconds);
        let (space, left, right, escape) = ctx.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            // 看动画时误按这些键不该改到导图。
            pressed(egui::Key::Tab);
            pressed(egui::Key::Enter);
            pressed(egui::Key::Delete);
            pressed(egui::Key::Backspace);
            let keys = (
                pressed(egui::Key::Space),
                pressed(egui::Key::ArrowLeft),
                pressed(egui::Key::ArrowRight),
                pressed(egui::Key::Escape),
            );
            i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
            keys
        });
        if space {
            player.toggle(seconds);
        }
        if left || right {
            player.playing = false;
            player.at = (player.at + if right { 1.0 } else { -1.0 }).clamp(0.0, seconds);
        }
        if escape {
            self.stop_growth();
        }
        space || left || right || escape
    }
}

impl GrowthView {
    fn toggle(&mut self, seconds: f32) {
        if !self.playing && self.at >= seconds {
            self.at = 0.0;
        }
        self.playing = !self.playing;
    }
}
