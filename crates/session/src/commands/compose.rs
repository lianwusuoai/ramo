//! 把可确定的输入编译成待审条目。永远不从输入中分派任意命令。
use super::{Args, assist, import_ext, required_topic, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Value, json};
use std::path::Path;
type Result<T> = std::result::Result<T, CommandError>;
fn bad(msg: &str) -> CommandError {
    CommandError::BadArgs(msg.into())
}

fn clean(s: &str) -> &str {
    let s = s.trim();
    for (a, b) in [('「', '」'), ('“', '”'), ('"', '"'), ('《', '》')] {
        if let Some(inner) = s.strip_prefix(a).and_then(|t| t.strip_suffix(b)) {
            return inner.trim();
        }
    }
    s
}
fn strip<'a>(s: &'a str, choices: &[&str]) -> Option<&'a str> {
    choices
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .map(str::trim)
}
fn resolve<'a>(s: &'a Session, root: TopicKey, name: &str) -> Result<&'a str> {
    let name = clean(name);
    if name.is_empty() {
        return Err(bad("请填写目标主题"));
    }
    if matches!(
        name,
        "当前主题" | "选中主题" | "当前节点" | "当前分支" | "this" | "这里"
    ) {
        return s
            .doc()
            .topic(root)
            .map(|t| t.id.as_str())
            .ok_or_else(|| bad("选中主题不存在"));
    }
    let mut hits = s
        .doc()
        .walk(root)
        .filter_map(|k| s.doc().topic(k))
        .filter(|t| t.title_str().trim() == name);
    let hit = hits
        .next()
        .ok_or_else(|| bad("当前分支找不到该标题，请选中目标再操作"))?;
    if hits.next().is_some() {
        return Err(bad("当前分支有同名主题，请缩小范围"));
    }
    Ok(&hit.id)
}
fn target(s: &Session, a: &Args) -> Result<TopicKey> {
    if s.proposed() {
        return Err(bad("请先处理现有建议"));
    }
    let root = required_topic(s, a, "topic")?;
    if s.agent_scope()
        .is_some_and(|scope| !assist::within(s.doc(), root, scope))
    {
        return Err(bad("请选择授权分支内的主题"));
    }
    Ok(root)
}
fn stage(s: &mut Session, rows: Vec<Value>) -> Result<Value> {
    let mut args = Args::new();
    args.insert("items".into(), Value::Array(rows));
    assist::propose(s, &args)
}
pub(super) fn intent(s: &mut Session, a: &Args) -> Result<Value> {
    let root = target(s, a)?;
    let input = text(a, "instruction")
        .filter(|v| v.len() <= 8192)
        .ok_or_else(|| bad("请输入 8192 字节以内的指令"))?;
    let mut rows = Vec::new();
    for line in input
        .split([';', '；', '\n', '。'])
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        let line = line.trim_end_matches('。');
        let line = strip(line, &["请帮我", "帮我", "请", "please "]).unwrap_or(line);
        if rows.len() >= 500 {
            return Err(bad("建议过多"));
        }
        if !line.starts_with("rename to ")
            && let Some(change) = strip(line, &["把", "将", "rename "])
        {
            let (name, value) = ["改名为", "重命名为", "改为", "改成", "更名为", " to "]
                .iter()
                .find_map(|x| change.split_once(x))
                .ok_or_else(|| bad("请用“把原名改为新名”"))?;
            rows.push(json!({"kind":"rename","topic":resolve(s,root,name)?,"title":clean(value)}));
            continue;
        }
        if let Some(value) = strip(
            line,
            &["改名为", "重命名为", "改为", "改成", "更名为", "rename to "],
        ) {
            rows.push(
                json!({"kind":"rename","topic":resolve(s,root,"当前主题")?,"title":clean(value)}),
            );
            continue;
        }
        let mut parent = resolve(s, root, "当前主题")?;
        let mut rest = line;
        if let Some(where_to) = strip(line, &["在", "给", "为", "under "]) {
            let (name, action) = ["下面", "下方", "下", "里", "子主题：", ": "]
                .iter()
                .find_map(|sep| where_to.rsplit_once(sep))
                .or_else(|| {
                    ["新增", "添加", "增加", "加入"]
                        .iter()
                        .find_map(|op| where_to.find(op).map(|pos| where_to.split_at(pos)))
                })
                .ok_or_else(|| bad("请用“在设计下添加原型、验收”"))?;
            parent = resolve(s, root, name)?;
            rest = action.trim();
        }
        let rest = strip(
            rest,
            &[
                "新增",
                "添加",
                "增加",
                "加入",
                "新建",
                "创建",
                "拆分为",
                "拆成",
                "add ",
            ],
        )
        .ok_or_else(|| bad("仅支持新增和改名。复杂操作可交给已连接的助手"))?;
        let names = strip(rest, &["子主题", "子节点", "分支：", "以下分支"])
            .unwrap_or(rest)
            .trim_start_matches([':', '：']);
        for name in names.split(['、', '，', ',']) {
            if rows.len() >= 500 {
                return Err(bad("建议过多"));
            }
            rows.push(json!({"kind":"add","topic":parent,"title":clean(name)}));
        }
    }
    stage(s, rows)
}

fn push(rows: &mut Vec<Value>, parent: usize, title: &str) -> Result<usize> {
    if rows.len() >= 500 {
        return Err(bad("大纲超过 500 项，请分段生成"));
    }
    let i = rows.len();
    rows.push(json!({"kind":"add","parentIndex":parent,"title":title.trim()}));
    Ok(i)
}
fn extract(rows: &mut Vec<Value>, parent: usize, body: &str) -> Result<()> {
    let mut group = parent;
    let mut buckets = std::collections::BTreeMap::new();
    for line in body.lines().map(str::trim).filter(|s| !s.is_empty()) {
        for sentence in line
            .split(['。', '！', '？', '；'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let mut rest = sentence;
            if let Some((label, content)) = sentence.split_once(['：', ':'])
                && label.chars().count() <= 16
                && !label.trim().is_empty()
                && !content.starts_with("//")
                && !label.contains(['/', '\\'])
                && label.chars().any(char::is_alphabetic)
            {
                group = push(rows, parent, label)?;
                rest = content.trim();
            }
            if rest.is_empty() {
                continue;
            }
            let mut destination = group;
            if group == parent {
                for (label, prefixes) in [
                    (
                        "目标",
                        &["目标是", "我们希望", "我们计划", "旨在", "本次目标"][..],
                    ),
                    (
                        "风险",
                        &[
                            "可能出现",
                            "风险是",
                            "风险在于",
                            "需警惕",
                            "目前存在",
                            "我们担心",
                        ][..],
                    ),
                    (
                        "行动项",
                        &["下一步", "待办", "请于", "计划于", "需要在", "我们需要"][..],
                    ),
                    (
                        "结论",
                        &["最终决定", "决定", "结论是", "因此", "一致同意"][..],
                    ),
                ] {
                    if prefixes.iter().any(|word| sentence.starts_with(word)) {
                        destination = if let Some(i) = buckets.get(label) {
                            *i
                        } else {
                            let i = push(rows, parent, label)?;
                            buckets.insert(label, i);
                            i
                        };
                        break;
                    }
                }
            }
            // 长句按短语抽取，避免把整段文字塞在一个主题里。
            if rest.chars().count() > 60 {
                for part in rest
                    .split(['，', '；'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    push(rows, destination, part)?;
                }
            } else {
                push(rows, destination, rest)?;
            }
        }
    }
    Ok(())
}
pub(super) fn document(s: &mut Session, a: &Args) -> Result<Value> {
    let root = target(s, a)?;
    let path = text(a, "path").map(Path::new);
    let raw = text(a, "text");
    if path.is_some() == raw.is_some() {
        return Err(bad("请选择文件或粘贴正文，只能选一种"));
    }
    let fallback = text(a, "title")
        .or_else(|| path?.file_stem()?.to_str())
        .unwrap_or("文档提纲");
    let outline = if let Some(file) = path {
        if !file.is_file() {
            return Err(bad("请选择普通文档文件"));
        }
        match file
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "docx" => import_ext::word_outline(file, fallback, s.export_word("表格"))?.outline,
            "md" | "txt" | "markdown" => {
                mm_import::markdown(&import_ext::read_bounded(file)?, fallback)?
            }
            _ => return Err(bad("仅支持 TXT、Markdown 或 DOCX")),
        }
    } else {
        let raw = raw
            .filter(|v| !v.trim().is_empty() && v.len() <= mm_import::MAX_INPUT_BYTES)
            .ok_or_else(|| bad("正文为空或超过大小上限"))?;
        mm_import::markdown(raw.as_bytes(), fallback)?
    };
    if outline.nodes.is_empty()
        || (outline.nodes.len() == 1
            && outline.nodes[0].title == fallback
            && outline.nodes[0]
                .note
                .as_deref()
                .is_none_or(|v| v.trim().is_empty()))
    {
        return Err(bad("未找到可整理的内容"));
    }
    let mut indices = Vec::new();
    let mut rows = Vec::new();
    for node in &outline.nodes {
        let pos = if let Some(i) = node.parent {
            let j = *indices.get(i).ok_or_else(|| bad("缺少上级"))?;
            push(&mut rows, j, &node.title)?
        } else {
            rows.push(json!({"kind":"add","topic":super::id_of(s,root),"title":node.title}));
            0
        };
        indices.push(pos);
        if let Some(note) = &node.note {
            extract(&mut rows, pos, note)?;
        }
    }
    stage(s, rows)
}
