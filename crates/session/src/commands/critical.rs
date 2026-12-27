//! 项目关键路径：前推最早开工，倒推最迟开工，列出全部零总时差任务。
//! 使用任务工时和依赖关系，不把日历日期当约束，也不模拟资源冲突。
use super::{Args, task};
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
struct Work {
    duration: i128,
    incoming: usize,
    next: Vec<(usize, i128)>,
    earliest: i128,
    latest: i128,
}

pub(super) fn critical_path(s: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let todos = s.tasks_here(true);
    let mut index = BTreeMap::new();
    let mut work = Vec::<Work>::new();
    let mut edges = Vec::new();
    let mut defaults = 0;
    let mut skipped = 0;
    for (i, todo) in todos.iter().enumerate() {
        index.insert(todo.topic.as_str(), i);
        let data = s
            .doc()
            .find(&todo.topic)
            .map(|key| task::read_task_content(s, key))
            .transpose()?
            .flatten()
            .unwrap_or_default();
        let n = |k: &str| data.get(k).and_then(Value::as_u64);
        let duration = n("duration")
            .or_else(|| n("due")?.checked_sub(n("start")?))
            .unwrap_or_else(|| {
                defaults += 1;
                task::DEFAULT_DURATION_MS
            });
        work.push(Work {
            duration: i128::from(duration),
            ..Work::default()
        });
        for edge in data
            .get("dependencies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            edges.push((i, edge.clone()));
        }
    }
    for (succ, edge) in edges {
        let Some(&pred) = edge["id"].as_str().and_then(|id| index.get(id)) else {
            skipped += 1;
            continue;
        };
        // 把四种端点约束化为后置最早开始 >= 前置最早开始 + offset。
        let offset = match edge["type"].as_str().unwrap_or("FS") {
            "FS" => work[pred].duration,
            "SS" => 0,
            "FF" => work[pred].duration - work[succ].duration,
            "SF" => -work[succ].duration,
            _ => {
                skipped += 1;
                continue;
            }
        };
        work[pred].next.push((succ, offset));
        work[succ].incoming += 1;
    }
    let mut queue: VecDeque<usize> = work
        .iter()
        .enumerate()
        .filter_map(|(i, n)| (n.incoming == 0).then_some(i))
        .collect();
    let mut order = Vec::with_capacity(work.len());
    let mut duration = 0;
    while let Some(i) = queue.pop_front() {
        order.push(i);
        duration = duration.max(work[i].earliest + work[i].duration);
        for k in 0..work[i].next.len() {
            let (j, offset) = work[i].next[k];
            work[j].earliest = work[j].earliest.max(work[i].earliest + offset);
            work[j].incoming -= 1;
            if work[j].incoming == 0 {
                queue.push_back(j);
            }
        }
    }
    if order.len() != work.len() {
        return Err(CommandError::BadArgs(
            "任务依赖有环，无法计算关键路径".into(),
        ));
    }
    for &i in order.iter().rev() {
        work[i].latest = work[i]
            .next
            .iter()
            .fold(duration - work[i].duration, |last, &(j, offset)| {
                last.min(work[j].latest - offset)
            });
    }
    let ms =
        |v: i128| u64::try_from(v).map_err(|_| CommandError::BadArgs("任务工时合计过大".into()));
    let mut items = Vec::new();
    let mut slack = BTreeMap::new();
    for i in order {
        let w = &work[i];
        let task = &todos[i];
        slack.insert(&task.topic, ms(w.latest - w.earliest)?);
        if w.latest == w.earliest {
            items.push(json!({"topic":task.topic,"title":task.title,"done":task.done,"sheet":task.sheet,"startMs":ms(w.earliest)?,"finishMs":ms(w.earliest+w.duration)?}));
        }
    }
    Ok(
        json!({"items":items,"durationMs":ms(duration)?,"slackMs":slack,"defaulted":defaults,"ignored":skipped}),
    )
}
