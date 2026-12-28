//! 书签、常用分支、找重复、公式四个小窗口，以及「后退」「前进」。
//!
//! 窗口都不挡画布，点里面的主题画布就跳过去。

use crate::i18n::{self, message, tr};
use crate::{App, theme};
use eframe::egui;
use mm_layout::{fields, formula};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

/// 只在切换导图、画布或修订号变化时重建，避免每帧重新遍历整张图。
#[derive(Default)]
pub(super) struct BookmarkCache {
    stamp: Option<(u64, u64, usize)>,
    items: Vec<(String, String, String)>,
}
struct DragMark((u64, u64, usize), String);

/// 记多少步。
const STEPS: usize = 100;

/// 看过的一个地方。没保存过的导图没有路径。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    path: Option<PathBuf>,
    topic: String,
}

/// 跳转前在哪、后退前在哪。
#[derive(Default)]
pub(crate) struct Trail {
    back: Vec<Place>,
    forward: Vec<Place>,
}

pub(crate) enum Organize {
    Bookmarks {
        /// 正在改名的那个和新名字。
        renaming: Option<(String, String)>,
    },
    Branches {
        name: String,
        saved: Vec<String>,
    },
    Duplicates {
        loose: bool,
        /// 每一组留哪一个。
        keep: HashMap<String, String>,
        report: Option<(u64, u64, usize, Value)>,
    },
    Formula {
        topic: String,
        epoch: u64,
        text: String,
        /// 存下时的算式和结果。
        answer: Option<Result<String, String>>,
        /// 整张画布的公式，文档变了才重算。
        all: Option<(u64, Value)>,
        /// 刚在画布上点中的主题，和是不是已经填进算式。
        picked: Option<(String, bool)>,
        /// 正在挑别的导图里的数：文件、能用的名字和值。
        outside: Option<Outside>,
    },
}

type Step = (&'static str, Value);

/// 别的导图里能引用的数。
pub(crate) struct Outside {
    path: String,
    names: Value,
    find: String,
}

impl Outside {
    fn show(&mut self, ui: &mut egui::Ui, refer: &mut Option<(String, String)>) {
        let file = std::path::Path::new(&self.path).file_name();
        ui.weak(file.map(|f| f.to_string_lossy()).unwrap_or_default());
        let rows = self.names["names"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        if rows.is_empty() {
            ui.label(tr("那份导图里没有带数的主题"));
            return;
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.find)
                .hint_text(tr("搜索"))
                .desired_width(f32::INFINITY),
        );
        let wanted = self.find.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("outside")
            .max_height(140.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for row in rows {
                    let name = row["name"].as_str().unwrap_or_default();
                    if !name.to_lowercase().contains(&wanted) {
                        continue;
                    }
                    let value = row["value"].as_str().unwrap_or_default();
                    let line = egui::Button::selectable(false, format!("{name}  {value}"));
                    if ui.add(line.truncate()).clicked() {
                        *refer = Some((self.path.clone(), name.to_owned()));
                    }
                }
            });
    }
}

impl App {
    fn here(&self) -> Option<Place> {
        Some(Place {
            path: self.session.path().map(PathBuf::from),
            topic: self.selected_id().or_else(|| self.root_id())?,
        })
    }

    /// 跳走之前记下现在的位置。
    pub(crate) fn remember_place(&mut self) {
        let Some(here) = self.here() else {
            return;
        };
        if self.trail.back.last() != Some(&here) {
            self.trail.back.push(here);
            if self.trail.back.len() > STEPS {
                self.trail.back.remove(0);
            }
        }
        self.trail.forward.clear();
    }

    pub(crate) fn can_travel(&self, back: bool) -> bool {
        !if back {
            &self.trail.back
        } else {
            &self.trail.forward
        }
        .is_empty()
    }

    /// 后退或前进一步。主题已经删掉的跳过。
    pub(crate) fn travel(&mut self, back: bool) {
        self.commit_edit();
        let here = self.here();
        loop {
            let list = if back {
                &mut self.trail.back
            } else {
                &mut self.trail.forward
            };
            let Some(place) = list.pop() else {
                return;
            };
            if Some(&place) == here.as_ref() {
                continue;
            }
            let holds = |s: &mm_session::Session| {
                s.path() == place.path.as_deref() && s.doc().find(&place.topic).is_some()
            };
            let tab = self.session.tabs().position(holds);
            if let Some(tab) = tab {
                if tab != self.session.tab_index() {
                    self.perform(crate::Action::ActivateTab(tab));
                }
                self.unfold_to(&place.topic);
                self.show_topic(&place.topic);
            } else {
                // 开着却没有这个主题，就是删掉了；文件关了就重新打开。
                let open = self
                    .session
                    .tabs()
                    .any(|s| s.path() == place.path.as_deref());
                match place.path {
                    Some(path) if !open && path.exists() => {
                        self.open_place(path, Some(place.topic));
                    }
                    _ => continue,
                }
            }
            if let Some(here) = here {
                let other = if back {
                    &mut self.trail.forward
                } else {
                    &mut self.trail.back
                };
                other.push(here);
            }
            return;
        }
    }

    pub(crate) fn open_organize(&mut self, what: Organize) {
        self.commit_edit();
        self.organize = Some(what);
    }

    pub(crate) fn open_branches(&mut self) {
        let saved = self.session.saved_branches();
        self.open_organize(Organize::Branches {
            name: String::new(),
            saved,
        });
    }

    pub(crate) fn open_formula(&mut self) {
        self.commit_edit();
        let Some(topic) = self.selected_topic() else {
            return;
        };
        self.organize = Some(Organize::Formula {
            topic: topic.id.clone(),
            epoch: self.epoch,
            text: formula::text_of(&topic.extra)
                .unwrap_or_default()
                .to_owned(),
            answer: None,
            all: None,
            picked: None,
            outside: None,
        });
    }

    /// 公式窗口开着时在画布上点了另一个主题：填进算式，不换选中。
    pub(crate) fn pick_for_formula(&mut self, id: &str) -> bool {
        let editable = self.editable();
        let doc = self.session.doc();
        let sheet = |id: &str| doc.sheet_of(doc.find(id)?);
        match &mut self.organize {
            Some(Organize::Formula { topic, picked, .. })
                if editable && topic != id && sheet(topic) == sheet(id) =>
            {
                *picked = Some((id.to_owned(), false));
                true
            }
            _ => false,
        }
    }

    /// 选中的一支拆成新导图：先选存到哪。
    pub(crate) fn split_map(&mut self) {
        self.commit_edit();
        let Some(topic) = self.selected_topic() else {
            return;
        };
        let id = topic.id.clone();
        let name = file_name(topic.title_str());
        let Some(path) = self.dialogs.save(&name, "xmind") else {
            return;
        };
        let args = json!({"topic": id, "path": path.display().to_string()});
        if let Some(out) = self.run("topic.splitToMap", args) {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            self.status = Some(message(
                "{} 个主题搬进了 {}，点主题上的链接图标打开",
                &[&out["topics"], &file],
            ));
        }
    }

    pub(crate) fn organize_window(&mut self, ctx: &egui::Context) {
        let Some(mut what) = self.organize.take() else {
            return;
        };
        let open = match &mut what {
            Organize::Bookmarks { renaming } => self.bookmarks(ctx, renaming),
            Organize::Branches { name, saved } => self.branches(ctx, name, saved),
            Organize::Duplicates {
                keep,
                report,
                loose,
            } => self.duplicates(ctx, keep, loose, report),
            Organize::Formula {
                topic,
                epoch,
                text,
                answer,
                all,
                picked,
                outside,
            } => {
                *epoch == self.epoch
                    && self.session.doc().find(topic).is_some()
                    && self.formula(ctx, topic, (text, picked, outside), answer, all)
            }
        };
        // 跳转、运行命令时可能又打开了别的，以新的为准。
        if open && self.organize.is_none() {
            self.organize = Some(what);
        }
    }

    pub(super) fn editable(&self) -> bool {
        matches!(self.session.access(), mm_format_xmind::Access::Editable)
    }

    fn go_topic(&mut self, topic: &str) {
        self.unfold_to(topic);
        self.jump_to(topic);
    }

    pub(super) fn bookmark_bar(&mut self, ui: &mut egui::Ui) {
        if !self.session.view().bookmark_bar {
            self.bookmark_cache = BookmarkCache::default();
            return;
        }
        let stamp = (self.epoch, self.session.doc().revision(), self.sheet);
        if self.bookmark_cache.stamp != Some(stamp) {
            self.bookmark_cache.stamp = Some(stamp);
            self.bookmark_cache.items = self
                .session
                .sheet_bookmarks(self.sheet)
                .iter()
                .filter_map(|item| {
                    let name = crate::listed_title(item["name"].as_str()?);
                    let short = if name.chars().nth(22).is_some() {
                        format!("{}…", name.chars().take(21).collect::<String>())
                    } else {
                        name.clone()
                    };
                    Some((item["topic"].as_str()?.to_owned(), short, name))
                })
                .collect();
        }
        let selected = self.selected_id();
        let editable = self.editable();
        let mut go = None;
        let mut step: Option<Step> = None;
        egui::Panel::top("bookmark_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("×").on_hover_text(tr("关闭")).clicked() {
                    step = Some(("bookmark.bar", json!({"enabled":false})));
                }
                if ui.button(tr("书签")).clicked() {
                    self.perform(crate::Action::Bookmarks);
                }
                ui.separator();
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (id, short, name) in &self.bookmark_cache.items {
                            let mut button = egui::Button::new(short.as_str())
                                .selected(selected.as_ref() == Some(id));
                            if editable {
                                button = button.sense(egui::Sense::click_and_drag());
                            }
                            let r = ui.add(button).on_hover_text(name);
                            if r.clicked() {
                                go = Some(id.clone());
                            }
                            if !editable {
                                continue;
                            }
                            if r.drag_started() {
                                r.dnd_set_drag_payload(DragMark(stamp, id.clone()));
                            }
                            if let Some(drag) = r.dnd_hover_payload::<DragMark>()
                                && drag.0 == stamp
                                && &drag.1 != id
                            {
                                let after = ui
                                    .input(|i| i.pointer.hover_pos())
                                    .is_some_and(|p| p.x >= r.rect.center().x);
                                let x = if after {
                                    r.rect.right() + 1.
                                } else {
                                    r.rect.left() - 1.
                                };
                                ui.painter().vline(
                                    x,
                                    r.rect.y_range(),
                                    egui::Stroke::new(2., ui.visuals().selection.bg_fill),
                                );
                                if r.dnd_release_payload::<DragMark>().is_some() {
                                    step = Some((
                                        "bookmark.move",
                                        json!({"topic":drag.1,"target":id,"after":after}),
                                    ));
                                }
                            }
                        }
                    });
            });
        });
        if let Some((id, args)) = step {
            self.run(id, args);
        }
        if let Some(id) = go {
            self.go_topic(&id);
        }
    }

    fn bookmarks(&mut self, ctx: &egui::Context, renaming: &mut Option<(String, String)>) -> bool {
        let list = self.session.bookmarks();
        let editable = self.editable();
        let selected = self.selected_id();
        let sheets = self.session.doc().sheets().len();
        let (mut step, mut go): (Option<Step>, Option<String>) = (None, None);
        let mut open = true;
        egui::Window::new(tr("书签"))
            .id(egui::Id::unique("bookmarks"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(342.0)
            .show(ctx, |ui| {
                let mut enabled = self.session.view().bookmark_bar;
                if ui.checkbox(&mut enabled, tr("常驻书签栏")).changed() {
                    step = Some(("bookmark.bar", json!({"enabled":enabled})));
                }
                let has_home = self.session.home_view(self.sheet).is_some();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(editable, egui::Button::new(tr("设为主页视图")))
                        .clicked()
                    {
                        step = Some(("bookmark.setHome", json!({})));
                    }
                    if ui
                        .add_enabled(has_home, egui::Button::new(tr("回到主页视图")))
                        .clicked()
                    {
                        step = Some(("bookmark.goHome", json!({})));
                    }
                    if has_home
                        && ui
                            .add_enabled(editable, egui::Button::new(tr("清除主页视图")))
                            .clicked()
                    {
                        step = Some(("bookmark.setHome", json!({"clear":true})));
                    }
                });
                ui.separator();
                if list.is_empty() {
                    ui.label(tr("还没有书签。选中常要回来看的主题，点下面的按钮加上"));
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for mark in &list {
                            let id = mark["topic"].as_str().unwrap_or_default();
                            let name =
                                crate::listed_title(mark["name"].as_str().unwrap_or_default());
                            if let Some((_, text)) = renaming.as_mut().filter(|(at, _)| at == id) {
                                let edit = ui.add(
                                    egui::TextEdit::singleline(text)
                                        .hint_text(tr("书签名字"))
                                        .desired_width(f32::INFINITY),
                                );
                                if edit.lost_focus() {
                                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        step = Some((
                                            "bookmark.set",
                                            json!({"topic": id, "on": true, "name": text}),
                                        ));
                                    }
                                    *renaming = None;
                                } else {
                                    edit.request_focus();
                                }
                                continue;
                            }
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_enabled_ui(editable, |ui| {
                                            if named_button(ui, "×", tr("去掉"), &name) {
                                                step = Some((
                                                    "bookmark.set",
                                                    json!({"topic": id, "on": false}),
                                                ));
                                            }
                                            if named_button(ui, tr("改名"), tr("改名"), &name) {
                                                *renaming = Some((id.to_owned(), name.clone()));
                                            }
                                        });
                                        let sheet = mark["sheet"].as_str().unwrap_or_default();
                                        if sheets > 1 && !sheet.is_empty() {
                                            ui.weak(sheet);
                                        }
                                        ui.with_layout(
                                            egui::Layout::top_down_justified(egui::Align::Min),
                                            |ui| {
                                                let on = selected.as_deref() == Some(id);
                                                let row =
                                                    egui::Button::selectable(on, &name).truncate();
                                                if ui.add(row).clicked() {
                                                    go = Some(id.to_owned());
                                                }
                                            },
                                        );
                                    },
                                );
                            });
                        }
                    });
                let marked = |id: &String| list.iter().any(|m| m["topic"] == json!(id));
                if let Some(id) = selected.as_ref().filter(|id| !marked(id))
                    && ui
                        .add_enabled(editable, egui::Button::new(tr("给选中的主题加书签")))
                        .clicked()
                {
                    step = Some(("bookmark.set", json!({"topic": id, "on": true})));
                }
            });
        if let Some((id, args)) = step {
            self.run(id, args);
            // 书签窗口默认在左上，打开书签栏后收起窗口，免得盖住新出现的按钮。
            if id == "bookmark.bar" && self.session.view().bookmark_bar {
                return false;
            }
        }
        if let Some(id) = go {
            self.go_topic(&id);
        }
        open
    }

    fn branches(
        &mut self,
        ctx: &egui::Context,
        name: &mut String,
        saved: &mut Vec<String>,
    ) -> bool {
        let editable = self.editable();
        let selected = self.selected_topic().map(|t| t.id.clone());
        let title = self
            .selected_topic()
            .map(|t| crate::listed_title(t.title_str()));
        let mut step: Option<Step> = None;
        let mut open = true;
        egui::Window::new(tr("常用分支"))
            .id(egui::Id::unique("branches"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(320.0)
            .show(ctx, |ui| {
                ui.label(tr("常用的一支存一次，以后在任何导图里点一下就加上"));
                theme::hairline(ui);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for branch in saved.iter() {
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if named_button(ui, "×", tr("删掉"), branch) {
                                            step = Some(("branch.remove", json!({"name": branch})));
                                        }
                                        ui.add_enabled_ui(editable && selected.is_some(), |ui| {
                                            if named_button(ui, tr("加进来"), tr("加进来"), branch)
                                            {
                                                step = Some((
                                                    "branch.insert",
                                                    json!({"topic": selected, "name": branch}),
                                                ));
                                            }
                                        });
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| ui.add(egui::Label::new(branch).truncate()),
                                        );
                                    },
                                );
                            });
                        }
                    });
                if !saved.is_empty() {
                    ui.weak(tr("加到选中的主题下面"));
                    theme::hairline(ui);
                }
                let Some(title) = &title else {
                    ui.label(tr("请先选择一个主题"));
                    return;
                };
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text(title)
                            .desired_width(180.0),
                    );
                    if ui.button(tr("把选中的这支存起来")).clicked() {
                        let mut args = json!({"topic": selected});
                        if !name.trim().is_empty() {
                            args["name"] = json!(name.trim());
                        }
                        step = Some(("branch.save", args));
                    }
                });
            });
        if let Some((id, args)) = step
            && self.run(id, args).is_some()
        {
            *saved = self.session.saved_branches();
            if id == "branch.save" {
                name.clear();
            }
        }
        open
    }

    fn duplicates(
        &mut self,
        ctx: &egui::Context,
        keep: &mut HashMap<String, String>,
        loose: &mut bool,
        report: &mut Option<(u64, u64, usize, Value)>,
    ) -> bool {
        let now = (self.epoch, self.session.doc().revision(), self.sheet);
        if report.as_ref().is_none_or(|r| (r.0, r.1, r.2) != now) {
            let args = json!({"sheet": self.sheet,"loose":*loose});
            let args = args.as_object().cloned().unwrap_or_default();
            let found = self.session.run("tools.duplicates", &args);
            *report = Some((now.0, now.1, now.2, found.unwrap_or_default()));
        }

        let editable = self.editable();
        let (mut step, mut go): (Option<Step>, Option<String>) = (None, None);
        let mut open = true;
        egui::Window::new(tr("重复的主题"))
            .id(egui::Id::unique("duplicates"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(400.0)
            .show(ctx, |ui| {
                if ui
                    .checkbox(loose, tr("宽松匹配（忽略标点和符号）"))
                    .changed()
                {
                    *report = None;
                    keep.clear();
                    ctx.request_repaint();
                    return;
                }
                let groups = report.as_ref().and_then(|r| r.3["groups"].as_array());
                let Some(groups) = groups.filter(|g| !g.is_empty()) else {
                    ui.label(tr("这张画布上没有标题一样的主题"));
                    return;
                };
                ui.label(tr("选留下哪个，别的并进来：下级、标签、标记和联系都会带上"));
                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, group) in groups.iter().enumerate() {
                            let topics = group["topics"].as_array().map(Vec::as_slice);
                            let topics = topics.unwrap_or_default();
                            let title = group["title"].as_str().unwrap_or_default();
                            let title = crate::listed_title(title);
                            let id_at = |i: usize| topics.get(i).and_then(|t| t["topic"].as_str());
                            let chosen = keep
                                .get(&title)
                                .filter(|k| topics.iter().any(|t| t["topic"] == json!(k)))
                                .cloned()
                                .or_else(|| id_at(0).map(str::to_owned))
                                .unwrap_or_default();
                            theme::hairline(ui);
                            ui.push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(&title);
                                    ui.weak(topics.len().to_string());
                                    ui.add_enabled_ui(editable, |ui| {
                                        if named_button(ui, tr("并成一个"), tr("并成一个"), &title)
                                        {
                                            let others: Vec<&Value> = topics
                                                .iter()
                                                .map(|t| &t["topic"])
                                                .filter(|t| **t != json!(chosen))
                                                .collect();
                                            step = Some((
                                                "topic.merge",
                                                json!({"topic": chosen, "others": others}),
                                            ));
                                        }
                                    });
                                });
                                for topic in topics {
                                    let id = topic["topic"].as_str().unwrap_or_default();
                                    let under = topic["under"].as_str().map_or_else(
                                        || tr("中心主题").to_owned(),
                                        |u| message("在「{}」下面", &[&crate::listed_title(u)]),
                                    );
                                    let under = if *loose {
                                        format!(
                                            "{} · {under}",
                                            topic["title"].as_str().unwrap_or_default()
                                        )
                                    } else {
                                        under
                                    };
                                    let under = match topic["children"].as_u64() {
                                        Some(n) if n > 0 => {
                                            format!("{under} · {}", message("{} 个子主题", &[&n]))
                                        }
                                        _ => under,
                                    };
                                    if ui.radio(chosen == id, under).clicked() {
                                        keep.insert(title.clone(), id.to_owned());
                                        go = Some(id.to_owned());
                                    }
                                }
                            });
                        }
                    });
            });
        if let Some((id, args)) = step
            && let Some(out) = self.run(id, args)
            && let Some(n) = out["keptAsChild"].as_u64().filter(|n| *n > 0)
        {
            self.status = Some(message("有 {} 个内容不一样，没有硬合，放在它下面了", &[&n]));
        }
        if let Some(id) = go {
            self.go_topic(&id);
        }
        open
    }

    fn formula(
        &mut self,
        ctx: &egui::Context,
        topic: &str,
        (text, picked, outside): (
            &mut String,
            &mut Option<(String, bool)>,
            &mut Option<Outside>,
        ),
        answer: &mut Option<Result<String, String>>,
        all: &mut Option<(u64, Value)>,
    ) -> bool {
        let editable = self.editable();
        let revision = self.session.doc().revision();
        if all.as_ref().is_none_or(|(at, _)| *at != revision) {
            let sheet = self
                .session
                .doc()
                .find(topic)
                .and_then(|k| self.session.doc().sheet_of(k));
            let args = json!({"sheet": sheet.unwrap_or(self.sheet)});
            let args = args.as_object().cloned().unwrap_or_default();
            let found = self.session.run("formula.list", &args).unwrap_or_default();
            *all = Some((revision, found));
        }
        let doc = self.session.doc();
        let Some(key) = doc.find(topic) else {
            return false;
        };
        let heading =
            crate::listed_title(doc.topic(key).map(|t| t.title_str()).unwrap_or_default());
        let has = doc
            .topic(key)
            .is_some_and(|t| formula::text_of(&t.extra).is_some());
        // 离得近又带数的主题，点一下就写进算式：先是自己的下级，再是同级。
        let children = |k| doc.topic(k).map_or(&[][..], |t| t.children());
        let around = doc
            .topic(key)
            .and_then(|t| t.parent())
            .map_or(&[][..], children);
        let mut names: Vec<&str> = Vec::new();
        for k in children(key).iter().chain(around).filter(|k| **k != key) {
            let Some(t) = doc.topic(*k) else {
                continue;
            };
            let (name, number) = formula::read_title(t.title_str());
            let name = formula::alias_of(&t.extra).unwrap_or(name);
            let useful = number.is_some()
                || formula::text_of(&t.extra).is_some()
                || formula::alias_of(&t.extra).is_some();
            if useful && !name.is_empty() && !name.contains([']', '】']) && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names.truncate(16);
        let field_id = egui::Id::unique("formula-text");
        // 刚点中的主题写成引用；它有属性的话，接着列出来给人挑。
        let mut own: Vec<String> = Vec::new();
        if let Some((id, placed)) = picked {
            let reference = doc.find(id).and_then(|k| {
                let t = doc.topic(k)?;
                own.extend(fields::list(&t.extra).map(|(name, _)| name.to_owned()));
                let root = doc.sheets().get(doc.sheet_of(k)?)?.root;
                let name = formula::read_title(t.title_str()).0;
                let name = formula::alias_of(&t.extra).unwrap_or(name);
                (formula::named(doc, root, key, name) == Some(k)).then(|| format!("[{name}]"))
            });
            match reference {
                Some(piece) => {
                    if !std::mem::replace(placed, true) {
                        type_in(ctx, field_id, text, &piece);
                        *answer = None;
                    }
                }
                None => {
                    *picked = None;
                    self.status = Some(
                        tr("这个主题重名或没有名字，先在「自定义属性」里给它起个公式别名").into(),
                    );
                }
            }
        }
        let (mut save, mut go) = (None, None);
        let (mut browse, mut refer) = (false, None);
        let mut open = true;
        egui::Window::new(tr("公式"))
            .id(egui::Id::unique("formula"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .default_width(400.0)
            .show(ctx, |ui| {
                ui.strong(&heading);
                let edit = ui.add_enabled(
                    editable,
                    egui::TextEdit::singleline(text)
                        .id(field_id)
                        .hint_text(tr("例如：[单价] * [数量]"))
                        .desired_width(f32::INFINITY),
                );
                if edit.changed() {
                    *answer = None;
                }
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let mut insert = |ui: &mut egui::Ui, label: &str, piece: &str| {
                    if ui.small_button(label).clicked() {
                        type_in(ui.ctx(), field_id, text, piece);
                        *answer = None;
                    }
                };
                ui.add_enabled_ui(editable, |ui| {
                    if !own.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(tr("取它的属性"));
                            for name in &own {
                                let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_');
                                let piece = if plain {
                                    format!("@{name}")
                                } else {
                                    format!("@[{name}]")
                                };
                                insert(ui, &format!("@{name}"), &piece);
                            }
                        });
                    }
                    if !names.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for name in &names {
                                insert(ui, name, &format!("[{name}]"));
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (label, piece) in [
                            (tr("子主题合计"), "sum()"),
                            (tr("平均"), "avg()"),
                            (tr("最大"), "max()"),
                            (tr("最小"), "min()"),
                            (tr("个数"), "count()"),
                            (tr("花费"), "cost"),
                            (tr("工时"), "hours"),
                        ] {
                            insert(ui, label, piece);
                        }
                        for sign in ["+", "-", "*", "/", "(", ")"] {
                            insert(ui, sign, &format!(" {sign} "));
                        }
                    });
                });
                ui.weak(tr(
                    "主题标题写成「单价：12」，算式里就能用 [单价]。数变了，得数跟着变",
                ));
                ui.weak(tr("在画布上点别的主题，就把它填进算式"));
                if let Some(found) = outside {
                    found.show(ui, &mut refer);
                } else if editable && ui.button(tr("引用别的导图里的数…")).clicked() {
                    browse = true;
                }
                match answer {
                    Some(Ok(value)) => {
                        ui.strong(format!("= {value}"));
                    }
                    Some(Err(why)) => {
                        ui.colored_label(ui.visuals().error_fg_color, &*why);
                    }
                    None => {}
                }
                ui.horizontal(|ui| {
                    let ready = editable && !text.trim().is_empty();
                    if ui
                        .add_enabled(ready, egui::Button::new(tr("算出来")))
                        .clicked()
                        || (entered && ready)
                    {
                        save = Some(text.clone());
                    }
                    if has
                        && ui
                            .add_enabled(editable, egui::Button::new(tr("去掉公式")))
                            .clicked()
                    {
                        text.clear();
                        save = Some(String::new());
                    }
                });
                let rows = all.as_ref().and_then(|(_, a)| a["formulas"].as_array());
                let others = rows
                    .into_iter()
                    .flatten()
                    .filter(|f| f["topic"].as_str() != Some(topic));
                let mut others = others.peekable();
                if others.peek().is_none() {
                    return;
                }
                theme::hairline(ui);
                theme::section_title(ui, tr("这张画布上别的公式"));
                egui::ScrollArea::vertical()
                    .max_height(140.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for f in others {
                            let title =
                                crate::listed_title(f["title"].as_str().unwrap_or_default());
                            let value = f["value"].as_f64().map_or_else(
                                || {
                                    f["value"]
                                        .as_str()
                                        .map_or_else(|| "= ?".to_owned(), |v| format!("= {v}"))
                                },
                                |v| format!("= {}", mm_layout::numbers::plain(v)),
                            );
                            let row = egui::Button::selectable(false, format!("{title}  {value}"));
                            let row = ui.add(row.truncate());
                            let row = row.on_hover_text(f["expr"].as_str().unwrap_or_default());
                            if row.clicked() {
                                go = f["topic"].as_str().map(str::to_owned);
                            }
                        }
                    });
            });
        if browse && let Some(path) = self.dialogs.open_file("Xmind", &["xmind"]) {
            let path = path.display().to_string();
            let found = self.run("formula.outsideNames", json!({"path": path}));
            *outside = found.map(|names| Outside {
                path,
                names,
                find: String::new(),
            });
        }
        if let Some((path, name)) = refer
            && let Some(done) = self.run(
                "formula.outside",
                json!({"path": path, "name": name, "sheet": self.sheet}),
            )
        {
            type_in(
                ctx,
                field_id,
                text,
                done["reference"].as_str().unwrap_or_default(),
            );
            *answer = None;
            *outside = None;
        }
        if let Some(expr) = save {
            let args = json!({"topic": topic, "expr": expr});
            let args = args.as_object().cloned().unwrap_or_default();
            *answer = match self.session.run("formula.set", &args) {
                Ok(out) => out["value"]
                    .as_f64()
                    .map(|v| Ok(mm_layout::numbers::plain(v)))
                    .or_else(|| out["value"].as_str().map(|d| Ok(d.to_owned())))
                    .or_else(|| {
                        let why = out["problem"].as_str()?;
                        Some(Err(i18n::explain(why)))
                    }),
                Err(error) => Some(Err(i18n::explain(&error.to_string()))),
            };
        }
        if let Some(id) = go {
            self.go_topic(&id);
            self.open_formula();
        }
        open
    }
}

/// 把一段字放到光标处，选中的字换掉；没点过输入框时放在最后。
fn type_in(ctx: &egui::Context, id: egui::Id, text: &mut String, piece: &str) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let count = text.chars().count();
    let range = state.cursor.char_range().map(|r| r.as_sorted_char_range());
    let (start, end) = range.map_or((count, count), |r| {
        (r.start.0.min(count), r.end.0.min(count))
    });
    let mut next: String = text.chars().take(start).collect();
    next.push_str(piece);
    next.extend(text.chars().skip(end));
    *text = next;
    let at = egui::text::CCursor::new(start + piece.chars().count());
    let after = egui::text::CCursorRange::one(at);
    state.cursor.set_char_range(Some(after));
    state.store(ctx, id);
}

/// 标题当文件名：换掉各系统都不让用的字符。
fn file_name(title: &str) -> String {
    let bad = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    crate::listed_title(title)
        .chars()
        .map(|c| if bad(c) { ' ' } else { c })
        .take(60)
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_owned()
}

/// 一行里的小按钮。读屏时带上这一行的名字，才分得清是哪一个。
pub(crate) fn named_button(ui: &mut egui::Ui, label: &str, what: &str, whose: &str) -> bool {
    let button = ui.button(label);
    let enabled = ui.is_enabled();
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{whose} · {what}"))
    });
    button.clicked()
}
