//! 只翻译界面资源。命令参数、文件内容、用户输入不进入词表。
use crate::App;
use eframe::egui;
use std::{cell::Cell, collections::HashMap, fmt::Display, sync::LazyLock};

const LANGUAGES: [(&str, &str); 15] = [
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("th", "ไทย"),
    ("vi", "Tiếng Việt"),
    ("id", "Bahasa Indonesia"),
];
type Row = [&'static str; LANGUAGES.len()];
const CATALOG: &str = include_str!("../locales/ui.tsv");
static TEXT: LazyLock<HashMap<&'static str, Row>> = LazyLock::new(|| {
    CATALOG
        .lines()
        .skip(1)
        .filter_map(|line| {
            let row: Row = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            Some((row[0], row))
        })
        .collect()
});

/// 引擎的错误说明只翻了繁体和英文，其余语言显示英文。
const ENGINE_CATALOG: &str = include_str!("../locales/engine.tsv");
static ENGINE_TEXT: LazyLock<HashMap<&'static str, [&'static str; 2]>> = LazyLock::new(|| {
    ENGINE_CATALOG
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut cells = line.split('\t');
            Some((cells.next()?, [cells.next()?, cells.next()?]))
        })
        .collect()
});

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Language(usize);
impl Language {
    pub(crate) fn code(self) -> &'static str {
        LANGUAGES[self.0].0
    }
}

fn resolve(locale: &str) -> Language {
    let normalized = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-")
        .to_ascii_lowercase();
    let mut tags = normalized.split('-');
    let base = tags.next().unwrap_or_default();
    if base == "zh" {
        for tag in tags {
            match tag {
                "hant" | "tw" | "hk" | "mo" => return Language(1),
                "hans" | "cn" | "sg" => return Language(0),
                _ => (),
            }
        }
        return Language(0);
    }
    Language(
        LANGUAGES
            .iter()
            .position(|(id, _)| *id == base)
            .unwrap_or(2),
    )
}

static SYSTEM: LazyLock<Language> =
    LazyLock::new(|| resolve(&sys_locale::get_locale().unwrap_or_default()));

// 每个窗口、命令和测试单独划定作用域。嵌套调用和提前返回时恢复原语言。
thread_local! {static CURRENT: Cell<Language> = const {Cell::new(Language(0))};}

#[must_use]
pub struct LanguageScope(Language);
impl Drop for LanguageScope {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

pub(crate) fn source_language() -> bool {
    CURRENT.get() == Language(0)
}

pub fn tr(key: &str) -> &str {
    let language = CURRENT.get();
    if language.0 == 0 {
        return key;
    }
    if let Some(row) = TEXT.get(key) {
        return row[language.0];
    }
    let engine = |row: &[&'static str; 2]| if language.0 == 1 { row[0] } else { row[1] };
    ENGINE_TEXT.get(key).map_or(key, engine)
}

/// 「逻辑图·向右」这类拼起来的名字，按「·」两边分别翻译。
pub(crate) fn tr_parts(name: &str) -> String {
    let parts: Vec<&str> = name.split('·').map(tr).collect();
    parts.join("·")
}

/// 从模板依次取占位符。插入的文件名或标题即使包含大括号也不会被再次解释。
pub fn message(key: &str, values: &[&dyn Display]) -> String {
    use std::fmt::Write;
    let mut rest = tr(key);
    let mut output = String::with_capacity(rest.len());
    for value in values {
        let Some((prefix, tail)) = rest.split_once('{') else {
            break;
        };
        let Some((_, suffix)) = tail.split_once('}') else {
            break;
        };
        output.push_str(prefix);
        let _ = write!(output, "{value}");
        rest = suffix;
    }
    output.push_str(rest);
    output
}

/// 引擎给出的错误说明。引擎不分语言、只写中文，这里按词表里的模板反查回来：
/// 编号、路径等变量原样填进译文，冒号后面套着的原因再查一层。词表里没有的保持原文。
pub(crate) fn explain(text: &str) -> String {
    if source_language() {
        return text.to_owned();
    }
    if TEXT.contains_key(text) || ENGINE_TEXT.contains_key(text) {
        return tr(text).to_owned();
    }
    let matched = TEMPLATES
        .iter()
        .filter_map(|t| Some((t, t.capture(text)?)))
        // 外层说明以固定文字开头，先认外层，里面的原因再单独查。
        .max_by_key(|(t, _)| (t.pieces.first().map_or(0, |p| p.len()), t.literal));
    if let Some((template, values)) = matched {
        let values: Vec<String> = values
            .into_iter()
            .zip(&template.names)
            .map(|(value, name)| match *name {
                "e" | "reason" | "error" | "source" | "what" | "err" => explain(value),
                _ => value.to_owned(),
            })
            .collect();
        let values: Vec<&dyn Display> = values.iter().map(|v| v as &dyn Display).collect();
        return message(template.key, &values);
    }
    // 只读原因可能有好几条，用「；」连着。
    if text.contains('；') {
        let parts: Vec<String> = text.split('；').map(explain).collect();
        return parts.join("; ");
    }
    text.to_owned()
}

struct Template {
    key: &'static str,
    /// 占位符之间的固定文字，比 `names` 多一段。
    pieces: Vec<&'static str>,
    names: Vec<&'static str>,
    literal: usize,
}

static TEMPLATES: LazyLock<Vec<Template>> = LazyLock::new(|| {
    let keys = TEXT.keys().chain(ENGINE_TEXT.keys());
    keys.filter_map(|key| Template::parse(key)).collect()
});

impl Template {
    fn parse(key: &'static str) -> Option<Self> {
        let mut parts = key.split('{');
        let mut pieces = vec![parts.next()?];
        let mut names = Vec::new();
        for part in parts {
            let (name, after) = part.split_once('}')?;
            names.push(name);
            pieces.push(after);
        }
        let literal = pieces.iter().map(|p| p.chars().count()).sum();
        // 固定文字太少的模板什么都能套上，不参与反查。
        (!names.is_empty() && literal >= 4).then_some(Self {
            key,
            pieces,
            names,
            literal,
        })
    }

    fn capture<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (first, rest) = self.pieces.split_first()?;
        let (last, middle) = rest.split_last()?;
        let mut text = text.strip_prefix(first)?.strip_suffix(last)?;
        let mut values = Vec::with_capacity(self.names.len());
        for piece in middle {
            let (value, after) = text.split_once(piece)?;
            values.push(value);
            text = after;
        }
        values.push(text);
        let numeric = |name: &str| matches!(name, "n" | "limit");
        let fits = values
            .iter()
            .zip(&self.names)
            .all(|(v, name)| !numeric(name) || v.bytes().all(|b| b.is_ascii_digit()));
        fits.then_some(values)
    }
}

impl App {
    /// 有窗口的桌面程序首次启动时按系统语言显示。嵌入使用的默认值仍为简体中文。
    pub fn use_system_language(&mut self) {
        self.default_language = "auto";
        self.session.set_system_language(LANGUAGES[SYSTEM.0].0);
    }

    fn language_preference(&self) -> &str {
        self.session
            .preference_value("language")
            .and_then(|v| v.as_str())
            .unwrap_or(self.default_language)
    }
    pub(crate) fn language(&self) -> Language {
        let code = self.language_preference();
        if code == "auto" {
            return *SYSTEM;
        }
        LANGUAGES
            .iter()
            .position(|(id, _)| *id == code)
            .map_or_else(|| resolve(code), Language)
    }
    pub fn language_scope(&self) -> LanguageScope {
        LanguageScope(CURRENT.replace(self.language()))
    }

    pub(crate) fn language_picker(&mut self, ui: &mut egui::Ui) {
        let current = self.language_preference().to_owned();
        let mut selected = None;
        let auto = tr("跟随系统");
        let shown = LANGUAGES
            .iter()
            .find(|(code, _)| *code == current)
            .map_or(auto, |(_, name)| *name);
        egui::ComboBox::from_label(tr("界面语言"))
            .selected_text(shown)
            .height(380.)
            .width(144.)
            .show_ui(ui, |ui| {
                for (code, name) in std::iter::once(("auto", auto)).chain(LANGUAGES) {
                    if ui.selectable_label(code == current, name).clicked() {
                        selected = Some(code);
                    }
                }
            });
        if let Some(selected) = selected
            && current != selected
        {
            self.run("pref.language", serde_json::json!({"language":selected}));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locale_variants_and_fallback() {
        for (input, expected) in [
            ("zh_HK.UTF-8", "zh-TW"),
            ("zh-Hant-CN", "zh-TW"),
            ("zh-Hans-HK", "zh-CN"),
            ("pt_BR", "pt"),
            ("fr-CA", "fr"),
            ("unknown", "en"),
        ] {
            assert_eq!(LANGUAGES[resolve(input).0].0, expected);
        }
    }
    #[test]
    fn translations_keep_all_arguments() {
        fn fields(s: &str) -> Vec<&str> {
            s.split('{')
                .skip(1)
                .map(|part| part.split_once('}').map_or(part, |(key, _)| key))
                .collect()
        }
        let mut lines = CATALOG.lines();
        assert!(
            lines
                .next()
                .unwrap_or_default()
                .split('\t')
                .eq(LANGUAGES.map(|(code, _)| code))
        );
        assert_eq!(lines.count(), TEXT.len());
        for row in TEXT.values() {
            for cell in row {
                assert!(!cell.trim().is_empty(), "{}", row[0]);
                assert_eq!(fields(cell), fields(row[0]), "{cell}");
            }
        }
        assert_eq!(
            message("文件 {} · {}{}", &[&1, &"{name} 文件", &"*"]),
            "文件 1 · {name} 文件*"
        );
    }
    /// 占位符按顺序填，译文里的个数和顺序必须和原文一致，否则数值会填错地方。
    #[test]
    fn engine_catalog_is_complete_and_keeps_argument_order() {
        let fields = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|part| part.split_once('}'))
                .map(|(name, _)| name.to_owned())
                .collect()
        };
        assert_eq!(ENGINE_CATALOG.lines().count(), ENGINE_TEXT.len() + 1);
        for (key, row) in ENGINE_TEXT.iter() {
            assert!(!TEXT.contains_key(key), "两张词表重复：{key}");
            for cell in row {
                assert_eq!(fields(cell), fields(key), "{cell}");
            }
            let cjk = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
            assert!(!row[1].chars().any(cjk), "{}", row[1]);
        }
        let _scope = LanguageScope(CURRENT.replace(Language(5)));
        assert_eq!(
            explain("行号 9 越界，当前共有 3 个任务"),
            "Row 9 is out of range. There are 3 tasks"
        );
        assert_eq!(
            explain("#12 不是有效的颜色（#RRGGBB 或 #RRGGBBAA）"),
            "#12 is not a valid color (#RRGGBB or #RRGGBBAA)"
        );
    }
    #[test]
    fn engine_refusals_are_explained_in_every_language() {
        use mm_model::ModelError as M;
        use mm_session::CommandError as C;
        let cjk = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
        let id = || "3f2a-主题".to_owned();
        let errors = [
            C::Model(M::NoSuchTopic),
            C::Model(M::NotLive),
            C::Model(M::IsRoot),
            C::Model(M::WouldCycle),
            C::Model(M::OrderLocked(id())),
            C::Model(M::Pinned(id())),
            C::Model(M::NotAttached),
            C::Model(M::SummaryLeftEmpty(id())),
            C::Model(M::CalloutExists(id())),
            C::Model(M::NoSuchSheet),
            C::Model(M::LastSheet),
            C::Model(M::TooManyTopics),
            C::ReadOnly("文件包里没有 content.json".into()),
            C::ReadOnly("2 个主题的 ID 重复或缺失".into()),
            C::Io("No space left on device".into()),
            C::Conflict(id()),
            C::NothingToUndo,
            C::NothingToRedo,
            C::VerifyFailed,
            C::Import("文件不是 UTF-8 编码的文本，目前只支持 UTF-8".into()),
            C::BadArgs("请先拷贝主题".into()),
            C::BadArgs(format!("找不到链接目标 {}", id())),
        ];
        for (language, (code, _)) in LANGUAGES.iter().enumerate() {
            let _scope = LanguageScope(CURRENT.replace(Language(language)));
            for error in &errors {
                let original = error.to_string();
                let shown = explain(&original);
                if language == 0 {
                    assert_eq!(shown, original);
                    continue;
                }
                assert_eq!(shown.contains(&id()), original.contains(&id()), "{shown}");
                if !matches!(*code, "zh-TW" | "ja") {
                    assert!(!cjk(&shown.replace(&id(), "")), "{code}: {shown}");
                }
            }
            // 词表里没有的说明原样显示；标题碰巧和词条同名也不翻译。
            assert_eq!(explain("某种没登记的说明"), "某种没登记的说明");
            assert!(language < 2 || explain("找不到链接目标 概要").contains("概要"));
        }
    }
}
