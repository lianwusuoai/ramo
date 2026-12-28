//! 导出用的系统字体：渲染和量字共用同一套选择规则，量出来的宽度就是画出来的宽度。

use mm_layout::{EstimateMeasurer, Face, Size, TextMeasurer};
use resvg::usvg::{self, FontFamily, FontKey, fontdb};
use skrifa::MetadataProvider;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// 没写字体、写的字体没装，或者缺字时依次尝试的字体：中文字体在前，保证中文能显示，
/// 其后是常见的西文字体。字体库自带的默认值是 Arial、Times New Roman，
/// 没装这些字体的系统（多数 Linux）上文字会整段消失。
const SANS_SERIF: &[&str] = &[
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "Helvetica",
    "Arial",
    "Liberation Sans",
    "DejaVu Sans",
];
const SERIF: &[&str] = &[
    "Songti SC",
    "SimSun",
    "Noto Serif CJK SC",
    "Source Han Serif SC",
    "Times New Roman",
    "Liberation Serif",
    "DejaVu Serif",
];
const MONOSPACE: &[&str] = &[
    "Menlo",
    "Consolas",
    "Noto Sans Mono CJK SC",
    "Liberation Mono",
    "DejaVu Sans Mono",
];

/// 量过的一个字：在哪个字体里、步进宽度（以字号为 1）。
#[derive(Clone, Copy)]
struct Advance {
    font: Option<fontdb::ID>,
    width: f32,
}

/// 上一次问的字体。整张图多半只用一两种，连着问同一种时不必再拼名字去查。
struct Last {
    family: Option<String>,
    cjk: Option<String>,
    weight: u16,
    found: Option<fontdb::ID>,
}

#[derive(Default)]
struct Cache {
    last: Option<Last>,
    /// 字体族和字重 → 首选字体。
    faces: HashMap<(String, u16), Option<fontdb::ID>>,
    /// （首选字体，字重，字）→ 步进宽度。
    advances: HashMap<(Option<fontdb::ID>, u16, char), Advance>,
    /// 缺字时换到哪个字体。
    fallbacks: HashMap<(u16, char), Option<fontdb::ID>>,
    /// 行高，以字号为 1。
    heights: HashMap<fontdb::ID, f32>,
}

/// 系统字体库，全局只载入一次。
pub(crate) struct SystemFonts {
    db: fontdb::Database,
    ids: Vec<fontdb::ID>,
    keys: HashMap<fontdb::ID, FontKey>,
    cache: Mutex<Cache>,
}

static FONTS: LazyLock<SystemFonts> = LazyLock::new(SystemFonts::load_system);

pub(crate) fn system() -> &'static SystemFonts {
    &FONTS
}

impl SystemFonts {
    fn load_system() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let ids: Vec<_> = db.faces().map(|f| f.id).collect();
        let keys = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, FontKey(i as u64)))
            .collect();
        Self {
            db,
            ids,
            keys,
            cache: Mutex::default(),
        }
    }

    fn query(&self, names: &[&str], weight: u16, style: fontdb::Style) -> Option<fontdb::ID> {
        let families: Vec<_> = names.iter().map(|n| fontdb::Family::Name(n)).collect();
        self.db.query(&fontdb::Query {
            families: &families,
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            style,
        })
    }

    fn has(&self, id: fontdb::ID, c: char) -> bool {
        self.db
            .with_face_data(id, |data, index| {
                let font = skrifa::FontRef::from_index(data, index).ok()?;
                font.charmap().map(c)
            })
            .flatten()
            .is_some()
    }

    /// 首选字体里没有这个字时换哪个字体：先按常用字体找字重相近的，再在全部字体里找。
    fn fallback(&self, c: char, weight: u16) -> Option<fontdb::ID> {
        let key = (weight, c);
        if let Some(found) = self.lock().fallbacks.get(&key) {
            return *found;
        }
        let found = SANS_SERIF
            .iter()
            .filter_map(|name| self.query(&[name], weight, fontdb::Style::Normal))
            .find(|&id| self.has(id, c))
            .or_else(|| {
                let mut all: Vec<_> = self.db.faces().collect();
                all.sort_by_key(|f| {
                    (
                        f.style != fontdb::Style::Normal,
                        f.monospaced,
                        f.weight.0.abs_diff(weight),
                    )
                });
                all.into_iter().map(|f| f.id).find(|&id| self.has(id, c))
            });
        self.lock().fallbacks.insert(key, found);
        found
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 首选字体，规则与 [`FontResolver::select_font`](usvg::FontResolver) 一致。
    fn primary(&self, face: &Face) -> Option<fontdb::ID> {
        if let Some(last) = &self.lock().last
            && last.weight == face.weight
            && last.family.as_deref() == face.family
            && last.cjk.as_deref() == face.cjk
        {
            return last.found;
        }
        let found = self.look_up(face);
        self.lock().last = Some(Last {
            family: face.family.map(str::to_owned),
            cjk: face.cjk.map(str::to_owned),
            weight: face.weight,
            found,
        });
        found
    }

    fn look_up(&self, face: &Face) -> Option<fontdb::ID> {
        let list = crate::family_names(face.family, face.cjk).join(",");
        let key = (list, face.weight);
        if let Some(found) = self.lock().faces.get(&key) {
            return *found;
        }
        let names: Vec<&str> = key
            .0
            .split(',')
            .filter(|n| !n.is_empty())
            .chain(SANS_SERIF.iter().copied())
            .collect();
        let found = self.query(&names, face.weight, fontdb::Style::Normal);
        self.lock().faces.insert(key, found);
        found
    }

    fn advance(&self, id: fontdb::ID, c: char) -> Option<f32> {
        self.db
            .with_face_data(id, |data, index| {
                let font = skrifa::FontRef::from_index(data, index).ok()?;
                let glyph = font.charmap().map(c)?;
                font.glyph_metrics(
                    skrifa::instance::Size::new(1.0),
                    skrifa::instance::LocationRef::default(),
                )
                .advance_width(glyph)
            })
            .flatten()
    }

    fn char(&self, primary: Option<fontdb::ID>, weight: u16, c: char) -> Advance {
        let key = (primary, weight, c);
        if let Some(found) = self.lock().advances.get(&key) {
            return *found;
        }
        let mut found = Advance {
            font: primary,
            width: 0.0,
        };
        // 控制字符和变体选择符不占宽度。
        if !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') {
            let own = primary.and_then(|id| self.advance(id, c));
            found = match own {
                Some(width) => Advance {
                    font: primary,
                    width,
                },
                None => {
                    let font = self.fallback(c, weight);
                    Advance {
                        font: font.or(primary),
                        width: font
                            .and_then(|id| self.advance(id, c))
                            .unwrap_or_else(|| estimate(c)),
                    }
                }
            };
        }
        self.lock().advances.insert(key, found);
        found
    }

    fn line_height(&self, id: fontdb::ID) -> f32 {
        if let Some(h) = self.lock().heights.get(&id) {
            return *h;
        }
        let h = self
            .db
            .with_face_data(id, |data, index| {
                let font = skrifa::FontRef::from_index(data, index).ok()?;
                let m = font.metrics(
                    skrifa::instance::Size::new(1.0),
                    skrifa::instance::LocationRef::default(),
                );
                Some(m.ascent - m.descent + m.leading)
            })
            .flatten()
            .filter(|h| (0.8..2.0).contains(h))
            .unwrap_or(1.2);
        self.lock().heights.insert(id, h);
        h
    }
}

fn estimate(c: char) -> f32 {
    EstimateMeasurer.measure(c.encode_utf8(&mut [0; 4]), 1.0).w
}

/// 用导出时真正会用到的系统字体量字。一个字体都没有时退回按字符估算。
pub struct FontMeasurer;

impl TextMeasurer for FontMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        self.measure_face(text, &Face::plain(font_size))
    }

    fn measure_face(&self, text: &str, face: &Face) -> Size {
        let fonts = system();
        let Some(primary) = fonts.primary(face) else {
            return EstimateMeasurer.measure(text, face.size);
        };
        let base = fonts.line_height(primary);
        let (mut w, mut h) = (0.0f32, 0.0);
        for line in text.split('\n') {
            let mut width = 0.0;
            let mut tall = base;
            let mut rest = line;
            while !rest.is_empty() {
                // 量过的字一次加锁连着查完；遇到没量过的，放开锁去字体里量，再接着来。
                let cache = fonts.lock();
                let mut known = rest.chars();
                let unknown = loop {
                    let before = known.as_str();
                    let Some(c) = known.next() else { break None };
                    let Some(a) = cache.advances.get(&(Some(primary), face.weight, c)) else {
                        rest = before;
                        break Some(c);
                    };
                    if let Some(id) = a.font.filter(|id| *id != primary) {
                        match cache.heights.get(&id) {
                            Some(h) => tall = tall.max(*h),
                            None => {
                                rest = before;
                                break Some(c);
                            }
                        }
                    }
                    width += a.width;
                };
                drop(cache);
                let Some(c) = unknown else { break };
                if let Some(id) = fonts.char(Some(primary), face.weight, c).font {
                    fonts.line_height(id);
                }
            }
            w = w.max(width);
            h += tall;
        }
        Size {
            w: w * face.size,
            h: h * face.size,
        }
    }
}

impl usvg::FontResolver for SystemFonts {
    fn select_font(&self, font: &usvg::Font) -> Option<FontKey> {
        let mut names: Vec<&str> = Vec::new();
        for family in font.families() {
            match family {
                FontFamily::Named(name) => names.push(name),
                FontFamily::Serif => names.extend(SERIF),
                FontFamily::Monospace => names.extend(MONOSPACE),
                // 手写体、装饰体在导图里没有专门用途，跟无衬线体一致，至少能显示出来。
                _ => names.extend(SANS_SERIF),
            }
        }
        names.extend(SANS_SERIF);
        let style = match font.style() {
            usvg::FontStyle::Normal => fontdb::Style::Normal,
            usvg::FontStyle::Italic => fontdb::Style::Italic,
            usvg::FontStyle::Oblique => fontdb::Style::Oblique,
        };
        let id = self
            .query(&names, font.weight(), style)
            .or_else(|| self.ids.first().copied())?;
        self.keys.get(&id).copied()
    }

    fn select_fallback(&self, c: char, font: &usvg::Font, used: &[FontKey]) -> Option<FontKey> {
        let key = *self.keys.get(&self.fallback(c, font.weight())?)?;
        (!used.contains(&key)).then_some(key)
    }

    fn load(&self, key: FontKey) -> Option<usvg::FontData> {
        let id = *self.ids.get(usize::try_from(key.0).ok()?)?;
        self.db
            .with_face_data(id, |data, index| usvg::FontData::new(data.to_vec(), index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_come_from_the_fonts_the_renderer_uses() {
        if system().ids.is_empty() {
            return;
        }
        let w = |text: &str, weight: u16| {
            FontMeasurer
                .measure_face(
                    text,
                    &Face {
                        weight,
                        ..Face::plain(20.0)
                    },
                )
                .w
        };
        assert!(w("iiii", 400) < w("WWWW", 400) * 0.6);
        assert!((w("中文", 400) - 40.0).abs() < 1.0);
        for (text, weight) in [("Hello World init(path)", 400), ("中英 Mixed 文字", 700)] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="50"><text y="30" font-size="20" font-weight="{weight}" font-family="{}">{text}</text></svg>"#,
                crate::FONT
            );
            let tree = crate::raster::parse_svg(&svg).unwrap();
            let usvg::Node::Text(node) = &tree.root().children()[0] else {
                panic!("不是文字");
            };
            // 渲染器的文字框是字形外形的外缘，允许差不到半个字（字距微调和两侧留白）。
            let drawn = node.bounding_box().right();
            let measured = w(text, weight);
            assert!((drawn - measured).abs() < 6.0, "{text}: {drawn} {measured}");
        }
    }

    #[test]
    fn line_breaks_add_height() {
        let h = |t: &str| FontMeasurer.measure(t, 10.0).h;
        assert!((h("a\nb") - 2.0 * h("a")).abs() < 0.01 && h("") > 0.0);
    }
}
