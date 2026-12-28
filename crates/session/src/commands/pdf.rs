//! PDF 导出：把画布（或大纲、演说）排成 SVG 页，再写成矢量 PDF。
//!
//! 写法为本软件自定、未经原版确认。导图页和图片导出用同一份画面；
//! 大纲、演说内容排成文字页。选项来自 `ViewState::pdf`。

use super::*;
use mm_export::{
    DrawnSheet, PdfExtra, PdfFile, PdfPage, RasterOptions, linked_pages, pdf_with, text_page_svg,
};
use std::collections::HashSet;

const PDF_NOTE: &str =
    "写法为本软件自定、未经原版确认：页面大小等于画面尺寸；大纲和演说内容排成文字页，不做分页";

pub(super) fn export_pdf(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_pdf_with(session, args, || {})
}

pub(super) fn background(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = flag(args, "enabled")
        .ok_or_else(|| CommandError::BadArgs("缺少布尔参数 enabled".into()))?;
    session.view.pdf.background = enabled;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn scope(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let scope_arg = text(args, "scope");
    let scale_arg = index(args, "scale");
    if scope_arg.is_none() && scale_arg.is_none() {
        return Err(CommandError::BadArgs("scope 和 scale 至少提供一个".into()));
    }
    let next_scope = match scope_arg {
        None => session.view.pdf.scope,
        Some("current") => "current",
        Some("all") => "all",
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "scope 仅支持 current 或 all，收到 {other}"
            )));
        }
    };
    let next_scale = match scale_arg {
        None => session.view.pdf.scale,
        Some(1) => 1,
        Some(2) => 2,
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "scale 仅支持 1 或 2，收到 {other}"
            )));
        }
    };
    session.view.pdf.scope = next_scope;
    session.view.pdf.scale = next_scale;
    Ok(json!({
        "scope": next_scope,
        "scale": next_scale,
    }))
}

fn export_pdf_with(
    session: &mut Session,
    args: &Args,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    export_pages(session, args, false, before_write)
}

/// 大纲打印和大纲窗口用相同行序。普通 PDF 导出仍包含折叠的下级。
pub(super) fn print_outline(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export_pages(session, args, true, || {})
}

fn export_pages(
    session: &mut Session,
    args: &Args,
    visible_outline: bool,
    before_write: impl FnOnce(),
) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err(CommandError::BadArgs(
            "导出 PDF 的路径要以 .pdf 结尾".into(),
        ));
    }
    let content = text(args, "content").unwrap_or("map");
    if !matches!(content, "map" | "outline" | "pitch") {
        return Err(CommandError::BadArgs(format!(
            "content 仅支持 map、outline、pitch，收到 {content}"
        )));
    }
    let index = sheet(session, args)?;
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.exists() && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    let indices: Vec<usize> = if !visible_outline && session.view().pdf.scope == "all" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![index]
    };
    let scale = session.view().pdf.scale.clamp(1, 2);
    let background = session.view().pdf.background;
    let pages: Vec<PdfPage> = if content == "map" {
        map_pages(session, &indices, background)?
    } else {
        let mut texts: Vec<String> = Vec::new();
        for &i in &indices {
            match content {
                "outline" if visible_outline => {
                    let rows = session.outline_rows(i);
                    let mut entries = rows.into_iter().filter_map(|(key, depth)| {
                        let t = session.doc().topic(key)?;
                        Some((depth.min(24), t.title_str().replace(['\r', '\n'], " ")))
                    });
                    let (_, title) = entries
                        .next()
                        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
                    let lines: Vec<_> = entries
                        .map(|(depth, title)| (depth.saturating_sub(1), title))
                        .collect();
                    texts.push(text_page_svg(&title, &lines));
                }
                "outline" => texts.push(outline_page(session, i)?),
                _ => texts.extend(pitch_pages(session, i)?),
            }
        }
        texts.into_iter().map(PdfPage::from).collect()
    };
    let outline_text = match text(args, "fonts").unwrap_or("embed") {
        "embed" => false,
        "outline" => true,
        other => {
            return Err(CommandError::BadArgs(format!(
                "fonts 只能是 embed 或 outline，收到 {other}"
            )));
        }
    };
    let files = if flag(args, "attachments") == Some(true) {
        attached(session, &indices)?
    } else {
        Vec::new()
    };
    let extra = PdfExtra {
        files,
        outline_text,
    };
    let (bytes, raster_reason) = pdf_with(&pages, scale, &extra).map_err(CommandError::BadArgs)?;
    // 能点的网址和主题链接有几处。退回图片页时没有。
    let links: usize = match raster_reason {
        None => pages.iter().map(|page| page.links.len()).sum(),
        Some(_) => 0,
    };
    before_write();
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "path": path_str,
        "content": content,
        "pages": pages.len(),
        "links": links,
        "attachments": extra.files.len(),
        "bytes": bytes.len(),
        "vector": raster_reason.is_none(),
        // 整份退回图片页的原因，矢量时为 null。
        "rasterReason": raster_reason,
        "unconfirmed": PDF_NOTE,
    }))
}

/// 这几张画布里存进导图的附件。同一个文件只放一份，重名的加序号。
fn attached(session: &Session, indices: &[usize]) -> Result<Vec<PdfFile>, CommandError> {
    let doc = session.doc();
    let mut seen = HashSet::new();
    let mut names = HashSet::new();
    let mut files = Vec::new();
    let roots = indices.iter().filter_map(|&i| doc.sheets().get(i));
    for topic in roots
        .flat_map(|s| doc.walk(s.root))
        .filter_map(|k| doc.topic(k))
    {
        let Some(entry) = attachment_entry(topic) else {
            continue;
        };
        if !seen.insert(entry.to_owned()) {
            continue;
        }
        let bytes = session
            .package()
            .entry_bytes(entry)?
            .ok_or_else(|| CommandError::BadArgs(format!("包内缺少附件条目 {entry}")))?;
        let name = resources::attachment_name(entry, topic.title_str())
            .unwrap_or_else(|| "attachment".into());
        let (stem, ext) = match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
            _ => (name.as_str(), String::new()),
        };
        let mut unique = name.clone();
        let mut n = 2;
        while !names.insert(unique.clone()) {
            unique = format!("{stem} {n}{ext}");
            n += 1;
        }
        files.push(PdfFile {
            name: unique,
            bytes,
        });
    }
    Ok(files)
}

/// 每张画布一页。先全部排好，主题链接才能跳到别的页。
fn map_pages(
    session: &Session,
    indices: &[usize],
    background: bool,
) -> Result<Vec<PdfPage>, CommandError> {
    let scenes = indices
        .iter()
        .map(|&i| super::export_helpers::layout_with_adornments(session, i))
        .collect::<Result<Vec<_>, _>>()?;
    let drawn = indices
        .iter()
        .zip(&scenes)
        .map(|(&i, (layout, adornments))| map_page(session, i, layout, adornments, background))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(linked_pages(session.doc(), drawn))
}

fn map_page<'a>(
    session: &Session,
    index: usize,
    layout: &'a mm_layout::SheetLayout,
    adornments: &mm_export::Adornments,
    background: bool,
) -> Result<DrawnSheet<'a>, CommandError> {
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let options = RasterOptions {
        background: (!background).then_some([255, 255, 255]),
        ..Default::default()
    };
    let overlays = super::export_helpers::export_overlays(session, index, false);
    mm_export::framed_svg(
        &options,
        &mm_export::SceneInput {
            doc: session.doc(),
            layout,
            image: &image,
            adornments: Some(adornments),
            overlays: &overlays,
        },
    )
    .map(|(svg, offset)| DrawnSheet {
        svg,
        layout,
        offset,
    })
    .map_err(CommandError::BadArgs)
}

fn outline_page(session: &Session, index: usize) -> Result<String, CommandError> {
    let doc = session.doc();
    let sheet = doc
        .sheets()
        .get(index)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let title = sheet.title.clone().unwrap_or_default();
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<(TopicKey, usize)> = Vec::new();
    if let Some(t) = doc.topic(sheet.root) {
        for &child in t.children().iter().rev() {
            stack.push((child, 0));
        }
    }
    while let Some((key, depth)) = stack.pop() {
        let Some(t) = doc.topic(key) else { continue };
        lines.push((depth, t.title_str().replace(['\r', '\n'], " ")));
        for &child in t.children().iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    Ok(text_page_svg(&title, &lines))
}

/// 演说版式页面：先序遍历、每主题一页，套用统一幻灯片版式（标题/面包屑/列表/缩略图）。
/// 与 `export.powerpoint` 共用 `mm_export::pitch_pages` 序列。
pub(super) fn pitch_pages(session: &Session, index: usize) -> Result<Vec<String>, CommandError> {
    let slides = mm_export::pitch_pages(session.doc(), index);
    if slides.is_empty() {
        return Err(CommandError::BadArgs("找不到这张画布".into()));
    }
    // 导图缩略：全图 SVG（含附加物），缩放后嵌进幻灯片右侧。
    let (layout, adornments) = super::export_helpers::layout_with_adornments(session, index)?;
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let thumb = mm_export::svg_full(
        session.doc(),
        &layout,
        &image,
        Some(&adornments),
        &mm_export::Overlays::default(),
    );
    let background = layout.background.to_hex();
    let mut pages = Vec::with_capacity(slides.len());
    for slide in &slides {
        pages.push(mm_export::pitch_page_svg(slide, &background, Some(&thumb)));
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mm-pdf-race-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    #[test]
    fn export_pdf_refuses_concurrently_created_target_without_overwrite() {
        let dir = temp_dir("toctou");
        let path = dir.join("out.pdf");
        let marker = b"KEEP-EXISTING-MARKER";
        let mut session = Session::blank_seeded(1);
        let mut args = Args::new();
        args.insert("path".into(), json!(path.to_str().expect("utf8 path")));

        let err = export_pdf_with(&mut session, &args, || {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .expect("受控同步点独占创建标记文件");
            f.write_all(marker).expect("写入标记内容");
        })
        .expect_err("未授权覆盖时，落盘前并发创建的目标必须被拒绝");

        assert!(
            matches!(err, CommandError::BadArgs(_)),
            "预期 BadArgs，实际：{err:?}"
        );
        assert_eq!(
            fs::read(&path).expect("读取标记文件"),
            marker,
            "标记文件内容必须保持不变"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
