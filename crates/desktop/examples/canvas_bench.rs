//! 通过正式桌面入口打开 tools/stress_map.py 生成的文件，测量 CPU 端排版和绘制。
//! 无窗口，不改输入文件。采样包括 egui 网格生成，不含 GPU 合成与显示器刷新。
use eframe::egui::{self, Event};
use mm_desktop::{Action, App};
use std::path::PathBuf;
use std::time::Instant;

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1200., 800.),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui));
    out.textures_delta.clear();
    std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
}

fn measure(
    label: &str,
    count: usize,
    mut op: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    let mut samples = Vec::with_capacity(count);
    for i in 0..count {
        let start = Instant::now();
        op(i)?;
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label} {count} 次，中位数 {:.2} ms，P95 {:.2} ms",
        samples[count / 2],
        samples[(count * 95).div_ceil(100) - 1]
    );
    Ok(())
}
fn main() -> Result<(), String> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("缺少压力文件")?);
    let expected = std::env::args_os().nth(2).map_or(Ok(10111usize), |n| {
        n.to_string_lossy().parse().map_err(|_| "无效主题数")
    })?;
    let mut app = App::default();
    let ctx = egui::Context::default();
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let start = Instant::now();
    app.perform(Action::OpenPath(path));
    let loaded = start.elapsed();
    if app.session().doc().live_count() != expected {
        return Err("应使用 tools/stress_map.py 生成的测试图".into());
    }
    frame(&ctx, &mut app, vec![]);
    println!(
        "打开 {:.1} ms，含首帧 {:.1} ms",
        loaded.as_secs_f64() * 1000.,
        start.elapsed().as_secs_f64() * 1000.
    );
    for _ in 0..10 {
        frame(&ctx, &mut app, vec![]);
    }
    if app.layout().is_none_or(|l| l.nodes.len() != expected) {
        return Err("可见节点数量不符".into());
    }
    // 单独进程逐步用完整量字与布局交叉核对，避免参考路径污染计时和内存。
    if std::env::var_os("RAMO_VERIFY").is_some() {
        for (cmd, args) in [
            (
                "topic.setTitle",
                serde_json::json!({"topic":"stress-0","title":"根标题变长 · 混合文字 AV"}),
            ),
            (
                "topic.setTitle",
                serde_json::json!({"topic":"stress-10000","title":"末级"}),
            ),
            (
                "topic.setTitle",
                serde_json::json!({"topic":"stress-11","title":"修改中间层级的宽度"}),
            ),
            (
                "topic.setTitle",
                serde_json::json!({"topic":"stress-12","title":"多行\n中英文"}),
            ),
            (
                "topic.addChild",
                serde_json::json!({"parent":"stress-12","title":"新增"}),
            ),
            ("edit.undo", serde_json::json!({})),
            (
                "topic.move",
                serde_json::json!({"topic":"stress-111","parent":"stress-2"}),
            ),
            ("edit.undo", serde_json::json!({})),
            ("topic.delete", serde_json::json!({"topic":"stress-10000"})),
            ("edit.undo", serde_json::json!({})),
        ] {
            app.run_for_agent(cmd, args.as_object().ok_or("参数无效")?)
                .map_err(|e| format!("{e:?}"))?;
            frame(&ctx, &mut app, vec![]);
            let mut ok = false;
            let _ = ctx.run_ui(Default::default(), |_| {
                let full = mm_layout::layout_sheet(
                    app.session().doc(),
                    0,
                    &mm_desktop::EguiMeasurer::new(&ctx),
                    &Default::default(),
                );
                ok = full.is_some() && app.layout() == full.as_ref();
            });
            if !ok {
                return Err(format!("与完整布局不一致 {cmd} {args}"));
            }
            println!("完整重排一致 {cmd} {args}");
        }
        return Ok(());
    }
    app.perform(Action::ZoomReset);
    frame(&ctx, &mut app, vec![]);
    let initial = app.view().pan;
    measure("滚动", 80, |_| {
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(egui::pos2(430., 350.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -9.),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
        );
        Ok(())
    })?;
    if initial == app.view().pan {
        return Err("滚动未生效".into());
    }
    measure("缩放", 40, |i| {
        let prev = app.view().zoom;
        app.perform(if i % 2 == 0 {
            Action::ZoomOut
        } else {
            Action::ZoomIn
        });
        frame(&ctx, &mut app, vec![]);
        if prev == app.view().zoom {
            return Err("缩放未生效".into());
        }
        Ok(())
    })?;
    if std::env::var_os("RAMO_EXTENDED").is_some() {
        // 原来的标题要折行，第一次改字最容易卡；带标签的、加标签的也一样常见。
        for (label, id, args) in [
            (
                "首次改中心标题",
                "topic.setTitle",
                serde_json::json!({"topic":"stress-0","title":"短"}),
            ),
            (
                "加标签",
                "insert.label",
                serde_json::json!({"topic":"stress-12","label":"急"}),
            ),
            (
                "改带标签的标题",
                "topic.setTitle",
                serde_json::json!({"topic":"stress-12","title":"改过"}),
            ),
        ] {
            measure(label, 1, |_| {
                app.run_for_agent(id, args.as_object().ok_or("参数无效")?)
                    .map_err(|e| format!("{e:?}"))?;
                frame(&ctx, &mut app, vec![]);
                Ok(())
            })?;
        }
    }
    measure("改标题并重绘", 20, |i| {
        let mut args = serde_json::Map::new();
        args.insert("topic".into(), "stress-0".into());
        args.insert("title".into(), format!("性能验收 {i}").into());
        let t = Instant::now();
        app.run_for_agent("topic.setTitle", &args)
            .map_err(|e| format!("{e:?}"))?;
        if std::env::var_os("RAMO_PROFILE").is_some() {
            eprintln!("命令 {:?}", t.elapsed());
        }
        frame(&ctx, &mut app, vec![]);
        Ok(())
    })?;
    if std::env::var_os("RAMO_EXTENDED").is_some() && expected >= 10111 {
        for (label, key) in [
            ("根标题交替宽度", "stress-0"),
            ("末端标题交替宽度", "stress-10000"),
        ] {
            measure(label, 20, |i| {
                let title = if i % 2 == 0 {
                    "短"
                } else {
                    "跨版本交付验收 · 较长的中文标题"
                };
                let args = serde_json::json!({"topic":key,"title":title});
                app.run_for_agent("topic.setTitle", args.as_object().ok_or("参数无效")?)
                    .map_err(|e| format!("{e:?}"))?;
                frame(&ctx, &mut app, vec![]);
                Ok(())
            })?;
        }
        for (id, args) in [
            (
                "topic.addChild",
                serde_json::json!({"parent":"stress-12","title":"新增"}),
            ),
            (
                "topic.move",
                serde_json::json!({"topic":"stress-111","parent":"stress-2"}),
            ),
            ("topic.delete", serde_json::json!({"topic":"stress-10000"})),
        ] {
            let args = args.as_object().ok_or("参数无效")?;
            let mut undo = Vec::new();
            measure(&format!("{id} 含撤销"), 10, |_| {
                app.run_for_agent(id, args).map_err(|e| format!("{e:?}"))?;
                frame(&ctx, &mut app, vec![]);
                let t = Instant::now();
                app.run_for_agent("edit.undo", &Default::default())
                    .map_err(|e| format!("{e:?}"))?;
                frame(&ctx, &mut app, vec![]);
                undo.push(t.elapsed());
                Ok(())
            })?;
            undo.sort();
            println!("其中撤销中位数 {:?}", undo[5]);
        }
    }
    Ok(())
}
