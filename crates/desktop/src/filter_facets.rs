//! 过滤面板里可点的标签、标记和负责人，按用得多少排。

use mm_layout::conditions;
use mm_model::Document;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// 一栏最多列几个，多的在下面的条件里填。
const LISTED: usize = 40;

/// 可点的一项：点了加哪个条件，用了几次。
pub(crate) struct Choice {
    pub name: String,
    pub leaf: Value,
    pub count: usize,
}

#[derive(Default)]
pub(crate) struct Facets {
    pub labels: Vec<Choice>,
    pub markers: Vec<Choice>,
    pub assignees: Vec<Choice>,
}

fn ranked(counts: BTreeMap<String, usize>, when: &str) -> Vec<Choice> {
    let mut list: Vec<Choice> = counts
        .into_iter()
        .map(|(name, count)| Choice {
            leaf: json!({"when": when, "value": name}),
            name,
            count,
        })
        .collect();
    list.sort_by_key(|c| Reverse(c.count));
    list.truncate(LISTED);
    list
}

fn count<'a>(counts: &mut BTreeMap<String, usize>, names: impl Iterator<Item = &'a str>) {
    for name in names.map(str::trim).filter(|n| !n.is_empty()) {
        *counts.entry(name.to_owned()).or_insert(0) += 1;
    }
}

impl Facets {
    pub fn of(doc: &Document, sheet: usize) -> Self {
        let Some(sheet) = doc.sheets().get(sheet) else {
            return Self::default();
        };
        let (mut labels, mut markers, mut assignees) = Default::default();
        for topic in doc.walk(sheet.root).filter_map(|k| doc.topic(k)) {
            let list = |key: &str| {
                let items = topic.extra.get(key).and_then(Value::as_array);
                items.into_iter().flatten()
            };
            count(&mut labels, list("labels").filter_map(Value::as_str));
            count(
                &mut markers,
                list("markers").filter_map(|m| m.get("markerId")?.as_str()),
            );
            count(&mut assignees, conditions::assignees(topic).into_iter());
        }
        Self {
            labels: ranked(labels, "label"),
            markers: ranked(markers, "marker"),
            assignees: ranked(assignees, "assignee"),
        }
    }
}
