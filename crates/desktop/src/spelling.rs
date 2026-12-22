//! 输入框里的拼写检查：拼错的词下面画红线，点右键给建议。
//!
//! 每个词只问一次系统词典，结果记在内存里；光标正停在上面的词先不查，免得边打边闪。

use crate::App;
use crate::i18n::{message, tr};
use eframe::egui::{self, Color32, FontId, Galley};
use mm_session::Session;
use mm_session::spelling::words;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

struct Menu {
    range: Range<usize>,
    word: String,
    suggestions: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Spelling {
    known: HashMap<String, bool>,
    learned: HashSet<String>,
    /// 这台电脑没有词典，问过一次就不再问。
    missing: bool,
    menu: Option<Menu>,
    /// 「检查拼写」窗口，关着时为空。
    pub(crate) window: Option<Window>,
}

/// 整张画布的检查结果。文档一变就重查。
#[derive(Default)]
pub(crate) struct Window {
    stamp: Option<(u64, u64, usize)>,
    result: Value,
    /// 点开过的词的建议，免得每帧都问词典。
    suggestions: HashMap<String, Vec<String>>,
}

/// 右键菜单里选了什么。
pub(crate) enum Picked {
    /// 把这一段换成这个词。
    Replace(Range<usize>, String),
    Learn(String),
}

impl Spelling {
    /// 开始编辑时取一次学过的词。
    pub(crate) fn refresh(&mut self, session: &Session) {
        self.learned = session.learned_words().into_iter().collect();
    }

    /// 文字里拼错的位置（字节）。
    pub(crate) fn wrong(
        &mut self,
        session: &Session,
        text: &str,
        caret: Option<usize>,
    ) -> Vec<Range<usize>> {
        if self.missing || !session.checks_spelling() || text.len() > 20_000 {
            return Vec::new();
        }
        let caret = caret.map(|c| {
            text.char_indices()
                .nth(c)
                .map_or(text.len(), |(byte, _)| byte)
        });
        let found: Vec<_> = words(text)
            .into_iter()
            .filter(|(range, _)| caret.is_none_or(|c| c < range.start || c > range.end))
            .collect();
        let new: Vec<&str> = found
            .iter()
            .map(|(_, w)| *w)
            .filter(|w| !self.known.contains_key(*w))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if !new.is_empty() {
            match (session.speller().check)(&new) {
                Some(answers) => self
                    .known
                    .extend(new.iter().map(|w| (*w).to_owned()).zip(answers)),
                None => {
                    self.missing = true;
                    return Vec::new();
                }
            }
        }
        found
            .into_iter()
            .filter(|(_, w)| self.known.get(*w) == Some(&false))
            .filter(|(_, w)| !self.learned.contains(&w.to_lowercase().replace('’', "'")))
            .map(|(range, _)| range)
            .collect()
    }

    /// 右键菜单。`galley` 和 `origin` 是输入框这一帧排好的文字和它的左上角。
    pub(crate) fn menu(
        &mut self,
        session: &Session,
        response: &egui::Response,
        text: &str,
        galley: Option<&Arc<Galley>>,
        origin: egui::Pos2,
    ) -> Option<Picked> {
        if response.secondary_clicked() {
            // 点右键会把光标带到这个词上，这时也要查它。
            let wrong = self.wrong(session, text, None);
            self.menu = response
                .interact_pointer_pos()
                .zip(galley)
                .and_then(|(at, galley)| {
                    let index = galley.cursor_from_pos(at - origin).index.0;
                    let byte = text
                        .char_indices()
                        .nth(index)
                        .map_or(text.len(), |(b, _)| b);
                    let range = wrong.iter().find(|r| r.start <= byte && byte <= r.end)?;
                    let word = text.get(range.clone())?.to_owned();
                    Some(Menu {
                        range: range.clone(),
                        suggestions: (session.speller().suggest)(&word),
                        word,
                    })
                });
        }
        let menu = self.menu.as_ref()?;
        let mut picked = None;
        let shown = response.context_menu(|ui| {
            if menu.suggestions.is_empty() {
                ui.weak(tr("没有建议"));
            }
            for word in &menu.suggestions {
                if ui.button(word).clicked() {
                    picked = Some(Picked::Replace(menu.range.clone(), word.clone()));
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button(message("记住「{}」，不再提醒", &[&menu.word]))
                .clicked()
            {
                picked = Some(Picked::Learn(menu.word.clone()));
                ui.close();
            }
        });
        if shown.is_none() || picked.is_some() {
            self.menu = None;
        }
        picked
    }

    /// 菜单开着时输入框会失去焦点，这不算编辑结束。
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// 执行「记住」。返回要换掉的一段。
    pub(crate) fn apply(
        &mut self,
        session: &mut Session,
        picked: Picked,
    ) -> Option<(Range<usize>, String)> {
        match picked {
            Picked::Replace(range, word) => Some((range, word)),
            Picked::Learn(word) => {
                let args = json!({"word": word});
                let args = args.as_object().cloned().unwrap_or_default();
                if session.run("edit.learnWord", &args).is_ok() {
                    self.refresh(session);
                }
                None
            }
        }
    }
}

/// 这些位置是不是还对得上这段文字。
pub(crate) fn fits(text: &str, wrong: &[Range<usize>]) -> bool {
    wrong.iter().all(|r| text.get(r.clone()).is_some())
}

/// 和输入框默认的排法一样，只是给拼错的词加红色下划线。
pub(crate) fn job(
    text: &str,
    wrong: &[Range<usize>],
    font: &FontId,
    color: Color32,
    width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font.clone(), color, width);
    if wrong.is_empty() {
        return job;
    }
    job.sections.clear();
    job.text.clear();
    let plain = egui::TextFormat::simple(font.clone(), color);
    let marked = egui::TextFormat {
        underline: egui::Stroke::new(
            (font.size / 12.0).max(1.0),
            Color32::from_rgb(0xE0, 0x3A, 0x3A),
        ),
        ..plain.clone()
    };
    let mut at = 0;
    for range in wrong {
        job.append(&text[at..range.start], 0.0, plain.clone());
        job.append(&text[range.clone()], 0.0, marked.clone());
        at = range.end;
    }
    job.append(&text[at..], 0.0, plain);
    job
}

impl App {
    /// 列出整张画布拼错的词，逐个改正或记住。
    pub(crate) fn spelling_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.spelling.window.take() else {
            return;
        };
        let stamp = Some((self.epoch, self.session.doc().revision(), self.sheet));
        if window.stamp != stamp {
            let args = json!({"sheet": self.sheet});
            window.result = self.run("edit.spellCheck", args).unwrap_or_default();
            window.stamp = stamp;
        }
        let editable = matches!(self.session.access(), mm_format_xmind::Access::Editable);
        let speller = self.session.speller();
        let hits = window.result["misspelled"].as_array();
        let mut open = true;
        let mut step = None;
        let mut reveal = None;
        egui::Window::new(tr("检查拼写"))
            .open(&mut open)
            .default_size([380.0, 320.0])
            .show(ctx, |ui| {
                if window.result["available"] == false {
                    ui.label(tr("这台电脑没有可用的拼写词典"));
                    return;
                }
                let hits = hits.map(Vec::as_slice).unwrap_or_default();
                if hits.is_empty() {
                    ui.label(tr("没有发现拼错的词"));
                    return;
                }
                let row = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                    ui,
                    row,
                    hits.len(),
                    |ui, rows| {
                        for (i, hit) in hits.iter().enumerate().take(rows.end).skip(rows.start) {
                            let word = hit["word"].as_str().unwrap_or_default();
                            let topic = hit["topic"].as_str().unwrap_or_default();
                            let title = hit["in"] == "title";
                            ui.push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.link(word).clicked() {
                                        reveal = Some(topic.to_owned());
                                    }
                                    if !title {
                                        ui.weak(tr("在笔记里"));
                                    }
                                    if title && editable {
                                        ui.menu_button(tr("改成"), |ui| {
                                            let list = window
                                                .suggestions
                                                .entry(word.to_owned())
                                                .or_insert_with(|| (speller.suggest)(word));
                                            if list.is_empty() {
                                                ui.weak(tr("没有建议"));
                                            }
                                            for with in list.iter() {
                                                if ui.button(with).clicked() {
                                                    step = Some((
                                                        "edit.fixSpelling",
                                                        json!({"topic": topic, "word": word, "with": with}),
                                                    ));
                                                }
                                            }
                                        });
                                    }
                                    if ui.button(tr("记住这个词")).clicked() {
                                        step = Some(("edit.learnWord", json!({"word": word})));
                                    }
                                });
                            });
                        }
                    },
                );
            });
        if let Some(topic) = reveal {
            self.select_one(Some(topic.clone()));
            self.reveal = Some(topic);
        }
        if let Some((command, args)) = step {
            self.run(command, args);
            // 记住一个词不改文档，也要重查。
            window.stamp = None;
            self.spelling.refresh(&self.session);
        }
        if open {
            self.spelling.window = Some(window);
        }
    }
}
