//! 样式计算。
//!
//! 文件里每个主题只记录用户改过的样式，其余来自画布的 `theme`。这里按
//! `docs/format/03-样式与主题.md` 的层叠规则，算出每个主题最终的填充、边框、文字和
//! 分支线外观，布局和绘制都读这份结果。
//!
//! 层叠顺序（高到低）：主题自身的 style → theme.global → 主题 class 指定的类别 →
//! 多分支配色 → 按层级的默认类别（levelN、centralTopic/mainTopic/subTopic 等）→
//! 「没写就跟随」的几个键 → 按类别的兜底表（`fallback.rs`）→ 内置常量。
//! 这套规则来自对原版的盘点。分支主题底色、子主题形状和中心连线在原版样本的
//! 缩略图上核对过（`cargo xtask compare`），其余尚未逐项核对。

mod color;
pub mod compact;
pub mod conditions;
pub mod custom_shape;
pub mod dates;
pub mod decide;
mod element;
mod fallback;
pub mod fields;
pub mod formula;
pub mod grid;
pub mod inline_math;
pub mod labels;
pub mod levels;
pub mod numbers;
pub mod rel;
pub mod rules;
pub mod textmatch;
mod theme;
pub mod title_links;
pub type Json = serde_json::Value;
pub mod variants;
pub use theme::builtin as builtin_theme;

pub use color::Color;
pub use element::{BOUNDARY_LINE, ElementStyle, Elements};

use mm_model::{Document, Slot, TopicKey};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// 主题的外形。不认识的形状归入 [`Shape::Other`]，按圆角矩形画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    RoundedRect,
    /// 只有一条下划线，没有边框和填充。
    Underline,
    Ellipse,
    /// 两端半圆的长条。
    Pill,
    Diamond,
    Hexagon,
    Parallelogram,
    /// 流程图、括号、云朵等，轮廓见 `mm_layout::figure`。
    Glyph(Glyph),
    /// 用户自己的图形。
    Custom(custom_shape::Custom),
    Other,
}

impl Shape {
    fn parse(id: &str) -> Shape {
        match id.strip_prefix("org.xmind.topicShape.").unwrap_or(id) {
            "rect" => Shape::Rect,
            "roundedRect" => Shape::RoundedRect,
            "underline" => Shape::Underline,
            "ellipse" => Shape::Ellipse,
            "ellipserect" | "ellipticrectangle" => Shape::Pill,
            "diamond" => Shape::Diamond,
            "hexagon" | "roundedhexagon" => Shape::Hexagon,
            "parallelogram" | "data" => Shape::Parallelogram,
            "decision" | "decision.compact" => Shape::Diamond,
            // `.compact` 是同一形状的紧凑版，轮廓不变。
            id => Glyph::parse(id.strip_suffix(".compact").unwrap_or(id))
                .map(Shape::Glyph)
                .or_else(|| custom_shape::Custom::parse(id).map(Shape::Custom))
                .unwrap_or(Shape::Other),
        }
    }
}

macro_rules! glyphs {
    ($($name:ident: $($id:literal)|+),+ $(,)?) => {
        /// 有自己轮廓的主题形状，后面是文件里的写法。
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Glyph {
            $(#[doc = concat!($("`", $id, "` "),+)] $name),+
        }

        impl Glyph {
            pub const ALL: &'static [Glyph] = &[$(Glyph::$name),+];

            fn parse(id: &str) -> Option<Glyph> {
                Some(match id {
                    $($($id)|+ => Glyph::$name,)+
                    _ => return None,
                })
            }
        }
    };
}

glyphs! {
    Circle: "circle" | "onPageReference",
    DoubleCircle: "circle.double",
    Stack: "stack" | "shadowCard",
    Card: "card",
    CutCorner: "singlebreakangle",
    DoubleUnderline: "doubleunderline",
    SquareBracket: "squareBracket",
    RoundBracket: "roundBracket",
    CurlyBracket: "curlyBracket",
    CornerQuote: "squareQuote",
    BookQuote: "singleBookQuote",
    DoubleBookQuote: "doubleBookQuote",
    DoubleQuote: "doubleQuote",
    Waterdrop: "waterdrop",
    Star: "star",
    CutDiamond: "cutdiamond",
    Shield: "shield",
    ArrowLeft: "fatLeftArrow",
    ArrowRight: "fatRightArrow",
    Chevron: "ramo.chevron",
    Label: "label",
    Bookmark: "bookmark",
    Cloud: "simpleCloud" | "cloud" | "newcloud",
    Heart: "heart",
    ManualInput: "manualInput",
    Subprocess: "predefinedProcess",
    Trapezoid: "trapezoid",
    TrapezoidDown: "trapezoid.inverse" | "manualOperation",
    Database: "database",
    Document: "document",
    Documents: "multiDocument",
    Delay: "delay",
    OffPage: "offPageReference",
    Flag: "flag",
    Merge: "ramo.merge",
    Extract: "ramo.extract",
    Display: "ramo.display",
    InternalStorage: "ramo.internalStorage",
    Junction: "ramo.junction",
    OrGate: "ramo.or",
    GatewayOne: "ramo.gatewayExclusive",
    GatewayAll: "ramo.gatewayParallel",
    LoopLimit: "ramo.loopLimit",
    Comment: "ramo.comment",
}

/// 主题底色怎么铺（`fill-pattern`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillPattern {
    #[default]
    Solid,
    /// 手绘纯色：底色照铺，边描成手绘的。
    Sketch,
    Hachure,
    HachureLeft,
    HachureThin,
    Crossing,
    CrossingThin,
}

impl FillPattern {
    fn parse(value: &str) -> FillPattern {
        match value {
            "solid-hand-drawn" => FillPattern::Sketch,
            "hachure" => FillPattern::Hachure,
            "hachure-left-hand" => FillPattern::HachureLeft,
            "hachure-thin" => FillPattern::HachureThin,
            "crossing" => FillPattern::Crossing,
            "crossing-thin" => FillPattern::CrossingThin,
            _ => FillPattern::Solid,
        }
    }
}

/// 分支线的走法。还不会画的归入 [`LineClass::Other`]，按曲线画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineClass {
    Curve,
    Straight,
    Elbow,
    RoundedElbow,
    Other,
}

impl LineClass {
    fn parse(id: &str) -> LineClass {
        match id.strip_prefix("org.xmind.branchConnection.").unwrap_or(id) {
            "curve" | "bight" => LineClass::Curve,
            "straight" => LineClass::Straight,
            "elbow" | "fold" => LineClass::Elbow,
            "roundedElbow" | "roundedfold" => LineClass::RoundedElbow,
            _ => LineClass::Other,
        }
    }
}

/// 分支线的线样式（`line-pattern`）。
///
/// 手绘线（`handdrawn-solid`、`handdrawn-dash`）的虚实和对应的直线一样，抖动另由
/// `line_sketch`、`border_sketch` 表示。
/// 虚实长度按线宽比例取，原版的具体长度未经原版确认。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinePattern {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
    RoundDot,
    /// 不画线。
    None,
}

impl LinePattern {
    pub fn parse(value: &str) -> LinePattern {
        match value {
            "dash" | "handdrawn-dash" => LinePattern::Dash,
            "dot" => LinePattern::Dot,
            "dash-dot" => LinePattern::DashDot,
            "dash-dot-dot" => LinePattern::DashDotDot,
            "round-dot" => LinePattern::RoundDot,
            "none" => LinePattern::None,
            _ => LinePattern::Solid,
        }
    }

    /// 是不是手绘线。
    pub fn is_sketch(value: &str) -> bool {
        value.starts_with("handdrawn-")
    }

    /// 按线宽算出的「画、空、画、空……」长度。实线和不画线返回空。
    /// 圆点线的「画」长度为 0，配合圆头线帽画成圆点。
    pub fn dashes(self, width: f32) -> Vec<f32> {
        let u = width.max(1.0);
        match self {
            LinePattern::Solid | LinePattern::None => Vec::new(),
            LinePattern::Dash => vec![4.0 * u, 3.0 * u],
            LinePattern::Dot => vec![u, 2.0 * u],
            LinePattern::DashDot => vec![4.0 * u, 2.0 * u, u, 2.0 * u],
            LinePattern::DashDotDot => vec![4.0 * u, 2.0 * u, u, 2.0 * u, u, 2.0 * u],
            LinePattern::RoundDot => vec![0.0, 2.5 * u],
        }
    }
}

/// 字重换成 CSS 数值。不认识的写法返回 `None`。
pub fn font_weight(value: &str) -> Option<u16> {
    let value = value.trim();
    match value.to_ascii_lowercase().as_str() {
        "normal" => Some(400),
        "bold" | "bolder" => Some(700),
        "lighter" => Some(300),
        _ => value
            .parse::<f32>()
            .ok()
            .filter(|w| (1.0..=1000.0).contains(w))
            .map(|w| w as u16),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// 主题在样式上的类别，决定它默认取 theme 里的哪一组属性。
/// 文字大小写变换（fo:text-transform）。只改显示，不改标题本身。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextCase {
    #[default]
    Manual,
    Upper,
    Lower,
    /// 每个单词首字母大写。
    Capitalize,
}

impl TextCase {
    pub fn parse(value: &str) -> TextCase {
        match value {
            "uppercase" => TextCase::Upper,
            "lowercase" => TextCase::Lower,
            "capitalize" => TextCase::Capitalize,
            _ => TextCase::Manual,
        }
    }

    /// 按变换给出要显示的文字。
    pub fn apply<'t>(self, text: &'t str) -> std::borrow::Cow<'t, str> {
        match self {
            TextCase::Manual => text.into(),
            TextCase::Upper => text.to_uppercase().into(),
            TextCase::Lower => text.to_lowercase().into(),
            TextCase::Capitalize => {
                let mut out = String::with_capacity(text.len());
                let mut start = true;
                for c in text.chars() {
                    if start && c.is_alphabetic() {
                        out.extend(c.to_uppercase());
                    } else {
                        out.push(c);
                    }
                    start = c.is_whitespace();
                }
                out.into()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Central,
    Main,
    Sub,
    Floating,
    Summary,
    Callout,
}

impl Kind {
    pub fn class(self) -> &'static str {
        match self {
            Kind::Central => "centralTopic",
            Kind::Main => "mainTopic",
            Kind::Sub => "subTopic",
            Kind::Floating => "floatingTopic",
            Kind::Summary => "summaryTopic",
            Kind::Callout => "calloutTopic",
        }
    }
}

/// 一个主题最终的外观。
#[derive(Clone, Debug, PartialEq)]
pub struct TopicStyle {
    pub kind: Kind,
    pub shape: Shape,
    /// 文件里的形状 ID。`shape` 为 [`Shape::Other`] 时用它说明是哪个形状没实现。
    pub shape_id: String,
    /// `None` 表示不填充。
    pub fill: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: f32,
    /// 边框的线样式。
    pub border_pattern: LinePattern,
    pub border_sketch: bool,
    pub fill_pattern: FillPattern,
    pub text_color: Color,
    /// 文字颜色不是文件里写的，是软件挑的。只有这种才允许为了看得清而调整。
    pub own_text_color: bool,
    pub font_size: f32,
    /// 字重不低于 600。
    pub bold: bool,
    /// CSS 字重，没写时为 400。
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Align,
    /// 从父主题连到本主题的分支线。
    pub line_color: Color,
    pub line_width: f32,
    /// 从父主题连到本主题的分支线的线样式，没设置时沿用父主题的（未经原版确认）。
    pub line_pattern: LinePattern,
    /// 这条分支线是手绘的。
    pub line_sketch: bool,
    /// 本主题连向子主题的线怎么走。
    pub line_class: LineClass,
    /// 字体（fo:font-family，主题自己、画布样式或画布主题里写的）；`None` 用默认字体。
    pub font_family: Option<String>,
    /// 中日韩文字的字体（画布 cjk-font-family）。
    pub cjk_font: Option<String>,
    pub text_case: TextCase,
    /// 从父主题连到本主题的分支线末端画箭头（arrow-end-class，非 none）。
    pub end_arrow: bool,
    /// 本主题发出的分支线画成渐细（docs/format/05 §1.7：只有中心主题，且画布
    /// line-tapered 为 tapered）。
    pub tapered: bool,
    /// 自定义父子间距，单位为画布坐标。
    pub parent_gap: Option<u16>,
    /// 自定义同级间距，单位为画布坐标。
    pub sibling_gap: Option<u16>,
    /// 自定义内边距，单位为画布坐标。
    pub padding: Option<u16>,
    /// 画布处于紧凑模式（compactLayoutModeLevel 为 "Second"，docs/format/05 §1.3），
    /// 间距和内边距查紧凑表。
    pub compact: bool,
    /// 规则让主题多显示的标记，不在文件的标记里。
    pub extra_markers: Vec<String>,
}

impl TopicStyle {
    /// 下划线式主题底下那条线的颜色和粗细，就是它的边框（docs/format/03 §5.5.1）。
    /// 边框关掉时没有线，宽度为 0。
    pub fn underline_stroke(&self) -> (Color, f32) {
        match self.border_color {
            Some(color) => (color, self.border_width),
            None => (self.line_color, 0.0),
        }
    }
}

/// 一张画布上全部主题的外观。
#[derive(Clone, Debug)]
pub struct SheetStyles {
    pub background: Color,
    /// 文件没有带 theme，用的是本软件自己的默认外观。
    pub builtin_theme: bool,
    topics: HashMap<TopicKey, Arc<TopicStyle>>,
}

impl SheetStyles {
    /// 只有一个主题的外观，单独重排它时用。
    pub fn single(key: TopicKey, style: TopicStyle, builtin_theme: bool) -> Self {
        Self {
            background: Color::WHITE,
            builtin_theme,
            topics: HashMap::from([(key, Arc::new(style))]),
        }
    }

    pub fn topic(&self, key: TopicKey) -> Option<&TopicStyle> {
        self.topics.get(&key).map(Arc::as_ref)
    }

    pub fn len(&self) -> usize {
        self.topics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.topics.is_empty()
    }
}

fn properties(holder: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    holder?.get("properties")?.as_object()
}

/// 样式值在文件里几乎都是字符串，个别是数字或布尔，统一成字符串再解析。
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// 解析长度：`"14pt"`、`"14"`、`"1.5px"` 都取前面的数字。
fn length(value: &str) -> Option<f32> {
    let digits: String = value
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    digits.parse().ok().filter(|v: &f32| v.is_finite())
}

struct Cascade<'a> {
    theme: &'a Value,
    /// `theme` 是文件带的，不是软件的默认外观。
    from_file: bool,
    map: Option<&'a serde_json::Map<String, Value>>,
    sheet_style: Option<&'a serde_json::Map<String, Value>>,
    multi_colors: Vec<Color>,
    /// theme 带 `colorThemeId`。旧文件没有，这时底色和字色没写就查兜底表。
    has_color_theme: bool,
    /// 自动挑文字颜色时的候选色（没有多分支配色时用）。
    text_candidates: Vec<Color>,
    compact: bool,
    levels: levels::Levels<'a>,
}

/// theme 里没写时直接当作「跟随」的键（`docs/format/03` §5.5.1）。
const INHERIT_WHEN_MISSING: &[&str] = &[
    "line-width",
    "line-color",
    "line-pattern",
    "border-line-width",
    "border-line-color",
    "border-line-pattern",
    "svg:fill",
    "fo:color",
];

/// 写在画布 style 上、对全部主题生效的键（map.branchLineWidth、map.handDrawn、
/// map.globalFont 写这几项）。
const SHEET_WIDE_KEYS: &[&str] = &["line-width", "line-pattern", "fo:font-family"];

impl<'a> Cascade<'a> {
    /// 一张画布的层叠来源和画布底色。
    fn of(entry: &'a mm_model::Sheet) -> (Cascade<'a>, Color) {
        let file_theme = entry.extra.get("theme").filter(|t| t.is_object());
        let theme = file_theme.unwrap_or(&theme::BUILTIN);
        let mut cascade = Cascade {
            theme,
            from_file: file_theme.is_some(),
            map: properties(theme.get("map")),
            sheet_style: properties(entry.extra.get("style")),
            multi_colors: Vec::new(),
            has_color_theme: theme.get("colorThemeId").is_some_and(|id| !id.is_null()),
            text_candidates: Vec::new(),
            compact: entry
                .extra
                .get("compactLayoutModeLevel")
                .and_then(Value::as_str)
                == Some("Second"),
            levels: levels::Levels::of(&entry.extra),
        };
        let colors = |key: &str| -> Vec<Color> {
            cascade
                .map_value(key)
                .map(|list| list.split_whitespace().filter_map(Color::parse).collect())
                .unwrap_or_default()
        };
        let (multi, list) = (colors("multi-line-colors"), colors("color-list"));
        cascade.text_candidates = match (list.is_empty(), multi.is_empty()) {
            (false, _) => list,
            (true, false) => multi.clone(),
            (true, true) => vec![Color::WHITE, Color::BLACK],
        };
        cascade.multi_colors = multi;
        let background = cascade
            .map_value("svg:fill")
            .and_then(|v| Color::parse(&v))
            .unwrap_or(Color::WHITE);
        (cascade, background)
    }

    /// 画布属性：画布自己的 style 优先，其次 theme.map。
    fn map_value(&self, key: &str) -> Option<String> {
        self.sheet_style
            .and_then(|p| p.get(key))
            .or_else(|| self.map.and_then(|p| p.get(key)))
            .and_then(text)
    }

    fn class_value(&self, class: &str, key: &str) -> Option<String> {
        properties(self.theme.get(class))
            .and_then(|p| p.get(key))
            .and_then(text)
    }

    /// 文件自带的画布主题在这几个类别里写了 `key`。
    fn written<'c>(&self, classes: impl IntoIterator<Item = &'c str>, key: &str) -> bool {
        self.from_file
            && classes
                .into_iter()
                .any(|c| self.class_value(c, key).is_some())
    }

    /// 按层叠顺序找一个属性。`preset` 是多分支配色这类派生值，排在用户类别之后、
    /// 默认类别之前。
    fn lookup(
        &self,
        [own, level]: [Option<&serde_json::Map<String, Value>>; 2],
        user_classes: &[&str],
        default_classes: &[String],
        kind: Kind,
        key: &str,
        preset: Option<String>,
    ) -> Option<String> {
        own.and_then(|p| p.get(key))
            .and_then(text)
            .or_else(|| {
                // 这一层的预设。套了命名样式的主题，样式里写了的项照命名样式。
                let named = |c: &&str| self.class_value(c, key).is_some();
                let value = level?.get(key).and_then(text)?;
                (!user_classes.iter().any(named)).then_some(value)
            })
            .or_else(|| {
                // 画布自己的 style 排在 theme.global 之前（docs/format/03 §5.5 的优先级
                // sheet.style > theme.global）。画布级的背景、配色等键不落到主题上，
                // 只取 map.* 命令写进画布样式、对全部主题生效的这几项。
                SHEET_WIDE_KEYS
                    .contains(&key)
                    .then(|| self.sheet_style.and_then(|p| p.get(key)).and_then(text))
                    .flatten()
            })
            .or_else(|| self.class_value("global", key))
            .or_else(|| user_classes.iter().find_map(|c| self.class_value(c, key)))
            .or(preset)
            .or_else(|| {
                default_classes
                    .iter()
                    .find_map(|c| self.class_value(c, key))
            })
            .or_else(|| {
                self.inherits_when_missing(kind, key)
                    .then(|| "inherited".into())
            })
            .or_else(|| {
                user_classes
                    .iter()
                    .copied()
                    .chain([kind.class()])
                    .find_map(|c| fallback::value(c, key))
                    .map(str::to_string)
            })
    }

    /// 这个键在 theme 里没写时，是不是直接跟随（而不去查兜底表）。
    fn inherits_when_missing(&self, kind: Kind, key: &str) -> bool {
        if !INHERIT_WHEN_MISSING.contains(&key) {
            return false;
        }
        let exempt = match key {
            "line-width" | "line-color" | "line-pattern" => kind == Kind::Central,
            "svg:fill" => !self.has_color_theme || self.multi_colors.is_empty(),
            "fo:color" => !self.has_color_theme,
            _ => false,
        };
        !exempt
    }
}

struct Pending {
    key: TopicKey,
    kind: Kind,
    depth: usize,
    /// 所在的主分支在中心主题下的序号，用来取多分支配色。
    branch: Option<usize>,
    parent: Option<TopicKey>,
    /// 父主题自己写了 multi-line-colors（style.branchColored）时，本主题按序号分到的线色。
    palette: Option<Color>,
}

/// 算出一张画布上全部主题的外观。画布序号无效时返回 `None`。
pub fn resolve(doc: &Document, sheet: usize) -> Option<SheetStyles> {
    resolve_branch(doc, sheet, None)
}

/// 局部排版只解析祖先链和目标子树。沿用主分支在完整画布里的序号。
pub fn resolve_branch(
    doc: &Document,
    sheet: usize,
    branch: Option<TopicKey>,
) -> Option<SheetStyles> {
    let entry = doc.sheets().get(sheet)?;
    let mut path = Vec::new();
    if let Some(mut k) = branch {
        while k != entry.root {
            path.push(k);
            k = doc.topic(k)?.parent()?;
        }
    }
    let (cascade, background) = Cascade::of(entry);
    let file_theme = entry.extra.get("theme").filter(|t| t.is_object());

    let rules = rules::Rules::of(doc, sheet);
    let mut picks: HashMap<TopicKey, decide::Mark> = HashMap::new();
    let mut topics: HashMap<TopicKey, Arc<TopicStyle>> = HashMap::new();
    let mut defaults = HashMap::new();
    let mut inks: HashMap<(Color, Color), Color> = HashMap::new();
    let mut stack = vec![Pending {
        key: entry.root,
        kind: Kind::Central,
        depth: 0,
        branch: None,
        parent: None,
        palette: None,
    }];
    while let Some(item) = stack.pop() {
        let Some(topic) = doc.topic(item.key) else {
            continue;
        };
        let style = {
            let parent = item
                .parent
                .and_then(|key| topics.get(&key))
                .map(Arc::as_ref);
            // 普通子主题只从父主题继承这三个线条属性。层级参与 levelN 级联，
            // 主分支配色、用户类和显式样式仍走完整解析。
            // 大图中同级普通主题复用同一份只读样式，单独着色时再复制。
            let resolve = || Arc::new(compute(&cascade, topic, &item, parent, background));
            if item.kind == Kind::Sub
                && item.palette.is_none()
                && !topic.extra.contains_key("style")
                && !topic.extra.contains_key("class")
                && let Some(p) = parent
                && defaults.len() < 4096
            {
                defaults
                    .entry((
                        item.depth,
                        p.line_color,
                        p.line_width.to_bits(),
                        p.line_pattern,
                    ))
                    .or_insert_with(resolve)
                    .clone()
            } else {
                resolve()
            }
        };
        let mut style = style;
        if let Some(rules) = &rules {
            rules.paint(item.key, topic, item.depth, &mut style);
        }
        if let Some(mark) = picks.remove(&item.key) {
            mark.paint(Arc::make_mut(&mut style));
        }
        // 默认外观的深色字是照浅色画布配的；画布换成深色、鲜艳的颜色后要跟着调。
        if style.own_text_color && !background.is_pale() {
            let under = style.fill.map_or(background, |f| f.over(background));
            let ink = style.text_color;
            Arc::make_mut(&mut style).text_color = *inks
                .entry((ink, under))
                .or_insert_with(|| ink.legible_on(under));
        }
        picks.extend(decide::marks_under(doc, item.key));
        topics.insert(item.key, style);

        let next = path.pop();
        // 「该分支彩虹色」：主题自己的 multi-line-colors 按序号分给它的子分支，
        // 与画布级多分支配色分给主分支同一规则（主题上的写法未经原版确认）。
        let own_palette: Vec<Color> = properties(topic.extra.get("style"))
            .and_then(|p| p.get("multi-line-colors"))
            .and_then(Value::as_str)
            .map(|list| list.split_whitespace().filter_map(Color::parse).collect())
            .unwrap_or_default();
        for (index, child) in topic.children().iter().enumerate() {
            if next.is_some_and(|key| key != *child) {
                continue;
            }
            stack.push(Pending {
                key: *child,
                kind: if item.depth == 0 {
                    Kind::Main
                } else {
                    Kind::Sub
                },
                depth: item.depth + 1,
                branch: item.branch.or((item.depth == 0).then_some(index)),
                parent: Some(item.key),
                palette: (!own_palette.is_empty()).then(|| own_palette[index % own_palette.len()]),
            });
        }
        for group in topic.aux() {
            let kind = match group.kind.as_str() {
                "detached" => Kind::Floating,
                "summary" => Kind::Summary,
                "callout" => Kind::Callout,
                _ => Kind::Sub,
            };
            // 画布 floatingTopicAutoColor 为 follow-color-theme 时，自由主题按序号取
            // 多分支配色，和主分支同一规则（字段见 docs/format/02，跟随规则未经原版确认）。
            let follow = kind == Kind::Floating
                && !cascade.multi_colors.is_empty()
                && entry
                    .extra
                    .get("floatingTopicAutoColor")
                    .and_then(Value::as_str)
                    == Some("follow-color-theme");
            for (index, child) in group.items.iter().enumerate() {
                if next.is_some_and(|key| key != *child) {
                    continue;
                }
                stack.push(Pending {
                    key: *child,
                    kind,
                    depth: item.depth + 1,
                    branch: item.branch,
                    parent: Some(item.key),
                    palette: follow
                        .then(|| cascade.multi_colors[index % cascade.multi_colors.len()]),
                });
            }
        }
    }

    Some(SheetStyles {
        background,
        builtin_theme: file_theme.is_none(),
        topics,
    })
}

fn compute(
    cascade: &Cascade<'_>,
    topic: &mm_model::Topic,
    item: &Pending,
    parent: Option<&TopicStyle>,
    background: Color,
) -> TopicStyle {
    debug_assert!(matches!(topic.slot(), Slot::Attached | Slot::Aux(_)));
    let own = properties(topic.extra.get("style"));
    let class_attr = topic
        .extra
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let user_classes: Vec<&str> = class_attr
        .split_whitespace()
        .filter(|c| *c != "topic")
        .collect();
    let mut default_classes = Vec::new();
    let level = format!("level{}", item.depth);
    if item.kind == Kind::Sub && cascade.theme.get(&level).is_some() {
        default_classes.push(level);
    }
    default_classes.push(item.kind.class().to_string());

    let level = matches!(item.kind, Kind::Central | Kind::Main | Kind::Sub)
        .then(|| cascade.levels.at(item.depth))
        .flatten();
    let get = |key: &str| {
        cascade.lookup(
            [own, level],
            &user_classes,
            &default_classes,
            item.kind,
            key,
            None,
        )
    };
    let inherited = |value: &Option<String>| value.as_deref() == Some("inherited");

    // 分支线：主分支可以取多分支配色，其余默认沿用父主题的。
    let multi = item.palette.or_else(|| {
        (item.kind == Kind::Main)
            .then(|| {
                item.branch
                    .filter(|_| !cascade.multi_colors.is_empty())
                    .map(|i| cascade.multi_colors[i % cascade.multi_colors.len()])
            })
            .flatten()
    });
    let line_color_raw = cascade.lookup(
        [own, level],
        &user_classes,
        &default_classes,
        item.kind,
        "line-color",
        multi.map(Color::to_hex),
    );
    let line_color = match &line_color_raw {
        Some(value) if value != "inherited" => Color::parse(value),
        _ => None,
    }
    .or(parent.map(|p| p.line_color))
    .unwrap_or(Color::BLACK);
    let line_width_raw = get("line-width");
    let line_width = line_width_raw
        .as_deref()
        .filter(|_| !inherited(&line_width_raw))
        .and_then(length)
        .or(parent.map(|p| p.line_width))
        .unwrap_or(1.0);
    let line_pattern_raw = get("line-pattern");
    let line_pattern = line_pattern_raw
        .as_deref()
        .filter(|_| !inherited(&line_pattern_raw))
        .map(LinePattern::parse)
        .or(parent.map(|p| p.line_pattern))
        .unwrap_or(LinePattern::Solid);
    let line_sketch = line_pattern_raw
        .as_deref()
        .filter(|_| !inherited(&line_pattern_raw))
        .map(LinePattern::is_sketch)
        .or(parent.map(|p| p.line_sketch))
        .unwrap_or(false);
    let line_class = get("line-class")
        .map(|id| LineClass::parse(&id))
        .unwrap_or(LineClass::RoundedElbow);

    // 标注主题的形状写在 callout-shape-class 里，读取时换回主题形状（docs/format/02 §8）。
    let callout_shape = (item.kind == Kind::Callout)
        .then(|| {
            own.and_then(|p| p.get("callout-shape-class"))
                .and_then(text)
        })
        .flatten()
        .and_then(|id| {
            Some(
                match id.strip_prefix("org.xmind.calloutTopicShape.balloon.")? {
                    "ellipse" => "org.xmind.topicShape.ellipse",
                    "roundedRect" => "org.xmind.topicShape.roundedRect",
                    "rectangle" => "org.xmind.topicShape.rect",
                    _ => return None,
                }
                .to_string(),
            )
        });
    let shape_id = callout_shape
        .or_else(|| get("shape-class"))
        .unwrap_or_else(|| "org.xmind.topicShape.roundedRect".into());
    let shape = Shape::parse(&shape_id);

    let fill_raw = get("svg:fill");
    let fill = match fill_raw.as_deref() {
        // 跟随线色：主分支直接用线色；更深的层级在多分支配色下用两成不透明的线色。
        // 其余类别跟随时原版画成什么没查清，按不填充处理（未经原版确认）。
        Some("inherited") => match item.kind {
            Kind::Main => Some(line_color),
            Kind::Sub if cascade.multi_colors.is_empty() => Some(line_color),
            Kind::Sub => Some(line_color.over(background).with_alpha(0.2)),
            _ => None,
        },
        Some("none") => None,
        Some(value) => Color::parse(value),
        None => Some(Color::WHITE),
    }
    .filter(|_| {
        get("fill-pattern").as_deref() != Some("none")
            && !matches!(
                shape,
                Shape::Underline | Shape::Glyph(Glyph::DoubleUnderline)
            )
    });
    // 自由主题跟随配色（floatingTopicAutoColor）时，没自己写填充的用分到的配色填充
    // （未经原版确认）。
    let fill = match item.palette {
        Some(color)
            if item.kind == Kind::Floating
                && own.and_then(|p| p.get("svg:fill")).is_none()
                && fill.is_some() =>
        {
            Some(color)
        }
        _ => fill,
    };

    let border_raw = get("border-line-color");
    let border_color = match border_raw.as_deref() {
        Some("inherited") => Some(line_color),
        Some("none") => None,
        Some(value) => Color::parse(value),
        None => Some(Color::BLACK),
    };
    let gap = |key: &str| {
        own?.get(key)?
            .as_str()?
            .parse::<u16>()
            .ok()
            .filter(|&n| n <= 512)
    };
    let border_width_raw = get("border-line-width");
    let border_width = match border_width_raw.as_deref() {
        Some("inherited") => line_width,
        Some(value) => length(value).unwrap_or(1.0),
        None => 1.0,
    };
    let border_pattern_raw = get("border-line-pattern");
    let (border_pattern, border_sketch) = match border_pattern_raw.as_deref() {
        Some("inherited") => (line_pattern, line_sketch),
        Some(value) => (LinePattern::parse(value), LinePattern::is_sketch(value)),
        None => (LinePattern::Solid, false),
    };
    let border_color =
        border_color.filter(|_| border_width > 0.0 && border_pattern != LinePattern::None);

    let text_raw = get("fo:color");
    // 自己写的，或者文件自带的画布主题写的，都算用户的数据；默认外观和兜底表里的不算。
    let text_written = text_raw.as_deref().is_some_and(|v| v != "inherited")
        && (own.is_some_and(|p| p.contains_key("fo:color"))
            || cascade.written(
                ["global"]
                    .into_iter()
                    .chain(user_classes.iter().copied())
                    .chain(default_classes.iter().map(String::as_str)),
                "fo:color",
            ));
    let text_color = match text_raw.as_deref() {
        Some(value) if value != "inherited" => Color::parse(value),
        _ => None,
    }
    // 没有指定文字颜色时，挑一个和底色对比够强的。
    .unwrap_or_else(|| {
        let under = fill.map_or(background, |f| f.over(background));
        let shade;
        let candidates: &[Color] = match item.kind {
            _ if cascade.multi_colors.is_empty() => &cascade.text_candidates,
            Kind::Main => &[Color::WHITE, Color::BLACK],
            Kind::Sub => {
                shade = [Color::WHITE, line_color.with_lightness(0.2)];
                &shade
            }
            _ => &cascade.text_candidates,
        };
        Color::readable_on(under, candidates)
    });

    let weight = get("fo:font-weight").unwrap_or_default();
    let decoration = get("fo:text-decoration").unwrap_or_default();
    TopicStyle {
        kind: item.kind,
        shape,
        shape_id,
        fill,
        border_color,
        border_width,
        border_pattern,
        border_sketch,
        fill_pattern: get("fill-pattern")
            .map(|v| FillPattern::parse(&v))
            .unwrap_or_default(),
        text_color,
        own_text_color: !text_written,
        font_size: get("fo:font-size")
            .as_deref()
            .and_then(length)
            .filter(|size| *size > 0.0)
            .unwrap_or(12.0),
        bold: font_weight(&weight).is_some_and(|w| w >= 600),
        weight: font_weight(&weight).unwrap_or(400),
        italic: get("fo:font-style").as_deref() == Some("italic"),
        underline: decoration.contains("underline"),
        strike: decoration.contains("line-through"),
        align: match get("fo:text-align").as_deref() {
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            _ => Align::Left,
        },
        line_color,
        line_width,
        line_pattern,
        line_sketch,
        line_class,
        font_family: get("fo:font-family").filter(|f| !f.is_empty() && f != "inherited"),
        cjk_font: cascade
            .map_value("cjk-font-family")
            .filter(|f| !f.is_empty() && f != "inherited"),
        text_case: get("fo:text-transform")
            .map(|v| TextCase::parse(&v))
            .unwrap_or_default(),
        end_arrow: match get("arrow-end-class").as_deref() {
            Some("inherited") | None => parent.is_some_and(|p| p.end_arrow),
            Some(v) => !v.ends_with("none"),
        },
        tapered: item.kind == Kind::Central
            && own
                .and_then(|p| p.get("line-tapered"))
                .and_then(text)
                .or_else(|| cascade.map_value("line-tapered"))
                .as_deref()
                == Some("tapered"),
        extra_markers: Vec::new(),
        parent_gap: gap("ramo.parentGap"),
        sibling_gap: gap("ramo.siblingGap"),
        padding: gap("ramo.padding"),
        compact: cascade.compact,
    }
}
