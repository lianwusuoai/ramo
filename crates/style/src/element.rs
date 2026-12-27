//! 外框、联系、概要、专区这类「附属对象」自己的样式。
//!
//! 对象自己写的样式在 `style.properties` 里；没写的键依次查画布主题里同名的类别
//! （`boundary`、`summary`、`relationship`）和兜底表（docs/format/03 §5.5）。
//! 公开样本里的外框和关系线九成以上只靠主题上色，只读对象自己的样式会全部画错。
//!
//! 导出和桌面画布以前各自读一遍、各自记一套键名，两边慢慢对不上：命令和原版文件
//! 写的是 `line-color`、`line-width`、`fo:color` 这类键，旧代码只认 `lineColor`
//! 一类写法，原版文件里外框标题的颜色因此一直没画出来。这里统一读取，两边共用。
//!
//! 键名以原版文件为准（公开样本里外框用 `fo:color`、`svg:fill`、`svg:opacity`，
//! 联系用 `line-pattern`、`line-width`、`shape-class`、`fo:font-size` 等）。
//! 驼峰写法是早期实现留下的，继续兼容读取。

use crate::{Cascade, Color, LinePattern, fallback};
use mm_model::Document;
use serde_json::Value;

/// 附属对象样式里读得到的部分。`None` 表示文件没写，由调用方用自己的默认值。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementStyle {
    pub line_color: Option<Color>,
    pub line_width: Option<f32>,
    pub line_pattern: Option<LinePattern>,
    /// 线是手绘的。
    pub sketch: bool,
    pub fill: Option<Color>,
    /// 填充不透明度 0–1。
    pub fill_opacity: Option<f32>,
    /// 形状类别的完整值，例如 `org.xmind.boundaryShape.rect`。
    pub shape: Option<String>,
    /// 起点、终点箭头类别的完整值，例如 `org.xmind.arrowShape.triangle`。
    pub arrow_begin: Option<String>,
    pub arrow_end: Option<String>,
    pub text_color: Option<Color>,
    pub font_size: Option<f32>,
    pub font_family: Option<String>,
    pub bold: bool,
    pub italic: bool,
}

impl ElementStyle {
    /// 只读对象（外框、联系、概要、专区的 JSON）自己写的样式。
    pub fn of(item: &Value) -> ElementStyle {
        ElementStyle::from_lookup(&|keys| own(item, keys))
    }

    /// `lookup` 接受同一属性的几种键名，标准写法在最前面。
    fn from_lookup(lookup: &dyn Fn(&[&str]) -> Option<String>) -> ElementStyle {
        let text = |keys: &[&str]| lookup(keys).filter(|s| s != "inherited");
        let number = |keys: &[&str]| -> Option<f32> {
            text(keys)
                .and_then(|s| {
                    s.trim_end_matches("pt")
                        .trim_end_matches("px")
                        .parse::<f32>()
                        .ok()
                })
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        let color = |keys: &[&str]| text(keys).as_deref().and_then(Color::parse);
        ElementStyle {
            line_color: color(&["line-color", "lineColor", "svg:stroke"]),
            line_width: number(&["line-width", "lineWidth", "svg:stroke-width"])
                .map(|w| w.min(40.0)),
            line_pattern: text(&["line-pattern", "linePattern"])
                .as_deref()
                .map(LinePattern::parse),
            sketch: text(&["line-pattern", "linePattern"])
                .as_deref()
                .is_some_and(LinePattern::is_sketch),
            fill: color(&["svg:fill", "fillColor"]),
            fill_opacity: number(&["svg:opacity", "fill-opacity", "fillOpacity"])
                .map(|v| v.clamp(0.0, 1.0)),
            shape: text(&["shape-class", "summary-shape-class"]),
            arrow_begin: text(&["arrow-begin-class"]),
            arrow_end: text(&["arrow-end-class"]),
            text_color: color(&["fo:color", "textColor"]),
            font_size: number(&["fo:font-size"]).map(|v| v.clamp(4.0, 400.0)),
            font_family: text(&["fo:font-family"]),
            bold: text(&["fo:font-weight"])
                .is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600)),
            italic: text(&["fo:font-style"]).as_deref() == Some("italic"),
        }
    }

    /// 线型是否画成虚线（点线、点划线也算）。
    pub fn dashed(&self) -> bool {
        !matches!(
            self.line_pattern,
            None | Some(LinePattern::Solid) | Some(LinePattern::None)
        )
    }

    /// 外框圆角：`rect` 为直角，其余按圆角矩形（6 + 线宽，不超过半宽半高）。
    /// 波浪、扇贝等有自己轮廓的形状不用这个值。
    pub fn boundary_radius(&self, line_width: f32, w: f32, h: f32) -> f32 {
        match self.shape_name() {
            Some("rect") => 0.0,
            _ => (6.0 + line_width).min(h / 2.0).min(w / 2.0),
        }
    }

    /// 形状类别的末段，例如 `rect`、`roundedRect`、`straight`。
    pub fn shape_name(&self) -> Option<&str> {
        self.shape
            .as_deref()
            .map(|s| s.rsplit('.').next().unwrap_or(s))
    }
}

/// 外框没有可用的线色时画成这个颜色，标题也垫着它。
pub const BOUNDARY_LINE: Color = Color::rgb(0x76, 0x7c, 0x88);

fn own(item: &Value, keys: &[&str]) -> Option<String> {
    let props = item.get("style")?.get("properties")?;
    keys.iter()
        .find_map(|k| crate::text(props.get(*k)?))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 按画布主题解析附属对象样式。同一张画布上的对象共用一个。
pub struct Elements<'a> {
    cascade: Cascade<'a>,
    background: Color,
}

impl<'a> Elements<'a> {
    pub fn new(doc: &'a Document, sheet: usize) -> Option<Elements<'a>> {
        let (cascade, background) = Cascade::of(doc.sheets().get(sheet)?);
        Some(Elements {
            cascade,
            background,
        })
    }

    /// `class` 是 `boundary`、`summary` 或 `relationship`。
    pub fn style(&self, class: &str, item: &Value) -> ElementStyle {
        let user = item.get("class").and_then(Value::as_str).unwrap_or("");
        let mut style = ElementStyle::from_lookup(&|keys| {
            own(item, keys).or_else(|| {
                let key = keys.first()?;
                user.split_whitespace()
                    .chain([class])
                    .find_map(|c| self.cascade.class_value(c, key))
                    .or_else(|| fallback::value(class, key).map(str::to_string))
            })
        });
        // 文字没写颜色时按底色自动挑（docs/format/03 §5.3.1）：外框标题的底色是外框线色，
        // 关系线标题直接落在画布上。
        if style.text_color.is_none() {
            let under = match (class, style.line_color) {
                ("boundary", Some(line)) => line.over(self.background),
                _ => self.background,
            };
            style.text_color = Some(Color::readable_on(under, &self.cascade.text_candidates));
        }
        // 上面挑的（以及默认外观里带的）颜色在深色、鲜艳的画布上可能看不清。
        let written = own(item, &["fo:color", "textColor"]).is_some_and(|v| v != "inherited")
            || self
                .cascade
                .written(user.split_whitespace().chain([class]), "fo:color");
        if !written && !self.background.is_pale() {
            let under = match class {
                "boundary" => style
                    .line_color
                    .unwrap_or(BOUNDARY_LINE)
                    .over(self.background),
                _ => self.background,
            };
            style.text_color = style.text_color.map(|c| c.legible_on(under));
        }
        style
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_keys_original_files_use_and_the_legacy_ones() {
        let real = ElementStyle::of(&json!({"style": {"properties": {
            "line-color": "#FF0000", "line-width": "5pt", "line-pattern": "dash",
            "svg:fill": "#00FF00", "svg:opacity": "0.4", "fo:color": "#0000FF",
            "fo:font-size": "30pt", "fo:font-weight": "700", "shape-class": "org.xmind.boundaryShape.rect"
        }}}));
        assert_eq!(real.line_color, Color::parse("#FF0000"));
        assert_eq!(real.line_width, Some(5.0));
        assert!(real.dashed());
        assert_eq!(real.fill_opacity, Some(0.4));
        assert_eq!(real.text_color, Color::parse("#0000FF"));
        assert_eq!(real.font_size, Some(30.0));
        assert!(real.bold);
        assert_eq!(real.shape_name(), Some("rect"));

        let legacy = ElementStyle::of(&json!({"style": {"properties": {
            "lineColor": "#FF0000", "lineWidth": "3", "fillColor": "#00FF00", "fillOpacity": "0.5", "textColor": "#123456"
        }}}));
        assert_eq!(legacy.line_color, Color::parse("#FF0000"));
        assert_eq!(legacy.line_width, Some(3.0));
        assert_eq!(legacy.fill_opacity, Some(0.5));
        assert_eq!(legacy.text_color, Color::parse("#123456"));
        assert!(!legacy.dashed());
        assert_eq!(ElementStyle::of(&json!({})), ElementStyle::default());
    }
}
