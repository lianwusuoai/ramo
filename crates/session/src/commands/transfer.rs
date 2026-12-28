//! 文本类格式的导入和导出：Markdown、OPML、FreeMind。
//!
//! - 导出只读文档，写到 `path`，不进撤销历史；
//! - 导入把文件建成当前文档末尾的一张新画布：主题先在文档外搭成树，再用一个
//!   [`Op::InsertSheet`] 接入，所以一次撤销就能整张拿掉。原版导入时是新开一个文件，
//!   本软件改成新画布，是为了让导入能撤销（本软件自定）。
//!
//! 各格式的具体写法和读法见 `mm-export`、`mm-import` 里对应模块的说明，都未经原版确认。

use super::{Args, flag, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::TextExport;
use mm_format_xmind::sheet_extra;
use mm_import::{ImportError, MAX_INPUT_BYTES, Outline};
use mm_model::{Document, Op, Sheet, Topic, TopicKey};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

// ---- 导出 ----

const MARKDOWN_EXPORT_NOTE: &str = "写法为本软件自定、未经原版确认：中心主题为一级标题，前 6 层用标题，更深的用列表；只导出普通子主题的标题和纯文本备注";
const OPML_EXPORT_NOTE: &str = "写法为本软件自定、未经原版确认：标题写在 text，纯文本备注写在 _note；只导出普通子主题，不写折叠状态";

pub(super) fn export_markdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(
        session,
        args,
        |doc, root, _| mm_export::markdown(doc, root),
        MARKDOWN_EXPORT_NOTE,
    )
}

pub(super) fn export_mermaid(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    export_with(
        s,
        a,
        mm_export::mermaid,
        "仅导出普通主题标题和层级，不包含备注、附件、样式和关系线。",
    )
}
pub(super) fn import_mermaid(s: &mut Session, a: &Args) -> Result<Value, CommandError> {
    import_with(
        s,
        a,
        mm_import::mermaid,
        "只导入 mindmap 缩进层级和标题，基本形状转换为普通主题。",
    )
}
pub(super) fn export_csv(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(
        session,
        args,
        mm_export::csv,
        "仅导出普通主题标题、层级和纯文本备注，以公式字符开头的内容前加单引号。",
    )
}
pub(super) fn export_org(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(
        session,
        args,
        mm_export::org,
        "仅导出普通主题标题、层级和纯文本备注。",
    )
}
pub(super) fn export_plain(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(
        session,
        args,
        mm_export::plain,
        "仅导出普通主题标题、层级和纯文本备注。",
    )
}
pub(super) fn export_opml(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_with(session, args, mm_export::opml, OPML_EXPORT_NOTE)
}

fn export_with(
    session: &mut Session,
    args: &Args,
    render: fn(&Document, TopicKey, &str) -> TextExport,
    note: &str,
) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let index = sheet(session, args)?;
    let doc = session.doc();
    let target = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let title = target.title.clone().unwrap_or_default();
    let result = render(doc, target.root, &title);
    write_export(path, result.text.as_bytes(), overwrite)?;
    Ok(json!({
        "path": path.display().to_string(),
        "topics": result.topics,
        // 以下两项不为零时，有内容没有导出。
        "skippedTopics": result.skipped_topics,
        "skippedRichNotes": result.skipped_rich_notes,
        "unconfirmed": note,
    }))
}

// ---- 导入 ----

const MARKDOWN_IMPORT_NOTE: &str = "读法为本软件自定、未经原版确认：标题和列表项成为主题，其他文字成为前一个主题的备注；标题里的粗体、斜体、删除线、高亮、行内代码成为富文本，链接成为主题链接，[ ] 和 [x] 成为待办";
const OPML_IMPORT_NOTE: &str =
    "读法为本软件自定、未经原版确认：outline 的 text 为标题，_note 为备注";
const FREEMIND_IMPORT_NOTE: &str = "读法为本软件自定、未经原版确认：只转换标题、纯文本备注、折叠和网页链接；样式、图标、连线等见 skipped";

pub(super) fn import_markdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::markdown, MARKDOWN_IMPORT_NOTE)
}

pub(super) fn import_opml(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::opml, OPML_IMPORT_NOTE)
}

pub(super) fn import_freemind(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    import_with(session, args, mm_import::freemind, FREEMIND_IMPORT_NOTE)
}

fn import_with(
    session: &mut Session,
    args: &Args,
    parse: fn(&[u8], &str) -> Result<Outline, ImportError>,
    note: &str,
) -> Result<Value, CommandError> {
    let (bytes, fallback) = match (text(args, "path"), text(args, "text")) {
        (Some(path), None) => {
            let path = Path::new(path);
            // 多读一个字节，超过上限时由解析器报错，不会把超大文件整个读进内存。
            let mut bytes = Vec::new();
            std::fs::File::open(path)?
                .take(MAX_INPUT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "导入".into());
            (bytes, stem)
        }
        (None, Some(content)) => (content.as_bytes().to_vec(), "导入".to_string()),
        _ => {
            return Err(CommandError::BadArgs(
                "path（文件）和 text（内容）必须给且只给一个".into(),
            ));
        }
    };
    let outline = parse(&bytes, &fallback)?;
    let sheet_title = text(args, "title")
        .map(str::to_string)
        .or_else(|| outline.title.clone())
        .unwrap_or(fallback);

    let has_children = super::outline_build::parents(&outline);
    let mut keys: Vec<TopicKey> = Vec::with_capacity(outline.nodes.len());
    for (i, node) in outline.nodes.iter().enumerate() {
        let above = has_children.get(i).copied().unwrap_or(false);
        let topic = super::outline_build::topic_of(node, i == 0, above);
        let key = session.new_detached(topic)?;
        if let Some(parent) = node.parent {
            let parent = keys
                .get(parent)
                .copied()
                .ok_or_else(|| CommandError::Internal("导入结果的父主题排在子主题之后".into()))?;
            session.link_detached(parent, key)?;
        }
        keys.push(key);
    }
    let root = keys
        .first()
        .copied()
        .ok_or_else(|| CommandError::Internal("导入结果为空".into()))?;
    let id = session.fresh_id();
    let index = session.doc().sheets().len();
    session.apply(Op::InsertSheet {
        index,
        sheet: Box::new(Sheet {
            id: id.clone(),
            title: Some(sheet_title),
            root,
            extra: sheet_extra(),
        }),
    })?;
    let root_id = session
        .doc()
        .topic(root)
        .map(|t| t.id.clone())
        .unwrap_or_default();

    // P1 #39：源文件里的跨主题引用（FreeMind arrowlink 等）建为真实关系线，
    // 端点 pin 住防止删除悬空；与 import_ext 的插入管线同一语义。
    let mut relationships_created = 0usize;
    let mut relationships_dropped = 0usize;
    if !outline.relationships.is_empty() {
        let mut entries: Vec<Value> = Vec::new();
        let mut pinned: Vec<TopicKey> = Vec::new();
        for (end1_idx, end2_idx) in &outline.relationships {
            let (Some(&k1), Some(&k2)) = (keys.get(*end1_idx), keys.get(*end2_idx)) else {
                relationships_dropped += 1;
                continue;
            };
            if k1 == k2 {
                relationships_dropped += 1;
                continue;
            }
            let ids_pair = match (session.doc().topic(k1), session.doc().topic(k2)) {
                (Some(t1), Some(t2)) => (t1.id.clone(), t2.id.clone()),
                _ => {
                    relationships_dropped += 1;
                    continue;
                }
            };
            let rel_id = session.fresh_id();
            entries.push(json!({
                "id": rel_id,
                "end1Id": ids_pair.0,
                "end2Id": ids_pair.1,
            }));
            pinned.push(k1);
            pinned.push(k2);
            relationships_created += 1;
        }
        if !entries.is_empty() {
            session.apply(Op::SetRelationshipList {
                sheet: index,
                value: Some(Value::Array(entries)),
            })?;
            for key in pinned {
                if !session.doc().topic(key).is_some_and(|t| t.pinned) {
                    session.apply(Op::SetPinned {
                        topic: key,
                        pinned: true,
                    })?;
                }
            }
        }
    }

    let options = &outline.options;
    if let Some(levels) = options.levels {
        for (node, key) in outline.nodes.iter().zip(&keys) {
            let parent = session
                .doc()
                .topic(*key)
                .is_some_and(|t| !t.children().is_empty());
            if parent && node.depth > 0 && node.depth + 1 >= levels {
                super::topic_edit::set_folded(session, *key, true)?;
            }
        }
    }
    if !options.colors.is_empty() {
        super::palette::line_colors(session, index, &options.colors.join(" "))?;
    }

    Ok(json!({
        "sheet": id,
        "sheetIndex": index,
        "rootTopic": root_id,
        "topics": keys.len(),
        "options": {"levels": options.levels, "colors": options.colors},
        "relationships": relationships_created,
        "relationshipsDropped": relationships_dropped,
        // 文件里没有转换的内容：元素名或 @属性名 → 出现次数。
        "skipped": outline.skipped,
        "unconfirmed": note,
    }))
}

// ---- TextBundle ----

const TEXTBUNDLE_NOTE: &str = "写法为本软件自定、未经原版确认：text.md 就是 Markdown 导出的文本，info.json 是 TextBundle 第 2 版的最小字段";

pub(super) fn export_textbundle(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let overwrite = flag(args, "overwrite") == Some(true);
    let index = sheet(session, args)?;
    let root = session
        .doc()
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?
        .root;
    write_textbundle(session, root, path, overwrite)
}

/// 把一个主题和它下面的内容写成 `.textbundle` 文件夹或 `.textpack` 包，整张画布和单个分支共用。
pub(super) fn write_textbundle(
    session: &Session,
    root: TopicKey,
    path: &Path,
    overwrite: bool,
) -> Result<Value, CommandError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext != "textbundle" && ext != "textpack" {
        return Err(CommandError::BadArgs(
            "TextBundle 导出路径要以 .textbundle 或 .textpack 结尾".into(),
        ));
    }
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    // 主题上的包内图片和附件放进 assets/，在主题自己下面写一行引用，导回来才知道是谁的。
    let assets: RefCell<BTreeMap<String, Vec<u8>>> = RefCell::default();
    let reference = |topic: &Topic, value: Option<&Value>| -> Option<String> {
        let entry = value?.as_str()?.strip_prefix("xap:")?;
        let bytes = session.package().entry_bytes(entry).ok()??;
        let name = Path::new(entry).file_name()?.to_str()?.to_owned();
        assets.borrow_mut().entry(name.clone()).or_insert(bytes);
        let label = topic.title_str().replace(['[', ']', '\r', '\n'], " ");
        Some(format!("[{}](assets/{name})", label.trim()))
    };
    let result = mm_export::markdown_with(session.doc(), root, |topic| {
        let image = topic.extra.get("image").and_then(|v| v.get("src"));
        let image = reference(topic, image).map(|r| format!("!{r}"));
        let file = reference(topic, topic.extra.get("href"));
        image.into_iter().chain(file).collect()
    });
    let assets: Vec<(String, Vec<u8>)> = assets.into_inner().into_iter().collect();

    if ext == "textpack" {
        let bytes = mm_export::textpack_with_assets(&result.text, &assets)
            .map_err(CommandError::BadArgs)?;
        write_export(path, &bytes, overwrite)?;
    } else {
        write_bundle_folder(path, &result.text, &assets)?;
    }
    Ok(json!({
        "path": path.display().to_string(),
        "topics": result.topics,
        "assetsCount": assets.len(),
        "skippedTopics": result.skipped_topics,
        "skippedRichNotes": result.skipped_rich_notes,
        "unconfirmed": TEXTBUNDLE_NOTE,
    }))
}

/// 先在旁边写好新文件夹再换上去，中途失败时原来的还在。
/// 要换掉的必须真是 TextBundle，免得路径给错时删掉用户的普通文件夹。
fn write_bundle_folder(
    path: &Path,
    markdown: &str,
    assets: &[(String, Vec<u8>)],
) -> Result<(), CommandError> {
    let exists = path.exists();
    if exists && !path.join("info.json").is_file() {
        return Err(CommandError::BadArgs(format!(
            "{} 不是 TextBundle，不会覆盖它",
            path.display()
        )));
    }
    let beside = |tag: &str| {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{tag}-{}", std::process::id()));
        path.with_file_name(name)
    };
    let (fresh, old) = (beside("new"), beside("old"));
    std::fs::create_dir(&fresh)?;
    let written = (|| {
        std::fs::write(fresh.join("info.json"), mm_export::TEXTBUNDLE_INFO)?;
        std::fs::write(fresh.join("text.md"), markdown)?;
        if !assets.is_empty() {
            std::fs::create_dir(fresh.join("assets"))?;
        }
        for (name, bytes) in assets {
            std::fs::write(fresh.join("assets").join(name), bytes)?;
        }
        if exists {
            std::fs::rename(path, &old)?;
        }
        std::fs::rename(&fresh, path).inspect_err(|_| {
            if exists {
                let _ = std::fs::rename(&old, path);
            }
        })
    })();
    if written.is_err() {
        let _ = std::fs::remove_dir_all(&fresh);
    } else if exists {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(written?)
}

/// 在一次性会话生成预览。原文档、选择、撤销历史及本地文件均不改动。
pub(super) fn preview_markdown(_: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path".into()))?;
    let source = Path::new(path);
    if !source.is_file()
        || !source
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
            })
    {
        return Err(CommandError::BadArgs(
            "请选择本地 .md 或 .markdown 文件".into(),
        ));
    }
    let mut temp = Session::blank();
    let mut input = Args::new();
    input.insert("path".into(), json!(path));
    let imported = temp.run("import.markdown", &input)?;
    let mut preview = Args::new();
    preview.insert("sheet".into(), imported["sheetIndex"].clone());
    let result = super::agent_ops::preview(&mut temp, &preview)?;
    let png = result["data"]
        .as_str()
        .ok_or_else(|| CommandError::Internal("无法生成预览".into()))?;
    let data_url = format!("data:image/png;base64,{png}");
    Ok(json!({
        "dataUrl":data_url, "width":result["width"], "height":result["height"],
        "topics":imported["topics"]
    }))
}
