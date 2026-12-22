//! 第一版发布档位，依据 `docs/release-v1-scope.md`。
//!
//! 档位只决定命令怎样给用户和 Agent 看，不改变命令本身的行为：
//! - 正式：照常列出、照常执行。
//! - 实验：照常执行，但列出和返回时附上原因，提醒还没验证到位。
//! - 只写字段：会把原版认识的字段写进文件，本软件自己还不显示效果。
//! - 隐藏：不提供。Agent 看不到，调用时拒绝（见 `mm-agent` 和 `mm` 命令行）。
//!
//! 会话层（`Session::run`）不拦任何档位，所以已有的行为测试照常覆盖全部命令；
//! 拦截只发生在面向用户和 Agent 的入口。以后转正，只改这里的表。

/// 一条命令在第一版里的档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Stable,
    Experimental,
    FieldOnly,
    Hidden,
}

impl Tier {
    /// 写进 JSON 的名字。
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Stable => "stable",
            Tier::Experimental => "experimental",
            Tier::FieldOnly => "fieldOnly",
            Tier::Hidden => "hidden",
        }
    }
}

/// 以 `.` 结尾的键匹配整个前缀，否则要求完全相同。
fn matches(key: &str, id: &str) -> bool {
    match key.ends_with('.') {
        true => id.starts_with(key),
        false => id == key,
    }
}

/// 不对外提供的命令。先于实验表匹配。
///
/// 内置 AI 已冻结：没有连真实服务验收过，而 MCP 已经能接任意 AI。代码和测试保留，不再扩展。
/// 云、分享、账号、授权、更新检查等没有服务端的命令已经删除，清单里标「不做」。
const HIDDEN: &[(&str, &str)] = &[(
    "ai.",
    "不提供：内置 AI 已冻结。用 `mm mcp` 接自己的 AI 助手，可以执行全部编辑命令",
)];

/// 从隐藏表的前缀里排除、照常提供的命令：审阅和撤回 Agent 的改动。
const KEPT: &[&str] = &["ai.agent.review"];

/// 以前只写字段、现在画布和导出都画出效果的样式命令。画法按 docs/format 的说明实现，
/// 还没有和原版画面逐项对照。
const DRAWN_NOTE: &str = "实验：画布和导出已画出效果，画法还没有和原版画面逐项对照";
/// 字体类命令：导出（SVG，以及装了该字体时的 PNG/PDF）用指定字体，桌面画布仍用默认字体。
const FONT_NOTE: &str = "实验：导出使用指定字体（系统装有该字体时），桌面画布暂用默认字体显示";

const PRINT_NOTE: &str =
    "实验：能生成 PDF；系统打印机只在 macOS 和 Linux 经 lp 提交，Windows 上请先存成 PDF";
const GANTT_NOTE: &str = "实验：引擎和导出可用，甘特图窗口里还没有这一项的入口";

/// 可以用、但没验证到位的命令。
const EXPERIMENTAL: &[(&str, &str)] = &[
    ("map.autoColorFloating", DRAWN_NOTE),
    ("map.branchLineWidth", DRAWN_NOTE),
    ("map.compact", DRAWN_NOTE),
    ("map.freeBranch", DRAWN_NOTE),
    ("map.relLineFollowTopic", DRAWN_NOTE),
    ("map.showBoundaryTitle", DRAWN_NOTE),
    ("map.showRelTitle", DRAWN_NOTE),
    ("map.taperedLine", DRAWN_NOTE),
    ("map.texture", DRAWN_NOTE),
    ("map.topicOverlap", DRAWN_NOTE),
    ("map.watermark", DRAWN_NOTE),
    ("style.boundary.border", DRAWN_NOTE),
    ("style.boundary.fill", DRAWN_NOTE),
    ("style.boundary.shape", DRAWN_NOTE),
    ("style.boundary.text", DRAWN_NOTE),
    ("style.branchColored", DRAWN_NOTE),
    ("style.branchEndArrow", DRAWN_NOTE),
    ("style.callout.shape", DRAWN_NOTE),
    ("style.grid.cellAlign", DRAWN_NOTE),
    ("style.grid.cellBorder", DRAWN_NOTE),
    ("style.grid.cellFill", DRAWN_NOTE),
    ("style.grid.columns", DRAWN_NOTE),
    ("style.rel.arrows", DRAWN_NOTE),
    ("style.rel.line", DRAWN_NOTE),
    ("style.rel.shape", DRAWN_NOTE),
    ("style.rel.text", DRAWN_NOTE),
    ("style.summary.line", DRAWN_NOTE),
    ("style.summary.shape", DRAWN_NOTE),
    ("style.zone.border", DRAWN_NOTE),
    ("style.zone.fill", DRAWN_NOTE),
    ("text.align", DRAWN_NOTE),
    ("text.colorFollowBranch", DRAWN_NOTE),
    ("text.transform", DRAWN_NOTE),
    ("map.globalFont", FONT_NOTE),
    ("text.cjkFont", FONT_NOTE),
    ("text.fontFamily", FONT_NOTE),
    ("file.fileCache", "实验：没有在真实崩溃和损坏文件上验证过"),
    ("file.repairOpen", "实验：没有在真实崩溃和损坏文件上验证过"),
    (
        "file.versionHistory",
        "实验：没有在真实崩溃和损坏文件上验证过",
    ),
    ("print.branch", PRINT_NOTE),
    ("print.gantt", PRINT_NOTE),
    ("print.scale", PRINT_NOTE),
    ("print.split", PRINT_NOTE),
    ("print.watermark", PRINT_NOTE),
    ("print.zone", PRINT_NOTE),
    ("gantt.columns", GANTT_NOTE),
    ("gantt.navigate", GANTT_NOTE),
    ("gantt.quickEditDuration", GANTT_NOTE),
    ("gantt.quickEditStart", GANTT_NOTE),
    ("gantt.editByPanel", GANTT_NOTE),
    ("gantt.linkTasks", GANTT_NOTE),
    ("gantt.summaryTask", GANTT_NOTE),
    ("gantt.exportPdf", GANTT_NOTE),
    ("gantt.exportImage", GANTT_NOTE),
    ("export.word", "实验：没有在 Office 里打开验收"),
    ("export.excel", "实验：没有在 Office 里打开验收"),
    ("export.powerpoint", "实验：没有在 Office 里打开验收"),
    ("export.taskExcel", "实验：没有在 Office 里打开验收"),
    ("export.taskCalendar", "实验：没有在日历软件里导入验收"),
    ("export.customTheme", "实验：没有在原版里导入验收"),
    ("import.word", "实验：只覆盖常见 Word 结构"),
    ("import.otherMindMap", "实验：只覆盖常见的其他导图格式"),
    ("import.template", "实验：没有用原版模板文件验收"),
    ("import.customTheme", "实验：没有用原版主题文件验收"),
    (
        "link.webDisplayMode",
        "实验：抓取网页需要联网；画面上显示预览图，网页和视频用浏览器打开，不在画布里播放",
    ),
    (
        "link.resetEmbedSize",
        "实验：抓取网页需要联网；画面上显示预览图，网页和视频用浏览器打开，不在画布里播放",
    ),
    ("audio.", "实验：点录音图标用系统播放器播放，窗口里不能录音"),
    (
        "pitch.video",
        "实验：只验证过文件结构，没有生成可播放的视频画面",
    ),
    ("tools.mergeFiles", "实验：有实现，规则覆盖面有限"),
    ("tools.dataMasking", "实验：有实现，规则覆盖面有限"),
    ("tools.quickEntry", "实验：有实现，规则覆盖面有限"),
];

const FIELD_ONLY_NOTE: &str = "只写文件字段：原版 Xmind 打开能看到效果，本软件的画布和导出暂不显示";

/// 只把原版认识的字段写进文件、本软件自己还不显示效果的命令。
const FIELD_ONLY: &[&str] = &[
    "app.hide",
    "app.hideOthers",
    "app.openQuickEntry",
    "app.quitKeepWindows",
    "app.showAll",
    "map.flexibleFloating",
    "map.handDrawn",
    "map.uniformLength",
    "pitch.aspectRatio",
    "pitch.branding",
    "pitch.delivery",
    "pitch.imagePosition",
    "pitch.layout",
    "pitch.listSlide",
    "pitch.theme",
    "pref.autoOpenAgent",
    "pref.cjkFont",
    "pref.lastTheme",
    "pref.quickEntryAtLogin",
    "pref.spellCheck",
    "pref.themeChangeAction",
    "pref.toolbarEffect",
    "pref.watermark",
    "pref.weekStart",
    "style.matrix.borders",
    "theme.defaultForNew",
    "theme.themeEditor.preview",
    "view.formatPanel.pitch",
    "view.formatPanel.skeleton",
    "view.illustrationPanel",
    "view.stickerPanel",
    "window.tile",
];

/// 命令的档位和给用户看的说明；正式命令的说明为空。
pub fn classify(id: &str) -> (Tier, &'static str) {
    if KEPT.contains(&id) {
        return (Tier::Stable, "");
    }
    if let Some((_, note)) = HIDDEN.iter().find(|(key, _)| matches(key, id)) {
        return (Tier::Hidden, note);
    }
    if let Some((_, note)) = EXPERIMENTAL.iter().find(|(key, _)| matches(key, id)) {
        return (Tier::Experimental, note);
    }
    if FIELD_ONLY.contains(&id) {
        return (Tier::FieldOnly, FIELD_ONLY_NOTE);
    }
    (Tier::Stable, "")
}

/// 档位表里出现、但注册表里没有的精确 ID 或前缀。供测试守住表和注册表一致。
pub fn unknown_entries() -> Vec<&'static str> {
    let registry = crate::commands::registry();
    HIDDEN
        .iter()
        .map(|(key, _)| *key)
        .chain(KEPT.iter().copied())
        .chain(EXPERIMENTAL.iter().map(|(key, _)| *key))
        .chain(FIELD_ONLY.iter().copied())
        .filter(|key| !registry.iter().any(|c| matches(key, c.id)))
        .collect()
}
