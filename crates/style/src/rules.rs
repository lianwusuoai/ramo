//! 按条件自动变色。规则存在画布扩展 `ramo.rules` 的 `list` 里，从上到下，先对上的生效：
//! `{"when": "titleContains", "value": "风险", "fill": "#FFE0E0", "text": "#900000", "border": "#D00000"}`。
//!
//! 只改千枝画出来的样子（画布和导出），不写进主题自己的样式，所以条件不成立时自动变回来；
//! 原版打开时看不到这些颜色。

use crate::numbers::{self, Numbers, extension};
use crate::{Color, Shape, TopicStyle};
use mm_model::{Document, Topic, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

pub const RULES: &str = "ramo.rules";
const DAY_MS: u64 = 86_400_000;

/// 条件和它的值是哪一类。
pub const CONDITIONS: &[(&str, Wants)] = &[
    ("titleContains", Wants::Text),
    ("label", Wants::Text),
    ("marker", Wants::Text),
    ("done", Wants::Nothing),
    ("notDone", Wants::Nothing),
    ("overdue", Wants::Nothing),
    ("dueWithin", Wants::Number),
    ("progressBelow", Wants::Number),
    ("priorityAtMost", Wants::Number),
    ("costOver", Wants::Number),
    ("hoursOver", Wants::Number),
    ("level", Wants::Number),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Text,
    Number,
    Nothing,
}

#[derive(Clone, Debug)]
enum When {
    Title(String),
    Label(String),
    Marker(String),
    Done(bool),
    Overdue,
    DueWithin(f64),
    ProgressBelow(f64),
    PriorityAtMost(f64),
    CostOver(f64),
    HoursOver(f64),
    Level(f64),
}

#[derive(Clone, Debug)]
struct Rule {
    /// 在文件里是第几条。
    index: usize,
    when: When,
    fill: Option<Color>,
    text: Option<Color>,
    border: Option<Color>,
}

pub(crate) struct Rules {
    list: Vec<Rule>,
    totals: HashMap<TopicKey, Numbers>,
    today: u64,
}

/// 这张画布有没有规则。有的话，改一个标题也可能让颜色变，排版不能只更新一处。
pub fn has_rules(doc: &Document, sheet: usize) -> bool {
    doc.sheets()
        .get(sheet)
        .and_then(|s| extension(&s.extra, RULES)?.get("list")?.as_array())
        .is_some_and(|l| !l.is_empty())
}

fn parse((index, rule): (usize, &Value)) -> Option<Rule> {
    let text = || {
        rule.get("value")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
    };
    let number = || rule.get("value").and_then(Value::as_f64);
    let color = |key: &str| rule.get(key).and_then(Value::as_str).and_then(Color::parse);
    Some(Rule {
        index,
        when: match rule.get("when")?.as_str()? {
            "titleContains" => When::Title(text()?),
            "label" => When::Label(text()?),
            "marker" => When::Marker(text()?),
            "done" => When::Done(true),
            "notDone" => When::Done(false),
            "overdue" => When::Overdue,
            "dueWithin" => When::DueWithin(number()?),
            "progressBelow" => When::ProgressBelow(number()?),
            "priorityAtMost" => When::PriorityAtMost(number()?),
            "costOver" => When::CostOver(number()?),
            "hoursOver" => When::HoursOver(number()?),
            "level" => When::Level(number()?),
            _ => return None,
        },
        fill: color("fill"),
        text: color("text"),
        border: color("border"),
    })
}

/// 每个主题现在按第几条规则变色，没对上的不列。
pub fn matches(doc: &Document, sheet: usize) -> Vec<(usize, TopicKey)> {
    let (Some(rules), Some(entry)) = (Rules::of(doc, sheet), doc.sheets().get(sheet)) else {
        return Vec::new();
    };
    doc.walk(entry.root)
        .filter_map(|key| {
            let topic = doc.topic(key)?;
            let rule = rules.rule_for(key, topic, doc.depth(key))?;
            Some((rule.index, key))
        })
        .collect()
}

/// 任务的完成情况：没有任务为 `None`。
fn done(task: Option<&Value>) -> Option<bool> {
    let task = task?;
    let status = task.get("status").and_then(Value::as_str);
    let progress = task.get("progress").and_then(Value::as_f64);
    if status.is_none() && progress.is_none() {
        return None;
    }
    Some(status == Some("done") || progress.is_some_and(|p| p >= 1.0))
}

impl Rules {
    pub(crate) fn of(doc: &Document, sheet: usize) -> Option<Self> {
        let entry = doc.sheets().get(sheet)?;
        let list: Vec<Rule> = extension(&entry.extra, RULES)?
            .get("list")?
            .as_array()?
            .iter()
            .enumerate()
            .filter_map(parse)
            .collect();
        if list.is_empty() {
            return None;
        }
        let sums = list
            .iter()
            .any(|r| matches!(r.when, When::CostOver(_) | When::HoursOver(_)));
        // 任务日期按 UTC 的零点存，这里也按 UTC 的日子比，东八区早上八点前会晚一天变色。
        let today = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() / 86_400);
        Some(Self {
            list,
            totals: if sums {
                numbers::totals(doc, entry.root)
            } else {
                HashMap::new()
            },
            today,
        })
    }

    fn matches(&self, when: &When, key: TopicKey, topic: &Topic, depth: usize) -> bool {
        let task = || extension(&topic.extra, "org.xmind.ui.task");
        let list = |field: &str| topic.extra.get(field).and_then(Value::as_array);
        let due = || {
            task()
                .and_then(|t| t.get("due"))
                .and_then(Value::as_u64)
                .map(|ms| ms / DAY_MS)
                .filter(|_| done(task()) != Some(true))
        };
        let total = || self.totals.get(&key).copied().unwrap_or_default();
        match when {
            When::Title(part) => topic.title_str().to_lowercase().contains(part),
            When::Label(name) => list("labels").is_some_and(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .any(|s| s.trim().to_lowercase() == *name)
            }),
            When::Marker(id) => list("markers").is_some_and(|l| {
                l.iter()
                    .filter_map(|m| m.get("markerId")?.as_str())
                    .any(|m| m.to_lowercase() == *id)
            }),
            When::Done(want) => done(task()) == Some(*want),
            When::Overdue => due().is_some_and(|day| day < self.today),
            When::DueWithin(days) => {
                due().is_some_and(|day| day >= self.today && (day - self.today) as f64 <= *days)
            }
            When::ProgressBelow(percent) => {
                done(task()) == Some(false)
                    && task()
                        .and_then(|t| t.get("progress"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        * 100.0
                        < *percent
            }
            When::PriorityAtMost(n) => task()
                .and_then(|t| t.get("priority"))
                .and_then(Value::as_f64)
                .is_some_and(|p| p >= 1.0 && p <= *n),
            When::CostOver(n) => total().cost.is_some_and(|c| c > *n),
            When::HoursOver(n) => total().hours.is_some_and(|h| h > *n),
            When::Level(n) => depth as f64 == *n,
        }
    }

    fn rule_for(&self, key: TopicKey, topic: &Topic, depth: usize) -> Option<&Rule> {
        self.list
            .iter()
            .find(|r| self.matches(&r.when, key, topic, depth))
    }

    pub(crate) fn paint(&self, key: TopicKey, topic: &Topic, depth: usize, style: &mut TopicStyle) {
        let Some(rule) = self.rule_for(key, topic, depth) else {
            return;
        };
        if let Some(fill) = rule.fill {
            style.fill = Some(fill);
            // 下划线式主题没有可以填色的盒子，换成圆角矩形。
            if style.shape == Shape::Underline {
                style.shape = Shape::RoundedRect;
                style.border_width = 0.0;
            }
            // 没指定文字颜色时，挑看得清的。
            let light =
                0.299 * f32::from(fill.r) + 0.587 * f32::from(fill.g) + 0.114 * f32::from(fill.b);
            let dark_text = light > 150.0;
            style.text_color = if dark_text {
                Color {
                    r: 0x22,
                    g: 0x22,
                    b: 0x22,
                    a: 255,
                }
            } else {
                Color {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                }
            };
        }
        if let Some(border) = rule.border {
            style.border_color = Some(border);
            style.border_width = style.border_width.max(2.0);
        }
        if let Some(text) = rule.text {
            style.text_color = text;
        }
    }
}
