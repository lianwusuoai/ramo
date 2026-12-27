//! 画布文字的字体：按文件写的字体名和字重找系统里的真字体。
//!
//! egui 自带的提供器只补「缺的字」，而且一律是常规字重。这里另装一个提供器，
//! 认 `ramo:字重|西文字体|中日韩字体` 这种字体族名，把对应的系统字体按顺序交给 egui。
//! 系统里没有文件指定的字体时，退回界面默认的无衬线字体；没有对应字重时取最接近的，
//! 仍不够粗就由画图那边错开再画一遍。斜体统一由 egui 倾斜，不单独找斜体字体。

use eframe::egui::{
    self, FontFamily,
    epaint::text::{
        FontData, FontInsert, FontPriority, FontProvider, InsertFontFamily, VariationCoords,
    },
};
use fontique::{
    Attributes, Collection, CollectionOptions, FontStyle, FontWeight, FontWidth, GenericFamily,
    QueryFamily, QueryFont, QueryStatus, SourceCache,
};
use mm_layout::Face;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

const PREFIX: &str = "ramo:";

/// 中文优先用的字体，依次是 macOS、Windows、Linux 上常见的。
const HAN: [&str; 6] = [
    "PingFang SC",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
];

struct System {
    collection: Collection,
    sources: SourceCache,
}

static SYSTEM: LazyLock<Mutex<System>> = LazyLock::new(|| {
    Mutex::new(System {
        collection: Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        }),
        sources: SourceCache::default(),
    })
});

/// 每个字体族名里，西文和中日韩文字是否缺真粗体。
static FAUX: LazyLock<Mutex<HashMap<String, (bool, bool)>>> = LazyLock::new(Default::default);

fn installed_id() -> egui::Id {
    egui::Id::unique("ramo-map-fonts")
}

/// 装上画布字体。没装过的 `Context`（多数测试）继续用界面默认字体。
pub(crate) fn install(ctx: &egui::Context) {
    // 列举系统字体要几百毫秒，先在后台做。
    std::thread::spawn(|| LazyLock::force(&SYSTEM));
    ctx.add_font_provider(Arc::new(MapFonts));
    ctx.data_mut(|d| d.insert_temp(installed_id(), true));
}

pub(crate) fn installed(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(installed_id()))
        .unwrap_or(false)
}

/// 这段文字用哪个 egui 字体族。常规字重又没指定字体的，用界面默认字体。
pub(crate) fn family(face: &Face, installed: bool) -> FontFamily {
    if !installed || (face.weight == 400 && face.family.is_none() && face.cjk.is_none()) {
        return FontFamily::Proportional;
    }
    FontFamily::Name(
        format!(
            "{PREFIX}{}|{}|{}",
            face.weight,
            face.family.unwrap_or_default(),
            face.cjk.unwrap_or_default()
        )
        .into(),
    )
}

/// 系统里装了的字体名，按名字排序。
pub(crate) fn families() -> &'static [String] {
    static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
        let mut system = SYSTEM.lock().unwrap_or_else(PoisonError::into_inner);
        let names = system.collection.family_names();
        let mut names: Vec<String> = names.map(str::to_string).collect();
        names.sort();
        names.dedup();
        names
    });
    &NAMES
}

/// 找到的字体不够粗，要不要错开再画一遍。字体装好之后才有结果。
pub(crate) fn needs_faux_bold(face: &Face, installed: bool, text: &str) -> bool {
    if face.weight < 600 {
        return false;
    }
    let FontFamily::Name(name) = family(face, installed) else {
        return true;
    };
    let faux = FAUX.lock().unwrap_or_else(PoisonError::into_inner);
    let (latin, han) = faux.get(&*name).copied().unwrap_or((true, true));
    if text.chars().any(|c| c as u32 >= 0x2E80) {
        han
    } else {
        latin
    }
}

pub(crate) struct MapFonts;

impl FontProvider for MapFonts {
    fn fonts_for_family(&self, family: &FontFamily) -> Vec<FontInsert> {
        let FontFamily::Name(full) = family else {
            return Vec::new();
        };
        let Some(spec) = full.strip_prefix(PREFIX) else {
            return Vec::new();
        };
        let mut parts = spec.splitn(3, '|');
        let weight = parts
            .next()
            .and_then(|w| w.parse::<f32>().ok())
            .unwrap_or(400.0);
        let mut lists = parts.map(|list| {
            list.split(',')
                .map(|f| f.trim().trim_matches(['"', '\'']).trim_start_matches('@'))
                .filter(|f| !f.is_empty())
                .collect::<Vec<_>>()
        });
        let latin = lists.next().unwrap_or_default();
        let cjk = lists.next().unwrap_or_default();

        let mut system = SYSTEM.lock().unwrap_or_else(PoisonError::into_inner);
        let mut fonts: Vec<QueryFont> = Vec::new();
        // 文件指定的字体在前，然后是中文字体；中文字体自带的西文不抢默认西文字体的位置。
        for name in latin {
            fonts.extend(system.find([QueryFamily::Named(name)], weight, 'A'));
        }
        if fonts.is_empty() {
            fonts.extend(system.find(
                [
                    QueryFamily::Generic(GenericFamily::SystemUi),
                    QueryFamily::Generic(GenericFamily::SansSerif),
                ],
                weight,
                'A',
            ));
        }
        for name in cjk {
            fonts.extend(system.find([QueryFamily::Named(name)], weight, '中'));
        }
        if !fonts.iter().any(|f| covers(f, '中')) {
            fonts.extend(system.find(HAN.map(QueryFamily::Named), weight, '中'));
        }
        let thin = |c: char| {
            fonts
                .iter()
                .find(|f| covers(f, c))
                .is_none_or(|f| f.synthesis.embolden())
        };
        FAUX.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(full.to_string(), (thin('A'), thin('中')));

        let mut out: Vec<FontInsert> = fonts
            .into_iter()
            .map(|font| {
                let name = system
                    .collection
                    .family_name(font.family.0)
                    .unwrap_or("unknown");
                let name = format!("{PREFIX}{name}:{}:{}:{weight}", font.family.1, font.index);
                let axes = font.synthesis.variation_settings().to_vec();
                let (blob, _) = font.blob.into_raw_parts();
                let mut data = FontData::from_blob(blob, font.index);
                data.tweak.coords = VariationCoords::new(
                    axes.into_iter()
                        .map(|(tag, value)| (tag.to_be_bytes(), value)),
                );
                insert(name, data, family)
            })
            .collect();
        // 最后补上界面自带的字体，里面有表情和符号，也保证至少有一个字体。
        out.extend(
            egui::FontDefinitions::default()
                .fonts_for_family(&FontFamily::Proportional)
                .into_iter()
                .map(|f| insert(f.name, f.data, family)),
        );
        out
    }
}

fn insert(name: String, data: FontData, family: &FontFamily) -> FontInsert {
    FontInsert {
        name,
        data,
        families: vec![InsertFontFamily {
            family: family.clone(),
            priority: FontPriority::Lowest,
        }],
    }
}

fn covers(font: &QueryFont, c: char) -> bool {
    font.charmap()
        .is_some_and(|map| map.map(c).is_some_and(|glyph| glyph != 0))
}

impl System {
    /// 第一个有 `probe` 这个字的字体。指定的字体连它都没有时，仍取第一个能找到的。
    fn find<'a>(
        &mut self,
        families: impl IntoIterator<Item = QueryFamily<'a>>,
        weight: f32,
        probe: char,
    ) -> Option<QueryFont> {
        let mut query = self.collection.query(&mut self.sources);
        query.set_families(families);
        query.set_attributes(Attributes::new(
            FontWidth::NORMAL,
            FontStyle::Normal,
            FontWeight::new(weight),
        ));
        let mut first = None;
        let mut found = None;
        query.matches_with(|font| {
            if covers(font, probe) {
                found = Some(font.clone());
                return QueryStatus::Stop;
            }
            first.get_or_insert_with(|| font.clone());
            QueryStatus::Continue
        });
        found.or(first)
    }
}
