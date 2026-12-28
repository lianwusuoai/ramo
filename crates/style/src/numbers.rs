//! 花费和工时：每个主题可以填自己的，上级自动合计。
//!
//! 存在主题扩展 `ramo.numbers`：`{"cost": 120.5, "hours": 3}`；画布扩展同名，存货币符号和
//! 要不要显示：`{"currency": "¥", "hidden": true}`。扩展按 provider 区分是原版的格式
//! （docs/format/02 §13），这个 provider 是千枝自己的；原版会不会显示、另存后留不留，
//! 未经原版确认。

use mm_model::{Document, Extra, TopicKey};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const NUMBERS: &str = "ramo.numbers";
pub const SYNC: &str = "ramo.sync";

/// 取某个 provider 的扩展内容。
pub fn extension<'a>(extra: &'a Extra, provider: &str) -> Option<&'a Value> {
    extra
        .get("extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some(provider))?
        .get("content")
}

/// 同步主题所属的组。
pub fn sync_group(extra: &Extra) -> Option<&str> {
    extension(extra, SYNC)?.get("group")?.as_str()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numbers {
    pub cost: Option<f64>,
    pub hours: Option<f64>,
}

impl Numbers {
    pub fn is_empty(self) -> bool {
        self.cost.is_none() && self.hours.is_none()
    }

    pub fn add(&mut self, other: Numbers) {
        let sum = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
        };
        self.cost = sum(self.cost, other.cost);
        self.hours = sum(self.hours, other.hours);
    }
}

/// 主题自己填的数。
pub fn own(extra: &Extra) -> Numbers {
    let content = extension(extra, NUMBERS);
    let number = |key: &str| {
        content
            .and_then(|c| c.get(key))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
    };
    Numbers {
        cost: number("cost"),
        hours: number("hours"),
    }
}

/// `root` 下面有没有填过数。
pub fn any(doc: &Document, root: TopicKey) -> bool {
    doc.walk(root)
        .filter_map(|k| doc.topic(k))
        .any(|t| !t.extra.is_empty() && !own(&t.extra).is_empty())
}

/// 每个主题连同下级的合计，只收有数的。同步主题放了几处，在同一个上级里只算一次。
pub fn totals(doc: &Document, root: TopicKey) -> HashMap<TopicKey, Numbers> {
    let mut out: HashMap<TopicKey, Numbers> = HashMap::new();
    let mut counted: HashSet<(TopicKey, &str)> = HashSet::new();
    let order: Vec<TopicKey> = doc.walk(root).collect();
    // 不同步的数：先序倒着走，每个主题加给上一级。
    for &key in order.iter().rev() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        if sync_group(&topic.extra).is_none() {
            let mine = own(&topic.extra);
            if !mine.is_empty() {
                out.entry(key).or_default().add(mine);
            }
        }
        if key != root
            && let Some(sum) = out.get(&key).copied()
            && let Some(parent) = topic.parent()
        {
            out.entry(parent).or_default().add(sum);
        }
    }
    for &key in &order {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let (Some(group), mine) = (sync_group(&topic.extra), own(&topic.extra)) else {
            continue;
        };
        if mine.is_empty() {
            continue;
        }
        let mut at = Some(key);
        while let Some(here) = at {
            if counted.insert((here, group)) {
                out.entry(here).or_default().add(mine);
            }
            at = if here == root {
                None
            } else {
                doc.topic(here).and_then(|t| t.parent())
            };
        }
    }
    out
}

/// 最多两位小数，整数部分加千位分隔。
pub fn plain(value: f64) -> String {
    let text = format!("{:.2}", value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if value < 0.0 && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    out
}

/// 主题下面那一行，例如 `¥1,200 · 8h`；含下级的合计前面加 Σ。
pub fn line(total: Numbers, own: Numbers, currency: &str) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(cost) = total.cost {
        parts.push(format!("{currency}{}", plain(cost)));
    }
    if let Some(hours) = total.hours {
        parts.push(format!("{}h", plain(hours)));
    }
    if parts.is_empty() {
        return None;
    }
    let text = parts.join(" · ");
    Some(if total == own {
        text
    } else {
        format!("Σ {text}")
    })
}

/// 画布设置：货币符号；关掉显示时为 `None`。
pub fn currency(sheet: &Extra) -> Option<&str> {
    let content = extension(sheet, NUMBERS);
    if content
        .and_then(|c| c.get("hidden"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return None;
    }
    Some(
        content
            .and_then(|c| c.get("currency"))
            .and_then(Value::as_str)
            .unwrap_or("¥"),
    )
}

/// 主题自动宽度的下限和上限：`{"min": 80, "max": 400}`，缺的一边不限。
pub const WIDTH_RANGE: &str = "ramo.widthRange";

pub fn width_range(extra: &Extra) -> (Option<f32>, Option<f32>) {
    let content = extension(extra, WIDTH_RANGE);
    let side = |name: &str| {
        let value = content?.get(name)?.as_f64()?;
        (1.0..=3000.0).contains(&value).then_some(value as f32)
    };
    (side("min"), side("max"))
}
