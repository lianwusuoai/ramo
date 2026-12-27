//! 修复时逐个主题检查：编号、子主题列表、包内资源、概要范围、链接和关系线。

use super::repair::Fixer;
use serde_json::{Map, Value};

type Object = Map<String, Value>;

/// 从中心主题开始，对每个主题调用一次 `visit`，再往下走。
fn each_topic(root: &mut Object, mut visit: impl FnMut(&mut Object)) {
    let mut stack = vec![root];
    while let Some(topic) = stack.pop() {
        visit(topic);
        let Some(Value::Object(groups)) = topic.get_mut("children") else {
            continue;
        };
        for (_, list) in groups.iter_mut() {
            if let Value::Array(items) = list {
                stack.extend(items.iter_mut().rev().filter_map(Value::as_object_mut));
            }
        }
    }
}

fn missing_resource(value: &Value, fixer: &Fixer) -> Option<String> {
    super::clipboard::strings_from(vec![value])
        .filter_map(|text| text.strip_prefix("xap:"))
        .find(|name| !fixer.names.contains(*name))
        .map(str::to_owned)
}

/// 范围写成 `(起,止)`。看得懂而且超出子主题个数时才算坏。
fn beyond(item: &Value, children: usize) -> bool {
    let range = item.get("range").and_then(Value::as_str).unwrap_or("");
    let inner = range.trim_start_matches('(').trim_end_matches(')');
    inner
        .split_once(',')
        .and_then(|(_, end)| end.trim().parse::<usize>().ok())
        .is_some_and(|end| end >= children)
}

impl Fixer {
    pub(super) fn sheet(&mut self, sheet: &mut Object) {
        self.id(sheet, "画布");
        if let Some(markers) = sheet.get_mut("legend").and_then(|l| l.get_mut("markers"))
            && markers.is_array()
        {
            *markers = Value::Object(Object::new());
            let note = "将 legend.markers 空数组修正为空对象";
            self.actions.push(note.into());
        }
        if let Some(Value::Object(root)) = sheet.get_mut("rootTopic") {
            each_topic(root, |topic| self.topic(topic));
        }
    }

    fn topic(&mut self, topic: &mut Object) {
        self.id(topic, "主题");
        self.children(topic);
        self.resources(topic);
        let count = topic
            .get("children")
            .and_then(|c| c.get("attached"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        for (field, what) in [("summaries", "概要"), ("boundaries", "外框")] {
            let Some(Value::Array(items)) = topic.get_mut(field) else {
                continue;
            };
            let before = items.len();
            items.retain(|item| item.is_object() && !beyond(item, count));
            if items.len() < before {
                let lost = before - items.len();
                self.losses.push(format!("丢弃 {lost} 个范围不对的{what}"));
            }
            for item in items.iter().filter_map(|i| i.get("id")?.as_str()) {
                self.ids.insert(item.to_owned());
            }
        }
    }

    fn children(&mut self, topic: &mut Object) {
        let Some(children) = topic.get_mut("children") else {
            return;
        };
        let Value::Object(groups) = children else {
            topic.shift_remove("children");
            self.losses.push("丢弃无法识别的子主题列表".into());
            return;
        };
        for (_, list) in groups.iter_mut() {
            let Value::Array(items) = list else {
                *list = Value::Array(Vec::new());
                self.losses.push("丢弃无法识别的子主题列表".into());
                continue;
            };
            let before = items.len();
            // 断在刚开了个头的地方，会留下一个空对象。
            items.retain(|item| item.as_object().is_some_and(|map| !map.is_empty()));
            for _ in items.len()..before {
                self.losses.push("丢弃非对象类型的损坏子主题".into());
            }
        }
    }

    /// 指向包里已经没有的文件的图片、附件和扩展，留着只会报错。
    fn resources(&mut self, topic: &mut Object) {
        for (field, what) in [("href", "附件"), ("image", "图片")] {
            let lost = topic.get(field).and_then(|v| missing_resource(v, self));
            if let Some(name) = lost {
                topic.shift_remove(field);
                self.losses
                    .push(format!("清除丢失包内{what}的断链引用：xap:{name}"));
            }
        }
        if let Some(Value::Array(list)) = topic.get_mut("extensions") {
            let mut lost = Vec::new();
            list.retain(|item| match missing_resource(item, self) {
                Some(name) => {
                    lost.push(format!("清除引用丢失文件的附加内容：xap:{name}"));
                    false
                }
                None => true,
            });
            self.losses.append(&mut lost);
        }
    }

    /// 所有画布的编号都收齐以后，再清掉指向不存在主题的链接和关系线。
    pub(super) fn references(&mut self, sheet: &mut Object) {
        if let Some(Value::Object(root)) = sheet.get_mut("rootTopic") {
            each_topic(root, |topic| {
                let href = topic.get("href").and_then(Value::as_str);
                let Some(target) = href.and_then(|h| h.strip_prefix("xmind:#")) else {
                    return;
                };
                if !self.ids.contains(target) {
                    self.losses
                        .push(format!("清除指向已丢失主题的链接：{target}"));
                    topic.shift_remove("href");
                }
            });
        }
        let Some(Value::Array(lines)) = sheet.get_mut("relationships") else {
            return;
        };
        let mut lost = Vec::new();
        lines.retain(|line| {
            let whole = ["end1Id", "end2Id"].iter().all(|end| {
                let id = line.get(end).and_then(Value::as_str);
                id.is_some_and(|id| self.ids.contains(id))
            });
            if !whole {
                let id = line.get("id").and_then(Value::as_str);
                lost.push(format!(
                    "丢弃端点缺失的关系线 {}",
                    id.unwrap_or("（无编号）")
                ));
            }
            whole
        });
        self.losses.append(&mut lost);
    }
}
