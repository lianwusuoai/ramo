//! 命令入口：菜单、工具栏、右键菜单里直接对应一条引擎命令的项（[`Action::Run`]、
//! [`Action::RunWith`]）。
//!
//! 参数按命令登记的参数表（`ParamSpec`）自动补：`topic` 取选中的主题（多选时取一组），
//! `parent` 取选中的主题或中心主题，`sheet` 取当前画布，导出一律允许覆盖（系统的
//! 保存对话框已经问过）。需要文件的先弹系统对话框；还缺必填参数、或者有值得调的
//! 选项时，弹一个小表单让用户填。表单的每个字段都来自命令的参数表，提交时仍然只
//! 调用这一条命令，失败的原因留在表单上，不吞掉。
//!
//! [`Action::Run`]: crate::Action::Run
//! [`Action::RunWith`]: crate::Action::RunWith

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use mm_session::commands::{self, Args, ParamKind, ParamSpec};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 打开文件时用的过滤：显示名和扩展名。空扩展名表示任意文件。
fn open_filter(id: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match id {
        "insert.localImage" | "image.change" | "marker.custom" | "map.backgroundImage" => {
            (tr("图片"), &["png", "jpg", "jpeg", "svg", "gif", "webp"])
        }
        "style.shapeSvg" => ("SVG", &["svg"]),
        "look.fromMap" | "look.follow" => ("Xmind", &["xmind"]),
        "insert.audioNote" => (tr("音频"), &["m4a", "mp3", "wav", "aac", "ogg", "webm"]),
        "insert.attachment" | "insert.fileLink" => (tr("任意文件"), &[]),
        "file.previewMarkdown" => ("Markdown", &["md", "markdown"]),
        "import.markdown" => ("Markdown", &["md", "markdown", "txt"]),
        "import.mermaid" => ("Mermaid", &["mmd", "mermaid", "txt"]),
        "import.opml" => ("OPML", &["opml", "xml"]),
        "import.bookmarks" => ("HTML", &["html", "htm"]),
        "import.csv" => ("CSV", &["csv", "tsv", "txt"]),
        "import.excel" => ("Excel", &["xlsx", "xlsm"]),
        "import.freeMind" => ("FreeMind", &["mm"]),
        "import.textBundle" => ("TextBundle", &["textbundle", "textpack"]),
        "import.word" => ("Word", &["docx"]),
        "import.otherMindMap" => (
            tr("思维导图"),
            &[
                "mmap", "mindnode", "emmx", "itmz", "mind", "lighten", "mm", "opml",
            ],
        ),
        "import.template" => (tr("模板"), &["xmt", "xmind"]),
        "import.customTheme" => (tr("风格"), &["xtheme", "json"]),
        _ => return None,
    })
}

/// 选文件夹的命令和参数名。
fn folder_param(id: &str) -> Option<&'static str> {
    match id {
        "insert.folderLink" | "import.folderTree" => Some("path"),
        "export.image.splitByMainBranch" => Some("directory"),
        _ => None,
    }
}

/// 导出时建议的文件名和扩展名。`format` 是表单里选的格式（有的话）。
fn save_target(id: &str, format: Option<&str>) -> Option<(String, String)> {
    let ext = match id {
        "file.export.svg" => "svg".to_string(),
        "export.pdf" => "pdf".to_string(),
        "pitch.video" => "mp4".to_string(),
        "export.csv" => "csv".to_string(),
        "export.org" => "org".to_string(),
        "export.plain" => "txt".to_string(),
        "export.mermaid" => "mmd".to_string(),
        "export.webPage" => "html".to_string(),
        "export.textBundle" => "textpack".to_string(),
        "export.word" => "docx".to_string(),
        "export.excel" | "export.taskExcel" => "xlsx".to_string(),
        "export.powerpoint" => "pptx".to_string(),
        "export.taskCalendar" => "ics".to_string(),
        "export.customTheme" => "xtheme".to_string(),
        "file.saveSheetAs" | "tools.dataMasking" => "xmind".to_string(),
        "outline.exportPrint" => "pdf".to_string(),
        "export.saveEquation" => "png".to_string(),
        "export.saveAudio" => "m4a".to_string(),
        "file.openAttachment" => String::new(),
        "export.branch" | "export.zone" => match format.unwrap_or("png") {
            "markdown" => "md".to_string(),
            other => other.to_string(),
        },
        _ => return None,
    };
    let stem = match id {
        "export.branch" => tr("分支"),
        "export.zone" => tr("专区"),
        "file.saveSheetAs" => tr("画布"),
        "tools.dataMasking" => tr("打码副本"),
        "outline.exportPrint" => tr("大纲"),
        "export.saveEquation" => tr("方程"),
        "export.saveAudio" => tr("语音备注"),
        "export.taskExcel" | "export.taskCalendar" => tr("任务"),
        "export.customTheme" => tr("风格"),
        "file.openAttachment" => tr("附件"),
        _ => tr("导图"),
    };
    if ext.is_empty() {
        return Some((stem.to_string(), ext));
    }
    Some((format!("{stem}.{ext}"), ext))
}

/// 总是先弹表单的命令：有值得调的选项（导出内容、格式……）。
fn form_first(id: &str) -> bool {
    matches!(
        id,
        "export.pdf"
            | "export.branch"
            | "export.zone"
            | "export.pdf.scope"
            | "export.pdf.background"
            | "export.image.content"
            | "export.image.branding"
            | "export.removeWatermark"
            | "export.image.splitByMainBranch"
            | "import.pasteContent"
            | "file.newFromTemplate"
            | "file.newFromLibrary"
            | "file.securityPrompt"
            | "view.filter"
            | "map.watermark"
            | "insert.diagram"
            | "export.embedCode"
            | "numbers.set"
            | "numbers.display"
            | "style.named.apply"
            | "style.named.forNew"
            | "rel.endTexts"
            | "rel.note"
            | "topic.widthRange"
            | "text.part"
            | "text.fontWeight"
            | "style.borderWidth"
            | "style.borderPattern"
            | "style.fillPattern"
            | "style.branchColor"
            | "style.branchWidth"
            | "topic.width"
            | "image.size"
            | "image.border"
            | "equation.resize"
            | "task.dates"
            | "task.duration"
            | "task.assignee"
            | "task.highlight"
            | "task.globalSettings"
            | "task.workingDays"
            | "zone.create"
            | "zone.autoFit"
            | "theme.smartColorTheme"
            | "theme.createFromCurrent"
            | "theme.customList"
            | "edit.autofill"
            | "insert.audioNote"
            | "marker.custom"
            | "marker.legend"
            | "note.edit"
            | "pref.shortcuts"
            | "pref.calendars"
            | "structure.mindMap"
            | "structure.logic"
            | "structure.brace"
            | "structure.org"
            | "structure.tree"
            | "structure.timeline"
            | "structure.fishbone"
            | "structure.matrix"
            | "structure.grid"
            | "structure.treeTable"
    )
}

/// 结果值得看的命令：执行后把返回的内容显示在「结果」窗口里。
fn shows_result(id: &str) -> bool {
    matches!(
        id,
        "file.properties"
            | "doc.outline"
            | "topic.get"
            | "edit.batch"
            | "pitch.preview"
            | "pitch.presenterView"
            | "pref.shortcuts"
            | "pref.calendars"
            | "theme.customList"
            | "theme.createFromCurrent"
            | "file.securityPrompt"
            | "marker.custom"
            | "edit.autofill"
    )
}

/// 有固定选项的参数：（值，显示名）。
fn choices(id: &str, param: &str) -> Option<&'static [(&'static str, &'static str)]> {
    const IMAGE: &[(&str, &str)] = &[("png", "PNG"), ("jpeg", "JPEG"), ("svg", "SVG")];
    Some(match (id, param) {
        ("export.pdf", "fonts") => &[("embed", "能选中和搜索"), ("outline", "画成轮廓，不能选中")],
        ("export.pdf", "content") => &[("map", "导图"), ("outline", "大纲"), ("pitch", "演说")],
        ("export.branch", "format") => &[
            ("png", "PNG"),
            ("jpeg", "JPEG"),
            ("svg", "SVG"),
            ("markdown", "Markdown"),
            ("opml", "OPML"),
        ],
        ("export.zone" | "export.image.splitByMainBranch", "format") => IMAGE,
        ("export.copyAsImage", "format") => &[("png", "PNG"), ("svg", "SVG")],
        ("export.pdf.scope", "scope") => &[("current", "当前画布"), ("all", "全部画布")],
        ("export.pdf.scope", "scale") => &[("1", "1 倍"), ("2", "2 倍")],
        ("export.image.content", "content") => &[
            ("currentSheet", "当前画布"),
            ("allSheets", "全部画布"),
            ("branch", "选中分支"),
        ],
        ("export.image.branding", "position") => &[
            ("bottomLeft", "左下"),
            ("bottomCenter", "底部居中"),
            ("bottomRight", "右下"),
        ],
        ("text.part", "format") => &[
            ("bold", "粗体"),
            ("italic", "斜体"),
            ("strike", "删除线"),
            ("highlight", "高亮"),
            ("link", "链接"),
            ("clear", "清除"),
        ],
        ("insert.equation", "size") => &[("small", "小"), ("medium", "中"), ("large", "大")],
        ("theme.skeleton", "skeleton") => &[
            ("mindMap-classic", "思维导图"),
            ("mindMap-handDrawn", "手绘思维导图"),
            ("logic-right", "逻辑图"),
            ("brace-right", "括号图"),
            ("org-down", "组织结构图"),
            ("tree-right", "树形图"),
            ("timeline-horizontal", "时间轴"),
            ("fishbone-left", "鱼骨图"),
            ("matrix", "矩阵"),
            ("grid", "网格"),
            ("treeTable", "树型表格"),
        ],
        ("theme.clearOwnStyles", "scope") => &[
            ("colors", "只清颜色"),
            ("shapes", "只清形状和线形"),
            ("all", "全部样式"),
        ],
        ("structure.mindMap", "variant") => &[
            ("clockwise", "顺时针"),
            ("anticlockwise", "逆时针"),
            ("balanced", "平衡"),
            ("unbalanced", "向右"),
        ],
        ("structure.logic" | "structure.brace", "variant") => {
            &[("right", "向右"), ("left", "向左")]
        }
        ("structure.org", "variant") => &[("down", "向下"), ("up", "向上")],
        ("structure.tree", "variant") => &[
            ("right", "向右"),
            ("left", "向左"),
            ("branchAlignedRight", "分支对齐（右）"),
            ("branchAlignedLeft", "分支对齐（左）"),
        ],
        ("insert.commandLink", "command") => &[
            ("pitch.present", "全屏演说"),
            ("pitch.presentWindowed", "窗口演说"),
            ("view.outliner", "大纲"),
            ("view.mindMap", "导图"),
            ("view.fitMap", "适应窗口"),
            ("gantt.open", "甘特图"),
            ("project.today", "今日工作台"),
            ("project.risks", "甘特图风险"),
        ],
        ("map.watermark", "density") => {
            &[("sparse", "稀疏"), ("normal", "普通"), ("dense", "密集")]
        }
        ("topic.moveInfo", "what") => &[
            ("labels", "标签"),
            ("markers", "标记"),
            ("note", "笔记"),
            ("link", "链接"),
            ("image", "图片"),
            ("task", "任务"),
            ("details", "说明"),
        ],
        ("insert.diagram", "kind") => &[
            ("venn", "维恩图"),
            ("onion", "洋葱图"),
            ("funnel", "漏斗图"),
            ("pyramid", "金字塔"),
        ],
        ("map.backgroundImage", "fit") => &[
            ("cover", "铺满"),
            ("contain", "整张显示"),
            ("tile", "重复平铺"),
        ],
        ("structure.timeline", "variant") => &[
            ("horizontal", "水平"),
            ("horizontalUp", "水平向上"),
            ("horizontalDown", "水平向下"),
            ("vertical", "垂直"),
        ],
        ("structure.fishbone", "variant") => &[("leftHeaded", "头向左"), ("rightHeaded", "头向右")],
        ("structure.matrix", "variant") => &[("row", "按行"), ("column", "按列")],
        ("structure.grid", "variant") => &[("standard", "标准"), ("brainstorming", "头脑风暴")],
        ("structure.treeTable", "variant") => &[
            ("leftTitle", "标题在左"),
            ("topTitle", "标题在上"),
            ("rightTitle", "标题在右"),
            ("bottomTitle", "标题在下"),
        ],
        ("text.fontWeight", "value") => &[
            ("300", "细"),
            ("normal", "常规"),
            ("600", "中粗"),
            ("bold", "粗"),
            ("900", "特粗"),
        ],
        ("style.borderWidth", "value") => {
            &[("0", "无"), ("1", "1"), ("2", "2"), ("3", "3"), ("5", "5")]
        }
        ("style.borderPattern", "value") => &[
            ("solid", "实线"),
            ("dash", "虚线"),
            ("dot", "点线"),
            ("dash-dot", "点划线"),
            ("handdrawn-solid", "手绘"),
            ("none", "无"),
        ],
        ("style.fillPattern", "value") => &[
            ("solid", "纯色"),
            ("solid-hand-drawn", "手绘纯色"),
            ("hachure", "斜线"),
            ("crossing", "交叉线"),
            ("none", "无"),
        ],
        ("style.branchWidth", "value") => &[("thin", "细"), ("medium", "中"), ("thick", "粗")],
        ("task.duration", "mode") => &[("fixed", "固定"), ("auto", "自动计算")],
        ("task.dependency", "type") => &[
            ("FS", "完成后开始"),
            ("SS", "同时开始"),
            ("FF", "同时完成"),
            ("SF", "开始后完成"),
        ],
        ("task.highlight", "filter") => &[("done", "已完成"), ("todo", "未完成"), ("all", "全部")],
        ("view.filter", "taskStatus") => &[
            ("any", "有任务"),
            ("todo", "未完成"),
            ("done", "已完成"),
            ("cancelled", "已取消"),
        ],
        ("edit.autofill", "pattern") => &[
            ("auto", "自动"),
            ("number", "数字"),
            ("alpha", "字母"),
            ("weekday", "星期"),
            ("month", "月份"),
            ("quarter", "季度"),
        ],
        ("edit.autofill", "target") => &[("children", "子主题"), ("siblings", "同级主题")],
        ("note.edit", "display") => &[
            ("icon", "只显示图标"),
            ("block", "显示内容"),
            ("sheet", "跟随画布"),
        ],
        ("outline.insertElements", "kind") => &[
            ("note", "笔记"),
            ("label", "标签"),
            ("todo", "待办"),
            ("task", "任务"),
            ("webLink", "网页链接"),
            ("topicLink", "主题链接"),
            ("marker", "标记"),
            ("equation", "方程"),
        ],
        ("file.openAttachment", "mode") => &[("saveAndOpen", "保存并打开"), ("saveOnly", "只保存")],
        ("pref.shortcuts", "action") => &[
            ("list", "列出"),
            ("search", "搜索"),
            ("set", "设置"),
            ("reset", "恢复一项"),
            ("resetAll", "全部恢复"),
        ],
        ("pref.calendars", "action") => &[
            ("list", "列出"),
            ("create", "新建"),
            ("duplicate", "复制"),
            ("rename", "改名"),
            ("delete", "删除"),
            ("setWorkingDays", "设工作日"),
            ("setExceptions", "设例外"),
        ],
        ("marker.custom", "action") => &[
            ("import", "导入图片"),
            ("apply", "加到主题"),
            ("list", "列出"),
            ("createGroup", "新建分组"),
            ("renameGroup", "分组改名"),
            ("deleteGroup", "删除分组"),
            ("move", "移到分组"),
        ],
        _ => return None,
    })
}

/// 参数在表单上的名字。没列出的用参数说明。
fn field_name(param: &ParamSpec) -> &'static str {
    match param.name {
        "url" => tr("网址"),
        "label" => tr("标签"),
        "fromChar" => tr("从第几个字"),
        "toChar" => tr("到第几个字"),
        "startText" => tr("起点文字"),
        "endText" => tr("终点文字"),
        "path" => tr("文件"),
        "directory" => tr("文件夹"),
        "target" => tr("目标主题"),
        "backlink" => tr("同时添加返回链接"),
        "latex" => tr("LaTeX 公式"),
        "size" => tr("大小"),
        "sticker" => tr("贴纸"),
        "illustration" => tr("插画"),
        "width" => tr("宽度"),
        "height" => tr("高度"),
        "name" => tr("名称"),
        "content" => tr("内容"),
        "format" => tr("格式"),
        "zone" => tr("专区"),
        "markdown" => "Markdown",
        "text" => tr("文本"),
        "title" => tr("标题"),
        "image" => tr("图片"),
        "scope" => tr("范围"),
        "scale" => tr("倍数"),
        "enabled" => tr("启用"),
        "position" => tr("位置"),
        "variant" => tr("方向"),
        "value" => tr("取值"),
        "pattern" => tr("规则"),
        "template" => tr("模板"),
        "item" => tr("图库条目"),
        "skeleton" => tr("骨架"),
        "seed" => tr("主色"),
        "colors" => tr("6 个颜色"),
        "start" => tr("开始日期"),
        "due" => tr("截止日期"),
        "duration" => tr("时长（天）"),
        "mode" => tr("方式"),
        "type" => tr("类型"),
        "progress" => tr("进度 %"),
        "priority" => tr("优先级"),
        "assignees" => tr("负责人列表"),
        "add" => tr("添加负责人"),
        "remove" => tr("移除"),
        "role" => tr("职责"),
        "status" => tr("状态"),
        "filter" => tr("范围"),
        "clear" => tr("清除"),
        "taskStatus" => tr("任务状态"),
        "marker" => tr("标记"),
        "from" => tr("现有标记"),
        "to" => tr("换成"),
        "opacity" => tr("不透明度"),
        "fit" => tr("摆放方式"),
        "borderColor" => tr("边框颜色"),
        "borderWidth" => tr("边框粗细"),
        "lockRatio" => tr("锁定比例"),
        "boundary" => tr("外框"),
        "level" => tr("级别"),
        "number" => tr("数字"),
        "count" => tr("数量"),
        "action" => tr("操作"),
        "query" => tr("关键词"),
        "command" => tr("命令"),
        "shortcut" => tr("快捷键"),
        "word" => tr("单词"),
        "fix" => tr("自动修正"),
        "workingDays" => tr("工作日"),
        "exceptions" => tr("例外日期"),
        "calendar" => tr("日历"),
        "skipNonWorkingDays" => tr("跳过非工作日"),
        "hideCreator" => tr("隐藏创建者"),
        "tapered" => tr("渐细"),
        "padding" => tr("留白"),
        "dx" => tr("水平偏移"),
        "dy" => tr("垂直偏移"),
        "copyItems" => tr("复制归属"),
        "autoFitContent" => tr("自动适配内容"),
        "folded" => tr("折叠"),
        "items" => tr("包含的主题"),
        "x" => tr("横坐标"),
        "y" => tr("纵坐标"),
        "id" => tr("编号"),
        "background" => tr("背景色"),
        "primaryColor" => tr("主色"),
        "apply" => tr("立即应用"),
        "applyId" => tr("风格"),
        "runs" => tr("分段（JSON）"),
        "ops" => tr("富文本（JSON）"),
        "src" => tr("图片地址"),
        "autoplay" => tr("自动播放"),
        "thumbnail" => tr("缩略图地址"),
        "fetch" => tr("抓取网页信息"),
        "durationMs" => tr("时长（毫秒）"),
        "trust" => tr("加入可信列表"),
        "clearTrusted" => tr("清空可信列表"),
        "confirmed" => tr("确认有风险仍打开"),
        "discardChanges" => tr("放弃未保存的修改"),
        "description" => tr("说明"),
        "group" => tr("分组"),
        "newName" => tr("新名字"),
        "toGroup" => tr("目标分组"),
        "markerId" => tr("标记"),
        "force" => tr("强制"),
        "color" => tr("颜色"),
        "shadowVisible" => tr("显示阴影"),
        "italic" => tr("斜体"),
        "dependency" => tr("依赖"),
        "kind" => tr("元素"),
        "html" => "HTML",
        "display" => tr("显示方式"),
        "fontFamily" => tr("字体"),
        "cost" => tr("花费"),
        "hours" => tr("工时（小时）"),
        "currency" => tr("货币符号"),
        "fontSize" => tr("字号"),
        "rotation" => tr("旋转角度"),
        "density" => tr("疏密"),
        "words" => tr("盖住的词"),
        "what" => tr("移哪一样"),
        "copy" => tr("留着原来的"),
        "keepOwn" => tr("自己有的都不动，只补没有的"),
        "h264" => tr("用 ffmpeg 编成手机也能放的格式"),
        "secondsPerSlide" => tr("每页停几秒"),
        "password" => tr("密码"),
        "hint" => tr("密码提示"),
        "fonts" => tr("文字"),
        "attachments" => tr("装进附件"),
        "discardFormatting" => tr("丢掉格式"),
        _ => {
            if crate::i18n::source_language() {
                param.doc
            } else {
                param.name
            }
        }
    }
}

/// 表单里的一个字段。
struct Field {
    spec: &'static ParamSpec,
    text: String,
    on: bool,
    /// 可选的开关只有用户动过才提交。
    touched: bool,
}

/// 贴纸、插画的搜索结果。
#[derive(Default)]
struct ArtPicker {
    query: String,
    searched: Option<String>,
    hits: Vec<(String, String)>,
}

/// 正在填的命令表单。
pub(crate) struct Form {
    id: &'static str,
    title: String,
    fixed: Args,
    fields: Vec<Field>,
    error: Option<String>,
    art: Option<ArtPicker>,
    /// 打开表单时从文档或引擎取来的下拉选项。
    dynamic: Vec<(&'static str, Vec<(String, String)>)>,
}

// 每个导出表单最多保留一个选项，清单之外的参数（尤其是路径、覆盖设置）不记。
fn export_field(id: &str) -> Option<&'static str> {
    match id {
        "export.pdf" => Some("content"),
        "export.branch" | "export.zone" | "export.image.splitByMainBranch" => Some("format"),
        _ => None,
    }
}

impl Form {
    /// 字段当前的文本（测试和界面都用）。
    fn value(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.spec.name == name)
            .map(|f| f.text.as_str())
            .filter(|t| !t.trim().is_empty())
    }
}

/// 把 base64 文本解成字节。只接受标准字母表；遇到别的字符返回 `None`。
/// 命令结果 `dataUrl` 里的 PNG，解码成界面能用的图。
pub(crate) fn data_url_image(result: &Value) -> Option<egui::ColorImage> {
    let data = result
        .get("dataUrl")?
        .as_str()?
        .strip_prefix("data:image/png;base64,")?;
    let rgba = image::load_from_memory(&base64_decode(data)?)
        .ok()?
        .to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

pub(super) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn sextet(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    let bytes: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= sextet(c)? << (18 - 6 * i);
        }
        let take = chunk.len().saturating_sub(1);
        for i in 0..take {
            out.push(((acc >> (16 - 8 * i)) & 0xFF) as u8);
        }
    }
    Some(out)
}

impl App {
    /// 菜单「插入 → 联系」等需要两个主题的入口正在等用户点第二个主题。
    pub(crate) fn linking_from(&self) -> Option<&str> {
        self.link_from.as_deref()
    }

    /// 正在显示的命令表单是哪条命令。
    pub fn form_command(&self) -> Option<&'static str> {
        self.form.as_ref().map(|f| f.id)
    }

    /// 选中的主题落在哪个父主题的第几个位置（概要用）。中心主题返回 `None`。
    fn summary_args(&self) -> Option<Value> {
        let doc = self.session.doc();
        let keys: Vec<mm_model::TopicKey> = if self.multiple.is_empty() {
            vec![self.selected_key()?]
        } else {
            self.multiple.iter().copied().collect()
        };
        let first = doc.topic(*keys.first()?)?;
        let Some(parent) = first.parent() else {
            // 只有单选中心主题时才覆盖全部子主题。父子混选不能取决于集合遍历顺序。
            return (keys.len() == 1).then(|| json!({ "topic": first.id }));
        };
        let siblings = doc.topic(parent)?.children();
        let mut indexes = Vec::new();
        for key in &keys {
            if doc.topic(*key)?.parent() != Some(parent) {
                return None;
            }
            indexes.push(siblings.iter().position(|k| k == key)?);
        }
        let start = indexes.iter().copied().min()?;
        let end = indexes.iter().copied().max()?;
        Some(json!({ "topic": doc.topic(parent)?.id, "start": start, "end": end }))
    }

    /// 执行一个命令入口：补参数、按需选文件或弹表单，然后调用命令。
    pub(crate) fn invoke(&mut self, id: &'static str, preset: &str) {
        if id == "app.installUpdate" {
            self.check_updates();
            return;
        }
        let Some(spec) = commands::find(id) else {
            self.status = Some(message("没有这条命令：{id}", &[&id]));
            return;
        };
        let mut args = match serde_json::from_str::<Value>(preset) {
            Ok(Value::Object(map)) => map,
            _ => Args::new(),
        };
        // 预设里的 "$selected" 换成选中的主题。
        for value in args.values_mut() {
            if value == "$selected" {
                match self.selected_id() {
                    Some(id) => *value = json!(id),
                    None => {
                        self.status = Some(tr("请先选择一个主题").into());
                        return;
                    }
                }
            }
        }
        if id == "topic.addSummary" {
            match self.summary_args() {
                Some(Value::Object(map)) => args.extend(map),
                _ => {
                    self.status = Some(tr("请选择同一父主题下的一个或几个主题").into());
                    return;
                }
            }
        }
        if id == "rel.add" && !args.contains_key("topic") {
            let ids = self.multiple_ids();
            if ids.len() == 2 {
                args.insert("topic".into(), json!(ids));
            } else if let Some(from) = self.selected_id() {
                self.link_from = Some(from);
                self.status = Some(tr("点选要连接的另一个主题（Esc 取消）").into());
                return;
            } else {
                self.status = Some(tr("请先选择联系的起点主题").into());
                return;
            }
        }
        for param in spec.params {
            if args.contains_key(param.name) {
                continue;
            }
            match (param.name, param.kind) {
                ("topic", ParamKind::TopicSelection) => {
                    let ids = self.multiple_ids();
                    if ids.len() > 1 {
                        args.insert("topic".into(), json!(ids));
                    } else if let Some(id) = self.selected_id() {
                        args.insert("topic".into(), json!(id));
                    }
                }
                // 可选的主题参数（结构、自动填充等）默认作用在选中的主题上；
                // 安全检查按填的网址查，不替用户缩小范围。
                ("topic", ParamKind::Topic)
                    if param.required || !matches!(id, "file.securityPrompt" | "sync.clone") =>
                {
                    if let Some(id) = self.selected_id() {
                        args.insert("topic".into(), json!(id));
                    }
                }
                ("parent", ParamKind::Topic | ParamKind::TopicSelection) => {
                    let ids = self.multiple_ids();
                    if param.kind == ParamKind::TopicSelection && ids.len() > 1 {
                        args.insert("parent".into(), json!(ids));
                    } else if let Some(id) = self.selected_id().or_else(|| self.root_id()) {
                        args.insert("parent".into(), json!(id));
                    }
                }
                ("sheet", _) => {
                    args.insert("sheet".into(), json!(self.sheet));
                }
                ("relationship", _) => {
                    if let [id] = self.relationships.as_slice() {
                        args.insert("relationship".into(), json!(id));
                    }
                }
                ("overwrite", _) => {
                    args.insert("overwrite".into(), json!(true));
                }
                ("zone", _) if param.required => {
                    // 选中的专区；画布上只有一个专区时就是它。
                    let zones = crate::relzone_canvas::sheet_zones(self.session.doc(), self.sheet);
                    let chosen = self
                        .zone_selected
                        .clone()
                        .filter(|z| zones.iter().any(|g| g.id == *z))
                        .or_else(|| match zones.as_slice() {
                            [only] => Some(only.id.clone()),
                            _ => None,
                        });
                    if let Some(zone) = chosen {
                        args.insert("zone".into(), json!(zone));
                    }
                }
                _ => {}
            }
        }
        let needs_topic = spec
            .params
            .iter()
            .any(|p| p.name == "topic" && p.required && !args.contains_key("topic"));
        if needs_topic {
            self.status = Some(tr("请先选择一个主题").into());
            return;
        }
        // 已有的背景图片只调摆放和深浅，不重新选文件；去掉时更不用选。
        let wallpaper = id == "map.backgroundImage" && args.contains_key("clear");
        // 「另外盖住这些词」先问是哪些词；水印设为默认不用再填内容。
        let ask = match id {
            "tools.dataMasking" => args.get("words") == Some(&json!("")),
            "map.watermark" => !args.contains_key("forNew"),
            _ => form_first(id),
        };
        if ask && id == "tools.dataMasking" {
            args.remove("words");
        }
        if !ask {
            if id == "tools.mergeFiles" {
                let files = self.dialogs.open_files("Xmind", &["xmind"]);
                if files.is_empty() {
                    return;
                }
                let paths: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
                args.insert("paths".into(), json!(paths));
            } else if let Some(param) = folder_param(id) {
                match self.dialogs.pick_folder() {
                    Some(path) => {
                        args.insert(param.into(), json!(path.display().to_string()));
                    }
                    None => return,
                }
            } else if let Some((kind, extensions)) = open_filter(id).filter(|_| !wallpaper) {
                match self.dialogs.open_file(kind, extensions) {
                    Some(path) if id == "file.previewMarkdown" => {
                        return self.open_markdown_preview(path);
                    }
                    Some(path) if matches!(id, "import.csv" | "import.excel") => {
                        return self.open_table(id, path.display().to_string());
                    }
                    Some(path) => {
                        args.insert("path".into(), json!(path.display().to_string()));
                    }
                    None => return,
                }
            } else if let Some((name, ext)) = save_target(id, None) {
                match self.dialogs.save(&name, &ext) {
                    Some(path) => {
                        args.insert("path".into(), json!(path.display().to_string()));
                    }
                    None => return,
                }
            }
        }
        let missing = spec
            .params
            .iter()
            .any(|p| p.required && !args.contains_key(p.name));
        let adjust = wallpaper && args.get("clear") == Some(&json!(false));
        if missing || adjust || ask {
            self.open_form(id, spec.params, args);
        } else {
            self.execute(id, args);
        }
    }

    /// 花费、工时已经填过的，表单里先写上。
    fn known_number(&self, id: &str, name: &str) -> Option<String> {
        if (id, name) == ("topic.details", "text") {
            return mm_layout::numbers::extension(
                &self.selected_topic()?.extra,
                mm_layout::DETAILS,
            )?
            .get("text")?
            .as_str()
            .map(str::to_owned);
        }
        if id == "map.backgroundImage" {
            let extra = &self.session.doc().sheets().get(self.sheet)?.extra;
            let value = mm_layout::numbers::extension(extra, mm_layout::WALLPAPER)?.get(name)?;
            return Some(
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned),
            );
        }
        if (id, name) == ("topic.markdown", "markdown") {
            return Some(self.session.title_markdown(self.selected_key()?));
        }
        if (id, name) == ("style.named.save", "name") {
            return self.session.named_style_of(self.selected_key()?);
        }
        if id == "topic.widthRange" {
            let range = mm_layout::numbers::width_range(&self.selected_topic()?.extra);
            let side = if name == "min" { range.0 } else { range.1 };
            return side.map(|v| v.to_string());
        }
        if matches!(id, "rel.endTexts" | "rel.note") {
            let rels = self.session.doc().sheets().get(self.sheet)?;
            let rels = rels.extra.get("relationships")?.as_array()?;
            let picked = self.relationships.first()?;
            let rel = rels.iter().find(|r| r["id"] == picked.as_str())?;
            if id == "rel.note" {
                return mm_layout::rel_note(rel).map(str::to_owned);
            }
            let [start, end] = mm_layout::end_texts(rel);
            return Some(if name == "startText" { start } else { end }.to_string());
        }
        let own = mm_layout::numbers::own(&self.selected_topic()?.extra);
        match (id, name) {
            ("numbers.set", "cost") => own.cost,
            ("numbers.set", "hours") => own.hours,
            _ => None,
        }
        .map(|n| n.to_string())
    }

    fn open_form(&mut self, id: &'static str, params: &'static [ParamSpec], fixed: Args) {
        let title = self
            .menus()
            .iter()
            .flat_map(|m| m.entries())
            .find(|e| e.action.command() == Some(id))
            .map(|e| e.label.trim_end_matches('…').to_string())
            .unwrap_or_else(|| commands::find(id).map_or(id, |c| c.title).to_string());
        let fields = params
            .iter()
            .filter(|p| !fixed.contains_key(p.name))
            .filter(|p| !matches!(p.name, "sheet" | "overwrite"))
            // 窗口里只做文字水印。
            .filter(|p| id != "tools.dataMasking" || p.name == "words")
            .filter(|p| id != "map.watermark" || !matches!(p.name, "src" | "forNew"))
            .map(|spec| {
                let text = choices(id, spec.name)
                    .and_then(|items| {
                        let saved = if export_field(id) == Some(spec.name) {
                            self.session
                                .preference_value("exportChoices")
                                .and_then(|v| v.get(id))
                                .and_then(Value::as_str)
                        } else {
                            None
                        };
                        items
                            .iter()
                            .find(|(v, _)| Some(*v) == saved)
                            .or_else(|| items.first().filter(|_| spec.required))
                    })
                    .map(|(v, _)| (*v).to_string())
                    .or_else(|| self.known_number(id, spec.name))
                    .unwrap_or_default();
                Field {
                    spec,
                    text,
                    on: spec.name == "enabled",
                    touched: spec.name == "enabled",
                }
            })
            .collect();
        let art = matches!(id, "insert.sticker" | "insert.illustration").then(ArtPicker::default);
        let dynamic = self.dynamic_choices(id);
        self.form = Some(Form {
            id,
            title,
            fixed,
            fields,
            error: None,
            art,
            dynamic,
        });
    }

    /// 执行命令并做界面上的收尾（选中新对象、切画布、提示结果）。成功返回 `true`。
    pub(crate) fn execute(&mut self, id: &'static str, args: Args) -> bool {
        let path = args
            .get("path")
            .or_else(|| args.get("directory"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(result) = self.run(id, Value::Object(args)) else {
            return false;
        };
        let warning = result.get("warning").and_then(Value::as_str);
        if let Some(warning) = warning {
            self.status = Some(warning.to_string());
        }
        if shows_result(id) {
            self.show_result(id, &result);
        }
        match id {
            "file.newFromTemplate" | "file.newFromLibrary" if warning.is_none() => {
                self.document_replaced();
            }
            "zone.fromSelection" | "zone.create" | "zone.duplicate" => {
                if let Some(zone) = result
                    .get("zone")
                    .or_else(|| result.get("id"))
                    .and_then(Value::as_str)
                {
                    self.zone_selected = Some(zone.to_string());
                }
            }
            "topic.addSummary" => self.edit_new(&result),
            "rel.add" => {
                if let Some(rel) = result.get("id").and_then(Value::as_str) {
                    self.select_one(None);
                    self.relationships = vec![rel.to_string()];
                }
                self.status = Some(tr("已添加联系").into());
            }
            "tools.mergeFiles" => {
                self.status = Some(tr("已合并，内容在新的画布里").into());
            }
            "export.embedCode" => {
                let code = result.get("text").and_then(Value::as_str);
                self.copy_text = code.map(str::to_owned);
                self.status = Some(tr("嵌入代码已复制，贴进网页的源代码里就行").into());
            }
            "export.copyAsImage" => self.copy_result_image(&result),
            "doc.preview" => {
                // 预览返回裸 base64，补上前缀后与「拷贝为图片」走同一条路。
                let url = result
                    .get("data")
                    .and_then(Value::as_str)
                    .map(|data| format!("data:image/png;base64,{data}"));
                self.copy_result_image(&json!({ "dataUrl": url }));
            }
            _ if id.starts_with("import.") => {
                if let Some(index) = result.get("sheetIndex").and_then(Value::as_u64) {
                    self.switch_sheet(index as usize);
                }
                let topics = result.get("topics").and_then(Value::as_u64).unwrap_or(0);
                self.status = Some(message("已导入 {topics} 个主题", &[&topics]));
            }
            _ if id.starts_with("export.") => {
                if let Some(path) = path {
                    self.status = Some(message("已导出到 {path}", &[&path]));
                } else if self.status.is_none() {
                    self.status = Some(tr("导出设置已更新").into());
                }
            }
            _ => {}
        }
        true
    }

    /// 拷贝为图片：命令给出 PNG 数据，交给窗口写进系统剪贴板（跨平台）。
    fn copy_result_image(&mut self, result: &Value) {
        match data_url_image(result) {
            Some(image) => {
                self.copy_image = Some(image);
                self.status = Some(tr("已拷贝为图片").into());
            }
            None => self.status = Some(tr("没有得到可拷贝的 PNG 图片").into()),
        }
    }

    /// 用户点了第二个主题：建立联系。
    pub(crate) fn finish_link(&mut self, target: Option<String>) {
        let Some(from) = self.link_from.take() else {
            return;
        };
        match target {
            Some(to) if to != from => {
                let mut args = Args::new();
                args.insert("topic".into(), json!([from, to]));
                self.execute("rel.add", args);
            }
            _ => self.status = Some(tr("已取消添加联系").into()),
        }
    }

    pub(crate) fn cancel_link(&mut self) -> bool {
        if self.link_from.take().is_some() {
            self.status = Some(tr("已取消添加联系").into());
            true
        } else {
            false
        }
    }

    /// 表单里贴纸、插画的搜索：调用同一条插入命令的「:search」查询，不改文档。
    fn search_art(&mut self) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let id = form.id;
        let Some(art) = form.art.as_mut() else {
            return;
        };
        if art.searched.as_deref() == Some(art.query.as_str()) {
            return;
        }
        art.searched = Some(art.query.clone());
        let query = art.query.trim().to_string();
        let param = if id == "insert.sticker" {
            "sticker"
        } else {
            "illustration"
        };
        let topic = form.fixed.get("topic").cloned().unwrap_or(Value::Null);
        let mut args = Args::new();
        args.insert("topic".into(), topic);
        args.insert(param.into(), json!(format!(":search {query}")));
        let hits = match self.session.run(id, &args) {
            Ok(result) => result
                .get("matches")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|m| {
                            let asset = m.get("id")?.as_str()?.to_string();
                            let name = m
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(&asset)
                                .to_string();
                            Some((asset, name))
                        })
                        .take(80)
                        .collect()
                })
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        if let Some(art) = self.form.as_mut().and_then(|f| f.art.as_mut()) {
            art.hits = hits;
        }
    }

    /// 表单提交：缺文件时先选文件，再执行。失败时原因留在表单上。
    fn submit_form(&mut self) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let mut args = form.fixed.clone();
        for field in &form.fields {
            let name = field.spec.name;
            let text = field.text.trim();
            // 任务日期按「年-月-日」填、时长按天填，提交前再换算（convert_task_fields）。
            let kind = match (form.id, name) {
                ("task.dates", "start" | "due") => ParamKind::Text,
                ("task.dates" | "task.duration", "duration") => ParamKind::Number,
                _ => field.spec.kind,
            };
            let value = match kind {
                ParamKind::Bool => {
                    if !field.touched && !field.spec.required {
                        continue;
                    }
                    json!(field.on)
                }
                _ if matches!(
                    (form.id, name),
                    ("topic.details" | "rel.note", "text") | ("topic.markdown", "markdown")
                ) =>
                {
                    json!(field.text)
                }
                _ if text.is_empty() => continue,
                ParamKind::Number => match text.parse::<f64>() {
                    Ok(n) => json!(n),
                    Err(_) => {
                        form.error = Some(message("「{}」要填数字", &[&field_name(field.spec)]));
                        self.form = Some(form);
                        return;
                    }
                },
                ParamKind::Index => match text.parse::<u64>() {
                    Ok(n) => json!(n),
                    Err(_) => {
                        form.error =
                            Some(message("「{}」要填非负整数", &[&field_name(field.spec)]));
                        self.form = Some(form);
                        return;
                    }
                },
                ParamKind::Json => match serde_json::from_str::<Value>(text) {
                    Ok(v) => v,
                    Err(e) => {
                        form.error = Some(message(
                            "「{}」不是合法的 JSON：{e}",
                            &[&field_name(field.spec), &e],
                        ));
                        self.form = Some(form);
                        return;
                    }
                },
                _ => json!(text),
            };
            args.insert(name.into(), value);
        }
        // 必填的文件还没选：按命令弹出对应的系统对话框。
        let path_param = form
            .fields
            .iter()
            .find(|f| matches!(f.spec.kind, ParamKind::Path) && f.spec.required)
            .map(|f| f.spec.name);
        if let Some(param) = path_param
            && !args.contains_key(param)
        {
            let chosen: Option<PathBuf> = if folder_param(form.id) == Some(param) {
                self.dialogs.pick_folder()
            } else if let Some((name, ext)) = save_target(form.id, form.value("format")) {
                self.dialogs.save(&name, &ext)
            } else if let Some((kind, extensions)) = open_filter(form.id) {
                self.dialogs.open_file(kind, extensions)
            } else {
                None
            };
            match chosen {
                Some(path) => {
                    args.insert(param.into(), json!(path.display().to_string()));
                }
                None => {
                    self.form = Some(form);
                    return;
                }
            }
        }
        if let Some(missing) = form
            .fields
            .iter()
            .find(|f| f.spec.required && !args.contains_key(f.spec.name))
        {
            form.error = Some(message("请填写「{}」", &[&field_name(missing.spec)]));
            self.form = Some(form);
            return;
        }
        let id = form.id;
        if let Err(message) = convert_task_fields(id, &mut args) {
            form.error = Some(message);
            self.form = Some(form);
            return;
        }
        let done = if matches!(id, "file.newFromTemplate" | "file.newFromLibrary") {
            let param = if id == "file.newFromTemplate" {
                "template"
            } else {
                "item"
            };
            let value = args
                .get(param)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            self.new_from(id, &value)
        } else {
            self.execute(id, args)
        };
        if !done {
            form.error = self.status.clone();
            self.form = Some(form);
        } else if let Some(name) = export_field(id)
            && let Some(choice) = form.value(name)
            && let Err(error) = self.session.run(
                "pref.exportChoices",
                &Args::from_iter([
                    ("command".into(), json!(id)),
                    ("choice".into(), json!(choice)),
                ]),
            )
        {
            self.status = Some(message("文件已导出，但没能记住导出选项：{e}", &[&error]));
        }
    }

    /// 从模板或图库新建。当前文档有内容（改过或已存过盘）时开新标签页，不覆盖它（与原版一致）。
    pub(crate) fn new_from(&mut self, id: &'static str, value: &str) -> bool {
        if (self.session.is_dirty() || self.session.path().is_some())
            && self.run("file.newTab", json!({})).is_none()
        {
            return false;
        }
        let param = if id == "file.newFromTemplate" {
            "template"
        } else {
            "item"
        };
        let mut args = Args::new();
        args.insert(param.into(), json!(value));
        args.insert("discardChanges".into(), json!(true));
        let done = self.execute(id, args);
        if done {
            self.center_root = false;
            self.view.fit_requested = true;
            self.show_home = false;
        }
        done
    }

    /// 把查询结果展开成一行一行的文字，显示在「结果」窗口。
    pub(crate) fn show_result(&mut self, id: &str, result: &Value) {
        let title = self
            .menus()
            .iter()
            .flat_map(|m| m.entries())
            .find(|e| e.action.command() == Some(id))
            .map(|e| e.label.trim_end_matches('…').to_string())
            .unwrap_or_else(|| commands::find(id).map_or(id, |c| c.title).to_string());
        self.result_view = Some((title, flatten(result)));
    }

    /// 「结果」窗口。
    pub(crate) fn result_window(&mut self, ctx: &egui::Context) {
        let Some((title, lines)) = &self.result_view else {
            return;
        };
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let mut open = true;
        let mut close = false;
        egui::Window::new(message("结果：{title}", &[&title]))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 96.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        if lines.is_empty() {
                            ui.label(egui::RichText::new(tr("没有内容")).color(t.tertiary));
                        }
                        for (depth, line) in lines {
                            ui.horizontal(|ui| {
                                ui.add_space(*depth as f32 * theme::GRID * 2.0);
                                ui.label(line);
                            });
                        }
                    });
                ui.add_space(theme::GRID);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(tr("关闭结果")).min_size(egui::vec2(72.0, 24.0)))
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        if !open || close {
            self.result_view = None;
        }
    }

    /// 选项要从文档或引擎里取的参数：（参数名，（值，显示名）列表）。
    fn dynamic_choices(&mut self, id: &str) -> Vec<(&'static str, Vec<(String, String)>)> {
        let mut listed = |command: &str, key: &str| -> Vec<(String, String)> {
            self.session
                .run(command, &Args::new())
                .ok()
                .and_then(|v| v.get(key).cloned())
                .and_then(|v| v.as_array().cloned())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            let id = item.get("id")?.as_str()?.to_string();
                            let title = item.get("title").or_else(|| item.get("name"));
                            let title = title.and_then(Value::as_str).unwrap_or(&id);
                            let category = item.get("category").and_then(Value::as_str);
                            let shown = match category {
                                Some(c) => format!("{title}（{c}）"),
                                None => title.to_string(),
                            };
                            Some((id, shown))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut out = Vec::new();
        match id {
            "file.newFromTemplate" => out.push(("template", listed("home.templates", "templates"))),
            "file.newFromLibrary" => out.push(("item", listed("home.library", "items"))),
            "style.named.apply" | "style.named.forNew" | "style.named.delete" => {
                out.push(("name", listed("style.named.list", "styles")))
            }
            "theme.customList" => out.push(("applyId", listed("theme.customList", "themes"))),
            "theme.colorTheme" | "theme.favoriteColor" => {
                let mut items: Vec<(String, String)> = mm_session::commands::PALETTES
                    .iter()
                    .map(|p| (p.id.to_string(), p.name.to_string()))
                    .collect();
                if let Some(custom) = self
                    .session
                    .preference_value("customColorThemes")
                    .and_then(Value::as_array)
                {
                    for item in custom {
                        if let Some(id) = item.get("id").and_then(Value::as_str) {
                            let name = item.get("name").and_then(Value::as_str).unwrap_or(id);
                            items.push((id.to_string(), name.to_string()));
                        }
                    }
                }
                out.push(("id", items));
            }
            "boundary.editTitle" => {
                let items = self
                    .selected_topic()
                    .and_then(|t| t.extra.get("boundaries"))
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .enumerate()
                            .filter_map(|(i, b)| {
                                let id = b.get("id")?.as_str()?.to_string();
                                let title = b
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .map_or_else(|| message("外框 {}", &[&(i + 1)]), String::from);
                                Some((id, title))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(("boundary", items));
            }
            "marker.removeFromAll" => {
                let doc = self.session.doc();
                let mut used: Vec<(String, String)> = Vec::new();
                if let Some(page) = doc.sheets().get(self.sheet) {
                    for key in doc.walk(page.root) {
                        let markers = doc
                            .topic(key)
                            .and_then(|t| t.extra.get("markers"))
                            .and_then(Value::as_array);
                        for m in markers.into_iter().flatten() {
                            if let Some(id) = m.get("markerId").and_then(Value::as_str)
                                && !used.iter().any(|(u, _)| u == id)
                            {
                                used.push((id.to_string(), id.to_string()));
                            }
                        }
                    }
                }
                out.push(("marker", used));
            }
            _ => {}
        }
        out
    }

    /// 命令表单窗口。
    pub(crate) fn command_form(&mut self, ctx: &egui::Context) {
        if self.form.is_none() {
            return;
        }
        self.search_art();
        let topics: Vec<(String, String)> = self
            .session
            .doc()
            .sheets()
            .get(self.sheet)
            .map(|page| {
                let doc = self.session.doc();
                doc.walk(page.root)
                    .filter_map(|k| doc.topic(k))
                    .map(|t| (t.id.clone(), t.title_str().to_string()))
                    .take(500)
                    .collect()
            })
            .unwrap_or_default();
        let zones: Vec<(String, String)> =
            crate::relzone_canvas::sheet_zones(self.session.doc(), self.sheet)
                .into_iter()
                .map(|z| {
                    let title = z.title.clone().unwrap_or_else(|| z.id.clone());
                    (z.id, title)
                })
                .collect();
        let labels: Vec<String> = self
            .selected_topic()
            .and_then(|t| t.extra.get("labels"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let topic_markers: Vec<String> = self
            .selected_topic()
            .and_then(|t| t.extra.get("markers"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|m| m.get("markerId")?.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let dynamic = std::mem::take(&mut form.dynamic);
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let mut submit = false;
        let mut cancel = false;
        // 由系统对话框选的文件不在表单里填；有固定选项的参数总是直接显示，
        // 其余可选参数收进「更多选项」（没有必填项时全部直接显示）。
        let id = form.id;
        let by_dialog = |f: &Field| {
            matches!(f.spec.kind, ParamKind::Path)
                && (folder_param(id) == Some(f.spec.name)
                    || save_target(id, None).is_some()
                    || open_filter(id).is_some())
        };
        let primary = |f: &Field| f.spec.required || choices(id, f.spec.name).is_some();
        let has_required = form.fields.iter().any(|f| f.spec.required);
        let shown_first = |f: &Field| !by_dialog(f) && (primary(f) || !has_required);
        let shown_later = |f: &Field| !by_dialog(f) && has_required && !primary(f);
        egui::Window::new(form.title.as_str())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 96.0))
            .default_width(360.0)
            .show(ctx, |ui| {
                if let Some(spec) = commands::find(form.id)
                    && crate::i18n::source_language()
                {
                    ui.label(
                        egui::RichText::new(tr(spec.title))
                            .size(theme::size::CAPTION)
                            .color(t.secondary),
                    );
                    ui.add_space(theme::GRID);
                }
                let id = form.id;
                let chosen_from = form.value("from").map(str::to_string);
                let draw = |ui: &mut egui::Ui, field: &mut Field| {
                    let name = field_name(field.spec);
                    ui.horizontal(|ui| {
                        let label = ui.add_sized(
                            egui::vec2(88.0, 20.0),
                            egui::Label::new(egui::RichText::new(name).color(t.secondary)),
                        );
                        if let Some(options) = choices(id, field.spec.name) {
                            let current = options
                                .iter()
                                .find(|(v, _)| *v == field.text)
                                .map(|(v, _)| *v);
                            if let Some(v) = theme::segmented(
                                ui,
                                current,
                                &options
                                    .iter()
                                    .map(|&(key, label)| (key, tr(label)))
                                    .collect::<Vec<_>>(),
                            ) {
                                field.text = v.to_string();
                            }
                        } else if let Some((_, items)) =
                            dynamic.iter().find(|(name, _)| *name == field.spec.name)
                        {
                            combo(ui, label.id, &mut field.text, items, tr("没有可选的项"));
                        } else if id == "marker.change" && field.spec.name == "to" {
                            // 只能换成同组的其他标记。
                            let group = chosen_from.as_deref().and_then(|from| {
                                mm_session::commands::marker_groups()
                                    .iter()
                                    .find(|(_, ids)| ids.iter().any(|m| m == from))
                            });
                            let items: Vec<(String, String)> = group
                                .map(|(_, ids)| {
                                    ids.iter()
                                        .filter(|m| Some(m.as_str()) != chosen_from.as_deref())
                                        .map(|m| (m.clone(), m.clone()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            combo(ui, label.id, &mut field.text, &items, tr("先选现有标记"));
                        } else if id == "marker.change" && field.spec.name == "from" {
                            let items: Vec<(String, String)> = topic_markers
                                .iter()
                                .map(|m| (m.clone(), m.clone()))
                                .collect();
                            combo(
                                ui,
                                label.id,
                                &mut field.text,
                                &items,
                                tr("这个主题没有标记"),
                            );
                        } else if field.spec.name == "zone" {
                            combo(ui, label.id, &mut field.text, &zones, tr("没有专区"));
                        } else if field.spec.name == "label" && id == "label.delete" {
                            let items: Vec<(String, String)> =
                                labels.iter().map(|l| (l.clone(), l.clone())).collect();
                            combo(
                                ui,
                                label.id,
                                &mut field.text,
                                &items,
                                tr("这个主题没有标签"),
                            );
                        } else if matches!(field.spec.kind, ParamKind::Topic) {
                            combo(ui, label.id, &mut field.text, &topics, tr("没有主题"));
                        } else if matches!(field.spec.kind, ParamKind::Bool) {
                            if ui
                                .checkbox(&mut field.on, "")
                                .labelled_by(label.id)
                                .changed()
                            {
                                field.touched = true;
                            }
                        } else {
                            let multiline = matches!(
                                field.spec.name,
                                "text" | "latex" | "content" | "markdown"
                            ) || matches!(field.spec.kind, ParamKind::Json);
                            let edit = if multiline {
                                egui::TextEdit::multiline(&mut field.text).desired_rows(3)
                            } else {
                                egui::TextEdit::singleline(&mut field.text)
                                    .password(field.spec.name == "password")
                            };
                            ui.add(
                                edit.hint_text(if crate::i18n::source_language() {
                                    field.spec.doc
                                } else {
                                    name
                                })
                                .desired_width(220.0),
                            )
                            .labelled_by(label.id);
                        }
                    })
                    .response
                    .on_hover_text(if crate::i18n::source_language() {
                        field.spec.doc
                    } else {
                        name
                    });
                };
                for field in form.fields.iter_mut().filter(|f| shown_first(f)) {
                    if !(form.art.is_some()
                        && matches!(field.spec.name, "sticker" | "illustration"))
                    {
                        draw(ui, field);
                    }
                }
                if let Some(art) = form.art.as_mut() {
                    ui.horizontal(|ui| {
                        let label = ui.add_sized(
                            egui::vec2(88.0, 20.0),
                            egui::Label::new(egui::RichText::new(tr("搜索")).color(t.secondary)),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut art.query)
                                .hint_text(tr("名称或分类，例如：动物"))
                                .desired_width(220.0),
                        )
                        .labelled_by(label.id);
                    });
                    let chosen = form
                        .fields
                        .iter()
                        .find(|f| matches!(f.spec.name, "sticker" | "illustration"))
                        .map(|f| f.text.clone())
                        .unwrap_or_default();
                    let mut pick = None;
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if art.hits.is_empty() {
                                    ui.label(egui::RichText::new(tr("没有找到")).color(t.tertiary));
                                }
                                for (asset, name) in &art.hits {
                                    if ui
                                        .selectable_label(chosen == *asset, name)
                                        .on_hover_text(asset)
                                        .clicked()
                                    {
                                        pick = Some(asset.clone());
                                    }
                                }
                            });
                        });
                    if let Some(asset) = pick
                        && let Some(field) = form
                            .fields
                            .iter_mut()
                            .find(|f| matches!(f.spec.name, "sticker" | "illustration"))
                    {
                        field.text = asset;
                    }
                }
                if form.fields.iter().any(shown_later) {
                    egui::CollapsingHeader::new(tr("更多选项"))
                        .default_open(false)
                        .show(ui, |ui| {
                            for field in form.fields.iter_mut().filter(|f| shown_later(f)) {
                                draw(ui, field);
                            }
                        });
                }
                if let Some(error) = &form.error {
                    ui.add_space(theme::GRID / 2.0);
                    ui.colored_label(t.danger, error);
                }
                ui.add_space(theme::GRID);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let primary =
                        if form.id.starts_with("export.") && save_target(form.id, None).is_some() {
                            tr("导出…")
                        } else {
                            tr("确定")
                        };
                    let button = egui::Button::new(egui::RichText::new(primary).color(t.on_accent))
                        .fill(t.accent)
                        .min_size(egui::vec2(72.0, 24.0));
                    if ui.add(button).clicked() {
                        submit = true;
                    }
                    if ui
                        .add(egui::Button::new(tr("取消")).min_size(egui::vec2(72.0, 24.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        if let Some(form) = self.form.as_mut() {
            form.dynamic = dynamic;
        }
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.form = None;
        } else if submit {
            self.submit_form();
        }
    }
}

/// 结果里常见字段的中文名。没列出的照原样显示。
fn key_name(key: &str) -> &str {
    match key {
        "path" => tr("路径"),
        "sizeBytes" => tr("大小（字节）"),
        "created" => tr("创建时间"),
        "modified" => tr("修改时间"),
        "author" => tr("作者"),
        "creator" => tr("创建程序"),
        "sheets" => tr("画布数"),
        "topics" => tr("主题数"),
        "words" => tr("词数"),
        "characters" => tr("字数"),
        "versionCount" => tr("版本数"),
        "resourceCount" => tr("资源数"),
        "encrypted" => tr("已加密"),
        "dirty" => tr("有未保存的修改"),
        "access" => tr("访问"),
        "title" => tr("标题"),
        "depth" => tr("层级"),
        "children" => tr("子主题数"),
        "count" => tr("数量"),
        "slides" => tr("幻灯片"),
        "note" => tr("备注"),
        "items" => tr("条目"),
        "command" => tr("命令"),
        "shortcut" => tr("快捷键"),
        "customized" => tr("已自定义"),
        "calendars" => tr("日历"),
        "name" => tr("名称"),
        "workingDays" => tr("工作日"),
        "exceptions" => tr("例外"),
        "issues" => tr("问题"),
        "issueCount" => tr("问题数"),
        "themes" => tr("风格"),
        "warning" => tr("提示"),
        "id" => tr("编号"),
        _ => key,
    }
}

/// 把 JSON 结果展开成（缩进层级，文字）的列表。用显式栈，最多 2000 行。
fn flatten(value: &Value) -> Vec<(usize, String)> {
    const LIMIT: usize = 2000;
    let mut out = Vec::new();
    let mut stack: Vec<(usize, Option<String>, &Value)> = vec![(0, None, value)];
    while let Some((depth, label, value)) = stack.pop() {
        if out.len() >= LIMIT {
            out.push((0, message("……只显示前 {LIMIT} 行", &[&LIMIT])));
            break;
        }
        let prefix = label
            .as_deref()
            .map(|l| format!("{l}："))
            .unwrap_or_default();
        let inner = if label.is_some() { depth + 1 } else { depth };
        match value {
            Value::Object(map) => {
                if label.is_some() {
                    out.push((depth, label.unwrap_or_default()));
                }
                for (key, child) in map.iter().rev() {
                    stack.push((inner, Some(key_name(key).to_string()), child));
                }
            }
            Value::Array(items) => {
                if items.is_empty() {
                    out.push((depth, message("{prefix}（空）", &[&prefix])));
                    continue;
                }
                if label.is_some() {
                    out.push((depth, label.unwrap_or_default()));
                }
                for (i, child) in items.iter().enumerate().rev() {
                    stack.push((inner, Some(format!("{}", i + 1)), child));
                }
            }
            Value::Null => out.push((depth, format!("{prefix}—"))),
            Value::Bool(b) => out.push((
                depth,
                format!("{prefix}{}", if *b { tr("是") } else { tr("否") }),
            )),
            Value::Number(n) => out.push((depth, format!("{prefix}{n}"))),
            Value::String(text) => out.push((depth, format!("{prefix}{text}"))),
        }
    }
    out
}

/// 公历日期到 1970-01-01 起的天数（Howard Hinnant 的 days_from_civil）。
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 「2027-03-01」这样的日期换成当天 0 点（UTC）的毫秒时间戳。
fn date_millis(text: &str) -> Option<i64> {
    let mut parts = text.trim().split(['-', '/', '.']);
    let year: i64 = parts.next()?.trim().parse().ok()?;
    let month: i64 = parts.next()?.trim().parse().ok()?;
    let day: i64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    // 2 月 30 日这样的日子会算到下个月去；次月 1 日减去本月 1 日才是本月天数。
    let next = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    if !(1970..=9999).contains(&year) || days >= days_from_civil(next.0, next.1, 1) {
        return None;
    }
    Some(days * 86_400_000)
}

/// 任务表单里的日期按「年-月-日」填、时长按天填，提交前换成命令要的毫秒数。
fn convert_task_fields(id: &str, args: &mut Args) -> Result<(), String> {
    if !matches!(id, "task.dates" | "task.duration") {
        return Ok(());
    }
    for name in ["start", "due"] {
        if let Some(value) = args.get(name).cloned() {
            let text = match &value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            let millis = date_millis(&text)
                .ok_or_else(|| message("「{}」请按 2027-03-01 这样的格式填写", &[&text.trim()]))?;
            args.insert(name.into(), json!(millis));
        }
    }
    if let Some(days) = args.get("duration").and_then(Value::as_f64) {
        if days < 0.0 {
            return Err(tr("时长不能是负数").into());
        }
        args.insert(
            "duration".into(),
            json!((days * 86_400_000.0).round() as u64),
        );
    }
    Ok(())
}

/// 从一组（值，显示名）里选一个的下拉框。
fn combo(
    ui: &mut egui::Ui,
    label: egui::Id,
    value: &mut String,
    items: &[(String, String)],
    empty: &str,
) {
    if items.is_empty() {
        ui.label(egui::RichText::new(empty).weak());
        return;
    }
    let shown = items
        .iter()
        .find(|(v, _)| v == value)
        .map_or(tr("请选择"), |(_, name)| name.as_str())
        .to_string();
    egui::ComboBox::from_id_salt(label)
        .selected_text(shown)
        .width(220.0)
        .height(300.0)
        .show_ui(ui, |ui| {
            for (v, name) in items {
                if ui.selectable_label(value == v, name).clicked() {
                    *value = v.clone();
                }
            }
        })
        .response
        .labelled_by(label);
}

/// 链接执行的功能在界面上叫什么。
pub(crate) fn linked_name(id: &str) -> &str {
    let names = choices("insert.commandLink", "command").unwrap_or_default();
    let found = names.iter().find(|(command, _)| *command == id);
    found.map_or(id, |(_, name)| tr(name))
}

#[cfg(test)]
mod tests {
    use super::{base64_decode, date_millis, flatten};
    use serde_json::json;

    #[test]
    fn dates_become_utc_midnight_millis() {
        assert_eq!(date_millis("1970-01-01"), Some(0));
        assert_eq!(date_millis("2000-03-01"), Some(951_868_800_000));
        assert_eq!(date_millis("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(date_millis("2024-13-01"), None);
        assert_eq!(date_millis("明天"), None);
        // 没有这一天的不能悄悄算成下个月。
        assert_eq!(date_millis("2027-02-29"), None);
        assert_eq!(date_millis("2026-04-31"), None);
        assert!(date_millis("2026-12-31").is_some());
    }

    #[test]
    fn flatten_keeps_order_and_nesting() {
        let lines = flatten(&json!({"topics": 2, "slides": [{"title": "A"}], "path": null}));
        let text: Vec<String> = lines.iter().map(|(d, l)| format!("{d}{l}")).collect();
        assert_eq!(
            text,
            ["0主题数：2", "0幻灯片", "11", "2标题：A", "0路径：—"]
        );
    }

    #[test]
    fn base64_round_trips_padding_cases() {
        assert_eq!(base64_decode("TWFu").as_deref(), Some(&b"Man"[..]));
        assert_eq!(base64_decode("TWE=").as_deref(), Some(&b"Ma"[..]));
        assert_eq!(base64_decode("TQ==").as_deref(), Some(&b"M"[..]));
        assert_eq!(base64_decode("T@=="), None);
    }
}
