//! 关联分析只读本地文件。历史恢复使用现有分支迁移，保留当前版本。
use super::{Args, branch, id_of, required_topic, text};
use crate::{CommandError, Session, library, map_link};
use mm_model::{Document, Op};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

type Result<T> = std::result::Result<T, CommandError>;
fn bad(reason: &str) -> CommandError {
    CommandError::BadArgs(reason.into())
}
fn words(t: &str) -> HashSet<(char, char)> {
    let mut chars = t
        .chars()
        .filter(|v| !v.is_whitespace())
        .flat_map(char::to_lowercase)
        .take(1024)
        .collect::<Vec<_>>();
    chars.insert(0, '^');
    chars.push('$');
    chars.windows(2).map(|w| (w[0], w[1])).collect()
}
/// 窗口把当前文档快照传给后台线程；命令行同步执行相同的扫描。
pub fn scan(
    doc: &Document,
    path: Option<&Path>,
    folder: Option<&Path>,
    topic: Option<&str>,
    stop: &dyn Fn() -> bool,
) -> Result<Value> {
    let reference = topic
        .map(|id| {
            doc.find(id)
                .and_then(|k| doc.topic(k))
                .map(|t| words(t.title_str()))
                .ok_or(mm_model::ModelError::NoSuchTopic)
        })
        .transpose()?;
    let (files, mut cut) = folder.map_or((Vec::new(), false), |dir| {
        library::collect(&[], &[dir.to_owned()])
    });
    let mut edges = Vec::new();
    let mut hits = Vec::new();
    let mut nodes = BTreeSet::new();
    let mut failed = Vec::new();
    let mut seen = 0usize;
    let mut total = 0usize;
    'maps: for file in std::iter::once(None).chain(files.iter().map(Some)) {
        if stop() {
            cut = true;
            break;
        }
        let loaded;
        let (current, p) = if let Some(f) = file {
            if path.is_some_and(|own| map_link::same_file(own, f)) {
                continue;
            }
            let Some(other) = library::read_map(f) else {
                failed.push(f);
                continue;
            };
            loaded = other;
            (&loaded, Some(f.as_path()))
        } else {
            (doc, path)
        };
        let source = p
            .map(|v| v.canonicalize().unwrap_or_else(|_| v.to_owned()))
            .unwrap_or_default();
        seen += 1;
        nodes.insert(source.clone());
        for page in current.sheets() {
            for key in current.walk(page.root) {
                if stop() {
                    cut = true;
                    break 'maps;
                }
                let Some(t) = current.topic(key) else {
                    continue;
                };
                if let Some(query) = &reference {
                    if (file.is_none() && topic == Some(t.id.as_str()))
                        || t.title_str().trim().is_empty()
                    {
                        continue;
                    }
                    let candidate = words(t.title_str());
                    let score = 200 * query.intersection(&candidate).count()
                        / (query.len() + candidate.len());
                    if score >= 45 {
                        total += 1;
                        hits.push((score,json!({"source":p,"current":file.is_none(),"topic":t.id,"title":t.title_str(),"sheet":page.title,"score":score})));
                        if hits.len() > 500 {
                            hits.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
                            hits.truncate(200);
                        }
                    }
                } else if let Some(target) = map_link::of(&t.extra, p.and_then(Path::parent)) {
                    if edges.len() >= 5000 {
                        cut = true;
                        break 'maps;
                    }
                    let dest = target.path.canonicalize().unwrap_or(target.path);
                    nodes.insert(dest.clone());
                    edges.push(json!({"source":source,"path":dest,"topic":t.id,"title":t.title_str(),"target":target.topic,"current":file.is_none()}));
                }
            }
        }
    }
    hits.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let items: Vec<_> = hits.into_iter().take(200).map(|(_, v)| v).collect();
    Ok(
        json!({"files":seen,"nodes":nodes,"edges":edges,"items":items,"total":total,"unreadable":failed,"incomplete":cut||total>200}),
    )
}
pub(super) fn graph(s: &mut Session, a: &Args) -> Result<Value> {
    scan(
        s.doc(),
        s.path(),
        text(a, "folder").map(Path::new),
        None,
        &|| false,
    )
}
pub(super) fn similar(s: &mut Session, a: &Args) -> Result<Value> {
    let k = required_topic(s, a, "topic")?;
    scan(
        s.doc(),
        s.path(),
        text(a, "folder").map(Path::new),
        Some(&id_of(s, k)),
        &|| false,
    )
}
fn collect(doc: &Document, rule: &Value, isolated: bool) -> Value {
    let mut linked = HashSet::new();
    if isolated {
        for page in doc.sheets() {
            for line in page
                .extra
                .get("relationships")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                for k in ["end1Id", "end2Id"] {
                    if let Some(id) = line[k].as_str() {
                        linked.insert(id);
                    }
                }
            }
            for t in doc.walk(page.root).filter_map(|k| doc.topic(k)) {
                if let Some(h) = t
                    .extra
                    .get("href")
                    .and_then(Value::as_str)
                    .and_then(|s| s.strip_prefix("xmind:#"))
                {
                    linked.insert(h);
                }
            }
        }
    }
    let q = rule["query"].as_str().unwrap_or_default().to_lowercase();
    let mut rows = Vec::new();
    let search = rule["search"] == true;
    let mut labels = std::collections::BTreeMap::<&str, usize>::new();
    let words = q.split_whitespace().collect::<Vec<_>>();
    let target = rule["target"].as_str().map(|id| format!("xmind:#{id}"));
    let mut n = 0;
    for page in doc.sheets() {
        for t in doc.walk(page.root).filter_map(|k| doc.topic(k)) {
            if search {
                let tags = t
                    .extra
                    .get("labels")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<BTreeSet<_>>();
                for l in &tags {
                    *labels.entry(l).or_default() += 1;
                }
                if let Some(href) = &target
                    && t.extra.get("href").and_then(Value::as_str) != Some(href.as_str())
                {
                    continue;
                }
                if !words.is_empty() {
                    let note = t
                        .extra
                        .get("notes")
                        .and_then(|v| v.pointer("/plain/content"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let body = format!(
                        "{} {} {}",
                        t.title_str(),
                        note,
                        tags.into_iter().collect::<Vec<_>>().join(" ")
                    )
                    .to_lowercase();
                    if !words.iter().all(|w| body.contains(w)) {
                        continue;
                    }
                }
            } else if !t.title_str().to_lowercase().contains(&q) {
                continue;
            }
            if let Some(label) = rule["label"].as_str()
                && !t
                    .extra
                    .get("labels")
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.iter().any(|v| v == label))
            {
                continue;
            }
            let task = mm_layout::numbers::extension(&t.extra, "org.xmind.ui.task");
            if let Some(state) = rule["state"].as_str() {
                let Some(task) = task else { continue };
                let done = task.get("status").is_some_and(|v| v == "done")
                    || task
                        .get("progress")
                        .and_then(Value::as_f64)
                        .is_some_and(|n| n >= 1.);
                if task.get("status").is_some_and(|v| v == "cancelled") || done != (state == "done")
                {
                    continue;
                }
            }
            if isolated
                && (t.parent().is_none()
                    || !t.children().is_empty()
                    || !t.aux().is_empty()
                    || linked.contains(t.id.as_str())
                    || task.is_some()
                    || ["notes", "href", "image", "labels"]
                        .iter()
                        .any(|v| t.extra.contains_key(*v)))
            {
                continue;
            }
            n += 1;
            if rows.len() < 500 {
                rows.push(json!({"topic":t.id,"title":t.title_str(),"sheet":page.title,"under":t.parent().and_then(|k|doc.topic(k)).map(|t|t.title_str())}));
            }
        }
    }
    let mut out = json!({"items":rows,"total":n,"incomplete":n>500});
    if search {
        out["labels"] = json!(labels);
    }
    out
}
pub(super) fn orphans(s: &mut Session, _: &Args) -> Result<Value> {
    Ok(collect(s.doc(), &Value::Null, true))
}
pub(super) fn links(s: &mut Session, a: &Args) -> Result<Value> {
    let q = text(a, "query").unwrap_or_default().trim();
    let q = q.strip_prefix("[[").unwrap_or(q);
    let q = q.strip_suffix("]]").unwrap_or(q);
    Ok(collect(s.doc(), &json!({"query":q}), false))
}
fn rules(s: &Session) -> Vec<Value> {
    s.preference("smartCollections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}
pub(super) fn save(s: &mut Session, a: &Args) -> Result<Value> {
    let name = text(a, "name").unwrap_or_default().trim();
    let mut saved = rules(s);
    if name.is_empty() || saved.iter().any(|r| r["name"] == name) {
        return Err(bad("请使用新的收藏名称"));
    }
    let mut rule = json!({"name":name});
    for k in ["query", "label", "state"] {
        if let Some(v) = text(a, k).map(str::trim).filter(|x| !x.is_empty()) {
            if k == "state" && !matches!(v, "todo" | "done") {
                return Err(bad("无效的任务状态"));
            }
            rule[k] = json!(v);
        }
    }
    if rule == json!({"name":name}) {
        return Err(bad("至少需要一个收藏条件"));
    }
    saved.push(rule.clone());
    s.set_preference("smartCollections", json!(saved))?;
    Ok(rule)
}
pub(super) fn collection(s: &mut Session, a: &Args) -> Result<Value> {
    let Some(name) = text(a, "name") else {
        return Ok(json!({"rules":rules(s)}));
    };
    let rule = rules(s)
        .into_iter()
        .find(|r| r["name"] == name)
        .ok_or_else(|| bad("找不到智能收藏"))?;
    Ok(collect(s.doc(), &rule, false))
}
pub(super) fn history(s: &mut Session, a: &Args) -> Result<Value> {
    let id = id_of(s, required_topic(s, a, "topic")?);
    if !a.contains_key("version") {
        return crate::local_history::run(s, &Args::new());
    }
    let old = crate::local_history::load_version(s, a)?;
    let doc = old.doc();
    let Some(root) = doc.find(&id) else {
        return Ok(json!({"present":false,"items":[]}));
    };
    let items=doc.walk(root).take(500).filter_map(|k|doc.topic(k)).map(|t|json!({"topic":t.id,"title":t.title_str(),"under":t.parent().and_then(|k|doc.topic(k)).map(|t|t.title_str())})).collect::<Vec<_>>();
    Ok(json!({"present":true,"items":items,"total":doc.walk(root).count()}))
}
pub(super) fn restore(s: &mut Session, a: &Args) -> Result<Value> {
    let k = required_topic(s, a, "topic")?;
    let old = crate::local_history::load_version(s, a)?;
    let src = old
        .doc()
        .find(&id_of(s, k))
        .ok_or_else(|| bad("该版本没有此分支"))?;
    let parent = s.doc().topic(k).and_then(|t| t.parent()).unwrap_or(k);
    let sheet = s
        .doc()
        .sheet_of(parent)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let index = s.doc().topic(parent).map_or(0, |t| t.children().len());
    let (root, lines) = branch::transplant(&old, src, s)?;
    s.apply(Op::Attach {
        topic: root,
        parent,
        index,
    })?;
    branch::connect(s, sheet, root, lines)?;
    Ok(json!({"topic":id_of(s,root),"topics":s.doc().walk(root).count()}))
}

pub(super) fn index(s: &mut Session, a: &Args) -> Result<Value> {
    if text(a, "state").is_some_and(|v| !matches!(v, "todo" | "done")) {
        return Err(bad("无效的任务状态"));
    }
    if a.contains_key("target") {
        required_topic(s, a, "target")?;
    }
    let mut rule = json!(a);
    rule["search"] = json!(true);
    Ok(collect(s.doc(), &rule, false))
}
