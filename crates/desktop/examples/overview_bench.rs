//! 缩小看全图、带大量图片时的 CPU 端帧时间。无窗口，不改输入文件。
//! 采样包括界面逻辑、排版、egui 网格生成，不含 GPU 合成与显示器刷新。
//!
//! 用法：overview_bench <文件.xmind>
//! 压力文件用 tools/stress_map.py（大量主题）或 tools/stress_images.py（大量图片）生成。
use eframe::egui::{self, Event};
use mm_desktop::{Action, App};
use std::path::PathBuf;
use std::time::Instant;

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> f64 {
    let start = Instant::now();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440., 900.),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui));
    out.textures_delta.clear();
    std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
    start.elapsed().as_secs_f64() * 1000.
}

fn report(label: &str, mut samples: Vec<f64>) {
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    println!(
        "{label}：{n} 帧，中位数 {:.2} ms，P95 {:.2} ms，最慢 {:.2} ms",
        samples[n / 2],
        samples[(n * 95).div_ceil(100) - 1],
        samples[n - 1]
    );
}

fn main() -> Result<(), String> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("缺少压力文件")?);
    let mut app = App::default();
    let ctx = egui::Context::default();
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let start = Instant::now();
    app.perform(Action::OpenPath(path));
    let opened = start.elapsed().as_secs_f64() * 1000.;
    let first = frame(&ctx, &mut app, vec![]);
    println!(
        "{} 个主题：打开 {opened:.1} ms，首帧 {first:.1} ms",
        app.session().doc().live_count()
    );
    // 图片在后台解码：一直出帧，直到纹理总量连续一段时间不再变化。
    let loading = Instant::now();
    let mut warm = Vec::new();
    let (mut last, mut still, mut ready) = (usize::MAX, 0, 0.0);
    while loading.elapsed().as_secs() < 20 {
        warm.push(frame(&ctx, &mut app, vec![]));
        let bytes = app.image_texture_bytes();
        if bytes == last {
            still += 1;
            if still == 50 {
                break;
            }
        } else {
            (last, still) = (bytes, 0);
            ready = loading.elapsed().as_secs_f64() * 1000.;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    report("100% 图片载入期间", warm);
    println!(
        "看得见的图片全部就绪 {ready:.0} ms，纹理 {:.1} MB",
        app.image_texture_bytes() as f64 / 1048576.
    );
    for percent in [100, 50, 25, 10] {
        let args = serde_json::json!({ "percent": percent });
        app.run_for_agent("view.zoomScale", args.as_object().ok_or("参数无效")?)
            .map_err(|e| format!("{e:?}"))?;
        frame(&ctx, &mut app, vec![]);
        let samples = (0..40)
            .map(|i| {
                frame(
                    &ctx,
                    &mut app,
                    vec![
                        Event::PointerMoved(egui::pos2(700., 450.)),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0., if i % 2 == 0 { -40. } else { 40. }),
                            modifiers: egui::Modifiers::NONE,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                        },
                    ],
                )
            })
            .collect();
        report(
            &format!("{percent}% 滚动（实际缩放 {:.2}）", app.view().zoom),
            samples,
        );
        println!(
            "  纹理 {:.1} MB",
            app.image_texture_bytes() as f64 / 1048576.
        );
    }
    Ok(())
}
