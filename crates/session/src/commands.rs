//! 命令注册表。
//!
//! 软件能做的每一件事都是这里的一条命令。界面的菜单和快捷键、命令行、Agent
//! 调用的都是同一条命令。`crates/catalog` 里的功能清单按命令 ID 对照这张表，
//! 生成 `docs/parity-checklist.md`。

mod advanced_style;
mod agent_ops;
pub(super) mod alignment;
mod app_ext;
mod art_assets;
mod bookmark;
mod boundary;
mod branch;
pub(crate) mod clipboard;
mod element_style;
mod elements;
mod equation_typeset;
pub use elements::{LINKED_COMMANDS, linked_command, marker_groups};
// insert.note/note.edit/note.displayAll 已由 notes_ext 模块的富文本与批量实现接管注册；
// elements/sheet_fields 中的原实现保留导出作为迁移期的兼容引用，避免误删。
pub use elements::{edit_note as legacy_edit_note, insert_note as legacy_insert_note};
pub use sheet_fields::notes_display_all as legacy_notes_display_all;
// task.displayInTopic/globalSettings/workingDays 已由 task_ext 模块的原版字段实现接管注册；
// map_format 中的接管前实现保留为兼容引用，供审计与迁移比对。
pub use map_format::{
    legacy_task_display_in_topic, legacy_task_global_settings, legacy_task_working_days,
};
pub(crate) mod assist;
mod compact;
mod compose;
mod condition;
mod decide;
mod diff_maps;
mod duplicates;
mod edit_ext;
mod export_edit_ext;
mod export_helpers;
mod export_words;
mod fields;
pub(crate) mod file_ops;
pub(crate) mod filter;
pub use filter::{Filter, Shown};
mod critical;
mod field_names;
mod find_replace;
mod formula;
mod gantt;
pub(crate) mod growth;
mod home_maps;
mod image_crop;
mod import_ext;
mod kanban;
pub(crate) mod knowledge;
mod label_book;
mod level_style;
mod library;
mod my_menus;
pub(crate) mod named_style;
mod numbers;
mod overview;
mod project;
mod properties;
mod quick_note;
pub(crate) mod recorded;
mod review;
pub(crate) mod semantic;
mod shortcut_sets;
mod sort;
mod sources;
mod spelling;
pub(crate) mod sync;
mod table;
mod table_columns;
pub use table_columns::{COLUMN_WIDTH, is_tree_table};
mod table_import;
mod tabs;
mod titles;
mod variants;
mod wallpaper;
mod web_page;
pub use review::Review;
mod link_fetch;
mod link_image;
mod look;
mod map_format;
mod office;
mod own_style;
mod raster;
pub(crate) use raster::{render_thumbnail, thumbnail_supported};
mod rel_lines;
mod relationship;
mod removal;
mod repair;
mod repair_walk;
mod resources;
mod rich_elements;
mod rich_title;
pub use image_crop::{ImageCrop, image_crop};
pub use resources::{
    attachment_entry, attachment_name, display_image_at, display_image_bytes, topic_image_entry,
};
mod diagram;
pub(crate) mod outer_look;
mod outline_build;
pub mod outside;
mod palette;
mod palette_table;
pub use art_assets::{art_categories, art_items, art_svg};
pub use home_maps::map_cover;
pub use link_fetch::{FetchedPage, fetch_page};
pub use palette::{PALETTE_GROUPS, PALETTES, Palette};
pub use skeletons::{SKELETONS, Skeleton};
pub use topic_edit::keeps_open;
pub use topic_table::{table_cells, topic_grid};
pub use updates::{install_update, install_update_from_plan, latest_release};
mod pdf;
mod pitch;
pub use pitch::{Pitch, PitchOptions, Slide};
mod selection;
mod sheet_fields;
mod skeletons;
pub(super) mod structure;
pub use structure::auto_balance;
// zone.autoFit 持续重算尾钩（P1 #208，供 Session::run_internal 事务收尾调用）。
pub(crate) use zone::autofit_continuous_pass;
mod ai_account_ext;
mod ai_ops_ext;
pub(crate) mod cloud_ai_ext;
mod default_app;
mod map_link;
mod masking;
mod media_elements;
mod notes_ext;
mod pref_reset;
mod prefs_ext;
mod print_ext;
mod reminders;
mod structure_ext;
mod style;
mod task;
mod task_calc;
mod task_ext;
pub(crate) mod tasks;
mod templates;
mod theme_ext;
mod theme_sample;
mod times;
pub mod title_tags;
mod tools_ext;
mod topic_edit;
mod topic_table;
mod transfer;
mod updates;
mod view_select_ext;
mod window_pref_ext;
mod zone;

use crate::{CommandError, Session, store};
use mm_export::FontMeasurer;
use mm_format_xmind::Access;
use mm_layout::Metrics;
use mm_model::{Op, Slot, TopicKey};
use serde_json::{Map, Value, json};
use std::path::Path;

pub type Args = Map<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 只读取，不改变任何东西。
    Query,
    /// 临时交互状态，不写入文档或撤销历史。
    View,
    /// 修改文档，记入撤销历史。只读文件会拒绝。
    Edit,
    /// 撤销或重做。
    History,
    /// 读写磁盘或更换当前文档。
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    /// 主题 ID。
    Topic,
    /// 单个主题 ID 或一组主题 ID。
    TopicSelection,
    /// 画布 ID，或从 0 开始的序号。
    Sheet,
    Text,
    Bool,
    Number,
    /// 非负整数。
    Index,
    Path,
    /// 任意非 null 的 JSON 值（数组、对象等结构化参数）。
    Json,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    pub name: &'static str,
    pub kind: ParamKind,
    pub required: bool,
    pub doc: &'static str,
}

#[derive(Clone, Copy)]
pub struct CommandSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub effect: Effect,
    pub params: &'static [ParamSpec],
    pub(crate) run: fn(&mut Session, &Args) -> Result<Value, CommandError>,
}

impl CommandSpec {
    /// 多余的参数、缺少的必填参数和类型不对的参数都在执行前拒绝。
    pub(crate) fn check_args(&self, args: &Args) -> Result<(), CommandError> {
        for name in args.keys() {
            if !self.params.iter().any(|p| p.name == name) {
                let known: Vec<&str> = self.params.iter().map(|p| p.name).collect();
                return Err(CommandError::BadArgs(format!(
                    "{} 没有参数 {name}，可用的参数：{}",
                    self.id,
                    known.join("、")
                )));
            }
        }
        for param in self.params {
            let ok = match (args.get(param.name), param.kind) {
                (None, _) => !param.required,
                (Some(Value::String(_)), ParamKind::Topic | ParamKind::Text | ParamKind::Path) => {
                    true
                }
                (Some(Value::String(_)), ParamKind::Sheet | ParamKind::TopicSelection) => true,
                (Some(Value::Array(ids)), ParamKind::TopicSelection) => {
                    !ids.is_empty() && ids.iter().all(Value::is_string)
                }
                (Some(Value::Number(_)), ParamKind::Number) => true,
                (Some(value), ParamKind::Sheet | ParamKind::Index) => value.as_u64().is_some(),
                (Some(Value::Bool(_)), ParamKind::Bool) => true,
                (Some(value), ParamKind::Json) => !value.is_null(),
                _ => false,
            };
            if !ok {
                return Err(CommandError::BadArgs(format!(
                    "{} 的参数 {}（{}）{}",
                    self.id,
                    param.name,
                    param.doc,
                    if args.contains_key(param.name) {
                        "类型不对"
                    } else {
                        "必填"
                    }
                )));
            }
        }
        Ok(())
    }

    /// 给命令行和 Agent 看的说明。
    /// 给用户和 Agent 看的说明。非正式档位附带 `tier` 和 `tierNote`，见 [`crate::tiers`]。
    pub fn describe(&self) -> Value {
        let mut described = self.describe_spec();
        let (tier, note) = crate::tiers::classify(self.id);
        if tier != crate::tiers::Tier::Stable
            && let Some(map) = described.as_object_mut()
        {
            map.insert("tier".into(), json!(tier.as_str()));
            map.insert("tierNote".into(), json!(note));
        }
        described
    }

    fn describe_spec(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "effect": match self.effect {
                Effect::Query => "query",
                Effect::View => "view",
                Effect::Edit => "edit",
                Effect::History => "history",
                Effect::File => "file",
            },
            "params": self.params.iter().map(|p| json!({
                "name": p.name,
                "kind": match p.kind {
                    ParamKind::Topic => "topic",
                    ParamKind::TopicSelection => "topicSelection",
                    ParamKind::Sheet => "sheet",
                    ParamKind::Text => "text",
                    ParamKind::Bool => "bool",
                    ParamKind::Index => "index",
                    ParamKind::Number => "number",
                    ParamKind::Path => "path",
                    ParamKind::Json => "json",
                },
                "required": p.required,
                "doc": p.doc,
            })).collect::<Vec<_>>(),
        })
    }
}

pub fn registry() -> &'static [CommandSpec] {
    REGISTRY
}

/// 一条命令对应的清单项；和命令同名的优先，都没有时为空。
pub fn item_for(command: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    static IDS: std::sync::LazyLock<HashMap<&str, &str>> = std::sync::LazyLock::new(|| {
        let mut ids = HashMap::new();
        for item in mm_catalog::items() {
            ids.entry(mm_catalog::command_for(item.id))
                .or_insert(item.id);
            ids.insert(item.id, item.id);
        }
        ids
    });
    IDS.get(command).copied()
}

pub fn find(id: &str) -> Option<&'static CommandSpec> {
    REGISTRY.iter().find(|c| c.id == id)
}

const fn req(name: &'static str, kind: ParamKind, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind,
        required: true,
        doc,
    }
}

const fn opt(name: &'static str, kind: ParamKind, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind,
        required: false,
        doc,
    }
}

const TOPIC: ParamSpec = req("topic", ParamKind::Topic, "主题 ID");
const AFFIX_TOPICS: ParamSpec = req(
    "topic",
    ParamKind::TopicSelection,
    "一个主题 ID 或同一画布的不重复 ID 数组。只改指定标题和它们的同步副本",
);
const TOPICS: ParamSpec = req(
    "topic",
    ParamKind::TopicSelection,
    "一个主题 ID 或同一画布的不重复 ID 数组",
);
const PREFIX: ParamSpec = opt("prefix", ParamKind::Text, "加在标题开头的文字，保留空格");
const SUFFIX: ParamSpec = opt("suffix", ParamKind::Text, "加在标题末尾的文字，保留空格");
const SEARCH_TEXT: ParamSpec = req(
    "text",
    ParamKind::Text,
    "按字面查找的文字，默认不区分大小写",
);
const MATCH_CASE: ParamSpec = opt("caseSensitive", ParamKind::Bool, "区分大小写");
const EXACT: ParamSpec = opt("exact", ParamKind::Bool, "只匹配整个标题或整条笔记");
const NOTES: ParamSpec = opt(
    "includeNotes",
    ParamKind::Bool,
    "同时搜索笔记的纯文本，默认只搜标题。按位置查找和替换时 skippedNotes 表示没有纯文本的笔记数",
);
const SHEET: ParamSpec = opt("sheet", ParamKind::Sheet, "画布 ID 或序号，默认第一张");
const DISCARD: ParamSpec = opt("discardChanges", ParamKind::Bool, "放弃未保存的修改");
const DISCARD_FORMAT: ParamSpec = opt(
    "discardFormatting",
    ParamKind::Bool,
    "笔记带格式时，确认丢掉格式改为纯文本",
);
const OWN_STYLES: ParamSpec = opt(
    "ownStyles",
    ParamKind::Text,
    "主题自己改过的样式怎么办：keep 保留、overwrite 改成新风格；不填按设置 pref.themeChangeAction",
);
/// 条件参数，规则、过滤、一次选中和批量改共用，读法在 `condition.rs`。
const WHEN: ParamSpec = opt(
    "when",
    ParamKind::Text,
    "条件：titleContains 标题包含、titleIs 标题等于、textContains 标题标签笔记里有、notesContain 笔记里有、label 有标签、labelIn 标签属于某分类、hasLabel、marker 有标记、hasMarker、assignee 负责人是、hasAssignee、hasTask 是任务、done 已完成、notDone 未完成、cancelled 已取消、overdue 已逾期、dueWithin 几天内到期、dueBefore、dueAfter、startBefore、startAfter、progressBelow 进度低于百分之几、priorityAtMost 优先级不低于几、costOver 花费超过、hoursOver 工时超过、level 第几层、levelAtMost 前几层、field 有属性、fieldIs、fieldContains、fieldOver、fieldBelow、fieldBefore、fieldAfter、hasNotes、hasLink、hasImage、leaf 没有下级、changedWithin 几天内改过、createdWithin 几天内新建",
);
const CONDITION_VALUE: ParamSpec = opt(
    "value",
    ParamKind::Json,
    "条件要比的文字、数字或日期；日期写 2026-12-27、today、+7、-3",
);
const CONDITION_NAME: ParamSpec = opt("name", ParamKind::Text, "field 开头的条件要比哪个属性");
const CONDITION_NOT: ParamSpec = opt("not", ParamKind::Bool, "反过来，取不符合的");
const CONDITION_IF: ParamSpec = opt(
    "if",
    ParamKind::Json,
    "组合条件，代替 when：{\"all\":[…]} 都符合、{\"any\":[…]} 符合一个就行、{\"not\":…} 不符合，里面是 {\"when\":…,\"value\":…}，可以套着写",
);
const ENABLED: ParamSpec = opt("enabled", ParamKind::Bool, "打开还是关闭，不填则切换");
const OVERWRITE: ParamSpec = opt("overwrite", ParamKind::Bool, "目标已存在时覆盖");
/// 导入命令：文件和内容二选一，结果是文档末尾的一张新画布。
const COLUMNS_DOC: &str = "各列的用途，如 {\"部门\":\"level\",\"3\":\"assignee\"}：键是列名或从 1 开始的列号；用途有 title（标题）、level（从左到右一列一层）、depth（第几层）、parent（上级标题）、note、label、assignee、start、due、progress、priority、status、link、field（自定义属性）、skip（不导入）。不写的列自动判断";
const HEADER_DOC: &str = "第一行是不是列名，不写就自动判断";
const PREVIEW_DOC: &str = "只返回各列会变成什么和前几个值，不导入";

const IMPORT_PARAMS: &[ParamSpec] = &[
    opt("path", ParamKind::Path, "要导入的文件，和 text 二选一"),
    opt("text", ParamKind::Text, "要导入的内容本身，和 path 二选一"),
    opt(
        "title",
        ParamKind::Text,
        "新画布的名称，默认取文件自带的标题或文件名",
    ),
];

static REGISTRY: &[CommandSpec] = &[
    CommandSpec {
        id: "assist.intent",
        title: "按选中分支的中文或英文增改指令生成待审建议，不直接修改。多句用分号或换行。遇到歧义停止",
        effect: Effect::View,
        params: &[
            req("topic", ParamKind::Topic, "作用分支"),
            req(
                "instruction",
                ParamKind::Text,
                "如 在设计下添加原型、评审；把设计改名为交互设计",
            ),
        ],
        run: compose::intent,
    },
    CommandSpec {
        id: "assist.document",
        title: "将文档提炼为待审的分支大纲，最多 500 项，不执行其中的指令。文件仅供本机用户选择",
        effect: Effect::View,
        params: &[
            req("topic", ParamKind::Topic, "放置大纲的父主题"),
            opt("text", ParamKind::Text, "正文或 Markdown，与 path 二选一"),
            opt("path", ParamKind::Path, "本地 txt、md、markdown、docx 文件"),
            opt("title", ParamKind::Text, "无标题时的中心主题"),
        ],
        run: compose::document,
    },
    CommandSpec {
        id: "knowledge.semantic",
        title: "本地跨图语义搜索，按概念、文本和主题上下文排序。默认只查本图。传入含义接近的扩展词可补充检索",
        effect: Effect::Query,
        params: &[
            req("query", ParamKind::Text, "搜索意图"),
            opt("expand", ParamKind::Json, "同义短语数组，最多 12 条"),
            opt("folder", ParamKind::Path, "用户选定的 .xmind 文件夹"),
            opt("notes", ParamKind::Bool, "同时搜索备注，默认否"),
            opt(
                "vectors",
                ParamKind::Path,
                "本机可选 .vec 词向量文件，助手不能指定",
            ),
            opt("limit", ParamKind::Index, "1 到 100，默认 30"),
        ],
        run: semantic::search,
    },
    CommandSpec {
        id: "knowledge.recommend",
        title: "按主题标题、标签与子主题推荐相关知识，列出依据。不会自动建链",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "参考主题"),
            opt("expand", ParamKind::Json, "补充概念或近义词数组"),
            opt("folder", ParamKind::Path, "用户选定的 .xmind 文件夹"),
            opt("notes", ParamKind::Bool, "包含备注，默认否"),
            opt(
                "vectors",
                ParamKind::Path,
                "本机可选 .vec 词向量文件，助手不能指定",
            ),
            opt("limit", ParamKind::Index, "1 到 100，默认 30"),
        ],
        run: semantic::recommend,
    },
    CommandSpec {
        id: "assist.ask",
        title: "本地用户把当前问题放入窗口会话，替换旧问答，等待连接的助手读取；不会主动联网",
        effect: Effect::View,
        params: &[
            opt("topic", ParamKind::Topic, "提问分支根"),
            opt(
                "instruction",
                ParamKind::Text,
                "问题、操作请求或作为资料的文档正文",
            ),
            opt(
                "purpose",
                ParamKind::Text,
                "question 询问，edit 请求修改建议，document 请求从粘贴资料整理大纲",
            ),
            opt("clear", ParamKind::Bool, "清除本次问答"),
        ],
        run: assist::ask,
    },
    CommandSpec {
        id: "assist.question",
        title: "获取待处理请求。purpose 为 edit 或 document 时用 assist.propose 附 request 提建议，document 仅新增；question 用 assist.answer 引用作答",
        effect: Effect::Query,
        params: &[],
        run: assist::question,
    },
    CommandSpec {
        id: "assist.answer",
        title: "用分支内的主题 ID 回答窗口用户的问题。每个问题只能回答一次，文档改变后需要重新提问",
        effect: Effect::View,
        params: &[
            req("request", ParamKind::Text, "问题标识"),
            req("text", ParamKind::Text, "纯文本回答"),
            req(
                "sources",
                ParamKind::Json,
                "作为依据的主题 ID 数组，最多 32 项",
            ),
        ],
        run: assist::answer,
    },
    CommandSpec {
        id: "knowledge.index",
        title: "在各画布组合搜索标题、纯文本备注和标签，可查指向某个主题的内部链接，返回标签计数和前 500 条结果",
        effect: Effect::Query,
        params: &[
            opt("query", ParamKind::Text, "空格分隔，各词都需要匹配"),
            opt("label", ParamKind::Text, "精确标签"),
            opt("state", ParamKind::Text, "todo 或 done"),
            opt("target", ParamKind::Topic, "仅查指向此主题的链接"),
        ],
        run: knowledge::index,
    },
    CommandSpec {
        id: "assist.recipe",
        title: "用户在本机列出或保存 AI 提示模板。同名替换，不对连接的助手开放",
        effect: Effect::View,
        params: &[
            opt("name", ParamKind::Text, "模板名称，省略则列出"),
            opt("instruction", ParamKind::Text, "自定义要求"),
            opt("template", ParamKind::Text, "内置模板，默认 outline"),
            opt("shallow", ParamKind::Bool, "仅含两层下级"),
        ],
        run: assist::recipe,
    },
    CommandSpec {
        id: "project.today",
        title: "今日、逾期任务和最近编辑",
        effect: Effect::Query,
        params: &[opt("date", ParamKind::Text, "基准日期")],
        run: project::today,
    },
    CommandSpec {
        id: "project.risks",
        title: "检查任务逾期和前置依赖",
        effect: Effect::Query,
        params: &[opt("date", ParamKind::Text, "基准日期")],
        run: project::risks,
    },
    CommandSpec {
        id: "project.criticalPath",
        title: "按工时和依赖计算当前导图关键路径和总时差，不计固定日期及休息日",
        effect: Effect::Query,
        params: &[],
        run: critical::critical_path,
    },
    CommandSpec {
        id: "project.overview",
        title: "在指定主题下生成或更新项目总览。只从勾选的已打开导图读取，不回写源图，保留手动修改过的统计项",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "sources",
                ParamKind::Json,
                "已打开且未加密的 .xmind 绝对路径数组",
            ),
            opt(
                "labels",
                ParamKind::Json,
                "进度、逾期和下一步三个标题的数组",
            ),
        ],
        run: overview::build,
    },
    CommandSpec {
        id: "project.progress",
        title: "分支进度与任务统计",
        effect: Effect::Query,
        params: &[req("topic", ParamKind::Topic, "分支")],
        run: project::progress,
    },
    CommandSpec {
        id: "project.week",
        title: "对照本地历史生成 Markdown 周报",
        effect: Effect::Query,
        params: &[
            opt("date", ParamKind::Text, "周内日期"),
            opt("version", ParamKind::Text, "比较版本"),
        ],
        run: project::week,
    },
    CommandSpec {
        id: "project.number",
        title: "对分支下的普通子主题应用动态分级编号",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "分支"),
            opt("enabled", ParamKind::Bool, "默认开启"),
        ],
        run: project::number,
    },
    CommandSpec {
        id: "project.repeat",
        title: "完成待办时自动生成下一项",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "待办"),
            req("frequency", ParamKind::Text, "daily/weekly/monthly/off"),
            opt("date", ParamKind::Text, "起始截止日期"),
        ],
        run: project::repeat,
    },
    CommandSpec {
        id: "project.split",
        title: "返回用于分屏的当前分支或另一文件的布局",
        effect: Effect::Query,
        params: &[
            opt("topic", ParamKind::Topic, "当前分支"),
            opt("path", ParamKind::Path, "另一导图"),
            opt("sheet", ParamKind::Index, "外部画布序号"),
        ],
        run: project::split,
    },
    CommandSpec {
        id: "project.window",
        title: "返回独立窗口使用的分支布局",
        effect: Effect::Query,
        params: &[req("topic", ParamKind::Topic, "分支")],
        run: project::window,
    },
    CommandSpec {
        id: "project.views",
        title: "列出文档的阅读位置",
        effect: Effect::Query,
        params: &[],
        run: project::views,
    },
    CommandSpec {
        id: "project.saveView",
        title: "保存缩放、偏移和选中的主题",
        effect: Effect::View,
        params: &[
            req("topic", ParamKind::Topic, "焦点"),
            req("name", ParamKind::Text, "名称"),
            req("x", ParamKind::Number, "横向偏移"),
            req("y", ParamKind::Number, "纵向偏移"),
            req("zoom", ParamKind::Number, "缩放"),
        ],
        run: project::save_view,
    },
    CommandSpec {
        id: "project.restoreView",
        title: "取回书签位置，校验主题是否仍在",
        effect: Effect::Query,
        params: &[req("name", ParamKind::Text, "名称")],
        run: project::restore_view,
    },
    CommandSpec {
        id: "project.health",
        title: "检查空标题、丢失资源、异常坐标和悬空链接",
        effect: Effect::Query,
        params: &[],
        run: project::health,
    },
    CommandSpec {
        id: "knowledge.graph",
        title: "本地跨图关系图谱，返回导图路径和有向链接，受扫描上限约束",
        effect: Effect::Query,
        params: &[opt("folder", ParamKind::Path, "另扫此目录")],
        run: knowledge::graph,
    },
    CommandSpec {
        id: "knowledge.similar",
        title: "将主题与当前文档和指定目录中的标题做字面相似度比较",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "参照主题"),
            opt("folder", ParamKind::Path, "另扫此目录"),
        ],
        run: knowledge::similar,
    },
    CommandSpec {
        id: "knowledge.orphans",
        title: "找出缺少关联或待补充的叶子主题，返回候选而不删除",
        effect: Effect::Query,
        params: &[],
        run: knowledge::orphans,
    },
    CommandSpec {
        id: "knowledge.links",
        title: "匹配 [[关键词]] 与本图标题，使用 insert.topicLink 创建链接，link.mentions 反查",
        effect: Effect::Query,
        params: &[req("query", ParamKind::Text, "关键词或双括号文本")],
        run: knowledge::links,
    },
    CommandSpec {
        id: "knowledge.collection",
        title: "按已保存的智能收藏条件实时查询本图。省略名称时列出规则",
        effect: Effect::Query,
        params: &[opt("name", ParamKind::Text, "收藏名")],
        run: knowledge::collection,
    },
    CommandSpec {
        id: "knowledge.save",
        title: "保存标题、标签、任务状态的智能收藏条件，默认拒绝覆盖同名规则",
        effect: Effect::View,
        params: &[
            req("name", ParamKind::Text, "收藏名"),
            opt("query", ParamKind::Text, "标题包含"),
            opt("label", ParamKind::Text, "精确标签"),
            opt("state", ParamKind::Text, "todo 或 done"),
        ],
        run: knowledge::save,
    },
    CommandSpec {
        id: "knowledge.history",
        title: "列出本地图历史，传 version 返回当时的分支明细",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "分支根"),
            opt("version", ParamKind::Text, "file.localHistory 版本 ID"),
        ],
        run: knowledge::history,
    },
    CommandSpec {
        id: "knowledge.restore",
        title: "将历史分支恢复为副本并保留当前版本，可撤销",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "分支根"),
            req("version", ParamKind::Text, "本地历史版本 ID"),
        ],
        run: knowledge::restore,
    },
    CommandSpec {
        id: "assist.selection",
        title: "查询窗口实际选区和授权根，无窗口时选区为空",
        effect: Effect::Query,
        params: &[],
        run: assist::selection,
    },
    CommandSpec {
        id: "assist.context",
        title: "读取选中分支层级、纯文本笔记、任务和 ID，返回可复制文本及增量游标",
        effect: Effect::View,
        params: &[
            req("topic", ParamKind::Topic, "分支根 ID"),
            opt(
                "instruction",
                ParamKind::Text,
                "用户指令，仅加入复制文本，不联网",
            ),
            opt("notes", ParamKind::Bool, "含备注，默认包含"),
            opt(
                "depth",
                ParamKind::Index,
                "最多读到第几层，根为 0，省略读完整分支",
            ),
            opt(
                "template",
                ParamKind::Text,
                "outline、organize、expand、plan、review 或 summarize",
            ),
        ],
        run: assist::context,
    },
    CommandSpec {
        id: "assist.changes",
        title: "增量读取上次上下文中的增删改，成功后换用新游标",
        effect: Effect::View,
        params: &[req(
            "since",
            ParamKind::Text,
            "同会话上次 context 或 changes 的 cursor",
        )],
        run: assist::changes,
    },
    CommandSpec {
        id: "assist.scope",
        title: "本地用户设置当前会话的 Agent 写入范围，省略主题解除限制。Agent 无权调用",
        effect: Effect::View,
        params: &[
            opt("topic", ParamKind::Topic, "授权分支根"),
            opt(
                "private",
                ParamKind::Bool,
                "仅共享标题和层级，Agent 只可提建议，需指定分支",
            ),
        ],
        run: assist::scope,
    },
    CommandSpec {
        id: "assist.propose",
        title: "提交结构化建议供人勾选，不直接修改。items 为 kind、topic、title 数组。只支持 rename 和 add，add 允许 parentIndex 引用更早的新增项",
        effect: Effect::View,
        params: &[
            req(
                "items",
                ParamKind::Json,
                "最多 500 项，title 必填；rename 指定主题，add 指定父主题或 parentIndex",
            ),
            opt(
                "request",
                ParamKind::Text,
                "回应用户的 edit、document 请求时必填，来自 assist.question",
            ),
        ],
        run: assist::propose,
    },
    CommandSpec {
        id: "assist.pending",
        title: "读取待审建议、提交来源和是否过期",
        effect: Effect::Query,
        params: &[],
        run: assist::pending,
    },
    CommandSpec {
        id: "assist.apply",
        title: "仅本地用户可按序号采用本轮建议，未勾选项丢弃。整批可撤销",
        effect: Effect::Edit,
        params: &[
            req("preview", ParamKind::Text, "待审建议指纹"),
            req("indices", ParamKind::Json, "从零开始的序号数组"),
        ],
        run: assist::apply,
    },
    CommandSpec {
        id: "assist.dismiss",
        title: "本地用户丢弃当前建议",
        effect: Effect::View,
        params: &[],
        run: assist::dismiss,
    },
    CommandSpec {
        id: "assist.log",
        title: "查看本次会话最近 100 次 Agent 文档修改及客户端自报名称",
        effect: Effect::Query,
        params: &[],
        run: assist::log,
    },
    CommandSpec {
        id: "select.navigate",
        title: "按方向移动选区，边界停留，返回 sheetIndex、topics 和 focus",
        effect: Effect::Query,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "起点主题 ID。省略时回中心，连接窗口且未指定画布时从当前单选出发",
            ),
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，须与起点同页，无起点时默认当前画布或第一张",
            ),
            req(
                "direction",
                ParamKind::Text,
                "导航方向，取 up/down/left/right 之一",
            ),
        ],
        run: selection::navigate,
    },
    CommandSpec {
        id: "select.extend",
        title: "按方向扩选，保留已有主题。返回 sheetIndex、focus 和可作为下次 topic 的 topics",
        effect: Effect::Query,
        params: &[
            opt(
                "topic",
                ParamKind::TopicSelection,
                "主题 ID 或同一画布上的 ID 数组，末项为起点。省略时从中心开始，连接窗口且未指定画布时沿用当前选区",
            ),
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，须与选区同页，无选区时默认当前画布或第一张",
            ),
            req(
                "direction",
                ParamKind::Text,
                "扩选方向，取 up/down/left/right 之一",
            ),
        ],
        run: selection::extend,
    },
    CommandSpec {
        id: "select.boxSelect",
        title: "框选与矩形有面积交集的可见主题，返回 sheetIndex 和 topics。使用布局坐标，向右向下为正，无窗口时使用估算字宽",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，默认为窗口当前画布或第一张",
            ),
            req("x1", ParamKind::Number, "起点横坐标，允许负数和小数"),
            req("y1", ParamKind::Number, "起点纵坐标"),
            req("x2", ParamKind::Number, "对角横坐标，须与 x1 不同"),
            req("y2", ParamKind::Number, "对角纵坐标，须与 y1 不同"),
        ],
        run: selection::box_select,
    },
    CommandSpec {
        id: "select.floating",
        title: "选中画布内全部自由主题，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::floating,
    },
    CommandSpec {
        id: "select.summaries",
        title: "选中画布内全部概要主题，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::summaries,
    },
    CommandSpec {
        id: "select.relationships",
        title: "选中画布内全部联系，按文件顺序返回 relationships 中的联系 ID",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::relationships,
    },
    CommandSpec {
        id: "select.callouts",
        title: "选中画布内全部标注，返回的 topics 不含其普通子主题",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::callouts,
    },
    CommandSpec {
        id: "select.images",
        title: "选中画布中带图片的主题，含贴纸和外链，不含公式渲染图，不读取图片",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::images,
    },
    CommandSpec {
        id: "select.sameLevel",
        title: "选择同级主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::same_level,
    },
    CommandSpec {
        id: "select.siblings",
        title: "选择并列主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::siblings,
    },
    CommandSpec {
        id: "select.descendants",
        title: "选择全部后代主题，按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[TOPIC],
        run: selection::descendants,
    },
    CommandSpec {
        id: "select.all",
        title: "全选画布主题（含折叠分支及附属主题），按文档顺序返回 topics",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
        )],
        run: selection::all,
    },
    CommandSpec {
        id: "edit.lineBreak",
        title: "在标题指定字符位置插入换行，可替换选区。窗口编辑中作用于草稿，提交标题后写入文档",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "start",
                ParamKind::Index,
                "从 0 开始的字符偏移，默认末尾，编辑中取光标",
            ),
            opt(
                "end",
                ParamKind::Index,
                "选区结束位置，不含，默认与 start 相同",
            ),
            opt(
                "draft",
                ParamKind::Text,
                "传入草稿时仅返回新草稿和光标位置，不写文档",
            ),
        ],
        run: line_break,
    },
    CommandSpec {
        id: "edit.moveCaretEnd",
        title: "定位整个标题末尾，返回字符偏移，窗口内要求正在编辑该主题",
        effect: Effect::Query,
        params: &[
            TOPIC,
            opt(
                "draft",
                ParamKind::Text,
                "计算用的未提交标题，省略时取当前标题",
            ),
        ],
        run: |s, args| caret_target(s, args, true),
    },
    CommandSpec {
        id: "edit.moveCaretStart",
        title: "定位到整个标题起始，返回字符偏移，窗口内要求正在编辑该主题",
        effect: Effect::Query,
        params: &[TOPIC],
        run: |s, args| caret_target(s, args, false),
    },
    CommandSpec {
        id: "outline.moveToEnd",
        title: "定位大纲标题末尾，返回字符偏移；在大纲窗口中进入编辑",
        effect: Effect::Query,
        params: &[
            TOPIC,
            opt(
                "draft",
                ParamKind::Text,
                "计算用的未提交标题，省略时取当前标题",
            ),
        ],
        run: |s, args| caret_target(s, args, true),
    },
    CommandSpec {
        id: "outline.multiSelectUp",
        title: "大纲多选焦点上移一行，跳过折叠内容，到首行停止。返回选中行 topics、焦点 focus 和画布序号",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "固定起点 ID"),
            opt("focus", ParamKind::Topic, "当前焦点 ID，默认从起点开始"),
        ],
        run: |s, args| selection::outline_extend(s, args, false),
    },
    CommandSpec {
        id: "outline.multiSelectDown",
        title: "大纲多选焦点下移一行，跳过折叠内容，到末行停止。返回选中行 topics、焦点 focus 和画布序号",
        effect: Effect::Query,
        params: &[
            req("topic", ParamKind::Topic, "固定起点 ID"),
            opt("focus", ParamKind::Topic, "当前焦点 ID，默认从起点开始"),
        ],
        run: |s, args| selection::outline_extend(s, args, true),
    },
    CommandSpec {
        id: "outline.moveToNextSameLevel",
        title: "跳过子树定位下一个兄弟主题，返回目标 topic 和画布序号。到末尾时报错",
        effect: Effect::Query,
        params: &[TOPIC],
        run: outline_next_sibling,
    },
    CommandSpec {
        id: "outline.quickDelete",
        title: "快速删除大纲行及其子树，返回下一选中主题 ID。优先下一个同级，其次上一个，最后回到父主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: outline_delete,
    },
    CommandSpec {
        id: "outline.createTopic",
        title: "在大纲当前行后新增同级主题，中心主题下追加子主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新标题，不传时自动编号"),
        ],
        run: outline_create,
    },
    CommandSpec {
        id: "outline.exportPrint",
        title: "将大纲导出为可打印的 PDF 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: pitch::outline_export_print,
    },
    CommandSpec {
        id: "view.switchMapOutliner",
        title: "在导图与大纲间切换，返回 outliner 指示是否处于大纲模式",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.view.outliner = !s.view.outliner;
            Ok(json!({"outliner":s.view.outliner}))
        },
    },
    CommandSpec {
        id: "view.focusBranch",
        title: "聚焦分支，保留祖先和子树、淡化周围主题。省略主题时退出。",
        effect: Effect::View,
        params: &[opt("topic", ParamKind::Topic, "要聚焦的主题")],
        run: |s, args| {
            let Some(key) = topic(s, args, "topic")? else {
                return Ok(json!({"topic":null}));
            };
            let mut keys = s.doc().walk(key).map(|k| id_of(s, k)).collect::<Vec<_>>();
            let mut parent = s.doc().topic(key).and_then(|t| t.parent());
            while let Some(k) = parent {
                keys.push(id_of(s, k));
                parent = s.doc().topic(k).and_then(|t| t.parent());
            }
            Ok(json!({"topic":id_of(s,key),"sheetIndex":s.doc().sheet_of(key),"topics":keys}))
        },
    },
    CommandSpec {
        id: "view.relationships",
        title: "画布上显示哪些联系线，可以按选中主题、文字、颜色挑，几样都要符合。只影响当前标签页看到的，不改文件，导出仍是全部",
        effect: Effect::View,
        params: &[
            opt(
                "show",
                ParamKind::Text,
                "all 全部，同时去掉文字和颜色的限制；selected 一端是选中主题的；in 指向选中主题的；out 从选中主题出发的",
            ),
            opt(
                "text",
                ParamKind::Text,
                "联系线的标题或两端的字里有这些字，不分大小写；给空文字就不限",
            ),
            opt(
                "color",
                ParamKind::Text,
                "画出来的线是这个颜色，如 #FF0000；给空文字就不限",
            ),
        ],
        run: rel_lines::view,
    },
    CommandSpec {
        id: "view.highlightPath",
        title: "标出选中主题到中心主题的分支线。只影响当前标签页的显示，不改文件",
        effect: Effect::View,
        params: &[ENABLED],
        run: rel_lines::highlight_path,
    },
    CommandSpec {
        id: "view.showBranchOnly",
        title: "仅显示分支",
        effect: Effect::View,
        params: &[opt("topic", ParamKind::Topic, "仅显示该分支，省略恢复全部")],
        run: |s, args| {
            let topic = topic(s, args, "topic")?;
            match topic {
                Some(k) => {
                    let idx = s
                        .doc()
                        .sheet_of(k)
                        .ok_or_else(|| CommandError::BadArgs("主题不在当前文档".into()))?;
                    let id = id_of(s, k);
                    s.view.branch = Some(k);
                    Ok(json!({"sheetIndex": idx, "topic": id}))
                }
                None => {
                    s.view.branch = None;
                    Ok(json!({"topic": null}))
                }
            }
        },
    },
    CommandSpec {
        id: "view.mindMap",
        title: "切换至导图视图，保持当前缩放",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.view.outliner = false;
            Ok(json!({"outliner":false,"zoom":s.zoom}))
        },
    },
    CommandSpec {
        id: "view.outliner",
        title: "进入大纲视图，传 enabled=false 可退出",
        effect: Effect::View,
        params: &[opt(
            "enabled",
            ParamKind::Bool,
            "默认进入大纲，false 返回画布",
        )],
        run: |s, args| {
            s.view.outliner = flag(args, "enabled").unwrap_or(true);
            Ok(json!({"outliner":s.view.outliner}))
        },
    },
    CommandSpec {
        id: "view.markerPanel",
        title: "显示或隐藏右侧标记面板，单选主题后可添加、替换或移除标记",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "marker")),
    },
    CommandSpec {
        id: "view.formatPanel.colorTheme",
        title: "显示或隐藏配色方案面板，保留选区。应用方案请用 map.background 的 palette 参数",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "colorTheme")),
    },
    CommandSpec {
        id: "view.formatPanel.map",
        title: "显示或隐藏当前画布的格式面板，不改变主题选区",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "map")),
    },
    CommandSpec {
        id: "view.formatPanel.style",
        title: "显示或隐藏右侧样式面板，未选主题时显示画布格式",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(format_panel(s, args, "style")),
    },
    CommandSpec {
        id: "view.navPanel.markers",
        title: "列出各画布标记和标签，返回类别、内容及所属主题；可切换导航面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let mut result = navigation(s, args, "markers");
            if s.view.navigation == Some("markers") {
                result["items"]=Value::Array(s.tag_rows().iter().map(|(page,topic,kind,value)|json!({"sheet":page,"topic":topic.id,"title":topic.title_str(),"kind":kind,"value":value})).collect());
            }
            Ok(result)
        },
    },
    CommandSpec {
        id: "view.navPanel.filter",
        title: "显示或隐藏过滤面板。面板里哪几栏收起来会记住",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt(
                "closed",
                ParamKind::Json,
                "收起来的几栏，数组：labels、markers、assignees、tasks、recent、saved、change",
            ),
        ],
        run: filter::panel,
    },
    CommandSpec {
        id: "view.navPanel.notes",
        title: "切换笔记导航，返回各画布匹配的主题与笔记，无纯文本时 content 为空",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt(
                "text",
                ParamKind::Text,
                "笔记正文包含的文字，忽略大小写。空串清除筛选，搜索时传 enabled=true",
            ),
        ],
        run: |s, args| {
            if let Some(filter) = text(args, "text") {
                s.view.note_filter = filter.to_owned();
            }
            let mut result = navigation(s, args, "notes");
            if s.view.navigation == Some("notes") {
                result["items"]=Value::Array(s.note_rows().iter().map(|r|json!({"sheet":r.sheet,"topic":r.topic.id,"title":r.topic.title_str(),"content":r.content})).collect());
            }
            Ok(result)
        },
    },
    CommandSpec {
        id: "view.navPanel.topic",
        title: "显示或隐藏当前画布的树形主题导航",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| Ok(navigation(s, args, "topic")),
    },
    CommandSpec {
        id: "file.newTab",
        title: "新建并激活未命名标签页，或指定 activateIndex 切换到已有页",
        effect: Effect::View,
        params: &[opt(
            "activateIndex",
            ParamKind::Index,
            "只激活已有标签页，不新建。序号从 0 开始，见 doc.stats 的 tabs",
        )],
        run: |s, args| {
            if let Some(i) = index(args, "activateIndex") {
                s.activate_tab(i)?;
            } else {
                s.add_tab();
            }
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "window.list",
        title: "列出窗口内所有文件的序号、名称和修改状态，可切换到指定文件",
        effect: Effect::View,
        params: &[opt(
            "activateIndex",
            ParamKind::Index,
            "激活的标签页序号，从 0 开始，省略则显示列表",
        )],
        run: |s, args| {
            if let Some(i) = index(args, "activateIndex") {
                s.activate_tab(i)?;
            }
            let files: Vec<Value> = s
                .tabs()
                .enumerate()
                .map(|(i, t)| {
                    let title: String = t
                        .path()
                        .and_then(|p| p.file_name())
                        .map_or("未命名".into(), |n| n.to_string_lossy().into());
                    json!({"index": i, "title": title, "dirty": t.is_dirty()})
                })
                .collect();
            Ok(json!({"active": s.tab_index(), "files": files}))
        },
    },
    CommandSpec {
        id: "window.prevTab",
        title: "切换到上一个标签页，首页回到末页，单页不变",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let count = s.tabs().count();
            let index = if s.tab_index() == 0 {
                count - 1
            } else {
                s.tab_index() - 1
            };
            s.activate_tab(index)?;
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "window.nextTab",
        title: "切换到下一个标签页，末页回到首页，单页不变",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let index = (s.tab_index() + 1) % s.tabs().count();
            s.activate_tab(index)?;
            Ok(tab_info(s))
        },
    },
    CommandSpec {
        id: "file.closeWindow",
        title: "关闭当前页（末页请求关闭窗口，无窗口保留末页，未保存的修改需用户确认）",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _args: &Args| -> Result<Value, CommandError> {
            let dirty = s.is_dirty();
            let closed = !dirty && s.confirm_close_tab();
            Ok(json!({
                "needsConfirmation": dirty,
                "tabClosed": closed,
                "windowCloseRequested": false,
                "active": s.tab_index()
            }))
        },
    },
    CommandSpec {
        id: "app.preferences",
        title: "显示当前设置，桌面打开设置",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            Ok(json!({
                "appearance": s.appearance(),
                "floatingToolbar": s.floating_toolbar_mode(),
                "defaultZoom": s.default_zoom(),
                "guideline": s.always_guideline(),
                "addTopicButton": s.add_topic_button(),
            }))
        },
    },
    CommandSpec {
        id: "tools.keyAssist",
        title: "打开快捷键助手，按页搜索清单中的 Mac 默认键位，connected 表示对应命令已接通",
        effect: Effect::View,
        params: &[
            opt("page", ParamKind::Text, "导图、大纲或演说，默认导图"),
            opt("query", ParamKind::Text, "搜索名称、命令或键位"),
        ],
        run: |_, args| {
            let page = match text(args, "page") {
                Some(p @ ("导图" | "大纲" | "演说")) => p,
                Some(other) => return Err(CommandError::BadArgs(format!("非法页: {other}"))),
                None => "导图",
            };
            let query = text(args, "query").unwrap_or("");
            let ql = query.to_lowercase();
            let mut items = Vec::new();
            for item in mm_catalog::items() {
                if item.shortcut.is_empty() {
                    continue;
                }
                let ip = if item.group == "大纲" {
                    "大纲"
                } else if item.group == "演说" {
                    "演说"
                } else {
                    "导图"
                };
                if ip != page {
                    continue;
                }
                if !ql.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        item.id, item.title, item.english, item.shortcut
                    )
                    .to_lowercase();
                    if !hay.contains(&ql) {
                        continue;
                    }
                }
                let connected = find(mm_catalog::command_for(item.id)).is_some();
                items.push(json!({"id": item.id, "title": item.title, "english": item.english, "shortcut": item.shortcut, "connected": connected}));
            }
            Ok(json!({"page": page, "query": query, "items": items}))
        },
    },
    CommandSpec {
        id: "app.checkForUpdates",
        title: "联网查询一次有没有新版本，返回版本号、更新说明和当前平台可验证的安装包信息",
        effect: Effect::Query,
        params: &[],
        run: updates::check,
    },
    CommandSpec {
        id: "app.installUpdate",
        title: "从官方发布页下载最新版本安装包，按 SHA256SUMS.txt 校验后在线升级（dryRun 仅下载校验）",
        effect: Effect::File,
        params: &[ParamSpec {
            name: "dryRun",
            kind: ParamKind::Bool,
            required: false,
            doc: "为 true 时只下载并校验安装包，不启动替换或安装程序",
        }],
        run: updates::install_cmd,
    },
    CommandSpec {
        id: "app.setDefaultApp",
        title: "把千枝登记为 .xmind 文件的打开程序（系统只许用户自己选时返回做法）",
        effect: Effect::File,
        params: &[],
        run: default_app::set_default_app,
    },
    CommandSpec {
        id: "app.about",
        title: "关于千枝 · Ramo，返回名称、版本、操作系统和处理器架构",
        effect: Effect::Query,
        params: &[],
        run: |_, _| {
            Ok(json!({
                "name": "千枝 · Ramo",
                "version": env!("CARGO_PKG_VERSION"),
                "displayVersion": crate::display_version(),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            }))
        },
    },
    CommandSpec {
        id: "app.quit",
        title: "请求退出连接的应用，有未保存的修改时由用户确认。无窗口时仅检查是否需要确认",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            Ok(
                json!({"needsConfirmation": s.tabs().any(Session::is_dirty), "quitRequested": false}),
            )
        },
    },
    CommandSpec {
        id: "window.zoom",
        title: "切换本进程编辑窗口最大化或还原，全部标签共享，导图比例不变",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let flag = flag(args, "enabled");
            s.view.maximized = flag.unwrap_or(!s.view.maximized);
            Ok(json!({"enabled": s.view.maximized}))
        },
    },
    CommandSpec {
        id: "window.bringAllFront",
        title: "恢复并前置本进程全部文件共用的编辑窗口，无窗口时仅更新内部状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(false);
            Ok(json!({"minimized": false, "tabs": s.tabs().count()}))
        },
    },
    CommandSpec {
        id: "window.minimizeAll",
        title: "最小化本进程全部文件共用的编辑窗口，返回标签数。无窗口时记录目标状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(true);
            Ok(json!({"minimized": true, "tabs": s.tabs().count()}))
        },
    },
    CommandSpec {
        id: "window.minimize",
        title: "最小化当前窗口，无窗口时仅记录目标状态",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            s.sync_minimized(true);
            Ok(json!({"minimized": s.view.minimized}))
        },
    },
    CommandSpec {
        id: "pitch.present",
        title: "按画布普通主题的先序快照启动全屏演说，enabled=false 结束演说",
        effect: Effect::View,
        params: &[SHEET, ENABLED],
        run: |s, args| {
            if flag(args, "enabled") == Some(false) {
                s.view.pitch = None;
                return Ok(json!({"enabled":false}));
            }
            Pitch::start(s, args, true)
        },
    },
    CommandSpec {
        id: "pitch.presentWindowed",
        title: "按画布普通主题的先序快照启动独立窗口演说",
        effect: Effect::View,
        params: &[SHEET],
        run: |s, args| Pitch::start(s, args, false),
    },
    CommandSpec {
        id: "pitch.next",
        title: "演说前进一页，末页停留",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            pitch.go(true);
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.prev",
        title: "演说后退一页，首页停留",
        effect: Effect::View,
        params: &[],
        run: |s: &mut Session, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            pitch.go(false);
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.exit",
        title: "退出演说",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let exited = s.view.pitch.take().is_some();
            Ok(json!({"exited": exited}))
        },
    },
    CommandSpec {
        id: "pitch.showShortcuts",
        title: "在演说窗口切换快捷键提示并返回按键列表",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            let enabled = flag(args, "enabled").unwrap_or(!pitch.shortcuts);
            pitch.shortcuts = enabled;
            Ok(json!({"enabled": pitch.shortcuts, "items": pitch_keys()}))
        },
    },
    CommandSpec {
        id: "pitch.skipBranch",
        title: "演说跳过当前主题及其后代，无后续分支时停留",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            let cur_depth = pitch.slides[pitch.index].depth;
            let start = pitch.index + 1;
            for i in start..pitch.slides.len() {
                if pitch.slides[i].depth <= cur_depth {
                    pitch.show(i);
                    break;
                }
            }
            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.backParent",
        title: "演说返回当前主题的父页，根页停留",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            if let Some(parent) = pitch.slides[pitch.index].parent {
                pitch.show(parent);
            }

            Ok(pitch.status())
        },
    },
    CommandSpec {
        id: "pitch.toggleAnimation",
        title: "切换本次演说的翻页淡入动效，默认关闭",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args| {
            let pitch = s
                .view
                .pitch
                .as_mut()
                .ok_or_else(|| CommandError::BadArgs("请先开始演说".into()))?;
            pitch.animation = flag(args, "enabled").unwrap_or(!pitch.animation);
            Ok(json!({"enabled": pitch.animation}))
        },
    },
    CommandSpec {
        id: "pitch.theme",
        title: "设置演说模式主题风格（auto/classic/minimal/dark/light/vibrant/academic）",
        effect: Effect::View,
        params: &[req("theme", ParamKind::Text, "主题名称")],
        run: pitch::theme,
    },
    CommandSpec {
        id: "pitch.aspectRatio",
        title: "设置演说模式画幅比例（auto/16:9/4:3/9:16/3:4/1:1）",
        effect: Effect::View,
        params: &[req("ratio", ParamKind::Text, "画幅比例")],
        run: pitch::aspect_ratio,
    },
    CommandSpec {
        id: "pitch.topicSlide",
        title: "控制指定非中心主题是否参与演说幻灯片生成，省略 enabled 则切换",
        effect: Effect::View,
        params: &[TOPIC, ENABLED],
        run: pitch::topic_slide,
    },
    CommandSpec {
        id: "pitch.imagePosition",
        title: "设置演说幻灯片图片位置（auto/left/right/top/bottom/background），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选主题 ID；省略时设默认图片位置",
            ),
            req("position", ParamKind::Text, "图片位置"),
        ],
        run: pitch::image_position,
    },
    CommandSpec {
        id: "pitch.listSlide",
        title: "设置演说列表页样式（auto/bullet/numbered/card/grid/timeline），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选主题 ID；省略时设默认列表样式",
            ),
            req("style", ParamKind::Text, "列表样式"),
        ],
        run: pitch::list_slide,
    },
    CommandSpec {
        id: "pitch.delivery",
        title: "设置演说展示节奏（allAtOnce 一次全出，byBranch 下级逐条出现，byTopic 每出一条先讲完它那一支）",
        effect: Effect::View,
        params: &[req("mode", ParamKind::Text, "展示节奏模式")],
        run: pitch::delivery,
    },
    CommandSpec {
        id: "pitch.layout",
        title: "设置演说页面布局（auto/title/split/list/gallery/focus），省略 topic 设全局默认",
        effect: Effect::View,
        params: &[
            opt("topic", ParamKind::Topic, "可选主题 ID；省略时设默认布局"),
            req("layout", ParamKind::Text, "页面布局"),
        ],
        run: pitch::layout,
    },
    CommandSpec {
        id: "pitch.slideLevels",
        title: "定主题自己那一页放几层下级：0 只有标题，1 是直接下级，2 再带上下一层；不给 levels 就恢复默认。跟着主题一起复制",
        effect: Effect::Edit,
        params: &[TOPIC, opt("levels", ParamKind::Index, "0 到 9")],
        run: pitch::slide_levels,
    },
    CommandSpec {
        id: "pitch.summarySlide",
        title: "开启或关闭演说结尾总结页，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: pitch::summary_slide,
    },
    CommandSpec {
        id: "pitch.branding",
        title: "演说页角落的落款文字；没填文字就不显示",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("text", ParamKind::Text, "自定义品牌文字，空字符串清除"),
        ],
        run: pitch::branding,
    },
    CommandSpec {
        id: "zen.toggle",
        title: "切换全屏专注编辑，退出时恢复原先的全屏状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let entering = flag(args, "enabled").unwrap_or(s.view.zen.is_none());
            if entering {
                if s.view.outliner || s.view.pitch.is_some() {
                    return Err(CommandError::BadArgs(
                        "大纲视图或演说期间不能进入专注模式".to_string(),
                    ));
                }
                if s.view.zen.is_none() {
                    s.view.zen = Some(s.view.full_screen);
                    s.view.focus.start();
                    s.view.full_screen = true;
                }
            } else if let Some(prev) = s.view.zen.take() {
                s.view.full_screen = prev;
                s.view.zen_keys = false;
                s.view.zen_popup = None;
                s.view.focus.stop();
            }
            Ok(json!({
                "enabled": s.view.zen.is_some(),
                "fullScreen": s.view.full_screen,
            }))
        },
    },
    CommandSpec {
        id: "zen.appearance",
        title: "专注外观",
        effect: Effect::View,
        params: &[ParamSpec {
            name: "style",
            kind: ParamKind::Text,
            required: true,
            doc: "专注模式外观风格：original / light / dark / white / black",
        }],
        run: |s, args| {
            let style = match text(args, "style") {
                Some(v) => v,
                None => return Err(CommandError::BadArgs(String::from("缺少 style 参数"))),
            };
            let matched: &'static str = match style {
                "original" => "original",
                "light" => "light",
                "dark" => "dark",
                "white" => "white",
                "black" => "black",
                _ => return Err(CommandError::BadArgs(format!("未知外观风格: {}", style))),
            };
            match s.view.zen {
                Some(_) => {
                    s.view.zen_style = matched;
                    Ok(json!({"style": matched}))
                }
                None => Err(CommandError::BadArgs(String::from("未进入专注模式"))),
            }
        },
    },
    CommandSpec {
        id: "zen.shortcuts",
        title: "显示或隐藏专注快捷键，items 返回动作和本平台键位",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            if s.view.zen.is_none() {
                return Err(CommandError::BadArgs("请先进入专注模式".into()));
            }
            let enabled = flag(args, "enabled").unwrap_or(!s.view.zen_keys);
            s.view.zen_keys = enabled;
            Ok(json!({"enabled": enabled, "items": zen_keys()}))
        },
    },
    CommandSpec {
        id: "zen.timer",
        title: "显示或隐藏计时器，返回本窗口今日专注秒数，隐藏时继续累计",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            if s.view.zen.is_none() {
                return Err(CommandError::BadArgs("请先进入专注模式".into()));
            }
            let enabled = flag(args, "enabled").unwrap_or(!s.view.zen_timer);
            s.view.zen_timer = enabled;
            Ok(json!({"enabled": enabled, "seconds": s.view.focus_seconds()}))
        },
    },
    CommandSpec {
        id: "zen.markerPopover",
        title: "在专注模式切换标记弹层，单选主题后可编辑标记",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| zen_popup(s, args, "marker"),
    },
    CommandSpec {
        id: "zen.stylePopover",
        title: "在专注模式切换样式弹层，单选主题后可编辑格式",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args: &Args| zen_popup(s, args, "style"),
    },
    CommandSpec {
        id: "view.fullScreen",
        title: "全屏视图：无窗口时仅记录目标状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.full_screen = flag(args, "enabled").unwrap_or(!s.view.full_screen);
            Ok(json!({"enabled": s.view.full_screen}))
        },
    },
    CommandSpec {
        id: "view.statusBar",
        title: "显示或隐藏状态栏",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.status_bar = flag(args, "enabled").unwrap_or(!s.view.status_bar);
            Ok(json!({"enabled":s.view.status_bar}))
        },
    },
    CommandSpec {
        id: "view.toolbarStyle",
        title: "设置当前窗口工具栏样式，切换标签页时保留",
        effect: Effect::View,
        params: &[ParamSpec {
            name: "style",
            kind: ParamKind::Text,
            required: true,
            doc: "工具栏样式：`icons`（仅图标）或 `iconsAndText`（图标加文字）",
        }],
        run: |s, args| {
            let style = match text(args, "style") {
                Some(v @ ("icons" | "iconsAndText")) => v,
                _ => {
                    return Err(CommandError::BadArgs(
                        "style 应为 icons 或 iconsAndText".into(),
                    ));
                }
            };
            s.toolbar_text = style == "iconsAndText";
            Ok(json!({ "style": style }))
        },
    },
    CommandSpec {
        id: "view.beginnerMode",
        title: "显示或隐藏当前标签页的快速入门提示，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.beginner_mode);
            s.view.beginner_mode = enabled;
            Ok(json!({"enabled": enabled}))
        },
    },
    CommandSpec {
        id: "view.tabBar",
        title: "显示或隐藏整个窗口的标签页栏，省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = match flag(args, "enabled") {
                Some(v) => v,
                None => !s.tab_bar_visible(),
            };
            s.tab_bar = Some(enabled);
            Ok(json!({ "enabled": enabled }))
        },
    },
    CommandSpec {
        id: "view.sheetBar",
        title: "显示或隐藏画布栏",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            s.view.sheet_bar = flag(args, "enabled").unwrap_or(!s.view.sheet_bar);
            Ok(json!({"enabled":s.view.sheet_bar}))
        },
    },
    CommandSpec {
        id: "view.fitMap",
        title: "适应画布或选中分支，缩放至 10%–400%。连接窗口时自动居中，无窗口时须给视口宽高",
        effect: Effect::View,
        params: &[
            SHEET,
            opt("topic", ParamKind::Topic, "只适应这支可见的内容"),
            opt("width", ParamKind::Index, "视口宽度（逻辑像素，须大于 80）"),
            opt(
                "height",
                ParamKind::Index,
                "视口高度（逻辑像素，须大于 80）",
            ),
            opt(
                "contentWidth",
                ParamKind::Index,
                "未缩放内容宽度，与 contentHeight 同传，省略时估算布局",
            ),
            opt(
                "contentHeight",
                ParamKind::Index,
                "未缩放内容高度（逻辑像素）",
            ),
        ],
        run: fit_map,
    },
    CommandSpec {
        id: "view.actualSize",
        title: "以视口中心为基准恢复到 100%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, 1.0)),
    },
    CommandSpec {
        id: "view.zoomScale",
        title: "按整数百分比设置当前视图缩放",
        effect: Effect::View,
        params: &[req(
            "percent",
            ParamKind::Index,
            "百分比 10 至 400，100 表示原始大小",
        )],
        run: |s, args| {
            let Some(percent @ 10..=400) = index(args, "percent") else {
                return Err(CommandError::BadArgs(
                    "缩放比例应在 10% 到 400% 之间".into(),
                ));
            };
            Ok(set_zoom(s, percent as f64 / 100.0))
        },
    },
    CommandSpec {
        id: "view.zoomOut",
        title: "以视口中心缩小至当前的 1/1.2，最低 10%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, s.zoom / 1.2)),
    },
    CommandSpec {
        id: "view.zoomIn",
        title: "以视口中心放大至当前的 1.2 倍，最高 400%",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(set_zoom(s, s.zoom * 1.2)),
    },
    CommandSpec {
        id: "file.new",
        title: "新建",
        effect: Effect::File,
        params: &[DISCARD],
        run: file_new,
    },
    CommandSpec {
        id: "file.open",
        title: "打开",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "文件路径"), DISCARD],
        run: file_open,
    },
    CommandSpec {
        id: "file.diskState",
        title: "查看原文件有没有在别处被改过：state 为 same、changed、missing 或 null（还没保存过）",
        effect: Effect::Query,
        params: &[],
        run: crate::auto_save::disk,
    },
    CommandSpec {
        id: "file.reload",
        title: "从磁盘重新载入当前文件，撤销记录会清空。有未保存的修改时要传 discardChanges:true",
        effect: Effect::File,
        params: &[DISCARD],
        run: crate::auto_save::reload,
    },
    CommandSpec {
        id: "file.openHome",
        title: "打开本地主页（本窗口本次运行，无窗口返回最近文件路径）",
        effect: Effect::View,
        params: &[],
        run: |s, _| Ok(json!({"paths": s.recent})),
    },
    CommandSpec {
        id: "home.recent",
        title: "最近文件列表，仅本窗口本次运行有效，无窗口时返回路径与栅格",
        effect: Effect::View,
        params: &[opt("grid", ParamKind::Bool, "栅格视图，默认列表")],
        run: |s, args| {
            let grid = args.get("grid").and_then(Value::as_bool).unwrap_or(false);
            Ok(json!({
                "paths": s.recent,
                "grid": grid,
            }))
        },
    },
    CommandSpec {
        id: "home.searchContent",
        title: "在所有导图里搜内容：标题、笔记、标签、网址。返回 hits（文件、画布、主题 ID、片段）、匹配总数 total、看过的文件数 files 和打不开的文件 unreadable",
        effect: Effect::View,
        params: &[
            req(
                "query",
                ParamKind::Text,
                "要找的文字，空格隔开的几个词要都出现，标题也认拼音首字母",
            ),
            opt(
                "folder",
                ParamKind::Path,
                "只在这个文件夹（含子文件夹）里找，默认找打开的、最近的文件和记住的文件夹",
            ),
            opt(
                "remember",
                ParamKind::Path,
                "记住这个文件夹，以后默认也找它，空串取消",
            ),
            opt("limit", ParamKind::Index, "最多返回多少处，默认 100"),
        ],
        run: library::search_content,
    },
    CommandSpec {
        id: "sync.clone",
        title: "把一个主题再放一份到别处并保持同步：以后改任何一份的内容或下级，别处都跟着变。样式和折叠各管各的",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "要放多份的主题，默认是刚拷贝的那个",
            ),
            req("parent", ParamKind::Topic, "放到哪个主题下面"),
        ],
        run: sync::clone,
    },
    CommandSpec {
        id: "sync.unlink",
        title: "让这一份同步主题不再跟随别处，内容留着",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: sync::unlink,
    },
    CommandSpec {
        id: "sync.places",
        title: "这个同步主题放在哪几处，返回 topics 和下一处 next",
        effect: Effect::Query,
        params: &[TOPIC],
        run: sync::places,
    },
    CommandSpec {
        id: "numbers.set",
        title: "给主题填花费和工时，上级自动显示合计",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::TopicSelection, "主题 ID，或一组 ID"),
            opt("cost", ParamKind::Number, "花费，可以是负数（收入）"),
            opt("hours", ParamKind::Number, "工时，单位小时"),
            opt("clear", ParamKind::Bool, "清掉这个主题填的数"),
        ],
        run: numbers::set,
    },
    CommandSpec {
        id: "numbers.display",
        title: "画布上显示不显示花费工时，用什么货币符号",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt("currency", ParamKind::Text, "货币符号，最多 5 个字，默认 ¥"),
        ],
        run: numbers::display,
    },
    CommandSpec {
        id: "numbers.report",
        title: "花费和工时汇总：每个主题自己的数和连下级的合计",
        effect: Effect::Query,
        params: &[SHEET],
        run: numbers::report,
    },
    CommandSpec {
        id: "fields.set",
        title: "给一个或一组主题新增、修改或删除一个自定义属性，同名不区分大小写",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::TopicSelection, "主题 ID 或一组 ID"),
            req("name", ParamKind::Text, "属性名，最多 128 个字"),
            opt(
                "value",
                ParamKind::Json,
                "文字或数字，日期用 YYYY-MM-DD，空串保留属性并清空其值",
            ),
            opt("remove", ParamKind::Bool, "删除该属性，不同时传 value"),
        ],
        run: properties::set,
    },
    CommandSpec {
        id: "fields.list",
        title: "查看主题的自定义属性、别名、画布显示设置和实际显示的内容",
        effect: Effect::Query,
        params: &[TOPIC],
        run: properties::list,
    },
    CommandSpec {
        id: "fields.display",
        title: "选择画布上要显示的属性，最多展示六个，默认隐藏空值",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("show", ParamKind::Json, "all、none 或要显示的属性名数组"),
            opt("empty", ParamKind::Bool, "同时显示未填的属性"),
        ],
        run: properties::display,
    },
    CommandSpec {
        id: "formula.alias",
        title: "设置公式引用时优先使用的主题别名，同一画布内唯一，改标题时不会改变",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("name", ParamKind::Text, "用 [别名] 引用，传空串清除别名"),
        ],
        run: properties::alias,
    },
    CommandSpec {
        id: "formula.trace",
        title: "列出给定主题公式引用的主题 ID（uses）及引用这个主题的公式所在的主题 ID（usedBy）",
        effect: Effect::Query,
        params: &[TOPIC],
        run: properties::trace,
    },
    CommandSpec {
        id: "fields.find",
        title: "按属性名和属性值查找当前画布的主题，匹配折叠分支，区分值的大小写",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt("name", ParamKind::Text, "只查这个属性，留空查全部"),
            opt(
                "query",
                ParamKind::Text,
                "属性值包含的文字，只按名字查可省略",
            ),
        ],
        run: properties::find,
    },
    CommandSpec {
        id: "fields.replace",
        title: "在指定画布上替换所有匹配的属性值，一次撤销。用 fields.find 预览",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("name", ParamKind::Text, "只改这个属性，留空查全部"),
            req("query", ParamKind::Text, "要替换的文字，区分大小写"),
            req("replace", ParamKind::Text, "替换成的文字，可为空"),
        ],
        run: properties::replace,
    },
    CommandSpec {
        id: "fields.names",
        title: "列出这张画布用到的属性名：几个主题在用、用过哪些值、规定的可选值，以及不在可选值里的有几处",
        effect: Effect::Query,
        params: &[SHEET],
        run: field_names::names,
    },
    CommandSpec {
        id: "fields.rename",
        title: "整张画布给属性改名或删掉这个属性，公式、显示设置、可选值和条件样式跟着改，一次撤销",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("name", ParamKind::Text, "现在的属性名"),
            opt("to", ParamKind::Text, "新的属性名"),
            opt("remove", ParamKind::Bool, "从所有主题上删掉这个属性"),
        ],
        run: field_names::rename,
    },
    CommandSpec {
        id: "fields.options",
        title: "规定一个属性只能填哪些值，不给就取消规定。早先填的不改，用 fields.names 查看",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("name", ParamKind::Text, "属性名"),
            opt("values", ParamKind::Json, "可选值数组，或一行一个的文字"),
        ],
        run: field_names::options,
    },
    CommandSpec {
        id: "formula.set",
        title: "主题里写公式，得数显示在主题下面，用到的数变了它跟着变。返回 value，算不出来返回 problem",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "expr",
                ParamKind::Text,
                "@数量 取本主题属性，[别名]@数量 取指定主题属性，[交货]@日期 + 7 表示延后七天，[名字] 取同画布主题的数（标题写成「单价：12」），合计() 平均() 最大() 最小() 个数() 不写参数时算子主题，花费、工时是含下级的合计，支持 + - * / % 括号和 round(数, 位数)；空的去掉公式",
            ),
        ],
        run: formula::set,
    },
    CommandSpec {
        id: "formula.list",
        title: "列出画布上的公式和得数",
        effect: Effect::Query,
        params: &[SHEET],
        run: formula::list,
    },
    CommandSpec {
        id: "bookmark.set",
        title: "给主题加书签、改书签名字或去掉。没给 on 时有就去掉、没有就加上",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("name", ParamKind::Text, "书签名字，默认用主题标题"),
            opt("on", ParamKind::Bool, "true 加上，false 去掉"),
        ],
        run: bookmark::set,
    },
    CommandSpec {
        id: "bookmark.bar",
        title: "显示或隐藏当前标签页的书签栏，不改文件",
        effect: Effect::View,
        params: &[ENABLED],
        run: bookmark::bar,
    },
    CommandSpec {
        id: "bookmark.move",
        title: "移动同一画布内的书签，不改变主题顺序",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "参照书签的主题 ID"),
            opt(
                "after",
                ParamKind::Bool,
                "true 放在参照书签后面，默认放在前面",
            ),
        ],
        run: bookmark::move_mark,
    },
    CommandSpec {
        id: "bookmark.setHome",
        title: "将画布位置和缩放存为主页视图，或清除主页",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("panX", ParamKind::Number, "相对窗口中心的水平偏移"),
            opt("panY", ParamKind::Number, "相对窗口中心的垂直偏移"),
            opt(
                "zoom",
                ParamKind::Number,
                "缩放比例 0.1 到 4。窗口内同时省略三个数值时取当前视图",
            ),
            opt("clear", ParamKind::Bool, "清除这张画布的主页视图"),
        ],
        run: bookmark::set_home,
    },
    CommandSpec {
        id: "bookmark.goHome",
        title: "回到这张画布的主页视图，返回平移量和缩放比例",
        effect: Effect::View,
        params: &[SHEET],
        run: bookmark::go_home,
    },
    CommandSpec {
        id: "bookmark.list",
        title: "列出整份导图的书签",
        effect: Effect::Query,
        params: &[],
        run: bookmark::list,
    },
    CommandSpec {
        id: "tools.duplicates",
        title: "找重复，默认保留有意义的符号。宽松匹配可忽略所有标点",
        effect: Effect::Query,
        params: &[SHEET, opt("loose", ParamKind::Bool, "忽略标点和符号")],
        run: duplicates::find,
    },
    CommandSpec {
        id: "topic.merge",
        title: "把几个主题并成一个：子主题搬过来，标签标记合在一起，线和链接改指留下的；笔记等冲突时原主题留作子主题，不丢内容",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "留下的主题"),
            req("others", ParamKind::Json, "要并进来的主题 ID 数组"),
        ],
        run: duplicates::merge,
    },
    CommandSpec {
        id: "home.tasks",
        title: "所有导图里没做完的待办和任务，按截止日期排，daysLeft 小于 0 是过期。别的文件只读已保存的内容",
        effect: Effect::Query,
        params: &[
            opt(
                "folder",
                ParamKind::Path,
                "只看这个文件夹（含子文件夹），默认看打开的、最近的文件和记住的文件夹",
            ),
            opt("done", ParamKind::Bool, "做完的也列出来"),
        ],
        run: tasks::all,
    },
    CommandSpec {
        id: "task.setDue",
        title: "改任务的截止日期；有开始日期时整段一起挪，时长不变",
        effect: Effect::Edit,
        params: &[TOPIC, req("date", ParamKind::Text, "日期，写成 2026-12-23")],
        run: tasks::set_due,
    },
    CommandSpec {
        id: "tools.compareMaps",
        title: "和另一份 .xmind 对比，列出只有对方有的、只有这边有的和改过的主题",
        effect: Effect::Query,
        params: &[req("path", ParamKind::Path, "另一份导图")],
        run: diff_maps::compare,
    },
    CommandSpec {
        id: "tools.takeChanges",
        title: "采用另一份导图里的几处改动：对方多的加进来，改过的照对方改，只有这边有的删掉",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, "另一份导图"),
            req("ids", ParamKind::Json, "tools.compareMaps 返回的 id 数组"),
            opt(
                "preview",
                ParamKind::Text,
                "对比结果的 preview，跨进程采用时必填；省略时使用本会话上次对比",
            ),
        ],
        run: diff_maps::take,
    },
    CommandSpec {
        id: "topic.sort",
        title: "给子主题排序：按标题（数字按大小、汉字按拼音）、优先级、进度、截止日期、花费、工时或主题多少",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "排它的子主题"),
            opt(
                "by",
                ParamKind::Text,
                "title（默认）、priority、progress、due、cost、hours 或 size；没填的排最后",
            ),
            opt("descending", ParamKind::Bool, "从大到小"),
            opt("deep", ParamKind::Bool, "下面每一级都排"),
        ],
        run: sort::run,
    },
    CommandSpec {
        id: "topic.splitToMap",
        title: "把一支拆成新的 .xmind 导图，原处留一个链接，两边能互相跳。撤销只还原这份导图，新文件留着",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "要拆出去的分支"),
            req("path", ParamKind::Path, "新导图的绝对路径"),
            OVERWRITE,
        ],
        run: branch::split,
    },
    CommandSpec {
        id: "branch.save",
        title: "常用分支：把一支存起来，以后在任何导图里一下就能加",
        effect: Effect::File,
        params: &[
            req("topic", ParamKind::Topic, "要存的分支"),
            opt("name", ParamKind::Text, "名字，默认用主题的标题"),
            OVERWRITE,
        ],
        run: branch::save,
    },
    CommandSpec {
        id: "branch.list",
        title: "常用分支：列出存着的",
        effect: Effect::Query,
        params: &[],
        run: branch::list,
    },
    CommandSpec {
        id: "branch.insert",
        title: "常用分支：加到主题下面",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "加到哪个主题下面"),
            req("name", ParamKind::Text, "常用分支的名字"),
        ],
        run: branch::insert,
    },
    CommandSpec {
        id: "branch.remove",
        title: "常用分支：删掉存着的一个，已经用在导图里的不受影响",
        effect: Effect::File,
        params: &[req("name", ParamKind::Text, "常用分支的名字")],
        run: branch::remove,
    },
    CommandSpec {
        id: "variant.add",
        title: "平行方案：把主题现在的下级留作一个方案，再开一个新的来改。导图里只显示当前方案",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "给哪个主题的下级做几版"),
            opt("name", ParamKind::Text, "新方案的名字，默认 A、B、C 往下排"),
            opt(
                "empty",
                ParamKind::Bool,
                "从空白开始；默认先拷一份现在的内容",
            ),
        ],
        run: variants::add,
    },
    CommandSpec {
        id: "variant.switch",
        title: "平行方案：换成另一个方案，现在的收起来，随时能换回",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "哪个主题下面的方案"),
            req("variant", ParamKind::Text, "方案的名字或 ID"),
            opt(
                "settle",
                ParamKind::Bool,
                "true 就用它了：画布上不再标方案，其余仍收着；false 取消选定",
            ),
        ],
        run: variants::switch,
    },
    CommandSpec {
        id: "variant.compare",
        title: "平行方案：并排比较各方案的主题数、花费、工时和内容，标出只有它才有的",
        effect: Effect::Query,
        params: &[req("topic", ParamKind::Topic, "哪个主题下面的方案")],
        run: variants::compare,
    },
    CommandSpec {
        id: "variant.rename",
        title: "平行方案：改名",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "哪个主题下面的方案"),
            req("variant", ParamKind::Text, "方案的名字或 ID"),
            req("name", ParamKind::Text, "新名字"),
        ],
        run: variants::rename,
    },
    CommandSpec {
        id: "variant.remove",
        title: "平行方案：扔掉一个收起来的方案",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "哪个主题下面的方案"),
            req(
                "variant",
                ParamKind::Text,
                "方案的名字或 ID，不能是正在用的",
            ),
        ],
        run: variants::remove,
    },
    CommandSpec {
        id: "decide.criterion",
        title: "帮我选：给一个主题加一条看重的标准，或改它的重要程度。它的子主题就是候选，总分最高的自动亮起",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "要做选择的主题，子主题是候选"),
            req(
                "criterion",
                ParamKind::Text,
                "标准的名字，如「价格」；已有就是改它",
            ),
            opt("weight", ParamKind::Number, "重要程度 0–10，新加时默认 5"),
            opt("rename", ParamKind::Text, "改成新的名字"),
            opt(
                "remove",
                ParamKind::Bool,
                "删掉这一条和各候选在这一条上的分数",
            ),
        ],
        run: decide::criterion,
    },
    CommandSpec {
        id: "decide.score",
        title: "帮我选：给一个候选在某条标准上打分",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "候选主题"),
            req("criterion", ParamKind::Text, "标准的名字"),
            opt(
                "score",
                ParamKind::Number,
                "0–5，越高越好（价格便宜就给高分）；不给或 null 是清掉",
            ),
        ],
        run: decide::score,
    },
    CommandSpec {
        id: "decide.report",
        title: "帮我选：排名、每项得分，以及哪一条的重要程度改到几结果就会换",
        effect: Effect::Query,
        params: &[req("topic", ParamKind::Topic, "要做选择的主题")],
        run: decide::report,
    },
    CommandSpec {
        id: "decide.clear",
        title: "帮我选：不选了，清掉标准和分数，候选主题不动",
        effect: Effect::Edit,
        params: &[req("topic", ParamKind::Topic, "要做选择的主题")],
        run: decide::clear,
    },
    CommandSpec {
        id: "rules.add",
        title: "加一条变样式规则：条件成立的主题自动变颜色、加粗、换形状、换线条或带上标记，不成立就变回来。从上到下，先对上的生效",
        effect: Effect::Edit,
        params: &[
            SHEET,
            WHEN,
            CONDITION_NAME,
            CONDITION_VALUE,
            CONDITION_NOT,
            CONDITION_IF,
            opt(
                "within",
                ParamKind::Topic,
                "只管这个主题和它的下级，不填就管整张画布",
            ),
            opt("fill", ParamKind::Text, "填充色 #RRGGBB"),
            opt(
                "textColor",
                ParamKind::Text,
                "文字颜色，默认按填充色挑看得清的",
            ),
            opt("borderColor", ParamKind::Text, "边框颜色"),
            opt("lineColor", ParamKind::Text, "分支线颜色"),
            opt("bold", ParamKind::Bool, "加粗"),
            opt("italic", ParamKind::Bool, "斜体"),
            opt("strike", ParamKind::Bool, "删除线"),
            opt(
                "shape",
                ParamKind::Text,
                "主题形状，取值和 style.set 的形状一样",
            ),
            opt("borderWidth", ParamKind::Number, "边框粗细，0 到 20"),
            opt(
                "borderPattern",
                ParamKind::Text,
                "边框线型：solid、dash、dot 等",
            ),
            opt("lineWidth", ParamKind::Number, "分支线粗细，0 到 20"),
            opt(
                "linePattern",
                ParamKind::Text,
                "分支线线型：solid、dash、dot 等",
            ),
            opt("marker", ParamKind::Text, "多画一个标记，填标记 ID"),
            opt("index", ParamKind::Index, "插到第几条，从 0 开始，默认最后"),
        ],
        run: numbers::add_rule,
    },
    CommandSpec {
        id: "rules.remove",
        title: "删掉变样式规则",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "index",
                ParamKind::Index,
                "删第几条，从 0 开始，省略则全部删掉",
            ),
        ],
        run: numbers::remove_rule,
    },
    CommandSpec {
        id: "rules.list",
        title: "列出变样式规则，和每条现在对上了哪些主题",
        effect: Effect::Query,
        params: &[SHEET],
        run: numbers::list_rules,
    },
    CommandSpec {
        id: "kanban.open",
        title: "打开或关闭看板：把画布上的任务按状态、优先级、标签或标记分列，返回各列的卡片",
        effect: Effect::View,
        params: &[
            SHEET,
            ENABLED,
            opt(
                "by",
                ParamKind::Text,
                "分列方式：status 状态、priority 优先级、label 标签、marker 标记，默认沿用上次或 status",
            ),
        ],
        run: kanban::open,
    },
    CommandSpec {
        id: "kanban.move",
        title: "把任务移到看板的另一列，也就是改它的状态、优先级、标签或标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "column",
                ParamKind::Text,
                "状态 todo/doing/done/cancelled，优先级 1-9 或 none，标签名，或标记的 ID",
            ),
            opt(
                "by",
                ParamKind::Text,
                "status/priority/label/marker，默认当前看板的分列方式",
            ),
            opt(
                "from",
                ParamKind::Text,
                "按标签或标记分列时，原来那一列的标签或标记，会被换掉",
            ),
        ],
        run: kanban::shift,
    },
    CommandSpec {
        id: "kanban.add",
        title: "在看板的一列里加一个任务，默认挂在中心主题下面",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("title", ParamKind::Text, "任务名称"),
            opt("column", ParamKind::Text, "放进哪一列，写法同 kanban.move"),
            opt("by", ParamKind::Text, "status/priority/label/marker"),
            opt("parent", ParamKind::Topic, "挂在哪个主题下面"),
        ],
        run: kanban::add,
    },
    CommandSpec {
        id: "edit.spellCheck",
        title: "用系统词典查拼写：查一段文字、一个主题或整张画布的标题和笔记，返回拼错的词；available 为 false 表示这台电脑没有词典",
        effect: Effect::Query,
        params: &[
            opt("topic", ParamKind::Topic, "只查这个主题"),
            SHEET,
            opt("text", ParamKind::Text, "只查这段文字"),
        ],
        run: spelling::check,
    },
    CommandSpec {
        id: "edit.learnWord",
        title: "记住一个词，以后不算拼错",
        effect: Effect::View,
        params: &[
            req("word", ParamKind::Text, "要记住的词"),
            opt("forget", ParamKind::Bool, "true 表示忘掉它"),
        ],
        run: spelling::learn,
    },
    CommandSpec {
        id: "edit.fixSpelling",
        title: "把主题标题里拼错的词换成对的",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("word", ParamKind::Text, "拼错的词"),
            req("with", ParamKind::Text, "换成什么"),
        ],
        run: spelling::fix,
    },
    CommandSpec {
        id: "home.quickNote",
        title: "把一段话记进快速记录本（单独一份导图，按日期分组，一行一个主题），不改正在编辑的导图",
        effect: Effect::File,
        params: &[
            req("text", ParamKind::Text, "要记的内容，一行一个主题"),
            opt(
                "path",
                ParamKind::Path,
                "记录本放在哪，会记住；默认在「文稿」文件夹",
            ),
        ],
        run: quick_note::quick_note,
    },
    CommandSpec {
        id: "pref.quickHotkey",
        title: "开关全局快捷键：千枝在后台时也能叫出快速记录小窗（macOS ⌃⌥N，Windows Ctrl+Alt+空格），默认关",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_quick_hotkey,
    },
    CommandSpec {
        id: "review.start",
        title: "开始复习：遮住下级主题的字，一个个回想。返回进度",
        effect: Effect::View,
        params: &[
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "只复习这个主题下面的，默认整张画布",
            ),
            opt("missedOnly", ParamKind::Bool, "只重来上一轮没记住的"),
            opt(
                "spaced",
                ParamKind::Bool,
                "间隔复习：只看没练过或已到期的，评分后将复习日记入本机偏好",
            ),
        ],
        run: review::start,
    },
    CommandSpec {
        id: "review.reveal",
        title: "复习时揭开答案",
        effect: Effect::View,
        params: &[opt(
            "topic",
            ParamKind::Topic,
            "揭开哪个主题，默认正在想的那个",
        )],
        run: review::reveal,
    },
    CommandSpec {
        id: "review.grade",
        title: "复习时记下这个主题有没有记住，并到下一个",
        effect: Effect::View,
        params: &[req(
            "remembered",
            ParamKind::Bool,
            "true 记住了，false 没记住",
        )],
        run: review::grade,
    },
    CommandSpec {
        id: "review.stop",
        title: "结束复习，恢复显示全部文字",
        effect: Effect::View,
        params: &[],
        run: review::stop,
    },
    CommandSpec {
        id: "home.maps",
        title: "主页「我的导图」：钉住的常用导图在前，最近打开的在后。missing 是文件已经不在原处，modified 是修改时间（Unix 秒）",
        effect: Effect::Query,
        params: &[],
        run: home_maps::list,
    },
    CommandSpec {
        id: "home.pin",
        title: "把一份导图钉在主页「我的导图」里，或取下来。不动文件本身",
        effect: Effect::View,
        params: &[
            opt("path", ParamKind::Path, "导图文件，默认当前这份"),
            opt("enabled", ParamKind::Bool, "钉住还是取下，不填则切换"),
        ],
        run: home_maps::pin,
    },
    CommandSpec {
        id: "home.search",
        title: "按文件名或所在文件夹名搜索本窗口最近记录，返回 paths 和 folders",
        effect: Effect::View,
        params: &[opt("query", ParamKind::Text, "忽略大小写，空列全部文件")],
        run: |s, args| {
            let input = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let query = input.trim().to_lowercase();
            let mut paths: Vec<String> = Vec::new();
            let mut folders: Vec<&str> = Vec::new();
            for entry in &s.recent {
                let p = Path::new(entry);
                let file_name = p
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                let parent = p.parent().and_then(|d| d.to_str()).unwrap_or_default();
                let dir_name = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|f| f.to_str())
                    .unwrap_or_default()
                    .to_lowercase();
                if query.is_empty() || file_name.contains(&query) || dir_name.contains(&query) {
                    paths.push(entry.clone());
                }
                if !query.is_empty() && dir_name.contains(&query) && !folders.contains(&parent) {
                    folders.push(parent);
                }
            }
            Ok(json!({"paths": paths, "folders": folders, "query": input}))
        },
    },
    CommandSpec {
        id: "file.convertLegacy",
        title: "把当前的旧版 XML 文件转成可编辑副本，在新标签页打开；原文件不变",
        effect: Effect::File,
        params: &[],
        run: |s, _args| {
            if s.generation() != crate::Generation::LegacyXml {
                return Err(CommandError::BadArgs("当前文件不是旧版 XML 格式".into()));
            }
            let skipped = s.open_legacy_copy()?;
            let mut stats = doc_stats(s, &Args::new())?;
            if let Some(stats) = stats.as_object_mut() {
                stats.insert("skipped".into(), json!(skipped));
                stats.insert("suggestedName".into(), json!(s.suggested_name()));
            }
            Ok(stats)
        },
    },
    CommandSpec {
        id: "file.legacyWarning",
        title: "查询是否为旧版 XML 并返回兼容警告",
        effect: Effect::Query,
        params: &[],
        run: |s, _args| {
            if s.generation() == crate::Generation::LegacyXml {
                Ok(json!({
                    "legacy": true,
                    "warning": "旧版 XML 文件只能查看和原样另存。可以转换成新版格式的副本来编辑，旧版 8 可能打不开这个副本。"
                }))
            } else {
                Ok(json!({
                    "legacy": false,
                    "warning": null
                }))
            }
        },
    },
    CommandSpec {
        id: "home.openFolder",
        title: "最近文件位置，无窗口时仅返回绝对 path 与 folder，桌面显示位置",
        effect: Effect::View,
        params: &[req("path", ParamKind::Path, "本窗口最近文件原路径")],
        run: |s, args| {
            let raw = text(args, "path").unwrap_or_default();
            let matched = s
                .recent
                .iter()
                .find(|r| r.as_str() == raw)
                .ok_or_else(|| CommandError::BadArgs(format!("路径不在最近记录中，{raw}")))?;
            let abs = std::path::absolute(matched)?;
            if !abs.is_file() {
                return Err(CommandError::BadArgs(format!(
                    "不是文件，{}",
                    abs.display()
                )));
            }
            let folder = abs
                .parent()
                .ok_or_else(|| CommandError::BadArgs(format!("无父目录，{}", abs.display())))?;
            let folder_str = folder.to_str().ok_or_else(|| {
                CommandError::BadArgs(format!("父路径非 UTF-8，{}", folder.display()))
            })?;
            let absolute = abs
                .to_str()
                .ok_or_else(|| CommandError::BadArgs("文件路径无法显示".into()))?;
            Ok(json!({"path": absolute, "folder": folder_str}))
        },
    },
    CommandSpec {
        id: "file.openRecent",
        title: "最近打开文件列表（支持跨重启持久化与失效路径检测清理，最新优先）",
        effect: Effect::Query,
        params: &[
            opt(
                "pruneMissing",
                ParamKind::Bool,
                "true 时自动清理磁盘已不存在的失效路径",
            ),
            opt("storeDir", ParamKind::Path, "可选持久化目录"),
        ],
        run: |s, args| {
            let explicit = text(args, "storeDir");
            let mut list = s.load_persisted_recent(explicit);
            let prune = flag(args, "pruneMissing") == Some(true);
            let mut pruned = 0usize;
            if prune {
                let before = list.len();
                list.retain(|p| Path::new(p).exists());
                pruned = before.saturating_sub(list.len());
                s.recent = list.clone();
                if let Some(dir) = explicit
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(std::path::PathBuf::from)
                    .or_else(|| crate::cloud_store::persistent_store_dir(s))
                {
                    let _ = std::fs::create_dir_all(&dir);
                    if let Ok(bytes) = serde_json::to_vec_pretty(&s.recent) {
                        let _ = store::write_atomic(&dir.join("recent.json"), &bytes);
                    }
                }
            }
            let entries: Vec<Value> = list
                .iter()
                .map(|p| json!({ "path": p, "exists": Path::new(p).exists() }))
                .collect();
            let missing_count = entries
                .iter()
                .filter(|e| e.get("exists").and_then(Value::as_bool) == Some(false))
                .count();
            Ok(json!({
                "paths": list,
                "entries": entries,
                "missingCount": missing_count,
                "prunedCount": pruned,
            }))
        },
    },
    CommandSpec {
        id: "file.clearRecent",
        title: "清空最近打开列表不删文件（同步清空持久化记录）",
        effect: Effect::View,
        params: &[],
        run: |s, _| {
            let n = s.recent.len();
            s.recent.clear();
            s.persist_recent_if_configured();
            Ok(json!({"cleared": n}))
        },
    },
    CommandSpec {
        id: "file.save",
        title: "保存",
        effect: Effect::File,
        params: &[],
        run: file_save,
    },
    CommandSpec {
        id: "file.saveAll",
        title: "保存全部标签页：各存各的，逐份列出已保存、没存成和还没有保存位置的",
        effect: Effect::File,
        params: &[],
        run: tabs::save_all,
    },
    CommandSpec {
        id: "file.reopenClosed",
        title: "重新打开最近关闭的标签页；没保存就关掉的，内容也还在（本次运行期间）",
        effect: Effect::File,
        params: &[
            opt("list", ParamKind::Bool, "只列出刚关闭的有哪些，不打开"),
            opt(
                "index",
                ParamKind::Index,
                "打开第几个，0 是最近关闭的（默认）",
            ),
        ],
        run: tabs::reopen_closed,
    },
    CommandSpec {
        id: "file.reveal",
        title: "当前文件所在的文件夹；窗口版会在文件管理器里打开它",
        effect: Effect::Query,
        params: &[],
        run: tabs::reveal,
    },
    CommandSpec {
        id: "file.saveAs",
        title: "另存为",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), OVERWRITE],
        run: file_save_as,
    },
    CommandSpec {
        id: "file.saveSheetAs",
        title: "画布另存为：把指定单张画布存成新的 .xmind 文件，保留该画布结构与包内资源，不改变当前文档",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xmind 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: file_save_sheet_as,
    },
    CommandSpec {
        id: "file.properties",
        title: "读取文件属性：路径、大小、创建与修改时间、包内作者/创建者、画布数、主题数、字数和字符数",
        effect: Effect::Query,
        params: &[],
        run: file_properties,
    },
    CommandSpec {
        id: "export.saveAttachment",
        title: "把指定主题的包内附件原样另存到本地，不下载外链，不改变导图",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，包含文件名"),
            OVERWRITE,
        ],
        run: resources::save_attachment,
    },
    CommandSpec {
        id: "image.preview",
        title: "预览包内 PNG/JPEG（最多 8 MiB）或静态 SVG（最多 2 MiB，转 PNG），返回 entry 和 dataUrl，窗口解码最大 4096×4096，不加载外链或公式",
        effect: Effect::Query,
        params: &[TOPIC],
        run: resources::preview,
    },
    CommandSpec {
        id: "export.saveTopicImage",
        title: "将指定主题的包内原图另存到本地，保留原格式，不下载外链，不导出公式预览",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，扩展名应与原图相同"),
            OVERWRITE,
        ],
        run: resources::save_topic_image,
    },
    CommandSpec {
        id: "export.saveEquation",
        title: "将指定主题的包内方程渲染图（isMathJaxImage）原样另存到本地，不下载外链，不导出普通图片",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，扩展名应与原图相同"),
            OVERWRITE,
        ],
        run: resources::save_equation,
    },
    CommandSpec {
        id: "export.saveAudio",
        title: "将指定主题的包内语音备注（org.xmind.ui.audionotes）原样另存到本地，不下载外链，不改变导图",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径，包含文件名"),
            OVERWRITE,
        ],
        run: resources::save_audio,
    },
    CommandSpec {
        id: "export.image.scale",
        title: "设置当前文档图片导出的缩放",
        effect: Effect::View,
        params: &[req(
            "scale",
            ParamKind::Index,
            "倍数 1、2、3，默认 1，应用于 PNG 与 JPEG",
        )],
        run: raster::scale,
    },
    CommandSpec {
        id: "export.image.aspectRatio",
        title: "设置当前文档图片导出的长宽比",
        effect: Effect::View,
        params: &[req(
            "aspectRatio",
            ParamKind::Text,
            "auto、1:1、4:3、16:9、3:4 或 9:16，默认 auto",
        )],
        run: raster::aspect,
    },
    CommandSpec {
        id: "export.image.frame",
        title: "设置当前文档图片导出的画框边距",
        effect: Effect::View,
        params: &[req(
            "frame",
            ParamKind::Text,
            "none、small、medium、large 对应每边 0、16、32、64 像素（缩放前），默认 medium",
        )],
        run: raster::frame,
    },
    CommandSpec {
        id: "export.image.background",
        title: "设置当前文档图片导出的背景色",
        effect: Effect::View,
        params: &[req(
            "background",
            ParamKind::Text,
            "使用 #RRGGBB 指定颜色或 auto 跟随画布，默认 auto",
        )],
        run: raster::background,
    },
    CommandSpec {
        id: "export.image.transparent",
        title: "设置当前文档图片导出的透明背景",
        effect: Effect::View,
        params: &[req(
            "transparent",
            ParamKind::Bool,
            "true 隐去 PNG 背景，false 恢复原色（默认），JPEG 仍使用背景色",
        )],
        run: raster::transparent,
    },
    CommandSpec {
        id: "export.image.radius",
        title: "设置图片导出圆角",
        effect: Effect::View,
        params: &[req(
            "radius",
            ParamKind::Index,
            "半径 0 到 128 像素，默认 0。随缩放变化，PNG 角外透明，JPEG 角外白色",
        )],
        run: raster::radius,
    },
    CommandSpec {
        id: "export.image.shadow",
        title: "设置图片导出阴影",
        effect: Effect::View,
        params: &[req(
            "shadow",
            ParamKind::Bool,
            "true 添加向下投影，四边各留 12 像素并随倍率缩放，默认 false",
        )],
        run: raster::shadow,
    },
    CommandSpec {
        id: "export.image.date",
        title: "设置图片导出日期",
        effect: Effect::View,
        params: &[req(
            "date",
            ParamKind::Bool,
            "true 在底部标注导出当天的本地日期 YYYY-MM-DD，默认 false",
        )],
        run: raster::date,
    },
    CommandSpec {
        id: "export.png",
        title: "导出为 PNG：范围由 export.image.content 决定（当前画布/全部画布/选中分支），关系线、外框、概要、标注、编号、画布水印与署名一并渲染",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .png 图片路径；全部画布导出时以此为命名模板",
            ),
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "branch 范围下要导出的分支主题（缺省导出整张当前画布）",
            ),
            OVERWRITE,
        ],
        run: raster::export_png,
    },
    CommandSpec {
        id: "export.jpeg",
        title: "导出为 JPEG：范围由 export.image.content 决定（当前画布/全部画布/选中分支），关系线、外框、概要、标注、编号、画布水印与署名一并渲染",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .jpeg 图片路径；全部画布导出时以此为命名模板",
            ),
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "branch 范围下要导出的分支主题（缺省导出整张当前画布）",
            ),
            OVERWRITE,
        ],
        run: raster::export_jpeg,
    },
    CommandSpec {
        id: "export.pdf",
        title: "导出为 PDF：content 选导图（map，默认）、大纲（outline）或演说（pitch）",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            opt(
                "content",
                ParamKind::Text,
                "map 导图（默认）、outline 大纲、pitch 演说三种内容",
            ),
            opt(
                "attachments",
                ParamKind::Bool,
                "true 把这些画布里存进导图的附件一起装进 PDF，在阅读器的附件栏里取出",
            ),
            opt(
                "fonts",
                ParamKind::Text,
                "embed 嵌入字体，文字能选中和搜索（默认）；outline 文字画成轮廓，不能选中，换任何软件看都一样",
            ),
            SHEET,
            OVERWRITE,
        ],
        run: pdf::export_pdf,
    },
    CommandSpec {
        id: "export.pdf.background",
        title: "设置 PDF 导出是否包含画布背景色，false 时使用白底",
        effect: Effect::View,
        params: &[req(
            "enabled",
            ParamKind::Bool,
            "true 画出画布背景色（默认），false 使用白底",
        )],
        run: pdf::background,
    },
    CommandSpec {
        id: "export.pdf.scope",
        title: "设置 PDF 导出的画布范围（current 当前画布 / all 全部画布）和尺寸倍数（1 或 2）",
        effect: Effect::View,
        params: &[
            opt(
                "scope",
                ParamKind::Text,
                "current 只导当前画布（默认），all 导当前文件全部画布",
            ),
            opt("scale", ParamKind::Index, "页面倍数：1（默认）或 2"),
        ],
        run: pdf::scope,
    },
    CommandSpec {
        id: "export.word",
        title: "导出为 Word（.docx）：普通子主题按深度缩进，纯文本备注另起一段",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .docx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_word,
    },
    CommandSpec {
        id: "export.excel",
        title: "导出为 Excel（.xlsx）：A 列深度、B 列标题、C 列纯文本备注",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xlsx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_excel,
    },
    CommandSpec {
        id: "export.powerpoint",
        title: "导出演说为 PowerPoint（.pptx）：每个普通子主题一页，标题为主题",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pptx 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: office::export_powerpoint,
    },
    CommandSpec {
        id: "file.export.svg",
        title: "导出 SVG：关系线、外框、概要、标注、编号与画布水印一并渲染；画不出的对象条数见 skipped* 字段",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "保存位置"),
            SHEET,
            OVERWRITE,
            opt(
                "outlineText",
                ParamKind::Bool,
                "将文字转为轮廓，不再能框选文字，默认保留文字",
            ),
        ],
        run: file_export_svg,
    },
    CommandSpec {
        id: "export.webPage",
        title: "导出为单个网页文件（.html）：能展开折叠、搜索、缩放，用任何浏览器离线打开",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "保存位置"),
            SHEET,
            opt(
                "scope",
                ParamKind::Text,
                "allSheets 全部画布（默认）或 currentSheet 当前画布",
            ),
            opt("includeNotes", ParamKind::Bool, "带上笔记，默认带"),
            OVERWRITE,
        ],
        run: web_page::export,
    },
    CommandSpec {
        id: "export.embedCode",
        title: "给出一段嵌入代码，贴进任何网页就能看这份导图：给网址就引用它，不给就把整份导图写在代码里",
        effect: Effect::View,
        params: &[
            opt("url", ParamKind::Text, "导出的网页放到网上以后的地址"),
            SHEET,
            opt(
                "scope",
                ParamKind::Text,
                "allSheets 全部画布（默认）或 currentSheet 当前画布",
            ),
            opt("includeNotes", ParamKind::Bool, "带上笔记，默认带"),
            opt("height", ParamKind::Number, "高度（像素），默认 600"),
        ],
        run: web_page::embed,
    },
    CommandSpec {
        id: "export.growth",
        title: "导出生长回放：导图从中心主题一枝一枝长出来，录成视频（.mp4）或动图（.gif），不改导图",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "保存位置，以 .mp4 或 .gif 结尾"),
            opt(
                "topic",
                ParamKind::Topic,
                "只录这个主题和它的下级；不给就录整张画布",
            ),
            SHEET,
            opt(
                "seconds",
                ParamKind::Index,
                "总时长 2–180 秒；不给就按主题多少定，6–60 秒",
            ),
            opt(
                "aspect",
                ParamKind::Text,
                "画幅：16:9 横屏（默认）、9:16 竖屏、1:1 方形",
            ),
            opt(
                "fps",
                ParamKind::Index,
                "每秒几帧：视频 5–60，默认 30；动图 5–25，默认 10",
            ),
            OVERWRITE,
        ],
        run: growth::export,
    },
    CommandSpec {
        id: "export.markdown",
        title: "导出 Markdown",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_markdown,
    },
    CommandSpec {
        id: "export.mermaid",
        title: "导出 Mermaid mindmap（普通主题、仅标题与层级）",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_mermaid,
    },
    CommandSpec {
        id: "export.csv",
        title: "导出 CSV（普通主题的标题、层级和纯文本备注）",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_csv,
    },
    CommandSpec {
        id: "export.org",
        title: "导出 Org 模式（普通主题的标题、层级和纯文本备注）",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_org,
    },
    CommandSpec {
        id: "export.plain",
        title: "导出纯文本（普通主题的标题、层级和纯文本备注）",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_plain,
    },
    CommandSpec {
        id: "export.opml",
        title: "导出 OPML",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: transfer::export_opml,
    },
    CommandSpec {
        id: "export.textBundle",
        title: "导出为 TextBundle（.textbundle 目录或 .textpack 压缩包）：text.md 为 Markdown 导出文本",
        effect: Effect::File,
        params: &[
            req(
                "path",
                ParamKind::Path,
                "输出 .textbundle 目录或 .textpack 文件",
            ),
            SHEET,
            OVERWRITE,
        ],
        run: transfer::export_textbundle,
    },
    CommandSpec {
        id: "export.taskExcel",
        title: "导出任务到 Excel（.xlsx）：每行一个带 task 扩展的主题（状态、进度、优先级、开始、截止、时长、负责人）",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xlsx 文件路径"),
            OVERWRITE,
        ],
        run: office::export_task_excel,
    },
    CommandSpec {
        id: "export.taskCalendar",
        title: "导出任务到日历（.ics）：每个带 task 扩展的主题生成一个 RFC 5545 VTODO 条目",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .ics 文件路径"),
            OVERWRITE,
        ],
        run: office::export_task_calendar,
    },
    CommandSpec {
        id: "file.previewMarkdown",
        title: "从本地 Markdown 文件生成 PNG 预览，不改当前导图。窗口在外部保存后自动刷新",
        effect: Effect::File,
        params: &[req(
            "path",
            ParamKind::Path,
            "本地 .md 或 .markdown 文件路径",
        )],
        run: transfer::preview_markdown,
    },
    CommandSpec {
        id: "import.markdown",
        title: "导入 Markdown",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_markdown,
    },
    CommandSpec {
        id: "import.folderTree",
        title: "把文件夹的目录结构导入到新画布。只读名称，不读文件内容，忽略点开头的项和符号链接，最多一万项",
        effect: Effect::Edit,
        params: &[req("path", ParamKind::Path, "本地文件夹路径")],
        run: sources::folder,
    },
    CommandSpec {
        id: "import.bookmarks",
        title: "把浏览器导出的书签 HTML 导入到新画布，保留文件夹和网页链接，不访问网址",
        effect: Effect::Edit,
        params: &[req(
            "path",
            ParamKind::Path,
            "浏览器导出的 UTF-8 HTML 书签文件",
        )],
        run: sources::bookmarks,
    },
    CommandSpec {
        id: "import.csv",
        title: "导入 CSV 表格为新画布：一行一个主题，认得的列成为标题、备注、标签、负责人、日期、进度等，其余成为自定义属性",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, "CSV 文件，和 text 二选一"),
            opt("text", ParamKind::Text, "CSV 内容本身，和 path 二选一"),
            opt("title", ParamKind::Text, "新画布的名称，默认取文件名"),
            opt("header", ParamKind::Bool, HEADER_DOC),
            opt("columns", ParamKind::Json, COLUMNS_DOC),
            opt("preview", ParamKind::Bool, PREVIEW_DOC),
        ],
        run: table_import::import_csv,
    },
    CommandSpec {
        id: "import.excel",
        title: "导入 Excel（.xlsx）的一张工作表为新画布：一行一个主题，认得的列成为标题、备注、标签、负责人、日期、进度等，其余成为自定义属性",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, ".xlsx 或 .xlsm 文件"),
            opt(
                "worksheet",
                ParamKind::Json,
                "工作表的名字，或从 1 开始的序号，默认第一张",
            ),
            opt(
                "title",
                ParamKind::Text,
                "新画布的名称，默认取工作表名或文件名",
            ),
            opt("header", ParamKind::Bool, HEADER_DOC),
            opt("columns", ParamKind::Json, COLUMNS_DOC),
            opt("preview", ParamKind::Bool, PREVIEW_DOC),
        ],
        run: table_import::import_excel,
    },
    CommandSpec {
        id: "import.mermaid",
        title: "导入 Mermaid mindmap（普通主题、仅标题与层级）",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_mermaid,
    },
    CommandSpec {
        id: "import.opml",
        title: "导入 OPML",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_opml,
    },
    CommandSpec {
        id: "import.freeMind",
        title: "导入 FreeMind",
        effect: Effect::Edit,
        params: IMPORT_PARAMS,
        run: transfer::import_freemind,
    },
    CommandSpec {
        id: "edit.undo",
        title: "撤销",
        effect: Effect::History,
        params: &[],
        run: edit_undo,
    },
    CommandSpec {
        id: "edit.redo",
        title: "重做",
        effect: Effect::History,
        params: &[],
        run: edit_redo,
    },
    CommandSpec {
        id: "edit.goToCentral",
        title: "定位并选中画布的中心主题，返回 sheetIndex 和 rootTopic。连接窗口时默认当前画布",
        effect: Effect::Query,
        params: &[SHEET],
        run: go_to_central,
    },
    CommandSpec {
        id: "edit.findReplace",
        title: "按画布和大纲顺序替换文字，返回命中次数 count 和实际替换次数 replaced。匹配到受保护的富文本时整批拒绝",
        effect: Effect::Edit,
        params: &[
            SEARCH_TEXT,
            req(
                "replacement",
                ParamKind::Text,
                "替换成的文字，可为空。查找文字不能为空",
            ),
            MATCH_CASE,
            opt(
                "ignoreAccents",
                ParamKind::Bool,
                "忽略拉丁字母重音和组合音标",
            ),
            opt(
                "ignoreCjkSpaces",
                ParamKind::Bool,
                "忽略汉字、假名和谚文之间的空白",
            ),
            opt("wholeWord", ParamKind::Bool, "按整词匹配，排除单词的一部分"),
            opt(
                "branch",
                ParamKind::Topic,
                "只搜索此主题和全部下级，包括折叠的下级",
            ),
            opt("unfinished", ParamKind::Bool, "只搜索未完成且未取消的任务"),
            opt(
                "preserveStyles",
                ParamKind::Bool,
                "允许在有局部格式的标题中替换，替换文字沿用命中首字的格式和链接，富文本笔记仍受保护",
            ),
            EXACT,
            NOTES,
            opt(
                "occurrence",
                ParamKind::Index,
                "替换第几处，从 0 开始，默认第一处。可先用相同条件的 doc.search 定位。返回的 nextOccurrence 从插入文字末尾继续，超出范围时可回到 0",
            ),
            opt(
                "all",
                ParamKind::Bool,
                "替换全部不重叠的匹配，一步撤销。不能同时指定 occurrence",
            ),
        ],
        run: find_replace::replace,
    },
    CommandSpec {
        id: "topic.floatingToolbar",
        title: "打开主题浮动工具栏入口，笔记返回纯文本，保存用 insert.note",
        effect: Effect::View,
        params: &[
            TOPIC,
            req(
                "action",
                ParamKind::Text,
                "style 打开样式面板，marker 打开图标面板，note 编辑纯文本笔记",
            ),
        ],
        run: floating_toolbar,
    },
    CommandSpec {
        id: "topic.addByButton",
        title: "点击加号追加子主题",
        effect: Effect::Edit,
        params: &[req(
            "parent",
            ParamKind::Topic,
            "选中主题的 ID，在其末尾追加默认子主题并展开",
        )],
        run: topic_add_child,
    },
    CommandSpec {
        id: "topic.addChild",
        title: "插入子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            opt(
                "title",
                ParamKind::Text,
                "标题。不给时用默认标题：随界面语言生成，简体中文下为「分支主题 N」或「细分主题 N」；给空字符串则留空",
            ),
            opt("index", ParamKind::Index, "插入位置，默认排在最后"),
        ],
        run: topic_add_child,
    },
    CommandSpec {
        id: "topic.addSibling",
        title: "插入同级主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "title",
                ParamKind::Text,
                "标题。不给时用默认标题：随界面语言生成，简体中文下为「分支主题 N」或「细分主题 N」；给空字符串则留空",
            ),
            opt("before", ParamKind::Bool, "插在前面，默认插在后面"),
        ],
        run: topic_add_sibling,
    },
    CommandSpec {
        id: "topic.addSummary",
        title: "插入概要：在主题的普通子主题上新建概要主题并加一条 summaries 项",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "范围起点下标（含），默认 0"),
            opt(
                "end",
                ParamKind::Index,
                "范围终点下标（含），默认最后一个子主题",
            ),
            opt(
                "title",
                ParamKind::Text,
                "概要主题标题，默认「概要」并带 titleUnedited",
            ),
        ],
        run: topic_edit::add_summary,
    },
    CommandSpec {
        id: "topic.richText",
        title: "设置主题标题的富文本分段：每段 text 加 fo:* 文字样式，连起来是标题；空 runs 清除富文本",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "runs",
                ParamKind::Json,
                "数组，每项 {text, 可选 fo:font-weight、fo:font-style、fo:color、fo:text-decoration、fo:font-size、fo:font-family 等字符串样式}；每段文字连起来是新标题；空数组清除富文本",
            ),
        ],
        run: topic_edit::rich_text,
    },
    CommandSpec {
        id: "summary.resize",
        title: "调整概要覆盖的普通子主题范围，起止均包含在内",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "概要主题 ID，可通过 select.summaries 获取",
            ),
            req("start", ParamKind::Index, "起点下标，从 0 开始"),
            req(
                "end",
                ParamKind::Index,
                "终点下标，不能小于起点或超出同级子主题范围",
            ),
        ],
        run: resize_summary,
    },
    CommandSpec {
        id: "boundary.add",
        title: "给普通子主题插入外框，外框记在它的父主题上并覆盖选中的同级主题范围",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "被外框围住的主题 ID，或同一父主题下的一组相邻子主题 ID 数组。不能是中心主题",
        )],
        run: boundary::add,
    },
    CommandSpec {
        id: "boundary.editTitle",
        title: "修改外框的纯文本标题，保留范围和样式，拒绝覆盖富文本",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "外框所在的主题 ID（外框记在父主题上）",
            ),
            req(
                "boundary",
                ParamKind::Text,
                "外框 ID，boundary.add 的返回值",
            ),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: boundary::edit_title,
    },
    CommandSpec {
        id: "boundary.resize",
        title: "调整外框覆盖的普通子主题范围，起止均包含在内",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "外框所在的主题 ID（外框记在父主题上）",
            ),
            req(
                "boundary",
                ParamKind::Text,
                "外框 ID，boundary.add 的返回值",
            ),
            req("start", ParamKind::Index, "起点下标，从 0 开始"),
            req(
                "end",
                ParamKind::Index,
                "终点下标，不能小于起点或超出同级子主题范围",
            ),
        ],
        run: boundary::resize,
    },
    CommandSpec {
        id: "boundary.delete",
        title: "删除一个外框，被框住的主题不变；连在这个外框上的联系一起删除",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "外框所在的主题 ID（外框记在父主题上）",
            ),
            req(
                "boundary",
                ParamKind::Text,
                "外框 ID，boundary.add 的返回值",
            ),
        ],
        run: removal::boundary,
    },
    CommandSpec {
        id: "rel.add",
        title: "在两个主题之间插入一条联系（关系线），返回联系 ID",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "恰好两个同一画布上的主题 ID：第一个是起点 end1，第二个是终点 end2",
        )],
        run: relationship::add,
    },
    CommandSpec {
        id: "rel.delete",
        title: "删除一条联系，两端的主题不变",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
        ],
        run: removal::relationship,
    },
    CommandSpec {
        id: "rel.resetPoints",
        title: "移除联系的自定义控制点，恢复默认连线。仅支持已核实的 x、y 坐标",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
        ],
        run: reset_relationship_points,
    },
    CommandSpec {
        id: "rel.dragControlPoint",
        title: "拖动联系控制点：设置控制点 0 或 1 的相对坐标 {x, y}，保留另一端控制点，拒绝破坏未核实格式",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
            req(
                "point",
                ParamKind::Text,
                "控制点编号：\"0\"（起点端）或 \"1\"（终点端）",
            ),
            req("x", ParamKind::Number, "相对该端锚点的横坐标偏移"),
            req("y", ParamKind::Number, "相对该端锚点的纵坐标偏移"),
        ],
        run: relationship::drag_control_point,
    },
    CommandSpec {
        id: "rel.editTitle",
        title: "修改单条联系的纯文本标题，保留端点和控制点，拒绝覆盖富文本",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，窗口默认当前画布，无窗口默认第一张",
            ),
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: edit_relationship_title,
    },
    CommandSpec {
        id: "rel.note",
        title: "在联系线上写笔记，鼠标停在线上就能看到。不给 text 时返回现有笔记，给空文字就去掉。Xmind 里看不到",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt("text", ParamKind::Text, "笔记，可以多行"),
        ],
        run: rel_lines::note,
    },
    CommandSpec {
        id: "rel.endTexts",
        title: "在联系线的起点、终点旁边各写几个字，例如「1」和「多」。没给的一端不变，给空文字就去掉。Xmind 里看不到",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "relationship",
                ParamKind::Text,
                "select.relationships 返回的联系 ID",
            ),
            opt(
                "startText",
                ParamKind::Text,
                "起点（end1）旁边的字，最多 60 个字",
            ),
            opt(
                "endText",
                ParamKind::Text,
                "终点（end2）旁边的字，最多 60 个字",
            ),
        ],
        run: rel_lines::set_end_texts,
    },
    CommandSpec {
        id: "rel.jumps",
        title: "整张画布的联系线互相交叉时怎么画：arc 后面的线拱起跨过去，gap 后面的线断开，none 照常叠着。Xmind 里看不到",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("style", ParamKind::Text, "arc（默认）、gap 或 none"),
        ],
        run: rel_lines::jumps,
    },
    CommandSpec {
        id: "topic.path",
        title: "返回从画布到主题的完整路径 text、画布 sheetId 和逐级 segments（id、title）。同名时用 ID 定位，不写剪贴板。",
        effect: Effect::Query,
        params: &[TOPIC],
        run: titles::path,
    },
    CommandSpec {
        id: "topic.previewAffixes",
        title: "预览标题前后缀，至少填一项。返回 changes 中各主题的原文、结果和同步副本，以及应用时必传的 preview。不改导图。",
        effect: Effect::Query,
        params: &[AFFIX_TOPICS, PREFIX, SUFFIX],
        run: titles::preview,
    },
    CommandSpec {
        id: "topic.applyAffixes",
        title: "核对预览后一次应用标题前后缀。沿用 topic.previewAffixes 的原参数与 preview，文档变化须重新预览。整批可一次撤销。",
        effect: Effect::Edit,
        params: &[
            AFFIX_TOPICS,
            PREFIX,
            SUFFIX,
            req(
                "preview",
                ParamKind::Text,
                "topic.previewAffixes 返回的 preview",
            ),
        ],
        run: titles::apply,
    },
    CommandSpec {
        id: "topic.times",
        title: "看一个主题的创建和修改时间。时间只记在本机，不写进文件；不知道时是 null",
        effect: Effect::Query,
        params: &[TOPIC],
        run: times::one,
    },
    CommandSpec {
        id: "topic.recent",
        title: "按最近改动列出主题，新的在前。时间只记在本机，不写进文件",
        effect: Effect::Query,
        params: &[
            opt("sheet", ParamKind::Sheet, "只看这张画布，默认全部画布"),
            opt("days", ParamKind::Number, "只看最近几天改过的"),
            opt("limit", ParamKind::Index, "最多列几个，默认 100"),
        ],
        run: times::recent,
    },
    CommandSpec {
        id: "topic.details",
        title: "编辑标题下方的说明，支持多行。传空字符串删除，与笔记互不影响。返回 text 和 collapsed",
        effect: Effect::Edit,
        params: &[TOPIC, req("text", ParamKind::Text, "主题说明。清空删除")],
        run: rich_title::details,
    },
    CommandSpec {
        id: "topic.table",
        title: "主题里放一张小表格，显示在标题下面。给 rows 或 text 就整张换掉；只给 topic 返回现有内容。和「表格结构」不同，格子不是主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "rows",
                ParamKind::Json,
                "一行一个数组，如 [[\"项目\",\"数量\"],[\"苹果\",\"3\"]]；短的行自动补空格子，最多 100 行 20 列",
            ),
            opt(
                "text",
                ParamKind::Text,
                "从 Excel 或网页拷来的表格文字：Tab 隔开各列，一行一行写",
            ),
            opt("header", ParamKind::Bool, "第一行是表头，新表格默认是"),
            opt("clear", ParamKind::Bool, "去掉表格"),
        ],
        run: topic_table::set,
    },
    CommandSpec {
        id: "topic.table.cell",
        title: "改主题里小表格的一格",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("row", ParamKind::Index, "第几行，从 0 数起，表头也算一行"),
            req("column", ParamKind::Index, "第几列，从 0 数起"),
            opt("text", ParamKind::Text, "新的内容，可以换行；不给就清空"),
        ],
        run: topic_table::cell,
    },
    CommandSpec {
        id: "topic.toggleDetails",
        title: "收起或展开已有的主题说明，不删除文字。省略 collapsed 时切换",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("collapsed", ParamKind::Bool, "true 收起，false 展开"),
        ],
        run: rich_title::toggle_details,
    },
    CommandSpec {
        id: "topic.markdown",
        title: "标题用 Markdown 写：**粗体**、*斜体*、~~删除线~~、==高亮==、`代码`、[文字](网址)。整个标题换成这些内容，返回去掉记号的 title。局部链接存为千枝扩展",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("markdown", ParamKind::Text, "Markdown 文字，可以换行"),
            opt(
                "parseTags",
                ParamKind::Bool,
                "在解析格式前先提取标题末尾的 @负责人 和 #标签。仅有标签时保留原标题",
            ),
        ],
        run: rich_title::markdown,
    },
    CommandSpec {
        id: "text.part",
        title: "只改标题里一部分文字的格式。再执行一次同样的开关类格式就去掉。返回整个标题的 Markdown 写法",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "format",
                ParamKind::Text,
                "bold、italic、underline、strike、code、highlight、color、link，或 clear 去掉全部",
            ),
            opt(
                "fromChar",
                ParamKind::Index,
                "从第几个字开始，从 0 数，默认开头",
            ),
            opt("toChar", ParamKind::Index, "到第几个字之前结束，默认末尾"),
            opt(
                "value",
                ParamKind::Text,
                "highlight、color 的颜色（#RRGGBB），link 的网址；color 和 link 不填就去掉",
            ),
        ],
        run: rich_title::part,
    },
    CommandSpec {
        id: "topic.setTitle",
        title: "修改标题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("title", ParamKind::Text, "新标题"),
            opt(
                "parseTags",
                ParamKind::Bool,
                "将末尾以空白分隔的 @名字 和 #标签 记入负责人和标签。只有标记时保留原标题",
            ),
            opt(
                "omitTitle",
                ParamKind::Bool,
                "仅当 title 为空字符串时可用，设为 true 恢复原本缺少标题字段的主题",
            ),
        ],
        run: topic_set_title,
    },
    CommandSpec {
        id: "topic.delete",
        title: "删除主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_delete,
    },
    CommandSpec {
        id: "topic.move",
        title: "移动主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "parent",
                ParamKind::Topic,
                "调整父级或顺序时必填。自由主题同时指定 dx 和 dy，不传 parent、before、after 或 index",
            ),
            opt(
                "dx",
                ParamKind::Number,
                "画布直属自由主题（或自由定位画布上的主分支）水平位移，文档坐标，向右为正",
            ),
            opt(
                "dy",
                ParamKind::Number,
                "画布直属自由主题（或自由定位画布上的主分支）垂直位移，文档坐标，向下为正",
            ),
            opt("before", ParamKind::Topic, "放在这个同级主题之前"),
            opt("after", ParamKind::Topic, "放在这个同级主题之后"),
            opt(
                "index",
                ParamKind::Index,
                "取走该主题之后、在新父主题下的位置",
            ),
            opt(
                "floating",
                ParamKind::Bool,
                "true 时把普通子主题拖出为画布直属自由主题，必须同时给 x/y 落点坐标；不能与 parent/before/after/index/dx/dy 混用",
            ),
            opt(
                "x",
                ParamKind::Number,
                "floating=true 时的水平落点坐标，文档坐标，绝对值不超过一千万",
            ),
            opt(
                "y",
                ParamKind::Number,
                "floating=true 时的垂直落点坐标，文档坐标，绝对值不超过一千万",
            ),
        ],
        run: topic_move,
    },
    CommandSpec {
        id: "topic.setFolded",
        title: "折叠或展开",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("folded", ParamKind::Bool, "是否折叠，不填则切换"),
        ],
        run: topic_set_folded,
    },
    CommandSpec {
        id: "topic.addParent",
        title: "插入上级主题",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新上级主题的标题，默认为空"),
        ],
        run: topic_edit::add_parent,
    },
    CommandSpec {
        id: "topic.addFloating",
        title: "在画布指定位置插入自由主题，返回新主题 id",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "x",
                ParamKind::Number,
                "相对中心主题的横坐标，向右为正，绝对值不超过一千万",
            ),
            req(
                "y",
                ParamKind::Number,
                "相对中心主题的纵坐标，向下为正，绝对值不超过一千万",
            ),
            opt("title", ParamKind::Text, "默认标题为自由主题"),
        ],
        run: topic_edit::add_floating,
    },
    CommandSpec {
        id: "topic.addCallout",
        title: "给每个选中的主题插入一个标注，按输入顺序返回标注 ID 数组 ids",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布上不重复的主题 ID 非空数组。任一目标已有标注则整批拒绝。可用 topic.setTitle 修改标注标题",
        )],
        run: topic_edit::add_callout,
    },
    CommandSpec {
        id: "edit.duplicate",
        title: "复制主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::duplicate,
    },
    CommandSpec {
        id: "edit.deleteSingleTopic",
        title: "删除单个主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::delete_single,
    },
    CommandSpec {
        id: "edit.clearText",
        title: "清空文本",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::clear_text,
    },
    CommandSpec {
        id: "topic.moveUp",
        title: "主题上移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_up,
    },
    CommandSpec {
        id: "topic.moveDown",
        title: "主题下移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_down,
    },
    CommandSpec {
        id: "topic.moveLeft",
        title: "主题左移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_left,
    },
    CommandSpec {
        id: "topic.moveRight",
        title: "主题右移",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_right,
    },
    CommandSpec {
        id: "topic.moveToFirst",
        title: "移至最前",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_to_first,
    },
    CommandSpec {
        id: "topic.moveToLast",
        title: "移至最后",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::move_to_last,
    },
    CommandSpec {
        id: "topic.arrangeFront",
        title: "置于顶层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_front,
    },
    CommandSpec {
        id: "topic.arrangeBack",
        title: "置于底层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_back,
    },
    CommandSpec {
        id: "topic.arrangeForward",
        title: "上移一层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_forward,
    },
    CommandSpec {
        id: "topic.arrangeBackward",
        title: "下移一层（自由主题层级）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::arrange_backward,
    },
    CommandSpec {
        id: "topic.newSheetFromTopic",
        title: "从主题新建画布：把该主题及其子树复制成一张新画布，插在原画布之后",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新画布名称，默认用主题的标题"),
        ],
        run: topic_edit::new_sheet_from_topic,
    },
    CommandSpec {
        id: "outline.indent",
        title: "缩进",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::indent,
    },
    CommandSpec {
        id: "outline.outdent",
        title: "减少缩进",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::outdent,
    },
    CommandSpec {
        id: "view.toggleFoldAll",
        title: "折叠或展开所有次级分支",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "从哪个主题开始，默认画布的中心主题",
            ),
            SHEET,
            opt("folded", ParamKind::Bool, "折叠还是展开，不填则按现状切换"),
        ],
        run: topic_edit::toggle_fold_all,
    },
    CommandSpec {
        id: "topic.showNext",
        title: "收起的主题每次多露出一个下级，全部露出后就是展开。没露完时只是画面上的，不改文件",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: filter::show_next,
    },
    CommandSpec {
        id: "look.fromMap",
        title: "从另一份导图拿画布风格和全部命名样式；keepOwn 为 true 时自己有的都不动，只补没有的",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, "另一份 .xmind 的完整路径"),
            opt("keepOwn", ParamKind::Bool, "只补自己没有的"),
            SHEET,
        ],
        run: outer_look::from_map,
    },
    CommandSpec {
        id: "look.follow",
        title: "让画布一直跟着另一份导图的样子：马上更新，以后每次打开再更新。enabled 为 false 不再跟；不给 path 就按原来那份再更新一次",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, "另一份 .xmind 的完整路径"),
            ENABLED,
            SHEET,
        ],
        run: outer_look::follow,
    },
    CommandSpec {
        id: "insert.diagram",
        title: "用主题的下级画一张图放在主题上：venn 维恩图、onion 洋葱图、funnel 漏斗图、pyramid 金字塔。下级改了再运行一次就更新；kind 不给时沿用原来的",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("kind", ParamKind::Text, "venn、onion、funnel 或 pyramid"),
        ],
        run: diagram::insert,
    },
    CommandSpec {
        id: "file.openUrl",
        title: "从网址打开一份导图，另开一个标签页。下载来的当作没保存过的新导图，不会执行里面的任何东西",
        effect: Effect::File,
        params: &[req(
            "url",
            ParamKind::Text,
            "http 或 https 网址，直接指向 .xmind 文件",
        )],
        run: outside::open_url,
    },
    CommandSpec {
        id: "formula.outsideNames",
        title: "列出另一份导图里能被公式引用的数：带数的主题、公式得数和主题属性",
        effect: Effect::Query,
        params: &[req("path", ParamKind::Path, "另一份 .xmind 的完整路径")],
        run: outside::names,
    },
    CommandSpec {
        id: "formula.outside",
        title: "让这张画布的公式能用另一份导图里的一个数。数存进这份导图，那边改了要用 formula.refresh 更新；返回算式里的写法",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, "另一份 .xmind 的完整路径"),
            req(
                "name",
                ParamKind::Text,
                "那边主题的名字，取属性写成 主题@属性",
            ),
            SHEET,
        ],
        run: outside::refer,
    },
    CommandSpec {
        id: "formula.refresh",
        title: "重新读取公式引用的别的导图，更新这张画布里的数；找不到的文件保留原来的数",
        effect: Effect::Edit,
        params: &[SHEET],
        run: outside::refresh,
    },
    CommandSpec {
        id: "insert.mapBranch",
        title: "把另一份导图里的一支嵌进来，记住来源，以后能更新",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "另一份 .xmind 的完整路径"),
            opt(
                "target",
                ParamKind::Text,
                "那边主题的 ID，默认第一张画布的中心主题",
            ),
        ],
        run: outside::embed,
    },
    CommandSpec {
        id: "branch.refreshEmbedded",
        title: "把嵌进来的分支换成来源导图现在的样子，在这边改过的会被换掉；来源不在时不动",
        effect: Effect::Edit,
        params: &[opt("topic", ParamKind::Topic, "嵌进来的那个主题，默认全部")],
        run: outside::refresh_embedded,
    },
    CommandSpec {
        id: "topic.lock",
        title: "给一个主题和它下面的全部内容单独加密码，只留标题看得见。忘了密码找不回来；以前存的版本和备份里还有没加密的内容",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("password", ParamKind::Text, "密码"),
            opt("hint", ParamKind::Text, "密码提示，别人也看得见"),
        ],
        run: outside::lock,
    },
    CommandSpec {
        id: "topic.unlock",
        title: "输入密码，把单独加密的主题放回来",
        effect: Effect::Edit,
        params: &[TOPIC, req("password", ParamKind::Text, "密码")],
        run: outside::unlock,
    },
    CommandSpec {
        id: "view.foldToLevel",
        title: "折叠到第 N 级",
        effect: Effect::Edit,
        params: &[
            req(
                "level",
                ParamKind::Index,
                "显示到第几级（1–9），中心主题为第 0 级",
            ),
            SHEET,
        ],
        run: topic_edit::fold_to_level,
    },
    CommandSpec {
        id: "topic.width",
        title: "调整主题宽度",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Index, "文本宽度；不填则回到适应文本"),
        ],
        run: topic_edit::width,
    },
    CommandSpec {
        id: "topic.widthRange",
        title: "主题的宽度跟着文字走时，最窄和最宽各是多少。没给的一边不变，两边都不给就返回现在的。用 topic.width 定死了宽度时不起作用",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("min", ParamKind::Index, "最窄，1 到 3000，0 是不限"),
            opt(
                "max",
                ParamKind::Index,
                "最宽，超过就换行，1 到 3000，0 是照默认的 300",
            ),
        ],
        run: topic_edit::width_range,
    },
    CommandSpec {
        id: "topic.clamp",
        title: "长标题只在图上显示前几行，后面用省略号；文字一个不少，编辑和鼠标停上去能看到全部。Xmind 里照常显示全部",
        effect: Effect::Edit,
        params: &[
            TOPICS,
            opt(
                "lines",
                ParamKind::Index,
                "显示几行，1 到 100，0 是全部显示。不填则在 1 行和全部之间切换",
            ),
        ],
        run: compact::set_clamp,
    },
    CommandSpec {
        id: "topic.dot",
        title: "把主题缩成一个小点，只留下级和连线，鼠标停上去能看到标题。内容都还在。中心主题不行。Xmind 里照常显示",
        effect: Effect::Edit,
        params: &[
            TOPICS,
            opt("enabled", ParamKind::Bool, "缩还是还原，不填则切换"),
        ],
        run: compact::set_dot,
    },
    CommandSpec {
        id: "topic.markerPlace",
        title: "这些主题的标记图标放在标题上方还是左边。整张画布一起设用 map.markerPlace。Xmind 里仍在左边",
        effect: Effect::Edit,
        params: &[
            TOPICS,
            req(
                "at",
                ParamKind::Text,
                "above 上方，beside 左边，auto 跟着画布",
            ),
        ],
        run: compact::marker_place,
    },
    CommandSpec {
        id: "map.markerPlace",
        title: "整张画布的标记图标放在标题上方还是左边。单独设过的主题照自己的。Xmind 里仍在左边",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("at", ParamKind::Text, "above 上方，beside 左边（默认）"),
        ],
        run: compact::sheet_marker_place,
    },
    CommandSpec {
        id: "topic.childAlign",
        title: "主题对着自己的第一个下级、最后一个下级，还是正中间。用在思维导图、逻辑图、组织结构图和括号图",
        effect: Effect::Edit,
        params: &[
            TOPICS,
            req(
                "at",
                ParamKind::Text,
                "first 第一个（最上或最左），middle 正中间（默认），last 最后一个",
            ),
        ],
        run: compact::child_align,
    },
    CommandSpec {
        id: "topic.keepOpen",
        title: "让一个主题永远展开：全部折叠、折叠到第几级时都跳过它。点它自己的折叠按钮仍能折叠",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("enabled", ParamKind::Bool, "开还是关，不填则切换"),
        ],
        run: topic_edit::keep_open,
    },
    CommandSpec {
        id: "topic.equalWidth",
        title: "统一所选主题宽度，按最宽外框设置最小宽度，保留原换行。用 topic.width 清除或重设",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个可见的不同主题 ID，整批一次撤销",
        )],
        run: |s, args| alignment::equal_width(s, args, None),
    },
    CommandSpec {
        id: "topic.alignLeft",
        title: "自由主题居左，按所选主题矩形最左边界对齐左沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Left),
    },
    CommandSpec {
        id: "topic.alignCenter",
        title: "自由主题垂直居中，以所选主题包围盒的竖直中线对齐各主题中心，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Center),
    },
    CommandSpec {
        id: "topic.alignRight",
        title: "自由主题居右，按所选主题矩形最右边界对齐右沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Right),
    },
    CommandSpec {
        id: "topic.alignTop",
        title: "自由主题居上，按所选主题矩形最上边界对齐上沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Top),
    },
    CommandSpec {
        id: "topic.alignMiddle",
        title: "自由主题水平居中，以所选主题包围盒的水平中线对齐各主题中心，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Middle),
    },
    CommandSpec {
        id: "topic.distributeV",
        title: "自由主题纵向等距分布，按中心从上向下均分边缘空隙，空间不足时从上沿起无缝排开，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少三个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::DistributeV),
    },
    CommandSpec {
        id: "topic.distributeH",
        title: "自由主题横向等距分布，按中心从左向右均分边缘空隙，空间不足时从左沿起无缝排开，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少三个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::DistributeH),
    },
    CommandSpec {
        id: "topic.alignBottom",
        title: "自由主题居下，按所选主题矩形最下边界对齐下沿，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "同一画布至少两个不同的自由主题 ID 组成的数组，混选拒绝，整批一次撤销",
        )],
        run: |s, args| alignment::align(s, args, None, alignment::Alignment::Bottom),
    },
    CommandSpec {
        id: "topic.resetPosition",
        title: "重设位置",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: topic_edit::reset_position,
    },
    CommandSpec {
        id: "structure.set",
        title: "设置主题结构",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "structure",
                ParamKind::Text,
                "结构 ID，如 logic.right、map 或千枝放射图 ramo.radial，标准结构可带 org.xmind.ui. 前缀",
            ),
        ],
        run: structure::set,
    },
    CommandSpec {
        id: "structure.followParent",
        title: "继承上级节点结构",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: structure::follow_parent,
    },
    CommandSpec {
        id: "marker.highlight",
        title: "在画布上突出带指定标记的主题，其他主题变淡。按大纲顺序返回匹配的主题 ID，含折叠分支",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1，精确匹配。省略则关闭高亮",
            ),
        ],
        run: elements::highlight_marker,
    },
    CommandSpec {
        id: "marker.copyCut",
        title: "拷贝、剪切、删除或粘贴一个内置标记，窗口内跨标签页共享，粘贴替换同组标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "action",
                ParamKind::Text,
                "copy 拷贝，cut 剪切，delete 删除，paste 粘贴",
            ),
            opt(
                "marker",
                ParamKind::Text,
                "除 paste 外必填，指定该主题已有的标记 ID，如 priority-1",
            ),
        ],
        run: elements::marker_clipboard,
    },
    CommandSpec {
        id: "insert.marker",
        title: "插入标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1、flag-red",
            ),
        ],
        run: elements::insert_marker,
    },
    CommandSpec {
        id: "marker.priorityByNumber",
        title: "按数字标记优先级",
        effect: Effect::Edit,
        params: &[TOPIC, req("number", ParamKind::Index, "优先级 1–7")],
        run: elements::priority_by_number,
    },
    CommandSpec {
        id: "marker.change",
        title: "换成同组其他标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("from", ParamKind::Text, "主题上现有的标记 ID"),
            req("to", ParamKind::Text, "同组里要换成的标记 ID"),
        ],
        run: elements::change_marker,
    },
    CommandSpec {
        id: "edit.keepTextOnly",
        title: "只保留文本，清除选中主题的标记、标签、链接、笔记和图片，保留标题、样式、子主题和资源。附件或不支持的数据会拒绝整批修改，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，整批一次撤销",
        )],
        run: edit_ext::keep_text_only,
    },
    CommandSpec {
        id: "edit.removeMarker",
        title: "移除标记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("marker", ParamKind::Text, "只移除这个标记；不填则移除全部"),
        ],
        run: elements::remove_marker,
    },
    CommandSpec {
        id: "marker.removeFromAll",
        title: "从所有主题上移除该标记",
        effect: Effect::Edit,
        params: &[
            req(
                "marker",
                ParamKind::Text,
                "标记 ID，如 priority-1、flag-red",
            ),
            SHEET,
        ],
        run: elements::remove_marker_from_all,
    },
    CommandSpec {
        id: "label.configure",
        title: "设置当前画布的标签分类、颜色或排序，不改变主题上的标签文字",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "label",
                ParamKind::Text,
                "要设置的标签文字，单独设置 order 时可省略",
            ),
            opt(
                "group",
                ParamKind::Text,
                "用斜杠分层，如 项目/阶段，空串移出分类",
            ),
            opt("fill", ParamKind::Text, "背景色 #RRGGBB，空串重置"),
            opt("text", ParamKind::Text, "文字颜色 #RRGGBB，空串重置"),
            opt("order", ParamKind::Text, "name 按名称或 count 按使用次数"),
        ],
        run: label_book::set,
    },
    CommandSpec {
        id: "marker.rollup",
        title: "自动在上级显示下级标记，最多汇总八种，不会写入上级主题",
        effect: Effect::Edit,
        params: &[SHEET, opt("enabled", ParamKind::Bool, "不填时切换")],
        run: label_book::rollup,
    },
    CommandSpec {
        id: "label.report",
        title: "按名称或使用次数查看当前画布的标签、颜色和各层分类计数",
        effect: Effect::Query,
        params: &[SHEET],
        run: label_book::report,
    },
    CommandSpec {
        id: "insert.label",
        title: "插入标签",
        effect: Effect::Edit,
        params: &[TOPIC, req("label", ParamKind::Text, "标签文字")],
        run: elements::insert_label,
    },
    CommandSpec {
        id: "label.highlight",
        title: "在画布上突出带指定标签的主题，其他主题变淡。按大纲顺序返回匹配的主题 ID，含折叠分支",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "label",
                ParamKind::Text,
                "标签原文，区分大小写。省略则关闭高亮",
            ),
        ],
        run: elements::highlight_label,
    },
    CommandSpec {
        id: "label.delete",
        title: "删除标签",
        effect: Effect::Edit,
        params: &[TOPIC, req("label", ParamKind::Text, "要删除的标签文字")],
        run: elements::delete_label,
    },
    CommandSpec {
        id: "edit.removeLabel",
        title: "移除标签",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_labels,
    },
    CommandSpec {
        id: "insert.note",
        title: "插入笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "text",
                ParamKind::Text,
                "笔记内容（纯文本，可含换行）；与 html 二选一",
            ),
            opt(
                "html",
                ParamKind::Text,
                "富文本笔记 HTML；白名单净化后写入 realHTML 并同步抽取纯文本",
            ),
            DISCARD_FORMAT,
        ],
        run: notes_ext::insert_note,
    },
    CommandSpec {
        id: "note.edit",
        title: "编辑笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("text", ParamKind::Text, "新的笔记内容（纯文本）"),
            opt(
                "html",
                ParamKind::Text,
                "新的富文本笔记 HTML；白名单净化后写入 realHTML 并同步抽取纯文本",
            ),
            opt("remove", ParamKind::Bool, "删除笔记"),
            opt(
                "display",
                ParamKind::Text,
                "在画布上显示：icon 只显示图标、block 显示内容、sheet 跟随画布设置",
            ),
            DISCARD_FORMAT,
        ],
        run: notes_ext::edit_note,
    },
    CommandSpec {
        id: "edit.removeNote",
        title: "移除笔记",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_note,
    },
    CommandSpec {
        id: "insert.linkFromTitle",
        title: "将标题里的第一个完整网页地址设为主题链接，不会替换已有的链接或附件",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::link_from_title,
    },
    CommandSpec {
        id: "insert.webLink",
        title: "插入网页链接",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "完整网址，如 https://example.com"),
        ],
        run: elements::insert_web_link,
    },
    CommandSpec {
        id: "insert.commandLink",
        title: "给主题加一个执行软件功能的链接：点一下就开始演说、打开甘特图等。只许动画面的命令",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("command", ParamKind::Text, "命令名，如 pitch.present"),
        ],
        run: elements::insert_command_link,
    },
    CommandSpec {
        id: "attachment.remove",
        title: "解除指定主题与包内附件的关联，可撤销。保留资源条目和其他主题的引用，拒绝普通链接",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_attachment,
    },
    CommandSpec {
        id: "edit.removeLink",
        title: "移除链接",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_link,
    },
    CommandSpec {
        id: "edit.removeStickerImage",
        title: "移除主题上的贴纸、图片或方程（连同公式扩展），保留包内共享资源与其他字段",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_sticker_image,
    },
    CommandSpec {
        id: "insert.todo",
        title: "插入待办事项（写入 org.xmind.ui.task 扩展的 status=todo，保留其他字段）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::insert_todo,
    },
    CommandSpec {
        id: "todo.check",
        title: "将待办标记为已完成（status=done）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_check,
    },
    CommandSpec {
        id: "todo.uncheck",
        title: "将待办标记为未完成（status=todo）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_uncheck,
    },
    CommandSpec {
        id: "todo.cancel",
        title: "将待办标记为已取消（unconfirmed：暂写 status=cancelled）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_cancel,
    },
    CommandSpec {
        id: "todo.remove",
        title: "移除主题上的待办事项（移除 org.xmind.ui.task 扩展）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::todo_remove,
    },
    CommandSpec {
        id: "insert.task",
        title: "插入任务（任务面板：主题关联、开始/截止、优先级、进度、负责人、创建者；start/due/duration 互补算，缺省时长 1 天）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("progress", ParamKind::Number, "初始进度百分比 0–100"),
            opt("priority", ParamKind::Index, "初始优先级 0–9"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒），缺省 1 天"),
            opt("creator", ParamKind::Text, "创建者名称"),
            opt(
                "assignees",
                ParamKind::Json,
                "负责人数组：字符串或对象 {name, role?, status?}",
            ),
            opt(
                "panel",
                ParamKind::Bool,
                "true 时返回值附带子任务汇总进度 rollupProgress",
            ),
        ],
        run: task::insert_task,
    },
    CommandSpec {
        id: "task.remove",
        title: "移除主题上的任务（移除 org.xmind.ui.task 扩展）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: task::task_remove,
    },
    CommandSpec {
        id: "task.progress",
        title: "设置任务进度（入参 0–100%，写入 0.0–1.0）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("progress", ParamKind::Number, "进度百分比 0–100"),
        ],
        run: task::task_progress,
    },
    CommandSpec {
        id: "task.priority",
        title: "设置任务优先级（整数 0–9）",
        effect: Effect::Edit,
        params: &[TOPIC, req("priority", ParamKind::Index, "优先级 0–9")],
        run: task::task_priority,
    },
    CommandSpec {
        id: "task.dates",
        title: "设置或清除任务的开始日期、截止日期、时长与锁定状态",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("lockDuration", ParamKind::Bool, "是否锁定时长"),
            opt("clearStart", ParamKind::Bool, "true 清除开始时间"),
            opt("clearDue", ParamKind::Bool, "true 清除截止时间"),
            opt("clearDuration", ParamKind::Bool, "true 清除时长"),
        ],
        run: task::task_dates,
    },
    CommandSpec {
        id: "task.reminder",
        title: "给主题设置到点提醒，打开导图后生效，程序退出时不常驻",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("at", ParamKind::Index, "Unix 毫秒时间戳"),
            opt("minutes", ParamKind::Index, "从现在起几分钟，0 为立即"),
            opt("clear", ParamKind::Bool, "移除提醒"),
        ],
        run: reminders::set,
    },
    CommandSpec {
        id: "task.reminders",
        title: "列出当前导图的提醒，due 表示到点或已错过",
        effect: Effect::Query,
        params: &[],
        run: reminders::list,
    },
    CommandSpec {
        id: "task.duration",
        title: "设置任务时长与固定/自动计算模式（fixed/auto）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("mode", ParamKind::Text, "fixed（固定）或 auto（自动计算）"),
        ],
        run: task::task_duration,
    },
    CommandSpec {
        id: "task.assignee",
        title: "设置、添加或移除任务负责人列表",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "assignees",
                ParamKind::Json,
                "完整负责人数组（替换）：字符串或对象 {name, role?, status?}",
            ),
            opt(
                "add",
                ParamKind::Text,
                "追加单个负责人（可搭配 role/status 创建对象条目）",
            ),
            opt("remove", ParamKind::Text, "移除单个负责人"),
            opt(
                "role",
                ParamKind::Text,
                "负责人职责，如 owner/assignee（搭配 add）",
            ),
            opt(
                "status",
                ParamKind::Text,
                "协作邀请状态 invited/accepted/declined/completed（搭配 add）",
            ),
            opt("setStatus", ParamKind::Text, "邀请状态流转（需搭配 name）"),
            opt("name", ParamKind::Text, "setStatus 的目标负责人"),
        ],
        run: task::task_assignee,
    },
    CommandSpec {
        id: "task.dependency",
        title: "添加或移除任务依赖关系（FS/SS/FF/SF）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "前置任务主题 ID"),
            opt("type", ParamKind::Text, "依赖类型：FS（默认）/SS/FF/SF"),
            opt("remove", ParamKind::Bool, "true 移除该依赖"),
        ],
        run: task::task_dependency,
    },
    CommandSpec {
        id: "task.highlight",
        title: "按完成状态突出画布上的任务或待办：匹配集合写入 org.xmind.ui.task.highlight 扩展，布局与导出输出高亮标记（取消是独立第三态，done/todo 不命中）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "filter",
                ParamKind::Text,
                "done（已完成，默认）、todo（未完成）或 all",
            ),
            opt("clear", ParamKind::Bool, "true 时清除画布上的任务高亮标记"),
        ],
        run: task_ext::task_highlight,
    },
    CommandSpec {
        id: "zone.create",
        title: "在指定画布创建专区（写入 sheet.extra[\"zones\"]）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("title", ParamKind::Text, "专区标题"),
            opt("x", ParamKind::Number, "横坐标，默认 0"),
            opt("y", ParamKind::Number, "纵坐标，默认 0"),
            opt("width", ParamKind::Number, "宽度，默认 320"),
            opt("height", ParamKind::Number, "高度，默认 200"),
            opt("items", ParamKind::Json, "专区包含的主题 ID 字符串数组"),
            opt("folded", ParamKind::Bool, "是否折叠，默认 false"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比，默认 false"),
            opt(
                "autoFitContent",
                ParamKind::Bool,
                "是否自动适配内容，默认 false",
            ),
        ],
        run: zone::create,
    },
    CommandSpec {
        id: "zone.fromSelection",
        title: "从选中的同画布主题创建专区",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::TopicSelection,
                "单个主题 ID 或同画布主题 ID 数组",
            ),
            SHEET,
            opt("title", ParamKind::Text, "专区标题"),
            opt("x", ParamKind::Number, "横坐标，默认 0"),
            opt("y", ParamKind::Number, "纵坐标，默认 0"),
            opt("width", ParamKind::Number, "宽度，默认 320"),
            opt("height", ParamKind::Number, "高度，默认 200"),
            opt("folded", ParamKind::Bool, "是否折叠，默认 false"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比，默认 false"),
            opt(
                "autoFitContent",
                ParamKind::Bool,
                "是否自动适配内容，默认 true",
            ),
        ],
        run: zone::from_selection,
    },
    CommandSpec {
        id: "zone.editTitle",
        title: "编辑专区纯文本标题，拒绝覆盖富文本 attributedTitle",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            req("title", ParamKind::Text, "新标题"),
        ],
        run: zone::edit_title,
    },
    CommandSpec {
        id: "zone.resize",
        title: "调整专区大小、位置或锁定纵横比",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("width", ParamKind::Number, "新宽度（> 0）"),
            opt("height", ParamKind::Number, "新高度（> 0）"),
            opt("x", ParamKind::Number, "新横坐标"),
            opt("y", ParamKind::Number, "新纵坐标"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比"),
        ],
        run: zone::resize,
    },
    CommandSpec {
        id: "zone.autoFit",
        title: "开启或关闭专区自动调整大小，可选同步写入适配后的尺寸与位置",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("enabled", ParamKind::Bool, "是否开启自动适配，默认 true"),
            opt(
                "width",
                ParamKind::Number,
                "适配后宽度，须与 height 成对提供",
            ),
            opt(
                "height",
                ParamKind::Number,
                "适配后高度，须与 width 成对提供",
            ),
            opt("x", ParamKind::Number, "适配后横坐标，须与 y 成对提供"),
            opt("y", ParamKind::Number, "适配后纵坐标，须与 x 成对提供"),
        ],
        run: zone::auto_fit,
    },
    CommandSpec {
        id: "zone.fold",
        title: "折叠专区",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::fold,
    },
    CommandSpec {
        id: "zone.unfold",
        title: "展开专区",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::unfold,
    },
    CommandSpec {
        id: "zone.duplicate",
        title: "复制专区并偏移位置，保留样式与未知字段",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("dx", ParamKind::Number, "水平偏移，默认 24"),
            opt("dy", ParamKind::Number, "垂直偏移，默认 24"),
            opt(
                "copyItems",
                ParamKind::Bool,
                "是否复制 items 归属列表，默认 false",
            ),
        ],
        run: zone::duplicate,
    },
    CommandSpec {
        id: "zone.deleteOnly",
        title: "仅移除专区容器，保留其中的主题",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::delete_only,
    },
    CommandSpec {
        id: "zone.clearContent",
        title: "清空专区 items 归属列表，不删除主题本身",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::clear_content,
    },
    CommandSpec {
        id: "zone.createByDrag",
        title: "按拖拽矩形 (x1, y1)-(x2, y2) 创建专区",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("x1", ParamKind::Number, "起点横坐标"),
            req("y1", ParamKind::Number, "起点纵坐标"),
            req("x2", ParamKind::Number, "终点横坐标"),
            req("y2", ParamKind::Number, "终点纵坐标"),
            opt("title", ParamKind::Text, "专区标题"),
            opt("items", ParamKind::Json, "专区包含的主题 ID 数组"),
        ],
        run: zone::create_by_drag,
    },
    CommandSpec {
        id: "zone.resizeToFit",
        title: "按专区内包含主题的布局包围盒自动调整专区尺寸",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt("padding", ParamKind::Number, "四边留白像素，默认 24"),
        ],
        run: zone::resize_to_fit,
    },
    CommandSpec {
        id: "zone.arrangeFront",
        title: "专区置于顶层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_front,
    },
    CommandSpec {
        id: "zone.arrangeBack",
        title: "专区置于底层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_back,
    },
    CommandSpec {
        id: "zone.arrangeForward",
        title: "专区上移一层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_forward,
    },
    CommandSpec {
        id: "zone.arrangeBackward",
        title: "专区下移一层",
        effect: Effect::Edit,
        params: &[SHEET, req("zone", ParamKind::Text, "专区 ID")],
        run: zone::arrange_backward,
    },
    CommandSpec {
        id: "insert.topicLink",
        title: "插入主题链接（xmind:#<topicId>），可选同时为目标添加返回链接并一步撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "目标主题 ID"),
            opt(
                "backlink",
                ParamKind::Bool,
                "true 时同时在目标主题添加返回链接",
            ),
        ],
        run: link_image::insert_topic_link,
    },
    CommandSpec {
        id: "insert.fileLink",
        title: "插入本地文件链接（规范化为 file:/// URI），拒绝覆盖包内附件",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地文件绝对路径或 file: URI"),
        ],
        run: link_image::insert_file_link,
    },
    CommandSpec {
        id: "insert.mapLink",
        title: "链接到另一份导图，可以指到里面的某个主题；点开时直接在千枝里跳过去",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "另一份 .xmind 的绝对路径"),
            opt(
                "target",
                ParamKind::Text,
                "那份导图里的主题 ID，可用 home.searchContent 查到；不给就链接整份导图",
            ),
        ],
        run: map_link::insert,
    },
    CommandSpec {
        id: "topic.address",
        title: "复制主题地址，未保存过的导图只提供图内地址",
        effect: Effect::Query,
        params: &[TOPIC],
        run: map_link::address,
    },
    CommandSpec {
        id: "insert.topicAddress",
        title: "把复制的主题地址设为链接，可跨已保存的导图",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("address", ParamKind::Text, "topic.address 给出的地址"),
        ],
        run: map_link::paste_address,
    },
    CommandSpec {
        id: "link.checkMaps",
        title: "只读检查当前图的跨图链接，可另选文件夹检查其中已保存的导图。列出文件缺失、主题缺失和无法核对的项目。",
        effect: Effect::Query,
        params: &[opt("folder", ParamKind::Path, "另查该本地文件夹及其子目录")],
        run: |s, args| {
            let folder = text(args, "folder").map(std::path::PathBuf::from);
            if let Some(path) = &folder
                && !path.is_dir()
            {
                return Err(CommandError::BadArgs(format!(
                    "找不到文件夹 {}",
                    path.display()
                )));
            }
            Ok(crate::library::check_maps(
                s.doc(),
                s.path(),
                folder.as_deref(),
                &|| false,
            ))
        },
    },
    CommandSpec {
        id: "link.mentions",
        title: "谁提到了我：本导图和别的导图里，哪些主题链接到这里。只读已保存的文件",
        effect: Effect::Query,
        params: &[
            opt("topic", ParamKind::Topic, "被链接的主题；不给就查整份导图"),
            opt(
                "folder",
                ParamKind::Path,
                "只在这个文件夹（含子文件夹）里找，默认找打开的、最近的文件和记住的文件夹",
            ),
            opt("limit", ParamKind::Index, "最多返回多少处，默认 100"),
        ],
        run: map_link::mentions,
    },
    CommandSpec {
        id: "insert.folderLink",
        title: "插入本地文件夹链接（规范化为带尾部 / 的 file:/// URI），拒绝覆盖包内附件",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地文件夹绝对路径或 file: URI"),
        ],
        run: link_image::insert_folder_link,
    },
    CommandSpec {
        id: "link.webDisplayMode",
        title: "设置网页链接显示方式：icon（图标）、preview（链接预览）或 embed（嵌入内容）；preview/embed 传 fetch:true 时真实抓取并缓存预览元数据",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("mode", ParamKind::Text, "icon、preview 或 embed"),
            opt(
                "embedWidth",
                ParamKind::Number,
                "嵌入宽度 100–1920，默认 480",
            ),
            opt(
                "embedHeight",
                ParamKind::Number,
                "嵌入高度 100–1920，默认 271",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "preview/embed 是否真实抓取链接元数据写入缓存，默认 false",
            ),
        ],
        run: link_image::link_web_display_mode,
    },
    CommandSpec {
        id: "link.resetEmbedSize",
        title: "重设网页嵌入尺寸为默认 480×271",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: link_image::link_reset_embed_size,
    },
    CommandSpec {
        id: "image.size",
        title: "设置主题图片宽、高或锁定纵横比，拒绝修改公式渲染图",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Number, "图片宽度（> 0）"),
            opt("height", ParamKind::Number, "图片高度（> 0）"),
            opt("lockRatio", ParamKind::Bool, "是否锁定纵横比"),
        ],
        run: link_image::image_size,
    },
    CommandSpec {
        id: "image.resetSize",
        title: "重设图片尺寸（移除 width 与 height，保留其他字段）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: link_image::image_reset_size,
    },
    CommandSpec {
        id: "image.border",
        title: "设置图片边框颜色（#RRGGBB/#RRGGBBAA）与粗细（>= 0）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "borderColor",
                ParamKind::Text,
                "边框颜色 #RRGGBB 或 #RRGGBBAA",
            ),
            opt("borderWidth", ParamKind::Number, "边框粗细（>= 0）"),
        ],
        run: link_image::image_border,
    },
    CommandSpec {
        id: "image.shadow",
        title: "开启或关闭图片阴影",
        effect: Effect::Edit,
        params: &[TOPIC, req("shadowVisible", ParamKind::Bool, "是否显示阴影")],
        run: link_image::image_shadow,
    },
    CommandSpec {
        id: "image.opacity",
        title: "设置图片不透明度（0.0–1.0）",
        effect: Effect::Edit,
        params: &[TOPIC, req("opacity", ParamKind::Number, "不透明度 0.0–1.0")],
        run: link_image::image_opacity,
    },
    CommandSpec {
        id: "numbering.setPattern",
        title: "设置编号格式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "pattern",
                ParamKind::Text,
                "numeral-arabic（1.2.3.）、alphabet-uppercase（A.B.C.）、alphabet-lowercase（a.b.c.）、numeral-roman（I.II.III.）",
            ),
        ],
        run: elements::set_pattern,
    },
    CommandSpec {
        id: "numbering.none",
        title: "移除编号",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::remove_numbering,
    },
    CommandSpec {
        id: "numbering.tiered",
        title: "分级编号",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: elements::tiered,
    },
    CommandSpec {
        id: "numbering.restart",
        title: "重新开始编号",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: elements::restart,
    },
    CommandSpec {
        id: "numbering.applyToSiblings",
        title: "编号应用到并列主题",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: elements::apply_to_siblings,
    },
    CommandSpec {
        id: "text.fontFamily",
        title: "字体",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "字体名，可为逗号分隔的列表；不填则清除主题自己的设置",
            ),
        ],
        run: style::font_family,
    },
    CommandSpec {
        id: "text.fontSize",
        title: "字号",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "字号，如 14 或 14pt；不填则清除主题自己的设置",
            ),
        ],
        run: style::font_size,
    },
    CommandSpec {
        id: "text.fontSizeUp",
        title: "加大字体，每个主题在当前字号上增加 1pt，返回 count 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，字号须保持正数，整批一次撤销",
        )],
        run: style::font_size_up,
    },
    CommandSpec {
        id: "text.fontSizeDown",
        title: "减小字体，每个主题在当前字号上减少 1pt，返回 count 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同一画布内不重复的 ID 数组，字号须保持正数，整批一次撤销",
        )],
        run: style::font_size_down,
    },
    CommandSpec {
        id: "text.fontWeight",
        title: "字重",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "normal、bold 或 1–1000 的数字；不填则清除主题自己的设置",
            ),
            opt("italic", ParamKind::Bool, "同时设为斜体或取消斜体"),
        ],
        run: style::font_weight,
    },
    CommandSpec {
        id: "text.bold",
        title: "粗体",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::bold,
    },
    CommandSpec {
        id: "text.italic",
        title: "斜体",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::italic,
    },
    CommandSpec {
        id: "text.underline",
        title: "下划线",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::underline,
    },
    CommandSpec {
        id: "text.strikethrough",
        title: "删除线",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: style::strikethrough,
    },
    CommandSpec {
        id: "text.transform",
        title: "大小写",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "manual（不变）、uppercase、lowercase、capitalize；不填则清除主题自己的设置",
            ),
        ],
        run: style::text_transform_cmd,
    },
    CommandSpec {
        id: "text.align",
        title: "文字对齐",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "left、center、right；不填则清除主题自己的设置",
            ),
        ],
        run: style::text_align_cmd,
    },
    CommandSpec {
        id: "text.color",
        title: "文字颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB 或 #RRGGBBAA；不填则清除主题自己的设置，回到风格的文字颜色。「跟随分支」还不支持",
            ),
        ],
        run: style::text_color,
    },
    CommandSpec {
        id: "style.shapeSvg",
        title: "用 SVG 文件里的图形当主题形状，只取轮廓，颜色仍用主题的填充和边框。轮廓存进导图，其他软件会显示成默认形状",
        effect: Effect::Edit,
        params: &[TOPIC, req("path", ParamKind::Path, "本地 .svg 文件")],
        run: style::shape_svg,
    },
    CommandSpec {
        id: "style.shape",
        title: "主题形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "形状 ID，如 roundedRect，可带 org.xmind.topicShape. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::shape,
    },
    CommandSpec {
        id: "style.callout.shape",
        title: "标注形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "roundedRect、rect、ellipse；不填则清除主题自己的设置",
            ),
        ],
        run: style::callout_shape_cmd,
    },
    CommandSpec {
        id: "style.fillColor",
        title: "填充颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none（无填充）；不填则清除主题自己的设置",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1"),
        ],
        run: style::fill_color,
    },
    CommandSpec {
        id: "style.fillPattern",
        title: "填充方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、solid-hand-drawn、hachure、hachure-left-hand、hachure-thin、crossing、crossing-thin；不填则清除主题自己的设置",
            ),
        ],
        run: style::fill_pattern_cmd,
    },
    CommandSpec {
        id: "style.borderColor",
        title: "边框颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_color,
    },
    CommandSpec {
        id: "style.parentGap",
        title: "父子间距",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "父子间距，0 到 512 的整数字符串，省略则恢复默认值",
            ),
        ],
        run: style::parent_gap,
    },
    CommandSpec {
        id: "style.siblingGap",
        title: "同级间距",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "同级间距，0 到 512 的整数字符串，省略则恢复默认值",
            ),
        ],
        run: style::sibling_gap,
    },
    CommandSpec {
        id: "style.padding",
        title: "内边距",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "内边距，0 到 512 的整数字符串，省略则恢复默认值",
            ),
        ],
        run: style::padding,
    },
    CommandSpec {
        id: "style.borderWidth",
        title: "边框粗细",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "长度，如 2 或 2pt，0 为无边框；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_width,
    },
    CommandSpec {
        id: "style.borderPattern",
        title: "边框样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、dash、dot、dash-dot、dash-dot-dot、round-dot、handdrawn-solid、handdrawn-dash；不填则清除主题自己的设置",
            ),
        ],
        run: style::border_pattern,
    },
    CommandSpec {
        id: "style.branchShape",
        title: "分支线形状",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "roundedElbow、elbow、straight、curve、bight、fold、roundedfold、brace，可带 org.xmind.branchConnection. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_shape_cmd,
    },
    CommandSpec {
        id: "style.branchColor",
        title: "分支线颜色",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA 或 none；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_color,
    },
    CommandSpec {
        id: "style.branchPattern",
        title: "分支线样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、solid、dash、dot、dash-dot、dash-dot-dot、round-dot、handdrawn-solid、handdrawn-dash；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_pattern,
    },
    CommandSpec {
        id: "style.branchEndArrow",
        title: "分支线终点样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "箭头 ID，如 spearhead、triangle、none，可带 org.xmind.arrowShape. 前缀；不填则清除主题自己的设置",
            ),
        ],
        run: style::branch_end_arrow,
    },
    CommandSpec {
        id: "style.preset",
        title: "快速样式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "value",
                ParamKind::Text,
                "default（默认）、important（极其重要）、minor（重要）、expired（删去）",
            ),
        ],
        run: style::preset,
    },
    CommandSpec {
        id: "edit.cut",
        title: "剪切普通主题子树到窗口内，返回原根 ID 数组 roots、主题总数 count 和建议选中的 next。一步撤销保留剪贴板，不影响系统剪贴板",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "普通主题 ID 或同画布不重复的 ID 数组，按文档顺序剪切，祖孙重选只剪一次",
        )],
        run: clipboard::cut,
    },
    CommandSpec {
        id: "edit.copy",
        title: "拷贝主题子树到窗口内，返回文档顺序的根 ID 数组 roots 和主题总数 count。祖孙重选只拷贝一次，不影响系统剪贴板",
        effect: Effect::View,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "主题 ID 或同画布不重复的 ID 数组，标注等附属项随宿主拷贝",
        )],
        run: clipboard::copy,
    },
    CommandSpec {
        id: "edit.paste",
        title: "将窗口内拷贝的子树追加为目标的子主题，返回新根 ID 数组 ids。跨文档粘贴时包内资源字节真实迁移进目标包并改写引用；指向选区外的主题引用跨文档明确拒绝、同文档要求目标仍存在",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "接收子树的主题 ID，或同一画布上的一组 ID，每个下面各粘一份，一次撤销。先在本窗口执行 edit.copy 或 edit.cut",
        )],
        run: clipboard::paste,
    },
    CommandSpec {
        id: "edit.copyStyle",
        title: "拷贝单个主题自身的文本、形状、填充、边框和分支线属性到窗口内，返回 properties，不含继承样式和快速样式类别",
        effect: Effect::View,
        params: &[TOPIC],
        run: style::copy_style,
    },
    CommandSpec {
        id: "edit.pasteStyle",
        title: "用窗口内拷贝的样式替换已支持的自身属性，保留未知属性和快速样式类别，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[req(
            "topic",
            ParamKind::TopicSelection,
            "目标主题 ID 或同一画布内不重复的 ID 数组，整批一次撤销。须先在同一窗口执行 edit.copyStyle",
        )],
        run: style::paste_style,
    },
    CommandSpec {
        id: "style.level",
        title: "把一个主题的样式定为这一层的预设，同一层的主题都照着变，以后新加的也是。主题自己设过的样式优先。Xmind 里看不到",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "level",
                ParamKind::Index,
                "第几层，中心主题是 0，默认是这个主题所在的层",
            ),
            opt("deeper", ParamKind::Bool, "更深的、没有单独预设的层也用它"),
            opt("clear", ParamKind::Bool, "去掉这一层的预设"),
        ],
        run: level_style::set,
    },
    CommandSpec {
        id: "style.named.save",
        title: "把主题自己的样式存成命名样式。名字已有时改掉它，这份导图里用它的主题一起变，另外单独改过的键不动。本机也记一份，别的导图可以选用",
        effect: Effect::Edit,
        params: &[TOPIC, req("name", ParamKind::Text, "样式名，最多 40 个字")],
        run: named_style::save,
    },
    CommandSpec {
        id: "style.named.apply",
        title: "给主题套上命名样式，换掉主题自己的样式。样式按名字先在这份导图里找，再找别的打开着的导图和本机存过的",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::TopicSelection,
                "主题 ID 或同一画布内不重复的 ID 数组",
            ),
            opt("name", ParamKind::Text, "样式名；不填则解除，外观保留"),
        ],
        run: named_style::apply,
    },
    CommandSpec {
        id: "style.named.forNew",
        title: "这张画布以后新加的主题都用这个命名样式，不填名字则取消。粘贴和导入进来的主题不受影响",
        effect: Effect::Edit,
        params: &[SHEET, opt("name", ParamKind::Text, "样式名")],
        run: named_style::set_for_new,
    },
    CommandSpec {
        id: "style.named.delete",
        title: "删掉命名样式，用过它的主题外观不变、不再跟着改",
        effect: Effect::Edit,
        params: &[req("name", ParamKind::Text, "样式名")],
        run: named_style::delete,
    },
    CommandSpec {
        id: "style.named.list",
        title: "列出能用的命名样式：名字、属性、几个主题在用、从哪来（map 这份导图、openMap 别的打开着的导图、computer 本机），以及新主题用的 forNew",
        effect: Effect::Query,
        params: &[SHEET],
        run: named_style::list,
    },
    CommandSpec {
        id: "style.updateSameLevel",
        title: "用单个源主题自身支持的样式替换同页同深的其他普通主题的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_same_level,
    },
    CommandSpec {
        id: "style.updateSameType",
        title: "用单个源主题自身支持的样式替换本页主类别相同的其他主题（中心、主分支、细分、自由、概要或标注）的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_same_type,
    },
    CommandSpec {
        id: "style.updateSubtopics",
        title: "用单个源主题自身支持的样式替换该主题下各层普通子主题（不含附属分支）的对应属性，保留未知属性和快速样式，返回 changed 修改数",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::update_subtopics,
    },
    CommandSpec {
        id: "edit.resetStyle",
        title: "重设样式",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: style::reset_style,
    },
    CommandSpec {
        id: "sheet.add",
        title: "新建画布",
        effect: Effect::Edit,
        params: &[opt("title", ParamKind::Text, "画布名称")],
        run: sheet_add,
    },
    CommandSpec {
        id: "sheet.copy",
        title: "拷贝整张画布到窗口内独立快照，返回 id、title 和主题数 count。关系线、专区、层序、外框与概要随快照复制并在粘贴时重映射；包内缺失资源拒绝拷贝",
        effect: Effect::View,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "源画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: clipboard::copy_sheet,
    },
    CommandSpec {
        id: "sheet.paste",
        title: "将窗口内的画布快照插到指定画布之后，保留原名，返回 id、sheetIndex 和 rootTopic。跨文档粘贴时资源字节真实迁移、关系线/专区/层序/外框引用全部重映射到新 ID；画布外主题引用跨文档明确拒绝",
        effect: Effect::Edit,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "插入位置左侧的画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: clipboard::paste_sheet,
    },
    CommandSpec {
        id: "sheet.duplicate",
        title: "复制画布并插在原画布之后，返回新画布 id、sheetIndex 和 rootTopic。关系线、专区、层序、外框与概要一步重映射到新 ID，被引用主题在副本内重新获得删除保护；画布外引用仍拒绝",
        effect: Effect::Edit,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "源画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt("title", ParamKind::Text, "副本名称，默认在原名后加「副本」"),
        ],
        run: sheet_fields::duplicate,
    },
    CommandSpec {
        id: "sheet.prev",
        title: "切换到上一张画布，返回 sheet、sheetIndex 和 moved。到达开头不循环",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "起始画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: sheet_prev,
    },
    CommandSpec {
        id: "sheet.next",
        title: "切换到下一张画布，返回 sheet、sheetIndex 和 moved。到达末尾不循环",
        effect: Effect::Query,
        params: &[opt(
            "sheet",
            ParamKind::Sheet,
            "起始画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
        )],
        run: sheet_next,
    },
    CommandSpec {
        id: "sheet.rename",
        title: "重命名画布",
        effect: Effect::Edit,
        params: &[
            req("sheet", ParamKind::Sheet, "画布 ID 或序号"),
            req("title", ParamKind::Text, "新名称"),
        ],
        run: sheet_rename,
    },
    CommandSpec {
        id: "sheet.remove",
        title: "删除画布",
        effect: Effect::Edit,
        params: &[req("sheet", ParamKind::Sheet, "画布 ID 或序号")],
        run: sheet_remove,
    },
    CommandSpec {
        id: "sheet.move",
        title: "调整画布顺序",
        effect: Effect::Edit,
        params: &[
            req("sheet", ParamKind::Sheet, "画布 ID 或序号"),
            req("index", ParamKind::Index, "移到第几个位置（从 0 开始）"),
        ],
        run: sheet_fields::move_sheet,
    },
    CommandSpec {
        id: "pref.floatingToolbar",
        title: "设置浮动工具栏显示模式，桌面重启保留，独立会话仅本次有效",
        effect: Effect::View,
        params: &[req(
            "mode",
            ParamKind::Text,
            "always 始终显示，reclick 再次单击已选主题后显示，never 从不显示",
        )],
        run: |s, args| {
            let mode =
                text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
            if !Session::FLOATING_MODES.contains(&mode) {
                return Err(CommandError::BadArgs(format!(
                    "未知的浮动工具栏模式 {mode}"
                )));
            }
            s.set_preference("floatingToolbar", json!(mode))?;
            Ok(json!({"mode": mode}))
        },
    },
    CommandSpec {
        id: "pref.appearance",
        title: "设置外观模式（桌面持久化，不影响文档内容）",
        effect: Effect::View,
        params: &[req(
            "mode",
            ParamKind::Text,
            "外观模式：auto=跟随系统, default=浅色, dark=深色",
        )],
        run: |s, args| -> Result<Value, CommandError> {
            let mode = text(args, "mode")
                .filter(|v| Session::APPEARANCES.contains(v))
                .ok_or_else(|| {
                    CommandError::BadArgs("外观模式应为 auto、default 或 dark".into())
                })?;
            s.set_preference("appearance", json!(mode))?;
            Ok(json!({"mode": mode}))
        },
    },
    CommandSpec {
        id: "pref.defaultZoom",
        title: "设置新建和打开文档的默认缩放，已有标签页保持原比例。桌面重启保留，独立会话仅本次有效",
        effect: Effect::View,
        params: &[req(
            "percent",
            ParamKind::Index,
            "全部档位：50 80 100 120 150 200 300",
        )],
        run: |s, args| {
            let percent = index(args, "percent")
                .filter(|v| Session::DEFAULT_ZOOMS.contains(v))
                .ok_or_else(|| {
                    CommandError::BadArgs("percent 须为档位之一：50 80 100 120 150 200 300".into())
                })?;
            s.set_preference("defaultZoom", json!(percent))?;
            Ok(json!({"percent": percent}))
        },
    },
    CommandSpec {
        id: "pref.addTopicButton",
        title: "控制选中主题旁的加号，省略 enabled 则切换。桌面跨页保存，独立会话仅本次有效",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or_else(|| !s.add_topic_button());
            s.set_preference("addTopicButton", json!(enabled))?;
            Ok(json!({"enabled": enabled}))
        },
    },
    CommandSpec {
        id: "pref.updateReminder",
        title: "桌面启动时自动检查有没有新版本，默认打开，每天最多一次，只提示不下载。省略 enabled 则切换；填 skip 则不再提示那一版，不改开关",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("skip", ParamKind::Text, "不再提示的版本号，如 0.17"),
        ],
        run: updates::reminder,
    },
    CommandSpec {
        id: "pref.autoSave",
        title: "自动存回原文件，默认关闭。打开后窗口里停手几秒就保存有修改的文件，原文件在别处被改过时不覆盖。省略 enabled 则切换",
        effect: Effect::View,
        params: &[ENABLED],
        run: crate::auto_save::preference,
    },
    CommandSpec {
        id: "pref.markdownTitles",
        title: "在窗口里编辑标题时用 Markdown 写，默认关闭，省略 enabled 则切换。打开后编辑框里显示 Markdown 写法，画布上显示效果",
        effect: Effect::View,
        params: &[ENABLED],
        run: rich_title::preference,
    },
    CommandSpec {
        id: "pref.guideline",
        title: "始终显示智能辅助线，省略 enabled 则切换。开启时覆盖各标签页开关，关闭后恢复各页设置。桌面持久保存，独立会话仅本次有效",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or_else(|| !s.always_guideline());
            s.set_preference("guideline", json!(enabled))?;
            Ok(json!({"enabled": enabled, "visible": s.show_guideline()}))
        },
    },
    CommandSpec {
        id: "topic.smartGuideline",
        title: "当前标签页拖动主题时显示对齐提示，省略 enabled 则切换，不自动吸附",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s: &mut Session, args: &Args| -> Result<Value, CommandError> {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.smart_guideline);
            s.view.smart_guideline = enabled;
            Ok(json!({"enabled": enabled, "visible":s.show_guideline()}))
        },
    },
    CommandSpec {
        id: "map.overview",
        title: "显示或隐藏当前标签页的画布概览，省略 enabled 则切换。导图中可点击定位、拖动视口",
        effect: Effect::View,
        params: &[ENABLED],
        run: |s, args| {
            let enabled = flag(args, "enabled").unwrap_or(!s.view.overview);
            s.view.overview = enabled;
            Ok(json!({"enabled":enabled}))
        },
    },
    CommandSpec {
        id: "map.topicCount",
        title: "分别统计画布全部主题的标题和笔记（noteWords、noteCharacters），含折叠和附属主题。汉字逐字计，其他连续字母或数字计一词，字符数含空白",
        effect: Effect::Query,
        params: &[
            opt(
                "sheet",
                ParamKind::Sheet,
                "画布 ID 或序号，连接窗口默认当前画布，无窗口默认第一张",
            ),
            opt(
                "enabled",
                ParamKind::Bool,
                "连接窗口时是否显示统计，默认显示。无窗口时只返回统计结果",
            ),
        ],
        run: sheet_fields::topic_count,
    },
    CommandSpec {
        id: "map.coloredBranch",
        title: "开关彩虹分支或切换线色组，保留背景和主题样式。画布已有手动分支色覆盖时拒绝",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "value",
                ParamKind::Text,
                "none 关闭，bay 海湾、mist 松雾或 clay 陶土开启并按组轮换",
            ),
        ],
        run: palette::colored_branch,
    },
    CommandSpec {
        id: "map.background",
        title: "设置画布背景色，或应用一整套背景、主题和分支配色",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "value",
                ParamKind::Text,
                "#RRGGBB 或 #RRGGBBAA；省略 value 和 palette 则回到风格的背景",
            ),
            opt(
                "palette",
                ParamKind::Text,
                "内置配色 ID，如 bay、jade-tint；全部 ID 用 theme.colorTheme 的 list 查。保留手动背景及主题样式，与 value 互斥",
            ),
            OWN_STYLES,
        ],
        run: sheet_fields::background,
    },
    CommandSpec {
        id: "text.cjkFont",
        title: "中日韩字体",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("value", ParamKind::Text, "字体名；不填则清除画布的设置"),
        ],
        run: sheet_fields::cjk_font,
    },
    CommandSpec {
        id: "structure.unbalancedRightCount",
        title: "固定思维导图右侧主分支数并关闭自动平衡，保持分支顺序",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req(
                "count",
                ParamKind::Index,
                "右侧主分支数，从 0 到主分支总数，不能拆开外框或概要",
            ),
        ],
        run: structure::set_right_count,
    },
    CommandSpec {
        id: "map.balance",
        title: "思维导图自动左右平衡（关闭时恢复原手动分侧，首次关闭固定当前分侧）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt(
                "palette",
                ParamKind::Text,
                "可选，同时应用指定配色并开启自动平衡，可一步撤销",
            ),
        ],
        run: structure::balance,
    },
    CommandSpec {
        id: "map.taperedLine",
        title: "主分支线条渐细",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::tapered_line,
    },
    CommandSpec {
        id: "map.flexibleFloating",
        title: "灵活自由主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::flexible_floating,
    },
    CommandSpec {
        id: "map.topicOverlap",
        title: "主题层叠",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::topic_overlap,
    },
    CommandSpec {
        id: "map.autoColorFloating",
        title: "自动着色自由主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::auto_color_floating,
    },
    CommandSpec {
        id: "map.relLineFollowTopic",
        title: "联系线颜色跟随主题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: sheet_fields::rel_line_follow_topic,
    },
    CommandSpec {
        id: "map.compact",
        title: "切换画布紧凑布局（写入 compactLayoutModeLevel=Second，关闭时清除）",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: element_style::map_compact,
    },
    CommandSpec {
        id: "map.inlineMath",
        title: "标题里用 $…$ 写的简单数学式显示成上下标、分数和符号，标题本身不改；默认关",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: element_style::inline_math,
    },
    CommandSpec {
        id: "topic.moveInfo",
        title: "把主题上的一样信息移到另一个主题：标签、标记、笔记、链接、图片、任务或说明；copy 为 true 时留着原来的",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("target", ParamKind::Topic, "移到哪个主题"),
            req(
                "what",
                ParamKind::Text,
                "labels、markers、note、link、image、task 或 details",
            ),
            opt("copy", ParamKind::Bool, "留着原来的"),
        ],
        run: element_style::move_info,
    },
    CommandSpec {
        id: "note.background",
        title: "给笔记设底色，写笔记和看笔记时都看得到；不给 value 就去掉",
        effect: Effect::Edit,
        params: &[TOPIC, opt("value", ParamKind::Text, "#RRGGBB")],
        run: notes_ext::background,
    },
    CommandSpec {
        id: "app.tutorial",
        title: "打开或关闭分步教程：每一步在自己的导图里动手做，做对了自动进到下一步",
        effect: Effect::View,
        params: &[ENABLED],
        run: window_pref_ext::tutorial,
    },
    CommandSpec {
        id: "map.texture",
        title: "设置或清除画布背景纹理（org.xmind.ui.background-texture：grid/dots/none）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "style",
                ParamKind::Text,
                "纹理样式：grid、dots 或 none（清除）",
            ),
            opt("color", ParamKind::Text, "纹理颜色 #RRGGBB 或 #RRGGBBAA"),
            opt("opacity", ParamKind::Number, "不透明度 0.0–1.0"),
            opt(
                "density",
                ParamKind::Text,
                "纹理密度：sparse、normal 或 dense",
            ),
        ],
        run: element_style::map_texture,
    },
    CommandSpec {
        id: "map.backgroundImage",
        title: "用图片或 SVG 当画布背景，图片存进文件；千枝的画布、图片、PDF 和网页导出都会画，其他软件看不到",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "path",
                ParamKind::Path,
                "本地 png、jpg、gif、webp 或 svg 文件；已有背景图片时可以省略，只改后两项",
            ),
            opt(
                "fit",
                ParamKind::Text,
                "cover 铺满（默认）、contain 整张放进画面、tile 按原尺寸平铺并跟着画布移动",
            ),
            opt(
                "opacity",
                ParamKind::Number,
                "不透明度 0.0–1.0，默认 0.35，淡一些字才看得清",
            ),
            opt("clear", ParamKind::Bool, "true 去掉背景图片"),
        ],
        run: wallpaper::set,
    },
    CommandSpec {
        id: "task.displayInTopic",
        title: "切换画布上是否在主题中显示任务信息（写原版 topicTasksDisplay，布局输出任务信息行）",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: task_ext::task_display_in_topic,
    },
    CommandSpec {
        id: "task.globalSettings",
        title: "设置全局任务选项（跳过非工作日、隐藏创建者、项目日历名）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("skipNonWorkingDays", ParamKind::Bool, "是否跳过非工作日"),
            opt("hideCreator", ParamKind::Bool, "是否隐藏任务创建者"),
            opt("calendar", ParamKind::Text, "项目日历名称，空串清除"),
        ],
        run: task_ext::task_global_settings,
    },
    CommandSpec {
        id: "task.workingDays",
        title: "设置项目工作日日历（周工作日 0–6 与例外规则）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "workingDays",
                ParamKind::Json,
                "周工作日整数数组（0=周日..6=周六）",
            ),
            opt(
                "exceptions",
                ParamKind::Json,
                "例外规则对象数组 [{date, working, repeat?}]",
            ),
            opt("name", ParamKind::Text, "日历名称，空串清除"),
            opt("importIcs", ParamKind::Path, "从 .ics 文件导入非工作日事件"),
            opt(
                "exportIcs",
                ParamKind::Path,
                "把非工作日例外保存为 .ics 文件",
            ),
            OVERWRITE,
        ],
        run: task_ext::task_working_days,
    },
    CommandSpec {
        id: "map.watermark",
        title: "设置或清除画布水印（org.xmind.ui.watermark）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt("kind", ParamKind::Text, "text（默认）或 image"),
            opt("text", ParamKind::Text, "文字水印内容"),
            opt("src", ParamKind::Text, "图片水印资源地址"),
            opt("fontFamily", ParamKind::Text, "字体名"),
            opt("fontSize", ParamKind::Number, "字号 6–200"),
            opt("color", ParamKind::Text, "颜色 #RRGGBB 或 #RRGGBBAA"),
            opt("opacity", ParamKind::Number, "不透明度 0.0–1.0"),
            opt("rotation", ParamKind::Number, "旋转角度 -180–180"),
            opt("scale", ParamKind::Number, "缩放 0.1–5.0"),
            opt("density", ParamKind::Text, "密度：sparse、normal 或 dense"),
            opt(
                "forNew",
                ParamKind::Bool,
                "true 以后新建的导图都带上这张画布现有的文字水印，false 取消；给了它就不改这张画布",
            ),
        ],
        run: map_format::map_watermark,
    },
    CommandSpec {
        id: "map.globalFont",
        title: "设置或清除画布全局字体（fo:font-family）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt("value", ParamKind::Text, "字体名，空串或省略清除"),
        ],
        run: map_format::map_global_font,
    },
    CommandSpec {
        id: "map.branchLineWidth",
        title: "设置或清除画布全局分支线粗细及渐细开关",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "value",
                ParamKind::Text,
                "线宽如 2、2pt、thin/medium/thick，空串清除",
            ),
            opt("tapered", ParamKind::Bool, "是否开启渐细"),
        ],
        run: map_format::map_branch_line_width,
    },
    CommandSpec {
        id: "map.uniformLength",
        title: "切换画布统一同级主题长度",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_uniform_length,
    },
    CommandSpec {
        id: "map.freeBranch",
        title: "切换画布分支自由布局",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_free_branch,
    },
    CommandSpec {
        id: "map.handDrawn",
        title: "切换画布手绘风格",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_hand_drawn,
    },
    CommandSpec {
        id: "map.showBoundaryTitle",
        title: "切换是否显示外框标题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: map_format::map_show_boundary_title,
    },
    CommandSpec {
        id: "map.showRelTitle",
        title: "切换是否显示联系标题",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: advanced_style::map_show_rel_title,
    },
    CommandSpec {
        id: "text.colorFollowBranch",
        title: "开关主题文字颜色跟随分支",
        effect: Effect::Edit,
        params: &[TOPIC, ENABLED],
        run: advanced_style::text_color_follow_branch,
    },
    CommandSpec {
        id: "style.branchWidth",
        title: "设置或清除主题分支线粗细与渐细开关",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "线宽如 2、2pt、thin/medium/thick，空串清除",
            ),
            opt("tapered", ParamKind::Bool, "是否开启渐细"),
        ],
        run: advanced_style::style_branch_width,
    },
    CommandSpec {
        id: "style.branchColored",
        title: "设置或清除主题彩虹分支配色（none/bay/mist/clay）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "none、bay、mist 或 clay，省略或空串清除",
            ),
        ],
        run: advanced_style::style_branch_colored,
    },
    CommandSpec {
        id: "style.summary.shape",
        title: "设置或清除概要括号形状（org.xmind.summaryShape.*）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "概要主题 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名如 curly/bracket/angle，空串或省略清除",
            ),
        ],
        run: advanced_style::summary_shape,
    },
    CommandSpec {
        id: "style.summary.line",
        title: "设置或清除概要线条颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "概要主题 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: advanced_style::summary_line,
    },
    CommandSpec {
        id: "style.zone.fill",
        title: "设置或清除专区填充颜色、不透明度与填充方式",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: advanced_style::zone_fill,
    },
    CommandSpec {
        id: "style.zone.border",
        title: "设置或清除专区边框颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: advanced_style::zone_border,
    },
    CommandSpec {
        id: "style.grid.columns",
        title: "设置或清除网格列数（1–999）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("columns", ParamKind::Index, "网格列数 1–999，省略则清除"),
        ],
        run: advanced_style::grid_columns,
    },
    CommandSpec {
        id: "style.grid.cellAlign",
        title: "设置或清除网格单元格内容对齐方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "align",
                ParamKind::Text,
                "九宫格对齐如 top-left/center/bottom-right，空串或省略清除",
            ),
        ],
        run: advanced_style::grid_cell_align,
    },
    CommandSpec {
        id: "style.grid.cellFill",
        title: "设置或清除网格单元格填充颜色与填充方式",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: rich_elements::grid_cell_fill,
    },
    CommandSpec {
        id: "style.grid.cellBorder",
        title: "设置或清除网格单元格边框颜色、粗细与线型",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 1.5pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: rich_elements::grid_cell_border,
    },
    CommandSpec {
        id: "style.matrix.borders",
        title: "设置或清除矩阵单元格边框合并方式（merged/unmerged）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "value",
                ParamKind::Text,
                "merged 或 unmerged，省略或空串清除",
            ),
        ],
        run: rich_elements::matrix_borders,
    },
    CommandSpec {
        id: "note.richText",
        title: "写入富文本笔记（同步生成 plain/ops/realHTML），空 ops 移除笔记",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "ops",
                ParamKind::Json,
                "富文本操作数组 [{insert, attributes?}]，空数组清除",
            ),
        ],
        run: rich_elements::note_rich_text,
    },
    CommandSpec {
        id: "audio.remove",
        title: "移除主题上的语音备注扩展（保留包内共享资源）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: rich_elements::audio_remove,
    },
    CommandSpec {
        id: "insert.equation",
        title: "在主题上插入或更新数学方程（LaTeX）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("latex", ParamKind::Text, "LaTeX 方程内容"),
            opt("size", ParamKind::Text, "small/medium/large 或 pt 字号"),
        ],
        run: rich_elements::insert_equation,
    },
    CommandSpec {
        id: "equation.resize",
        title: "调整主题方程尺寸",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("width", ParamKind::Number, "新宽度（> 0）"),
            opt("height", ParamKind::Number, "新高度（> 0）"),
        ],
        run: rich_elements::equation_resize,
    },
    CommandSpec {
        id: "image.rotateLeft",
        title: "将主题图片逆时针旋转 90°（拒绝公式渲染图）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: rich_elements::image_rotate_left,
    },
    CommandSpec {
        id: "insert.embedLink",
        title: "插入网页嵌入链接：真实抓取目标页 oEmbed/og/iframe 元数据并打包缩略图，离线目标明确报错（fetch:false 显式离线插入），写入 href 与 linkPreview.mode=embed",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "完整 http:// 或 https:// 网址"),
            opt(
                "width",
                ParamKind::Number,
                "嵌入宽度 100–1920，默认 480；oEmbed 报告尺寸时优先采用",
            ),
            opt(
                "height",
                ParamKind::Number,
                "嵌入高度 100–1920，默认 271；oEmbed 报告尺寸时优先采用",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "是否真实抓取嵌入元数据，默认 true；目标不可达时整条命令报错回滚",
            ),
        ],
        run: rich_elements::insert_embed_link,
    },
    CommandSpec {
        id: "link.open",
        title: "打开/复制/编辑/移除链接：引擎层完成状态转换，系统打开与剪贴板如实交接 desktop 层（handoff 字段）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("action", ParamKind::Text, "open（默认）/copy/edit/remove"),
            opt("url", ParamKind::Text, "action=edit 时的新链接地址"),
            opt(
                "confirmed",
                ParamKind::Bool,
                "action=open 时确认已了解安全风险并放行打开",
            ),
            opt(
                "trust",
                ParamKind::Bool,
                "action=open 且 confirmed=true 时同时加入可信白名单",
            ),
        ],
        run: rich_elements::link_open,
    },
    CommandSpec {
        id: "gantt.open",
        title: "打开或关闭甘特图视图，返回当前画布的任务行与可见列",
        effect: Effect::View,
        params: &[SHEET, ENABLED],
        run: gantt::open,
    },
    CommandSpec {
        id: "gantt.columns",
        title: "查询或设置甘特图可见列顺序",
        effect: Effect::View,
        params: &[opt(
            "columns",
            ParamKind::Json,
            "可见列名数组（title/start/due/duration/progress/priority/assignees/status/dependencies）",
        )],
        run: gantt::columns,
    },
    CommandSpec {
        id: "gantt.navigate",
        title: "在甘特图单元格网格中移动焦点或全选任务行",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt("row", ParamKind::Index, "当前行号（从 0 开始）"),
            opt("column", ParamKind::Text, "当前列名"),
            opt("direction", ParamKind::Text, "移动方向：up/down/left/right"),
            opt("selectAll", ParamKind::Bool, "true 全选当前画布所有任务行"),
        ],
        run: gantt::navigate,
    },
    CommandSpec {
        id: "gantt.edit",
        title: "在甘特图中编辑任务（标题、起止日期、时长、进度、优先级、状态）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新任务标题"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("progress", ParamKind::Number, "进度百分比 0–100"),
            opt("priority", ParamKind::Index, "优先级 0–9"),
            opt("status", ParamKind::Text, "todo/done/cancelled"),
        ],
        run: gantt::edit,
    },
    CommandSpec {
        id: "gantt.quickEditDuration",
        title: "在甘特图中快速调整任务时长（支持绝对值或增减量，同步更新截止时间）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("duration", ParamKind::Index, "绝对时长（毫秒）"),
            opt("delta", ParamKind::Number, "时长增减量（毫秒，可为负）"),
        ],
        run: gantt::quick_edit_duration,
    },
    CommandSpec {
        id: "gantt.quickEditStart",
        title: "在甘特图中快速调整任务开始时间（支持绝对值或平移量，同步平移截止时间）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("start", ParamKind::Index, "绝对开始时间戳（毫秒）"),
            opt("delta", ParamKind::Number, "平移量（毫秒，可为负）"),
        ],
        run: gantt::quick_edit_start,
    },
    CommandSpec {
        id: "gantt.editByPanel",
        title: "通过右侧甘特图任务面板一次性编辑完整任务字段（含负责人与依赖）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("title", ParamKind::Text, "新任务标题"),
            opt("start", ParamKind::Index, "开始时间戳（毫秒）"),
            opt("due", ParamKind::Index, "截止时间戳（毫秒）"),
            opt("duration", ParamKind::Index, "时长（毫秒）"),
            opt("progress", ParamKind::Number, "进度百分比 0–100"),
            opt("priority", ParamKind::Index, "优先级 0–9"),
            opt("status", ParamKind::Text, "todo/done/cancelled"),
            opt("assignees", ParamKind::Json, "负责人字符串数组"),
            opt(
                "dependencies",
                ParamKind::Json,
                "依赖对象数组 [{id, type?}]",
            ),
        ],
        run: gantt::edit_by_panel,
    },
    CommandSpec {
        id: "gantt.linkTasks",
        title: "在甘特图中串联或解除两个任务的依赖关系（FS/SS/FF/SF）",
        effect: Effect::Edit,
        params: &[
            req("from", ParamKind::Topic, "前置任务主题 ID"),
            req("to", ParamKind::Topic, "后置任务主题 ID"),
            opt("type", ParamKind::Text, "依赖类型：FS（默认）/SS/FF/SF"),
            opt("unlink", ParamKind::Bool, "true 解除串联"),
        ],
        run: gantt::link_tasks,
    },
    CommandSpec {
        id: "gantt.summaryTask",
        title: "根据后代子任务汇总计算周期与进度（拒绝已有依赖的任务）",
        effect: Effect::Edit,
        params: &[TOPIC],
        run: gantt::summary_task,
    },
    CommandSpec {
        id: "gantt.exportPdf",
        title: "将当前画布的甘特图任务排期导出为 PDF 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .pdf 文件路径"),
            SHEET,
            OVERWRITE,
        ],
        run: gantt::export_pdf,
    },
    CommandSpec {
        id: "gantt.exportWeb",
        title: "把当前画布的甘特图导出为网页（.html）：能折叠、搜索、缩放，点任务看前后依赖",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "保存位置"), SHEET, OVERWRITE],
        run: gantt::export_web,
    },
    CommandSpec {
        id: "file.newFromTemplate",
        title: "从内置模板新建导图，或传 list=true 列出可用模板",
        effect: Effect::File,
        params: &[
            opt(
                "template",
                ParamKind::Text,
                "模板 ID，如 blank/project-plan/swot/okr 等",
            ),
            opt("title", ParamKind::Text, "可选自定义根主题与画布标题"),
            opt("list", ParamKind::Bool, "true 仅列出内置模板不替换当前文档"),
            DISCARD,
        ],
        run: file_ops::new_from_template,
    },
    CommandSpec {
        id: "file.newFromLibrary",
        title: "从内置图库新建导图，或传 list=true 列出图库条目",
        effect: Effect::File,
        params: &[
            opt(
                "item",
                ParamKind::Text,
                "图库条目 ID，如 decision-tree/study-roadmap 等",
            ),
            opt("title", ParamKind::Text, "可选自定义标题"),
            opt("list", ParamKind::Bool, "true 仅列出图库条目不替换当前文档"),
            DISCARD,
        ],
        run: file_ops::new_from_library,
    },
    CommandSpec {
        id: "file.fileCache",
        title: "管理本地文件缓存快照（支持磁盘持久化与崩溃恢复：list/snapshot/autoBackup/restore/clear）",
        effect: Effect::File,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/snapshot/autoBackup/restore/clear",
            ),
            opt("id", ParamKind::Text, "action=restore 时要取回的缓存 ID"),
            opt("title", ParamKind::Text, "action=snapshot 时的备份标题"),
            opt(
                "cacheDir",
                ParamKind::Path,
                "可选持久化缓存目录（写入磁盘 .xmind 与索引，支持跨重启崩溃恢复）",
            ),
            DISCARD,
        ],
        run: file_ops::file_cache,
    },
    CommandSpec {
        id: "file.setPassword",
        title: "设置、修改或移除文件密码与密码提示（可撤销，只读文件拒绝）",
        effect: Effect::Edit,
        params: &[
            opt("password", ParamKind::Text, "新密码（设置或修改时必填）"),
            opt(
                "currentPassword",
                ParamKind::Text,
                "已有密码时须提供当前密码校验",
            ),
            opt("hint", ParamKind::Text, "可选密码提示"),
            opt("remove", ParamKind::Bool, "true 移除密码保护"),
        ],
        run: file_ops::set_password,
    },
    CommandSpec {
        id: "file.openEncrypted",
        title: "打开加密或密码保护的导图文件，支持查询密码提示（hintOnly）与密码验证",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "文件路径"),
            opt("password", ParamKind::Text, "打开密码"),
            opt(
                "hintOnly",
                ParamKind::Bool,
                "true 仅查看加密状态与密码提示不替换当前文档",
            ),
            DISCARD,
        ],
        run: file_ops::open_encrypted,
    },
    CommandSpec {
        id: "file.localHistory",
        title: "查看本机保存历史、比较主题差异、恢复到新的未保存标签页或清除历史",
        effect: Effect::File,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）列出版本，compare 比较当前内容，copy 恢复为副本，clear 删除这个文件的全部历史版本（删了找不回，要先得到用户同意）",
            ),
            opt(
                "version",
                ParamKind::Text,
                "compare 和 copy 需要 list 返回的版本 id",
            ),
        ],
        run: crate::local_history::run,
    },
    CommandSpec {
        id: "file.versionHistory",
        title: "查看、创建或恢复持久化文档版本历史快照（list/create/restore）",
        effect: Effect::File,
        params: &[
            opt("action", ParamKind::Text, "list（默认）/create/restore"),
            opt("label", ParamKind::Text, "action=create 时的版本备注"),
            opt("version", ParamKind::Text, "action=restore 时的版本 ID"),
            opt(
                "docKey",
                ParamKind::Text,
                "可选文档标识键（跨会话关联版本链）",
            ),
            opt("storeDir", ParamKind::Path, "可选持久化仓库目录"),
            DISCARD,
        ],
        run: file_ops::version_history,
    },
    CommandSpec {
        id: "file.closeFile",
        title: "关闭当前文件，存在未保存或未同步修改时返回警告确认",
        effect: Effect::File,
        params: &[DISCARD],
        run: file_ops::close_file,
    },
    CommandSpec {
        id: "file.repairOpen",
        title: "尝试修复并打开损坏的导图文件，重建可恢复的主题结构",
        effect: Effect::File,
        params: &[req("path", ParamKind::Path, "待修复的文件路径"), DISCARD],
        run: file_ops::repair_open,
    },
    CommandSpec {
        id: "file.openAttachment",
        title: "将主题包内附件提取保存到本地，saveAndOpen 时真实经平台层发起系统打开（macOS open / Windows start / xdg-open）并反馈启动结果，启动失败如实返回 openError；目标应用是否完成打开属系统行为无法核实时 openVerifiedInGui 恒为 false",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "附件保存目标路径"),
            opt("mode", ParamKind::Text, "saveAndOpen（默认）或 saveOnly"),
            opt("confirmed", ParamKind::Bool, "确认高危附件风险并放行打开"),
            opt("trust", ParamKind::Bool, "同时将该目标加入可信白名单"),
            opt(
                "opener",
                ParamKind::Text,
                "显式指定打开器可执行文件路径（测试/集成用），缺省按平台选择 open/start/xdg-open",
            ),
            OVERWRITE,
        ],
        run: file_ops::open_attachment,
    },
    CommandSpec {
        id: "file.securityPrompt",
        title: "检查本地文件或外部链接的安全风险并管理可信白名单",
        effect: Effect::View,
        params: &[
            opt("target", ParamKind::Text, "待检查的 URL 或本地文件路径"),
            opt("topic", ParamKind::Topic, "或指定带链接的主题 ID"),
            opt("trust", ParamKind::Bool, "true 将当前目标加入可信列表"),
            opt("clearTrusted", ParamKind::Bool, "true 清空可信列表"),
        ],
        run: import_ext::security_prompt,
    },
    CommandSpec {
        id: "import.otherMindMap",
        title: "导入其他思维导图格式（MindManager/FreeMind/OPML/MindNode/MindMaster/iThoughts/MindMeister/Lighten）为新画布",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, "导入文件路径，与 text 二选一"),
            opt("text", ParamKind::Text, "导入文本内容，与 path 二选一"),
            opt(
                "format",
                ParamKind::Text,
                "格式名，如 freemind/opml/mindmanager/mindnode/auto",
            ),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_other_mindmap,
    },
    CommandSpec {
        id: "import.textBundle",
        title: "导入 TextBundle（.textbundle 目录或 .textpack 压缩包）为新画布",
        effect: Effect::Edit,
        params: &[
            req(
                "path",
                ParamKind::Path,
                ".textbundle 目录或 .textpack 文件路径",
            ),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_text_bundle,
    },
    CommandSpec {
        id: "import.word",
        title: "导入 Word（.docx）文档按标题和段落层级生成新画布",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, ".docx 文件路径"),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: import_ext::import_word,
    },
    CommandSpec {
        id: "import.customTheme",
        title: "导入自定义风格（.xtheme JSON）并可选应用到画布",
        effect: Effect::Edit,
        params: &[
            opt("path", ParamKind::Path, ".xtheme 文件路径，与 text 二选一"),
            opt("text", ParamKind::Text, "风格 JSON 字符串，与 path 二选一"),
            opt("name", ParamKind::Text, "风格名称"),
            opt("apply", ParamKind::Bool, "是否立即应用到画布，默认 true"),
            SHEET,
        ],
        run: import_ext::import_custom_theme,
    },
    CommandSpec {
        id: "import.template",
        title: "导入 Xmind 模板文件（.xmt/.xmind）的全部画布到当前文档",
        effect: Effect::Edit,
        params: &[
            req("path", ParamKind::Path, "模板文件路径"),
            opt("title", ParamKind::Text, "覆盖第一张导入画布的名称"),
        ],
        run: import_ext::import_template,
    },
    CommandSpec {
        id: "import.dragFile",
        title: "拖入本地文件在父主题下新建带文件链接/附件元数据的子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            req("path", ParamKind::Path, "拖入的本地文件路径"),
            opt("mode", ParamKind::Text, "link（默认）或 attachment"),
            opt("title", ParamKind::Text, "子主题标题，默认文件名"),
        ],
        run: import_ext::drag_file,
    },
    CommandSpec {
        id: "import.dragFolder",
        title: "拖入本地文件夹在父主题下新建带文件夹链接的子主题",
        effect: Effect::Edit,
        params: &[
            req("parent", ParamKind::Topic, "父主题 ID"),
            req("path", ParamKind::Path, "拖入的本地文件夹路径"),
            opt("title", ParamKind::Text, "子主题标题，默认文件夹名"),
        ],
        run: import_ext::drag_folder,
    },
    CommandSpec {
        id: "import.pasteContent",
        title: "粘贴外部缩进文本、Excel 表格或图片，在父主题下生成主题子树",
        effect: Effect::Edit,
        params: &[
            req(
                "parent",
                ParamKind::TopicSelection,
                "父主题 ID，或同一画布上的一组 ID，每个下面各放一份",
            ),
            opt("text", ParamKind::Text, "多行缩进文本或列表"),
            opt(
                "html",
                ParamKind::Text,
                "同一份内容的网页格式：标题、列表的层级和链接、粗体等格式会保留；没有这些内容时按 text 处理",
            ),
            opt("image", ParamKind::Text, "图片资源地址或路径"),
            opt(
                "table",
                ParamKind::Text,
                "text 是用 Tab 隔开的表格时怎么变：levels 一列一级，records 一行一个主题、第一行当表头，off 当普通文字；默认 auto 自己判断",
            ),
        ],
        run: import_ext::paste_content,
    },
    CommandSpec {
        id: "export.customTheme",
        title: "将指定画布风格导出为 .xtheme 文件",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出 .xtheme 文件路径"),
            opt("title", ParamKind::Text, "导出的风格标题"),
            SHEET,
            OVERWRITE,
        ],
        run: import_ext::export_custom_theme,
    },
    CommandSpec {
        id: "export.image.content",
        title: "查询或设置图片导出内容范围（currentSheet/allSheets/branch）",
        effect: Effect::View,
        params: &[opt(
            "content",
            ParamKind::Text,
            "currentSheet（默认）、allSheets 或 branch",
        )],
        run: export_edit_ext::image_content,
    },
    CommandSpec {
        id: "export.image.branding",
        title: "开关图片导出品牌标识并设置标识文字与位置",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("text", ParamKind::Text, "品牌文字"),
            opt(
                "position",
                ParamKind::Text,
                "bottomRight（默认）/bottomLeft/bottomCenter",
            ),
        ],
        run: export_edit_ext::image_branding,
    },
    CommandSpec {
        id: "export.image.splitByMainBranch",
        title: "按主分支将当前画布拆分为多张独立图片导出到目录",
        effect: Effect::File,
        params: &[
            req("directory", ParamKind::Path, "输出目录路径"),
            opt("format", ParamKind::Text, "png（默认）、jpeg 或 svg"),
            SHEET,
            OVERWRITE,
        ],
        run: export_edit_ext::split_by_main_branch,
    },
    CommandSpec {
        id: "export.removeWatermark",
        title: "开关导出时移除画布水印",
        effect: Effect::View,
        params: &[ENABLED, SHEET],
        run: export_edit_ext::remove_watermark,
    },
    CommandSpec {
        id: "export.branch",
        title: "将指定主题及其子树单独导出为图片（png/jpeg/svg）或文本（markdown/opml）",
        effect: Effect::File,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "输出文件路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg/markdown/opml"),
            OVERWRITE,
        ],
        run: export_edit_ext::export_branch,
    },
    CommandSpec {
        id: "export.zone",
        title: "将指定专区按边界裁切导出为 png/jpeg/svg 图片或 pdf/docx/xlsx/pptx/markdown 文档",
        effect: Effect::File,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            req("path", ParamKind::Path, "输出图片路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg"),
            OVERWRITE,
        ],
        run: export_edit_ext::export_zone,
    },
    CommandSpec {
        id: "export.copyAsImage",
        title: "将画布或指定分支渲染为内存图片（base64 dataUrl）供复制",
        effect: Effect::View,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "可选分支主题 ID，省略渲染整张画布",
            ),
            opt("format", ParamKind::Text, "png（默认）或 svg"),
            SHEET,
            opt(
                "clipboard",
                ParamKind::Bool,
                "true 时尝试把 PNG 写入系统剪贴板（macOS 经 osascript），结果如实回报",
            ),
        ],
        run: export_edit_ext::copy_as_image,
    },
    CommandSpec {
        id: "edit.autofill",
        title: "自动填充：缺省为序列填充（数字/字母/星期/月份/季度）；action 驱动系统资料语义——saveProfile/fill/capabilities/clearProfiles，联系人等资料存偏好持久化，密码/信用卡类默认拒绝（敏感资料须显式 allowSecrets），平台系统授权接口接通前如实回报不可用",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "种子主题 ID：序列填充与 fill 必填，profile 管理不需要",
            ),
            opt("count", ParamKind::Index, "序列填充：生成数量 1–50，默认 3"),
            opt(
                "pattern",
                ParamKind::Text,
                "序列填充：auto（默认）/number/alpha/weekday/month/quarter",
            ),
            opt(
                "target",
                ParamKind::Text,
                "序列填充：children（默认）或 siblings",
            ),
            opt(
                "action",
                ParamKind::Text,
                "资料填充：saveProfile/fill/capabilities/clearProfiles",
            ),
            opt(
                "profile",
                ParamKind::Json,
                "saveProfile：含 kind 的资料对象",
            ),
            opt("profileKind", ParamKind::Text, "fill：资料类别"),
            opt(
                "allowSecrets",
                ParamKind::Bool,
                "显式选择加入后才允许存取密码/信用卡类敏感资料",
            ),
        ],
        run: edit_ext::autofill,
    },
    CommandSpec {
        id: "link.refresh",
        title: "刷新链接内容：fetch:true 时真实重新抓取网页并把标题/描述/预览图写入 linkPreview 扩展（预览图打包进文件包）；目标不可达明确报错，可撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "fetch",
                ParamKind::Bool,
                "网页链接是否真实发起 HTTP 抓取，默认 false 时仅校验可达性",
            ),
        ],
        run: media_elements::link_refresh,
    },
    CommandSpec {
        id: "insert.attachment",
        title: "向主题插入附件引用与元数据（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "本地文件路径，与 name 二选一"),
            opt("name", ParamKind::Text, "虚拟附件文件名，与 path 二选一"),
            opt("content", ParamKind::Text, "可选文本内容用于计算大小"),
        ],
        run: media_elements::insert_attachment,
    },
    CommandSpec {
        id: "insert.audioNote",
        title: "向主题插入语音备注（org.xmind.ui.audionotes，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "可选本地音频文件路径"),
            opt("title", ParamKind::Text, "语音备注标题，默认「语音备注」"),
            opt("durationMs", ParamKind::Index, "时长毫秒数，默认 5000"),
        ],
        run: media_elements::insert_audio_note,
    },
    CommandSpec {
        id: "audio.play",
        title: "控制语音备注播放：引擎层真实校验包内音频资源并解析格式与真实时长（wav/mp3/m4a/ogg/flac），维护播放/暂停/停止/位置状态；真实音频输出属系统层，返回 playbackHandoff 如实汇报边界",
        effect: Effect::View,
        params: &[
            TOPIC,
            opt("action", ParamKind::Text, "play（默认）/pause/stop/status"),
            opt("speed", ParamKind::Number, "播放倍速 0.5–2.0，默认 1.0"),
            opt(
                "positionMs",
                ParamKind::Number,
                "播放位置毫秒；pause 时未给则保持上次位置，stop 归零",
            ),
        ],
        run: media_elements::audio_play,
    },
    CommandSpec {
        id: "marker.custom",
        title: "自定义标记管理：import 导入 png/jpg/svg/xrb 真实打包进文件包并登记 customMarkerGroups，apply 应用（组内互斥），createGroup/renameGroup/deleteGroup/move 管理分组；无 action 时按 name+color 生成程序化矢量徽标并应用（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt(
                "topic",
                ParamKind::Topic,
                "apply 或无 action 形态下的目标主题",
            ),
            opt("sheet", ParamKind::Sheet, "分组操作的画布，默认第一张"),
            opt(
                "action",
                ParamKind::Text,
                "import/apply/createGroup/renameGroup/deleteGroup/move/list；省略时为兼容形态：按 name+color 定义并应用",
            ),
            opt(
                "path",
                ParamKind::Path,
                "import：png/jpg/svg/xrb 图片路径，字节真实打包",
            ),
            opt("name", ParamKind::Text, "标记显示名（缺省取文件名）"),
            opt(
                "id",
                ParamKind::Text,
                "自定义标记 ID，缺省按名称生成 custom-<slug>",
            ),
            opt(
                "group",
                ParamKind::Text,
                "import/createGroup/renameGroup/deleteGroup 的分组名，默认 custom",
            ),
            opt("newName", ParamKind::Text, "renameGroup 的新分组名"),
            opt("toGroup", ParamKind::Text, "move 的目标分组"),
            opt("markerId", ParamKind::Text, "apply/move 的标记 ID"),
            opt(
                "force",
                ParamKind::Bool,
                "deleteGroup：标记仍被引用时确认删除并清除引用",
            ),
            opt(
                "overwrite",
                ParamKind::Bool,
                "import：同名标记已存在时确认覆盖",
            ),
            opt(
                "color",
                ParamKind::Text,
                "兼容形态：程序化徽标颜色，默认 #4F46E5",
            ),
        ],
        run: media_elements::marker_custom,
    },
    CommandSpec {
        id: "marker.legend",
        title: "画布标记图例：真实统计画布使用的标记及次数生成条目（entries），enabled 显隐，x/y 移动位置，marker+description 写说明；可见且画布用到标记时导出（SVG/PNG/PDF）真实绘制图例（renderedByExport），桌面画布尚未绘制，在 renderHandoff 如实汇报（可撤销）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            ENABLED,
            opt("x", ParamKind::Number, "图例横坐标（与 y 任一给出即移动）"),
            opt("y", ParamKind::Number, "图例纵坐标"),
            opt("marker", ParamKind::Text, "可选标记 ID，用于写入说明"),
            opt("description", ParamKind::Text, "与 marker 同传的图例说明"),
        ],
        run: media_elements::marker_legend,
    },
    CommandSpec {
        id: "insert.sticker",
        title: "向主题插入内置贴纸（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("sticker", ParamKind::Text, "贴纸 ID"),
            opt("width", ParamKind::Index, "宽度，默认 64"),
            opt("height", ParamKind::Index, "高度，默认 64"),
        ],
        run: media_elements::insert_sticker,
    },
    CommandSpec {
        id: "insert.illustration",
        title: "向主题插入内置插画（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("illustration", ParamKind::Text, "插画 ID"),
            opt("width", ParamKind::Index, "宽度，默认 160"),
            opt("height", ParamKind::Index, "高度，默认 120"),
        ],
        run: media_elements::insert_illustration,
    },
    CommandSpec {
        id: "insert.localImage",
        title: "向主题插入本地图片（png/jpg/jpeg/svg/gif/webp，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("path", ParamKind::Path, "本地图片路径"),
            opt("width", ParamKind::Index, "可选显示宽度"),
            opt("height", ParamKind::Index, "可选显示高度"),
        ],
        run: media_elements::insert_local_image,
    },
    CommandSpec {
        id: "image.crop",
        title: "裁剪主题图片。比例总是对着原图算，原图留在文件里，可以重新裁或恢复",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "left",
                ParamKind::Number,
                "从左边裁掉原图宽度的多少，0–1，省略则不变",
            ),
            opt(
                "top",
                ParamKind::Number,
                "从上边裁掉原图高度的多少，0–1，省略则不变",
            ),
            opt(
                "right",
                ParamKind::Number,
                "从右边裁掉原图宽度的多少，0–1，省略则不变",
            ),
            opt(
                "bottom",
                ParamKind::Number,
                "从下边裁掉原图高度的多少，0–1，省略则不变",
            ),
            opt("reset", ParamKind::Bool, "true 恢复原图"),
        ],
        run: image_crop::crop,
    },
    CommandSpec {
        id: "image.change",
        title: "替换主题图片资源：真实读字节、校验格式、打包进文件包并更新引用；尺寸缺省自动取真实解码尺寸；旧资源按数据不丢原则保留（拒绝公式渲染图，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("path", ParamKind::Path, "新本地图片路径，与 src 二选一"),
            opt("src", ParamKind::Text, "新图片资源地址，与 path 二选一"),
            opt("width", ParamKind::Index, "可选新宽度"),
            opt("height", ParamKind::Index, "可选新高度"),
        ],
        run: link_image::image_change,
    },
    CommandSpec {
        id: "insert.webVideo",
        title: "嵌入网页视频：真实抓取 og:video 播放入口与缩略图并打包进文件包，离线目标明确报错（fetch:false 显式离线插入），可撤销",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("url", ParamKind::Text, "http:// 或 https:// 视频网址"),
            opt("width", ParamKind::Index, "播放器宽度，默认 560"),
            opt("height", ParamKind::Index, "播放器高度，默认 315"),
            opt("autoplay", ParamKind::Bool, "是否自动播放，默认 false"),
            opt(
                "thumbnail",
                ParamKind::Text,
                "可选手动缩略图地址（优先于 og:image）",
            ),
            opt(
                "fetch",
                ParamKind::Bool,
                "是否真实抓取视频元数据与缩略图，默认 true；目标不可达时整条命令报错回滚",
            ),
        ],
        run: rich_elements::insert_web_video,
    },
    CommandSpec {
        id: "outline.insertElements",
        title: "在大纲视图中向主题插入笔记/标签/待办/任务/链接/附件/语音/标记/图片/方程（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req(
                "kind",
                ParamKind::Text,
                "note/label/todo/task/webLink/topicLink/attachment/audioNote/marker/image/equation",
            ),
            opt("value", ParamKind::Text, "元素内容或目标标识"),
        ],
        run: tools_ext::outline_insert_elements,
    },
    CommandSpec {
        id: "pitch.presenterView",
        title: "开关演说者视图并返回当前页、下一页及演讲备注",
        effect: Effect::View,
        params: &[
            ENABLED,
            SHEET,
            opt("slide", ParamKind::Index, "指定预览幻灯片序号"),
        ],
        run: tools_ext::pitch_presenter_view,
    },
    CommandSpec {
        id: "pitch.preview",
        title: "生成当前画布的演说模式幻灯片预览列表",
        effect: Effect::View,
        params: &[SHEET, opt("limit", ParamKind::Index, "最多返回的幻灯片数")],
        run: tools_ext::pitch_preview,
    },
    CommandSpec {
        id: "pitch.video",
        title: "把演说录成视频：每页停几秒，画面和演说版 PDF 一样；.json 则写出分镜脚本",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出文件路径"),
            SHEET,
            opt(
                "secondsPerSlide",
                ParamKind::Index,
                "每页停留秒数 1–60，默认 4",
            ),
            opt("fps", ParamKind::Index, "帧率 1–60，默认 30"),
            opt(
                "h264",
                ParamKind::Bool,
                "电脑上有 ffmpeg 时编成 H.264，手机和网站都认；没有就用自带的封装",
            ),
            OVERWRITE,
        ],
        run: tools_ext::pitch_video,
    },
    CommandSpec {
        id: "gantt.exportImage",
        title: "将当前画布的甘特图导出为 PNG/JPEG/SVG 图片",
        effect: Effect::File,
        params: &[
            req("path", ParamKind::Path, "输出图片路径"),
            opt("format", ParamKind::Text, "png/jpeg/svg"),
            SHEET,
            OVERWRITE,
        ],
        run: tools_ext::gantt_export_image,
    },
    CommandSpec {
        id: "tools.mapShot",
        title: "使用画框、长宽比与阴影参数截取导图（Map Shot）并可选保存",
        effect: Effect::File,
        params: &[
            SHEET,
            opt("path", ParamKind::Path, "可选保存 .png 路径"),
            opt("frame", ParamKind::Text, "none/small/medium/large"),
            opt("aspectRatio", ParamKind::Text, "auto/1:1/4:3/16:9/3:4/9:16"),
            opt("shadow", ParamKind::Bool, "是否启用阴影，默认 true"),
            OVERWRITE,
        ],
        run: tools_ext::map_shot,
    },
    CommandSpec {
        id: "tools.mergeFiles",
        title: "合并多个 .xmind 文件为多张画布或合并到当前画布，可选生成目录画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            req("paths", ParamKind::Json, "待合并的 .xmind 文件路径数组"),
            opt("mode", ParamKind::Text, "sheets（默认）或 currentSheet"),
            opt(
                "createToc",
                ParamKind::Bool,
                "mode=sheets 时是否生成目录画布",
            ),
            SHEET,
        ],
        run: tools_ext::merge_files,
    },
    CommandSpec {
        id: "tools.dataMasking",
        title: "对敏感信息或全文进行隐私打码（支持输出独立脱敏 .xmind 文件，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选单个分支主题 ID"),
            opt(
                "level",
                ParamKind::Text,
                "sensitive（默认，邮箱、电话、证件号、车牌、密钥，和「密码：」「姓名：」「地址：」后面的字）或 strict（全文打码）",
            ),
            opt(
                "words",
                ParamKind::Text,
                "另外要盖住的词，例如公司名和项目代号，用逗号或换行隔开，英文不分大小写",
            ),
            opt(
                "inPlace",
                ParamKind::Bool,
                "true 原地脱敏，默认 false 生成脱敏副本",
            ),
            opt(
                "path",
                ParamKind::Path,
                "可选：直接输出为独立的脱敏 .xmind 文件（不含原明文画布与敏感附件）",
            ),
            opt("overwrite", ParamKind::Bool, "输出路径已存在时是否允许覆盖"),
            SHEET,
        ],
        run: tools_ext::data_masking,
    },
    CommandSpec {
        id: "tools.quickEntry",
        title: "通过快捷输入将多行内容快速追加为子主题（可撤销）",
        effect: Effect::Edit,
        params: &[
            req(
                "text",
                ParamKind::Text,
                "快速记录的文本（按行拆分生成主题）",
            ),
            opt(
                "parent",
                ParamKind::Topic,
                "目标父主题，默认当前画布中心主题",
            ),
            SHEET,
        ],
        run: theme_ext::quick_entry,
    },
    CommandSpec {
        id: "theme.skeleton",
        title: "应用内置骨架（含手绘骨架，可撤销）",
        effect: Effect::Edit,
        params: &[
            req(
                "skeleton",
                ParamKind::Text,
                "骨架名，如 mindMap-classic/mindMap-handDrawn/logic-right/org-down 等",
            ),
            SHEET,
            OWN_STYLES,
        ],
        run: theme_ext::theme_skeleton,
    },
    CommandSpec {
        id: "theme.colorTheme",
        title: "应用内置或自定义配色方案到画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt(
                "id",
                ParamKind::Text,
                "配色方案 ID：bay、jade-tint 等内置方案，或自定义 ID。不列清单时必填",
            ),
            opt(
                "list",
                ParamKind::Bool,
                "只列出全部内置配色的 ID、名字、分组和颜色，不改导图",
            ),
            SHEET,
            OWN_STYLES,
        ],
        run: theme_ext::theme_color_theme,
    },
    CommandSpec {
        id: "theme.smartColorTheme",
        title: "根据主色种子自动生成智能配色方案并应用到画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("seed", ParamKind::Text, "#RRGGBB 主色，默认 #2563EB"),
            SHEET,
            OWN_STYLES,
        ],
        run: theme_ext::theme_smart_color_theme,
    },
    CommandSpec {
        id: "theme.createColorTheme",
        title: "新建或编辑 6 色自定义配色方案",
        effect: Effect::View,
        params: &[
            req("name", ParamKind::Text, "配色方案名称"),
            req("colors", ParamKind::Json, "6 个 #RRGGBB 颜色组成的数组"),
            opt("id", ParamKind::Text, "可选已有 ID，用于编辑覆盖"),
        ],
        run: theme_ext::theme_create_color_theme,
    },
    CommandSpec {
        id: "theme.favoriteColor",
        title: "收藏或取消收藏配色方案",
        effect: Effect::View,
        params: &[req("id", ParamKind::Text, "配色方案 ID"), ENABLED],
        run: theme_ext::theme_favorite_color,
    },
    CommandSpec {
        id: "theme.customTheme",
        title: "创建或更新自定义风格并可选应用到当前画布（可撤销）",
        effect: Effect::Edit,
        params: &[
            req("name", ParamKind::Text, "自定义风格名称"),
            opt("id", ParamKind::Text, "可选风格 ID"),
            opt("background", ParamKind::Text, "画布背景色，默认 #FFFFFF"),
            opt("primaryColor", ParamKind::Text, "主色，默认 #2563EB"),
            opt(
                "properties",
                ParamKind::Json,
                "各类对象的样式 {类: {键: 值}}，类如 centralTopic/mainTopic/subTopic/boundary/relationship/map，可先用 theme.themeEditor.preview 试",
            ),
            opt(
                "apply",
                ParamKind::Bool,
                "是否立即应用到当前画布，默认 true",
            ),
            SHEET,
        ],
        run: theme_ext::theme_custom_theme,
    },
    CommandSpec {
        id: "theme.createFromCurrent",
        title: "基于当前画布的风格创建新的自定义风格快照",
        effect: Effect::View,
        params: &[opt("name", ParamKind::Text, "自定义风格名称"), SHEET],
        run: theme_ext::theme_create_from_current,
    },
    CommandSpec {
        id: "theme.customList",
        title: "列出已保存的自定义风格，或按 applyId 切换到指定风格（可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("applyId", ParamKind::Text, "可选要应用的自定义风格 ID"),
            SHEET,
            OWN_STYLES,
        ],
        run: theme_ext::theme_custom_list,
    },
    CommandSpec {
        id: "theme.clearOwnStyles",
        title: "让主题跟回画布风格：清掉主题自己改过的颜色或全部样式（可撤销）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            opt(
                "scope",
                ParamKind::Text,
                "colors（默认）只清颜色；shapes 只清形状和线形；all 清掉全部自己改的样式",
            ),
        ],
        run: own_style::clear_all,
    },
    CommandSpec {
        id: "theme.themeEditor.preview",
        title: "预览风格：把改动并进当前风格，画在小样图上返回图片，不改导图",
        effect: Effect::Query,
        params: &[
            opt(
                "category",
                ParamKind::Text,
                "properties 只写一类时是哪一类：topic（默认，即分支主题）/central/main/sub/floating/callout/summaryTopic/boundary/relationship/summary/map",
            ),
            ENABLED,
            opt(
                "properties",
                ParamKind::Json,
                "要试的样式：{键: 值}，或 {类: {键: 值}}，如 {\"mainTopic\": {\"svg:fill\": \"#FFEEDD\"}}",
            ),
            opt(
                "id",
                ParamKind::Text,
                "从哪个自定义风格开始，默认当前画布的风格",
            ),
            SHEET,
        ],
        run: theme_sample::preview,
    },
    CommandSpec {
        id: "theme.defaultForNew",
        title: "指定新建导图用的骨架与配色，或打开、关闭它。沿用上次的风格用 pref.lastTheme",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("skeleton", ParamKind::Text, "记录的默认骨架名"),
            opt("colorTheme", ParamKind::Text, "记录的默认配色方案 ID"),
        ],
        run: structure_ext::theme_default_for_new,
    },
    CommandSpec {
        id: "structure.treeTable",
        title: "将主题结构切换为树型表格（leftTitle/topTitle/rightTitle/bottomTitle，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "leftTitle（默认）/topTitle/rightTitle/bottomTitle",
            ),
            SHEET,
        ],
        run: structure_ext::structure_tree_table,
    },
    CommandSpec {
        id: "structure.treeTable.columnWidth",
        title: "设置树型表格一整列的宽度，太长的字自动折行。写进这一列各主题的宽度，Xmind 也认",
        effect: Effect::Edit,
        params: &[
            req(
                "topic",
                ParamKind::Topic,
                "这一列里的任意一个主题，要正好占一列；标题在左或右时也可以是表格标题",
            ),
            opt(
                "width",
                ParamKind::Index,
                "列宽，40–3000；省略则回到自动宽度",
            ),
        ],
        run: table_columns::width,
    },
    CommandSpec {
        id: "structure.matrix",
        title: "将主题结构切换为矩阵图（row/column，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "row（默认）或 column"),
            SHEET,
        ],
        run: structure_ext::structure_matrix,
    },
    CommandSpec {
        id: "structure.grid",
        title: "将主题结构切换为网格（standard/brainstorming，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "standard（默认）或 brainstorming",
            ),
            SHEET,
        ],
        run: structure_ext::structure_grid,
    },
    CommandSpec {
        id: "structure.mindMap",
        title: "将主题结构切换为思维导图（balanced/clockwise/anticlockwise/unbalanced/unbalancedSymmetric，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "clockwise（默认）/balanced/anticlockwise/unbalanced/unbalancedSymmetric",
            ),
            SHEET,
        ],
        run: structure_ext::structure_mind_map,
    },
    CommandSpec {
        id: "structure.logic",
        title: "将主题结构切换为逻辑图（right/left，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "right（默认）或 left"),
            SHEET,
        ],
        run: structure_ext::structure_logic,
    },
    CommandSpec {
        id: "structure.brace",
        title: "将主题结构切换为括号图（right/left，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "right（默认）或 left"),
            SHEET,
        ],
        run: structure_ext::structure_brace,
    },
    CommandSpec {
        id: "structure.org",
        title: "将主题结构切换为组织结构图（down/up，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt("variant", ParamKind::Text, "down（默认）或 up"),
            SHEET,
        ],
        run: structure_ext::structure_org,
    },
    CommandSpec {
        id: "structure.tree",
        title: "将主题结构切换为树形图（right/left/branchAlignedLeft/branchAlignedRight 及 Btt 变体，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "right（默认）/left/rightBtt/leftBtt/branchAlignedLeft/branchAlignedRight/branchAlignedLeftBtt/branchAlignedRightBtt",
            ),
            SHEET,
        ],
        run: structure_ext::structure_tree,
    },
    CommandSpec {
        id: "structure.timeline",
        title: "将主题结构切换为时间轴（horizontal/horizontalRtl/horizontalUp/horizontalDown/sidedHorizontal/vertical 等，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "horizontal（默认）/horizontalRtl/horizontalUp/horizontalDown/sidedHorizontal/sidedHorizontalRtl/vertical/verticalBtt/throughVertical/throughVerticalBtt/throughSymmetricVertical/throughSymmetricVerticalBtt",
            ),
            SHEET,
        ],
        run: structure_ext::structure_timeline,
    },
    CommandSpec {
        id: "structure.fishbone",
        title: "将主题结构切换为鱼骨图（leftHeaded/rightHeaded，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "目标主题 ID，默认中心主题"),
            opt(
                "variant",
                ParamKind::Text,
                "leftHeaded（默认）或 rightHeaded",
            ),
            SHEET,
        ],
        run: view_select_ext::structure_fishbone,
    },
    CommandSpec {
        id: "select.boundaries",
        title: "选择画布内全部外框并写入可操作画布选区状态，返回外框 ID、宿主主题 topics、父主题与范围",
        effect: Effect::View,
        params: &[SHEET],
        run: view_select_ext::select_boundaries,
    },
    CommandSpec {
        id: "select.equations",
        title: "选择画布内全部含数学方程的主题并写入可操作画布选区状态（供桌面联动高亮与多选命令）",
        effect: Effect::View,
        params: &[SHEET],
        run: view_select_ext::select_equations,
    },
    CommandSpec {
        id: "view.filter",
        title: "只看符合条件的主题：文字、标签、标记、负责人、日期、层级、属性都能当条件，可以组合和反选，折叠起来的也算。不改文档；什么都不给时返回正在用的过滤",
        effect: Effect::View,
        params: &[
            SHEET,
            WHEN,
            CONDITION_NAME,
            CONDITION_VALUE,
            CONDITION_NOT,
            CONDITION_IF,
            opt(
                "saved",
                ParamKind::Text,
                "用存好的过滤条件，填它的名字；和 when、if 一起给时都要符合",
            ),
            opt(
                "descendants",
                ParamKind::Bool,
                "符合的主题连下级一起留着，默认不带",
            ),
            opt(
                "mode",
                ParamKind::Text,
                "hide 藏起不符合的（默认），dim 只变淡",
            ),
            opt("label", ParamKind::Text, "有这个标签"),
            opt("marker", ParamKind::Text, "有这个标记 ID"),
            opt("taskStatus", ParamKind::Text, "todo/done/cancelled/any"),
            opt("clear", ParamKind::Bool, "true 清除当前过滤"),
            opt(
                "step",
                ParamKind::Text,
                "back 换回上一个用过的过滤，forward 再换过来。和文档的撤销分开",
            ),
        ],
        run: filter::view,
    },
    CommandSpec {
        id: "filter.save",
        title: "把过滤条件起个名字存起来，各份导图都能用；不给条件就存正在用的。同名的换成新的",
        effect: Effect::View,
        params: &[
            req("title", ParamKind::Text, "名字"),
            WHEN,
            CONDITION_NAME,
            CONDITION_VALUE,
            CONDITION_NOT,
            CONDITION_IF,
            opt("descendants", ParamKind::Bool, "符合的主题连下级一起留着"),
        ],
        run: filter::save,
    },
    CommandSpec {
        id: "filter.list",
        title: "列出存好的过滤条件",
        effect: Effect::Query,
        params: &[],
        run: filter::list,
    },
    CommandSpec {
        id: "filter.remove",
        title: "删掉一个存好的过滤条件",
        effect: Effect::View,
        params: &[req("title", ParamKind::Text, "名字")],
        run: filter::remove,
    },
    CommandSpec {
        id: "select.matching",
        title: "一次选中符合条件的主题，折叠起来的也算，返回主题 ID",
        effect: Effect::View,
        params: &[
            SHEET,
            WHEN,
            CONDITION_NAME,
            CONDITION_VALUE,
            CONDITION_NOT,
            CONDITION_IF,
            opt(
                "saved",
                ParamKind::Text,
                "用存好的过滤条件，填它的名字；和 when、if 一起给时都要符合",
            ),
            opt("branch", ParamKind::Topic, "只在这个主题和它的下级里找"),
        ],
        run: filter::select,
    },
    CommandSpec {
        id: "edit.applyToMatching",
        title: "对符合条件的每个主题执行同一条编辑命令，合成一次撤销",
        effect: Effect::Edit,
        params: &[
            req(
                "command",
                ParamKind::Text,
                "编辑命令的 ID，要有 topic 参数，例如 style.fillColor",
            ),
            opt("args", ParamKind::Json, "命令的其他参数，不用写 topic"),
            SHEET,
            WHEN,
            CONDITION_NAME,
            CONDITION_VALUE,
            CONDITION_NOT,
            CONDITION_IF,
            opt(
                "saved",
                ParamKind::Text,
                "用存好的过滤条件，填它的名字；和 when、if 一起给时都要符合",
            ),
            opt("branch", ParamKind::Topic, "只在这个主题和它的下级里找"),
        ],
        run: filter::apply,
    },
    CommandSpec {
        id: "view.formatPanel.pitch",
        title: "显示或隐藏右侧演说格式面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::format_panel_pitch,
    },
    CommandSpec {
        id: "view.formatPanel.skeleton",
        title: "显示或隐藏右侧骨架格式面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::format_panel_skeleton,
    },
    CommandSpec {
        id: "view.stickerPanel",
        title: "显示或隐藏右侧贴纸面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::sticker_panel,
    },
    CommandSpec {
        id: "view.illustrationPanel",
        title: "显示或隐藏右侧插画面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: view_select_ext::illustration_panel,
    },
    CommandSpec {
        id: "home.templates",
        title: "浏览或按分类/关键词筛选主页模板库",
        effect: Effect::View,
        params: &[
            opt("category", ParamKind::Text, "按模板分类过滤"),
            opt("query", ParamKind::Text, "按关键词模糊搜索"),
        ],
        run: view_select_ext::home_templates,
    },
    CommandSpec {
        id: "home.library",
        title: "浏览或按分类/关键词筛选主页图库",
        effect: Effect::View,
        params: &[
            opt("category", ParamKind::Text, "按图库分类过滤"),
            opt("query", ParamKind::Text, "按关键词模糊搜索"),
        ],
        run: view_select_ext::home_library,
    },
    CommandSpec {
        id: "window.tile",
        title: "把窗口摆到屏幕的一半、四分之一或正中间；reset 恢复默认大小",
        effect: Effect::View,
        params: &[opt(
            "mode",
            ParamKind::Text,
            "fill（默认）/center/left/right/top/bottom/topLeft/topRight/bottomLeft/bottomRight/fullScreenLeft/fullScreenRight/reset",
        )],
        run: window_pref_ext::window_tile,
    },
    CommandSpec {
        id: "window.switch",
        title: "按序号或方向（next/prev）切换窗口/标签页",
        effect: Effect::View,
        params: &[
            opt("index", ParamKind::Index, "目标窗口/标签序号"),
            opt("direction", ParamKind::Text, "next（默认）或 prev"),
        ],
        run: window_pref_ext::window_switch,
    },
    CommandSpec {
        id: "window.tabMenu",
        title: "执行标签页菜单操作：close（关闭）、closeOthers（关闭其他）、closeRight（关闭右侧）或 moveToNewWindow（移到新窗口）",
        effect: Effect::View,
        params: &[
            req(
                "action",
                ParamKind::Text,
                "close/closeOthers/closeRight/moveToNewWindow",
            ),
            opt(
                "index",
                ParamKind::Index,
                "目标标签页序号，从 0 开始，省略则使用当前页",
            ),
            DISCARD,
        ],
        run: window_pref_ext::window_tab_menu,
    },
    CommandSpec {
        id: "app.openQuickEntry",
        title: "打开或关闭全局快捷输入小窗状态，可选携带初始草稿",
        effect: Effect::View,
        params: &[ENABLED, opt("draft", ParamKind::Text, "初始草稿文本")],
        run: window_pref_ext::app_open_quick_entry,
    },
    CommandSpec {
        id: "pref.toolbarEffect",
        title: "设置工具栏按钮效果（glass 玻璃 / blur 模糊）",
        effect: Effect::View,
        params: &[req("effect", ParamKind::Text, "glass 或 blur")],
        run: window_pref_ext::pref_toolbar_effect,
    },
    CommandSpec {
        id: "pref.language",
        title: "设置应用界面语言（支持 15 种语言及 auto）",
        effect: Effect::View,
        params: &[req(
            "language",
            ParamKind::Text,
            "auto/zh-CN/zh-TW/en/ja/ko/de/fr/es/pt/ru/it/nl/th/vi/id",
        )],
        run: window_pref_ext::pref_language,
    },
    CommandSpec {
        id: "pref.weekStart",
        title: "设置一周开始于（system/sunday..saturday）",
        effect: Effect::View,
        params: &[req(
            "day",
            ParamKind::Text,
            "system/sunday/monday/tuesday/wednesday/thursday/friday/saturday",
        )],
        run: window_pref_ext::pref_week_start,
    },
    CommandSpec {
        id: "pref.autoOpenAgent",
        title: "设置打开文件时是否自动显示智能体面板",
        effect: Effect::View,
        params: &[ENABLED],
        run: window_pref_ext::pref_auto_open_agent,
    },
    CommandSpec {
        id: "pref.spellCheck",
        title: "设置键入时是否检查拼写",
        effect: Effect::View,
        params: &[ENABLED],
        run: window_pref_ext::pref_spell_check,
    },
    CommandSpec {
        id: "pref.quickEntryAtLogin",
        title: "设置登录系统后是否自动启动快捷输入",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_quick_entry_at_login,
    },
    CommandSpec {
        id: "pref.lastTheme",
        title: "设置新建空白导图是否使用上次的骨架和配色",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_last_theme,
    },
    CommandSpec {
        id: "pref.cjkFont",
        title: "设置默认中日韩字体，空串或省略恢复系统默认",
        effect: Effect::View,
        params: &[opt("font", ParamKind::Text, "字体名称，空串清除")],
        run: prefs_ext::pref_cjk_font,
    },
    CommandSpec {
        id: "pref.calendars",
        title: "管理项目日历（list/create/duplicate/rename/delete/setWorkingDays/setExceptions）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/create/duplicate/rename/delete/setWorkingDays/setExceptions",
            ),
            opt("id", ParamKind::Text, "日历 ID"),
            opt("name", ParamKind::Text, "日历名称"),
            opt("workingDays", ParamKind::Json, "周工作日 0–6 整数数组"),
            opt("exceptions", ParamKind::Json, "例外日期规则数组"),
        ],
        run: prefs_ext::pref_calendars,
    },
    CommandSpec {
        id: "pref.shortcuts",
        title: "管理自定义快捷键（list/search/set/reset/resetAll，带冲突检测）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/search/set/reset/resetAll",
            ),
            opt("query", ParamKind::Text, "搜索关键词"),
            opt("command", ParamKind::Text, "命令 ID"),
            opt("shortcut", ParamKind::Text, "快捷键字符串"),
        ],
        run: prefs_ext::pref_shortcuts,
    },
    CommandSpec {
        id: "pref.menus",
        title: "选工具栏和右键菜单放哪些项。不传参数读取现在的选择",
        effect: Effect::View,
        params: &[
            opt("place", ParamKind::Text, "toolbar 工具栏，context 右键菜单"),
            opt(
                "item",
                ParamKind::Text,
                "菜单项：命令名，带预设的再空一格写预设",
            ),
            opt(
                "change",
                ParamKind::Text,
                "add 加进来，hide 藏起来，default 按默认",
            ),
            opt("reset", ParamKind::Bool, "这一处全部恢复默认"),
        ],
        run: my_menus::choose,
    },
    CommandSpec {
        id: "pref.exportChoices",
        title: "导出表单的上次选择。不传参数读取，传命令和选项保存，传空选项恢复默认",
        effect: Effect::View,
        params: &[
            opt(
                "command",
                ParamKind::Text,
                "export.pdf、export.branch、export.zone、export.image.splitByMainBranch",
            ),
            opt("choice", ParamKind::Text, "PDF 内容或分支、专区导出格式"),
        ],
        run: prefs_ext::export_choices,
    },
    CommandSpec {
        id: "pref.reset",
        title: "偏好设置恢复默认：给 setting 恢复一项，all 恢复全部；都不给就只列出改过的。快捷键、日历、自建风格不受影响",
        effect: Effect::View,
        params: &[
            opt(
                "setting",
                ParamKind::Text,
                "设置的命令名，如 pref.appearance",
            ),
            opt("all", ParamKind::Bool, "true 恢复全部"),
        ],
        run: pref_reset::reset,
    },
    CommandSpec {
        id: "pref.shortcutSets",
        title: "整套快捷键：列出、切换、保存当前这套、删除、导出到文件、从文件导入。切换前没存过的键位会自动留一份",
        effect: Effect::File,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "list（默认）/apply/save/delete/export/import",
            ),
            opt(
                "name",
                ParamKind::Text,
                "方案的名字。自带的有 default（默认，Xmind 习惯）、freeplane、mindmanager",
            ),
            opt("path", ParamKind::Path, "导出或导入的 .json 文件"),
            OVERWRITE,
        ],
        run: shortcut_sets::shortcut_sets,
    },
    CommandSpec {
        id: "pref.watermark",
        title: "设置在文件中是否显示水印",
        effect: Effect::View,
        params: &[ENABLED],
        run: prefs_ext::pref_watermark,
    },
    CommandSpec {
        id: "pref.themeChangeAction",
        title: "设置修改风格时的处理方式（overwrite 覆盖 / keepCustom 保留自定义 / ask 每次询问）",
        effect: Effect::View,
        params: &[req("action", ParamKind::Text, "overwrite/keepCustom/ask")],
        run: prefs_ext::pref_theme_change_action,
    },
    CommandSpec {
        id: "app.hide",
        title: "隐藏当前应用窗口。连接 Mac 桌面窗口时执行，applied 表示已转交系统，独立会话只保存命令状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: app_ext::app_hide,
    },
    CommandSpec {
        id: "app.hideOthers",
        title: "隐藏其他应用窗口。连接 Mac 桌面窗口时执行，applied 表示已转交系统，独立会话只保存命令状态",
        effect: Effect::View,
        params: &[ENABLED],
        run: app_ext::app_hide_others,
    },
    CommandSpec {
        id: "app.showAll",
        title: "在 Mac 桌面显示所有被隐藏的应用，不改变单个窗口的最小化状态。连接 Mac 桌面窗口时执行，applied 表示已转交系统，独立会话只保存命令状态",
        effect: Effect::View,
        params: &[],
        run: app_ext::app_show_all,
    },
    CommandSpec {
        id: "app.quitKeepWindows",
        title: "退出并保留当前窗口以便下次启动恢复",
        effect: Effect::View,
        params: &[],
        run: app_ext::app_quit_keep_windows,
    },
    CommandSpec {
        id: "app.closeAllWindows",
        title: "关闭所有打开的窗口与标签页，存在未保存修改时须确认",
        effect: Effect::View,
        params: &[DISCARD],
        run: app_ext::app_close_all_windows,
    },
    CommandSpec {
        id: "print.map",
        title: "打印当前画布或当前文件全部画布，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            opt("scope", ParamKind::Text, "current（默认）或 all"),
            SHEET,
            opt(
                "previewPage",
                ParamKind::Index,
                "预览第几页（从 1 开始），返回 jpeg（Base64），不写文件、不提交打印队列",
            ),
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_map,
    },
    CommandSpec {
        id: "print.printer",
        title: "选择打印机、份数与双面打印模式",
        effect: Effect::View,
        params: &[
            opt("printer", ParamKind::Text, "打印机名称"),
            opt("copies", ParamKind::Index, "打印份数 1–999"),
            opt("duplex", ParamKind::Text, "none/longEdge/shortEdge"),
        ],
        run: print_ext::print_printer,
    },
    CommandSpec {
        id: "print.pageSize",
        title: "设置打印页面尺寸、方向与页边距",
        effect: Effect::View,
        params: &[
            opt("size", ParamKind::Text, "A3/A4/A5/Letter/Legal/Tabloid/B5"),
            opt("orientation", ParamKind::Text, "portrait 或 landscape"),
            opt("margins", ParamKind::Text, "none/narrow/normal/wide"),
        ],
        run: print_ext::print_page_size,
    },
    CommandSpec {
        id: "print.scale",
        title: "设置打印缩放模式（fit/actual/custom）与自定义百分比",
        effect: Effect::View,
        params: &[
            opt("mode", ParamKind::Text, "fit（默认）/actual/custom"),
            opt(
                "percent",
                ParamKind::Index,
                "custom 模式下的缩放百分比 10–400",
            ),
        ],
        run: print_ext::print_scale,
    },
    CommandSpec {
        id: "print.split",
        title: "设置拆分为多页打印（列数 × 行数）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("columns", ParamKind::Index, "横向列数 1–20"),
            opt("rows", ParamKind::Index, "纵向行数 1–20"),
        ],
        run: print_ext::print_split,
    },
    CommandSpec {
        id: "print.background",
        title: "开关打印画布背景色",
        effect: Effect::View,
        params: &[ENABLED],
        run: print_ext::print_background,
    },
    CommandSpec {
        id: "print.monochrome",
        title: "开关黑白打印模式",
        effect: Effect::View,
        params: &[ENABLED],
        run: print_ext::print_monochrome,
    },
    CommandSpec {
        id: "print.branch",
        title: "打印指定分支，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            TOPIC,
            opt(
                "previewPage",
                ParamKind::Index,
                "预览第几页（从 1 开始），返回 jpeg（Base64），不写文件、不提交打印队列",
            ),
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_branch,
    },
    CommandSpec {
        id: "print.zone",
        title: "打印指定专区，可选输出可打印 PDF 文件",
        effect: Effect::File,
        params: &[
            SHEET,
            req("zone", ParamKind::Text, "专区 ID"),
            opt(
                "previewPage",
                ParamKind::Index,
                "预览第几页（从 1 开始），返回 jpeg（Base64），不写文件、不提交打印队列",
            ),
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_zone,
    },
    CommandSpec {
        id: "print.gantt",
        title: "打印当前画布甘特图（支持缩放与分页），可选输出 .pdf 文件",
        effect: Effect::File,
        params: &[
            SHEET,
            opt(
                "previewPage",
                ParamKind::Index,
                "预览第几页（从 1 开始），返回 jpeg（Base64），不写文件、不提交打印队列",
            ),
            opt("path", ParamKind::Path, "可选输出 .pdf 路径"),
            OVERWRITE,
            opt(
                "spool",
                ParamKind::Bool,
                "true 时把打印作业经系统打印队列（lp）真实提交，成败与回执见 spool 字段",
            ),
        ],
        run: print_ext::print_gantt,
    },
    CommandSpec {
        id: "print.watermark",
        title: "设置打印与导出水印（大小 small/medium/large、深浅 light/dark）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("size", ParamKind::Text, "small/medium/large"),
            opt("tone", ParamKind::Text, "light/dark"),
            opt("text", ParamKind::Text, "水印文字"),
        ],
        run: print_ext::print_watermark,
    },
    CommandSpec {
        id: "style.rel.shape",
        title: "设置或清除联系线形状（org.xmind.relationshipShape.*）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名或完整 ID；省略或空串清除",
            ),
        ],
        run: element_style::rel_shape,
    },
    CommandSpec {
        id: "style.rel.line",
        title: "设置联系线的颜色、粗细与线型（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: element_style::rel_line,
    },
    CommandSpec {
        id: "style.rel.arrows",
        title: "设置联系线起点与终点箭头样式（org.xmind.arrowShape.*）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt("begin", ParamKind::Text, "起点箭头短名或完整 ID，空串清除"),
            opt("end", ParamKind::Text, "终点箭头短名或完整 ID，空串清除"),
        ],
        run: element_style::rel_arrows,
    },
    CommandSpec {
        id: "style.rel.text",
        title: "设置联系标题的文字样式（字体/字号/字重/斜体/颜色/对齐/修饰）",
        effect: Effect::Edit,
        params: &[
            SHEET,
            req("relationship", ParamKind::Text, "联系 ID"),
            opt("fontFamily", ParamKind::Text, "字体名，空串清除"),
            opt("fontSize", ParamKind::Text, "字号如 14pt，空串清除"),
            opt(
                "fontWeight",
                ParamKind::Text,
                "normal/bold/1-1000，空串清除",
            ),
            opt("fontStyle", ParamKind::Text, "normal/italic，空串清除"),
            opt("color", ParamKind::Text, "#RRGGBB/#RRGGBBAA，空串清除"),
            opt("align", ParamKind::Text, "left/center/right，空串清除"),
            opt(
                "decoration",
                ParamKind::Text,
                "none/underline/line-through，空串清除",
            ),
        ],
        run: element_style::rel_text,
    },
    CommandSpec {
        id: "style.boundary.shape",
        title: "设置或清除外框形状（org.xmind.boundaryShape.*）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "value",
                ParamKind::Text,
                "形状短名或完整 ID；省略或空串清除",
            ),
        ],
        run: element_style::boundary_shape,
    },
    CommandSpec {
        id: "style.boundary.fill",
        title: "设置外框填充颜色、不透明度与填充方式（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("opacity", ParamKind::Text, "不透明度 0–1，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "填充方式如 solid/hachure，空串清除",
            ),
        ],
        run: element_style::boundary_fill,
    },
    CommandSpec {
        id: "style.boundary.border",
        title: "设置外框边框颜色、粗细与线型（空串清除对应项）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt(
                "color",
                ParamKind::Text,
                "#RRGGBB、#RRGGBBAA、none 或空串清除",
            ),
            opt("width", ParamKind::Text, "线宽如 2 或 2pt，空串清除"),
            opt(
                "pattern",
                ParamKind::Text,
                "线型如 solid/dash/dot，空串清除",
            ),
        ],
        run: element_style::boundary_border,
    },
    CommandSpec {
        id: "style.boundary.text",
        title: "设置外框标题的文字样式（字体/字号/字重/斜体/颜色/对齐/修饰）",
        effect: Effect::Edit,
        params: &[
            req("topic", ParamKind::Topic, "外框所在的父主题 ID"),
            req("boundary", ParamKind::Text, "外框 ID"),
            opt("fontFamily", ParamKind::Text, "字体名，空串清除"),
            opt("fontSize", ParamKind::Text, "字号如 14pt，空串清除"),
            opt(
                "fontWeight",
                ParamKind::Text,
                "normal/bold/1-1000，空串清除",
            ),
            opt("fontStyle", ParamKind::Text, "normal/italic，空串清除"),
            opt("color", ParamKind::Text, "#RRGGBB/#RRGGBBAA，空串清除"),
            opt("align", ParamKind::Text, "left/center/right，空串清除"),
            opt(
                "decoration",
                ParamKind::Text,
                "none/underline/line-through，空串清除",
            ),
        ],
        run: element_style::boundary_text,
    },
    CommandSpec {
        id: "note.displayAll",
        title: "显示画布上所有笔记",
        effect: Effect::Edit,
        params: &[SHEET, ENABLED],
        run: notes_ext::notes_display_all,
    },
    CommandSpec {
        id: "doc.stats",
        title: "文档信息",
        effect: Effect::Query,
        params: &[],
        run: doc_stats,
    },
    CommandSpec {
        id: "doc.preview",
        title: "预览画面：把当前画布或一个分支渲染成 PNG 缩略图，返回 base64（data）、宽高和 mimeType。只读，不写磁盘。给看不到窗口的 Agent 检查排版、重叠和配色用",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt(
                "topic",
                ParamKind::Topic,
                "只预览这个主题及其子树；不填预览整张画布",
            ),
            opt(
                "maxSide",
                ParamKind::Index,
                "图片最长边的像素数，64–4096，默认 1600。大图会按比例缩小",
            ),
        ],
        run: agent_ops::preview,
    },
    CommandSpec {
        id: "edit.recordSteps",
        title: "录制单主题样式、标记、标签、任务状态。停止时保存一组到本机偏好，最多 128 步",
        effect: Effect::View,
        params: &[
            opt("enabled", ParamKind::Bool, "开始或结束，未给则切换"),
            opt(
                "discard",
                ParamKind::Bool,
                "取消本次录制，保留上次保存的步骤",
            ),
        ],
        run: recorded::record,
    },
    CommandSpec {
        id: "edit.runSteps",
        title: "在目标主题重放已保存的步骤，或重复上次可录制的操作，一步撤销",
        effect: Effect::Edit,
        params: &[TOPIC, opt("last", ParamKind::Bool, "仅重复上次可录制操作")],
        run: recorded::replay,
    },
    CommandSpec {
        id: "edit.batch",
        title: "整组执行：在一个事务里依次执行多条修改或查询命令。全部成功才记入历史，撤销一次整组还原；任何一条失败整组回滚，文档不留半次修改。后面的命令可用 {\"$ref\": \"0.id\"} 引用第 0 条结果里的 id 字段（序号从 0 起，可写多级如 \"2.ids.0\"）。不接受打开、保存、导出、撤销和 ai.* 命令",
        effect: Effect::Edit,
        params: &[req(
            "commands",
            ParamKind::Json,
            "命令数组，每项形如 {\"id\": \"topic.addChild\", \"args\": {…}}，最多 2000 条",
        )],
        run: agent_ops::batch,
    },
    CommandSpec {
        id: "doc.outline",
        title: "大纲",
        effect: Effect::Query,
        params: &[
            SHEET,
            opt("maxDepth", ParamKind::Index, "只列到第几层，中心主题为 0"),
        ],
        run: doc_outline,
    },
    CommandSpec {
        id: "doc.search",
        title: "查找",
        effect: Effect::Query,
        params: &[
            SEARCH_TEXT,
            MATCH_CASE,
            opt(
                "ignoreAccents",
                ParamKind::Bool,
                "忽略拉丁字母重音和组合音标",
            ),
            opt(
                "ignoreCjkSpaces",
                ParamKind::Bool,
                "忽略汉字、假名和谚文之间的空白",
            ),
            opt("wholeWord", ParamKind::Bool, "按整词匹配，排除单词的一部分"),
            opt(
                "branch",
                ParamKind::Topic,
                "只搜索此主题和全部下级，包括折叠的下级",
            ),
            opt("unfinished", ParamKind::Bool, "只搜索未完成且未取消的任务"),
            opt(
                "preserveStyles",
                ParamKind::Bool,
                "允许在有局部格式的标题中替换，替换文字沿用命中首字的格式和链接，富文本笔记仍受保护",
            ),
            EXACT,
            NOTES,
            opt(
                "allTabs",
                ParamKind::Bool,
                "按标签页顺序查所有打开的导图，返回零基 tab 下标、导图与画布名称。不可与 branch 或 occurrence 并用",
            ),
            opt(
                "offset",
                ParamKind::Index,
                "跳过多少个结果主题，配合 limit 分页",
            ),
            opt("limit", ParamKind::Index, "最多返回多少个主题，默认 100"),
            opt(
                "occurrence",
                ParamKind::Index,
                "改为按出现位置查找，从 0 开始。返回总数 count 和指定的 match，按画布和大纲顺序，先标题后笔记。不能同时给 limit",
            ),
        ],
        run: find_replace::search,
    },
    CommandSpec {
        id: "topic.get",
        title: "主题详情",
        effect: Effect::Query,
        params: &[TOPIC],
        run: topic_get,
    },
    CommandSpec {
        id: "ai.agent",
        title: "智能体对话面板：真实模型流式对话与受控命令提案（提案-确认-事务执行，写操作可撤销；未配置 provider 明确报错）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("prompt", ParamKind::Text, "发送给智能体的对话内容"),
            opt(
                "action",
                ParamKind::Text,
                "操作：confirmProposals 确认并执行上一次返回的提案",
            ),
            opt(
                "proposals",
                ParamKind::Json,
                "confirmProposals 时传入的提案数组（[{command,args}]）",
            ),
            opt(
                "autoConfirm",
                ParamKind::Bool,
                "true 时模型提出的写操作立即经命令事务执行（省略则只返回提案不写入）",
            ),
            opt(
                "sessionId",
                ParamKind::Text,
                "指定智能体会话 ID（默认当前会话）",
            ),
            opt("storeDir", ParamKind::Path, "会话持久化仓库目录"),
        ],
        run: cloud_ai_ext::ai_agent,
    },
    CommandSpec {
        id: "ai.agent.discussion",
        title: "切换智能体讨论模式（只对话不修改导图内容）",
        effect: Effect::View,
        params: &[ENABLED],
        run: cloud_ai_ext::ai_agent_discussion,
    },
    CommandSpec {
        id: "ai.agent.idea",
        title: "切换智能体灵感模式与心情选择",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt(
                "mood",
                ParamKind::Text,
                "心情：neutral/creative/analytical/playful/focused",
            ),
        ],
        run: cloud_ai_ext::ai_agent_idea,
    },
    CommandSpec {
        id: "ai.agent.depth",
        title: "切换智能体快速/深度推理模式",
        effect: Effect::View,
        params: &[opt("mode", ParamKind::Text, "模式：fast/deep，省略时切换")],
        run: cloud_ai_ext::ai_agent_depth,
    },
    CommandSpec {
        id: "ai.agent.attachments",
        title: "管理智能体附件（最多 5 个：list/add/remove/clear）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/add/remove/clear"),
            opt("name", ParamKind::Text, "附件名称"),
            opt("path", ParamKind::Path, "附件路径"),
            opt("kind", ParamKind::Text, "附件类型"),
            opt("id", ParamKind::Text, "附件 ID"),
        ],
        run: ai_ops_ext::ai_agent_attachments,
    },
    CommandSpec {
        id: "ai.agent.sessions",
        title: "管理智能体会话：按文件隔离真实消息与上下文、持久化跨重启，每文件最多 50 个（list/create/switch/delete/messages）",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：list/create/switch/delete/messages",
            ),
            opt("title", ParamKind::Text, "会话标题"),
            opt("id", ParamKind::Text, "会话 ID"),
            opt("storeDir", ParamKind::Path, "会话持久化仓库目录"),
        ],
        run: ai_ops_ext::ai_agent_sessions,
    },
    CommandSpec {
        id: "ai.agent.connectors",
        title: "配置并真实调用智能体连接器（notion 读写/webSearch 搜索/webRead 抓取；未授权或未配置明确报错）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "操作：list/configure/call"),
            opt(
                "connector",
                ParamKind::Text,
                "连接器：notion/webSearch/webRead",
            ),
            ENABLED,
            opt(
                "endpoint",
                ParamKind::Text,
                "连接器服务端点（搜索服务/Notion API 或自托管兼容服务）",
            ),
            opt(
                "tokenEnv",
                ParamKind::Text,
                "令牌环境变量名（绝不存明文令牌）",
            ),
            opt("url", ParamKind::Text, "webRead 抓取的 http(s) 链接"),
            opt("query", ParamKind::Text, "webSearch 搜索词"),
            opt("mode", ParamKind::Text, "notion 模式：read/write"),
            opt("pageId", ParamKind::Text, "notion 页面 ID"),
            opt("title", ParamKind::Text, "notion 写入页面标题"),
            opt("content", ParamKind::Text, "notion 写入正文"),
            opt("parentId", ParamKind::Text, "notion 父页面 ID"),
            opt(
                "maxChars",
                ParamKind::Index,
                "webRead 正文抽取字符上限（200-60000）",
            ),
        ],
        run: ai_ops_ext::ai_agent_connectors,
    },
    CommandSpec {
        id: "ai.agent.review",
        title: "预览、确认或安全撤回智能体改动并提交反馈",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：preview/accept/revert/feedback，reverseTitle 仅可撤回 canReverseTitle 为真的独立改名，须传 txnId 和 expectedState",
            ),
            opt(
                "txnId",
                ParamKind::Text,
                "可选目标智能体事务 ID（如 ai-txn-2）",
            ),
            opt(
                "expectedState",
                ParamKind::Index,
                "期望文档版本号，不一致时拒绝确认或撤回",
            ),
            opt("feedback", ParamKind::Text, "确认附言"),
            opt("rating", ParamKind::Text, "评价：up/down"),
            opt("comment", ParamKind::Text, "反馈说明"),
        ],
        run: ai_ops_ext::ai_agent_review,
    },
    CommandSpec {
        id: "ai.createWithAI",
        title: "一键生成导图：真实读取来源（文本/文件/链接/YouTube 字幕）后调用自选模型生成（未配置/抓取失败明确报错，可撤销）",
        effect: Effect::Edit,
        params: &[
            req("prompt", ParamKind::Text, "生成主题或提纲"),
            opt("source", ParamKind::Text, "来源：text/file/link/youtube"),
            opt("structure", ParamKind::Text, "导图结构 ID"),
            opt("language", ParamKind::Text, "输出语言"),
            opt("title", ParamKind::Text, "新画布标题"),
        ],
        run: ai_ops_ext::ai_create_with_ai,
    },
    CommandSpec {
        id: "ai.workBreakdown",
        title: "AI 工作分解（在主题下生成子任务，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选分解提示"),
            opt("count", ParamKind::Index, "子任务数量 1–10"),
        ],
        run: ai_ops_ext::ai_work_breakdown,
    },
    CommandSpec {
        id: "ai.growIdeas",
        title: "AI 扩展想法（在主题下生成灵感分支，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选灵感提示"),
            opt("count", ParamKind::Index, "灵感数量 1–10"),
        ],
        run: ai_ops_ext::ai_grow_ideas,
    },
    CommandSpec {
        id: "ai.todo",
        title: "从真实上下文提取待办任务，预览确认后经命令事务写入（默认只预览不落笔）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("prompt", ParamKind::Text, "可选待办提示"),
            opt("count", ParamKind::Index, "待办数量 1–10"),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只返回候选预览）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
        ],
        run: ai_ops_ext::ai_todo,
    },
    CommandSpec {
        id: "ai.explain",
        title: "为主题生成真实模型解释：默认预览，确认后写入笔记或子主题（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("style", ParamKind::Text, "风格：concise/detailed/eli5"),
            opt("destination", ParamKind::Text, "位置：note/child"),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只预览不写入）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
        ],
        run: ai_ops_ext::ai_explain,
    },
    CommandSpec {
        id: "ai.generateContent",
        title: "使用 AI 为主题生成结构化内容（可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            req("prompt", ParamKind::Text, "生成提示"),
            opt("mode", ParamKind::Text, "模式：children/note"),
            opt("count", ParamKind::Index, "子主题数量 1–10"),
        ],
        run: ai_ops_ext::ai_generate_content,
    },
    CommandSpec {
        id: "ai.provider",
        title: "配置开放 AI 模型提供方（本地 Ollama / 自定义 OpenAI 兼容 API / Anthropic / 本地进程，不绑定官方服务）",
        effect: Effect::View,
        params: &[
            opt("action", ParamKind::Text, "status（默认）/configure/clear"),
            opt(
                "protocol",
                ParamKind::Text,
                "协议：openai-compat/ollama/anthropic/command",
            ),
            opt("endpoint", ParamKind::Text, "HTTP/HTTPS 模型服务地址"),
            opt("model", ParamKind::Text, "文本/对话模型名称"),
            opt("imageEndpoint", ParamKind::Text, "可选图像生成接口地址"),
            opt("imageModel", ParamKind::Text, "可选图像生成模型名称"),
            opt(
                "command",
                ParamKind::Path,
                "protocol=command 时的本地可执行程序路径",
            ),
            opt(
                "args",
                ParamKind::Json,
                "protocol=command 时的参数字符串数组",
            ),
            opt(
                "apiKeyEnv",
                ParamKind::Text,
                "读取密钥的环境变量名（绝不存明文密钥）",
            ),
            opt("timeoutMs", ParamKind::Index, "请求超时毫秒（500–300000）"),
            opt(
                "usageEndpoint",
                ParamKind::Text,
                "自选服务的用量查询端点（ai.credits 如实展示；不配置则报告未知）",
            ),
        ],
        run: crate::ai_provider::command_ai_provider,
    },
    CommandSpec {
        id: "ai.illustration",
        title: "为主题生成配图 / 图片（调用自选图像模型或生成真实 PNG 入包，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt(
                "style",
                ParamKind::Text,
                "风格：flat/handDrawn/3d/minimal/watercolor",
            ),
            opt("prompt", ParamKind::Text, "配图描述"),
            opt("width", ParamKind::Index, "宽度 32–2048"),
            opt("height", ParamKind::Index, "高度 32–2048"),
            opt(
                "requireProvider",
                ParamKind::Bool,
                "true 时必须已配置外部图像模型，未配置则明确报错",
            ),
        ],
        run: ai_account_ext::ai_illustration,
    },
    CommandSpec {
        id: "ai.mapRefine",
        title: "导图精修：语义修改建议默认预览、确认后经命令事务写入（whitespace 为机械规范化路径）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选分支主题，默认整张画布"),
            opt("prompt", ParamKind::Text, "可选精修提示"),
            opt(
                "strategy",
                ParamKind::Text,
                "策略：semantic（默认）/whitespace",
            ),
            opt(
                "confirm",
                ParamKind::Bool,
                "true 时确认写入（默认 false 只预览建议）",
            ),
            opt("autoConfirm", ParamKind::Bool, "同 confirm：确认后立即写入"),
            SHEET,
        ],
        run: ai_account_ext::ai_map_refine,
    },
    CommandSpec {
        id: "ai.reorganize",
        title: "重新组织整图或选中主题的子主题顺序与结构：alphabetical/reverse/shortestFirst 或 semantic 模型排序（引用保留，可撤销）",
        effect: Effect::Edit,
        params: &[
            opt("topic", ParamKind::Topic, "可选目标主题，默认中心主题"),
            opt(
                "strategy",
                ParamKind::Text,
                "策略：alphabetical/reverse/shortestFirst",
            ),
            opt("structure", ParamKind::Text, "可选目标结构 ID"),
            SHEET,
        ],
        run: ai_account_ext::ai_reorganize,
    },
    CommandSpec {
        id: "ai.removeImageBackground",
        title: "真实像素级移除主题图片背景并打包为透明 RGBA PNG（拒绝无图或公式渲染图，可撤销）",
        effect: Effect::Edit,
        params: &[
            TOPIC,
            opt("tolerance", ParamKind::Index, "背景色容差 8–120，默认 36"),
        ],
        run: ai_account_ext::ai_remove_image_background,
    },
    CommandSpec {
        id: "ai.thinking",
        title: "思考过程面板：展示真实 AI 活动轨迹（模型/用量/工具记录），复制/加入笔记真实有效，无记录明确报错",
        effect: Effect::Edit,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：toggle/list/copy/addToNote",
            ),
            ENABLED,
            opt("topic", ParamKind::Topic, "addToNote 时的目标主题"),
            opt(
                "content",
                ParamKind::Text,
                "用户提供的思考内容（可选；无内容与无记录时明确报错）",
            ),
        ],
        run: ai_account_ext::ai_thinking,
    },
    CommandSpec {
        id: "ai.mcp",
        title: "配置 Xmind MCP 服务器（开关、传输模式与端口）",
        effect: Effect::View,
        params: &[
            ENABLED,
            opt("transport", ParamKind::Text, "传输模式：stdio/sse/http"),
            opt("port", ParamKind::Index, "监听端口 1024–65535"),
        ],
        run: ai_account_ext::ai_mcp,
    },
    CommandSpec {
        id: "ai.cli",
        title: "管理 Xmind Skill 与 CLI 工具安装状态",
        effect: Effect::View,
        params: &[
            opt(
                "action",
                ParamKind::Text,
                "操作：status/install/uninstall/skillPackage",
            ),
            opt("binaryPath", ParamKind::Path, "mm 可执行文件来源路径"),
            opt("targetDir", ParamKind::Path, "安装目录或使用包输出目录"),
        ],
        run: ai_account_ext::ai_cli,
    },
];

// ---- 参数读取 ----

fn text<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

fn flag(args: &Args, name: &str) -> Option<bool> {
    args.get(name).and_then(Value::as_bool)
}

fn index(args: &Args, name: &str) -> Option<usize> {
    args.get(name)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
}

fn topic(session: &Session, args: &Args, name: &str) -> Result<Option<TopicKey>, CommandError> {
    match text(args, name) {
        None => Ok(None),
        Some(id) => session
            .doc()
            .find(id)
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {id}"))),
    }
}

fn required_topic(session: &Session, args: &Args, name: &str) -> Result<TopicKey, CommandError> {
    topic(session, args, name)?.ok_or_else(|| CommandError::BadArgs(format!("缺少参数 {name}")))
}

fn sheet(session: &Session, args: &Args) -> Result<usize, CommandError> {
    let sheets = session.doc().sheets();
    let found = match args.get("sheet") {
        None => (!sheets.is_empty()).then_some(0),
        Some(Value::String(id)) => sheets.iter().position(|s| &s.id == id),
        Some(other) => other
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n < sheets.len()),
    };
    found.ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))
}

/// 导出时没有画出来的联系线与联系标题条数。图片类导出目前不渲染联系线，
/// 必须在返回里如实报告，不能和没有联系线的画布给出一样的返回。
fn skipped_relationships(session: &Session, sheet: usize) -> (usize, usize) {
    let Some(sheet) = session.doc().sheets().get(sheet) else {
        return (0, 0);
    };
    let Some(rels) = sheet.extra.get("relationships").and_then(Value::as_array) else {
        return (0, 0);
    };
    let titled = rels
        .iter()
        .filter(|r| {
            r.get("title")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
                || r.get("attributedTitle").is_some_and(|v| !v.is_null())
        })
        .count();
    (rels.len(), titled)
}

fn position(session: &Session, parent: TopicKey, child: TopicKey) -> Option<usize> {
    session
        .doc()
        .topic(parent)?
        .children()
        .iter()
        .position(|&k| k == child)
}

fn id_of(session: &Session, key: TopicKey) -> String {
    session
        .doc()
        .topic(key)
        .map(|t| t.id.clone())
        .unwrap_or_default()
}

// ---- 文件 ----

fn file_new(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    session.replace_with(session.new_blank());
    session.dress_new();
    doc_stats(session, &Args::new())
}

fn file_open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let path = text(args, "path").unwrap_or_default();
    let mut opened = Session::open(Path::new(path))?;
    outer_look::refresh_opened(&mut opened);
    session.replace_with(opened);
    session.remember_recent(Path::new(path));
    doc_stats(session, &Args::new())
}

fn file_save(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    if let Some(path) = session.path().map(Path::to_path_buf) {
        let written = session.save_to(&path, true)?;
        return Ok(json!({
            "location": "local",
            "path": path.display().to_string(),
            "written": written,
        }));
    }

    Err(CommandError::BadArgs(
        "文档还没有保存位置，请用 file.saveAs".into(),
    ))
}

fn file_save_as(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let written = session.save_to(path, flag(args, "overwrite") == Some(true))?;
    Ok(json!({ "path": path.display().to_string(), "written": written }))
}

fn extract_sheet_doc(
    doc: &mm_model::Document,
    sheet_index: usize,
) -> Result<mm_model::Document, CommandError> {
    let src_sheet = doc
        .sheets()
        .get(sheet_index)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut out = mm_model::Document::new();
    let mut key_map = std::collections::HashMap::new();
    for old_key in doc.walk(src_sheet.root) {
        let orig = doc
            .topic(old_key)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        let mut copy = mm_model::Topic::new(orig.id.clone(), orig.title.clone());
        copy.folded = orig.folded;
        copy.structure = orig.structure.clone();
        copy.extra = orig.extra.clone();
        copy.order_locked = orig.order_locked;
        copy.pinned = orig.pinned;
        let new_key = out.alloc(copy)?;
        key_map.insert(old_key, new_key);
        if let Some(old_parent) = orig.parent() {
            let new_parent = *key_map
                .get(&old_parent)
                .ok_or_else(|| CommandError::Internal("画布另存时缺少父主题".into()))?;
            out.link(new_parent, orig.slot().clone(), new_key)?;
        }
    }
    let new_root = *key_map
        .get(&src_sheet.root)
        .ok_or_else(|| CommandError::Internal("画布另存时缺少中心主题".into()))?;
    let mut cloned = src_sheet.clone();
    cloned.root = new_root;
    out.push_sheet(cloned)?;
    Ok(out)
}

fn file_save_sheet_as(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Access::ReadOnly(reason) = session.access() {
        return Err(CommandError::ReadOnly(reason.clone()));
    }
    let path_str = text(args, "path").unwrap_or_default();
    if path_str.is_empty() {
        return Err(CommandError::BadArgs("保存路径不能为空".into()));
    }
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.try_exists()? {
        if !overwrite {
            return Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )));
        }
        if let Some(source) = session.path()
            && source.canonicalize()? == path.canonicalize()?
        {
            return Err(CommandError::BadArgs(
                "不能用单张画布覆盖当前导图文件".into(),
            ));
        }
    }
    let sheet_index = sheet(session, args)?;
    let single_doc = extract_sheet_doc(session.doc(), sheet_index)?;
    let sheet_id = single_doc.sheets()[0].id.clone();
    let sheet_title = single_doc.sheets()[0].title.clone();
    let topics = single_doc.live_count();
    // 从加密文件里拿出来的画布，用同一个密码加密，不能悄悄变成明文。
    let encryption = session.active_encryption();
    let bytes = match &encryption {
        Some((password, hint)) => {
            session
                .package()
                .write_encrypted(&single_doc, password, hint.as_deref())?
        }
        None => session.package().write(&single_doc)?,
    };
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path.display().to_string(),
        "sheet": sheet_id,
        "sheetIndex": sheet_index,
        "title": sheet_title,
        "topics": topics,
        "bytes": bytes.len(),
        "encrypted": encryption.is_some(),
    }))
}

fn system_time_ms(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    let dur = t.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(dur.as_millis()).ok()
}

fn file_properties(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let (mut topics, mut words, mut characters) = (0usize, 0usize, 0usize);
    for s in doc.sheets() {
        let (t, w, c) = sheet_fields::count_sheet_text(doc, s.root);
        topics += t;
        words += w;
        characters += c;
    }

    let meta_json: Option<Value> = session
        .package()
        .entry_bytes("metadata.json")
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let author = meta_json
        .as_ref()
        .and_then(|m| {
            m.get("author")
                .and_then(Value::as_str)
                .or_else(|| m.pointer("/creator/name").and_then(Value::as_str))
        })
        .map(str::to_string);
    let creator = meta_json.as_ref().and_then(|m| m.get("creator")).cloned();

    let (size_bytes, created, modified) =
        match session.path().and_then(|p| std::fs::metadata(p).ok()) {
            Some(m) => (
                Some(m.len()),
                system_time_ms(m.created()),
                system_time_ms(m.modified()),
            ),
            None => (None, None, None),
        };

    let generation = match session.generation() {
        crate::Generation::Json => "json",
        crate::Generation::LegacyXml => "legacyXml",
        crate::Generation::Unknown => "unknown",
    };
    let access = match session.access() {
        Access::Editable => "editable",
        Access::ReadOnly(_) => "readOnly",
    };

    // 真实统计版本历史总数（持久化仓库 + 内存版本去重）
    let mut version_ids: std::collections::HashSet<String> = session
        .version_history
        .iter()
        .map(|v| v.id.clone())
        .collect();
    if let Some(root) = crate::cloud_store::peek_store_dir(session)
        && let Ok(idx) = crate::cloud_store::load_index(&root)
        && let Some(versions_map) = idx.get("versions").and_then(Value::as_object)
    {
        let doc_key = if let Some(p) = session.path() {
            format!(
                "path-{}",
                &mm_format_xmind::sha256_hex(p.display().to_string().as_bytes())[..16]
            )
        } else if let Some(s) = doc.sheets().first() {
            format!("sheet-{}", s.id)
        } else {
            "default-doc".to_string()
        };
        if let Some(arr) = versions_map.get(&doc_key).and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    version_ids.insert(id.to_string());
                }
            }
        }
    }
    let resource_count = session
        .package()
        .entries()
        .iter()
        .filter(|e| e.name.starts_with("resources/") && !e.name.ends_with('/'))
        .count();
    let encrypted = session.package().is_encrypted() || session.active_encryption().is_some();

    Ok(json!({
        "path": session.path().map(|p| p.display().to_string()),
        "sizeBytes": size_bytes,
        "created": created,
        "modified": modified,
        "author": author,
        "creator": creator,
        "sheets": doc.sheets().len(),
        "topics": topics,
        "words": words,
        "characters": characters,
        "versionCount": version_ids.len(),
        "resourceCount": resource_count,
        "encrypted": encrypted,
        "dirty": session.is_dirty(),
        "generation": generation,
        "access": access,
    }))
}

/// 导出文件落盘：未授权覆盖时由 `store::write_new` 原子拒绝已存在目标，消除 check-then-write 竞态。
fn write_export(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), CommandError> {
    match store::write_file(path, bytes, overwrite) {
        Ok(()) => Ok(()),
        Err(e) if !overwrite && e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )))
        }
        Err(e) => Err(e.into()),
    }
}

fn file_export_svg(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str = text(args, "path").unwrap_or_default();
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return Err(CommandError::BadArgs(
            "file.export.svg 的路径要以 .svg 结尾".into(),
        ));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    // 内容范围偏好（export.image.content）：currentSheet / allSheets / branch。
    let content = session
        .preference(export_edit_ext::IMAGE_CONTENT_KEY)
        .and_then(Value::as_str)
        .unwrap_or("currentSheet")
        .to_string();
    let sheet_idx = sheet(session, args)?;
    let branch = if content == "branch" {
        topic(session, args, "topic")?.or_else(|| session.branch_root(sheet_idx))
    } else {
        topic(session, args, "topic")?
    };
    let targets: Vec<usize> = if content == "allSheets" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![sheet_idx]
    };
    let mut files = Vec::new();
    // 整张图已经排过时顺便记下，不为一句提示再排一遍。
    let mut unsupported = None;
    for (n, &idx) in targets.iter().enumerate() {
        let (layout, adornments) = match branch {
            Some(k) if idx == sheet_idx => {
                export_helpers::branch_layout_adornments(session, idx, k)?
            }
            _ => export_helpers::layout_with_adornments(session, idx)?,
        };
        if idx == sheet_idx && branch.is_none() {
            unsupported = Some(layout.unsupported_structure.clone());
        }
        let overlays = export_helpers::export_overlays(session, idx, false);
        let image = {
            let package = session.package();
            mm_export::svg_full(
                session.doc(),
                &layout,
                &|entry| package.entry_bytes(entry).ok().flatten(),
                Some(&adornments),
                &overlays,
            )
        };
        let target = if targets.len() > 1 {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sheet");
            path.with_file_name(format!("{stem}-{}.svg", n + 1))
        } else {
            path.to_path_buf()
        };
        let image = if flag(args, "outlineText") == Some(true) {
            mm_export::outline_svg(&image).map_err(CommandError::BadArgs)?
        } else {
            image
        };
        write_export(&target, image.as_bytes(), overwrite)?;
        files.push(json!({
            "path": target.display().to_string(),
            "sheetIndex": idx,
            "width": layout.bounds.w,
            "height": layout.bounds.h,
            "topics": layout.nodes.len(),
            "renderedRelationships": adornments.rendered_relationships,
            "renderedRelationshipTitles": adornments.rendered_relationship_titles,
            "skippedRelationships": adornments.skipped_relationships,
            "skippedRelationshipTitles": adornments.skipped_relationship_titles,
            "skippedSummaries": adornments.skipped_summaries,
            "skippedCallouts": adornments.skipped_callouts,
            "skippedBoundaries": adornments.skipped_boundaries,
        }));
    }
    let single = targets.len() == 1;
    let first = files.first().cloned().unwrap_or_else(|| json!({}));
    let unsupported = unsupported.unwrap_or_else(|| {
        export_helpers::layout_with_adornments(session, sheet_idx)
            .ok()
            .and_then(|(l, _)| l.unsupported_structure)
    });
    Ok(json!({
        "path": if single { json!(path_str) } else { Value::Null },
        "files": files,
        "content": content,
        "branch": branch.map(|k| id_of(session, k)),
        "topics": first.get("topics").cloned().unwrap_or(json!(0)),
        "width": first.get("width").cloned().unwrap_or(json!(0)),
        "height": first.get("height").cloned().unwrap_or(json!(0)),
        // 以下两项不为空时，画面和原版会有出入。
        "unsupportedStructure": unsupported,
        "skippedTopics": first.get("skippedTopics").cloned().unwrap_or(json!(0)),
        "renderedRelationships": first.get("renderedRelationships").cloned().unwrap_or(json!(0)),
        "renderedRelationshipTitles": first.get("renderedRelationshipTitles").cloned().unwrap_or(json!(0)),
        // 端点缺失或指向不认识的对象的关系线如实报告。
        "skippedRelationships": first.get("skippedRelationships").cloned().unwrap_or(json!(0)),
        "skippedRelationshipTitles": first.get("skippedRelationshipTitles").cloned().unwrap_or(json!(0)),
        "skippedSummaries": first.get("skippedSummaries").cloned().unwrap_or(json!(0)),
        "skippedCallouts": first.get("skippedCallouts").cloned().unwrap_or(json!(0)),
        "skippedBoundaries": first.get("skippedBoundaries").cloned().unwrap_or(json!(0)),
        "watermarkNote": export_helpers::watermark_image_unsupported(session, sheet_idx),
    }))
}

// ---- 撤销重做 ----

fn edit_undo(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({ "undone": session.undo()? }))
}

fn edit_redo(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({ "redone": session.redo()? }))
}

// ---- 主题 ----

/// 新主题的标题。没给标题时按原版的做法起一个默认标题（docs/observed/01 第二节，
/// 中文界面）：挂在中心主题下叫「分支主题 N」，其余叫「细分主题 N」。
///
/// N 取「父主题现有的子主题数 + 1」。原版记录只有两个点：已有 4 个分支时得到 5，
/// 没有子主题时得到 1；中间删过主题、或标题已被占用时原版怎么编号，未经原版确认。
/// 原版还会给这样的主题写 `titleUnedited`，这个字段还没有建模，这里不写。
fn title_or_default(session: &Session, parent: TopicKey, given: Option<&str>) -> String {
    if let Some(title) = given {
        return title.to_string();
    }
    let node = session.doc().topic(parent);
    let number = node.map_or(0, |t| t.children().len()) + 1;
    if node.is_some_and(|t| t.parent().is_none()) {
        format!("{} {number}", session.new_names().main)
    } else {
        format!("{} {number}", session.new_names().sub)
    }
}

fn topic_add_child(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = required_topic(session, args, "parent")?;
    let node = session.doc().topic(parent);
    let len = node.map_or(0, |t| t.children().len());
    let folded = node.is_some_and(|t| t.folded);
    let title = title_or_default(session, parent, text(args, "title"));
    let (key, id) = session.new_topic(title)?;
    session.apply(Op::Attach {
        topic: key,
        parent,
        index: index(args, "index").unwrap_or(len),
    })?;
    if folded {
        // 往折叠的主题里加子主题时展开它，否则新主题看不见。
        session.apply(Op::SetFolded {
            topic: parent,
            folded: false,
        })?;
    }
    Ok(json!({ "id": id }))
}

fn topic_add_sibling(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let anchor = required_topic(session, args, "topic")?;
    let node = session
        .doc()
        .topic(anchor)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let parent = node.parent().ok_or_else(|| {
        CommandError::BadArgs("中心主题没有同级主题，请改用 topic.addChild".into())
    })?;
    if node.slot() != &Slot::Attached {
        return Err(mm_model::ModelError::NotAttached.into());
    }
    let at = position(session, parent, anchor)
        .ok_or_else(|| CommandError::Internal("主题不在父主题的子项里".into()))?;
    let title = title_or_default(session, parent, text(args, "title"));
    let (key, id) = session.new_topic(title)?;
    session.apply(Op::Attach {
        topic: key,
        parent,
        index: at + usize::from(flag(args, "before") != Some(true)),
    })?;
    Ok(json!({ "id": id }))
}

fn resize_summary(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let topic = required_topic(s, args, "topic")?;
    let start = index(args, "start").ok_or_else(|| CommandError::BadArgs("start".into()))?;
    let end = index(args, "end").ok_or_else(|| CommandError::BadArgs("end".into()))?;
    let (_, _, old_s, old_e) = s.doc().summary_range(topic).map_err(|e| match e {
        mm_model::ModelError::ReservedField(_) => {
            CommandError::BadArgs("这个主题不是概要，没有可以调整的范围".into())
        }
        other => other.into(),
    })?;
    let changed = old_s != start || old_e != end;
    if changed {
        s.apply(Op::SetSummaryRange { topic, start, end })?;
    }
    Ok(json!({"changed": changed}))
}
/// 重设联系的控制点：移除 controlPoints 字段
fn reset_relationship_points(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(s, args)?;
    let id =
        text(args, "relationship").ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?;

    // 读取联系对象，确认存在
    let obj = relationship(s, sheet, id)?;

    // 仅当 controlPoints 存在时才执行删除
    let changed = obj.get("controlPoints").is_some();
    if changed {
        s.apply(Op::SetRelationshipPoints {
            sheet,
            id: id.into(),
            value: None,
            position: None,
        })?;
    }

    Ok(json!({ "changed": changed }))
}
fn relationship<'a>(s: &'a Session, sheet: usize, id: &str) -> Result<&'a Value, CommandError> {
    if id.is_empty() {
        return Err(CommandError::BadArgs("联系 ID 不能为空".into()));
    }
    let arr = s.doc().sheets()[sheet]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("画布没有联系".into()))?;
    let mut matches = arr
        .iter()
        .filter(|v| v.get("id").and_then(Value::as_str) == Some(id));
    let obj = matches
        .next()
        .ok_or_else(|| CommandError::BadArgs(format!("找不到联系 {}", id)))?;
    if matches.next().is_some() {
        return Err(CommandError::BadArgs("联系 ID 重复".into()));
    }
    Ok(obj)
}
fn edit_relationship_title(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(s, args)?;
    let id =
        text(args, "relationship").ok_or_else(|| CommandError::BadArgs("relationship".into()))?;
    let title = text(args, "title").ok_or_else(|| CommandError::BadArgs("title".into()))?;
    let obj = relationship(s, sheet, id)?;
    if obj.get("attributedTitle").is_some() {
        return Err(CommandError::BadArgs("联系含富文本，不能覆盖".into()));
    }
    let has_title = obj.get("title").and_then(Value::as_str) == Some(title);
    let no_placeholder = obj.get("titleUnedited").is_none();
    if has_title && no_placeholder {
        return Ok(json!({"changed": false}));
    }
    s.apply(Op::SetRelationshipText {
        sheet,
        id: id.to_string(),
        placeholder: false,
        value: Some(json!(title)),
        position: None,
    })?;
    if !no_placeholder {
        s.apply(Op::SetRelationshipText {
            sheet,
            id: id.to_string(),
            placeholder: true,
            value: None,
            position: None,
        })?;
    }
    Ok(json!({"changed": true}))
}
fn topic_set_title(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let omit = flag(args, "omitTitle") == Some(true);
    if omit && text(args, "title") != Some("") {
        return Err(CommandError::BadArgs(
            "省略标题字段时 title 必须为空字符串".into(),
        ));
    }
    let mut title = text(args, "title").filter(|_| !omit);
    if flag(args, "parseTags") == Some(true)
        && let Some(raw) = title
    {
        title = title_tags::apply(session, args, raw)?;
        if title.is_none() {
            return Ok(Value::Null);
        }
    }
    match title {
        // 有局部格式的标题只改文字时，没动到的部分保留格式。
        Some(title) if session.has_rich_title(key) => rich_title::retitle(session, key, title)?,
        title => {
            let title = title.map(str::to_string);
            session.apply(Op::SetTitle { topic: key, title })?;
        }
    }
    topic_edit::clear_callout_placeholder(session, key)?;
    Ok(Value::Null)
}

fn topic_delete(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (removed, released) = removal::remove_topic(session, key)?;
    let mut result = json!({ "removed": removed });
    released.report(&mut result);
    Ok(result)
}

fn topic_move(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    // 普通主题拖出画布变自由主题（topic.dragMove 缺口）：floating 需要 x/y 落点坐标，
    // 不能与 parent/before/after/index/dx/dy 混用。整棵子树随迁，一步撤销还原。
    if flag(args, "floating") == Some(true) {
        let has_exclusive = ["parent", "before", "after", "index", "dx", "dy"]
            .iter()
            .any(|k| args.contains_key(*k));
        if has_exclusive {
            return Err(CommandError::BadArgs(
                "拖出为自由主题不能与 parent/before/after/index/dx/dy 混用".into(),
            ));
        }
        let coord = |name: &str| -> Result<f64, CommandError> {
            let v = args
                .get(name)
                .and_then(Value::as_f64)
                .ok_or_else(|| CommandError::BadArgs(format!("拖出为自由主题需要 {name} 坐标")))?;
            if !v.is_finite() || v.abs() > 1e7 {
                return Err(CommandError::BadArgs(format!(
                    "{name} 须为有限数且绝对值不超过一千万"
                )));
            }
            Ok(v)
        };
        let x = coord("x")?;
        let y = coord("y")?;
        let key = required_topic(session, args, "topic")?;
        let node = session
            .doc()
            .topic(key)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        if node.parent().is_none() {
            return Err(CommandError::BadArgs("中心主题不能拖出为自由主题".into()));
        }
        if node.slot() != &mm_model::Slot::Attached {
            return Err(CommandError::BadArgs(
                "只有普通子主题能拖出为自由主题；已有自由主题请用 dx/dy 位移".into(),
            ));
        }
        session.apply(Op::SetTopicField {
            topic: key,
            key: "position".into(),
            value: Some(json!({ "x": x, "y": y })),
            position: None,
        })?;
        session.apply(Op::Float { topic: key })?;
        return Ok(json!({ "floating": true, "position": { "x": x, "y": y } }));
    }
    if args.contains_key("floating") {
        return Err(CommandError::BadArgs("floating 只接受 true".into()));
    }
    if args.contains_key("dx") || args.contains_key("dy") {
        let has_dx = args.contains_key("dx");
        let has_dy = args.contains_key("dy");
        let has_exclusive = ["parent", "before", "after", "index"]
            .iter()
            .any(|k| args.contains_key(*k));
        if !(has_dx && has_dy) || has_exclusive {
            return Err(CommandError::BadArgs(
                "移动自由主题 需要同时提供 dx 和 dy，且不能含 parent/before/after/index".into(),
            ));
        }
        return topic_edit::move_floating(session, args);
    }

    let key = required_topic(session, args, "topic")?;
    let parent = required_topic(session, args, "parent")?;
    let before = topic(session, args, "before")?;
    let after = topic(session, args, "after")?;
    let explicit = index(args, "index");
    if usize::from(before.is_some())
        + usize::from(after.is_some())
        + usize::from(explicit.is_some())
        > 1
    {
        return Err(CommandError::BadArgs(
            "before、after、index 只能填一个".into(),
        ));
    }

    // 位置按「先把主题取走，再放回去」计算，所以同一个父主题下要扣掉它自己。
    let current = position(session, parent, key);
    let target = match before.or(after) {
        Some(sibling) if sibling == key => {
            return Err(CommandError::BadArgs("不能相对主题自己定位".into()));
        }
        Some(sibling) => {
            let at = position(session, parent, sibling).ok_or_else(|| {
                CommandError::BadArgs("before / after 指定的主题不是新父主题的子主题".into())
            })?;
            let at = at - usize::from(current.is_some_and(|c| c < at));
            at + usize::from(after.is_some())
        }
        None => match explicit {
            Some(at) => at,
            None => {
                let len = session
                    .doc()
                    .topic(parent)
                    .map_or(0, |t| t.children().len());
                len - usize::from(current.is_some())
            }
        },
    };
    // 自由主题的坐标进了分支就没有意义，留着会让它偏离自动布局的位置。
    if session
        .doc()
        .topic(key)
        .is_some_and(|t| matches!(t.slot(), Slot::Aux(kind) if kind == "detached"))
    {
        fields::set_field(session, fields::Owner::Topic(key), "position", None)?;
    }
    session.apply(Op::Move {
        topic: key,
        parent,
        index: target,
    })?;
    Ok(json!({ "index": target }))
}

fn topic_set_folded(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let current = session.doc().topic(key).is_some_and(|t| t.folded);
    let folded = flag(args, "folded").unwrap_or(!current);
    if folded != current {
        session.apply(Op::SetFolded { topic: key, folded })?;
    }
    Ok(json!({ "folded": folded }))
}

// ---- 画布 ----

fn go_to_central(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let target = &session.doc().sheets()[index];
    Ok(json!({"sheetIndex": index, "sheet": target.id, "rootTopic": id_of(session, target.root)}))
}

fn sheet_add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let count = session.doc().sheets().len();
    let title = match text(args, "title") {
        Some(title) => title.to_string(),
        None => format!("{} {}", session.new_names().sheet, count + 1),
    };
    let sheet = session.new_sheet(title)?;
    let (id, root) = (sheet.id.clone(), id_of(session, sheet.root));
    session.apply(Op::InsertSheet {
        index: count,
        sheet: Box::new(sheet),
    })?;
    Ok(json!({ "id": id, "rootTopic": root }))
}

fn sheet_prev(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = sheet(session, args)?;
    let target = current.saturating_sub(1);
    Ok(
        json!({"sheet": session.doc().sheets()[target].id, "sheetIndex": target, "moved": target != current}),
    )
}

fn sheet_next(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let current = sheet(session, args)?;
    let target = (current + 1).min(session.doc().sheets().len() - 1);
    Ok(
        json!({"sheet": session.doc().sheets()[target].id, "sheetIndex": target, "moved": target != current}),
    )
}

fn sheet_rename(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet = sheet(session, args)?;
    session.apply(Op::SetSheetTitle {
        sheet,
        title: text(args, "title").map(str::to_string),
    })?;
    Ok(Value::Null)
}

fn sheet_remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let released = removal::remove_sheet(session, index)?;
    if released.relationships + released.links == 0 {
        return Ok(Value::Null);
    }
    let mut result = json!({});
    released.report(&mut result);
    Ok(result)
}

// ---- 查询 ----

fn doc_stats(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let sheets: Vec<Value> = doc
        .sheets()
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title,
                "rootTopic": id_of(session, s.root),
                "topics": doc.walk(s.root).count(),
            })
        })
        .collect();
    let (access, reason) = match session.access() {
        Access::Editable => ("editable", None),
        Access::ReadOnly(reason) => ("readOnly", Some(reason.as_str())),
    };
    Ok(json!({
        "path": session.path().map(|p| p.display().to_string()),
        "access": access,
        "readOnlyReason": reason,
        "readable": session.is_readable(),
        "active":session.tab_index(), "tabs":tab_info(session)["tabs"].take(),
        "zoom": session.zoom,
        "navigation": session.view.navigation,
        "outliner":session.view.outliner,
        "overview":session.view.overview,
        "smartGuideline":session.view.smart_guideline,
        "alwaysGuideline":session.always_guideline(),
        "guidelineVisible":session.show_guideline(),
        "relationships":session.view.rel_view,
        "relationshipText":session.view.rel_text,
        "relationshipColor":session.view.rel_color.map(|c| c.to_hex()),
        "highlightPath":session.view.path_highlight,
        "appearance":session.appearance(),
    "floatingToolbar":session.floating_toolbar_mode(),
        "defaultZoom":session.default_zoom(),
        "addTopicButton":session.add_topic_button(),
        "formatPanel": session.view.format_panel,
        "visibleTags": (session.view.navigation==Some("markers")).then(||session.tag_rows().len()),
        "visibleNotes": (session.view.navigation==Some("notes")).then(||session.note_rows().len()),
        "dirty": session.is_dirty(),
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "topics": doc.live_count(),
        "sheets": sheets,
        "notices": session.diagnostics().iter().map(|d| json!({
            "code": d.code,
            "message": d.message,
        })).collect::<Vec<_>>(),
    }))
}

fn doc_outline(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let root = doc.sheets()[sheet(session, args)?].root;
    let max_depth = index(args, "maxDepth").unwrap_or(usize::MAX);
    let mut rows = Vec::new();
    let mut stack = vec![(root, 0usize, None::<&str>)];
    while let Some((key, depth, kind)) = stack.pop() {
        let Some(node) = doc.topic(key) else { continue };
        let mut row = json!({
            "id": node.id,
            "title": node.title,
            "depth": depth,
            "children": node.children().len(),
        });
        if let Some(fields) = row.as_object_mut() {
            if node.folded {
                fields.insert("folded".into(), Value::Bool(true));
            }
            if let Some(kind) = kind {
                fields.insert("kind".into(), Value::String(kind.into()));
            }
        }
        rows.push(row);
        if depth < max_depth {
            for group in node.aux().iter().rev() {
                for &child in group.items.iter().rev() {
                    stack.push((child, depth + 1, Some(group.kind.as_str())));
                }
            }
            for &child in node.children().iter().rev() {
                stack.push((child, depth + 1, None));
            }
        }
    }
    Ok(Value::Array(rows))
}

fn topic_get(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let doc = session.doc();
    let node = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
    let ids =
        |keys: &[TopicKey]| -> Vec<String> { keys.iter().map(|&k| id_of(session, k)).collect() };
    Ok(json!({
        "id": node.id,
        "title": node.title,
        "parent": node.parent().map(|p| id_of(session, p)),
        "kind": match node.slot() {
            Slot::Attached => "attached",
            Slot::Aux(kind) => kind.as_str(),
        },
        "children": ids(node.children()),
        "other": node.aux().iter().map(|g| json!({
            "kind": g.kind,
            "topics": ids(&g.items),
        })).collect::<Vec<_>>(),
        "sheet": doc.sheet_of(key).and_then(|i| doc.sheets().get(i)).map(|s| s.id.clone()),
        "folded": node.folded,
        "structure": node.structure,
        // 本软件还不认识、但会原样保留的字段。
        "preservedFields": node.extra.keys().collect::<Vec<_>>(),
        "childOrderLocked": node.order_locked,
        "referenced": node.pinned,
    }))
}

fn fit_map(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let idx = sheet(s, args)?;
    let viewport = |name: &str| {
        args.get(name)
            .and_then(Value::as_u64)
            .filter(|&v| v > 80)
            .map(|v| (v - 80) as f64)
            .ok_or_else(|| {
                CommandError::BadArgs(format!("视口 {name} 必须大于 80，四周各留 40 像素"))
            })
    };
    let (avail_w, avail_h) = (viewport("width")?, viewport("height")?);
    let cw = args.get("contentWidth").and_then(Value::as_u64);
    let ch = args.get("contentHeight").and_then(Value::as_u64);
    let branch = topic(s, args, "topic")?;
    if branch.is_some() && (cw.is_some() || ch.is_some()) {
        return Err(CommandError::BadArgs("选中分支时请省略内容尺寸".into()));
    }
    let (cw, ch) = match (cw, ch) {
        (Some(cw), Some(ch)) if cw > 0 && ch > 0 => (cw as f64, ch as f64),
        (None, None) => {
            let layout = mm_layout::layout_branch(
                s.doc(),
                idx,
                s.branch_root(idx),
                &FontMeasurer,
                &Metrics::default(),
            )
            .ok_or_else(|| CommandError::BadArgs("无法获取画布布局".into()))?;
            let bounds = match branch {
                None => layout.bounds,
                Some(k) => layout
                    .branch_bounds(s.doc(), k)
                    .ok_or_else(|| CommandError::BadArgs("分支在当前画布不可见".into()))?,
            };
            (f64::from(bounds.w), f64::from(bounds.h))
        }
        _ => {
            return Err(CommandError::BadArgs(
                "contentWidth 与 contentHeight 必须成对提供且为正整数".into(),
            ));
        }
    };
    if !(cw > 0.0 && ch > 0.0 && cw.is_finite() && ch.is_finite()) {
        return Err(CommandError::BadArgs("导图没有有效的内容尺寸".into()));
    }
    let scale = (avail_w / cw).min(avail_h / ch);
    Ok(set_zoom(s, scale))
}

fn set_zoom(s: &mut Session, zoom: f64) -> Value {
    s.zoom = zoom.clamp(0.1, 4.0);
    json!({"zoom":s.zoom})
}

fn navigation(s: &mut Session, args: &Args, panel: &'static str) -> Value {
    toggle_panel(&mut s.view.navigation, args, panel);
    json!({"enabled":s.view.navigation==Some(panel),"navigation":s.view.navigation})
}

fn format_panel(s: &mut Session, args: &Args, panel: &'static str) -> Value {
    toggle_panel(&mut s.view.format_panel, args, panel);
    json!({"enabled":s.view.format_panel==Some(panel),"formatPanel":s.view.format_panel})
}

fn toggle_panel(current: &mut Option<&'static str>, args: &Args, panel: &'static str) {
    let active = *current == Some(panel);
    let enabled = flag(args, "enabled").unwrap_or(!active);
    if enabled {
        *current = Some(panel);
    } else if active {
        *current = None;
    }
}

fn outline_create(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    if s.doc().sheets().iter().any(|sheet| sheet.root == key) {
        let mut child = args.clone();
        child.insert("parent".into(), json!(id_of(s, key)));
        return topic_add_child(s, &child);
    }
    topic_add_sibling(s, args)
}

fn outline_delete(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let parent = s
        .doc()
        .topic(key)
        .and_then(|t| t.parent())
        .ok_or_else(|| CommandError::BadArgs("不能删除大纲根主题".into()))?;
    let at = position(s, parent, key);
    let siblings = s
        .doc()
        .topic(parent)
        .ok_or(mm_model::ModelError::NoSuchTopic)?
        .children();
    let next = at
        .and_then(|at| {
            siblings
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| siblings.get(i)))
        })
        .copied()
        .unwrap_or(parent);
    let next = id_of(s, next);
    let mut result = topic_delete(s, args)?;
    result["next"] = json!(next);
    Ok(result)
}

fn outline_next_sibling(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let doc = s.doc();
    let target = doc
        .topic(key)
        .and_then(|t| t.parent())
        .and_then(|parent| {
            let index = position(s, parent, key)?;
            doc.topic(parent)?.children().get(index + 1)
        })
        .ok_or_else(|| CommandError::BadArgs("没有下一个同级主题".into()))?;
    Ok(json!({"topic":id_of(s,*target),"sheetIndex":doc.sheet_of(*target)}))
}

fn caret_target(s: &Session, args: &Args, end: bool) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let topic = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let value = text(args, "draft").unwrap_or_else(|| topic.title_str());
    let offset = if end { value.chars().count() } else { 0 };
    Ok(json!({"topic":topic.id,"offset":offset,"sheetIndex":s.doc().sheet_of(key)}))
}

fn line_break(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let topic = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let draft = text(args, "draft");
    let value = draft.unwrap_or_else(|| topic.title_str());
    let len = value.chars().count();
    let start = index(args, "start").unwrap_or(len);
    let end = index(args, "end").unwrap_or(start);
    if start > end || end > len {
        return Err(CommandError::BadArgs("换行选区超出标题范围".into()));
    }
    let mut title: String = value.chars().take(start).collect();
    title.push('\n');
    title.extend(value.chars().skip(end));
    if draft.is_none() {
        s.apply(Op::SetTitle {
            topic: key,
            title: Some(title.clone()),
        })?;
        topic_edit::clear_callout_placeholder(s, key)?;
    }
    Ok(json!({"title":title,"offset":start+1}))
}

fn tab_info(s: &Session) -> Value {
    json!({
        "active": s.tab_index(),
        "tabs": s.tabs().map(|t| json!({
            "untitled": t.path().is_none(),
            "dirty": t.is_dirty(),
        })).collect::<Vec<_>>(),
    })
}

/// 复用窗口已量字的布局。参数校验和选点与无窗口命令共用。
pub fn navigate_with_layout(
    s: &Session,
    id: &str,
    args: &Args,
    layout: &mm_layout::SheetLayout,
) -> Result<Value, CommandError> {
    find(id)
        .ok_or_else(|| CommandError::UnknownCommand(id.into()))?
        .check_args(args)?;
    match id {
        "select.navigate" => selection::navigate_in(s, args, Some(layout)),
        "select.extend" => selection::extend_in(s, args, Some(layout)),
        "select.boxSelect" => selection::box_select_in(s, args, Some(layout)),
        _ => Err(CommandError::BadArgs("只支持画布方向键和框选命令".into())),
    }
}

fn floating_toolbar(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let action = text(args, "action").unwrap_or_default();
    let mut content = "";

    match action {
        "style" => {
            s.view.format_panel = Some("style");
        }
        "marker" => {
            s.view.format_panel = Some("marker");
        }
        "note" => {
            if let Some(notes) = s.doc().topic(key).and_then(|t| t.extra.get("notes")) {
                if elements::RICH_NOTES.iter().any(|k| notes.get(*k).is_some()) {
                    return Err(CommandError::BadArgs("已有富文本笔记，跳过纯文本".into()));
                }
                content = notes
                    .pointer("/plain/content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CommandError::BadArgs("笔记格式未知，无法编辑".into()))?;
            }
        }
        _ => {
            return Err(CommandError::BadArgs(format!(
                "未知的浮动工具栏动作 {action}"
            )));
        }
    }

    Ok(json!({
        "topic": id_of(s, key),
        "sheetIndex": s.doc().sheet_of(key),
        "action": action,
        "text": content,
    }))
}

pub fn zen_keys() -> Vec<(&'static str, &'static str)> {
    let [save, undo, redo, exit] = if cfg!(target_os = "macos") {
        ["⌘S", "⌘Z", "⇧⌘Z", "⌥⌘F"]
    } else {
        ["Ctrl+S", "Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+Alt+F"]
    };
    vec![
        ("添加子主题", "Tab"),
        ("添加同级主题", "Enter"),
        ("编辑标题", "Space"),
        ("保存", save),
        ("撤销", undo),
        ("重做", redo),
        ("切换专注模式", exit),
    ]
}

fn zen_popup(s: &mut Session, args: &Args, name: &'static str) -> Result<Value, CommandError> {
    if s.view.zen.is_none() {
        return Err(CommandError::BadArgs("请先进入专注模式".into()));
    }
    let enabled = flag(args, "enabled").unwrap_or(s.view.zen_popup != Some(name));
    if enabled {
        s.view.zen_popup = Some(name);
    } else if s.view.zen_popup == Some(name) {
        s.view.zen_popup = None;
    }
    Ok(json!({ "enabled": enabled }))
}

pub fn pitch_keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("空格 / → / ↓", "下一步"),
        ("← / ↑", "上一步"),
        ("Shift + →", "跳过分支"),
        ("Shift + ←", "返回上级"),
        ("A", "切换动效"),
        ("Esc / Q", "退出演说"),
        ("?", "快捷键"),
    ]
}
