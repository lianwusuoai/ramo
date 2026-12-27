//! 一套共用的条件：过滤、一次选中、批量改、按条件变样式都用它。
//!
//! 写成 JSON。单个条件是 `{"when": "titleContains", "value": "风险"}`，用
//! `{"all": […]}`（且）、`{"any": […]}`（或）、`{"not": …}`（反过来）组合，可以套几层；
//! 直接写一个数组等于 `all`。单个条件还能加：`"not": true` 反过来，`"case": true` 区分大小写，
//! `"word": true` 只认整个单词，`"loose": true` 忽略重音和汉字之间的空格。
//! 有哪些条件、各要填什么，见 [`CONDITIONS`]。

mod leaf;

pub use leaf::{CONDITIONS, Wants, assignees, done, note, wants};

use crate::dates;
use crate::labels::Book;
use crate::numbers::{self, Numbers};
use leaf::Leaf;
use mm_model::{Document, Topic, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

/// 一组条件最多多少个，防止有人塞进来一份巨大的。
const MAX_NODES: usize = 200;

/// 主题的创建和修改时间，1970 年起的毫秒数。
pub type Times = HashMap<TopicKey, (i64, i64)>;

#[derive(Clone, Debug)]
enum Node {
    Leaf(Box<Leaf>),
    All(usize),
    Any(usize),
    Not,
}

/// 解析好的条件，后缀写法。
#[derive(Clone, Debug)]
pub struct Condition(Vec<Node>);

/// 判断条件要用到的现成数据，一张画布算一次。
pub struct Facts<'a> {
    doc: &'a Document,
    totals: HashMap<TopicKey, Numbers>,
    today: i64,
    book: Book,
    times: Option<&'a Times>,
    now: i64,
}

impl<'a> Facts<'a> {
    pub fn of(doc: &'a Document, sheet: usize, conditions: &[&Condition]) -> Option<Self> {
        let entry = doc.sheets().get(sheet)?;
        let sums = conditions
            .iter()
            .any(|c| c.uses(&["costOver", "hoursOver"]));
        Some(Self {
            doc,
            totals: if sums {
                numbers::totals(doc, entry.root)
            } else {
                HashMap::new()
            },
            today: i64::try_from(dates::today()).unwrap_or(0),
            book: Book::of(&entry.extra),
            times: None,
            now: 0,
        })
    }

    /// 补上主题的创建和修改时间，由会话层提供。
    pub fn with_times(mut self, times: &'a Times, now: i64) -> Self {
        self.times = Some(times);
        self.now = now;
        self
    }
}

const SHAPE: &str = "条件要写成 {\"when\": …}、{\"all\": […]}、{\"any\": […]} 或 {\"not\": …}";

/// 一个 JSON 值是哪种写法。
enum Written<'v> {
    Group(&'v Vec<Value>, fn(usize) -> Node),
    Not(&'v Value),
    One(Leaf),
}

fn read(value: &Value) -> Result<Written<'_>, String> {
    if let Value::Array(list) = value {
        return Ok(Written::Group(list, Node::All));
    }
    let map = value.as_object().ok_or(SHAPE)?;
    let given = ["all", "any", "when"].map(|k| map.get(k));
    match (given, map.get("not")) {
        ([Some(Value::Array(list)), None, None], None) => Ok(Written::Group(list, Node::All)),
        ([None, Some(Value::Array(list)), None], None) => Ok(Written::Group(list, Node::Any)),
        ([None, None, None], Some(inner)) => Ok(Written::Not(inner)),
        ([None, None, Some(Value::String(id))], None | Some(Value::Bool(_))) => {
            Leaf::read(map, id).map(Written::One)
        }
        _ => Err(SHAPE.into()),
    }
}

impl Condition {
    /// 读条件。写得不对时说明哪里不对。
    pub fn parse(value: &Value) -> Result<Self, String> {
        enum Step<'v> {
            Read(&'v Value),
            Put(Node),
        }
        let mut out = Vec::new();
        let mut steps = vec![Step::Read(value)];
        while let Some(step) = steps.pop() {
            match step {
                Step::Put(node) => out.push(node),
                Step::Read(value) => match read(value)? {
                    Written::One(leaf) => out.push(Node::Leaf(Box::new(leaf))),
                    Written::Not(inner) => {
                        steps.extend([Step::Put(Node::Not), Step::Read(inner)]);
                    }
                    Written::Group(list, _) if list.is_empty() => {
                        return Err("条件组里至少要有一个条件".into());
                    }
                    Written::Group(list, node) => {
                        steps.push(Step::Put(node(list.len())));
                        steps.extend(list.iter().take(MAX_NODES).map(Step::Read));
                    }
                },
            }
            if out.len() + steps.len() > MAX_NODES {
                return Err(format!("条件太多了，最多 {MAX_NODES} 个"));
            }
        }
        Ok(Condition(out))
    }

    /// 有没有用到这几种条件里的任何一种。
    pub fn uses(&self, ids: &[&str]) -> bool {
        self.0
            .iter()
            .any(|n| matches!(n, Node::Leaf(leaf) if ids.contains(&leaf.id)))
    }

    pub fn matches(&self, facts: &Facts, key: TopicKey, topic: &Topic, depth: usize) -> bool {
        let mut held: Vec<bool> = Vec::new();
        for node in &self.0 {
            let value = match node {
                Node::Leaf(leaf) => leaf.matches(facts, key, topic, depth),
                Node::Not => !held.pop().unwrap_or(true),
                Node::All(n) => {
                    let from = held.len().saturating_sub(*n);
                    held.drain(from..).fold(true, |a, b| a && b)
                }
                Node::Any(n) => {
                    let from = held.len().saturating_sub(*n);
                    held.drain(from..).fold(false, |a, b| a || b)
                }
            };
            held.push(value);
        }
        held.pop().unwrap_or(false)
    }

    /// `root` 下面对上的主题，按大纲顺序，包括折叠起来的、自由主题和概要。
    pub fn hits(&self, facts: &Facts, root: TopicKey) -> Vec<TopicKey> {
        let doc = facts.doc;
        let mut out = Vec::new();
        let mut stack = vec![(root, doc.depth(root))];
        while let Some((key, depth)) = stack.pop() {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            if self.matches(facts, key, topic, depth) {
                out.push(key);
            }
            for group in topic.aux().iter().rev() {
                stack.extend(group.items.iter().rev().map(|k| (*k, depth + 1)));
            }
            stack.extend(topic.children().iter().rev().map(|k| (*k, depth + 1)));
        }
        out
    }
}
