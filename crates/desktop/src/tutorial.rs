//! 分步教程：一步一句话，在自己的导图里动手做，做对了自动进到下一步。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::json;
use std::collections::HashMap;

/// 每一步要做什么。
const STEPS: &[&str] = &[
    "点一下中心主题，再按 Tab，加一个子主题",
    "选中刚加的主题，按空格改成你想写的字，再按回车",
    "按回车，在它旁边再加一个同级主题",
    "按住一个主题，拖到另一个主题上松手，它就换了上级",
    "选中一个主题，在右边的「标记」里挑一个图标",
    "点主题旁边的圆点，把它的下级收起来",
    "在「文件」菜单里点「保存」，选个地方存好",
];

/// 导图某一刻的样子，和现在的比一比就知道做了什么。
#[derive(Default, PartialEq)]
struct Shape {
    titles: HashMap<String, String>,
    parents: HashMap<String, String>,
    markers: usize,
    folded: usize,
}

#[derive(Default)]
pub(crate) struct Tutorial {
    step: usize,
    /// 这一步开始时的样子，和看过的文档版本。
    before: Option<(u64, Shape)>,
    seen: u64,
}

impl App {
    fn shape(&self) -> Shape {
        let mut shape = Shape::default();
        let doc = self.session.doc();
        for key in doc.sheets().iter().flat_map(|s| doc.walk(s.root)) {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            let id = topic.id.clone();
            if let Some(parent) = topic.parent().and_then(|p| doc.topic(p)) {
                shape.parents.insert(id.clone(), parent.id.clone());
            }
            shape.titles.insert(id, topic.title_str().to_owned());
            let markers = topic.extra.get("markers").and_then(|m| m.as_array());
            shape.markers += markers.map_or(0, Vec::len);
            shape.folded += usize::from(topic.folded);
        }
        shape
    }

    /// 这一步做到了没有。
    fn step_done(&self, step: usize, before: &Shape, now: &Shape) -> bool {
        // 正在打字时先不算，等确认。
        if self.is_editing() {
            return false;
        }
        let changed = |a: &HashMap<String, String>, b: &HashMap<String, String>| {
            b.iter()
                .any(|(id, v)| a.get(id).is_some_and(|old| old != v))
        };
        match step {
            0 | 2 => now.titles.len() > before.titles.len(),
            1 => changed(&before.titles, &now.titles),
            3 => changed(&before.parents, &now.parents),
            4 => now.markers > before.markers,
            5 => now.folded > before.folded,
            _ => self.session.path().is_some() && !self.session.is_dirty(),
        }
    }

    pub(crate) fn tutorial_window(&mut self, ctx: &egui::Context) {
        if !self.session.view().tutorial {
            self.tutorial = Tutorial::default();
            return;
        }
        if self.show_home {
            return;
        }
        let mut tutorial = std::mem::take(&mut self.tutorial);
        let revision = self.session.doc().revision();
        let last = tutorial.step + 1 >= STEPS.len();
        let stale = tutorial
            .before
            .as_ref()
            .is_none_or(|(e, _)| *e != self.epoch);
        if stale {
            tutorial.before = Some((self.epoch, self.shape()));
            tutorial.seen = revision;
        } else if (tutorial.seen != revision || last)
            && tutorial.step < STEPS.len()
            && !self.is_editing()
            && let Some((_, before)) = &tutorial.before
        {
            let now = self.shape();
            if self.step_done(tutorial.step, before, &now) {
                tutorial.step += 1;
                tutorial.before = Some((self.epoch, now));
            }
            tutorial.seen = revision;
        }
        let (mut close, mut skip) = (false, false);
        egui::Window::new(tr("分步教程"))
            .id(egui::Id::unique("tutorial"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -48.0])
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_width(300.0);
                let Some(text) = STEPS.get(tutorial.step) else {
                    ui.strong(tr("学会了！剩下的功能用「帮助」里的「查找功能」按名字找。"));
                    ui.add_space(theme::GRID);
                    close = ui.button(tr("完成")).clicked();
                    return;
                };
                ui.weak(message(
                    "第 {} 步，共 {} 步",
                    &[&(tutorial.step + 1), &STEPS.len()],
                ));
                ui.strong(tr(text));
                ui.add_space(theme::GRID);
                ui.horizontal(|ui| {
                    skip = ui.button(tr("跳过这一步")).clicked();
                    close = ui.button(tr("不学了")).clicked();
                });
            });
        if skip {
            tutorial.step += 1;
            tutorial.before = None;
        }
        self.tutorial = tutorial;
        if close {
            self.run("app.tutorial", json!({"enabled": false}));
        }
    }
}
