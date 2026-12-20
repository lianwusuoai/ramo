//! 在独立原生窗口回放平移和捏合，记录实际界面更新间隔。
//! 不移动系统指针，不发送全局按键，不写回输入文件。
//! 参数为压力文件、预期节点数、窗口左上角 x 和 y。显示器合成帧数需要独立采集。
use eframe::egui::{self, Event};
use mm_desktop::{Action, App};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

const STEPS: usize = 240;
const WARM: usize = 32;
struct Replay {
    app: App,
    tick: usize,
    start: Instant,
    previous: Instant,
    deltas: Vec<f64>,
    ui_times: Vec<f64>,
    changes: usize,
    completed: Rc<Cell<bool>>,
}

impl eframe::App for Replay {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
        input
            .events
            .push(Event::PointerMoved(egui::pos2(362., 335.)));
        if self.tick < WARM {
            return;
        }
        let i = self.tick - WARM;
        let forward = (i / 30).is_multiple_of(2);
        input.events.push(if i < STEPS {
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., if forward { 6. } else { -6. }),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            }
        } else {
            Event::Zoom(if forward { 1.012 } else { 1. / 1.012 })
        });
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let before = self.app.view();
        let begin = Instant::now();
        self.app.ui(ui);
        if ui.ctx().will_discard() {
            return;
        }
        let now = Instant::now();
        if self.tick >= WARM {
            let i = self.tick - WARM;
            if i.is_multiple_of(STEPS) {
                self.deltas.clear();
                self.ui_times.clear();
                self.changes = 0;
                self.start = self.previous;
            }
            let after = self.app.view();
            self.changes += usize::from(if i < STEPS {
                before.pan != after.pan
            } else {
                before.zoom != after.zoom
            });
            self.ui_times.push((now - begin).as_secs_f64() * 1000.);
            self.deltas
                .push((now - self.previous).as_secs_f64() * 1000.);
            if self.deltas.len() == STEPS {
                let name = if i < STEPS { "平移" } else { "捏合" };
                self.deltas.sort_by(f64::total_cmp);
                println!(
                    "{name} · 视图变化 {}/{} 帧，界面更新 {:.1} 帧/秒，帧间隔中位数 {:.2} ms，P95 {:.2} ms，P99 {:.2} ms，最大 {:.2} ms",
                    self.changes,
                    STEPS,
                    STEPS as f64 / (now - self.start).as_secs_f64(),
                    self.deltas[STEPS / 2],
                    self.deltas[STEPS * 95 / 100 - 1],
                    self.deltas[(STEPS * 99).div_ceil(100) - 1],
                    self.deltas[STEPS - 1]
                );
                self.ui_times.sort_by(f64::total_cmp);
                // App::ui 包含当帧交互和绘制指令，不含后续网格化、GPU 和窗口等待。
                println!(
                    "{name} · 窗口内 App::ui 中位数 {:.2} ms，P95 {:.2} ms，P99 {:.2} ms，帧间隔超过 33.33 ms 的有 {} 帧",
                    self.ui_times[STEPS / 2],
                    self.ui_times[STEPS * 95 / 100 - 1],
                    self.ui_times[(STEPS * 99).div_ceil(100) - 1],
                    self.deltas.iter().filter(|&&v| v > 1000. / 30.).count()
                );
                if self.changes < STEPS * 95 / 100 {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        self.previous = now;
        self.tick += 1;
        if self.tick >= WARM + STEPS * 2 {
            self.completed.set(true);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.tick < WARM {
            ui.ctx().request_repaint_after(Duration::from_millis(70));
        } else {
            ui.ctx().request_repaint();
        }
    }
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().ok_or("缺少文件路径")?);
    let count: usize = args
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or("缺少主题数")?;
    let mut coordinate = || {
        args.next()
            .and_then(|s| s.parse::<i32>().ok())
            .map(|v| v as f32)
            .ok_or("缺少窗口坐标")
    };
    let position = [coordinate()?, coordinate()?];
    let mut app = App::default();
    app.perform(Action::OpenPath(path));
    if app.session().doc().live_count() != count {
        return Err("节点数不符".into());
    }
    let ok = Rc::new(Cell::new(false));
    let completed = ok.clone();
    let mut options = eframe::NativeOptions {
        wgpu_options: mm_desktop::graphics_options(),
        viewport: egui::ViewportBuilder::default()
            .with_active(false)
            .with_position(position)
            .with_inner_size([1200., 800.]),
        persist_window: false,
        ..Default::default()
    };
    if let Ok(n) = std::env::var("RAMO_BENCH_QUEUE") {
        options.wgpu_options.surface.desired_maximum_frame_latency = Some(
            n.parse()
                .ok()
                .filter(|q| (1..=2).contains(q))
                .ok_or("队列深度必须为 1 或 2")?,
        );
    }
    if std::env::var_os("RAMO_BENCH_IMMEDIATE").is_some() {
        options.wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
    }
    eframe::run_native(
        "Ramo · 画布回放",
        options,
        Box::new(move |_| {
            let now = Instant::now();
            Ok(Box::new(Replay {
                app,
                tick: 0,
                start: now,
                previous: now,
                deltas: Vec::with_capacity(STEPS),
                ui_times: Vec::with_capacity(STEPS),
                changes: 0,
                completed,
            }))
        }),
    )
    .map_err(|e| e.to_string())?;
    if !ok.get() {
        return Err("回放未完成或视图变化不足，结果无效".into());
    }
    Ok(())
}
