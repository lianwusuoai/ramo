//! 画布背景图片：画布扩展 `ramo.background`，千枝自己的字段，未经原版确认。
//! 写法 `{src:"xap:resources/…", fit:"cover"/"contain"/"tile", opacity:0–1,
//! tone:"#RRGGBB"}`，`tone` 是设置时算好的平均颜色。
//! 画布和导出共用这里的读法和摆放规则。

use crate::{Color, Rect};
use mm_model::Document;

pub const WALLPAPER: &str = "ramo.background";
/// 没写不透明度时的取值：淡一些，压在上面的字才看得清。
pub const WALLPAPER_OPACITY: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// 铺满画面，多出的部分裁掉。
    Cover,
    /// 整张放进画面，四周可能留空。
    Contain,
    /// 按原尺寸重复平铺，跟着画布移动和缩放。
    Tile,
}

impl Fit {
    pub fn parse(text: &str) -> Option<Fit> {
        Some(match text {
            "cover" => Fit::Cover,
            "contain" => Fit::Contain,
            "tile" => Fit::Tile,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    /// 文件包里的条目名。
    pub entry: String,
    pub fit: Fit,
    pub opacity: f32,
    /// 原图尺寸，读不出时为 `None`：铺满和整张仍能画，平铺不画。
    pub size: Option<(f32, f32)>,
    /// 整张图的平均颜色。
    pub tone: Option<Color>,
}

impl Wallpaper {
    /// 不认识的写法当作没有，不猜。
    pub fn of(doc: &Document, sheet: usize) -> Option<Wallpaper> {
        let content = mm_style::numbers::extension(&doc.sheets().get(sheet)?.extra, WALLPAPER)?;
        let src = content.get("src")?.as_str()?;
        let fit = match content.get("fit") {
            None => Fit::Cover,
            Some(value) => Fit::parse(value.as_str()?)?,
        };
        Some(Wallpaper {
            entry: src.strip_prefix("xap:")?.to_owned(),
            fit,
            opacity: content
                .get("opacity")
                .and_then(|v| v.as_f64())
                .map_or(WALLPAPER_OPACITY, |v| v.clamp(0.0, 1.0) as f32),
            size: doc.image_size(src),
            tone: content
                .get("tone")
                .and_then(|v| v.as_str())
                .and_then(Color::parse),
        })
    }

    /// 原图 `image` 放进画面 `view` 后整张图的位置；铺满时会伸出画面。
    pub fn place(&self, view: Rect, image: (f32, f32)) -> Rect {
        let (sx, sy) = (view.w / image.0.max(1.0), view.h / image.1.max(1.0));
        let scale = match self.fit {
            Fit::Cover => sx.max(sy),
            Fit::Contain => sx.min(sy),
            Fit::Tile => 1.0,
        };
        let (w, h) = (image.0 * scale, image.1 * scale);
        Rect {
            x: view.center_x() - w / 2.0,
            y: view.center_y() - h / 2.0,
            w,
            h,
        }
    }

    /// 图片盖在底色上之后的大致颜色，给直接写在背景上的字挑颜色用。
    pub fn tint(&self, paper: Color) -> Color {
        match self.tone {
            Some(tone) => tone.with_alpha(self.opacity).over(paper.over(Color::WHITE)),
            None => paper,
        }
    }
}
