//! 只排一部分主题，过滤画布时用。

use crate::Placed;
use mm_model::{Document, TopicKey};
use std::collections::HashSet;

/// 画布上只留哪些主题。
#[derive(Clone, Copy, Debug)]
pub struct Only<'a> {
    /// 留下的主题。上级要一起留，否则它也排不出来。
    pub kept: &'a HashSet<TopicKey>,
    /// 折叠着也要把下级画出来的主题。
    pub open: &'a HashSet<TopicKey>,
}

/// 外框和概要的范围写的是第几个到第几个子主题。有子主题没画出来时，
/// 换成在画出来的子主题 `kids` 里的序号；一个都没画出来时返回 `None`。
pub(crate) fn shown_range(
    doc: &Document,
    nodes: &[Placed],
    parent: usize,
    kids: &[usize],
    (start, end): (usize, usize),
) -> Option<(usize, usize)> {
    let all = doc.topic(nodes.get(parent)?.topic)?.children();
    let plain = |k: &&usize| nodes.get(**k).is_some_and(|n| n.aux.is_none());
    if kids.iter().filter(plain).count() == all.len() {
        return Some((start, end));
    }
    let end = end.min(all.len().checked_sub(1)?);
    let covered: HashSet<TopicKey> = all.get(start..=end)?.iter().copied().collect();
    let mut at = kids
        .iter()
        .enumerate()
        .filter(|(_, k)| nodes.get(**k).is_some_and(|n| covered.contains(&n.topic)))
        .map(|(i, _)| i);
    let first = at.next()?;
    Some((first, at.next_back().unwrap_or(first)))
}
