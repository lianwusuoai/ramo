//! 在所有导图里搜内容的窗口，和画布上方的复习栏。
//!
//! 查找在后台线程里做（用的是命令 `home.searchContent` 的同一段查找），打字不卡；
//! 又打了新字，旧的查找就地停下。

use crate::i18n::{message, tr};
use crate::{Action, App, theme};
use eframe::egui;
use mm_session::library::{Found, Hit, Library, collect};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// 一次列出多少处。
const SHOWN: usize = 200;

/// 窗口用来做什么。
#[derive(Clone, PartialEq)]
pub(crate) enum Purpose {
    /// 搜内容，选中就跳过去。
    Search,
    /// 给这个主题挑一个链接的目标。
    Link {
        topic: String,
        epoch: u64,
        revision: u64,
        /// 不是链接，而是把那一支嵌进来。
        embed: bool,
    },
    /// 看谁链接到了这个主题。
    Mentions { topic: String, title: String },
}

enum Question {
    Words(String),
    /// 谁链接到这份导图里的这个主题。
    Mentions(PathBuf, String),
}

struct Ask {
    turn: u64,
    question: Question,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

struct Answer {
    turn: u64,
    found: Found,
    cut: bool,
}

struct Worker {
    ask: Sender<Ask>,
    answer: Receiver<Answer>,
}

pub(crate) struct LibraryView {
    purpose: Purpose,
    query: String,
    row: usize,
    asked: Option<String>,
    turn: Arc<AtomicU64>,
    /// 线程没起来时为空，窗口照实说。
    worker: Option<Worker>,
    result: Option<(Found, bool)>,
    waiting: bool,
    /// 本导图里链接到它的主题，排在别的文件前面。
    here: Vec<Hit>,
}

impl LibraryView {
    fn new(ctx: &egui::Context, purpose: Purpose) -> Self {
        let turn = Arc::new(AtomicU64::new(0));
        let (ask, asked) = channel::<Ask>();
        let (send, answer) = channel();
        let (now, wake) = (turn.clone(), ctx.clone());
        let started = std::thread::Builder::new()
            .name("library-search".into())
            .spawn(move || {
                let mut library = Library::default();
                while let Ok(mut ask) = asked.recv() {
                    // 只做最后一次。
                    while let Ok(newer) = asked.try_recv() {
                        ask = newer;
                    }
                    let (files, cut) = collect(&ask.files, &ask.folders);
                    let stop = || now.load(Ordering::Relaxed) != ask.turn;
                    let found = match &ask.question {
                        Question::Words(words) => library.search(&files, words, SHOWN, &stop),
                        Question::Mentions(map, topic) => {
                            library.mentions(&files, map, Some(topic), SHOWN, &stop)
                        }
                    };
                    let turn = ask.turn;
                    if send.send(Answer { turn, found, cut }).is_err() {
                        break;
                    }
                    wake.request_repaint();
                }
            })
            .is_ok();
        Self {
            purpose,
            query: String::new(),
            row: 0,
            asked: None,
            turn,
            worker: started.then_some(Worker { ask, answer }),
            result: None,
            waiting: false,
            here: Vec::new(),
        }
    }

    fn add_here(&mut self) {
        if let Some((found, _)) = &mut self.result {
            found.total += self.here.len();
            found.hits.splice(0..0, self.here.iter().cloned());
        }
    }

    fn poll(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        let mut fresh = false;
        while let Ok(answer) = worker.answer.try_recv() {
            if answer.turn == self.turn.load(Ordering::Relaxed) {
                self.result = Some((answer.found, answer.cut));
                self.waiting = false;
                self.row = 0;
                fresh = true;
            }
        }
        if fresh {
            self.add_here();
        }
    }
}

impl Drop for LibraryView {
    fn drop(&mut self) {
        // 窗口关了，后台马上停。
        self.turn.fetch_add(1, Ordering::Relaxed);
    }
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "note" => tr("笔记"),
        "label" => tr("标签"),
        _ => tr("链接"),
    }
}

impl App {
    pub(crate) fn library_window(&mut self, ctx: &egui::Context) {
        if let Some(purpose) = self.open_library.take() {
            self.library = Some(LibraryView::new(ctx, purpose));
        }
        let Some(mut view) = self.library.take() else {
            return;
        };
        if let Purpose::Link {
            epoch, revision, ..
        } = &view.purpose
            && (*epoch != self.epoch || *revision != self.session.doc().revision())
        {
            self.status = Some(tr("导图已修改，请重新检查").into());
            return;
        }
        view.poll();
        let (down, up, enter) = ctx.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                pressed(egui::Key::ArrowDown),
                pressed(egui::Key::ArrowUp),
                pressed(egui::Key::Enter),
            )
        });
        let folder = self.session.search_scope().1.into_iter().next();
        let mut chosen: Option<Hit> = None;
        let mut remember: Option<String> = None;
        let response = egui::Modal::new(egui::Id::unique("library")).show(ctx, |ui| {
            ui.set_width(560.0);
            let hint = match &view.purpose {
                Purpose::Search => tr("在所有导图里搜标题、笔记、标签"),
                Purpose::Link { embed: true, .. } => {
                    tr("搜别的导图里的主题，选中就把它和下级嵌进来")
                }
                Purpose::Link { .. } => tr("搜要链接到的主题，选中就连上"),
                Purpose::Mentions { .. } => "",
            };
            if let Purpose::Mentions { title, .. } = &view.purpose {
                ui.heading(message("谁提到了「{}」", &[&crate::listed_title(title)]));
            } else {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut view.query)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
                field.request_focus();
            }
            ui.horizontal(|ui| {
                match &folder {
                    Some(folder) => {
                        ui.add(
                            egui::Label::new(message(
                                "范围：最近的文件和 {}",
                                &[&folder.display()],
                            ))
                            .truncate(),
                        );
                    }
                    None => {
                        ui.label(tr("范围：打开过的文件"));
                    }
                }
                if ui.button(tr("选择文件夹…")).clicked()
                    && let Some(path) = self.dialogs.pick_folder()
                {
                    remember = Some(path.display().to_string());
                }
                if folder.is_some() && ui.button(tr("只搜最近的")).clicked() {
                    remember = Some(String::new());
                }
            });
            theme::hairline(ui);
            if view.worker.is_none() {
                ui.label(tr("没能开始搜索，请重新打开这个窗口"));
            } else if view.query.trim().is_empty()
                && !matches!(view.purpose, Purpose::Mentions { .. })
            {
                ui.label(tr("空格隔开几个词，要在同一个主题里都出现"));
            } else if view.waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("正在搜索…"));
                });
            }
            let Some((found, cut)) = &view.result else {
                return;
            };
            if !view.waiting {
                if found.hits.is_empty() && matches!(view.purpose, Purpose::Mentions { .. }) {
                    ui.label(tr("还没有主题链接到这里"));
                }
                ui.label(message(
                    "{} 处匹配，看了 {} 个文件",
                    &[&found.total, &found.files],
                ));
                if !found.unreadable.is_empty() {
                    ui.weak(message(
                        "{} 个文件打不开（加密或损坏），没有搜",
                        &[&found.unreadable.len()],
                    ));
                }
                if *cut {
                    ui.weak(tr("文件太多或文件夹太深，没有全部搜到"));
                }
            }
            view.row = (view.row + usize::from(down)).min(found.hits.len().saturating_sub(1));
            view.row = view.row.saturating_sub(usize::from(up));
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut last = None;
                    for (i, hit) in found.hits.iter().enumerate() {
                        if last != Some(&hit.path) {
                            last = Some(&hit.path);
                            ui.add_space(theme::GRID);
                            let name = hit.path.file_stem().unwrap_or_default().to_string_lossy();
                            if name.is_empty() {
                                ui.strong(tr("本导图"));
                            } else {
                                ui.strong(name.as_ref())
                                    .on_hover_text(hit.path.display().to_string());
                            }
                        }
                        let title = crate::listed_title(&hit.title);
                        let line = ui.add(
                            egui::Button::selectable(i == view.row, title.as_str()).truncate(),
                        );
                        if matches!(view.purpose, Purpose::Link { .. }) {
                            let context = std::iter::once(&hit.sheet)
                                .chain(&hit.parents)
                                .filter(|s| !s.is_empty())
                                .map(String::as_str)
                                .collect::<Vec<_>>()
                                .join(" › ");
                            ui.weak(format!(
                                "{context} · {}",
                                hit.topic.chars().take(8).collect::<String>()
                            ))
                            .on_hover_text(&hit.topic);
                        }
                        if let Some((kind, text)) = &hit.excerpt {
                            ui.weak(format!("    {}  {text}", kind_name(kind)));
                        }
                        if i == view.row && (down || up) {
                            line.scroll_to_me(None);
                        }
                        if line.clicked() {
                            chosen = Some(hit.clone());
                        }
                    }
                });
        });
        if let Some(folder) = remember {
            // 只记住范围，不在界面线程里搜。
            self.run(
                "home.searchContent",
                json!({"query": "", "remember": folder, "limit": 0}),
            );
            view.asked = None;
        }
        if view.asked.as_deref() != Some(view.query.as_str()) {
            view.asked = Some(view.query.clone());
            let turn = view.turn.fetch_add(1, Ordering::Relaxed) + 1;
            let question = match &view.purpose {
                // 没保存过的导图，别的文件不可能链接到它。
                Purpose::Mentions { topic, .. } => self
                    .session
                    .path()
                    .map(|p| Question::Mentions(p.to_path_buf(), topic.clone())),
                _ => (!view.query.trim().is_empty()).then(|| Question::Words(view.query.clone())),
            };
            view.waiting = question.is_some();
            if let Some(question) = question {
                let (files, folders) = self.session.search_scope();
                if let Some(worker) = &view.worker {
                    let _ = worker.ask.send(Ask {
                        turn,
                        question,
                        files,
                        folders,
                    });
                }
            } else {
                view.result = None;
            }
            if let Purpose::Mentions { topic, .. } = &view.purpose {
                view.here = self.session.mentions_here(self.session.doc().find(topic));
                if !view.waiting {
                    view.result = Some((Found::default(), false));
                    view.add_here();
                }
            }
        }
        if enter && !view.waiting {
            chosen = view
                .result
                .as_ref()
                .and_then(|(found, _)| found.hits.get(view.row).cloned());
        }
        if let Some(hit) = chosen {
            match &view.purpose {
                Purpose::Link {
                    topic, embed: true, ..
                } => {
                    let path = hit.path.display().to_string();
                    let args = json!({"topic": topic, "path": path, "target": hit.topic});
                    self.run("insert.mapBranch", args);
                }
                Purpose::Link { topic, .. } => self.link_to_hit(topic, &hit),
                _ if hit.path.as_os_str().is_empty() => {
                    self.unfold_to(&hit.topic);
                    self.jump_to(&hit.topic);
                }
                _ => self.go_to(hit.path, Some(hit.topic)),
            }
        } else if !response.should_close() {
            self.library = Some(view);
        }
    }

    /// 打开命中的文件并跳到那个主题。已经在标签页里开着就切过去，不重新读。
    pub(crate) fn go_to(&mut self, path: PathBuf, topic: Option<String>) {
        self.remember_place();
        self.open_place(path, topic);
    }

    /// 同上，但不记进后退的历史。
    pub(crate) fn open_place(&mut self, path: PathBuf, topic: Option<String>) {
        self.show_home = false;
        let open = self.session.tabs().position(|t| {
            t.path()
                .is_some_and(|p| mm_session::map_link::same_file(p, &path))
        });
        // 已经开着的那一页记的路径可能写法不同，按它的来。
        let path = open
            .and_then(|i| self.session.tabs().nth(i))
            .and_then(|t| t.path().map(PathBuf::from))
            .unwrap_or(path);
        self.after_open = topic.map(|topic| (path.clone(), topic));
        match open {
            Some(index) if index == self.session.tab_index() => {}
            Some(index) => self.perform(Action::ActivateTab(index)),
            // 正在看的这份留在原来的标签页里，两边来回跳不用先问保存。
            None if self.session.path().is_some() || self.session.is_dirty() => {
                let before = self.session.tabs().count();
                self.perform(Action::NewTab);
                let added = self.session.tabs().count() > before;
                self.perform(Action::OpenPath(path.clone()));
                if added && self.session.path() != Some(path.as_path()) {
                    // 没打开成，不留一个空标签页；原因照样显示。
                    let why = self.status.take();
                    self.perform(Action::CloseWindow);
                    self.status = why;
                }
            }
            None => self.perform(Action::OpenPath(path)),
        }
        self.finish_jump();
    }

    /// 给选中的主题挑链接目标，或者看谁链接到它。
    pub(crate) fn open_map_links(&mut self, link: bool) {
        self.commit_edit();
        let Some(topic) = self.selected_topic() else {
            return;
        };
        let (id, title) = (topic.id.clone(), topic.title_str().to_owned());
        self.open_library = Some(if link {
            Purpose::Link {
                topic: id,
                epoch: self.epoch,
                revision: self.session.doc().revision(),
                embed: false,
            }
        } else {
            Purpose::Mentions { topic: id, title }
        });
    }

    /// 挑别的导图里的一支，嵌到选中的主题下面。
    pub(crate) fn open_embed(&mut self) {
        self.open_map_links(true);
        if let Some(Purpose::Link { embed, .. }) = &mut self.open_library {
            *embed = true;
        }
    }

    /// 把主题链接到选中的那一处：同一份导图里用主题链接，别的导图用导图链接。
    fn link_to_hit(&mut self, topic: &str, hit: &Hit) {
        let here = self
            .session
            .path()
            .is_some_and(|p| mm_session::map_link::same_file(p, &hit.path));
        if here {
            self.run(
                "insert.topicLink",
                json!({"topic": topic, "target": hit.topic}),
            );
        } else {
            self.run(
                "insert.mapLink",
                json!({"topic": topic, "path": hit.path.display().to_string(),
                       "target": hit.topic}),
            );
        }
    }

    /// 文件打开之后跳到要看的主题。有没保存的修改时要先问，所以可能晚几帧才打开。
    pub(crate) fn finish_jump(&mut self) {
        let Some((path, topic)) = self.after_open.take() else {
            return;
        };
        if self.session.path() == Some(path.as_path()) {
            self.unfold_to(&topic);
            self.show_topic(&topic);
        } else if self.pending.is_some() {
            self.after_open = Some((path, topic));
        }
    }

    /// 主题在折叠的分支里就看不到，把上级展开。
    pub(crate) fn unfold_to(&mut self, id: &str) {
        let doc = self.session.doc();
        let mut folded = Vec::new();
        let mut at = doc.find(id);
        while let Some(parent) = at.and_then(|k| doc.topic(k)).and_then(|t| t.parent()) {
            if let Some(topic) = doc.topic(parent).filter(|t| t.folded) {
                folded.push(topic.id.clone());
            }
            at = Some(parent);
        }
        for topic in folded {
            self.run("topic.setFolded", json!({"topic": topic, "folded": false}));
        }
    }

    /// 复习时画布上方的一栏。
    pub(crate) fn review_bar(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let Some(review) = self.session.view().review.as_ref() else {
            return;
        };
        // 切到别的画布，这一轮就结束。
        if doc
            .sheets()
            .get(self.sheet)
            .is_none_or(|s| s.id != review.sheet)
        {
            self.run("review.stop", json!({}));
            return;
        }
        let (done, total, missed) = review.progress();
        let current = review.current();
        let hidden = current.is_some_and(|k| review.covers(k));
        let mut next = None;
        egui::Panel::top("review").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if current.is_none() {
                    ui.label(message(
                        "复习完了：{} 个里有 {} 个没记住",
                        &[&total, &missed],
                    ));
                    if missed > 0 && ui.button(tr("重来没记住的")).clicked() {
                        next = Some(("review.start", json!({"missedOnly": true})));
                    }
                } else {
                    ui.label(message("复习 {}/{}", &[&(done + 1), &total]));
                    if hidden {
                        if ui.button(tr("看答案（空格）")).clicked() {
                            next = Some(("review.reveal", json!({})));
                        }
                    } else {
                        if ui.button(tr("记住了（回车）")).clicked() {
                            next = Some(("review.grade", json!({"remembered": true})));
                        }
                        if ui.button(tr("没记住（退格）")).clicked() {
                            next = Some(("review.grade", json!({"remembered": false})));
                        }
                    }
                }
                if ui.button(tr("结束复习")).clicked() {
                    next = Some(("review.stop", json!({})));
                }
            });
        });
        if let Some((id, args)) = next {
            self.review_step(id, args);
        }
    }

    pub(crate) fn review_step(&mut self, id: &'static str, args: serde_json::Value) {
        if let Some(days) = self.run(id, args).and_then(|v| v["nextInDays"].as_u64()) {
            self.status = Some(message("距下次复习的天数 {}", &[&days]));
        }
        self.follow_review();
    }

    /// 正在想的主题不在画面里就移过来。
    fn follow_review(&mut self) {
        let current = self
            .session
            .view()
            .review
            .as_ref()
            .and_then(|r| r.current());
        if let Some(id) = current.and_then(|k| self.id_of(k)) {
            self.reveal = Some(id);
        }
    }

    pub(crate) fn start_review(&mut self, spaced: bool) {
        self.commit_edit();
        let mut args = json!({"sheet": self.sheet,"spaced":spaced});
        // 选中了带下级的主题，就只复习这一支。
        if let Some(topic) = self
            .selected_topic()
            .filter(|t| !t.children().is_empty())
            .map(|t| t.id.clone())
        {
            args["topic"] = json!(topic);
        }
        self.select_one(None);
        self.review_step("review.start", args);
    }

    /// 复习时的按键。返回真表示已经处理，别的快捷键不再响应。
    pub(crate) fn review_keys(&mut self, ctx: &egui::Context) -> bool {
        let Some(review) = self.session.view().review.as_ref() else {
            return false;
        };
        let hidden = review.current().is_some_and(|k| review.covers(k));
        let running = review.current().is_some();
        let (space, enter, back, escape) = ctx.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                pressed(egui::Key::Space),
                pressed(egui::Key::Enter),
                pressed(egui::Key::Backspace),
                pressed(egui::Key::Escape),
            )
        });
        if escape {
            self.review_step("review.stop", json!({}));
        } else if running && hidden && (space || enter) {
            self.review_step("review.reveal", json!({}));
        } else if running && !hidden && (enter || back) {
            self.review_step("review.grade", json!({"remembered": enter}));
        }
        // 遮着答案时误按 Tab、Delete 不该改到导图。
        ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
            i.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
            i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
        });
        space || enter || back || escape
    }
}
