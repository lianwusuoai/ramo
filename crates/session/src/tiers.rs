//! 第一版发布档位，依据 `docs/release-v1-scope.md`。
//!
//! 档位只决定命令怎样给用户和 Agent 看，不改变命令本身的行为：
//! - 正式：照常列出、照常执行。
//! - 实验：照常执行，但列出和返回时附上原因，提醒还没验证到位。
//! - 只写字段：会把原版认识的字段写进文件，本软件自己还不显示效果。
//! - 隐藏：第一版不提供。Agent 看不到，调用时拒绝（见 `mm-agent` 和 `mm` 命令行）。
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

const NO_SERVICE: &str = "第一版不提供：没有可用的服务端，只有本机持久化和自托管端点的实现";

/// 第一版不提供的命令。先于实验表匹配。
const HIDDEN: &[(&str, &str)] = &[
    ("edit.dictation", "当前未接入系统听写服务"),
    ("edit.writingTools", "本地规则不能提供完整的写作与校对服务"),
    ("edit.spellCheck", "当前未配备完整的拼写检查服务"),
    ("cloud.", NO_SERVICE),
    ("file.saveLocation", NO_SERVICE),
    ("share.", NO_SERVICE),
    ("account.", "第一版不提供：免费离线软件不需要账号"),
    (
        "app.enterLicense",
        "第一版不提供：与免费开源定位冲突，不需要授权码",
    ),
    (
        "app.licenseInfo",
        "第一版不提供：与免费开源定位冲突，不需要授权码",
    ),
    ("app.subscriptionInfo", "第一版不提供：没有订阅"),
    ("app.upgrade", "第一版不提供：没有付费版本"),
    ("app.rateUs", "第一版不提供：没有应用商店页面"),
    (
        "ai.credits",
        "第一版不提供：没有付费额度，AI 用用户自己配置的模型",
    ),
    ("app.checkForUpdates", "第一版不提供：还没有更新服务器"),
    ("pref.autoUpdate", "第一版不提供：还没有更新服务器"),
    ("pref.usageStats", "第一版不提供：不收集使用数据"),
    ("pref.shareItems", NO_SERVICE),
    (
        "help.",
        "第一版不提供：反馈、新闻、社区依赖外部服务，用户指南还没写",
    ),
    ("window.mergeAll", "第一版不提供：结果是模拟的"),
];

/// 可以用、但没验证到位的命令。
const EXPERIMENTAL: &[(&str, &str)] = &[
    (
        "file.setPassword",
        "实验：按原版加密规则实现，没有和原版互相打开验证过",
    ),
    (
        "file.openEncrypted",
        "实验：按原版加密规则实现，没有和原版互相打开验证过",
    ),
    ("file.fileCache", "实验：没有在真实崩溃和损坏文件上验证过"),
    ("file.repairOpen", "实验：没有在真实崩溃和损坏文件上验证过"),
    (
        "file.versionHistory",
        "实验：没有在真实崩溃和损坏文件上验证过",
    ),
    ("ai.agent.review", ""),
    (
        "ai.",
        "实验：需要用户自己配置模型或网关，未配置时报不可用；没有连真实服务验收",
    ),
    (
        "print.",
        "实验：能生成 PDF；系统打印机只在 macOS 和 Linux 经 lp 提交，Windows 报不支持",
    ),
    ("gantt.", "实验：引擎和导出可用，桌面还没有独立的甘特窗口"),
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
    ("link.", "实验：抓取网页需要联网，嵌入网页没有画面"),
    ("audio.", "实验：只管理文件里的音频，没有接系统音频播放"),
    (
        "pitch.video",
        "实验：只验证过文件结构，没有生成可播放的视频画面",
    ),
    ("tools.mergeFiles", "实验：有实现，规则覆盖面有限"),
    ("tools.dataMasking", "实验：有实现，规则覆盖面有限"),
    ("tools.mapShot", "实验：有实现，规则覆盖面有限"),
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
    "map.autoColorFloating",
    "map.branchLineWidth",
    "map.compact",
    "map.flexibleFloating",
    "map.freeBranch",
    "map.globalFont",
    "map.handDrawn",
    "map.relLineFollowTopic",
    "map.showBoundaryTitle",
    "map.showRelTitle",
    "map.taperedLine",
    "map.texture",
    "map.topicOverlap",
    "map.uniformLength",
    "map.watermark",
    "pitch.aspectRatio",
    "pitch.branding",
    "pitch.delivery",
    "pitch.imagePosition",
    "pitch.layout",
    "pitch.listSlide",
    "pitch.theme",
    "pref.autoOpenAgent",
    "pref.cjkFont",
    "pref.language",
    "pref.lastTheme",
    "pref.quickEntryAtLogin",
    "pref.spellCheck",
    "pref.themeChangeAction",
    "pref.toolbarEffect",
    "pref.watermark",
    "pref.weekStart",
    "style.boundary.border",
    "style.boundary.fill",
    "style.boundary.shape",
    "style.boundary.text",
    "style.branchColored",
    "style.branchEndArrow",
    "style.callout.shape",
    "style.grid.cellAlign",
    "style.grid.cellBorder",
    "style.grid.cellFill",
    "style.grid.columns",
    "style.matrix.borders",
    "style.rel.arrows",
    "style.rel.line",
    "style.rel.shape",
    "style.rel.text",
    "style.summary.line",
    "style.summary.shape",
    "style.zone.border",
    "style.zone.fill",
    "text.align",
    "text.cjkFont",
    "text.colorFollowBranch",
    "text.fontFamily",
    "text.transform",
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
    if let Some((_, note)) = HIDDEN.iter().find(|(key, _)| matches(key, id)) {
        return (Tier::Hidden, note);
    }
    if let Some((_, note)) = EXPERIMENTAL.iter().find(|(key, _)| matches(key, id)) {
        // 空说明表示从前缀里排除、归入正式，例如审阅撤回 Agent 改动的安全阀。
        return match note.is_empty() {
            true => (Tier::Stable, ""),
            false => (Tier::Experimental, note),
        };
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
        .chain(EXPERIMENTAL.iter().map(|(key, _)| *key))
        .chain(FIELD_ONLY.iter().copied())
        .filter(|key| !registry.iter().any(|c| matches(key, c.id)))
        .collect()
}
