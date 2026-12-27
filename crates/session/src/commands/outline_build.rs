//! 把导入得到的主题树建成主题：富文本标题、链接、待办、备注，以及挂到已有主题下面。

use crate::{CommandError, Session};
use mm_format_xmind::{DEFAULT_STRUCTURE, root_topic_extra};
use mm_import::{FieldValue, Node, Outline, Span};
use mm_model::{Op, Topic, TopicKey};
use serde_json::{Map, Value, json};

const TASK: &str = "org.xmind.ui.task";
/// 自定义属性，存法见 A 批 `mm_style::fields`：`{"list": [{"name", "value"}]}`。
const FIELDS: &str = "ramo.fields";
const MARK_COLOR: &str = "#FFF176";

/// 富文本标题的各段，写法同 `text.richTitle`。
fn runs(spans: &[Span]) -> Value {
    let run = |span: &Span| {
        let mut run = Map::new();
        run.insert("text".into(), json!(span.text));
        let mut put = |on: bool, key: &str, value: &str| {
            if on {
                run.insert(key.into(), json!(value));
            }
        };
        put(span.bold, "fo:font-weight", "bold");
        put(span.italic, "fo:font-style", "italic");
        put(span.strike, "fo:text-decoration", "line-through");
        put(span.code, "fo:font-family", "monospace");
        put(span.mark, "fo:background-color", MARK_COLOR);
        Value::Object(run)
    };
    Value::Array(spans.iter().map(run).collect())
}

/// 按导入的一个节点生成还没接入文档的主题。
pub(super) fn topic_of(node: &Node, is_root: bool, has_children: bool) -> Topic {
    let mut topic = Topic::new(String::new(), Some(node.title.clone()));
    if is_root {
        topic.structure = Some(DEFAULT_STRUCTURE.into());
        topic.extra = root_topic_extra();
    }
    topic.folded = node.folded && has_children;
    let extra = &mut topic.extra;
    if node.spans.iter().any(Span::is_styled) {
        extra.insert("attributedTitle".into(), runs(&node.spans));
    }
    if let Some(note) = &node.note {
        // 与 insert.note 写法相同：只写纯文本（docs/format/02 §10）。
        extra.insert("notes".into(), json!({ "plain": { "content": note } }));
    }
    let mut links = Vec::new();
    let mut at = 0;
    for span in &node.spans {
        if let Some(url) = span
            .link
            .as_deref()
            .filter(|u| mm_layout::valid_title_url(u))
        {
            links.push(json!({"at":at, "text":span.text, "url":url}));
        }
        at += span.text.chars().count();
    }
    if !node.spans.iter().any(|s| s.link.is_some())
        && let Some(link) = &node.link
    {
        extra.insert("href".into(), json!(link));
    }
    if !node.labels.is_empty() {
        extra.insert("labels".into(), json!(node.labels));
    }
    let mut extensions = Vec::new();
    if node.todo.is_some() || node.task.is_some() {
        extensions.push(json!({ "provider": TASK, "content": task_of(node) }));
    }
    if !node.fields.is_empty() {
        let list: Vec<Value> = node
            .fields
            .iter()
            .map(|(name, value)| match value {
                FieldValue::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => {
                    json!({ "name": name, "value": *n as i64 })
                }
                FieldValue::Number(n) => json!({ "name": name, "value": n }),
                FieldValue::Text(t) => json!({ "name": name, "value": t }),
            })
            .collect();
        extensions.push(json!({ "provider": FIELDS, "content": { "list": list } }));
    }
    if !links.is_empty() {
        extensions.push(json!({"provider":mm_layout::TITLE_LINKS, "content":{"links":links}}));
    }
    if !extensions.is_empty() {
        extra.insert("extensions".into(), Value::Array(extensions));
    }
    topic
}

/// 任务内容，写法和补算规则同 `insert.task`：只有开始时，按一天算出截止。
fn task_of(node: &Node) -> Value {
    let status = if node.todo == Some(true) {
        "done"
    } else {
        "todo"
    };
    let mut content = Map::new();
    content.insert("status".into(), json!(status));
    let Some(task) = &node.task else {
        return Value::Object(content);
    };
    let finished = if node.todo == Some(true) { 1.0 } else { 0.0 };
    content.insert("progress".into(), json!(task.progress.unwrap_or(finished)));
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            content.insert(key.into(), value);
        }
    };
    let day = i64::try_from(super::task::DEFAULT_DURATION_MS).unwrap_or(0);
    let due = task.due.or(task.start.map(|s| s.saturating_add(day)));
    put("priority", task.priority.map(|p| json!(p)));
    put("start", task.start.map(|s| json!(s)));
    put("due", due.map(|d| json!(d)));
    if let (Some(s), Some(d)) = (task.start, due) {
        put("duration", Some(json!(d - s)));
    }
    if !task.assignees.is_empty() {
        put("assignees", Some(json!(task.assignees)));
    }
    Value::Object(content)
}

/// 每个节点有没有下级。
pub(super) fn parents(outline: &Outline) -> Vec<bool> {
    let mut has = vec![false; outline.nodes.len()];
    for node in &outline.nodes {
        if let Some(flag) = node.parent.and_then(|p| has.get_mut(p)) {
            *flag = true;
        }
    }
    has
}

/// 把 `outline` 挂到 `parent` 的子主题最后。`with_root` 为假时只挂中心主题的下级。
/// 返回直接挂上去的那几个主题和总数。
pub(super) fn insert_under(
    session: &mut Session,
    parent: TopicKey,
    outline: &Outline,
    with_root: bool,
) -> Result<(Vec<TopicKey>, usize), CommandError> {
    let has = parents(outline);
    let mut keys: Vec<Option<TopicKey>> = Vec::with_capacity(outline.nodes.len());
    let mut tops = Vec::new();
    for (i, node) in outline.nodes.iter().enumerate() {
        if i == 0 && !with_root {
            keys.push(None);
            continue;
        }
        let topic = topic_of(node, false, has.get(i).copied().unwrap_or(false));
        let key = session.new_detached(topic)?;
        match node.parent.and_then(|p| keys.get(p).copied().flatten()) {
            Some(above) => session.link_detached(above, key)?,
            None => tops.push(key),
        }
        keys.push(Some(key));
    }
    let start = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    for (i, &topic) in tops.iter().enumerate() {
        session.apply(Op::Attach {
            topic,
            parent,
            index: start + i,
        })?;
    }
    Ok((tops, keys.iter().flatten().count()))
}
