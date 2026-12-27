//! 把导入得到的主题树建成主题：富文本标题、链接、待办、备注，以及挂到已有主题下面。

use crate::{CommandError, Session};
use mm_format_xmind::{DEFAULT_STRUCTURE, root_topic_extra};
use mm_import::{Node, Outline, Span};
use mm_model::{Op, Topic, TopicKey};
use serde_json::{Map, Value, json};

const TASK: &str = "org.xmind.ui.task";
/// 高亮先用字色区分。
const MARK_COLOR: &str = "#B45309";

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
        put(span.mark, "fo:color", MARK_COLOR);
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
    if !node.spans.is_empty() {
        extra.insert("attributedTitle".into(), runs(&node.spans));
    }
    if let Some(note) = &node.note {
        // 与 insert.note 写法相同：只写纯文本（docs/format/02 §10）。
        extra.insert("notes".into(), json!({ "plain": { "content": note } }));
    }
    if let Some(link) = &node.link {
        extra.insert("href".into(), json!(link));
    }
    if let Some(done) = node.todo {
        let status = if done { "done" } else { "todo" };
        extra.insert(
            "extensions".into(),
            json!([{ "provider": TASK, "content": { "status": status } }]),
        );
    }
    topic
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
