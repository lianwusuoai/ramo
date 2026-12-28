//! 画布上随选中主题变化的显示：只留有关的联系线，标出到中心的路。

use crate::App;
use mm_layout::{Relationship, SheetLayout};
use mm_model::TopicKey;
use std::collections::HashSet;

impl App {
    /// 选中的全部主题，单选和多选都算。
    pub(crate) fn selected_topics(&self) -> HashSet<TopicKey> {
        let mut keys = self.multiple.clone();
        keys.extend(self.selected_key());
        keys
    }

    /// 这条联系线现在要不要画。正选中的联系一直画着，否则没法接着改它。
    pub(crate) fn shows_rel(&self, rel: &Relationship, selected: &HashSet<TopicKey>) -> bool {
        let at = |i: usize| rel.ends[i].is_some_and(|k| selected.contains(&k));
        let view = self.session.view();
        let says = |t: &(String, mm_layout::Rect)| t.0.to_lowercase().contains(&view.rel_text);
        self.relationships.contains(&rel.id)
            || (match view.rel_view {
                "selected" => at(0) || at(1),
                "in" => at(1),
                "out" => at(0),
                _ => true,
            }) && view.rel_color.is_none_or(|c| c == rel.stroke)
                && (view.rel_text.is_empty() || rel.title.iter().chain(&rel.end_texts).any(says))
    }

    /// 只显示一部分联系时，跳线按看得见的重新算：藏起来的线不该让别的线拱起。
    /// 显示的还是那几条就沿用上次的结果，布局更新时随索引一起作废。
    pub(crate) fn refresh_jumps(&mut self, layout: &SheetLayout, selected: &HashSet<TopicKey>) {
        let sheet = self.session.doc().sheets().get(self.sheet);
        let Some(style) = sheet.and_then(|s| mm_layout::jump_of(&s.extra)) else {
            self.viewport_index.jumps = None;
            return;
        };
        let all = layout.relationships.iter().enumerate();
        let shown: Vec<usize> = all
            .filter(|(_, r)| self.shows_rel(r, selected))
            .map(|(i, _)| i)
            .collect();
        let known = self.viewport_index.jumps.as_ref();
        if known.is_some_and(|(before, _)| *before == shown) {
            return;
        }
        let lines: Vec<_> = shown.iter().map(|&i| &layout.relationships[i]).collect();
        let cuts = mm_layout::jump_pieces(&lines, style);
        self.viewport_index.jumps = Some((shown, cuts));
    }

    /// 选中主题到中心一路上的主题；没打开这个显示时为空。
    pub(crate) fn highlighted_path(&self) -> HashSet<TopicKey> {
        let mut path = HashSet::new();
        if !self.session.view().path_highlight {
            return path;
        }
        let doc = self.session.doc();
        for key in self.selected_topics() {
            let mut at = Some(key);
            // 遇到已经走过的就停，多选时每个主题只走一遍。
            while let Some(k) = at.filter(|k| path.insert(*k)) {
                at = doc.topic(k).and_then(|t| t.parent());
            }
        }
        path
    }
}
