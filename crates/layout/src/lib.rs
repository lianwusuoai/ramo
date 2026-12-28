//! 自动布局。
//!
//! 输入是文档和一个量字接口，输出是每个主题的矩形和连线，不依赖窗口和显卡。
//! 桌面端接入真实字体排版时只需要换掉 [`TextMeasurer`] 的实现。
//!
//! 每个主题按自己所属的结构给子主题排位，不同结构可以混用，做法见 `engine` 模块。

mod backdrop;
pub use backdrop::{
    Backdrop, HIGHLIGHT, LABEL_INK, LABEL_LINE, NOTE_INK, NOTE_PAPER, ZONE_TITLE_INK,
};
mod boundaries;
pub use boundaries::{Boundary, BoundaryTitle, parse_range};
pub mod direction;
mod draw;
mod engine;
mod figure;
mod grid;
mod growth;
pub use engine::map_cuts;
mod legend;
pub use legend::{LegendDraw, LegendEntry, LegendRow, legend_entries, legend_layout};
mod marker;
mod marker_set;
mod numbering;
mod only;
pub use grid::{GridLine, PlacedGrid};
pub use mm_style::grid::{GRID, Grid, MAX_COLUMNS, MAX_ROWS};
pub use only::Only;
/// 单独加了密码的一支，内容见 `topic.lock`。
pub const LOCKED: &str = "ramo.locked";
mod table;
pub(crate) use engine::spacing;
pub use table::{CellKind, CellStyle, TableCell};
mod rel_lines;
mod relationships;
mod tidy;
mod wallpaper;
mod wrap;
pub use mm_style::font_weight;
pub use mm_style::rel::{Jump, REL_ENDS, REL_JUMPS, REL_NOTE, end_texts, jump_of, rel_note};
pub use mm_style::title_links::{TITLE_LINKS, title_links, valid_title_url};
pub use rel_lines::{Piece, jump_pieces};
pub use relationships::{NOTE_DOT, Relationship, cubic_point};
pub use wallpaper::{Fit, WALLPAPER, WALLPAPER_OPACITY, Wallpaper};

pub use draw::{Connector, Outline, Seg, outline};
pub use figure::{Figure, figure, triangulate};
pub use growth::{Growth, growth_seconds};
pub use marker::{MarkerArt, Prim, info_art, marker_art, topic_info_art};
use mm_model::{Document, TopicKey};
pub use mm_style::{
    Align, Color, ElementStyle, FillPattern, Glyph, Kind, LineClass, LinePattern, Shape,
    SheetStyles, TextCase, TopicStyle, builtin_theme, compact, conditions, custom_shape, dates,
    decide, fields, formula, inline_math, labels, levels, numbers, resolve, rules, textmatch,
    variants,
};
pub use tidy::LABEL_FONT;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.w / 2.0
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// 量一段文字占多大。布局只通过它了解字体。
pub trait TextMeasurer {
    /// 首次打开大图时可提前量一批普通标题。无需缓存的实现不遍历主题。
    fn prepare_titles<'a>(&self, _titles: &mut dyn Iterator<Item = (&'a str, Face<'a>)>) {}

    fn measure(&self, text: &str, font_size: f32) -> Size;

    /// 按指定的字体、字重量字。不区分字体的实现只看字号。
    fn measure_face(&self, text: &str, face: &Face) -> Size {
        self.measure(text, face.size)
    }
}

/// 一段文字用什么字体。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face<'a> {
    pub size: f32,
    /// CSS 字重，400 是常规，700 是粗体。
    pub weight: u16,
    pub italic: bool,
    pub family: Option<&'a str>,
    /// 画布给中日韩文字单独指定的字体。
    pub cjk: Option<&'a str>,
}

impl<'a> Face<'a> {
    pub fn plain(size: f32) -> Self {
        Self {
            size,
            weight: 400,
            italic: false,
            family: None,
            cjk: None,
        }
    }

    /// 主题标题的字体。
    pub fn of(style: &'a TopicStyle, size: f32) -> Self {
        Self {
            size,
            weight: style.weight,
            italic: style.italic,
            family: style.font_family.as_deref(),
            cjk: style.cjk_font.as_deref(),
        }
    }
}

/// 不读字体的估算：中日韩文字和表情按一个字宽，其余按 0.56 个字宽。
/// 用于无界面运行和测试，结果稳定，但和真实排版有出入。
pub struct EstimateMeasurer;

impl TextMeasurer for EstimateMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        let mut lines = 0usize;
        let mut widest = 0.0f32;
        for line in text.split('\n') {
            lines += 1;
            let width: f32 = line
                .chars()
                .map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.56 })
                .sum();
            widest = widest.max(width);
        }
        Size {
            w: widest * font_size,
            h: lines.max(1) as f32 * font_size * 1.4,
        }
    }
}

/// 布局用到的间距和字号。
#[derive(Clone, Debug, PartialEq)]
pub struct Metrics {
    /// 按层级取字号，超出的层级用最后一个。
    pub font_sizes: Vec<f32>,
    pub pad_x: f32,
    pub pad_y: f32,
    pub min_width: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            font_sizes: vec![22.0, 16.0, 14.0],
            pad_x: 14.0,
            pad_y: 8.0,
            min_width: 36.0,
        }
    }
}

impl Metrics {
    pub fn font_size(&self, depth: usize) -> f32 {
        self.font_sizes
            .get(depth)
            .or(self.font_sizes.last())
            .copied()
            .unwrap_or(14.0)
    }
}

/// 中心主题用的结构。子主题可以各自用别的结构，见 `engine`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// 中心主题居中，分支分列左右。
    MindMap,
    /// 同上，右侧放几个主分支由文件指定。
    MindMapUnbalanced,
    LogicRight,
    LogicLeft,
    BraceRight,
    BraceLeft,
    OrgDown,
    OrgUp,
    TreeRight,
    TreeLeft,
    TreeRightUp,
    TreeLeftUp,
    TreeAlignedLeft,
    TreeAlignedRight,
    TreeAlignedLeftUp,
    TreeAlignedRightUp,
    /// 竖直时间轴，子主题在主干两侧交替。
    TimelineVertical,
    TimelineVerticalUp,
    /// 水平时间轴，子主题挂在轴上主题的上下。
    TimelineHorizontal,
    TimelineHorizontalRtl,
    /// 水平时间轴，子主题统一挂在轴线上方（离轴向上）。
    TimelineHorizontalUp,
    /// 水平时间轴，子主题统一挂在轴线下方（离轴向下）。
    TimelineHorizontalDown,
    /// 竖直时间轴，轴线穿过各个主题。
    TimelineThrough,
    TimelineThroughUp,
    /// 同上，轴上主题的子主题左右对称展开。
    TimelineSymmetric,
    TimelineSymmetricUp,
    /// 水平时间轴，主题在轴线上下交替。
    TimelineSided,
    TimelineSidedRtl,
    FishboneLeftHeaded,
    FishboneRightHeaded,
    /// 矩阵（按行），根是标题，子主题是主表头，孙主题按标签组合进列。
    Matrix,
    /// 矩阵（按列），行列与 Matrix 互换。
    MatrixColumn,
    /// 树型表格，标题在左。
    TreeTable,
    /// 树型表格，标题置顶。
    TreeTableTop,
    /// 树型表格，标题在右。
    TreeTableRight,
    /// 树型表格，标题在底。
    TreeTableBottom,
    /// 网格（标准）。
    Grid,
    /// 网格（头脑风暴，便签式）。
    GridBrainstorming,
}

impl Structure {
    /// 已经实现的全部结构。
    pub const ALL: [Structure; 38] = [
        Structure::MindMap,
        Structure::MindMapUnbalanced,
        Structure::LogicRight,
        Structure::LogicLeft,
        Structure::BraceRight,
        Structure::BraceLeft,
        Structure::OrgDown,
        Structure::OrgUp,
        Structure::TreeRight,
        Structure::TreeLeft,
        Structure::TreeRightUp,
        Structure::TreeLeftUp,
        Structure::TreeAlignedLeft,
        Structure::TreeAlignedRight,
        Structure::TreeAlignedLeftUp,
        Structure::TreeAlignedRightUp,
        Structure::TimelineVertical,
        Structure::TimelineVerticalUp,
        Structure::TimelineHorizontal,
        Structure::TimelineHorizontalRtl,
        Structure::TimelineHorizontalUp,
        Structure::TimelineHorizontalDown,
        Structure::TimelineThrough,
        Structure::TimelineThroughUp,
        Structure::TimelineSymmetric,
        Structure::TimelineSymmetricUp,
        Structure::TimelineSided,
        Structure::TimelineSidedRtl,
        Structure::FishboneLeftHeaded,
        Structure::FishboneRightHeaded,
        Structure::Matrix,
        Structure::MatrixColumn,
        Structure::TreeTable,
        Structure::TreeTableTop,
        Structure::TreeTableRight,
        Structure::TreeTableBottom,
        Structure::Grid,
        Structure::GridBrainstorming,
    ];

    /// 功能清单里的名称，对应清单项 `structure.<名称>`。
    pub fn name(self) -> &'static str {
        match self {
            Structure::MindMap => "mindMap",
            Structure::MindMapUnbalanced => "mindMap.unbalanced",
            Structure::LogicRight => "logic.right",
            Structure::LogicLeft => "logic.left",
            Structure::BraceRight => "brace.right",
            Structure::BraceLeft => "brace.left",
            Structure::OrgDown => "org.down",
            Structure::OrgUp => "org.up",
            Structure::TreeRight => "tree.right",
            Structure::TreeLeft => "tree.left",
            Structure::TreeRightUp => "tree.right.up",
            Structure::TreeLeftUp => "tree.left.up",
            Structure::TreeAlignedLeft => "tree.alignedLeft",
            Structure::TreeAlignedRight => "tree.alignedRight",
            Structure::TreeAlignedLeftUp => "tree.alignedLeft.up",
            Structure::TreeAlignedRightUp => "tree.alignedRight.up",
            Structure::TimelineVertical => "timeline.vertical",
            Structure::TimelineVerticalUp => "timeline.vertical.up",
            Structure::TimelineHorizontal => "timeline.horizontal",
            Structure::TimelineHorizontalRtl => "timeline.horizontal.rtl",
            Structure::TimelineHorizontalUp => "timeline.horizontal.up",
            Structure::TimelineHorizontalDown => "timeline.horizontal.down",
            Structure::TimelineThrough => "timeline.through",
            Structure::TimelineThroughUp => "timeline.through.up",
            Structure::TimelineSymmetric => "timeline.symmetric",
            Structure::TimelineSymmetricUp => "timeline.symmetric.up",
            Structure::TimelineSided => "timeline.sided",
            Structure::TimelineSidedRtl => "timeline.sided.rtl",
            Structure::FishboneLeftHeaded => "fishbone.leftHeaded",
            Structure::FishboneRightHeaded => "fishbone.rightHeaded",
            Structure::Matrix => "matrix",
            Structure::MatrixColumn => "matrix.column",
            Structure::TreeTable => "treeTable",
            Structure::TreeTableTop => "treeTable.top",
            Structure::TreeTableRight => "treeTable.right",
            Structure::TreeTableBottom => "treeTable.bottom",
            Structure::Grid => "grid",
            Structure::GridBrainstorming => "grid.brainstorming",
        }
    }
}

/// 方向。用在两处：子主题在父主题的哪一边，以及主题自己的子主题往哪边长。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Center,
    Left,
    Right,
    Down,
    Up,
}

/// 一条分支线。
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// 线连到的子主题在 `nodes` 里的下标。
    pub node: usize,
    pub color: Color,
    pub width: f32,
    pub pattern: LinePattern,
    pub shape: Connector,
}

impl Link {
    /// 普通分支线（不是概要括号、标注引线、脊线）。
    fn is_branch<'n>(&self, nodes: &'n [Placed]) -> Option<(&'n Placed, &'n Placed)> {
        let child = nodes.get(self.node)?;
        let parent = nodes.get(child.parent?)?;
        child.aux.is_none().then_some((parent, child))
    }

    /// 渐细分支线的填充轮廓（docs/format/05 §1.7）。中心主题打开渐细、线型为实线时
    /// 给出：粗端在中心主题一侧，半宽 k·w（k 按连线类型），细端总宽 w，中间线性过渡。
    /// 曲线控制点处的 0.8w 细节简化成线性过渡（未经原版确认）。
    pub fn taper_outline(&self, nodes: &[Placed]) -> Option<Vec<(f32, f32)>> {
        let (parent, _) = self.is_branch(nodes)?;
        if !parent.style.tapered || self.pattern != LinePattern::Solid {
            return None;
        }
        let k = match parent.style.line_class {
            LineClass::Straight => 1.5,
            LineClass::Elbow | LineClass::RoundedElbow => 1.2,
            LineClass::Curve | LineClass::Other => 1.8,
        };
        let path = self.shape.flatten().into_iter().next()?;
        if path.len() < 2 {
            return None;
        }
        let w = self.width.max(0.5);
        let mut lengths = vec![0.0f32];
        for pair in path.windows(2) {
            let d = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
            lengths.push(lengths[lengths.len() - 1] + d);
        }
        let total = lengths[lengths.len() - 1].max(0.01);
        let mut left = Vec::with_capacity(path.len());
        let mut right = Vec::with_capacity(path.len());
        for (i, p) in path.iter().enumerate() {
            let (a, b) = (path[i.saturating_sub(1)], path[(i + 1).min(path.len() - 1)]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(0.0001);
            let (nx, ny) = (-dy / len, dx / len);
            let t = lengths[i] / total;
            let half = k * w + (w / 2.0 - k * w) * t;
            left.push((p.0 + nx * half, p.1 + ny * half));
            right.push((p.0 - nx * half, p.1 - ny * half));
        }
        right.reverse();
        left.extend(right);
        Some(left)
    }

    /// 分支线末端箭头（子主题的 arrow-end-class）：尖端在线的终点。
    pub fn end_arrow(&self, nodes: &[Placed]) -> Option<[(f32, f32); 3]> {
        let (_, child) = self.is_branch(nodes)?;
        if !child.style.end_arrow || self.pattern == LinePattern::None {
            return None;
        }
        let path = self.shape.flatten().into_iter().last()?;
        let tip = *path.last()?;
        let back = path
            .iter()
            .rev()
            .find(|p| (p.0 - tip.0).hypot(p.1 - tip.1) > 1.0)?;
        Some(relationships::arrow(tip, *back, self.width))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub topic: TopicKey,
    pub rect: Rect,
    pub depth: usize,
    /// 在父主题的哪一边。树形图的子主题在父主题下方，这里记的是它向哪一侧伸出。
    pub side: Side,
    /// 自己的子主题往哪边长，折叠标记画在这一边。
    pub grow: Side,
    /// 普通子主题按文档顺序沿横轴排列时的前进方向，含祖先镜像。
    pub horizontal_order: Option<Side>,
    pub font_size: f32,
    /// 文字到边框的距离。
    pub pad_x: f32,
    pub pad_y: f32,
    /// 算好的外观：填充、边框、文字、分支线。
    pub style: TopicStyle,
    /// 父主题在 `nodes` 里的下标。
    pub parent: Option<usize>,
    /// 因为折叠而没有显示的后代数量。
    pub hidden: usize,
    /// 标题文字占的位置，相对主题盒子的左上角。
    pub text: Rect,
    /// 标记，按文件里的顺序。排在前面的画在上层。
    pub markers: Vec<PlacedMarker>,
    /// 仅当折行时存储换行后的标题，不改动文档。
    pub wrapped_title: Option<String>,
    /// 标签的实际排版框，相对主题左上角。
    pub labels: Vec<(String, Rect)>,
    pub image: Option<PlacedImage>,
    /// 编号文本和它在盒子里的位置（相对主题盒子左上角）。没有编号时为 `None`。
    pub numbering: Option<PlacedNumbering>,
    /// 附属主题类别（"summary" / "callout"）。普通主题为 `None`。
    /// 附属主题不占父主题的普通子主题位次，位置由概要/标注规则计算。
    pub aux: Option<String>,
    /// 富文本标题的段（attributedTitle），位置相对主题盒子左上角。
    /// 纯文本主题为 `None`。折行后一段可能拆成多个，仍按阅读顺序排列。
    pub spans: Option<Vec<PlacedSpan>>,
    /// 「块」模式显示的笔记卡片（主题盒子下方），没有或不显示时为 `None`。
    pub note: Option<PlacedNote>,
    /// 标题和任务行之间的主题说明。
    pub details: Option<Box<PlacedDetails>>,
    /// 说明下面的小表格。
    pub grid: Option<Box<PlacedGrid>>,
    /// 主题内显示的任务信息行，未开启或无任务时为 `None`。
    pub task: Option<PlacedTask>,
    /// 本主题被 task.highlight 命令列入突出集合（渲染端画高亮底色）。
    pub highlighted: bool,
}

/// 千枝扩展，未经原版确认。只在有说明时分配排版信息。
pub const DETAILS: &str = "ramo.details";

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedDetails {
    pub text: String,
    pub width: f32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub line_height: f32,
}

/// 富文本标题的一段。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedSpan {
    pub text: String,
    /// 这一段的位置。同一行各段的 `y` 和 `h` 相同，等于整行的高度。
    pub rect: Rect,
    pub weight: Option<String>,
    pub color: Option<String>,
    pub font_size: f32,
    /// 段自己写的字体，没写时用主题的。
    pub family: Option<String>,
    /// 斜体、下划线、删除线：段自己写了就按段的，没写时沿用主题样式。
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// 文字底色（fo:background-color）。
    pub mark: Option<Color>,
    /// 点这段文字打开的网址。
    pub link: Option<String>,
}

impl PlacedSpan {
    /// 这段文字用的颜色：自己写了就用自己的，没写用标题的 `base`；
    /// 有底色而 `base` 在上面看不清时换成看得清的。
    pub fn ink(&self, base: Color) -> Color {
        let own = self.color.as_deref().and_then(Color::parse);
        match (own, self.mark) {
            (Some(own), _) => own,
            (None, Some(mark)) => base.legible_on(mark),
            (None, None) => base,
        }
    }

    pub fn face<'a>(&'a self, style: &'a TopicStyle) -> Face<'a> {
        Face {
            weight: self
                .weight
                .as_deref()
                .and_then(mm_style::font_weight)
                .unwrap_or(style.weight),
            italic: self.italic,
            family: self.family.as_deref().or(style.font_family.as_deref()),
            ..Face::of(style, self.font_size)
        }
    }
}

impl Placed {
    /// 富文本标题按行分组：每行的各段、行中线的高度和这一行最大的字号。
    pub fn span_rows(&self) -> Vec<(&[PlacedSpan], f32, f32)> {
        self.spans
            .as_deref()
            .unwrap_or_default()
            .chunk_by(|a, b| a.rect.y == b.rect.y)
            .map(|row| {
                let size = row.iter().map(|s| s.font_size).fold(0.0f32, f32::max);
                (row, row[0].rect.center_y(), size)
            })
            .collect()
    }
}

/// 主题的编号。位置相对主题盒子的左上角，宽上限 300（docs/format/06 §1.1）。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedNumbering {
    pub font_size: f32,
    /// 编号全文，含 tiered 拼接的父级前缀。
    pub text: String,
    pub rect: Rect,
}

/// 主题上的一个标记。位置相对主题盒子的左上角。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedMarker {
    pub id: String,
    pub x: f32,
    pub y: f32,
    /// 占一个边长为 `size` 的方格。
    pub size: f32,
}

/// 主题上的图片。位置相对主题盒子的左上角。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedImage {
    /// 文件里写的来源，例如 `xap:resources/a.png`。
    pub src: String,
    pub rect: Rect,
    /// 视频网页的预览图，画面上加一个播放标记。
    pub video: bool,
}

impl PlacedImage {
    /// 图片在文件包里的条目名。来源是网址等别的写法时返回 `None`。
    pub fn entry(&self) -> Option<&str> {
        self.src.strip_prefix("xap:")
    }

    /// 播放标记：圆心、半径和三角形，按图片在画面上的位置 `at` 算。
    pub fn play_mark(at: Rect) -> ((f32, f32), f32, [(f32, f32); 3]) {
        let (x, y) = (at.x + at.w / 2.0, at.center_y());
        let r = (at.w.min(at.h) * 0.16).max(4.0);
        let tip = |dx: f32, dy: f32| (x + r * dx, y + r * dy);
        (
            (x, y),
            r,
            [tip(-0.32, -0.5), tip(0.55, 0.0), tip(-0.32, 0.5)],
        )
    }
}

/// 主题笔记的「块」显示。笔记是一张贴在主题盒子下方的小卡片，
/// 坐标相对主题盒子左上角；它不参与盒子自身尺寸的推导。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedNote {
    /// 卡片矩形（相对主题盒子左上角，y 从盒子底边下方开始）。
    pub rect: Rect,
    /// 折行后的文本行（已经按卡片宽度截断/折行）。
    pub lines: Vec<String>,
    /// 一行的高度。
    pub line_height: f32,
    /// 文本起笔位置（相对主题盒子左上角）。
    pub text_x: f32,
    pub text_y: f32,
}

/// 主题内显示的任务信息行（`task.displayInTopic`）。坐标相对主题盒子左上角，
/// 这一行计入盒子高度。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedTask {
    /// 整行文本，例如 `12-01 → 12-05 · 40% · 负责人A`。
    pub text: String,
    /// 行文本位置（相对主题盒子左上角）。
    pub rect: Rect,
    /// 任务状态：todo / done / cancelled（按文件原样记录，未核实值见 session 层说明）。
    pub status: Option<String>,
    /// 归一化进度 0.0–1.0。
    pub progress: Option<f32>,
    pub priority: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetLayout {
    /// 画布背景纹理（org.xmind.ui.background-texture），没有时为 `None`。
    pub texture: Option<Texture>,
    /// 画布背景图片（ramo.background），没有时为 `None`。
    pub wallpaper: Option<Wallpaper>,
    label_book: std::sync::Arc<labels::Book>,
    horizontal: Vec<engine::Gap>,
    pub structure: Structure,
    /// 文件要求的结构还没实现时，这里是它的名称。
    pub unsupported_structure: Option<String>,
    /// 先序排列，中心主题在第一个。
    pub nodes: Vec<Placed>,
    /// 分支线。括号图里一个括号算两条，中间的子主题没有线。
    pub links: Vec<Link>,
    pub relationships: Vec<Relationship>,
    /// 外框，按绘制顺序：外层在前。
    pub boundaries: Vec<Boundary>,
    /// 范围不合法而画不出的外框个数。
    pub skipped_boundaries: usize,
    pub bounds: Rect,
    /// 画布背景色。
    pub background: Color,
    /// 文件没有带主题配色，用的是本软件自己的默认外观。
    pub builtin_theme: bool,
    /// 未排版的附属主题及其后代数量，包括缺少有效坐标的自由分支。
    pub skipped_aux: usize,
    /// 因为所属专区折叠（zones[].folded）而没有排版的主题及其后代数量。
    /// 语义见 `tidy`：成员子树整棵隐藏，根主题即使被 items 引用也绝不隐藏。
    pub zone_hidden: usize,
    /// 过滤时没有留下的主题数量。
    pub filtered_out: usize,
    /// 表格族（矩阵/树型表格/网格）的格线几何；其他结构为空。
    pub table_cells: Vec<TableCell>,
    /// 有主题填了花费或工时（上级显示合计），或者在「帮我选」：改一处会牵动别处。
    summed: bool,
    /// 上一次排位的中间结果，供只改了一支时沿用。不参与比较。
    reuse: Reusable,
}

/// 排位的中间结果和此后改动过的主题。`solved` 为空表示不能沿用。
#[derive(Clone, Default)]
struct Reusable {
    solved: Option<engine::Solved>,
    /// 自上一次排位以来尺寸或子主题变了的主题：重排时重算它们的整棵子树和祖先。
    dirty: Vec<TopicKey>,
}

impl PartialEq for Reusable {
    /// 只是缓存：两份布局画出来一样就算相等。
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Reusable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reusable")
            .field("cached", &self.solved.is_some())
            .field("dirty", &self.dirty.len())
            .finish()
    }
}

impl Reusable {
    fn mark(&mut self, key: TopicKey) {
        if !self.dirty.contains(&key) {
            self.dirty.push(key);
        }
    }
}

/// 排布一张画布。画布序号无效时返回 `None`。
pub fn layout_sheet(
    doc: &Document,
    sheet: usize,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
) -> Option<SheetLayout> {
    layout_branch(doc, sheet, None, measurer, metrics)
}
/// 以指定分支为临时布局根，沿用画布样式。全图导出仍使用 layout_sheet。
pub fn layout_branch(
    doc: &Document,
    sheet: usize,
    branch: Option<TopicKey>,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
) -> Option<SheetLayout> {
    layout_reusing(doc, sheet, branch, measurer, metrics, None)
}

/// 重排时沿用上次的主题和连线数组，只保留容量，内容全部重新生成。
pub fn layout_reusing(
    doc: &Document,
    sheet: usize,
    branch: Option<TopicKey>,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
    previous: Option<SheetLayout>,
) -> Option<SheetLayout> {
    layout_only(doc, sheet, branch, measurer, metrics, previous, None)
}

/// 只排 `only` 里的主题，其余不占地方，数量记在 `filtered_out`。
pub fn layout_only(
    doc: &Document,
    sheet: usize,
    branch: Option<TopicKey>,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
    previous: Option<SheetLayout>,
    only: Option<Only>,
) -> Option<SheetLayout> {
    let (nodes, links) = previous.map(|p| (p.nodes, p.links)).unwrap_or_default();
    let root = match branch {
        Some(key) if doc.is_live(key) && doc.sheet_of(key) == Some(sheet) => key,
        Some(_) => return None,
        None => doc.sheets().get(sheet)?.root,
    };
    let t = std::time::Instant::now();
    let styles = mm_style::resolve(doc, sheet)?;
    let s = t.elapsed();
    let mut tree = tidy::measure(doc, root, measurer, metrics, &styles, nodes, only);
    if tidy::uniform_width(doc, sheet) {
        tidy::equalize_siblings(&mut tree);
    }
    let m = t.elapsed();
    let arranged = engine::arrange(doc, &mut tree, links, None, measurer);

    // 画布范围包住全部主题盒与表格格子（格子带内边距，会比格内主题盒更大，
    // 不并入时导出会把表格外框裁掉）。
    let (boundaries, skipped_boundaries) = boundaries::layout(doc, sheet, &tree.nodes, measurer);
    let relationships = relationships::layout(doc, sheet, &tree.nodes, &boundaries, measurer);
    let bounds = tree
        .nodes
        .iter()
        .map(Placed::occupied)
        .chain(relationships.iter().map(|r| r.bounds))
        .chain(boundaries.iter().map(Boundary::bounds))
        .chain(arranged.table_cells.iter().map(|c| c.rect))
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default();
    if std::env::var_os("RAMO_PROFILE").is_some() {
        eprintln!(
            "样式 {:?} 量字和建树 {:?} 排位连线和边界 {:?}",
            s,
            m - s,
            t.elapsed() - m
        );
    }
    Some(SheetLayout {
        texture: Texture::of(doc, sheet),
        wallpaper: Wallpaper::of(doc, sheet),
        label_book: std::sync::Arc::new(labels::Book::of(&doc.sheets()[sheet].extra)),
        horizontal: arranged.horizontal,
        structure: arranged.structure,
        unsupported_structure: arranged.unsupported,
        links: arranged.links,
        relationships,
        boundaries,
        skipped_boundaries,
        nodes: tree.nodes,
        bounds,
        background: styles.background,
        builtin_theme: styles.builtin_theme,
        skipped_aux: tree.skipped_aux,
        zone_hidden: tree.zone_hidden,
        filtered_out: tree.filtered_out,
        table_cells: arranged.table_cells,
        summed: tree.summed,
        reuse: Reusable {
            solved: Some(arranged.solved),
            dirty: Vec::new(),
        },
    })
}

/// 画布背景纹理（docs/format/02 §13：`{style:"grid"/"dots", color, opacity, density}`；
/// 间距 grid 稀疏 24 / 普通 16 / 密集 10，dots 30 / 22 / 9）。
/// 没写颜色、不透明度时用灰色、0.35，是本软件的取值，未经原版确认。
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// 点阵；否则为方格线。
    pub dots: bool,
    pub color: Color,
    pub opacity: f32,
    /// 相邻格线或点的间距（布局坐标）。
    pub spacing: f32,
}

impl Texture {
    pub fn of(doc: &Document, sheet: usize) -> Option<Texture> {
        let content = doc
            .sheets()
            .get(sheet)?
            .extra
            .get("extensions")?
            .as_array()?
            .iter()
            .find(|e| {
                e.get("provider").and_then(|p| p.as_str())
                    == Some("org.xmind.ui.background-texture")
            })?
            .get("content")?;
        let dots = match content.get("style").and_then(|v| v.as_str()) {
            Some("dots") => true,
            Some("grid") => false,
            _ => return None,
        };
        let density = content.get("density").and_then(|v| v.as_str());
        let spacing = match (dots, density) {
            (false, Some("sparse")) => 24.0,
            (false, Some("dense")) => 10.0,
            (false, _) => 16.0,
            (true, Some("sparse")) => 30.0,
            (true, Some("dense")) => 9.0,
            (true, _) => 22.0,
        };
        Some(Texture {
            dots,
            color: content
                .get("color")
                .and_then(|v| v.as_str())
                .and_then(Color::parse)
                .unwrap_or(Color::rgb(0x9a, 0xa0, 0xa6)),
            opacity: content
                .get("opacity")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .map_or(0.35, |v| v.clamp(0.0, 1.0) as f32),
            spacing,
        })
    }
}

/// 主题盒子最窄多少。原版没有下限，空标题只剩内边距（docs/format/06 §1.2）；
/// 本软件自己的默认外观留一点宽度，空主题才点得中。
pub(crate) fn min_width(builtin_theme: bool, metrics: &Metrics) -> f32 {
    if builtin_theme {
        metrics.min_width
    } else {
        0.0
    }
}

/// 标题改了以后重排一个主题的盒子和里面的东西，外观、位置和上下级不变。
/// 自由主题的折行宽度和中心主题有关，交回完整布局。
fn remeasure(
    doc: &Document,
    key: TopicKey,
    node: &mut Placed,
    builtin_theme: bool,
    measurer: &dyn TextMeasurer,
) -> Option<Resize> {
    if node.depth > 0 && node.parent.is_none()
        || matches!(doc.topic(key)?.slot(), mm_model::Slot::Aux(kind) if kind == "detached")
    {
        return None;
    }
    let styles = SheetStyles::single(key, node.style.clone(), builtin_theme);
    let (kept, open) = (std::collections::HashSet::from([key]), Default::default());
    let only = Only {
        kept: &kept,
        open: &open,
    };
    let metrics = Metrics::default();
    let tree = tidy::measure(
        doc,
        key,
        measurer,
        &metrics,
        &styles,
        Vec::new(),
        Some(only),
    );
    let fresh = tree.nodes.into_iter().next()?;
    let (w, h) = (fresh.rect.w, fresh.rect.h);
    // 标签和笔记卡片挂在盒子外面，盒子没变也可能多占地方。
    let hangs = |n: &Placed| {
        let all = n.occupied();
        (all.x - n.rect.x, all.y - n.rect.y, all.w, all.h)
    };
    let plain = |n: &Placed| n.labels.is_empty() && n.note.is_none();
    let resized = if hangs(&fresh) == hangs(node) {
        Resize::Same
    } else if h == node.rect.h && plain(&fresh) && plain(node) {
        Resize::Width
    } else {
        Resize::Rebuild
    };
    *node = Placed {
        rect: Rect { w, h, ..node.rect },
        depth: node.depth,
        side: node.side,
        grow: node.grow,
        horizontal_order: node.horizontal_order,
        parent: node.parent,
        hidden: node.hidden,
        aux: node.aux.take(),
        ..fresh
    };
    Some(resized)
}

/// 只影响主题自己盒子里画什么的字段。样式、结构、扩展会牵动别的主题，不在内。
const OWN_FIELDS: &[&str] = &[
    "labels",
    "markers",
    "notes",
    "notesDisplay",
    "href",
    "image",
    "customWidth",
];

enum Resize {
    Same,
    Width,
    Rebuild,
}
impl SheetLayout {
    /// 当前布局中，该分支可见的主题、标签和笔记卡片的范围。不展开折叠节点。
    pub fn branch_bounds(&self, doc: &Document, root: TopicKey) -> Option<Rect> {
        let keys: std::collections::HashSet<_> = doc.walk(root).collect();
        self.nodes
            .iter()
            .filter(|n| keys.contains(&n.topic))
            .map(Placed::occupied)
            .reduce(|a, b| a.union(&b))
    }

    /// 仅适用于同一文档、画布、分支、量字环境和默认间距下的连续版本。
    /// 返回是否需要重建视口索引。复杂标题、表格或多步修改交回完整布局。
    pub fn refresh_edit(
        &mut self,
        doc: &Document,
        sheet: usize,
        previous: u64,
        measurer: &dyn TextMeasurer,
    ) -> Option<bool> {
        // 一个主题变宽，兄弟都要跟着变，交回完整布局。
        // 合计和按条件变样式同理，一处改动会影响别的主题。
        if tidy::uniform_width(doc, sheet) || self.summed || rules::has_rules(doc, sheet) {
            return None;
        }
        if let Some(key) = doc.single_branch_since(previous) {
            self.splice_branch(doc, sheet, key, measurer)?;
        } else {
            let resized = match doc.single_field_since(previous) {
                Some((key, field)) if OWN_FIELDS.contains(&field) => {
                    self.resize_topic(doc, key, measurer)?
                }
                Some(_) => return None,
                None => self.resize_title(doc, previous, measurer)?,
            };
            match resized {
                Resize::Same => return Some(false),
                Resize::Width if !self.horizontal.is_empty() => {
                    engine::reflow_width(&mut self.nodes, &mut self.links, &self.horizontal)?;
                    self.finish_geometry(doc, sheet, measurer);
                    return Some(true);
                }
                _ => {}
            }
        }
        self.rearrange(doc, sheet, measurer);
        Some(true)
    }

    /// 完整重排一个主题自己，其余照旧。
    fn resize_topic(
        &mut self,
        doc: &Document,
        key: TopicKey,
        measurer: &dyn TextMeasurer,
    ) -> Option<Resize> {
        if !self.table_cells.is_empty() {
            return None;
        }
        let node = self.nodes.iter_mut().find(|n| n.topic == key)?;
        if node.numbering.is_some() {
            return None;
        }
        let resized = remeasure(doc, key, node, self.builtin_theme, measurer)?;
        if !matches!(resized, Resize::Same) {
            self.reuse.mark(key);
        }
        Some(resized)
    }

    fn resize_title(
        &mut self,
        doc: &Document,
        previous: u64,
        measurer: &dyn TextMeasurer,
    ) -> Option<Resize> {
        let key = doc.single_title_since(previous)?;
        let topic = doc.topic(key)?;
        if !self.table_cells.is_empty() {
            return None;
        }
        let node = self.nodes.iter_mut().find(|n| n.topic == key)?;
        if node.numbering.is_some() {
            return None;
        }
        let size = measurer.measure_face(topic.title_str(), &Face::of(&node.style, node.font_size));
        // 折行、大小写变换过的标题，和带笔记、标签、图片等内容的主题：这一个主题完整重排。
        if !topic.extra.is_empty() || node.wrapped_title.is_some() || size.w > wrap::TITLE_MAX_W {
            return self.resize_topic(doc, key, measurer);
        }
        if node.text.w == size.w && node.text.h == size.h {
            return Some(Resize::Same);
        }
        let metrics = Metrics::default();
        let (x, y) = padding(&node.style, self.builtin_theme, &metrics);
        let (w, h) = draw::grow(
            node.style.shape,
            (size.w + 2. * x).max(min_width(self.builtin_theme, &metrics)),
            size.h + 2. * y,
        );
        node.pad_x = (w - size.w) / 2.;
        node.pad_y = (h - size.h) / 2.;
        node.text = Rect {
            x: node.pad_x,
            y: node.pad_y,
            w: size.w,
            h: size.h,
        };
        if (w, h) == (node.rect.w, node.rect.h) {
            return Some(Resize::Same);
        }
        let same_height = h == node.rect.h;
        node.rect.w = w;
        node.rect.h = h;
        self.reuse.mark(key);
        Some(if same_height {
            Resize::Width
        } else {
            Resize::Rebuild
        })
    }

    /// 普通树的先序区间可以整段替换。主分支顺序可能影响其它分支的配色，
    /// 折叠、编号、自由主题和附属对象也有跨分支依赖，这些情况回退完整布局。
    fn splice_branch(
        &mut self,
        doc: &Document,
        sheet: usize,
        key: TopicKey,
        measurer: &dyn TextMeasurer,
    ) -> Option<()> {
        let root = doc.sheets().get(sheet)?.root;
        if self.nodes.first()?.topic != root
            || self.nodes.first()?.hidden != 0
            || self.skipped_aux != 0
            || self.zone_hidden != 0
            || self.filtered_out != 0
            || !self.table_cells.is_empty()
            || doc.sheets()[sheet].extra.contains_key("zones")
        {
            return None;
        }
        // 新位置的父主题和下一个兄弟。十万主题时每扫一遍都要毫秒级，
        // 所以检查和三个查找合在一遍里做。
        let new_parent = if doc.is_live(key) {
            Some(doc.topic(key)?.parent()?)
        } else {
            None
        };
        let next_sibling = match new_parent {
            Some(parent) => {
                let siblings = doc.topic(parent)?.children();
                let ordinal = siblings.iter().position(|&k| k == key)?;
                siblings.get(ordinal + 1).copied()
            }
            None => None,
        };
        let (mut old, mut parent_at, mut next_at) = (None, None, None);
        for (i, n) in self.nodes.iter().enumerate() {
            if i > 0
                && (n.parent.is_none() || n.hidden != 0 || n.aux.is_some() || n.numbering.is_some())
            {
                return None;
            }
            if old.is_none() && n.topic == key {
                old = Some(i);
            }
            if parent_at.is_none() && Some(n.topic) == new_parent {
                parent_at = Some(i);
            }
            if next_at.is_none() && Some(n.topic) == next_sibling {
                next_at = Some(i);
            }
        }
        // 原来的父主题和新的父主题：重排时重算它们的子树和祖先。
        let old_parent = old
            .and_then(|i| self.nodes[i].parent)
            .map(|p| self.nodes[p].topic);
        let range = if let Some(start) = old {
            let depth = self.nodes[start].depth;
            if depth < 2 {
                return None;
            }
            let count = self.nodes[start + 1..]
                .iter()
                .take_while(|n| n.depth > depth)
                .count();
            start..start + 1 + count
        } else {
            0..0
        };
        let (mut at, branch) = if let Some(parent) = new_parent {
            if parent == root || doc.topic(parent)?.folded || numbering::spec_of(doc, key).is_some()
            {
                return None;
            }
            let p = parent_at?;
            let depth = self.nodes[p].depth + 1;
            let at = if next_sibling.is_some() {
                next_at?
            } else {
                p + 1
                    + self.nodes[p + 1..]
                        .iter()
                        .take_while(|n| n.depth >= depth)
                        .count()
            };
            if numbers::any(doc, key) || decide::any(doc, key) || formula::any(doc, key) {
                return None;
            }
            let styles = mm_style::resolve_branch(doc, sheet, Some(key))?;
            let mut tree = tidy::measure(
                doc,
                key,
                measurer,
                &Metrics::default(),
                &styles,
                Vec::new(),
                None,
            );
            if tree.skipped_aux != 0
                || tree.zone_hidden != 0
                || tree.nodes.iter().enumerate().any(|(i, n)| {
                    (i > 0 && n.parent.is_none())
                        || n.aux.is_some()
                        || n.numbering.is_some()
                        || n.hidden != 0
                })
            {
                return None;
            }
            for n in &mut tree.nodes {
                n.depth += depth;
            }
            (at, tree.nodes)
        } else {
            (0, Vec::new())
        };
        if at >= range.end {
            at -= range.len()
        } else if at > range.start {
            return None;
        }
        let inserted = branch.len();
        if let Some(solved) = self.reuse.solved.as_mut() {
            solved.splice(range.clone(), at, inserted);
        }
        if !self.horizontal.is_empty() {
            self.horizontal.drain(range.clone());
            self.horizontal.splice(
                at..at,
                std::iter::repeat_n(engine::Gap::default(), inserted),
            );
        }
        for parent in [old_parent, new_parent].into_iter().flatten() {
            self.reuse.mark(parent);
        }
        self.nodes.drain(range);
        self.nodes.splice(at..at, branch);
        let mut parents = Vec::new();
        for (i, n) in self.nodes.iter_mut().enumerate() {
            parents.truncate(n.depth);
            n.parent = parents.last().copied();
            parents.push(i);
        }
        Some(())
    }

    fn rearrange(&mut self, doc: &Document, sheet: usize, measurer: &dyn TextMeasurer) {
        // 尺寸变化会改变祖先的分支分配和关系线选路。复用已量好的盒子，
        // 仍由完整求解器重新确定位置和连线，避免累计浮点平移误差。
        // 先数好每个主题有几个子主题，一次分配到位。
        let mut counts = vec![0usize; self.nodes.len()];
        for n in &self.nodes {
            if let Some(p) = n.parent {
                counts[p] += 1;
            }
        }
        let mut children: Vec<Vec<usize>> = counts.into_iter().map(Vec::with_capacity).collect();
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                children[p].push(i);
            }
        }
        let reuse = self.take_reuse();
        let mut tree = tidy::Tree {
            nodes: std::mem::take(&mut self.nodes),
            children,
            skipped_aux: self.skipped_aux,
            zone_hidden: self.zone_hidden,
            filtered_out: self.filtered_out,
            summed: self.summed,
        };
        let arranged = engine::arrange(
            doc,
            &mut tree,
            std::mem::take(&mut self.links),
            reuse,
            measurer,
        );
        self.nodes = tree.nodes;
        self.horizontal = arranged.horizontal;
        self.reuse.solved = Some(arranged.solved);
        self.links = arranged.links;
        self.table_cells = arranged.table_cells;
        self.finish_geometry(doc, sheet, measurer);
    }
    /// 取出可沿用的中间结果。改动过的主题必须都还在画面上，否则整张重算。
    fn take_reuse(&mut self) -> Option<engine::Reuse> {
        let solved = self.reuse.solved.take()?;
        let keys = std::mem::take(&mut self.reuse.dirty);
        if solved.len() != self.nodes.len() {
            return None;
        }
        let mut dirty = Vec::with_capacity(keys.len());
        for key in keys {
            dirty.push(self.nodes.iter().position(|n| n.topic == key)?);
        }
        Some(engine::Reuse {
            solved,
            horizontal: std::mem::take(&mut self.horizontal),
            dirty,
        })
    }

    fn finish_geometry(&mut self, doc: &Document, sheet: usize, measurer: &dyn TextMeasurer) {
        (self.boundaries, self.skipped_boundaries) =
            boundaries::layout(doc, sheet, &self.nodes, measurer);
        self.relationships =
            relationships::layout(doc, sheet, &self.nodes, &self.boundaries, measurer);
        self.bounds = self
            .nodes
            .iter()
            .map(Placed::occupied)
            .chain(self.relationships.iter().map(|r| r.bounds))
            .chain(self.boundaries.iter().map(Boundary::bounds))
            .chain(self.table_cells.iter().map(|c| c.rect))
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
    }
}

impl Placed {
    /// 主题连同挂在盒子下方的标签、笔记卡片一起占的范围。
    pub fn occupied(&self) -> Rect {
        self.labels
            .iter()
            .map(|(_, r)| *r)
            .chain(self.note.as_ref().map(|n| n.rect))
            .fold(self.rect, |all, r| all.union(&self.absolute(r)))
    }

    /// 把相对主题盒子的矩形换成画布坐标。
    pub fn absolute(&self, inner: Rect) -> Rect {
        Rect {
            x: self.rect.x + inner.x,
            y: self.rect.y + inner.y,
            ..inner
        }
    }

    /// 折叠标记的圆心，`gap` 是它离主题边框多远。
    pub fn badge_center(&self, gap: f32) -> (f32, f32) {
        let center_x = self.rect.x + self.rect.w / 2.0;
        match self.grow {
            Side::Left => (self.rect.x - gap, self.anchor_y()),
            Side::Down => (center_x, self.rect.bottom() + gap),
            Side::Up => (center_x, self.rect.y - gap),
            _ => (self.rect.right() + gap, self.anchor_y()),
        }
    }

    /// 分支线接在主题的哪个高度：下划线式的主题接在下划线上，其余接在中线。
    pub fn anchor_y(&self) -> f32 {
        match self.style.shape {
            Shape::Underline | Shape::Glyph(Glyph::DoubleUnderline) => self.rect.bottom(),
            _ => self.rect.center_y(),
        }
    }

    /// 接线高度比盒子中线低多少。只看盒子大小，与主题摆在哪里无关，
    /// 局部重排才能和整张重排算出一样的数。
    pub(crate) fn anchor_rise(&self) -> f32 {
        match self.style.shape {
            Shape::Underline | Shape::Glyph(Glyph::DoubleUnderline) => self.rect.h / 2.0,
            _ => 0.0,
        }
    }
}

/// 文字到边框的距离。文件带主题配色时用原版各类主题的内边距，
/// 否则用本软件默认外观的间距。数值来自 docs/format/05，未经原版样本核对。
pub(crate) fn padding(style: &TopicStyle, builtin_theme: bool, metrics: &Metrics) -> (f32, f32) {
    if let Some(p) = style.padding {
        let p = f32::from(p);
        return (p, p);
    }
    // 紧凑模式查紧凑表（docs/format/05 §1.1），本软件自带外观也一样。
    if style.compact {
        return match style.kind {
            Kind::Central => (22.0, 12.0),
            Kind::Main => (12.0, 6.0),
            Kind::Sub | Kind::Callout => (4.0, 4.0),
            Kind::Floating => (9.0, 9.0),
            Kind::Summary => (8.0, 4.0),
        };
    }
    if builtin_theme {
        return (metrics.pad_x, metrics.pad_y);
    }
    match style.kind {
        Kind::Central => (29.0, 15.0),
        Kind::Main => (18.0, 10.0),
        Kind::Sub | Kind::Callout => (6.0, 6.0),
        Kind::Floating => (11.0, 11.0),
        Kind::Summary => (12.0, 6.0),
    }
}
