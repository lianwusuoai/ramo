//! 用界面的真实字体量字，布局和画面因此用同一套尺寸。

use eframe::egui;
use mm_layout::{Face, Size, TextMeasurer};

pub struct EguiMeasurer<'a> {
    ctx: &'a egui::Context,
    map_fonts: bool,
}

impl<'a> EguiMeasurer<'a> {
    pub fn new(ctx: &'a egui::Context) -> Self {
        Self {
            ctx,
            map_fonts: crate::fonts::installed(ctx),
        }
    }
}

impl TextMeasurer for EguiMeasurer<'_> {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        self.measure_face(text, &Face::plain(font_size))
    }

    fn measure_face(&self, text: &str, face: &Face) -> Size {
        let font = egui::FontId::new(face.size, crate::fonts::family(face, self.map_fonts));
        let galley = self
            .ctx
            .fonts_mut(|fonts| fonts.layout_no_wrap(text.to_string(), font, egui::Color32::BLACK));
        let size = galley.size();
        Size {
            w: size.x,
            // 空标题也要占一行的高度。
            h: size.y.max(face.size * 1.2),
        }
    }
}

use egui::epaint::text::{Fonts, LayoutJob, TextOptions};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// 大图量字独立使用与 eframe 相同的字体提供器，立即释放临时网格。
/// 只留按字号和完整文本查找的尺寸，避免把十万份网格带入下一帧。
pub(super) struct Dimensions {
    scale: f32,
    options: TextOptions,
    definitions: egui::FontDefinitions,
    fonts: RefCell<Fonts>,
    map_fonts: bool,
    sizes: RefCell<HashMap<(u32, egui::FontFamily), HashMap<String, Size>>>,
    bytes: std::cell::Cell<usize>,
}
impl Dimensions {
    pub fn new(ctx: &egui::Context) -> Self {
        let scale = ctx.pixels_per_point();
        let (options, definitions) = ctx.fonts(|f| (*f.options(), f.definitions().clone()));
        let map_fonts = crate::fonts::installed(ctx);
        let mut providers: Vec<Arc<dyn egui::epaint::text::FontProvider>> = vec![Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        )];
        if map_fonts {
            providers.push(Arc::new(crate::fonts::MapFonts));
        }
        let fonts = Fonts::new(options, definitions.clone()).with_font_providers(providers);
        Self {
            scale,
            options,
            definitions,
            fonts: RefCell::new(fonts),
            map_fonts,
            sizes: Default::default(),
            bytes: Default::default(),
        }
    }
    pub fn matches(&self, ctx: &egui::Context) -> bool {
        self.scale == ctx.pixels_per_point()
            && self.map_fonts == crate::fonts::installed(ctx)
            && ctx.fonts(|f| f.options() == &self.options && f.definitions() == &self.definitions)
    }
}
impl TextMeasurer for Dimensions {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        self.measure_face(text, &Face::plain(font_size))
    }

    fn measure_face(&self, text: &str, face: &Face) -> Size {
        let key = (
            face.size.to_bits(),
            crate::fonts::family(face, self.map_fonts),
        );
        let mut sizes = self.sizes.borrow_mut();
        if let Some(size) = sizes.get(&key).and_then(|m| m.get(text)) {
            return *size;
        }
        let job = LayoutJob::simple(
            text.to_owned(),
            egui::FontId::new(face.size, key.1.clone()),
            egui::Color32::BLACK,
            f32::INFINITY,
        );
        let mut fonts = self.fonts.borrow_mut();
        if fonts.font_atlas_fill_ratio() > 0.8 {
            fonts.begin_pass(self.options, Default::default());
        }
        let size = fonts.layout_uncached(self.scale, Arc::new(job)).size();
        let measured = Size {
            w: size.x,
            h: size.y.max(face.size * 1.2),
        };
        let cost = text.len() + 64;
        if self.bytes.get() + cost <= 16 * 1024 * 1024 {
            sizes
                .entry(key)
                .or_default()
                .insert(text.to_owned(), measured);
            self.bytes.set(self.bytes.get() + cost);
        }
        measured
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::App;
    use serde_json::json;

    /// 停下来几帧之后再改一个主题，只该量改过的那一个，不能把全图文字重排一遍。
    #[test]
    fn an_edit_after_a_pause_measures_only_what_changed() {
        let ctx = egui::Context::default();
        ctx.add_font_provider(std::sync::Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        ));
        let mut app = App::default();
        let root = app.root_id().unwrap_or_default();
        let add = |app: &mut App, title: String| {
            let args = json!({"parent":root,"title":title});
            assert!(
                args.as_object()
                    .is_some_and(|a| app.run_for_agent("topic.addChild", a).is_ok())
            );
        };
        for i in 0..400 {
            add(&mut app, format!("主题 {i}"));
        }
        app.frames = 10;
        for frame in 0..6 {
            if frame == 5 {
                add(&mut app, "新加的".into());
            }
            let mut output = ctx.run_ui(Default::default(), |_| {
                app.refresh_layout(&ctx);
                let laid = ctx.fonts(|f| f.num_galleys_in_cache());
                assert!(laid < 50, "第 {frame} 帧排了 {laid} 段文字");
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn large_layout_keeps_only_dimensions_and_matches_full_reflow() {
        let ctx = egui::Context::default();
        ctx.add_font_provider(std::sync::Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        ));
        let mut app = App::default();
        let root = app.root_id().unwrap_or_default();
        let run = |app: &mut App, id: &str, args: serde_json::Value| {
            if let Some(args) = args.as_object() {
                assert!(app.run_for_agent(id, args).is_ok())
            }
        };
        for i in 0..2100 {
            run(
                &mut app,
                "topic.addChild",
                json!({"parent":root,"title":format!("中英 AV {i}")}),
            );
        }
        app.frames = 10;
        let mut output = ctx.run_ui(Default::default(), |_| {
            app.refresh_layout(&ctx);
            assert!(ctx.fonts(|f| f.num_galleys_in_cache()) < 100);
            let sheet = &app.session.doc().sheets()[0];
            let id = app
                .session
                .doc()
                .topic(sheet.root)
                .and_then(|t| app.session.doc().topic(t.children()[10]))
                .map(|t| t.id.clone())
                .unwrap_or_default();
            assert!(!id.is_empty());
            let child = app
                .session
                .doc()
                .topic(sheet.root)
                .and_then(|t| app.session.doc().topic(t.children()[11]))
                .map(|t| t.id.clone())
                .unwrap_or_default();
            run(
                &mut app,
                "topic.addChild",
                json!({"parent":id,"title":"可移动"}),
            );
            app.refresh_layout(&ctx);
            let leaf = app
                .session
                .doc()
                .find(&id)
                .and_then(|k| app.session.doc().topic(k))
                .and_then(|t| t.children().first())
                .and_then(|&k| app.session.doc().topic(k))
                .map(|t| t.id.clone())
                .unwrap_or_default();
            for (cmd, args) in [
                ("topic.addChild", json!({"parent":leaf,"title":"移动子树"})),
                (
                    "topic.setTitle",
                    json!({"topic":leaf,"title":"变宽的中间一层 ABC"}),
                ),
                (
                    "topic.setTitle",
                    json!({"topic":child,"title":"宽度变化 123.45"}),
                ),
                ("topic.move", json!({"topic":leaf,"parent":child})),
                ("edit.undo", json!({})),
                ("topic.delete", json!({"topic":leaf})),
                ("edit.undo", json!({})),
                (
                    "topic.setTitle",
                    json!({"topic":root,"title":"不同宽度的标题"}),
                ),
                (
                    "topic.setTitle",
                    json!({"topic":root,"title":"不同宽度的文字"}),
                ),
                ("topic.setTitle", json!({"topic":id,"title":"\n跨行 👋🏼"})),
                ("edit.undo", json!({})),
                ("topic.addChild", json!({"parent":id,"title":"下层"})),
                ("topic.delete", json!({"topic":id})),
                ("edit.undo", json!({})),
                ("edit.redo", json!({})),
            ] {
                run(&mut app, cmd, args);
                app.refresh_layout(&ctx);
                let reference = mm_layout::layout_sheet(
                    app.session.doc(),
                    0,
                    &EguiMeasurer::new(&ctx),
                    &Default::default(),
                );
                assert!(reference.is_some() && app.layout == reference, "{cmd}");
            }
        });
        output.textures_delta.clear();
    }
}
