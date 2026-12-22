//! 父主题带概要或外框时的增删移。
//!
//! 概要和外框按「第几个到第几个子主题」记录范围，子主题一动范围就要跟着变：
//! - 插到范围中间，范围变大；插到范围前面，范围整体后移；紧挨着放在两端不算进范围。
//! - 在同一个父主题下挪动，仍挨着原范围就留在范围里，只覆盖它一个的范围跟着它走。
//! - 移到别的父主题下，只覆盖它一个的概要和外框一起搬走，移动不会丢内容。
//! - 插入上级主题、单独删除（子主题上移）是原地替换，范围跟着新的那几个主题。
//! - 删除后范围里一个主题都不剩，概要和外框才一起删掉。
//!
//! 以上是本软件的规则，边界上的归属尚未逐条对照原版。
//!
//! 逆操作记下父主题改动前的完整安排（[`Arrangement`]），撤销逐字还原，不靠反推。

use crate::{AuxGroup, Document, ModelError, Op, Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const RANGE_FIELDS: [&str; 2] = ["summaries", "boundaries"];

/// 一个主题的全部子项，以及依赖子项顺序的概要、外框数据。
#[derive(Clone, Debug, PartialEq)]
pub struct Arrangement {
    topic: TopicKey,
    children: Vec<TopicKey>,
    aux: Vec<AuxGroup>,
    /// 依次对应 `RANGE_FIELDS`：字段在附加数据里的位置和内容。
    ranges: [Option<(usize, Value)>; 2],
}

impl Arrangement {
    /// 这份安排里的全部直接子项。
    pub fn members(&self) -> impl Iterator<Item = TopicKey> + '_ {
        self.children
            .iter()
            .chain(self.aux.iter().flat_map(|g| &g.items))
            .copied()
    }

    fn slots(&self) -> impl Iterator<Item = (TopicKey, Slot)> + '_ {
        let attached = self.children.iter().map(|&k| (k, Slot::Attached));
        let aux = self
            .aux
            .iter()
            .flat_map(|g| g.items.iter().map(|&k| (k, Slot::Aux(g.kind.clone()))));
        attached.chain(aux)
    }

    /// 从子项里拿掉 `key`，空了的附属分组一并去掉。
    fn take(&mut self, key: TopicKey) {
        self.children.retain(|&k| k != key);
        for group in &mut self.aux {
            group.items.retain(|&k| k != key);
        }
        self.aux.retain(|g| !g.items.is_empty());
    }

    fn put_aux(&mut self, kind: &str, key: TopicKey) {
        match self.aux.iter_mut().find(|g| g.kind == kind) {
            Some(group) => group.items.push(key),
            None => self.aux.push(AuxGroup {
                kind: kind.into(),
                items: vec![key],
            }),
        }
    }

    /// 按 `change` 调整所有范围，返回变空的条目（依次为概要、外框）。
    fn adjust(&mut self, change: Change) -> [Vec<Value>; 2] {
        let mut emptied = [Vec::new(), Vec::new()];
        for (slot, emptied) in self.ranges.iter_mut().zip(&mut emptied) {
            let Some((_, Value::Array(items))) = slot else {
                continue;
            };
            items.retain_mut(|item| {
                let Some(Range::Span(start, end)) = range_of(item) else {
                    return true;
                };
                match change.apply(start, end) {
                    Some(next) if next == (start, end) => true,
                    Some((start, end)) => {
                        set_range(item, start, end);
                        true
                    }
                    None => {
                        emptied.push(item.clone());
                        false
                    }
                }
            });
        }
        self.drop_empty_lists();
        emptied
    }

    /// 去掉指向概要主题 `id` 的条目。
    fn forget_summary(&mut self, id: &str) {
        if let Some((_, Value::Array(items))) = &mut self.ranges[0] {
            items.retain(|v| v.get("topicId").and_then(Value::as_str) != Some(id));
        }
        self.drop_empty_lists();
    }

    fn drop_empty_lists(&mut self) {
        for slot in &mut self.ranges {
            if matches!(slot, Some((_, Value::Array(items))) if items.is_empty()) {
                *slot = None;
            }
        }
    }

    fn add_entry(&mut self, field: usize, mut entry: Value, start: usize, end: usize) {
        set_range(&mut entry, start, end);
        match &mut self.ranges[field] {
            Some((_, Value::Array(items))) => items.push(entry),
            slot => *slot = Some((usize::MAX, Value::Array(vec![entry]))),
        }
    }
}

enum Range {
    /// `master` 外框围住父主题整棵子树，与子项顺序无关。
    Whole,
    Span(usize, usize),
}

fn range_of(entry: &Value) -> Option<Range> {
    let text = entry.get("range").and_then(Value::as_str);
    if text == Some("master") {
        return Some(Range::Whole);
    }
    let written = || {
        let (start, end) = text?
            .trim()
            .strip_prefix('(')?
            .strip_suffix(')')?
            .split_once(',')?;
        Some((start.trim().parse().ok()?, end.trim().parse().ok()?))
    };
    let number = |key: &str| usize::try_from(entry.get(key)?.as_u64()?).ok();
    // 两套写法都有时以 range 为准，和别处读取的口径一致。
    let (start, end) = written().or_else(|| Some((number("rangeStart")?, number("rangeEnd")?)))?;
    (start <= end).then_some(Range::Span(start, end))
}

/// 只改条目里原本就有的写法，不添加字段。
fn set_range(entry: &mut Value, start: usize, end: usize) {
    let Some(map) = entry.as_object_mut() else {
        return;
    };
    for (key, value) in [
        ("range", json!(format!("({start},{end})"))),
        ("rangeStart", json!(start)),
        ("rangeEnd", json!(end)),
    ] {
        if let Some(slot) = map.get_mut(key) {
            *slot = value;
        }
    }
}

#[derive(Clone, Copy)]
enum Change {
    Insert(usize),
    Remove(usize),
    /// 同一个父主题下从 `from` 挪到 `to`（`to` 是取走之后的位置）。
    Shift {
        from: usize,
        to: usize,
    },
    /// `at` 位置的主题换成 `count` 个（至少一个）。
    Replace {
        at: usize,
        count: usize,
    },
}

impl Change {
    /// 返回调整后的范围；`None` 表示范围里已经没有主题。
    fn apply(self, start: usize, end: usize) -> Option<(usize, usize)> {
        match self {
            Self::Insert(at) if at <= start => Some((start + 1, end + 1)),
            Self::Insert(at) if at <= end => Some((start, end + 1)),
            Self::Insert(_) => Some((start, end)),
            Self::Remove(at) if at < start => Some((start - 1, end - 1)),
            Self::Remove(at) if at > end => Some((start, end)),
            Self::Remove(_) if start == end => None,
            Self::Remove(_) => Some((start, end - 1)),
            Self::Replace { at, count } if at < start => Some((start + count - 1, end + count - 1)),
            Self::Replace { at, count } if at <= end => Some((start, end + count - 1)),
            Self::Replace { .. } => Some((start, end)),
            Self::Shift { from, to } => {
                if (start..=end).contains(&from) {
                    if start == end {
                        return Some((to, to));
                    }
                    if (start..=end).contains(&to) {
                        return Some((start, end));
                    }
                }
                let (start, end) = Self::Remove(from).apply(start, end)?;
                Self::Insert(to).apply(start, end)
            }
        }
    }
}

impl Topic {
    /// 是否带有概要或外框，也就是子项顺序被别的数据依赖。
    pub fn has_ranges(&self) -> bool {
        RANGE_FIELDS
            .iter()
            .any(|key| matches!(self.extra.get(*key), Some(Value::Array(v)) if !v.is_empty()))
    }

    /// 概要和外框的范围是否都看得懂。看不懂就没法跟着调整，格式层会锁住顺序。
    pub fn ranges_understood(&self) -> bool {
        RANGE_FIELDS.iter().all(|key| match self.extra.get(*key) {
            Some(Value::Array(items)) => items.iter().all(|v| range_of(v).is_some()),
            _ => true,
        })
    }
}

/// 删除一个主题会带走的东西。
#[derive(Clone, Debug, Default)]
pub struct Removal {
    /// 被删掉的各棵子树的根：主题自己，以及失去全部覆盖对象的概要。
    pub roots: Vec<TopicKey>,
    /// 失去全部覆盖对象、随之删掉的外框 ID。
    pub boundaries: Vec<String>,
}

impl Document {
    /// 删除 `topic` 会带走什么，不修改文档。上层据此先清理指向它们的引用。
    pub fn removal_of(&self, topic: TopicKey) -> Result<Removal, ModelError> {
        self.plan_detach(topic).map(|(_, removal)| removal)
    }

    fn arrangement(&self, key: TopicKey) -> Result<Arrangement, ModelError> {
        let topic = self.get(key)?;
        Ok(Arrangement {
            topic: key,
            children: topic.children.clone(),
            aux: topic.aux.clone(),
            ranges: RANGE_FIELDS.map(|key| {
                let at = topic.extra.keys().position(|k| k == key)?;
                Some((at, topic.extra.get(key)?.clone()))
            }),
        })
    }

    fn plan_detach(&self, topic: TopicKey) -> Result<(Arrangement, Removal), ModelError> {
        let node = self.require_live(topic)?;
        let parent = node.parent.ok_or(ModelError::IsRoot)?;
        self.require_unlocked(parent)?;
        let mut next = self.arrangement(parent)?;
        let mut removal = Removal {
            roots: vec![topic],
            boundaries: Vec::new(),
        };
        if node.slot == Slot::Attached {
            let at = self.child_index(parent, topic)?;
            let [summaries, boundaries] = next.adjust(Change::Remove(at));
            for entry in &summaries {
                if let Some(key) = self.summary_topic(parent, entry) {
                    next.take(key);
                    removal.roots.push(key);
                }
            }
            removal.boundaries = boundaries
                .iter()
                .filter_map(|b| b.get("id")?.as_str().map(str::to_owned))
                .collect();
        } else {
            next.forget_summary(&node.id);
        }
        next.take(topic);
        Ok((next, removal))
    }

    /// 概要条目对应的概要主题。
    fn summary_topic(&self, parent: TopicKey, entry: &Value) -> Option<TopicKey> {
        let id = entry.get("topicId")?.as_str()?;
        self.get(parent)
            .ok()?
            .aux
            .iter()
            .filter(|g| g.kind == "summary")
            .flat_map(|g| &g.items)
            .copied()
            .find(|&k| self.get(k).is_ok_and(|t| t.id == id))
    }

    /// 带范围的父主题，或附属主题，走完整安排；其余走原来的快速路径。
    pub(crate) fn detach_arranged(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let (next, removal) = self.plan_detach(topic)?;
        for &root in &removal.roots {
            self.require_unpinned(root)?;
        }
        self.rearrange(vec![next])
    }

    pub(crate) fn attach_arranged(
        &mut self,
        topic: TopicKey,
        parent: TopicKey,
        index: usize,
    ) -> Result<Op, ModelError> {
        let mut next = self.arrangement(parent)?;
        next.adjust(Change::Insert(index));
        next.children.insert(index, topic);
        self.rearrange(vec![next])
    }

    /// 调用前已经查过环、锁和 `index` 的上限。
    pub(crate) fn move_arranged(
        &mut self,
        topic: TopicKey,
        new_parent: TopicKey,
        index: usize,
    ) -> Result<Op, ModelError> {
        let node = self.get(topic)?;
        let old_parent = node.parent.ok_or(ModelError::IsRoot)?;
        let attached = node.slot == Slot::Attached;
        let id = node.id.clone();
        let mut from = self.arrangement(old_parent)?;
        if !attached {
            from.forget_summary(&id);
        }
        if old_parent == new_parent {
            from.adjust(if attached {
                Change::Shift {
                    from: self.child_index(old_parent, topic)?,
                    to: index,
                }
            } else {
                Change::Insert(index)
            });
            from.take(topic);
            from.children.insert(index, topic);
            return self.rearrange(vec![from]);
        }

        let mut to = self.arrangement(new_parent)?;
        to.adjust(Change::Insert(index));
        to.children.insert(index, topic);
        if attached {
            let at = self.child_index(old_parent, topic)?;
            let [summaries, boundaries] = from.adjust(Change::Remove(at));
            for entry in summaries {
                if let Some(key) = self.summary_topic(old_parent, &entry) {
                    if self.is_within(new_parent, key) {
                        return Err(ModelError::WouldCycle);
                    }
                    from.take(key);
                    to.put_aux("summary", key);
                }
                to.add_entry(0, entry, index, index);
            }
            for entry in boundaries {
                to.add_entry(1, entry, index, index);
            }
        }
        from.take(topic);
        self.rearrange(vec![from, to])
    }

    /// 把主题连同子树变成 `topic` 所在画布上的自由主题，放在最后。
    pub(crate) fn float(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let node = self.require_live(topic)?;
        let parent = node.parent.ok_or(ModelError::IsRoot)?;
        let mut root = parent;
        while let Some(up) = self.get(root)?.parent {
            root = up;
        }
        self.require_unlocked(root)?;
        let (mut from, removal) = self.plan_detach(topic)?;
        // 自由主题没有「第几个」，概要没法跟过去。不替用户丢掉它的内容。
        if let Some(&summary) = removal.roots.get(1) {
            return Err(ModelError::SummaryLeftEmpty(self.get(summary)?.id.clone()));
        }
        if root == parent {
            from.put_aux("detached", topic);
            return self.rearrange(vec![from]);
        }
        let mut to = self.arrangement(root)?;
        to.put_aux("detached", topic);
        self.rearrange(vec![from, to])
    }

    /// 插入上级主题：`new` 占住 `topic` 的位置，`topic` 成为它唯一的子主题。
    pub(crate) fn insert_parent(
        &mut self,
        topic: TopicKey,
        new: TopicKey,
    ) -> Result<Op, ModelError> {
        let node = self.require_live(topic)?;
        let parent = node.parent.ok_or(ModelError::IsRoot)?;
        if node.slot != Slot::Attached {
            return Err(ModelError::NotAttached);
        }
        self.require_unlocked(parent)?;
        let at = self.child_index(parent, topic)?;
        let mut outer = self.arrangement(parent)?;
        outer.children[at] = new;
        let mut inner = self.arrangement(new)?;
        inner.children.push(topic);
        self.rearrange(vec![outer, inner])
    }

    /// 单独删除：子主题按原顺序上移到 `topic` 的位置，它自己的概要和外框跟着子主题走。
    pub(crate) fn dissolve(&mut self, topic: TopicKey) -> Result<Op, ModelError> {
        let node = self.require_live(topic)?;
        let parent = node.parent.ok_or(ModelError::IsRoot)?;
        if node.slot != Slot::Attached {
            return Err(ModelError::NotAttached);
        }
        let count = node.children.len();
        if count == 0 {
            return self.detach(topic);
        }
        self.require_unlocked(parent)?;
        self.require_unlocked(topic)?;
        let at = self.child_index(parent, topic)?;
        let mut outer = self.arrangement(parent)?;
        let mut inner = self.arrangement(topic)?;
        outer.adjust(Change::Replace { at, count });
        outer.children.splice(at..=at, inner.children.drain(..));
        for field in 0..RANGE_FIELDS.len() {
            let Some((_, Value::Array(items))) = inner.ranges[field].take() else {
                continue;
            };
            for entry in items {
                // 围住整棵子树的外框随主题一起消失。
                let Some(Range::Span(start, end)) = range_of(&entry) else {
                    continue;
                };
                if let Some(key) = self.summary_topic(topic, &entry) {
                    inner.take(key);
                    outer.put_aux("summary", key);
                }
                outer.add_entry(field, entry, at + start, at + end);
            }
        }
        // 留在 `inner` 里的（标注等）随主题一起删除。
        self.require_unpinned_all(std::iter::once(topic).chain(inner.members()))?;
        self.rearrange(vec![outer, inner])
    }

    /// 单独删除 `topic` 时会离开文档的主题：它自己和它的标注。
    pub fn dissolved_with(&self, topic: TopicKey) -> Vec<TopicKey> {
        let Some(node) = self.topic(topic) else {
            return Vec::new();
        };
        let aux = node.aux.iter().filter(|g| g.kind != "summary");
        std::iter::once(topic)
            .chain(aux.flat_map(|g| &g.items).flat_map(|&k| self.walk(k)))
            .collect()
    }

    fn require_unpinned_all(&self, keys: impl Iterator<Item = TopicKey>) -> Result<(), ModelError> {
        for key in keys {
            let node = self.get(key)?;
            if node.pinned {
                return Err(ModelError::Pinned(node.id.clone()));
            }
        }
        Ok(())
    }

    fn is_within(&self, key: TopicKey, ancestor: TopicKey) -> bool {
        let mut cursor = Some(key);
        while let Some(at) = cursor {
            if at == ancestor {
                return true;
            }
            cursor = self.topic(at).and_then(|t| t.parent);
        }
        false
    }

    /// 把几个父主题的子项一次换成给定的安排，返回换回去的操作。
    /// 不再出现的子项连同子树移出文档，新出现的接入文档；全部检查通过后才动手。
    pub(crate) fn rearrange(&mut self, next: Vec<Arrangement>) -> Result<Op, ModelError> {
        let old = next
            .iter()
            .map(|a| self.arrangement(a.topic))
            .collect::<Result<Vec<_>, _>>()?;
        let before: HashSet<TopicKey> = old.iter().flat_map(Arrangement::members).collect();
        let mut after: HashMap<TopicKey, (TopicKey, Slot)> = HashMap::new();
        for a in &next {
            for (key, slot) in a.slots() {
                if after.insert(key, (a.topic, slot)).is_some() {
                    return Err(ModelError::AlreadyAttached);
                }
            }
        }
        // 被改的父主题要么已经在文档里，要么正随这次修改一起进来。
        for a in &next {
            if !self.is_live(a.topic) && !after.contains_key(&a.topic) {
                return Err(ModelError::NotLive);
            }
        }
        let mut entering = Vec::new();
        for a in &next {
            for key in a.members().filter(|k| !before.contains(k)) {
                if self.get(key)?.parent.is_some() || self.is_live(key) {
                    return Err(ModelError::AlreadyAttached);
                }
                entering.push(key);
            }
        }
        for (done, &key) in entering.iter().enumerate() {
            if let Err(e) = self.index_subtree(key) {
                for &key in &entering[..done] {
                    self.unindex_subtree(key);
                }
                return Err(e);
            }
        }
        // 从这里开始不会再失败。离开的主题要等子项换完再移出索引：
        // 它的子主题可能留在文档里（单独删除）。
        let leaving: Vec<TopicKey> = before
            .into_iter()
            .filter(|k| !after.contains_key(k))
            .collect();
        for &key in &leaving {
            self.topic_mut(key)?.parent = None;
        }
        for (key, (parent, slot)) in after {
            let node = self.topic_mut(key)?;
            node.parent = Some(parent);
            node.slot = slot;
        }
        for a in next {
            let node = self.topic_mut(a.topic)?;
            node.children = a.children;
            node.aux = a.aux;
            for key in RANGE_FIELDS {
                node.extra.shift_remove(key);
            }
            // 按原位置从前往后放回，其他字段的相对顺序就和原来一样。
            let mut fields: Vec<(usize, &str, Value)> = RANGE_FIELDS
                .into_iter()
                .zip(a.ranges)
                .filter_map(|(key, slot)| slot.map(|(at, value)| (at, key, value)))
                .collect();
            fields.sort_by_key(|(at, ..)| *at);
            for (at, key, value) in fields {
                let at = at.min(node.extra.len());
                node.extra.shift_insert(at, key.into(), value);
            }
        }
        for key in leaving {
            self.unindex_subtree(key);
        }
        Ok(Op::Rearrange(old))
    }
}
