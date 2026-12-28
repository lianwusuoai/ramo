//! 按条件自动变样式。规则存在画布扩展 `ramo.rules` 的 `list` 里，从上到下，先对上的生效。
//!
//! 条件和过滤用的是同一套（见 [`crate::conditions`]），有两种写法：
//! - 只有一个条件：`{"when": "titleContains", "value": "风险", "fill": "#FFE0E0", …}`；
//! - 组合条件：`{"if": {"all": […]}, "fill": "#FFE0E0", …}`。
//!
//! 能变的样式：`fill`、`text`、`border`（颜色），`bold`、`italic`、`strike`（真假），
//! `shape`、`borderWidth`、`borderPattern`、`line`（分支线颜色）、`lineWidth`、
//! `linePattern`，取值和主题自己的样式相同；`marker` 多画一个标记。
//!
//! 只改千枝画出来的样子（画布和导出），不写进主题自己的样式，所以条件不成立时自动变回来；
//! 原版打开时看不到。

use crate::conditions::{Condition, Facts};
use crate::numbers::extension;
use crate::{Color, LinePattern, Shape, TopicStyle, length, text};
use mm_model::{Document, Topic, TopicKey};
use serde_json::Value;

pub use crate::conditions::{CONDITIONS, Wants};

pub const RULES: &str = "ramo.rules";
/// 规则里写了主题 ID 时，只管那个主题和它的下级；那个主题删掉以后规则不再起作用。
pub const WITHIN: &str = "within";

/// 对上以后变成什么样，没写的不动。
#[derive(Clone, Debug, Default)]
struct Look {
    fill: Option<Color>,
    text: Option<Color>,
    border: Option<Color>,
    line: Option<Color>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    shape: Option<String>,
    border_width: Option<f32>,
    border_pattern: Option<LinePattern>,
    line_width: Option<f32>,
    line_pattern: Option<LinePattern>,
    marker: Option<String>,
}

#[derive(Clone, Debug)]
struct Rule {
    /// 在文件里是第几条。
    index: usize,
    when: Condition,
    /// 只管这个主题和它的下级，写的是主题 ID。
    within: Option<String>,
    look: Look,
}

pub(crate) struct Rules<'a> {
    doc: &'a Document,
    list: Vec<Rule>,
    facts: Facts<'a>,
}

/// 这张画布有没有规则。有的话，改一个标题也可能让样子变，排版不能只更新一处。
pub fn has_rules(doc: &Document, sheet: usize) -> bool {
    doc.sheets()
        .get(sheet)
        .and_then(|s| extension(&s.extra, RULES)?.get("list")?.as_array())
        .is_some_and(|l| !l.is_empty())
}

/// 规则的条件部分。
pub fn condition(rule: &Value) -> Result<Condition, String> {
    Condition::parse(rule.get("if").unwrap_or(rule))
}

fn parse((index, rule): (usize, &Value)) -> Option<Rule> {
    let written = |key: &str| rule.get(key).and_then(text);
    let color = |key: &str| Color::parse(&written(key)?);
    let on = |key: &str| rule.get(key).and_then(Value::as_bool);
    let size = |key: &str| length(&written(key)?).map(|w| w.clamp(0.0, 20.0));
    Some(Rule {
        index,
        // 看不懂的条件（例如更新的版本写的）整条跳过，数据原样留着。
        when: condition(rule).ok()?,
        within: written(WITHIN),
        look: Look {
            fill: color("fill"),
            text: color("text"),
            border: color("border"),
            line: color("line"),
            bold: on("bold"),
            italic: on("italic"),
            strike: on("strike"),
            shape: written("shape"),
            border_width: size("borderWidth"),
            border_pattern: written("borderPattern").map(|v| LinePattern::parse(&v)),
            line_width: size("lineWidth"),
            line_pattern: written("linePattern").map(|v| LinePattern::parse(&v)),
            marker: written("marker"),
        },
    })
}

/// 每个主题现在按第几条规则变样，没对上的不列。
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

impl<'a> Rules<'a> {
    pub(crate) fn of(doc: &'a Document, sheet: usize) -> Option<Self> {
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
        let conditions: Vec<&Condition> = list.iter().map(|r| &r.when).collect();
        let facts = Facts::of(doc, sheet, &conditions)?;
        Some(Self { doc, list, facts })
    }

    fn rule_for(&self, key: TopicKey, topic: &Topic, depth: usize) -> Option<&Rule> {
        self.list.iter().find(|r| {
            r.within.as_deref().is_none_or(|id| self.covers(id, key))
                && r.when.matches(&self.facts, key, topic, depth)
        })
    }

    /// `key` 是不是 ID 为 `id` 的主题，或者它的下级。
    fn covers(&self, id: &str, key: TopicKey) -> bool {
        let Some(top) = self.doc.find(id) else {
            return false;
        };
        let up = |k: &TopicKey| self.doc.topic(*k)?.parent();
        std::iter::successors(Some(key), up).any(|k| k == top)
    }

    pub(crate) fn paint(
        &self,
        key: TopicKey,
        topic: &Topic,
        depth: usize,
        style: &mut std::sync::Arc<TopicStyle>,
    ) {
        if let Some(rule) = self.rule_for(key, topic, depth) {
            rule.look.paint(std::sync::Arc::make_mut(style));
        }
    }
}

impl Look {
    fn paint(&self, style: &mut TopicStyle) {
        if let Some(shape) = &self.shape {
            style.shape = Shape::parse(shape);
            style.shape_id.clone_from(shape);
        }
        if let Some(fill) = self.fill {
            style.fill = Some(fill);
            // 下划线式主题没有可以填色的盒子，换成圆角矩形。
            if style.shape == Shape::Underline {
                style.shape = Shape::RoundedRect;
                style.border_width = 0.0;
            }
            // 没指定文字颜色时，挑看得清的。
            let light =
                0.299 * f32::from(fill.r) + 0.587 * f32::from(fill.g) + 0.114 * f32::from(fill.b);
            style.own_text_color = true;
            style.text_color = if light > 150.0 {
                Color::rgb(0x22, 0x22, 0x22)
            } else {
                Color::WHITE
            };
        }
        if let Some(border) = self.border {
            style.border_color = Some(border);
            style.border_width = style.border_width.max(2.0);
        }
        if let Some(width) = self.border_width {
            style.border_width = width;
            // 原来没有边框颜色时用分支线的，不然加了粗细也看不见。
            style.border_color = style.border_color.or(Some(style.line_color));
        }
        if let Some(pattern) = self.border_pattern {
            style.border_pattern = pattern;
        }
        if let Some(line) = self.line {
            style.line_color = line;
        }
        if let Some(width) = self.line_width {
            style.line_width = width;
        }
        if let Some(pattern) = self.line_pattern {
            style.line_pattern = pattern;
        }
        if let Some(text) = self.text {
            style.text_color = text;
            style.own_text_color = false;
        }
        if let Some(bold) = self.bold {
            style.bold = bold;
            style.weight = if bold { 700 } else { 400 };
        }
        style.italic = self.italic.unwrap_or(style.italic);
        style.strike = self.strike.unwrap_or(style.strike);
        style.extra_markers.extend(self.marker.clone());
    }
}
