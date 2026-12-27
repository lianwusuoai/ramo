//! 表格一行里标题以外的各列写进主题。认不出的值原样留在同名属性里，不猜。

use crate::table::{Cell, Table};
use crate::table_role::{Plan, Role};
use crate::table_value::{Order, stamp, typed};
use crate::{Builder, FieldValue, Node, is_web_link};

/// 一格里的几个名字。
fn names(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split([',', '，', ';', '；', '、', '\n'])
        .map(|s| s.trim().trim_start_matches('#').trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 完成没有，以及原文是不是只有这个意思（「进行中」不是，要另外留下）。
fn done(text: &str) -> Option<(bool, bool)> {
    Some(match text.trim().to_lowercase().as_str() {
        "已完成" | "完成" | "done" | "completed" | "是" | "yes" | "true" | "√" | "✓" => {
            (true, true)
        }
        "未完成" | "待办" | "待辦" | "未开始" | "未開始" | "todo" | "not started" | "否" | "no"
        | "false" => (false, true),
        "进行中" | "進行中" | "in progress" => (false, false),
        _ => return None,
    })
}

fn priority(text: &str) -> Option<u8> {
    match text.trim().to_lowercase().as_str() {
        "紧急" | "緊急" | "高" | "urgent" | "high" => Some(1),
        "中" | "medium" | "normal" => Some(2),
        "低" | "low" => Some(3),
        other => {
            let number = other.trim_start_matches('p').parse().ok();
            number.filter(|n| *n <= 9)
        }
    }
}

pub(crate) struct Rows<'a> {
    pub table: &'a Table,
    pub plan: &'a Plan,
    /// 每一列里日和月的先后。
    pub orders: Vec<Order>,
    /// 每一列里有没有大于 1 的数：进度列没有时 0.5 是一半，有时 50 是一半。
    pub above_one: Vec<bool>,
}

impl Rows<'_> {
    pub fn columns(&self, role: Role) -> impl Iterator<Item = usize> + '_ {
        let all = self.plan.columns.iter().enumerate();
        all.filter(move |(_, c)| c.1 == role).map(|(i, _)| i)
    }

    /// 某种内容的第一列在这一行的文字。
    pub fn text(&self, row: usize, role: Role) -> Option<String> {
        let text = self.table.cell(row, self.columns(role).next()?).text();
        (!text.trim().is_empty()).then(|| text.trim().to_owned())
    }

    /// 标题和层级以外的各列写进主题。
    pub fn fill(&self, row: usize, at: usize, out: &mut Builder) {
        let Some(node) = out.node_mut(at) else {
            return;
        };
        let mut notes = Vec::new();
        for (c, (name, role)) in self.plan.columns.iter().enumerate() {
            let url = self.table.links.get(&(row, c));
            if let Some(url) = url.filter(|_| node.link.is_none() && *role != Role::Skip) {
                node.link = Some(url.clone());
            }
            let raw = self.table.cell(row, c);
            if raw.is_empty() {
                continue;
            }
            let value = typed(raw, self.orders.get(c).copied().unwrap_or(Order::Unknown));
            let text = raw.text();
            let understood = match role {
                Role::Title | Role::Level | Role::Depth | Role::Parent | Role::Skip => true,
                Role::Note => {
                    notes.extend(text.lines().map(str::to_owned));
                    true
                }
                Role::Field => false,
                _ => self.put(node, *role, c, &value, &text),
            };
            if !understood {
                let value = match value {
                    Cell::Number(n) => FieldValue::Number(n),
                    other => FieldValue::Text(other.text()),
                };
                node.fields.push((name.clone(), value));
            }
        }
        for line in notes {
            out.note_line(at, line);
        }
    }
}

impl Rows<'_> {
    /// 写进主题自带的一项。认不出时返回假，由调用方留成属性。
    fn put(&self, node: &mut Node, role: Role, c: usize, value: &Cell, text: &str) -> bool {
        match role {
            Role::Label => {
                for label in names(text) {
                    if !node.labels.contains(&label) {
                        node.labels.push(label);
                    }
                }
                true
            }
            Role::Assignee => {
                // Project 会写成「张三[50%]」，方括号里是投入比例。
                let people = names(text).map(|n| match n.split_once('[') {
                    Some((who, _)) if !who.trim().is_empty() => who.trim().to_owned(),
                    _ => n,
                });
                node.task_mut().assignees = people.collect();
                true
            }
            Role::Start | Role::Due => put_date(node, role, value),
            Role::Progress => {
                let bare = text.trim().trim_end_matches(['%', '％']);
                let ratio = match value {
                    _ if bare.len() < text.trim().len() => {
                        bare.trim().parse().ok().map(|n: f64| n / 100.0)
                    }
                    Cell::Number(n) if self.above_one.get(c) == Some(&true) => Some(n / 100.0),
                    Cell::Number(n) => Some(*n),
                    _ => None,
                };
                let ratio = ratio.filter(|r| (0.0..=1.0).contains(r));
                if ratio.is_some() {
                    node.task_mut().progress = ratio;
                }
                ratio.is_some()
            }
            Role::Priority => {
                let level = priority(text);
                if level.is_some() {
                    node.task_mut().priority = level;
                }
                level.is_some()
            }
            Role::Status => {
                let found = done(text);
                node.todo = found.map(|f| f.0).or(node.todo);
                found.is_some_and(|f| f.1)
            }
            Role::Link if is_web_link(text) => {
                node.link = Some(text.trim().to_owned());
                true
            }
            _ => false,
        }
    }
}

/// 开始晚于截止时，后填的那个不写，留成属性。
fn put_date(node: &mut Node, role: Role, value: &Cell) -> bool {
    let Cell::Date(date) = value else {
        return false;
    };
    let Some(ms) = stamp(date) else {
        return false;
    };
    let old = node
        .task
        .as_ref()
        .map_or((None, None), |t| (t.start, t.due));
    let (start, due) = match role {
        Role::Start => (Some(ms), old.1),
        _ => (old.0, Some(ms)),
    };
    if matches!((start, due), (Some(s), Some(d)) if s > d) {
        return false;
    }
    let task = node.task_mut();
    (task.start, task.due) = (start, due);
    true
}
