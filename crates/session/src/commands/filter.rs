//! 组合过滤、存常用条件、一次选中和批量改。条件的写法见 `condition.rs`。

use super::{Args, Effect, condition, find, flag, id_of, required_topic, sheet, text};
use crate::{CanvasSelection, CommandError, Session, ViewState, stamps};
use mm_layout::conditions::{Condition, Facts};
use mm_model::{Document, TopicKey};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

/// 存常用条件的偏好，各份导图共用。
const SAVED: &str = "savedFilters";
const MAX_SAVED: usize = 100;
/// 记住几个用过的过滤。
const MAX_PAST: usize = 50;
/// 过滤面板里收起来的几栏。
const CLOSED: &str = "filterPanelClosed";
/// 跟着时间变的条件，要用主题的创建和修改时间。
const TIMED: &[&str] = &["changedWithin", "createdWithin"];

/// 正在用的过滤。只影响看到的样子，不改文档；每个标签页各有各的。
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    /// 画布 ID。
    pub sheet: String,
    pub condition: Value,
    /// 符合的主题，下级也一起留着。
    pub descendants: bool,
    /// 不符合的藏起来；否则只是变淡。
    pub hide: bool,
}

/// 过滤的结果。
#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// 符合条件的，按大纲顺序，包括折叠起来的。
    pub hits: Vec<TopicKey>,
    /// 要留在画布上的：符合的、它们的上级，和按需带出的下级。
    pub kept: HashSet<TopicKey>,
    /// 留下来只为了连得上，自己不符合的上级。
    pub bridges: HashSet<TopicKey>,
    /// 下面有符合的主题，折叠着也要画出来的上级。
    pub open: HashSet<TopicKey>,
}

impl Shown {
    /// 另外留几个不符合条件的主题，例如正在编辑的，连上它们的上级。
    pub fn with(&self, doc: &Document, extra: &[TopicKey]) -> Self {
        let mut out = self.clone();
        for key in extra {
            out.kept.insert(*key);
            out.bridges.remove(key);
            for up in ancestors(doc, *key) {
                if out.kept.insert(up) {
                    out.bridges.insert(up);
                }
                out.open.insert(up);
            }
        }
        out
    }
}

/// 算好的过滤结果。文档、条件和时间都没变时直接用，不用每帧重算整张图。
pub(crate) struct Cached {
    token: Arc<()>,
    revision: u64,
    filter: Filter,
    /// 条件里有「几天内」的隔一分钟重算，其余隔天重算。
    clock: i64,
    shown: Arc<Shown>,
    /// 加上另外留下的主题以后的结果。
    merged: Option<(Vec<TopicKey>, Arc<Shown>)>,
}

/// 逐个露出下级时的画面，和它是按什么算的。
pub(crate) type Partly = (
    (u64, Vec<(TopicKey, usize)>, Option<Arc<Shown>>),
    Arc<Shown>,
);

fn ancestors(doc: &Document, key: TopicKey) -> impl Iterator<Item = TopicKey> + '_ {
    let up = move |key: &TopicKey| doc.topic(*key).and_then(|t| t.parent());
    std::iter::successors(up(&key), up)
}

/// 条件在一张画布上对上了哪些主题，可以只看一个分支。
fn hits(
    session: &Session,
    page: usize,
    condition: &Condition,
    branch: Option<TopicKey>,
) -> Vec<TopicKey> {
    let doc = session.doc();
    let (Some(entry), Some(facts)) = (doc.sheets().get(page), Facts::of(doc, page, &[condition]))
    else {
        return Vec::new();
    };
    let root = branch.unwrap_or(entry.root);
    if condition.uses(TIMED) {
        let times = session.topic_times();
        condition.hits(&facts.with_times(&times, stamps::now_ms()), root)
    } else {
        condition.hits(&facts, root)
    }
}

impl Session {
    /// 这张画布上过滤的结果；没有在过滤时返回 `None`。
    pub fn filtered(&self, page: usize) -> Option<Arc<Shown>> {
        let filter = self.view.filter.as_ref()?;
        let sheets = self.doc().sheets();
        sheets.get(page).filter(|s| s.id == filter.sheet)?;
        let condition = Condition::parse(&filter.condition).ok()?;
        let clock = if condition.uses(TIMED) {
            stamps::now_ms() / 60_000
        } else {
            i64::try_from(mm_layout::dates::today()).unwrap_or_default()
        };
        let mut cache = self.filter_cache.borrow_mut();
        if let Some(cached) = cache.as_mut().filter(|c| {
            Arc::ptr_eq(&c.token, &self.document_token) && c.clock == clock && c.filter == *filter
        }) {
            let doc = self.doc();
            if cached.revision == doc.revision() {
                return Some(cached.shown.clone());
            }
            // 只有一个标题改变时，先判断它是否进出结果。命中情况没变，
            // 原来的上级、折叠展开、附带下级和选择范围就可以全部复用。
            if let Some(key) = doc.single_title_since(cached.revision)
                && !condition.uses(TIMED)
                && !condition.uses(&["costOver", "hoursOver"])
                && doc.sheet_of(key) == Some(page)
                && let Some(topic) = doc.topic(key)
                && let Some(facts) = Facts::of(doc, page, &[&condition])
                && condition.matches(&facts, key, topic, doc.depth(key))
                    == cached.shown.hits.contains(&key)
            {
                cached.revision = doc.revision();
                return Some(cached.shown.clone());
            }
        }
        let shown = Arc::new(self.sift(page, &condition, filter.descendants)?);
        *cache = Some(Cached {
            token: self.document_token.clone(),
            revision: self.doc().revision(),
            filter: filter.clone(),
            clock,
            shown: shown.clone(),
            merged: None,
        });
        Some(shown)
    }

    /// 过滤时另外留在画布上的主题：正在编辑的、刚新建的、选中的。窗口每帧交来。
    pub fn keep_shown(&mut self, extra: Vec<TopicKey>) {
        self.view.filter_extra = extra;
    }

    /// 过滤的结果加上另外留下的主题，画布和大纲按它显示。
    pub fn shown(&self, page: usize) -> Option<Arc<Shown>> {
        let base = self.filtered(page)?;
        let extra = &self.view.filter_extra;
        if extra.is_empty() {
            return Some(base);
        }
        let mut cache = self.filter_cache.borrow_mut();
        let cached = cache.as_mut()?;
        if let Some((_, shown)) = cached.merged.as_ref().filter(|(e, _)| e == extra) {
            return Some(shown.clone());
        }
        let shown = Arc::new(base.with(self.doc(), extra));
        cached.merged = Some((extra.clone(), shown.clone()));
        Some(shown)
    }

    /// 正在过滤而且把不符合的藏起来时，画布上留下的主题。
    pub fn hiding(&self, page: usize) -> Option<Arc<Shown>> {
        let filtered = match &self.view.filter {
            Some(filter) if filter.hide => self.shown(page),
            _ => None,
        };
        let doc = self.doc();
        // 展开了、删掉了的不再算逐个露出。
        let partly: Vec<(TopicKey, usize)> = self
            .view
            .partly
            .iter()
            .filter(|(k, _)| doc.topic(**k).is_some_and(|t| t.folded))
            .filter(|(k, _)| doc.is_live(**k) && doc.sheet_of(**k) == Some(page))
            .map(|(k, n)| (*k, *n))
            .collect();
        if partly.is_empty() {
            return filtered;
        }
        let stamp = (doc.revision(), partly, filtered);
        let mut cache = self.partly_cache.borrow_mut();
        if let Some((_, shown)) = cache.as_ref().filter(|((r, p, f), _)| {
            let same = match (f, &stamp.2) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            same && *r == stamp.0 && *p == stamp.1
        }) {
            return Some(shown.clone());
        }
        let mut shown = match &stamp.2 {
            Some(shown) => Shown::clone(shown),
            None => Shown {
                kept: doc.walk(doc.sheets().get(page)?.root).collect(),
                ..Shown::default()
            },
        };
        for (key, count) in &stamp.1 {
            shown.open.insert(*key);
            let children = doc.topic(*key).map(|t| t.children()).unwrap_or_default();
            for child in children.iter().skip(*count) {
                for hidden in doc.walk(*child) {
                    shown.kept.remove(&hidden);
                }
            }
        }
        let shown = Arc::new(shown);
        *cache = Some((stamp, shown.clone()));
        Some(shown)
    }

    /// 收起的主题现在露出了几个下级；没有逐个露出时是 `None`。
    pub fn partly_shown(&self, key: TopicKey) -> Option<usize> {
        let folded = self.doc().topic(key)?.folded;
        self.view.partly.get(&key).copied().filter(|_| folded)
    }

    /// 按另外给的条件过滤一张画布，不影响正在用的过滤。给附加视图用。
    pub fn filter_with(&self, page: usize, filter: &Filter) -> Option<Shown> {
        let condition = Condition::parse(&filter.condition).ok()?;
        self.sift(page, &condition, filter.descendants)
    }

    fn sift(&self, page: usize, condition: &Condition, descendants: bool) -> Option<Shown> {
        let doc = self.doc();
        let root = doc.sheets().get(page)?.root;
        let hits = hits(self, page, condition, None);
        let mut kept: HashSet<TopicKey> = hits.iter().copied().collect();
        if descendants {
            let mut covered = HashSet::new();
            for key in &hits {
                // 上级已经带出过的分支不用再走一遍。
                if !covered.contains(key) {
                    covered.extend(doc.walk(*key));
                }
            }
            kept.extend(covered);
        }
        let mut open = HashSet::new();
        for key in &hits {
            for up in ancestors(doc, *key) {
                if !open.insert(up) {
                    break;
                }
            }
        }
        let mut bridges = open.clone();
        bridges.insert(root);
        bridges.retain(|k| !kept.contains(k));
        kept.extend(&bridges);
        Some(Shown {
            hits,
            kept,
            bridges,
            open,
        })
    }
}

/// 以前的三个参数也写成条件。
fn older(args: &Args) -> Result<Vec<Value>, CommandError> {
    let mut parts = Vec::new();
    for name in ["label", "marker"] {
        if let Some(value) = text(args, name) {
            parts.push(json!({"when": name, "value": value}));
        }
    }
    match text(args, "taskStatus") {
        None => {}
        Some("todo") => parts.push(json!({"all": [
            {"when": "hasTask"}, {"when": "notDone"}, {"when": "cancelled", "not": true},
        ]})),
        Some("done") => parts.push(json!({"when": "done"})),
        Some("cancelled") => parts.push(json!({"when": "cancelled"})),
        Some("any") => parts.push(json!({"when": "hasTask"})),
        Some(status) => {
            return Err(CommandError::BadArgs(format!(
                "taskStatus 仅支持 todo/done/cancelled/any，收到 {status}"
            )));
        }
    }
    Ok(parts)
}

fn saved(session: &Session) -> Vec<Value> {
    session
        .preference(SAVED)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn saved_named(session: &Session, title: &str) -> Result<Value, CommandError> {
    saved(session)
        .into_iter()
        .find(|f| f["title"] == title)
        .ok_or_else(|| CommandError::BadArgs(format!("没有存过叫「{title}」的过滤条件")))
}

/// 参数给的条件：`saved` 用存好的，再叠加 `when`/`if` 和以前的参数，都要符合。
fn wanted(session: &Session, args: &Args) -> Result<Option<Value>, CommandError> {
    let mut parts = older(args)?;
    if let Some(title) = text(args, "saved") {
        parts.push(saved_named(session, title)?["condition"].clone());
    }
    if condition::given(args) {
        parts.push(condition::value_of(args)?);
    }
    Ok(match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(json!({ "all": parts })),
    })
}

fn required(session: &Session, args: &Args) -> Result<(Value, Condition), CommandError> {
    let value = wanted(session, args)?
        .ok_or_else(|| CommandError::BadArgs("请给出条件：when、if 或 saved".into()))?;
    let condition = condition::parse(&value)?;
    Ok((value, condition))
}

fn ids(session: &Session, keys: &[TopicKey]) -> Vec<String> {
    keys.iter().map(|k| id_of(session, *k)).collect()
}

fn report(session: &Session, page: usize) -> Value {
    let filter = session.view.filter.clone();
    match (filter, session.filtered(page)) {
        (Some(filter), Some(shown)) => json!({
            "sheetIndex": page,
            "active": true,
            "condition": filter.condition,
            "descendants": filter.descendants,
            "mode": if filter.hide { "hide" } else { "dim" },
            "count": shown.hits.len(),
            "topics": ids(session, &shown.hits),
        }),
        _ => json!({"sheetIndex": page, "active": false, "count": 0, "topics": []}),
    }
}

/// `topic.showNext`：收起的主题多露出一个下级。
pub(super) fn show_next(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let topic = session.doc().topic(key);
    let children = topic.map_or(0, |t| t.children().len());
    if children == 0 || !topic.is_some_and(|t| t.folded) {
        return Err(CommandError::BadArgs("这个主题没有收起的下级".into()));
    }
    let count = session.partly_shown(key).unwrap_or(0) + 1;
    if count < children {
        session.view.partly.insert(key, count);
    } else {
        session.view.partly.remove(&key);
        super::topic_edit::set_folded(session, key, false)?;
    }
    Ok(json!({ "shown": count.min(children), "total": children }))
}

/// `view.filter`：只看符合条件的主题。什么都不给时返回正在用的过滤。
pub(super) fn view(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let before = session.view.filter.clone();
    if let Some(step) = text(args, "step") {
        let ViewState {
            filter_past: past,
            filter_next: next,
            filter: now,
            ..
        } = &mut session.view;
        let (from, to) = match step {
            "back" => (past, next),
            "forward" => (next, past),
            _ => return Err(CommandError::BadArgs("step 只能是 back 或 forward".into())),
        };
        let wanted = from
            .pop()
            .ok_or_else(|| CommandError::BadArgs("没有更多用过的过滤了".into()))?;
        *now = wanted;
        to.push(before);
        return Ok(report(session, page));
    }
    let done = change(session, args, page)?;
    let view = &mut session.view;
    if view.filter != before {
        view.filter_past.push(before);
        view.filter_next.clear();
        if view.filter_past.len() > MAX_PAST {
            view.filter_past.remove(0);
        }
    }
    Ok(done)
}

fn change(session: &mut Session, args: &Args, page: usize) -> Result<Value, CommandError> {
    let hide = match text(args, "mode") {
        None => None,
        Some("hide") => Some(true),
        Some("dim") => Some(false),
        Some(_) => return Err(CommandError::BadArgs("mode 只能是 hide 或 dim".into())),
    };
    if flag(args, "clear") == Some(true) {
        session.view.filter = None;
        return Ok(report(session, page));
    }
    if let Some(condition) = wanted(session, args)? {
        condition::parse(&condition)?;
        let kept = text(args, "saved")
            .and_then(|title| saved_named(session, title).ok())
            .unwrap_or_default();
        let hide = hide.unwrap_or(kept["mode"] != "dim");
        session.view.filter = Some(Filter {
            sheet: session.doc().sheets()[page].id.clone(),
            condition,
            descendants: flag(args, "descendants").unwrap_or(kept["descendants"] == true),
            hide,
        });
    } else if let Some(filter) = &mut session.view.filter {
        if let Some(on) = flag(args, "descendants") {
            filter.descendants = on;
        }
        filter.hide = hide.unwrap_or(filter.hide);
    }
    Ok(report(session, page))
}

/// `view.navPanel.filter`：开关过滤面板，记住收起了哪几栏。
pub(super) fn panel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Some(closed) = args.get("closed") {
        let names: Vec<&str> = closed
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .ok_or_else(|| CommandError::BadArgs("closed 要写成数组".into()))?;
        session.set_preference(CLOSED, json!(names))?;
    }
    let mut out = super::navigation(session, args, "filter");
    out["closed"] = session.preference(CLOSED).cloned().unwrap_or(json!([]));
    Ok(out)
}

/// `filter.save`：把条件起个名字存起来，同名的换成新的。
pub(super) fn save(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let title = text(args, "title").unwrap_or_default().trim().to_owned();
    if title.is_empty() || title.chars().count() > 60 {
        return Err(CommandError::BadArgs(
            "过滤条件的名字要在 1 到 60 个字之间".into(),
        ));
    }
    let current = session.view.filter.clone();
    let (condition, descendants, hide) = match (wanted(session, args)?, current) {
        (Some(condition), _) => (condition, false, true),
        (None, Some(f)) => (f.condition, f.descendants, f.hide),
        (None, None) => {
            return Err(CommandError::BadArgs(
                "请给出条件，或者先开始过滤再存".into(),
            ));
        }
    };
    condition::parse(&condition)?;
    let entry = json!({
        "title": title,
        "condition": condition,
        "descendants": flag(args, "descendants").unwrap_or(descendants),
        "mode": if hide { "hide" } else { "dim" },
    });
    let mut list = saved(session);
    match list.iter().position(|f| f["title"] == title) {
        Some(at) => list[at] = entry,
        None if list.len() >= MAX_SAVED => {
            return Err(CommandError::BadArgs(
                "存的过滤条件太多了，先删掉几个".into(),
            ));
        }
        None => list.push(entry),
    }
    session.set_preference(SAVED, json!(list))?;
    Ok(json!({ "filters": list }))
}

/// `filter.list`：存好的过滤条件。
pub(super) fn list(session: &mut Session, _: &Args) -> Result<Value, CommandError> {
    Ok(json!({ "filters": saved(session) }))
}

/// `filter.remove`：删掉一个存好的过滤条件。
pub(super) fn remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let title = text(args, "title").unwrap_or_default();
    saved_named(session, title)?;
    let mut list = saved(session);
    list.retain(|f| f["title"] != title);
    session.set_preference(SAVED, json!(list))?;
    Ok(json!({ "filters": list }))
}

fn matching(session: &Session, args: &Args) -> Result<(usize, Vec<TopicKey>), CommandError> {
    let (_, condition) = required(session, args)?;
    if !args.contains_key("branch") {
        let page = sheet(session, args)?;
        return Ok((page, hits(session, page, &condition, None)));
    }
    let branch = required_topic(session, args, "branch")?;
    let page = session
        .doc()
        .sheet_of(branch)
        .ok_or_else(|| CommandError::BadArgs("主题不在当前文档".into()))?;
    Ok((page, hits(session, page, &condition, Some(branch))))
}

/// `select.matching`：一次选中符合条件的主题，折叠起来的也算。
pub(super) fn select(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (page, keys) = matching(session, args)?;
    let topics = ids(session, &keys);
    session.view.canvas_selection = Some(CanvasSelection {
        kind: "matching".into(),
        sheet: page,
        topics: topics.clone(),
        objects: topics.clone(),
    });
    Ok(json!({"sheetIndex": page, "count": topics.len(), "topics": topics}))
}

/// `edit.applyToMatching`：对符合条件的每个主题执行同一条编辑命令，合成一次撤销。
pub(super) fn apply(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let id = text(args, "command").unwrap_or_default();
    let spec = find(id).ok_or_else(|| CommandError::UnknownCommand(id.into()))?;
    let takes_topic = spec.params.iter().find(|p| p.name == "topic");
    let nested = matches!(
        spec.id,
        "edit.applyToMatching" | "edit.batch" | "assist.apply"
    );
    // 「仅对话」模式按外层命令名检查 ai.*，不能从这里绕过去。
    if spec.id.starts_with("ai.") {
        return Err(CommandError::BadArgs(format!("{id} 要单独执行")));
    }
    let (Some(topic), Effect::Edit, false) = (takes_topic, spec.effect, nested) else {
        return Err(CommandError::BadArgs(format!(
            "{id} 不是能用在单个主题上的编辑命令"
        )));
    };
    let base = match args.get("args") {
        None => Args::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(CommandError::BadArgs("args 必须是 JSON 对象".into())),
    };
    let (_, keys) = matching(session, args)?;
    let topics = ids(session, &keys);
    let run = |session: &mut Session, topic: Value| {
        let mut call = base.clone();
        call.insert("topic".into(), topic);
        spec.check_args(&call)?;
        (spec.run)(session, &call)
    };
    if topic.kind == super::ParamKind::TopicSelection && !topics.is_empty() {
        run(session, json!(topics))?;
        return Ok(json!({"count": topics.len(), "topics": topics}));
    }
    let mut done = Vec::new();
    for id in topics {
        // 前面几次可能已经把它连同上级一起删掉了。
        if session
            .doc()
            .find(&id)
            .is_some_and(|k| session.doc().sheet_of(k).is_some())
        {
            run(session, json!(id))?;
            done.push(id);
        }
    }
    Ok(json!({"count": done.len(), "topics": done}))
}
