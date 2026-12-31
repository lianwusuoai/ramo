//! 功能清单：对标软件的每一个功能，以及它在我们这里由哪条命令实现。
//!
//! 清单的来源是 `docs/inventory/功能清单.tsv`，那是对照原版逐项盘点出来的，
//! 一行是一个用户能单独触发的操作或能单独调整的属性。本模块只负责读它，
//! 并补上两样它没有的东西：
//! - [`VIA`]：清单项和引擎命令的对应关系（名字不同，或一条命令实现多个清单项）；
//! - [`ENGINE_ONLY`]：清单之外的本机扩展和脚本命令。
//!
//! 加功能时不改这里的清单内容；清单项的名称、套餐档位有误时改 tsv。

use std::sync::OnceLock;

const INVENTORY: &str = include_str!("../../../docs/inventory/功能清单.tsv");

/// 清单项靠什么实现，决定它能不能在没有窗口的情况下做和测。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// 引擎命令，可以无界面执行和测试。
    Command,
    /// 一类结构的自动布局。
    Layout,
    /// 只存在于窗口里的交互和显示。
    Window,
    /// 依赖操作系统的能力（打印等）。
    System,
    /// 依赖联网服务（账号、云端、协作、AI）。
    Service,
}

/// 原版把这个功能放在哪一档套餐。我们全部免费，这一列只用来回答
/// 「付费功能做了多少」。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Free,
    /// 免费能用但有限制（数量、水印、点数等），限制写在 [`Item::tier_note`]。
    FreeLimited,
    Pro,
    ProPlus,
    /// 购买入口、系统菜单项，或档位跟随其他项。
    NotApplicable,
}

impl Tier {
    pub const ALL: [Tier; 5] = [
        Tier::Free,
        Tier::FreeLimited,
        Tier::Pro,
        Tier::ProPlus,
        Tier::NotApplicable,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Free => "Free",
            Tier::FreeLimited => "Free（有限制）",
            Tier::Pro => "Pro",
            Tier::ProPlus => "Pro+",
            Tier::NotApplicable => "不适用",
        }
    }

    fn parse(text: &str) -> Tier {
        if text.starts_with("Pro+") {
            Tier::ProPlus
        } else if text.starts_with("Pro") {
            Tier::Pro
        } else if text == "Free" {
            Tier::Free
        } else if text.starts_with("Free") {
            Tier::FreeLimited
        } else {
            Tier::NotApplicable
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub group: &'static str,
    pub id: &'static str,
    pub title: &'static str,
    pub english: &'static str,
    pub tier: Tier,
    /// 盘点时写下的档位原文，含限制说明。
    pub tier_note: &'static str,
    /// 原版在 macOS 上的默认快捷键。
    pub shortcut: &'static str,
    pub reach: Reach,
}

/// 清单项由哪条引擎命令实现。不在表里的，命令和清单项同名。
///
/// 只有命令**完整**实现了清单项的行为才能登记。例如原版的「查找与替换」
/// 不能登记到只会查找的 `doc.search` 上。
pub const VIA: &[(&str, &str)] = &[
    ("file.newBlank", "file.new"),
    ("sheet.new", "sheet.add"),
    ("sheet.delete", "sheet.remove"),
    ("topic.addSiblingAfter", "topic.addSibling"),
    ("topic.addSiblingBefore", "topic.addSibling"),
    ("edit.delete", "topic.delete"),
    ("edit.editTitle", "topic.setTitle"),
    ("topic.dragMove", "topic.move"),
    ("view.toggleFold", "topic.setFolded"),
    ("export.svg", "file.export.svg"),
    ("outline.fold", "topic.setFolded"),
    ("outline.editText", "topic.setTitle"),
    ("insert.numbering", "numbering.setPattern"),
    ("numbering.arabic", "numbering.setPattern"),
    ("numbering.alphaUpper", "numbering.setPattern"),
    ("numbering.alphaLower", "numbering.setPattern"),
    ("numbering.roman", "numbering.setPattern"),
];

/// 决定不做的清单项和原因。以 `.` 结尾的匹配整个前缀。
///
/// 这些功能要有服务端，或者和「免费、离线、开源」冲突。以前有只在本机模拟的实现，
/// 0.17 删除。
const DROPPED: &[(&str, &str)] = &[
    ("cloud.", "没有云服务"),
    ("file.saveLocation", "没有云服务"),
    ("share.", "没有分享和协作服务"),
    ("pref.shareItems", "没有分享和协作服务"),
    ("account.", "离线软件不需要账号"),
    ("app.enterLicense", "免费开源，不需要授权"),
    ("app.licenseInfo", "免费开源，不需要授权"),
    ("app.subscriptionInfo", "没有订阅"),
    ("app.upgrade", "没有付费版本"),
    ("app.rateUs", "没有应用商店页面"),
    ("ai.credits", "没有付费额度"),
    (
        "pref.autoUpdate",
        "没有签名证书，不自动安装；改为自动检查并提示（pref.updateReminder）",
    ),
    ("pref.usageStats", "不收集使用数据"),
    ("help.", "依赖外部服务"),
    ("window.mergeAll", "结果是模拟的"),
    ("edit.dictation", "没有接系统听写"),
    ("edit.writingTools", "没有接系统写作工具"),
];

/// 决定不做的清单项的原因；要做的返回 `None`。
pub fn dropped(item: &str) -> Option<&'static str> {
    DROPPED
        .iter()
        .find(|(key, _)| match key.ends_with('.') {
            true => item.starts_with(key),
            false => item == *key,
        })
        .map(|(_, reason)| *reason)
}

const SCRIPTING: &str = "脚本与 Agent";

/// 额外实现的本机和脚本功能，不作为原版功能对等的依据。
const ENGINE_ONLY: &[(&str, &str, &str)] = &[
    (
        "app.setDefaultApp",
        "设为 .xmind 默认打开程序",
        "Set as default app for .xmind",
    ),
    (
        "app.installUpdate",
        "下载并在线升级到最新版本",
        "Download and install update",
    ),
    (
        "file.localHistory",
        "本机自动保存历史、差异和副本恢复",
        "Local save history",
    ),
    ("file.saveAll", "保存全部标签页", "Save all tabs"),
    (
        "file.reopenClosed",
        "重新打开关闭的标签页",
        "Reopen closed tab",
    ),
    ("file.reveal", "打开所在文件夹", "Show in folder"),
    (
        "file.convertLegacy",
        "旧版 XML 文件转成可编辑副本",
        "Convert legacy file to editable copy",
    ),
    (
        "file.diskState",
        "查看原文件有没有在别处被改过",
        "Check file on disk",
    ),
    ("pref.shortcutSets", "快捷键方案", "Shortcut presets"),
    (
        "pref.exportChoices",
        "记住导出选项",
        "Remember export choices",
    ),
    ("pref.reset", "设置恢复默认", "Reset settings"),
    ("file.reload", "重新载入原文件", "Reload from disk"),
    ("pref.autoSave", "自动存回原文件", "Auto save to file"),
    (
        "home.searchContent",
        "在所有导图里搜内容",
        "Search all maps",
    ),
    ("export.webPage", "导出可展开折叠的网页", "Export web page"),
    (
        "export.growth",
        "生长回放：导出视频或动图",
        "Export growth video",
    ),
    ("review.start", "复习模式：遮住答案", "Start review"),
    ("review.reveal", "复习模式：揭开答案", "Reveal answer"),
    ("review.grade", "复习模式：记住或没记住", "Grade answer"),
    ("review.stop", "复习模式：结束", "End review"),
    ("edit.learnWord", "记住一个词", "Learn spelling"),
    ("edit.fixSpelling", "改正拼错的词", "Fix spelling"),
    ("home.quickNote", "记进快速记录本", "Quick note"),
    (
        "pref.quickHotkey",
        "快速记录的全局快捷键",
        "Quick note hotkey",
    ),
    ("kanban.open", "看板", "Kanban board"),
    ("kanban.move", "看板：移动卡片", "Move card"),
    ("kanban.add", "看板：加任务", "Add card"),
    ("sync.clone", "同一主题放多处并保持同步", "Synced topic"),
    ("sync.unlink", "取消同步", "Stop syncing"),
    ("sync.places", "同步主题放在哪几处", "Synced places"),
    (
        "label.configure",
        "标签分类和颜色",
        "Label groups and colors",
    ),
    ("marker.rollup", "汇总下级标记", "Roll up markers"),
    ("label.report", "标签分类统计", "Label usage"),
    ("numbers.set", "填花费和工时", "Set cost and hours"),
    ("numbers.display", "花费工时的显示", "Cost display"),
    ("numbers.report", "花费工时汇总", "Cost report"),
    (
        "insert.linkFromTitle",
        "用标题中的网址创建链接",
        "Link URL in Title",
    ),
    ("insert.mapLink", "链接到别的导图", "Link to another map"),
    ("topic.address", "复制主题地址", "Copy topic address"),
    ("insert.topicAddress", "粘贴主题地址", "Paste topic address"),
    ("link.checkMaps", "检查跨图链接", "Check map links"),
    ("link.mentions", "谁提到了我", "Linked from"),
    ("fields.set", "设置自定义属性", "Set topic attribute"),
    ("fields.list", "查看自定义属性", "List topic attributes"),
    (
        "fields.display",
        "选择显示的属性",
        "Choose visible attributes",
    ),
    ("fields.find", "查找属性", "Find attributes"),
    ("fields.replace", "替换属性值", "Replace attribute values"),
    ("formula.alias", "设置公式别名", "Set formula alias"),
    ("formula.trace", "追踪公式引用", "Trace formula references"),
    ("formula.set", "主题里写公式", "Set formula"),
    ("formula.list", "公式列表", "List formulas"),
    (
        "theme.clearOwnStyles",
        "主题样式跟回画布风格",
        "Reset topic styles to theme",
    ),
    ("rel.endTexts", "联系线两端的文字", "Text at line ends"),
    ("rel.note", "联系线上的笔记", "Note on a line"),
    ("topic.widthRange", "主题最窄和最宽", "Topic width limits"),
    ("home.maps", "我的导图", "My maps"),
    (
        "pref.menus",
        "自定义工具栏和右键菜单",
        "Customize toolbar and context menu",
    ),
    (
        "fields.names",
        "属性名和可选值",
        "Property names and values",
    ),
    (
        "fields.rename",
        "整张画布给属性改名",
        "Rename a property everywhere",
    ),
    (
        "fields.options",
        "规定属性的可选值",
        "Set allowed property values",
    ),
    (
        "insert.commandLink",
        "执行功能的链接",
        "Link that runs a feature",
    ),
    ("style.shapeSvg", "用 SVG 当形状", "Use an SVG as the shape"),
    (
        "formula.outsideNames",
        "列出另一份导图里能引用的数",
        "List Values in Another Map",
    ),
    (
        "formula.outside",
        "引用别的导图里的数",
        "Use a Value from Another Map",
    ),
    (
        "formula.refresh",
        "更新公式引用的数",
        "Update Values from Other Maps",
    ),
    (
        "insert.mapBranch",
        "嵌入别的导图的分支",
        "Embed a Branch from Another Map",
    ),
    (
        "branch.refreshEmbedded",
        "更新嵌入的分支",
        "Update Embedded Branches",
    ),
    ("topic.lock", "给分支加密码", "Lock Branch with a Password"),
    ("topic.unlock", "打开加密的分支", "Unlock Branch"),
    (
        "look.fromMap",
        "从别的导图拿样式",
        "Take Styles from Another Map",
    ),
    (
        "look.follow",
        "跟着别的导图的样式",
        "Follow Another Map's Styles",
    ),
    (
        "insert.diagram",
        "维恩图、洋葱图、漏斗图和金字塔",
        "Venn, Onion, Funnel and Pyramid Diagrams",
    ),
    ("file.openUrl", "从网址打开", "Open from URL"),
    (
        "pitch.slideLevels",
        "一页放几层下级",
        "Levels Shown on a Slide",
    ),
    ("map.inlineMath", "标题里显示数学式", "Show Maths in Titles"),
    (
        "topic.moveInfo",
        "把信息移到另一个主题",
        "Move Information to Another Topic",
    ),
    ("note.background", "笔记底色", "Note Background"),
    ("app.tutorial", "分步教程", "Step-by-Step Tutorial"),
    (
        "topic.showNext",
        "只露出下一个下级",
        "Show the next subtopic only",
    ),
    (
        "gantt.exportWeb",
        "甘特图导出为网页",
        "Export Gantt chart as a web page",
    ),
    ("export.embedCode", "网页嵌入代码", "Web embed code"),
    ("home.pin", "钉在主页", "Pin to the home page"),
    ("style.level", "每一层的预设样式", "Style by level"),
    ("topic.clamp", "长标题只显示几行", "Clamp long titles"),
    ("topic.dot", "缩成小点", "Shrink to a dot"),
    ("topic.markerPlace", "标记的位置", "Marker position"),
    (
        "map.markerPlace",
        "画布上标记的位置",
        "Marker position on the map",
    ),
    ("topic.childAlign", "下级对齐", "Child alignment"),
    ("topic.keepOpen", "永远展开", "Always expanded"),
    ("rel.jumps", "联系线交叉处的跳线", "Line jumps"),
    (
        "view.relationships",
        "只显示选中主题的联系线",
        "Relationships of selection",
    ),
    (
        "view.highlightPath",
        "标出到中心的路线",
        "Highlight path to center",
    ),
    ("style.named.save", "存为命名样式", "Save named style"),
    ("style.named.apply", "套用命名样式", "Apply named style"),
    (
        "style.named.forNew",
        "新主题用的命名样式",
        "Style for new topics",
    ),
    ("style.named.delete", "删除命名样式", "Delete named style"),
    ("style.named.list", "命名样式列表", "List named styles"),
    ("topic.details", "编辑主题说明", "Edit topic description"),
    ("topic.table", "主题里的小表格", "Table inside a topic"),
    ("topic.table.cell", "改小表格的一格", "Edit a table cell"),
    (
        "topic.toggleDetails",
        "收起或展开主题说明",
        "Toggle topic description",
    ),
    ("topic.markdown", "标题用 Markdown 写", "Markdown title"),
    (
        "pref.markdownTitles",
        "编辑标题时用 Markdown",
        "Edit titles in Markdown",
    ),
    ("text.part", "部分文字的格式", "Format part of title"),
    ("map.backgroundImage", "背景图片", "Background picture"),
    (
        "structure.treeTable.columnWidth",
        "树型表格列宽",
        "Tree table column width",
    ),
    ("image.crop", "裁剪图片", "Crop image"),
    ("bookmark.set", "书签", "Bookmark topic"),
    ("bookmark.bar", "常驻书签栏", "Show bookmark bar"),
    ("bookmark.move", "移动书签", "Move bookmark"),
    ("bookmark.setHome", "设为主页视图", "Set home view"),
    ("bookmark.goHome", "回到主页视图", "Go to home view"),
    ("bookmark.list", "书签列表", "List bookmarks"),
    ("assist.selection", "AI 当前选区", "Current selection"),
    ("assist.context", "复制 AI 上下文", "Branch context"),
    ("assist.changes", "分支增量", "Branch changes"),
    ("assist.scope", "限制 AI 修改范围", "Limit agent writes"),
    ("assist.propose", "导入 AI 建议", "Propose changes"),
    ("assist.pending", "审阅 AI 建议", "Pending suggestions"),
    ("assist.apply", "采用选中建议", "Apply selected suggestions"),
    ("assist.dismiss", "丢弃建议", "Dismiss suggestions"),
    ("assist.log", "AI 操作记录", "Agent activity"),
    ("knowledge.graph", "导图关系图谱", "Map graph"),
    ("knowledge.similar", "相似主题", "Similar topics"),
    ("knowledge.orphans", "孤立主题", "Isolated topics"),
    ("knowledge.links", "双链搜索", "Wiki link search"),
    ("knowledge.collection", "智能收藏", "Smart collections"),
    ("knowledge.save", "保存智能收藏", "Save smart collection"),
    ("knowledge.history", "分支历史", "Branch history"),
    ("knowledge.restore", "恢复分支副本", "Recover branch copy"),
    (
        "export.mermaid",
        "导出 Mermaid 层级",
        "Export Mermaid mindmap",
    ),
    (
        "file.previewMarkdown",
        "Markdown 实时预览",
        "Live Markdown Preview",
    ),
    ("import.folderTree", "导入文件夹结构", "Import folder tree"),
    (
        "import.bookmarks",
        "导入浏览器书签",
        "Import browser bookmarks",
    ),
    ("export.csv", "导出 CSV", "Export CSV"),
    ("export.org", "导出 Org 模式", "Export Org Mode"),
    ("export.plain", "导出纯文本", "Export Plain Text"),
    ("import.csv", "导入 CSV 表格", "Import CSV table"),
    ("import.excel", "导入 Excel 工作表", "Import Excel sheet"),
    (
        "import.mermaid",
        "导入 Mermaid 层级",
        "Import Mermaid mindmap",
    ),
    ("knowledge.index", "标签与组合搜索", "Tag and content index"),
    ("assist.intent", "自然语言操作", "Natural language edits"),
    ("assist.document", "文档生成导图", "Document to mind map"),
    ("knowledge.semantic", "跨图语义搜索", "Semantic map search"),
    ("knowledge.recommend", "智能知识关联", "Related knowledge"),
    ("assist.ask", "分支提问", "Ask about branch"),
    ("assist.question", "查看问题", "Read question"),
    ("assist.answer", "引用主题回答", "Answer with sources"),
    ("assist.recipe", "本地提示词模板", "Local prompt presets"),
    ("project.today", "今日工作台", "Today and overdue"),
    ("project.risks", "甘特图风险", "Schedule risks"),
    ("project.criticalPath", "关键路径", "Critical path"),
    ("project.overview", "项目总览", "Project overview"),
    ("project.progress", "分支进度", "Branch progress"),
    ("project.week", "任务周报", "Weekly report"),
    ("project.number", "分支分级编号", "Number descendants"),
    ("project.repeat", "重复任务", "Repeat task"),
    ("project.split", "分屏对照", "Split view"),
    ("project.window", "分支独立窗口", "Branch window"),
    ("project.views", "阅读位置", "Reading positions"),
    ("project.saveView", "保存阅读位置", "Save position"),
    ("project.restoreView", "定位阅读位置", "Locate position"),
    ("project.health", "导图健康检查", "Map health"),
    ("topic.path", "复制主题路径", "Copy topic path"),
    (
        "topic.previewAffixes",
        "预览标题前后缀",
        "Preview title prefixes and suffixes",
    ),
    (
        "topic.applyAffixes",
        "批量添加标题前后缀",
        "Add title prefixes and suffixes",
    ),
    ("view.focusBranch", "聚焦分支", "Focus branch"),
    ("tools.duplicates", "找重复的主题", "Find duplicates"),
    ("topic.merge", "合并主题", "Merge topics"),
    ("home.tasks", "所有导图的待办", "All tasks"),
    ("task.reminder", "设置主题提醒", "Set topic reminder"),
    (
        "topic.equalWidth",
        "统一所选主题宽度",
        "Match Selected Topic Widths",
    ),
    ("style.parentGap", "父子间距", "Branch gap"),
    ("style.siblingGap", "同级间距", "Sibling gap"),
    ("style.padding", "内边距", "Padding"),
    ("task.reminders", "主题提醒", "Topic reminders"),
    ("task.setDue", "改截止日期", "Set due date"),
    ("tools.compareMaps", "对比两份导图", "Compare maps"),
    ("tools.takeChanges", "采用对方的改动", "Take changes"),
    ("topic.sort", "给子主题排序", "Sort subtopics"),
    ("topic.splitToMap", "拆成新导图", "Split into new map"),
    ("branch.save", "存为常用分支", "Save branch"),
    ("branch.list", "常用分支列表", "List saved branches"),
    ("branch.insert", "加常用分支", "Insert saved branch"),
    ("branch.remove", "删常用分支", "Remove saved branch"),
    ("variant.add", "平行方案：再做一版", "Add alternative"),
    ("variant.switch", "平行方案：换一版", "Switch alternative"),
    (
        "variant.compare",
        "平行方案：并排比较",
        "Compare alternatives",
    ),
    ("variant.rename", "平行方案：改名", "Rename alternative"),
    ("variant.remove", "平行方案：扔掉一版", "Remove alternative"),
    (
        "decide.criterion",
        "帮我选：标准和重要程度",
        "Decision criterion",
    ),
    ("decide.score", "帮我选：给候选打分", "Score option"),
    ("decide.report", "帮我选：排名", "Decision ranking"),
    ("decide.clear", "帮我选：清掉", "Clear decision"),
    ("rules.add", "加一条变样式规则", "Add conditional style"),
    ("rules.remove", "删变样式规则", "Remove conditional style"),
    ("rules.list", "变样式规则列表", "List conditional styles"),
    ("view.navPanel.filter", "过滤面板", "Filter panel"),
    ("filter.save", "存常用过滤条件", "Save filter"),
    ("filter.list", "常用过滤条件列表", "List saved filters"),
    ("filter.remove", "删常用过滤条件", "Remove saved filter"),
    (
        "select.matching",
        "选中符合条件的主题",
        "Select matching topics",
    ),
    (
        "edit.applyToMatching",
        "批量改符合条件的主题",
        "Change matching topics",
    ),
    ("topic.times", "主题的创建和修改时间", "Topic dates"),
    (
        "topic.recent",
        "按最近改动列出主题",
        "Recently changed topics",
    ),
    ("doc.stats", "文档概况", "Document stats"),
    ("doc.outline", "读取大纲", "Read outline"),
    ("doc.search", "按文字查找主题", "Search topics"),
    ("topic.get", "读取主题详情", "Get topic"),
    (
        "doc.preview",
        "渲染画面缩略图给 Agent 检查",
        "Preview image",
    ),
    ("edit.recordSteps", "录制操作", "Record steps"),
    ("edit.runSteps", "重放操作", "Replay steps"),
    ("edit.batch", "整组原子执行多条命令", "Atomic batch"),
    (
        "ai.provider",
        "配置开放 AI 模型提供方",
        "Configure Open AI Provider",
    ),
];

/// 界面上也有的本机扩展；其余只给脚本和 Agent 用。
fn local(id: &str) -> bool {
    [
        "file.",
        "pref.",
        "home.",
        "export.",
        "review.",
        "sync.",
        "numbers.",
        "rules.",
        "decide.",
        "variant.",
        "fields.",
        "label.",
        "marker.rollup",
        "formula.",
        "bookmark.",
        "style.named.",
        "theme.",
        "assist.",
        "knowledge.",
        "export.mermaid",
        "import.mermaid",
        "import.folderTree",
        "import.bookmarks",
        "import.csv",
        "import.excel",
        "project.",
        "topic.path",
        "topic.details",
        "topic.table",
        "topic.table.",
        "topic.widthRange",
        "topic.keepOpen",
        "topic.clamp",
        "style.level",
        "home.maps",
        "formula.outsideNames",
        "formula.outside",
        "formula.refresh",
        "insert.mapBranch",
        "branch.refreshEmbedded",
        "topic.lock",
        "topic.unlock",
        "look.fromMap",
        "look.follow",
        "insert.diagram",
        "file.openUrl",
        "pitch.slideLevels",
        "map.inlineMath",
        "topic.moveInfo",
        "note.background",
        "app.tutorial",
        "topic.showNext",
        "style.shapeSvg",
        "gantt.exportWeb",
        "home.pin",
        "topic.dot",
        "topic.markerPlace",
        "map.markerPlace",
        "topic.childAlign",
        "topic.toggleDetails",
        "topic.markdown",
        "text.part",
        "topic.previewAffixes",
        "topic.applyAffixes",
        "view.focusBranch",
        "view.relationships",
        "view.highlightPath",
        "rel.",
        "tools.duplicates",
        "topic.merge",
        "task.reminder",
        "task.reminders",
        "style.parentGap",
        "style.siblingGap",
        "style.padding",
        "topic.equalWidth",
        "task.setDue",
        "tools.compareMaps",
        "tools.takeChanges",
        "topic.sort",
        "topic.splitToMap",
        "branch.",
        "insert.linkFromTitle",
        "insert.mapLink",
        "topic.address",
        "insert.topicAddress",
        "link.checkMaps",
        "link.mentions",
        "kanban.",
        "edit.learnWord",
        "edit.fixSpelling",
        "view.navPanel.filter",
        "filter.save",
        "filter.list",
        "filter.remove",
        "select.matching",
        "edit.recordSteps",
        "edit.runSteps",
        "edit.applyToMatching",
        "topic.times",
        "topic.recent",
    ]
    .iter()
    .any(|p| id.starts_with(p))
}

/// 实现某个清单项的命令 ID。
pub fn command_for(item: &str) -> &str {
    VIA.iter()
        .find(|(from, _)| *from == item)
        .map_or(item, |(_, command)| command)
}

fn reach_of(group: &str) -> Reach {
    match group {
        "分享与协作" | "AI" | "帮助与账号" => Reach::Service,
        "应用" | "窗口" | "视图" | "ZEN" | "设置" | "主页" | "选择" => Reach::Window,
        "打印" => Reach::System,
        "结构" => Reach::Layout,
        _ => Reach::Command,
    }
}

/// 全部清单项，顺序和 tsv 一致，脚本专用的排在最后。
pub fn items() -> &'static [Item] {
    static ITEMS: OnceLock<Vec<Item>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let mut items: Vec<Item> = INVENTORY
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut cells = line.split('\t');
                let group = cells.next()?;
                let id = cells.next()?;
                let title = cells.next()?;
                let english = cells.next()?;
                let tier_note = cells.next()?;
                let shortcut = cells.next()?;
                Some(Item {
                    group,
                    id,
                    title,
                    english,
                    tier: Tier::parse(tier_note),
                    tier_note,
                    shortcut,
                    reach: reach_of(group),
                })
            })
            .collect();
        items.extend(ENGINE_ONLY.iter().map(|(id, title, english)| Item {
            group: if local(id) {
                "Ramo 本机扩展"
            } else {
                SCRIPTING
            },
            id,
            title,
            english,
            tier: Tier::NotApplicable,
            tier_note: if local(id) {
                "本机扩展"
            } else {
                "原版没有"
            },
            shortcut: "",
            reach: Reach::Command,
        }));
        items
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_inventory_row_is_read_and_ids_are_unique() {
        let rows = INVENTORY.lines().skip(1).filter(|l| !l.is_empty()).count();
        assert_eq!(items().len(), rows + ENGINE_ONLY.len(), "有行的列数不对");

        let mut seen = HashSet::new();
        for item in items() {
            assert!(seen.insert(item.id), "清单里有重复的 ID：{}", item.id);
            assert!(
                item.id.contains('.') && !item.id.contains(' ') && !item.title.is_empty(),
                "清单项不完整：{}",
                item.id
            );
        }
        for (key, _) in DROPPED {
            assert!(
                seen.iter()
                    .any(|id| id == key || (key.ends_with('.') && id.starts_with(key))),
                "DROPPED 里的 {key} 不在清单里"
            );
        }
        for (from, _) in VIA {
            assert!(seen.contains(from), "VIA 里的 {from} 不在清单里");
        }
    }
}
