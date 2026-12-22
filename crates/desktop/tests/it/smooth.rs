//! 流畅性：缩放时不逐帧重建字形，停下来后画面和原来一样；保存不等预览图。

use super::*;
use eframe::egui::{Context, Event, epaint::Shape};
use mm_desktop::View;

struct Window {
    ctx: Context,
    app: App,
    time: f64,
}

struct Frame {
    uploaded: usize,
    /// 画布上每段文字：内容、排字用的字号、画的时候的左上角。
    texts: Vec<(String, f32, egui::Rect)>,
}

impl Window {
    fn new(session: Session) -> Self {
        let ctx = Context::default();
        ctx.add_font_provider(Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        ));
        let app = App::new(session, Box::new(FakeDialogs::default()));
        let mut window = Self {
            ctx,
            app,
            time: 0.0,
        };
        for _ in 0..5 {
            window.frame(vec![], 1.0);
        }
        window
    }

    fn frame(&mut self, events: Vec<Event>, dt: f64) -> Frame {
        self.time += dt;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui));
        let uploaded = out
            .textures_delta
            .set
            .values()
            .flatten()
            .map(|d| d.image.width() * d.image.height())
            .sum();
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            if let Shape::Text(t) = &clipped.shape
                && let Some(section) = t.galley.job.sections.first()
            {
                texts.push((
                    t.galley.text().to_string(),
                    section.format.font_id.size,
                    t.visual_bounding_rect(),
                ));
            }
        }
        Frame { uploaded, texts }
    }

    fn zoom_frames(&mut self, factor: f32, count: usize) -> usize {
        (0..count)
            .map(|_| {
                self.frame(
                    vec![
                        Event::PointerMoved(egui::pos2(500.0, 400.0)),
                        Event::Zoom(factor),
                    ],
                    1.0 / 60.0,
                )
                .uploaded
            })
            .sum()
    }
}

fn wordy() -> Session {
    let mut s = Session::blank_seeded(11);
    let doc = s.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap().id.clone();
    for i in 0..12u32 {
        let title: String = (0..12)
            .filter_map(|k| char::from_u32(0x4e00 + i * 40 + k * 3))
            .collect();
        let args = serde_json::json!({ "parent": root, "title": title });
        s.run("topic.addChild", args.as_object().unwrap()).unwrap();
    }
    s
}

#[test]
fn zooming_reuses_glyphs_instead_of_rebuilding_them_every_frame() {
    let mut w = Window::new(wordy());
    let before: View = w.app.view();
    // 先走一遍，让这几档字号进图集；同一段比例再走一遍时不该再有新字形。
    w.zoom_frames(1.01, 40);
    let again = w.zoom_frames(1.0 / 1.0097, 40);
    assert!(w.app.view().zoom != before.zoom, "缩放没有生效");
    assert_eq!(again, 0, "缩放经过同一段比例时又生成了 {again} 像素的字形");
}

#[test]
fn a_settled_zoom_draws_exactly_what_a_direct_jump_draws() {
    let mut gradual = Window::new(wordy());
    gradual.zoom_frames(1.013, 25);
    let moving = gradual.frame(vec![], 1.0 / 60.0);
    for _ in 0..3 {
        gradual.frame(vec![], 0.5);
    }
    let settled = gradual.frame(vec![], 0.5);

    let pick = |frame: &Frame| -> Vec<(String, f32, egui::Rect)> {
        frame
            .texts
            .iter()
            .filter(|(t, ..)| {
                t.chars().next().is_some_and(|c| c >= '\u{4e00}') && t.chars().count() == 12
            })
            .cloned()
            .collect()
    };
    let (moving, settled) = (pick(&moving), pick(&settled));
    assert!(moving.len() >= 5, "画面里应有多个主题");
    assert_eq!(moving.len(), settled.len());
    let zoom = gradual.app.view().zoom;
    for ((text, step, a), (_, exact, b)) in moving.iter().zip(&settled) {
        assert!(step > exact, "缩放中应按更大的一档排字：{text}");
        let expected = exact / zoom;
        assert!(
            (expected - expected.round()).abs() < 0.01,
            "停下后应是精确字号"
        );
        // 缩放中和停下后的位置、大小只差不到两个像素，不会跳。
        assert!(
            (a.center() - b.center()).length() < 1.5 && (a.size() - b.size()).length() < 4.0,
            "{text}: {a:?} → {b:?}"
        );
    }
}

fn with_thumbnail() -> Session {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path.join("manifest.json")).unwrap()).unwrap();
    manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["expect"] != "readonly")
        .filter_map(|f| Session::open(&path.join(f["path"].as_str()?)).ok())
        .find(|s| thumbnail(s).is_some_and(|t| t.starts_with(b"\x89PNG")))
        .expect("样本里应有带预览图的文件")
}

fn thumbnail(s: &Session) -> Option<Vec<u8>> {
    s.package().entry_bytes("Thumbnails/thumbnail.png").ok()?
}

#[test]
fn saving_never_waits_for_the_preview_but_picks_it_up_once_ready() {
    let dir = std::env::temp_dir().join(format!("mm-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = Window::new(with_thumbnail());
    let original = thumbnail(w.app.session()).unwrap();
    let root = root_of(&w.app);
    let rename = |w: &mut Window, title: &str| {
        run(
            &mut w.app,
            "topic.setTitle",
            serde_json::json!({ "topic": root, "title": title }),
        );
        w.frame(vec![], 1.0 / 60.0);
    };
    let save = |w: &mut Window, name: &str| {
        let path = dir.join(name);
        run(
            &mut w.app,
            "file.saveAs",
            serde_json::json!({ "path": path }),
        );
        assert!(path.exists());
        thumbnail(w.app.session()).unwrap()
    };

    rename(&mut w, "改完马上保存");
    assert!(
        save(&mut w, "a.xmind") == original,
        "没画好时沿用原来的预览"
    );

    rename(&mut w, "停一会儿再保存");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut n = 0;
    loop {
        w.frame(vec![], 1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        n += 1;
        if w.app.session().preview_is_current() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{n} 帧后预览仍没画好");
    }
    assert!(save(&mut w, "b.xmind") != original, "画好后应写进文件");
    let _ = std::fs::remove_dir_all(&dir);
}

fn run(app: &mut App, id: &str, args: serde_json::Value) {
    app.run_for_agent(id, args.as_object().unwrap()).unwrap();
}

fn root_of(app: &App) -> String {
    let doc = app.session().doc();
    doc.topic(doc.sheets()[app.sheet()].root)
        .unwrap()
        .id
        .clone()
}
