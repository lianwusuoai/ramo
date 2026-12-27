//! 和别的软件互通的系统剪贴板。
//!
//! 复制主题时，除了窗口内的完整快照，还把标题按缩进写成纯文本放进系统剪贴板，
//! 这样能粘到别的软件里。粘贴时先看系统剪贴板：还是刚才写进去的那段文字，
//! 就用窗口内的快照（保留样式和附件）；换成了别的内容，就按外部的文字、图片或文件处理。

use crate::App;
use eframe::egui::ColorImage;
use mm_model::{Document, TopicKey};
use serde_json::{Value, json};
use std::path::PathBuf;

/// 剪贴板里的内容。
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Clip {
    #[default]
    Empty,
    Text(String),
    /// 网页、Word 等复制来的内容：同一份东西的纯文本和网页格式。
    Rich {
        text: String,
        html: String,
    },
    Image(std::sync::Arc<ColorImage>),
    Files(Vec<PathBuf>),
}

/// 读系统剪贴板。文件优先：从访达或资源管理器复制文件时，剪贴板里同时有文件名文字。
pub(crate) fn read() -> Clip {
    let Ok(mut board) = arboard::Clipboard::new() else {
        return Clip::Empty;
    };
    if let Ok(files) = board.get().file_list()
        && !files.is_empty()
    {
        return Clip::Files(files);
    }
    if let Ok(text) = board.get_text()
        && !text.is_empty()
    {
        return match board.get().html() {
            Ok(html) if !html.trim().is_empty() => Clip::Rich { text, html },
            _ => Clip::Text(text),
        };
    }
    match board.get_image() {
        Ok(image) => Clip::Image(std::sync::Arc::new(ColorImage::from_rgba_unmultiplied(
            [image.width, image.height],
            &image.bytes,
        ))),
        Err(_) => Clip::Empty,
    }
}

/// 选中主题及其子主题的标题，每深一层多一个制表符。
fn outline(doc: &Document, roots: &[TopicKey]) -> String {
    let mut lines = Vec::new();
    let mut stack: Vec<(TopicKey, usize)> = roots.iter().rev().map(|&k| (k, 0)).collect();
    while let Some((key, depth)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let title = topic.title_str().replace(['\n', '\r'], " ");
        lines.push(format!("{}{title}", "\t".repeat(depth)));
        stack.extend(topic.children().iter().rev().map(|&c| (c, depth + 1)));
    }
    lines.join("\n")
}

fn same_text(a: &str, b: &str) -> bool {
    a.lines()
        .map(str::trim_end)
        .eq(b.lines().map(str::trim_end))
}

fn is_picture(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"))
}

impl App {
    /// 把要复制的主题记成纯文本，等命令成功后写进系统剪贴板。
    pub(crate) fn copied_outline(&self, ids: &[String]) -> String {
        let doc = self.session.doc();
        let mut keys: Vec<TopicKey> = ids.iter().filter_map(|id| doc.find(id)).collect();
        // 上级也选中的主题已经包含在上级里，不重复写。
        let chosen: std::collections::HashSet<TopicKey> = keys.iter().copied().collect();
        keys.retain(|&k| {
            let mut up = doc.topic(k).and_then(|t| t.parent());
            while let Some(p) = up {
                if chosen.contains(&p) {
                    return false;
                }
                up = doc.topic(p).and_then(|t| t.parent());
            }
            true
        });
        outline(doc, &keys)
    }

    pub(crate) fn publish_copy(&mut self, text: String) {
        if !text.is_empty() {
            self.copy_text = Some(text.clone());
            self.copied_text = Some(text);
        }
    }

    pub(crate) fn paste_clip(&mut self, clip: Clip) {
        // 选了好几个主题时，每个下面各粘一份。
        let chosen = self.multiple_ids();
        let parent = match (chosen.len() > 1, self.selected_id()) {
            (true, _) => json!(chosen),
            (false, Some(one)) => json!(one),
            (false, None) => return,
        };
        let inside = self.session.has_copied_topics();
        let own = match &clip {
            Clip::Empty => inside,
            Clip::Text(text) | Clip::Rich { text, .. } => {
                inside
                    && self
                        .copied_text
                        .as_deref()
                        .is_some_and(|mine| same_text(mine, text))
            }
            Clip::Image(_) | Clip::Files(_) => false,
        };
        let result = match clip {
            _ if own => self.run("edit.paste", json!({ "topic": parent })),
            Clip::Empty => self.run("edit.paste", json!({ "topic": parent })),
            Clip::Text(text) => self.run(
                "import.pasteContent",
                json!({ "parent": parent, "text": text }),
            ),
            Clip::Rich { text, html } => self.run(
                "import.pasteContent",
                json!({ "parent": parent, "text": text, "html": html }),
            ),
            Clip::Image(image) => self.paste_image(&parent, &image),
            Clip::Files(files) => {
                match parent.as_array() {
                    Some(all) => {
                        for one in all.iter().filter_map(Value::as_str) {
                            self.paste_files(one, files.clone());
                        }
                    }
                    None => self.paste_files(parent.as_str().unwrap_or_default(), files),
                }
                None
            }
        };
        let ids: Vec<String> = result
            .as_ref()
            .and_then(|r| r.get("ids").or_else(|| r.get("created")))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        let Some(first) = ids.first().cloned() else {
            return;
        };
        self.reveal = Some(first.clone());
        if ids.len() == 1 {
            self.select_one(Some(first));
        } else {
            self.select_one(None);
            self.multiple = ids
                .iter()
                .filter_map(|id| self.session.doc().find(id))
                .collect();
        }
    }

    fn paste_image(&mut self, parent: &Value, image: &ColorImage) -> Option<Value> {
        let [w, h] = image.resolution();
        let rgba: Vec<u8> = image
            .pixels()
            .iter()
            .flat_map(|p| p.to_srgba_unmultiplied())
            .collect();
        // 命令按文件读图：先存成临时文件，读进导图包后就删掉。
        let path = std::env::temp_dir().join(format!(
            "ramo-paste-{}-{}.png",
            std::process::id(),
            self.frames
        ));
        let saved = image::save_buffer(
            &path,
            &rgba,
            w as u32,
            h as u32,
            image::ExtendedColorType::Rgba8,
        );
        if let Err(e) = saved {
            self.status = Some(crate::i18n::message("贴图失败：{e}", &[&e]));
            return None;
        }
        let result = self.run(
            "import.pasteContent",
            json!({ "parent": parent, "image": path.display().to_string() }),
        );
        let _ = std::fs::remove_file(&path);
        result
    }

    fn paste_files(&mut self, parent: &str, files: Vec<PathBuf>) {
        for path in files {
            let text = path.display().to_string();
            if path.is_dir() {
                self.run(
                    "import.dragFolder",
                    json!({ "parent": parent, "path": text }),
                );
            } else if is_picture(&path) {
                self.run(
                    "import.pasteContent",
                    json!({ "parent": parent, "image": text }),
                );
            } else {
                self.run(
                    "import.dragFile",
                    json!({ "parent": parent, "path": text, "mode": "attachment" }),
                );
            }
        }
    }
}
