//! 单个条件：有哪些、怎样读、怎样判断。

use super::Facts;
use crate::dates;
use crate::fields::{self, Worth};
use crate::numbers::extension;
use crate::textmatch::{Matcher, Options};
use mm_model::{Topic, TopicKey};
use serde_json::{Map, Value};

/// 条件的值要填什么。带 `Field` 的还要在 `name` 里写属性名。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Nothing,
    Text,
    Number,
    /// `2026-12-27`，或者 `today`、`+7`、`-3` 这样从今天算起的天数。
    Date,
    Field,
    FieldText,
    FieldNumber,
    FieldDate,
}

impl Wants {
    pub fn named(self) -> bool {
        self.value() != self
    }

    /// 去掉属性名以后，值是哪一类。
    pub fn value(self) -> Self {
        match self {
            Self::Field => Self::Nothing,
            Self::FieldText => Self::Text,
            Self::FieldNumber => Self::Number,
            Self::FieldDate => Self::Date,
            other => other,
        }
    }
}

pub const CONDITIONS: &[(&str, Wants)] = &[
    ("titleContains", Wants::Text),
    ("titleIs", Wants::Text),
    ("textContains", Wants::Text),
    ("notesContain", Wants::Text),
    ("label", Wants::Text),
    ("labelIn", Wants::Text),
    ("hasLabel", Wants::Nothing),
    ("marker", Wants::Text),
    ("hasMarker", Wants::Nothing),
    ("assignee", Wants::Text),
    ("hasAssignee", Wants::Nothing),
    ("hasTask", Wants::Nothing),
    ("done", Wants::Nothing),
    ("notDone", Wants::Nothing),
    ("cancelled", Wants::Nothing),
    ("overdue", Wants::Nothing),
    ("dueWithin", Wants::Number),
    ("dueBefore", Wants::Date),
    ("dueAfter", Wants::Date),
    ("startBefore", Wants::Date),
    ("startAfter", Wants::Date),
    ("progressBelow", Wants::Number),
    ("priorityAtMost", Wants::Number),
    ("costOver", Wants::Number),
    ("hoursOver", Wants::Number),
    ("level", Wants::Number),
    ("levelAtMost", Wants::Number),
    ("field", Wants::Field),
    ("fieldIs", Wants::FieldText),
    ("fieldContains", Wants::FieldText),
    ("fieldOver", Wants::FieldNumber),
    ("fieldBelow", Wants::FieldNumber),
    ("fieldBefore", Wants::FieldDate),
    ("fieldAfter", Wants::FieldDate),
    ("hasNotes", Wants::Nothing),
    ("hasLink", Wants::Nothing),
    ("hasImage", Wants::Nothing),
    ("leaf", Wants::Nothing),
    ("changedWithin", Wants::Number),
    ("createdWithin", Wants::Number),
];

/// 条件要填什么。没有这种条件时返回 `None`。
pub fn wants(id: &str) -> Option<Wants> {
    CONDITIONS.iter().find(|(c, _)| *c == id).map(|(_, w)| *w)
}

#[derive(Clone, Copy, Debug)]
enum Date {
    Day(i64),
    FromToday(i64),
}

impl Date {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if matches!(text, "today" | "今天") {
            return Some(Date::FromToday(0));
        }
        if text.starts_with(['+', '-']) {
            let days: i64 = text.parse().ok()?;
            return (days.unsigned_abs() < 100_000).then_some(Date::FromToday(days));
        }
        dates::parse_day(text).map(Date::Day)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Leaf {
    pub id: &'static str,
    not: bool,
    name: String,
    /// 小写、去掉两头空格的文字，标签、标记这类整条比较的用。
    plain: String,
    text: Matcher,
    number: f64,
    date: Date,
}

impl Leaf {
    pub fn read(map: &Map<String, Value>, id: &str) -> Result<Leaf, String> {
        let Some((id, wants)) = CONDITIONS.iter().find(|(c, _)| *c == id) else {
            let known: Vec<&str> = CONDITIONS.iter().map(|(c, _)| *c).collect();
            return Err(format!("没有条件 {id}，可用的条件：{}", known.join("、")));
        };
        let value = map.get("value").map(fields::text).unwrap_or_default();
        let value = value.trim();
        let name = map.get("name").and_then(Value::as_str).unwrap_or_default();
        if wants.named() && name.trim().is_empty() {
            return Err(format!("条件 {id} 要在 name 里写属性名"));
        }
        let on = |key: &str| map.get(key).and_then(Value::as_bool) == Some(true);
        let mut leaf = Leaf {
            id,
            not: on("not"),
            name: name.trim().to_owned(),
            plain: value.to_lowercase(),
            text: Matcher::new(
                value,
                Options {
                    case: on("case"),
                    accents: on("loose"),
                    spaces: on("loose"),
                    word: on("word"),
                    exact: matches!(*id, "titleIs" | "fieldIs"),
                },
            ),
            number: 0.0,
            date: Date::FromToday(0),
        };
        match wants.value() {
            Wants::Text if value.is_empty() => return Err("请填这个条件要比的文字".into()),
            Wants::Number => {
                let number = value.parse().ok().filter(|n: &f64| n.is_finite());
                leaf.number = number.ok_or("这个条件要填数字")?;
            }
            Wants::Date => {
                leaf.date = Date::parse(value)
                    .ok_or("日期写成 2026-12-27，或者 today、+7、-3 这样从今天算起的天数")?;
            }
            _ => {}
        }
        Ok(leaf)
    }

    pub fn matches(&self, facts: &Facts, key: TopicKey, topic: &Topic, depth: usize) -> bool {
        self.holds(facts, key, topic, depth) != self.not
    }
}

/// 任务的完成情况：没有任务为 `None`。
pub fn done(task: Option<&Value>) -> Option<bool> {
    let task = task?;
    let status = task.get("status").and_then(Value::as_str);
    let progress = task.get("progress").and_then(Value::as_f64);
    if status.is_none() && progress.is_none() {
        return None;
    }
    Some(status == Some("done") || progress.is_some_and(|p| p >= 1.0))
}

/// 任务的负责人。
pub fn assignees(topic: &Topic) -> Vec<&str> {
    extension(&topic.extra, "org.xmind.ui.task")
        .and_then(|t| t.get("assignees")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().or_else(|| a.get("name")?.as_str()))
        .collect()
}

pub fn note(topic: &Topic) -> &str {
    topic
        .extra
        .get("notes")
        .and_then(|n| n.pointer("/plain/content")?.as_str())
        .unwrap_or_default()
}

impl Leaf {
    fn holds(&self, facts: &Facts, key: TopicKey, topic: &Topic, depth: usize) -> bool {
        let task = || extension(&topic.extra, "org.xmind.ui.task");
        let list = |field: &str| {
            let items = topic.extra.get(field).and_then(Value::as_array);
            items.into_iter().flatten()
        };
        let labels = || list("labels").filter_map(Value::as_str);
        let markers = || list("markers").filter_map(|m| m.get("markerId")?.as_str());
        let filled = |name: &str| topic.extra.get(name).is_some_and(|v| !v.is_null());
        let day = |name: &str| Some(dates::day_of(task()?.get(name)?.as_i64()?));
        // 做完的任务不再算到期。
        let open_due = || day("due").filter(|_| done(task()) != Some(true));
        let total = || facts.totals.get(&key).copied().unwrap_or_default();
        let field = || fields::get(&topic.extra, &self.name);
        let worth = || fields::worth_of(&topic.extra, &self.name);
        let field_day = || match worth() {
            Some(Worth::Day(day)) => Some(day as i64),
            _ => None,
        };
        let date = match self.date {
            Date::Day(day) => day,
            Date::FromToday(days) => facts.today + days,
        };
        let recent = |at: fn(&(i64, i64)) -> i64| {
            let time = facts.times.and_then(|t| t.get(&key));
            time.is_some_and(|t| (facts.now - at(t)) as f64 <= self.number * 86_400_000.0)
        };
        let same = |s: &str| s.trim().to_lowercase() == self.plain;
        match self.id {
            "titleContains" | "titleIs" => self.text.contains(topic.title_str()),
            "textContains" => {
                [topic.title_str(), note(topic)]
                    .into_iter()
                    .chain(labels())
                    .any(|t| self.text.contains(t))
                    || crate::grid::Grid::of(&topic.extra)
                        .is_some_and(|g| g.cells().any(|t| self.text.contains(t)))
            }
            "notesContain" => self.text.contains(note(topic)),
            "label" => labels().any(same),
            "labelIn" => labels().any(|s| {
                let group = facts.book.group_of(s);
                group.is_some_and(|g| crate::labels::within(&g.to_lowercase(), &self.plain))
            }),
            "hasLabel" => labels().next().is_some(),
            "marker" => markers().any(same),
            "hasMarker" => markers().next().is_some(),
            "assignee" => assignees(topic).into_iter().any(same),
            "hasAssignee" => !assignees(topic).is_empty(),
            "hasTask" => done(task()).is_some(),
            "done" => done(task()) == Some(true),
            "notDone" => done(task()) == Some(false),
            "cancelled" => task().and_then(|t| t.get("status")?.as_str()) == Some("cancelled"),
            "overdue" => open_due().is_some_and(|day| day < facts.today),
            "dueWithin" => open_due()
                .map(|day| day - facts.today)
                .is_some_and(|left| left >= 0 && left as f64 <= self.number),
            "dueBefore" => day("due").is_some_and(|day| day < date),
            "dueAfter" => day("due").is_some_and(|day| day > date),
            "startBefore" => day("start").is_some_and(|day| day < date),
            "startAfter" => day("start").is_some_and(|day| day > date),
            "progressBelow" => {
                let progress = task().and_then(|t| t.get("progress")?.as_f64());
                done(task()) == Some(false) && progress.unwrap_or(0.0) * 100.0 < self.number
            }
            "priorityAtMost" => task()
                .and_then(|t| t.get("priority")?.as_f64())
                .is_some_and(|p| p >= 1.0 && p <= self.number),
            "costOver" => total().cost.is_some_and(|c| c > self.number),
            "hoursOver" => total().hours.is_some_and(|h| h > self.number),
            "level" => depth as f64 == self.number,
            "levelAtMost" => depth as f64 <= self.number,
            "field" => match field() {
                Some(value) => !fields::text(value).trim().is_empty(),
                None => worth().is_some(),
            },
            "fieldIs" | "fieldContains" => match field() {
                Some(value) => self.text.contains(&fields::text(value)),
                None => worth().is_some_and(|w| self.text.contains(&w.text())),
            },
            "fieldOver" => worth().is_some_and(|w| w.number() > self.number),
            "fieldBelow" => worth().is_some_and(|w| w.number() < self.number),
            "fieldBefore" => field_day().is_some_and(|day| day < date),
            "fieldAfter" => field_day().is_some_and(|day| day > date),
            "hasNotes" => !note(topic).trim().is_empty(),
            "hasLink" => filled("href"),
            "hasImage" => filled("image"),
            "leaf" => topic.children().is_empty(),
            "changedWithin" => recent(|t| t.1),
            "createdWithin" => recent(|t| t.0),
            _ => false,
        }
    }
}
