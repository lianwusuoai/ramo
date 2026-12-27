//! 标签分类和颜色，按画布存。
//!
//! 主题上的标签还是文件里原来的 `labels` 文字数组，不改写法；分类和颜色存在画布扩展
//! `ramo.labels`：
//! `{"groups": [{"name": "项目/阶段", "labels": ["设计"], "fill": "#…", "text": "#…"}],
//!   "styles": {"急": {"fill": "#…"}}, "order": "count"}`。
//! 分类名里的 `/` 分出上下级；标签自己没有颜色时用所在分类的，再没有就往上级找。
//! provider 是千枝自己的，原版看不到分类和颜色（未经原版确认）。

use crate::Color;
use crate::numbers::extension;
use mm_model::Extra;
use serde_json::Value;
use std::collections::HashMap;

pub const LABELS: &str = "ramo.labels";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paint {
    pub fill: Option<Color>,
    pub text: Option<Color>,
}

impl Paint {
    fn of(value: &Value) -> Self {
        let color = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .and_then(Color::parse)
        };
        Self {
            fill: color("fill"),
            text: color("text"),
        }
    }

    fn or(self, other: Paint) -> Paint {
        Paint {
            fill: self.fill.or(other.fill),
            text: self.text.or(other.text),
        }
    }

    /// 底色上的字：没指定就挑看得清的。
    pub fn ink(self) -> Option<Color> {
        let dark = Color::rgb(0x22, 0x22, 0x22);
        self.text
            .or_else(|| Some(Color::readable_on(self.fill?, &[Color::WHITE, dark])))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub labels: Vec<String>,
    pub paint: Paint,
}

/// 一张画布的标签设置。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub groups: Vec<Group>,
    styles: HashMap<String, Paint>,
    /// 按使用次数排，否则按名字。
    pub by_count: bool,
}

/// `path` 是不是 `top` 本身或者它的下级分类。
pub fn within(path: &str, top: &str) -> bool {
    path.strip_prefix(top)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Book {
    pub fn of(sheet: &Extra) -> Self {
        let Some(content) = extension(sheet, LABELS) else {
            return Self::default();
        };
        let array = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
        let group = |g: &Value| {
            Some(Group {
                name: g.get("name")?.as_str()?.to_owned(),
                labels: array(g.get("labels"))
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                paint: Paint::of(g),
            })
        };
        Self {
            groups: array(content.get("groups"))
                .iter()
                .filter_map(group)
                .collect(),
            styles: content
                .get("styles")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(name, v)| (name.clone(), Paint::of(v)))
                .collect(),
            by_count: content.get("order").and_then(Value::as_str) == Some("count"),
        }
    }

    pub fn group_of(&self, label: &str) -> Option<&str> {
        self.groups
            .iter()
            .find(|g| g.labels.iter().any(|l| l == label))
            .map(|g| g.name.as_str())
    }

    /// 标签是不是归在这个分类或它的下级里。
    pub fn is_in(&self, label: &str, group: &str) -> bool {
        self.group_of(label).is_some_and(|path| within(path, group))
    }

    pub fn paint(&self, label: &str) -> Paint {
        let mut paint = self.styles.get(label).copied().unwrap_or_default();
        let mut path = self.group_of(label);
        while let Some(name) = path {
            if let Some(group) = self.groups.iter().find(|g| g.name == name) {
                paint = paint.or(group.paint);
            }
            path = name.rsplit_once('/').map(|(up, _)| up);
        }
        paint
    }
}
