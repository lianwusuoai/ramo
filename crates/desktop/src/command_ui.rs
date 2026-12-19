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

use crate::{App, theme};
use eframe::egui;
use mm_session::commands::{self, Args, ParamKind, ParamSpec};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 打开文件时用的过滤：显示名和扩展名。空扩展名表示任意文件。
fn open_filter(id: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match id {
        "insert.localImage" => ("图片", &["png", "jpg", "jpeg", "svg", "gif", "webp"]),
        "insert.attachment" | "insert.fileLink" => ("任意文件", &[]),
        "import.markdown" => ("Markdown", &["md", "markdown", "txt"]),
        "import.opml" => ("OPML", &["opml", "xml"]),
        "import.freeMind" => ("FreeMind", &["mm"]),
        "import.textBundle" => ("TextBundle", &["textbundle", "textpack"]),
        _ => return None,
    })
}

/// 选文件夹的命令和参数名。
fn folder_param(id: &str) -> Option<&'static str> {
    match id {
        "insert.folderLink" => Some("path"),
        "export.image.splitByMainBranch" => Some("directory"),
        _ => None,
    }
}

/// 导出时建议的文件名和扩展名。`format` 是表单里选的格式（有的话）。
fn save_target(id: &str, format: Option<&str>) -> Option<(String, String)> {
    let ext = match id {
        "export.pdf" => "pdf".to_string(),
        "export.textBundle" => "textpack".to_string(),
        "export.branch" | "export.zone" => match format.unwrap_or("png") {
            "markdown" => "md".to_string(),
            other => other.to_string(),
        },
        _ => return None,
    };
    let stem = match id {
        "export.branch" => "分支",
        "export.zone" => "专区",
        _ => "导图",
    };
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
    )
}

/// 有固定选项的参数：（值，显示名）。
fn choices(id: &str, param: &str) -> Option<&'static [(&'static str, &'static str)]> {
    const IMAGE: &[(&str, &str)] = &[("png", "PNG"), ("jpeg", "JPEG"), ("svg", "SVG")];
    Some(match (id, param) {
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
        ("insert.equation", "size") => &[("small", "小"), ("medium", "中"), ("large", "大")],
        _ => return None,
    })
}

/// 参数在表单上的名字。没列出的用参数说明。
fn field_name(param: &ParamSpec) -> &'static str {
    match param.name {
        "url" => "网址",
        "label" => "标签",
        "path" => "文件",
        "directory" => "文件夹",
        "target" => "目标主题",
        "backlink" => "同时添加返回链接",
        "latex" => "LaTeX 公式",
        "size" => "大小",
        "sticker" => "贴纸",
        "illustration" => "插画",
        "width" => "宽度",
        "height" => "高度",
        "name" => "文件名",
        "content" => "内容",
        "format" => "格式",
        "zone" => "专区",
        "text" => "文本",
        "title" => "标题",
        "image" => "图片",
        "scope" => "范围",
        "scale" => "倍数",
        "enabled" => "启用",
        "position" => "位置",
        _ => param.doc,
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
fn base64_decode(text: &str) -> Option<Vec<u8>> {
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
            // 中心主题：概要覆盖它的全部子主题。
            return Some(json!({ "topic": first.id }));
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
        let Some(spec) = commands::find(id) else {
            self.status = Some(format!("没有这条命令：{id}"));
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
                        self.status = Some("请先选择一个主题".into());
                        return;
                    }
                }
            }
        }
        if id == "topic.addSummary" {
            match self.summary_args() {
                Some(Value::Object(map)) => args.extend(map),
                _ => {
                    self.status = Some("请选择同一父主题下的一个或几个主题".into());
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
                self.status = Some("点选要连接的另一个主题（Esc 取消）".into());
                return;
            } else {
                self.status = Some("请先选择联系的起点主题".into());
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
                ("topic", ParamKind::Topic) if param.required => {
                    if let Some(id) = self.selected_id() {
                        args.insert("topic".into(), json!(id));
                    }
                }
                ("parent", ParamKind::Topic) => {
                    if let Some(id) = self.selected_id().or_else(|| self.root_id()) {
                        args.insert("parent".into(), json!(id));
                    }
                }
                ("sheet", _) => {
                    args.insert("sheet".into(), json!(self.sheet));
                }
                ("overwrite", _) => {
                    args.insert("overwrite".into(), json!(true));
                }
                _ => {}
            }
        }
        let needs_topic = spec
            .params
            .iter()
            .any(|p| p.name == "topic" && p.required && !args.contains_key("topic"));
        if needs_topic {
            self.status = Some("请先选择一个主题".into());
            return;
        }
        if !form_first(id) {
            if let Some(param) = folder_param(id) {
                match self.dialogs.pick_folder() {
                    Some(path) => {
                        args.insert(param.into(), json!(path.display().to_string()));
                    }
                    None => return,
                }
            } else if let Some((kind, extensions)) = open_filter(id) {
                match self.dialogs.open_file(kind, extensions) {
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
        if missing || form_first(id) {
            self.open_form(id, spec.params, args);
        } else {
            self.execute(id, args);
        }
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
            .map(|spec| {
                let text = choices(id, spec.name)
                    .and_then(|c| c.first())
                    .filter(|_| spec.required)
                    .map(|(v, _)| (*v).to_string())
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
        self.form = Some(Form {
            id,
            title,
            fixed,
            fields,
            error: None,
            art,
        });
    }

    /// 执行命令并做界面上的收尾（选中新对象、切画布、提示结果）。成功返回 `true`。
    fn execute(&mut self, id: &'static str, args: Args) -> bool {
        let path = args
            .get("path")
            .or_else(|| args.get("directory"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(result) = self.run(id, Value::Object(args)) else {
            return false;
        };
        if let Some(warning) = result.get("warning").and_then(Value::as_str) {
            self.status = Some(warning.to_string());
        }
        match id {
            "topic.addSummary" => self.edit_new(&result),
            "rel.add" => {
                if let Some(rel) = result.get("id").and_then(Value::as_str) {
                    self.select_one(None);
                    self.relationships = vec![rel.to_string()];
                }
                self.status = Some("已添加联系".into());
            }
            "export.copyAsImage" => self.copy_result_image(&result),
            _ if id.starts_with("import.") => {
                if let Some(index) = result.get("sheetIndex").and_then(Value::as_u64) {
                    self.switch_sheet(index as usize);
                }
                let topics = result.get("topics").and_then(Value::as_u64).unwrap_or(0);
                self.status = Some(format!("已导入 {topics} 个主题"));
            }
            _ if id.starts_with("export.") => {
                if let Some(path) = path {
                    self.status = Some(format!("已导出到 {path}"));
                } else if self.status.is_none() {
                    self.status = Some("导出设置已更新".into());
                }
            }
            _ => {}
        }
        true
    }

    /// 拷贝为图片：命令给出 PNG 数据，交给窗口写进系统剪贴板（跨平台）。
    fn copy_result_image(&mut self, result: &Value) {
        let decoded = result
            .get("dataUrl")
            .and_then(Value::as_str)
            .and_then(|url| url.strip_prefix("data:image/png;base64,"))
            .and_then(base64_decode)
            .and_then(|bytes| image::load_from_memory(&bytes).ok());
        match decoded {
            Some(img) => {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                self.copy_image = Some(egui::ColorImage::from_rgba_unmultiplied(
                    size,
                    rgba.as_raw(),
                ));
                self.status = Some("已拷贝为图片".into());
            }
            None => self.status = Some("没有得到可拷贝的 PNG 图片".into()),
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
            _ => self.status = Some("已取消添加联系".into()),
        }
    }

    pub(crate) fn cancel_link(&mut self) -> bool {
        if self.link_from.take().is_some() {
            self.status = Some("已取消添加联系".into());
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
            let value = match field.spec.kind {
                ParamKind::Bool => {
                    if !field.touched && !field.spec.required {
                        continue;
                    }
                    json!(field.on)
                }
                _ if text.is_empty() => continue,
                ParamKind::Number => match text.parse::<f64>() {
                    Ok(n) => json!(n),
                    Err(_) => {
                        form.error = Some(format!("「{}」要填数字", field_name(field.spec)));
                        self.form = Some(form);
                        return;
                    }
                },
                ParamKind::Index => match text.parse::<u64>() {
                    Ok(n) => json!(n),
                    Err(_) => {
                        form.error = Some(format!("「{}」要填非负整数", field_name(field.spec)));
                        self.form = Some(form);
                        return;
                    }
                },
                ParamKind::Json => match serde_json::from_str::<Value>(text) {
                    Ok(v) => v,
                    Err(e) => {
                        form.error = Some(format!(
                            "「{}」不是合法的 JSON：{e}",
                            field_name(field.spec)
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
            form.error = Some(format!("请填写「{}」", field_name(missing.spec)));
            self.form = Some(form);
            return;
        }
        let id = form.id;
        if !self.execute(id, args) {
            form.error = self.status.clone();
            self.form = Some(form);
        }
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
        let Some(form) = self.form.as_mut() else {
            return;
        };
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
                if let Some(spec) = commands::find(form.id) {
                    ui.label(
                        egui::RichText::new(spec.title)
                            .size(theme::size::CAPTION)
                            .color(t.secondary),
                    );
                    ui.add_space(theme::GRID);
                }
                let id = form.id;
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
                            if let Some(v) = theme::segmented(ui, current, options) {
                                field.text = v.to_string();
                            }
                        } else if field.spec.name == "zone" {
                            combo(ui, label.id, &mut field.text, &zones, "没有专区");
                        } else if field.spec.name == "label" && id == "label.delete" {
                            let items: Vec<(String, String)> =
                                labels.iter().map(|l| (l.clone(), l.clone())).collect();
                            combo(ui, label.id, &mut field.text, &items, "这个主题没有标签");
                        } else if matches!(field.spec.kind, ParamKind::Topic) {
                            combo(ui, label.id, &mut field.text, &topics, "没有主题");
                        } else if matches!(field.spec.kind, ParamKind::Bool) {
                            if ui
                                .checkbox(&mut field.on, "")
                                .labelled_by(label.id)
                                .changed()
                            {
                                field.touched = true;
                            }
                        } else {
                            let multiline = matches!(field.spec.name, "text" | "latex" | "content");
                            let edit = if multiline {
                                egui::TextEdit::multiline(&mut field.text).desired_rows(3)
                            } else {
                                egui::TextEdit::singleline(&mut field.text)
                            };
                            ui.add(edit.hint_text(field.spec.doc).desired_width(220.0))
                                .labelled_by(label.id);
                        }
                    })
                    .response
                    .on_hover_text(field.spec.doc);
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
                            egui::Label::new(egui::RichText::new("搜索").color(t.secondary)),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut art.query)
                                .hint_text("名称或分类，例如：动物")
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
                                    ui.label(egui::RichText::new("没有找到").color(t.tertiary));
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
                    egui::CollapsingHeader::new("更多选项")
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
                            "导出…"
                        } else {
                            "确定"
                        };
                    let button = egui::Button::new(egui::RichText::new(primary).color(t.on_accent))
                        .fill(t.accent)
                        .min_size(egui::vec2(72.0, 24.0));
                    if ui.add(button).clicked() {
                        submit = true;
                    }
                    if ui
                        .add(egui::Button::new("取消").min_size(egui::vec2(72.0, 24.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.form = None;
        } else if submit {
            self.submit_form();
        }
    }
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
        .map_or("请选择", |(_, name)| name.as_str())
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
        });
}

#[cfg(test)]
mod tests {
    use super::base64_decode;

    #[test]
    fn base64_round_trips_padding_cases() {
        assert_eq!(base64_decode("TWFu").as_deref(), Some(&b"Man"[..]));
        assert_eq!(base64_decode("TWE=").as_deref(), Some(&b"Ma"[..]));
        assert_eq!(base64_decode("TQ==").as_deref(), Some(&b"M"[..]));
        assert_eq!(base64_decode("T@=="), None);
    }
}
