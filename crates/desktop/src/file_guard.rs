//! 守着用户的文件：停手后自动存回原文件；原文件在别处被改了马上提醒。
//!
//! 看文件有没有变放在后台线程，只比大小和修改时间，有动静才叫醒窗口，平时不占用界面。

use crate::App;
use crate::i18n::{self, message, tr};
use eframe::egui;
use mm_session::DiskState;
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};

/// 停手这么久就存。
const QUIET: f64 = 3.0;
/// 大图写一次要久一点，多等一会儿。
const QUIET_LARGE: f64 = 15.0;
const LARGE: usize = 20_000;
const LOOK_EVERY: Duration = Duration::from_millis(1500);

type Stamp = Option<(SystemTime, u64)>;

struct Watch {
    paths: Vec<PathBuf>,
    ask: Sender<Vec<PathBuf>>,
    changed: Receiver<PathBuf>,
}

#[derive(Default)]
pub(crate) struct FileGuard {
    /// 上次看到的待存内容，和从什么时候起没再变。
    waiting: Option<(Vec<(usize, u64)>, f64)>,
    /// 这份内容存失败过，改动之前不再反复试。
    gave_up: Option<Vec<(usize, u64)>>,
    watch: Option<Watch>,
    /// 后台说有动静、还没跟用户说清楚的文件。
    suspects: HashSet<PathBuf>,
    /// 正在显示的提醒：哪份文件，怎么了。
    notice: Option<(PathBuf, DiskState)>,
    ask_auto_save: bool,
}

fn stamp(path: &PathBuf) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// 后台循环。窗口关掉、发送端没了就结束。
fn look(asked: &Receiver<Vec<PathBuf>>, found: &Sender<PathBuf>, wake: &egui::Context) {
    // 每份文件记住上次的样子；「不见了」要连着看到两次才算，换文件的那一瞬间不算。
    let mut known: Vec<(PathBuf, Stamp, bool)> = Vec::new();
    loop {
        match asked.recv_timeout(LOOK_EVERY) {
            Ok(paths) => {
                known = paths
                    .into_iter()
                    .map(|p| match known.iter().position(|k| k.0 == p) {
                        Some(i) => known[i].clone(),
                        None => {
                            let now = stamp(&p);
                            (p, now, false)
                        }
                    })
                    .collect();
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        for (path, last, missing) in &mut known {
            let now = stamp(path);
            if now == *last {
                *missing = false;
                continue;
            }
            if now.is_none() && !*missing {
                *missing = true;
                continue;
            }
            *last = now;
            *missing = false;
            if found.send(path.clone()).is_err() {
                return;
            }
            wake.request_repaint();
        }
    }
}

impl App {
    /// 每帧调用一次。
    pub(crate) fn guard_files(&mut self, ctx: &egui::Context) {
        self.watch_files(ctx);
        self.auto_save(ctx);
    }

    fn busy(&self) -> bool {
        self.editing.is_some()
            || self.rename.is_some()
            || self.note_draft.is_some()
            || self.relationship_draft.is_some()
            || self.drag.is_some()
            || self.pending.is_some()
    }

    fn auto_save(&mut self, ctx: &egui::Context) {
        if !self.session.auto_save() {
            self.guard.waiting = None;
            return;
        }
        let key = self.session.auto_save_key();
        if key.is_empty() || self.guard.gave_up.as_ref() == Some(&key) {
            self.guard.waiting = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let since = match &self.guard.waiting {
            Some((last, since)) if *last == key && !self.busy() => *since,
            _ => {
                self.guard.waiting = Some((key, now));
                now
            }
        };
        let quiet = if self.session.doc().live_count() > LARGE {
            QUIET_LARGE
        } else {
            QUIET
        };
        let left = quiet - (now - since);
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        } else {
            self.auto_save_now();
        }
    }

    /// 立刻把能自动存的都存掉。退出、关标签页之前也会调用，省得再问一遍。
    pub(crate) fn auto_save_now(&mut self) {
        if !self.session.auto_save() || self.session.auto_save_key().is_empty() {
            return;
        }
        self.guard.waiting = None;
        let done = self.session.auto_save_now();
        self.guard.gave_up = None;
        for (path, error) in &done.failed {
            self.guard.suspects.insert(path.clone());
            self.guard.gave_up = Some(self.session.auto_save_key());
            self.status = Some(message(
                "没能自动保存：{e}",
                &[&i18n::explain(&error.to_string())],
            ));
        }
        if done.failed.is_empty() && done.saved > 0 {
            self.status = Some(tr("已自动保存").into());
        }
    }

    fn watch_files(&mut self, ctx: &egui::Context) {
        let mut paths: Vec<PathBuf> = self
            .session
            .tabs()
            .filter_map(|t| t.path().map(PathBuf::from))
            .collect();
        paths.sort_unstable();
        paths.dedup();
        if self.guard.watch.is_none() && !paths.is_empty() {
            let (ask, asked) = channel();
            let (found, changed) = channel();
            let wake = ctx.clone();
            std::thread::spawn(move || look(&asked, &found, &wake));
            self.guard.watch = Some(Watch {
                paths: Vec::new(),
                ask,
                changed,
            });
        }
        let Some(watch) = &mut self.guard.watch else {
            return;
        };
        if watch.paths != paths {
            let _ = watch.ask.send(paths.clone());
            watch.paths = paths;
        }
        self.guard.suspects.extend(watch.changed.try_iter());
        self.guard
            .suspects
            .retain(|p| watch.paths.binary_search(p).is_ok());

        let Some(path) = self.session.path().map(PathBuf::from) else {
            self.guard.notice = None;
            return;
        };
        if self.guard.notice.as_ref().is_some_and(|(p, _)| *p != path) {
            // 换到别的标签页了，回来时再提醒。
            if let Some((p, _)) = self.guard.notice.take() {
                self.guard.suspects.insert(p);
            }
        }
        if self.guard.suspects.remove(&path) {
            // 自己保存也会让文件变，内容对得上就不出声。
            let state = self
                .session
                .run("file.diskState", &mm_session::commands::Args::new())
                .ok()
                .and_then(|v| DiskState::parse(v["state"].as_str()?));
            self.guard.notice = state
                .filter(|state| *state != DiskState::Same)
                .map(|state| (path, state));
        }
    }

    /// 第一次手动保存成功后，问一次要不要以后自动保存。
    pub(crate) fn offer_auto_save(&mut self) {
        self.guard.ask_auto_save = self.session.auto_save_unasked();
    }

    pub(crate) fn auto_save_offer(&mut self, ui: &mut egui::Ui) {
        if !self.guard.ask_auto_save {
            return;
        }
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.label(tr("以后要自动保存吗？停手几秒就存回这份文件。"));
            ui.horizontal(|ui| {
                for (label, enabled) in [("自动保存", true), ("我自己存", false)] {
                    if ui.button(tr(label)).clicked() {
                        self.run("pref.autoSave", json!({"enabled": enabled}));
                        self.guard.ask_auto_save = false;
                    }
                }
            });
        });
    }

    pub(crate) fn changed_file_notice(&mut self, ui: &mut egui::Ui) {
        let Some((path, state)) = self.guard.notice.clone() else {
            return;
        };
        let dirty = self.session.is_dirty();
        let mut close = false;
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(360.0);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.label(match (state, dirty) {
                (DiskState::Missing, _) => {
                    message("「{}」不在原来的位置了，可能被移走或删除。", &[&name])
                }
                (_, false) => message("「{}」在别处被改过了。", &[&name]),
                (_, true) => message(
                    "「{}」在别处被改过了，你这边也有没保存的修改。可以把你的修改另存一份。",
                    &[&name],
                ),
            });
            ui.horizontal_wrapped(|ui| {
                if state == DiskState::Changed {
                    let label = if dirty {
                        "放弃我的修改，重新载入"
                    } else {
                        "重新载入"
                    };
                    if ui.button(tr(label)).clicked() {
                        self.reload_file();
                        close = true;
                    }
                }
                if (dirty || state == DiskState::Missing) && ui.button(tr("另存为…")).clicked()
                {
                    close = self.save_as();
                }
                close |= ui.button(tr("先不管")).clicked();
            });
        });
        if close {
            self.guard.notice = None;
        }
    }

    /// 重新载入，留在原来的画布和主题上。
    pub(crate) fn reload_file(&mut self) {
        self.commit_edit();
        self.remember_view();
        let sheet = self
            .session
            .doc()
            .sheets()
            .get(self.sheet)
            .map(|s| s.id.clone());
        let selected = self.selected_id();
        if self
            .run("file.reload", json!({"discardChanges": true}))
            .is_none()
        {
            return;
        }
        self.document_replaced();
        if let Some(index) =
            sheet.and_then(|id| self.session.doc().sheets().iter().position(|s| s.id == id))
        {
            self.switch_sheet(index);
        }
        if let Some(id) = selected.filter(|id| self.session.doc().find(id).is_some()) {
            self.select_one(Some(id));
        }
        self.status = Some(tr("已重新载入").into());
    }
}
