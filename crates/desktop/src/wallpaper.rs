//! 画布背景图片的绘制，摆放规则和导出共用 `mm_layout::Wallpaper`。
//! 铺满和整张对着窗口里的画布，不跟着拖动走；平铺从布局原点开始，跟着画布移动和缩放。

use crate::App;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use mm_layout::{Fit, Wallpaper};

/// 平铺时一帧最多画多少块；缩得很小、块数超过它就不画，免得拖慢画面。
const MOST_TILES: f32 = 4000.0;

/// 图片在屏幕上的长边，决定解码到多清楚。
fn shown_side(paper: &Wallpaper, area: Rect, zoom: f32) -> f32 {
    match (paper.fit, paper.size) {
        (Fit::Tile, Some((w, h))) => w.max(h) * zoom,
        (Fit::Cover, Some((w, h))) => {
            let at = paper.place(rect(area), (w, h));
            at.w.max(at.h)
        }
        _ => area.width().max(area.height()),
    }
}

fn rect(r: Rect) -> mm_layout::Rect {
    mm_layout::Rect {
        x: r.left(),
        y: r.top(),
        w: r.width(),
        h: r.height(),
    }
}

impl App {
    /// 请求解码背景图片，画之前每帧调用。
    pub(crate) fn want_wallpaper(&mut self, ctx: &egui::Context, paper: &Wallpaper, area: Rect) {
        let side = shown_side(paper, area, self.view.zoom) * ctx.pixels_per_point();
        self.images
            .want(&paper.entry, crate::image_loader::side_for(side));
    }

    pub(crate) fn paint_wallpaper(
        &self,
        painter: &egui::Painter,
        paper: &Wallpaper,
        area: Rect,
        origin: Pos2,
    ) {
        let zoom = self.view.zoom;
        let side = shown_side(paper, area, zoom) * painter.ctx().pixels_per_point();
        let side = crate::image_loader::side_for(side);
        let Some(texture) = self.images.best(&paper.entry, side) else {
            return;
        };
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let tint = Color32::WHITE.gamma_multiply(paper.opacity);
        let painter = painter.with_clip_rect(area.intersect(painter.clip_rect()));
        if paper.fit != Fit::Tile {
            let size = texture.resolution_vec2();
            let at = paper.place(rect(area), (size.x, size.y));
            let at = Rect::from_min_size(Pos2::new(at.x, at.y), Vec2::new(at.w, at.h));
            painter.image(texture.id(), at, uv, tint);
            return;
        }
        let Some((w, h)) = paper.size else {
            return;
        };
        let step = Vec2::new(w.max(1.0), h.max(1.0)) * zoom;
        let first = |low: f32, from: f32, step: f32| from + ((low - from) / step).floor() * step;
        let start = Pos2::new(
            first(area.left(), origin.x, step.x),
            first(area.top(), origin.y, step.y),
        );
        let cols = ((area.right() - start.x) / step.x).ceil();
        let rows = ((area.bottom() - start.y) / step.y).ceil();
        if cols * rows > MOST_TILES {
            return;
        }
        for row in 0..rows as usize {
            for col in 0..cols as usize {
                let at = start + Vec2::new(col as f32, row as f32) * step;
                painter.image(texture.id(), Rect::from_min_size(at, step), uv, tint);
            }
        }
    }
}
