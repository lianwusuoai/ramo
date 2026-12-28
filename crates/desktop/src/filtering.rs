//! 过滤时画布留哪些主题，以及哪些操作不能碰到藏起来的主题。面板在 `filter_panel.rs`。

use crate::App;
use crate::filter_panel::Panel;
use crate::i18n::message;
use mm_model::TopicKey;
use mm_session::Args;
use mm_session::commands::{Filter, Shown};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Filtering {
    /// 现在画布按哪个条件显示。
    filter: Option<Filter>,
    shown: Option<Arc<Shown>>,
    /// 这次过滤以后新建的主题，不符合条件也先留着，免得刚写完就不见了。
    fresh: HashSet<TopicKey>,
    pub panel: Panel,
}

impl Filtering {
    /// 附加视图自己的过滤：条件和结果都由那个视图算好。
    pub(crate) fn fixed(filter: Option<Filter>, shown: Option<Arc<Shown>>) -> Self {
        Self {
            filter,
            shown,
            ..Self::default()
        }
    }
}

impl App {
    /// 每帧排版之前调用：算出要留下的主题，有变化才重新排版。
    pub(crate) fn refresh_filter(&mut self) {
        let Some(base) = self.session.filtered(self.sheet) else {
            if self.filtering.filter.take().is_some() {
                self.filtering.shown = None;
                self.filtering.fresh.clear();
                self.session.keep_shown(Vec::new());
                self.layout_stamp = None;
            }
            return;
        };
        if self.session.view().filter != self.filtering.filter {
            self.filtering.filter = self.session.view().filter.clone();
            self.filtering.fresh.clear();
            self.layout_stamp = None;
            // 多选里藏起来的不再算选中，免得接下来的操作改到看不见的主题。
            // 按条件一次选中的在过滤之后，不受影响。
            if self.hides() {
                self.multiple.retain(|k| base.kept.contains(k));
                self.reveal = self
                    .selected_key()
                    .filter(|k| base.kept.contains(k))
                    .and_then(|k| self.id_of(k));
                self.center_root = self.reveal.is_none();
            }
        }
        let doc = self.session.doc();
        let editing = self.editing.iter().filter_map(|e| doc.find(&e.topic));
        let mut seen = HashSet::new();
        let extra: Vec<TopicKey> = editing
            .chain(self.selected_key())
            .chain(self.multiple.iter().copied())
            .chain(self.filtering.fresh.iter().copied())
            .filter(|k| !base.kept.contains(k) && seen.insert(*k))
            .filter(|k| doc.is_live(*k) && doc.sheet_of(*k) == Some(self.sheet))
            .collect();
        self.session.keep_shown(extra);
        let shown = self.session.shown(self.sheet);
        let same = match (&shown, &self.filtering.shown) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || (a.kept == b.kept && a.open == b.open),
            _ => false,
        };
        if !same && self.hides() {
            self.layout_stamp = None;
        }
        self.filtering.shown = shown;
    }

    fn hides(&self) -> bool {
        self.filtering.filter.as_ref().is_some_and(|f| f.hide)
    }

    /// 藏起不符合的主题时，画布上留下的。
    fn visible(&self) -> Option<&Shown> {
        self.filtering.shown.as_deref().filter(|_| self.hides())
    }

    /// 这个主题在过滤时看不看得见。没在过滤时都看得见。
    pub(crate) fn passes_filter(&self, key: TopicKey) -> bool {
        self.visible().is_none_or(|s| s.kept.contains(&key))
    }

    /// 能不能折叠：过滤时为了露出下面的主题而展开的，折叠了也没有变化。
    pub(crate) fn foldable(&self, key: TopicKey) -> bool {
        let children = self.session.doc().topic(key).map(|t| t.children());
        let children = children.unwrap_or_default();
        match self.visible() {
            Some(s) => !s.open.contains(&key) && children.iter().any(|k| s.kept.contains(k)),
            None => !children.is_empty(),
        }
    }

    /// 只是为了连得上而留下的上级，和「变淡」时不符合的主题。
    pub(crate) fn filter_dims(&self, key: TopicKey) -> bool {
        self.filtering
            .shown
            .as_ref()
            .is_some_and(|s| s.bridges.contains(&key) || !s.kept.contains(&key))
    }

    /// 刚新建的主题先留在画布上。
    pub(crate) fn note_fresh(&mut self, id: &str) {
        if self.filtering.filter.is_some()
            && let Some(key) = self.session.doc().find(id)
        {
            self.filtering.fresh.insert(key);
        }
    }

    /// 选区里去掉藏起来的主题。
    pub(crate) fn drop_hidden_selection(&mut self) {
        if self.hides()
            && let Some(shown) = self.filtering.shown.clone()
        {
            self.multiple.retain(|k| shown.kept.contains(k));
        }
    }

    /// 删除和剪切会连下级一起带走。下级有藏起来的就先不做，免得删掉看不见的东西。
    pub(crate) fn guard_hidden(&self, args: &Args) -> Result<(), mm_session::CommandError> {
        let Some(shown) = self.visible() else {
            return Ok(());
        };
        let doc = self.session.doc();
        let ids: Vec<&str> = match args.get("topic") {
            Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
            Some(one) => one.as_str().into_iter().collect(),
            None => Vec::new(),
        };
        let hidden: HashSet<TopicKey> = ids
            .iter()
            .filter_map(|id| doc.find(id))
            .filter(|k| doc.sheet_of(*k) == Some(self.sheet))
            .flat_map(|k| doc.walk(k))
            .filter(|k| !shown.kept.contains(k))
            .collect();
        if hidden.is_empty() {
            return Ok(());
        }
        Err(mm_session::CommandError::BadArgs(message(
            "下面还有 {} 个主题被过滤藏起来了，请先清除过滤再删",
            &[&hidden.len()],
        )))
    }
}
