//! 程序运行时查看打开的导图。使用系统窗口提醒，不开后台服务。
use crate::{
    Action, App,
    i18n::{message, tr},
};
use eframe::egui;
use mm_session::Session;
use serde_json::json;
use std::{collections::HashSet, time::Duration};

#[derive(Default)]
pub(crate) struct Alarms {
    pub open: bool,
    delay: u32,
    stamp: Vec<(usize, u64)>,
    next: Option<u64>,
    seen: HashSet<(String, String, u64)>,
    epoch: u64,
}

impl App {
    pub(crate) fn show_alarms(&mut self, ctx: &egui::Context) {
        let now = Session::reminder_time();
        let state = &mut self.alarms;
        if !state.open
            && self.epoch == state.epoch
            && state.next.is_none_or(|t| now < t)
            && self
                .session
                .tabs()
                .enumerate()
                .map(|(i, t)| (i, t.doc().revision()))
                .eq(state.stamp.iter().copied())
        {
            if let Some(at) = state.next {
                ctx.request_repaint_after(Duration::from_millis((at - now).min(60000)));
            }
            return;
        }
        state.stamp = self
            .session
            .tabs()
            .enumerate()
            .map(|(i, t)| (i, t.doc().revision()))
            .collect();
        state.epoch = self.epoch;
        state.next = None;
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        let mut announce = false;
        for (tab, s) in self.session.tabs().enumerate() {
            let path = s
                .path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| format!("#{tab}"));
            for (id, title, at) in s.reminders() {
                if at <= now {
                    let key = (path.clone(), id.clone(), at);
                    announce |= !state.seen.contains(&key);
                    seen.insert(key);
                } else {
                    state.next = Some(state.next.map_or(at, |old| old.min(at)));
                }
                rows.push((tab, id, title, at));
            }
        }
        state.seen = seen;
        if let Some(at) = state.next {
            ctx.request_repaint_after(Duration::from_millis((at - now).min(60000)));
        }
        if announce {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
            state.open = true;
        }
        if !state.open {
            return;
        }
        let mut state = std::mem::take(&mut self.alarms);
        let current = self.session.tab_index();
        let mut go = None;
        let mut change = None;
        let mut open = true;
        rows.sort_by_key(|r| r.3);
        egui::Window::new(tr("主题提醒"))
            .id(egui::Id::unique("topic-alerts"))
            .default_width(385.)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.weak(tr("打开导图时提醒。错过的提醒会保留到移除。"));
                if let Some(id) = self.selected_id()
                    && self.editable()
                {
                    if state.delay == 0 {
                        state.delay = 10;
                    }
                    if let Some(t) = self.selected_topic() {
                        ui.add(egui::Label::new(crate::listed_title(t.title_str())).truncate());
                    }
                    ui.horizontal_wrapped(|ui| {
                        let delay = ui.label(tr("延迟分钟数"));
                        ui.add(egui::DragValue::new(&mut state.delay).range(1..=525600))
                            .labelled_by(delay.id);
                        if ui.button(tr("分钟后提醒")).clicked() {
                            change = Some(json!({"topic":id,"minutes":state.delay}));
                        }
                    });
                }
                ui.separator();
                if rows.is_empty() {
                    ui.weak(tr("没有匹配结果"));
                }
                egui::ScrollArea::vertical()
                    .max_height(350.)
                    .show(ui, |ui| {
                        for (tab, id, title, at) in &rows {
                            ui.push_id((tab, id), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if *at <= now {
                                        ui.colored_label(
                                            ui.visuals().warn_fg_color,
                                            tr("已到提醒时间"),
                                        );
                                    } else {
                                        ui.weak(message(
                                            "剩余分钟数 {}",
                                            &[&(at - now).div_ceil(60000)],
                                        ));
                                    }
                                    if ui.button(crate::listed_title(title)).clicked() {
                                        go = Some((*tab, id.clone()));
                                    }
                                    if *tab == current
                                        && self.editable()
                                        && ui.button(tr("移除")).clicked()
                                    {
                                        change = Some(json!({"topic":id,"clear":true}));
                                    }
                                });
                            });
                        }
                    });
            });
        state.open = open;
        self.alarms = state;
        if let Some(args) = change {
            self.run("task.reminder", args);
        }
        if let Some((tab, id)) = go {
            if tab != current {
                self.perform(Action::ActivateTab(tab));
            }
            if self.session.tab_index() == tab {
                self.unfold_to(&id);
                self.jump_to(&id);
            }
        }
    }
}
