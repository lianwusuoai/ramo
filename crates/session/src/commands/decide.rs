//! `decide.*`：帮我选。算分和画法在 `mm_style::decide`，这里只管读写扩展。

use super::fields::{Owner, extension, set_extension};
use super::{Args, flag, id_of, required_topic, text};
use crate::{CommandError, Session};
use mm_layout::decide::{DECISION, Decision, MAX_SCORE, MAX_WEIGHT, SCORE};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

/// 最多看几条、标准名最长几个字。
const MAX_CRITERIA: usize = 12;
const MAX_NAME: usize = 40;

fn ruined() -> CommandError {
    CommandError::BadArgs("这个主题上的选择数据看不懂，为免损坏不修改它".into())
}

/// 原样取出标准列表，不认识的字段留着。
fn criteria(session: &Session, key: TopicKey) -> Result<Vec<Value>, CommandError> {
    match extension(session, Owner::Topic(key), DECISION)? {
        None => Ok(Vec::new()),
        Some((_, content)) => content
            .get("criteria")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(ruined),
    }
}

fn number(args: &Args, name: &str, max: f64) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|n| (0.0..=max).contains(n))
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 要在 {} 到 {} 之间", 0, max))),
    }
}

/// 按名字或 ID 找第几条。
fn position(list: &[Value], wanted: &str) -> Option<usize> {
    list.iter()
        .position(|c| c["name"] == wanted)
        .or_else(|| list.iter().position(|c| c["id"] == wanted))
}

fn wanted(args: &Args) -> Result<&str, CommandError> {
    text(args, "criterion")
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| CommandError::BadArgs("请写上看重的是哪一条".into()))
}

fn check_name(list: &[Value], name: &str, except: Option<usize>) -> Result<(), CommandError> {
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(CommandError::BadArgs(format!(
            "标准的名字最多 {MAX_NAME} 个字，不能换行"
        )));
    }
    if position(list, name).is_some_and(|i| Some(i) != except) {
        return Err(CommandError::BadArgs(format!("已经有「{name}」这一条了")));
    }
    Ok(())
}

/// `decide.criterion`：加一条看重的，或改它的重要程度、名字，或删掉。
pub(super) fn criterion(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = wanted(args)?.to_owned();
    let weight = number(args, "weight", MAX_WEIGHT)?;
    let mut list = criteria(session, key)?;
    let at = position(&list, &name);
    if flag(args, "remove") == Some(true) {
        let at = at.ok_or_else(|| CommandError::BadArgs(format!("没有「{name}」这一条")))?;
        let id = list.remove(at)["id"].clone();
        // 候选上这一条的分数一起清掉。
        for child in session
            .doc()
            .topic(key)
            .map_or(Vec::new(), |t| t.children().to_vec())
        {
            if let Some(id) = id.as_str() {
                put_score(session, child, id, None)?;
            }
        }
    } else if let Some(at) = at {
        if let Some(rename) = text(args, "rename")
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            check_name(&list, rename, Some(at))?;
            list[at]["name"] = json!(rename);
        }
        if let Some(weight) = weight {
            list[at]["weight"] = json!(weight);
        }
    } else {
        if session
            .doc()
            .topic(key)
            .is_none_or(|t| t.children().is_empty())
        {
            return Err(CommandError::BadArgs(
                "先给这个主题加几个子主题当候选，再来选".into(),
            ));
        }
        if list.len() >= MAX_CRITERIA {
            return Err(CommandError::BadArgs(format!("最多看 {MAX_CRITERIA} 条")));
        }
        check_name(&list, &name, None)?;
        let id = (1..)
            .map(|n| format!("c{n}"))
            .find(|id| list.iter().all(|c| c["id"] != *id))
            .unwrap_or_default();
        list.push(json!({"id": id, "name": name, "weight": weight.unwrap_or(5.0)}));
    }
    let mut content = match extension(session, Owner::Topic(key), DECISION)? {
        Some((_, Value::Object(map))) => map,
        _ => Map::new(),
    };
    content.insert("criteria".into(), json!(list));
    let content = (!list.is_empty()).then_some(Value::Object(content));
    set_extension(session, Owner::Topic(key), DECISION, content)?;
    Ok(json!({"criteria": list}))
}

fn put_score(
    session: &mut Session,
    key: TopicKey,
    id: &str,
    score: Option<f64>,
) -> Result<(), CommandError> {
    let owner = Owner::Topic(key);
    let mut content = match extension(session, owner, SCORE)? {
        None => Map::new(),
        Some((_, Value::Object(map))) => map,
        Some(_) => return Err(ruined()),
    };
    let changed = match score {
        Some(score) => content.insert(id.to_owned(), json!(score)) != Some(json!(score)),
        None => content.shift_remove(id).is_some(),
    };
    if changed {
        let content = (!content.is_empty()).then_some(Value::Object(content));
        set_extension(session, owner, SCORE, content)?;
    }
    Ok(())
}

/// `decide.score`：给一个候选在某一条上打分，传 `null` 清掉。
pub(super) fn score(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = wanted(args)?.to_owned();
    let score = number(args, "score", MAX_SCORE)?;
    let parent = session
        .doc()
        .topic(key)
        .and_then(|t| t.parent())
        .filter(|p| {
            session
                .doc()
                .topic(*p)
                .is_some_and(|p| p.children().contains(&key))
        })
        .ok_or_else(|| CommandError::BadArgs("要打分的主题得是某个主题的子主题".into()))?;
    let list = criteria(session, parent)?;
    let id = position(&list, &name)
        .and_then(|i| list[i]["id"].as_str())
        .ok_or_else(|| CommandError::BadArgs(format!("没有「{name}」这一条")))?;
    put_score(session, key, id, score)?;
    Ok(json!({"score": score}))
}

/// `decide.report`：排名、谁赢、改哪一条会换人。
pub(super) fn report(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let doc = session.doc();
    let Some(decision) = Decision::of(doc, key) else {
        return Err(CommandError::BadArgs(
            "这个主题下面还没有开始选，先用 decide.criterion 加一条看重的".into(),
        ));
    };
    let title = |k: TopicKey| doc.topic(k).map(|t| t.title_str().to_owned());
    let winners = decision.winners();
    let totals = decision.totals();
    let mut rows: Vec<(f64, Value)> = decision
        .choices
        .iter()
        .enumerate()
        .map(|(i, choice)| {
            let total = totals.as_ref().map(|t| t[i]);
            let scores: Map<String, Value> = decision
                .criteria
                .iter()
                .zip(&choice.scores)
                .map(|(c, s)| (c.name.clone(), json!(s)))
                .collect();
            (
                total.unwrap_or(0.0),
                json!({
                    "topic": id_of(session, choice.topic), "title": title(choice.topic),
                    "total": total, "best": winners.contains(&i), "scores": scores,
                }),
            )
        })
        .collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(json!({
        "criteria": decision.criteria.iter()
            .map(|c| json!({"name": c.name, "weight": c.weight}))
            .collect::<Vec<_>>(),
        "ranking": rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>(),
        "outOf": MAX_SCORE,
        // 没打分的格子按 0 分算，不为零时排名还不能当真。
        "missingScores": decision.missing(),
        "flips": decision.flips().iter().map(|f| json!({
            "criterion": decision.criteria[f.criterion].name,
            "from": decision.criteria[f.criterion].weight,
            "to": f.weight,
            "winner": title(f.winner),
            "topic": id_of(session, f.winner),
        })).collect::<Vec<_>>(),
    }))
}

/// `decide.clear`：不选了，标准和分数全部清掉，候选主题本身不动。
pub(super) fn clear(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let ids: Vec<String> = criteria(session, key)?
        .iter()
        .filter_map(|c| c["id"].as_str().map(str::to_owned))
        .collect();
    for child in session
        .doc()
        .topic(key)
        .map_or(Vec::new(), |t| t.children().to_vec())
    {
        for id in &ids {
            put_score(session, child, id, None)?;
        }
    }
    set_extension(session, Owner::Topic(key), DECISION, None)?;
    Ok(Value::Null)
}
