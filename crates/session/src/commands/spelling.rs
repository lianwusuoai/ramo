//! `edit.spellCheck`、`edit.learnWord`：查拼写、记住一个词。

use super::{Args, flag, required_topic, sheet, text, topic};
use crate::{CommandError, Session, spelling};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};

/// 最多列多少处，免得外文导图配错词典时一次返回上万条。
const MAX_HITS: usize = 500;

fn notes(session: &Session, key: TopicKey) -> Option<String> {
    let extra = &session.doc().topic(key)?.extra;
    let plain = extra.get("notes")?.pointer("/plain/content")?;
    plain.as_str().map(str::to_owned)
}

pub(super) fn check(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let speller = session.speller();
    let texts: Vec<(Option<TopicKey>, &str, String)> = if let Some(text) = text(args, "text") {
        vec![(None, "text", text.to_owned())]
    } else {
        let keys = match topic(session, args, "topic")? {
            Some(key) => vec![key],
            None => {
                let root = session.doc().sheets()[sheet(session, args)?].root;
                session.doc().walk(root).collect()
            }
        };
        keys.into_iter()
            .flat_map(|key| {
                let title = session.doc().topic(key).map(|t| t.title_str().to_owned());
                [
                    title.map(|t| (Some(key), "title", t)),
                    notes(session, key).map(|t| (Some(key), "notes", t)),
                ]
            })
            .flatten()
            .collect()
    };
    let learned: HashSet<String> = session.learned_words().into_iter().collect();
    let unique: BTreeSet<&str> = texts
        .iter()
        .flat_map(|(_, _, t)| spelling::words(t))
        .map(|(_, w)| w)
        .filter(|w| !learned.contains(&w.to_lowercase().replace('’', "'")))
        .collect();
    let list: Vec<&str> = unique.into_iter().collect();
    let Some(answers) = (speller.check)(&list) else {
        return Ok(json!({"available": false, "misspelled": []}));
    };
    let wrong: HashSet<&str> = list
        .iter()
        .zip(answers)
        .filter(|(_, ok)| !ok)
        .map(|(w, _)| *w)
        .collect();
    let mut hits = Vec::new();
    let mut total = 0;
    for (key, field, text) in &texts {
        for (_, word) in spelling::words(text) {
            if !wrong.contains(word) {
                continue;
            }
            total += 1;
            if hits.len() < MAX_HITS {
                hits.push(json!({
                    "topic": key.and_then(|k| Some(session.doc().topic(k)?.id.clone())),
                    "in": field,
                    "word": word,
                }));
            }
        }
    }
    // 只查一处时顺便给建议；整张画布的先只列出来，逐个要建议太慢。
    if texts.len() <= 2 {
        for hit in &mut hits {
            let word = hit["word"].as_str().unwrap_or_default().to_owned();
            hit["suggestions"] = json!((speller.suggest)(&word));
        }
    }
    Ok(json!({"available": true, "misspelled": hits, "total": total}))
}

pub(super) fn learn(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let word = text(args, "word").unwrap_or_default().to_owned();
    let count = session.learn_word(&word, flag(args, "forget") == Some(true))?;
    Ok(json!({"learned": count}))
}

/// `edit.fixSpelling`：把一个主题标题里的错词换掉。
pub(super) fn fix(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let word = text(args, "word").unwrap_or_default();
    let with = text(args, "with").unwrap_or_default();
    let title = session
        .doc()
        .topic(key)
        .map(|t| t.title_str().to_owned())
        .unwrap_or_default();
    let mut fixed = title.clone();
    // 从后往前换，前面的位置不会变；只换整个词，不动别的词里的一截。
    for (range, found) in spelling::words(&title).into_iter().rev() {
        if found == word {
            fixed.replace_range(range, with);
        }
    }
    if fixed == title {
        return Err(CommandError::BadArgs("标题里没有这个词".into()));
    }
    session.apply(Op::SetTitle {
        topic: key,
        title: Some(fixed.clone()),
    })?;
    Ok(json!({"title": fixed}))
}
