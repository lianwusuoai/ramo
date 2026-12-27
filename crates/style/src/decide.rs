//! 帮我选：一个主题下面的几个子主题是候选，按看重的几条打分，分数最高的亮起来。
//!
//! 看重什么存在上级主题的扩展 `ramo.decision`：
//! `{"criteria": [{"id": "c1", "name": "价格", "weight": 5}]}`；
//! 每个候选的分数存在它自己的扩展 `ramo.score`：`{"c1": 4}`，这样挪动、复制候选时分数跟着走。
//! 重要程度 0–10，分数 0–5。原版会不会原样保留，未经原版确认。

use crate::numbers::extension;
use crate::{Color, Shape, TopicStyle};
use mm_model::{Document, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

pub const DECISION: &str = "ramo.decision";
pub const SCORE: &str = "ramo.score";
pub const MAX_WEIGHT: f64 = 10.0;
pub const MAX_SCORE: f64 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Criterion {
    pub id: String,
    pub name: String,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub topic: TopicKey,
    /// 和 `criteria` 一一对应，没打分的为 `None`。
    pub scores: Vec<Option<f64>>,
}

/// 一次选择：看重什么、有哪几个候选。
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub criteria: Vec<Criterion>,
    pub choices: Vec<Choice>,
}

/// 某一条的重要程度改成多少，结果就会换人。
#[derive(Clone, Debug, PartialEq)]
pub struct Flip {
    /// 第几条。
    pub criterion: usize,
    pub weight: f64,
    pub winner: TopicKey,
}

impl Decision {
    /// 这个主题下面在做选择时给出内容。
    pub fn of(doc: &Document, topic: TopicKey) -> Option<Decision> {
        let node = doc.topic(topic)?;
        let within = |v: Option<&Value>, max: f64| {
            v.and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map(|n| n.clamp(0.0, max))
        };
        let criteria: Vec<Criterion> = extension(&node.extra, DECISION)?
            .get("criteria")?
            .as_array()?
            .iter()
            .filter_map(|c| {
                Some(Criterion {
                    id: c.get("id")?.as_str()?.to_owned(),
                    name: c.get("name")?.as_str()?.to_owned(),
                    weight: within(c.get("weight"), MAX_WEIGHT)?,
                })
            })
            .collect();
        let choices = node
            .children()
            .iter()
            .filter_map(|&key| {
                let own = extension(&doc.topic(key)?.extra, SCORE);
                Some(Choice {
                    topic: key,
                    scores: criteria
                        .iter()
                        .map(|c| within(own.and_then(|o| o.get(&c.id)), MAX_SCORE))
                        .collect(),
                })
            })
            .collect();
        Some(Decision { criteria, choices })
    }

    /// 每个候选的总分，满分 5。没打的格子按 0 算。全都不看重时没有总分。
    pub fn totals(&self) -> Option<Vec<f64>> {
        let sum: f64 = self.criteria.iter().map(|c| c.weight).sum();
        (sum > 0.0).then(|| {
            self.choices
                .iter()
                .map(|choice| {
                    let points: f64 = self
                        .criteria
                        .iter()
                        .zip(&choice.scores)
                        .map(|(c, s)| c.weight * s.unwrap_or(0.0))
                        .sum();
                    points / sum
                })
                .collect()
        })
    }

    /// 还有几个格子没打分。
    pub fn missing(&self) -> usize {
        self.choices
            .iter()
            .flat_map(|c| &c.scores)
            .filter(|s| s.is_none())
            .count()
    }

    /// 分数最高的候选（下标），并列时不止一个。都没得分就没有。
    pub fn winners(&self) -> Vec<usize> {
        let Some(totals) = self.totals() else {
            return Vec::new();
        };
        let best = totals.iter().copied().fold(0.0, f64::max);
        if best <= 0.0 {
            return Vec::new();
        }
        totals
            .iter()
            .enumerate()
            .filter(|(_, t)| best - **t < 1e-9)
            .map(|(i, _)| i)
            .collect()
    }

    /// 单独改哪一条的重要程度会让结果换人，每条给出离现在最近的一档。
    /// 现在就并列的不算，谁赢本来就没定。
    pub fn flips(&self) -> Vec<Flip> {
        let now = self.winners();
        let [winner] = now[..] else {
            return Vec::new();
        };
        let mut trial = self.clone();
        let mut out = Vec::new();
        for i in 0..self.criteria.len() {
            let current = self.criteria[i].weight;
            let mut steps: Vec<f64> = (0..=MAX_WEIGHT as i32).map(f64::from).collect();
            steps.sort_by(|a, b| (a - current).abs().total_cmp(&(b - current).abs()));
            for weight in steps {
                trial.criteria[i].weight = weight;
                let then = trial.winners();
                if let Some(&first) = then.first()
                    && !then.contains(&winner)
                {
                    out.push(Flip {
                        criterion: i,
                        weight,
                        winner: self.choices[first].topic,
                    });
                    break;
                }
            }
            trial.criteria[i].weight = current;
        }
        out
    }
}

/// 画布上一个候选怎么标：总分，是不是赢家。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub total: f64,
    pub best: bool,
}

/// `root` 下面有没有在做选择。
pub fn any(doc: &Document, root: TopicKey) -> bool {
    doc.walk(root)
        .filter_map(|k| doc.topic(k))
        .any(|t| !t.extra.is_empty() && extension(&t.extra, DECISION).is_some())
}

/// `root` 下面全部候选的标法。
pub fn marks(doc: &Document, root: TopicKey) -> HashMap<TopicKey, Mark> {
    doc.walk(root)
        .flat_map(|key| marks_under(doc, key))
        .collect()
}

/// 一个主题的直接下级里各个候选的标法。
pub(crate) fn marks_under(doc: &Document, key: TopicKey) -> Vec<(TopicKey, Mark)> {
    let Some(decision) = doc
        .topic(key)
        .filter(|t| !t.extra.is_empty())
        .and_then(|_| Decision::of(doc, key))
    else {
        return Vec::new();
    };
    let winners = decision.winners();
    decision
        .totals()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, total)| {
            let best = winners.contains(&i);
            (decision.choices[i].topic, Mark { total, best })
        })
        .collect()
}

impl Mark {
    /// 主题下面那一行，赢家前面有星。
    pub fn line(self) -> String {
        let star = if self.best { "★ " } else { "" };
        format!("{star}{:.1} / {MAX_SCORE:.0}", self.total)
    }

    /// 赢家亮起来。
    pub(crate) fn paint(self, style: &mut TopicStyle) {
        if !self.best {
            return;
        }
        style.fill = Some(Color::rgb(0xff, 0xe0, 0x82));
        style.border_color = Some(Color::rgb(0xf5, 0x9f, 0x00));
        style.border_width = style.border_width.max(2.5);
        style.text_color = Color::rgb(0x3d, 0x2c, 0x00);
        style.own_text_color = true;
        // 下划线式主题没有可以填色的盒子。
        if style.shape == Shape::Underline {
            style.shape = Shape::RoundedRect;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(weights: &[f64], scores: &[&[f64]]) -> Decision {
        let mut doc = Document::default();
        Decision {
            criteria: weights
                .iter()
                .enumerate()
                .map(|(i, &weight)| Criterion {
                    id: format!("c{i}"),
                    name: String::new(),
                    weight,
                })
                .collect(),
            choices: scores
                .iter()
                .enumerate()
                .map(|(i, row)| Choice {
                    topic: doc
                        .create(mm_model::Topic::new(format!("t{i}"), None))
                        .unwrap(),
                    scores: row.iter().map(|&s| (s >= 0.0).then_some(s)).collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn weights_decide_and_the_nearest_flip_is_reported() {
        // 甲便宜，乙好用；看重好用多一点，乙赢。
        let d = decision(&[4.0, 6.0], &[&[5.0, 2.0], &[2.0, 5.0]]);
        assert_eq!(d.totals().unwrap(), [3.2, 3.8]);
        assert_eq!(d.winners(), [1]);
        let flips = d.flips();
        // 6 是平手，不算换人；7 才换。
        assert_eq!((flips[0].criterion, flips[0].weight), (0, 7.0));
        assert_eq!(flips[0].winner, d.choices[0].topic);
        assert_eq!((flips[1].criterion, flips[1].weight), (1, 3.0));
    }

    #[test]
    fn ties_blanks_and_zero_weights_never_invent_a_winner() {
        let tie = decision(&[5.0], &[&[3.0], &[3.0]]);
        assert_eq!(tie.winners(), [0, 1]);
        assert!(tie.flips().is_empty());
        let blank = decision(&[5.0], &[&[-1.0], &[-1.0]]);
        assert!(blank.winners().is_empty());
        assert_eq!(blank.missing(), 2);
        assert!(decision(&[0.0], &[&[3.0]]).winners().is_empty());
        // 处处都强的，怎么改也不会输。
        assert!(
            decision(&[5.0, 5.0], &[&[5.0, 5.0], &[1.0, 1.0]])
                .flips()
                .is_empty()
        );
    }
}
