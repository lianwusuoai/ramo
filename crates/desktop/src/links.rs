//! 主题右侧信息图标的点击：打开链接、跳到另一个主题、打开附件和笔记。
//!
//! 网页交给系统浏览器。本地文件和附件交给系统默认程序；可执行文件和脚本不直接运行，
//! 只在文件管理器里显示，或提示用「另存附件」。

use crate::App;
use crate::i18n::{message, tr};
use mm_layout::Placed;
use serde_json::json;
use std::path::{Path, PathBuf};

/// 链接指向哪里。
#[derive(Debug, PartialEq)]
enum Target {
    Web(String),
    Topic(String),
    File(PathBuf),
    Refused,
}

/// 双击就会运行的文件类型。
fn runs_when_opened(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|e| {
            matches!(
                e.as_str(),
                "app"
                    | "bat"
                    | "cmd"
                    | "com"
                    | "command"
                    | "cpl"
                    | "desktop"
                    | "dmg"
                    | "exe"
                    | "hta"
                    | "jar"
                    | "js"
                    | "jse"
                    | "lnk"
                    | "msi"
                    | "pif"
                    | "pkg"
                    | "ps1"
                    | "reg"
                    | "scpt"
                    | "scr"
                    | "sh"
                    | "terminal"
                    | "url"
                    | "vbe"
                    | "vbs"
                    | "webloc"
                    | "workflow"
                    | "wsf"
            )
        })
}

/// `base` 是导图文件所在的文件夹，相对路径按它解释。
fn target(href: &str, base: Option<&Path>) -> Target {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    if let Some(id) = href.strip_prefix("xmind:#") {
        return Target::Topic(id.to_string());
    }
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return Target::Web(href.to_string());
    }
    if let Some(path) = mm_session::map_link::file_path(href) {
        return local(&path, base);
    }
    // 冒号前有两个以上字母的是别的协议，单个字母是 Windows 盘符。
    let scheme = href.split(':').next().filter(|s| s.len() < href.len());
    if scheme.is_some_and(|s| s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric())) {
        return Target::Refused;
    }
    let path = Path::new(href);
    let written_as_path = href.starts_with(['/', '.', '\\']) || path.is_absolute();
    if !written_as_path && href.split('/').next().is_some_and(looks_like_host) {
        return Target::Web(format!("https://{href}"));
    }
    local(path, base)
}

/// 省略了 https:// 的网址，例如 `www.example.com/a`。
fn looks_like_host(text: &str) -> bool {
    text.starts_with("www.")
        || text.rsplit_once('.').is_some_and(|(name, end)| {
            !name.is_empty() && matches!(end, "com" | "cn" | "org" | "net" | "io" | "edu" | "gov")
        })
}

fn local(path: &Path, base: Option<&Path>) -> Target {
    // 网络共享路径会把系统登录信息发给对方，不打开。
    let text = path.to_string_lossy();
    if text.starts_with("\\\\") || text.starts_with("//") {
        return Target::Refused;
    }
    match (path.is_absolute(), base) {
        (true, _) => Target::File(path.to_path_buf()),
        (false, Some(base)) => Target::File(base.join(path)),
        (false, None) => Target::Refused,
    }
}

/// 鼠标在主题的哪个信息图标上。坐标是画布坐标。
pub(crate) fn icon_at(node: &Placed, x: f32, y: f32) -> Option<&str> {
    let ink = node.style.text_color;
    let (x, y) = (x - node.rect.x, y - node.rect.y);
    node.markers
        .iter()
        .find(|m| {
            let pad = 2.0;
            x >= m.x - pad
                && x <= m.x + m.size + pad
                && y >= m.y - pad
                && y <= m.y + m.size + pad
                && mm_layout::info_art(&m.id, ink).is_some()
        })
        .map(|m| m.id.as_str())
}

impl App {
    /// 点了主题上的信息图标。
    pub(crate) fn open_info(&mut self, topic: &str, icon: &str) {
        self.select_one(Some(topic.to_string()));
        match icon {
            "mm-note" => {
                self.run(
                    "topic.floatingToolbar",
                    json!({ "topic": topic, "action": "note" }),
                );
            }
            "mm-comment" => self.show_comments(topic),
            "mm-audio" => self.play_topic_audio(topic),
            "mm-sync" => self.next_place(),
            "mm-bookmark" => self.perform(crate::Action::Bookmarks),
            url if url.starts_with("url:") => {
                self.open_url = Some(url["url:".len()..].to_string());
            }
            _ => self.open_link(),
        }
    }

    /// 图标悬停时的说明：链接地址或笔记开头。
    pub(crate) fn info_hint(&self, topic: mm_model::TopicKey, icon: &str) -> Option<String> {
        let extra = &self.session.doc().topic(topic)?.extra;
        match icon {
            "mm-note" => {
                let text = extra.get("notes")?.get("plain")?.get("content")?.as_str()?;
                let mut short: String = text.chars().take(300).collect();
                if short.len() < text.len() {
                    short.push('…');
                }
                Some(short)
            }
            "mm-link" => {
                if let Some(link) = mm_session::map_link::of(extra, self.folder()) {
                    let map = link.path.file_stem()?.to_string_lossy().into_owned();
                    return Some(match link.title {
                        Some(title) => format!("{map} › {title}"),
                        None => map,
                    });
                }
                Some(extra.get("href")?.as_str()?.to_string())
            }
            "mm-topic-link" => {
                let id = extra.get("href")?.as_str()?.strip_prefix("xmind:#")?;
                let doc = self.session.doc();
                Some(doc.topic(doc.find(id)?)?.title_str().to_string())
            }
            url if url.starts_with("url:") => Some(url["url:".len()..].to_string()),
            "mm-attachment" => Some(tr("打开附件").to_string()),
            "mm-bookmark" => Some(tr("书签").to_string()),
            "mm-sync" => Some(tr("同步主题：改一处，别处都变。点一下去下一处").to_string()),
            _ => None,
        }
    }

    /// 当前文件所在的文件夹。
    fn folder(&self) -> Option<&Path> {
        self.session.path().and_then(Path::parent)
    }

    /// 跳到另一张导图加回链。只改窗口当前文档，保存与撤销各归各的标签页。
    pub(crate) fn add_map_backlink(&mut self) {
        let Some(here) = self.session.path().map(Path::to_path_buf) else {
            return;
        };
        let Some(source) = self.selected_topic() else {
            return;
        };
        let id = source.id.clone();
        let Some(link) = mm_session::map_link::of(&source.extra, here.parent()) else {
            return;
        };
        let Some(target) = link.topic else {
            return;
        };
        if mm_session::map_link::same_file(&link.path, &here) {
            return;
        }
        self.go_to(link.path.clone(), Some(target.clone()));
        if !self
            .session
            .path()
            .is_some_and(|p| mm_session::map_link::same_file(p, &link.path))
            || self.selected() != Some(target.as_str())
        {
            return;
        }
        if self
            .selected_topic()
            .is_some_and(|t| t.extra.contains_key("href"))
        {
            self.status = Some(tr("目标主题已有链接，已保留").to_owned());
            return;
        }
        self.run(
            "insert.mapLink",
            json!({"topic":target,"path":here,"target":id}),
        );
    }

    /// 打开选中主题的链接或附件。
    pub(crate) fn open_link(&mut self) {
        let Some(topic) = self.selected_topic() else {
            return;
        };
        let attachment = mm_session::commands::attachment_entry(topic).map(str::to_owned);
        let href = topic
            .extra
            .get("href")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        if let Some(entry) = attachment {
            self.open_attachment(&entry);
            return;
        }
        let Some(href) = href else {
            return;
        };
        let base = self.folder().map(Path::to_path_buf);
        // 链接的是导图，就在这里打开，指明了主题就跳过去。
        let map = self
            .selected_topic()
            .and_then(|t| mm_session::map_link::of(&t.extra, base.as_deref()));
        if let Some(link) = map {
            if link.path.exists() {
                self.go_to(link.path, link.topic);
            } else {
                self.status = Some(message("找不到文件：{path}", &[&link.path.display()]));
            }
            return;
        }
        match target(&href, base.as_deref()) {
            Target::Web(url) => self.open_url = Some(url),
            Target::Topic(id) => self.jump_to(&id),
            Target::File(path) => self.open_local(&path),
            Target::Refused => {
                self.status = Some(message("没有打开这个链接：{href}", &[&href]));
            }
        }
    }

    pub(crate) fn jump_to(&mut self, id: &str) {
        let doc = self.session.doc();
        let Some(key) = doc.find(id) else {
            self.status = Some(tr("链接指向的主题已经不在了").to_string());
            return;
        };
        self.remember_place();
        self.show_at(key, id);
    }

    /// 只跳过去，不记进后退的历史。
    pub(crate) fn show_topic(&mut self, id: &str) {
        if let Some(key) = self.session.doc().find(id) {
            self.show_at(key, id);
        }
    }

    fn show_at(&mut self, key: mm_model::TopicKey, id: &str) {
        let doc = self.session.doc();
        if let Some(sheet) = doc.sheet_of(key) {
            self.switch_sheet(sheet);
        }
        self.select_one(Some(id.to_string()));
        self.reveal = Some(id.to_string());
    }

    fn open_local(&mut self, path: &Path) {
        if !path.exists() {
            self.status = Some(message("找不到文件：{path}", &[&path.display()]));
            return;
        }
        // 会直接运行的文件只指给用户看，由用户自己决定要不要打开。
        let result = if runs_when_opened(path) {
            self.dialogs.reveal(path)
        } else {
            self.dialogs.launch(path)
        };
        if let Err(e) = result {
            self.status = Some(message("无法打开：{e}", &[&e]));
        }
    }

    fn open_attachment(&mut self, entry: &str) {
        let title = self
            .selected_topic()
            .map(|t| t.title_str().to_string())
            .unwrap_or_default();
        self.launch_entry(entry, &title);
    }

    /// 语音备注交给系统默认播放器。
    fn play_topic_audio(&mut self, topic: &str) {
        let doc = self.session.doc();
        let entry = doc
            .find(topic)
            .and_then(|k| doc.topic(k))
            .and_then(|t| t.extra.get("extensions")?.as_array())
            .into_iter()
            .flatten()
            .filter(|e| e["provider"] == "org.xmind.ui.audionotes")
            .find_map(package_entry);
        match entry {
            Some(entry) => self.launch_entry(&entry, ""),
            None => self.status = Some(tr("文件里没有这段录音").to_string()),
        }
    }

    /// 把包内条目取到临时文件夹，再用系统默认程序打开。
    fn launch_entry(&mut self, entry: &str, title: &str) {
        let Some(name) = attachment_name(entry, title) else {
            return;
        };
        if runs_when_opened(Path::new(&name)) {
            self.status = Some(message(
                "「{name}」是可以运行的文件，没有直接打开。需要的话请用「另存附件」。",
                &[&name],
            ));
            return;
        }
        let bytes = self.session.package().entry_bytes(entry).ok().flatten();
        let opened = match bytes {
            None => Err(std::io::Error::other(tr("文件包里缺少这个附件"))),
            Some(bytes) => self
                .temp_files
                .put(&name, &bytes)
                .and_then(|path| self.dialogs.launch(&path)),
        };
        if let Err(e) = opened {
            self.status = Some(message("无法打开：{e}", &[&e]));
        }
    }

    /// 旧文件里的评论只读显示。
    fn show_comments(&mut self, topic: &str) {
        let doc = self.session.doc();
        let lines: Vec<(usize, String)> = doc
            .find(topic)
            .and_then(|k| doc.topic(k))
            .and_then(|t| t.extra.get("comments")?.as_array())
            .into_iter()
            .flatten()
            .flat_map(|c| {
                let part = |name: &str| c.get(name).and_then(|v| v.as_str()).unwrap_or_default();
                std::iter::once((0, part("author").to_string())).chain(
                    part("content")
                        .lines()
                        .map(|l| (1, l.trim_end().to_string()))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        self.result_view = Some((tr("评论").to_string(), lines));
    }
}

/// 一段 JSON 里第一个指向包内条目的引用。
fn package_entry(value: &serde_json::Value) -> Option<String> {
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            serde_json::Value::String(s) => {
                if let Some(entry) = s.strip_prefix("xap:") {
                    return Some(entry.to_string());
                }
            }
            serde_json::Value::Array(list) => stack.extend(list.iter().rev()),
            serde_json::Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    None
}

/// 给用户看的附件文件名：主题标题带扩展名时用它，否则用包内条目名。只留文件名部分。
fn attachment_name(entry: &str, title: &str) -> Option<String> {
    let own = Path::new(entry).file_name()?.to_str()?;
    let ext = Path::new(own).extension().and_then(|e| e.to_str());
    let titled = Path::new(title.trim())
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ext.is_some_and(|x| x.eq_ignore_ascii_case(e)));
    let name: String = if titled { title.trim() } else { own }
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_sorted_by_where_they_go() {
        let base = Path::new("/maps");
        let go = |href: &str| target(href, Some(base));
        assert_eq!(go("https://a.com/x"), Target::Web("https://a.com/x".into()));
        assert_eq!(go("www.a.com"), Target::Web("https://www.a.com".into()));
        assert_eq!(go("xmind:#abc"), Target::Topic("abc".into()));
        assert_eq!(
            go("file:///tmp/a%20b.pdf"),
            Target::File("/tmp/a b.pdf".into())
        );
        assert_eq!(go("file:图/a.pdf"), Target::File("/maps/图/a.pdf".into()));
        assert_eq!(go("./a.pdf"), Target::File("/maps/./a.pdf".into()));
        for bad in [
            "javascript:alert(1)",
            "vbscript:x",
            "file:////host/share",
            "\\\\host\\a",
        ] {
            assert_eq!(go(bad), Target::Refused, "{bad}");
        }
        assert_eq!(target("a.pdf", None), Target::Refused);
    }

    #[test]
    fn programs_are_never_launched_directly() {
        for name in ["a.exe", "b.COMMAND", "c.app", "d.lnk"] {
            assert!(runs_when_opened(Path::new(name)), "{name}");
        }
        assert!(!runs_when_opened(Path::new("a.pdf")));
        // 标题不能把可执行附件伪装成文档，也不能逃出临时文件夹。
        assert_eq!(
            attachment_name("resources/x.exe", "报告.pdf").as_deref(),
            Some("x.exe")
        );
        assert_eq!(
            attachment_name("resources/x.pdf", "../报告.pdf").as_deref(),
            Some(".._报告.pdf")
        );
    }
}
