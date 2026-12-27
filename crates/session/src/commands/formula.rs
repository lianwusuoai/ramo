//! `formula.*`：主题里的公式。算法见 `mm_style::formula`。

use super::fields::{Owner, set_extension};
use super::{Args, id_of, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_layout::fields::Worth;
use mm_layout::formula::{self, FORMULA, Fault, Formula};
use serde_json::{Value, json};

/// 算不出来的原因，写给人看。
pub fn explain(fault: &Fault) -> String {
    match fault {
        Fault::Syntax => "算式写得不对，例子：[单价] * [数量]、合计()、花费 * 1.06".into(),
        Fault::Missing(name) => format!("这张画布上没有叫「{name}」的主题"),
        Fault::NoNumber(name) => format!("「{name}」里没有数，写成「{name}：100」这样"),
        Fault::Cycle => "几个公式互相用到对方，算不出来".into(),
        Fault::DivideByZero => "除数是 0，或者没有数可以算".into(),
        Fault::Dates => "日期只能相减，或者加减天数".into(),
    }
}

/// `formula.set`：写公式，写空的就去掉。
pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let expr = text(args, "expr").unwrap_or_default().trim().to_owned();
    if expr.is_empty() {
        let changed = set_extension(session, Owner::Topic(key), FORMULA, None)?;
        return Ok(json!({"topic": id_of(session, key), "changed": changed}));
    }
    // 写法不对的不存；名字暂时找不到的可以先存着，之后再补主题。
    Formula::parse(&expr).map_err(|f| CommandError::BadArgs(explain(&f)))?;
    let changed = set_extension(
        session,
        Owner::Topic(key),
        FORMULA,
        Some(formula::content(&expr)),
    )?;
    let doc = session.doc();
    let root = doc
        .sheet_of(key)
        .map(|i| doc.sheets()[i].root)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut out = json!({"topic": id_of(session, key), "changed": changed});
    if let Some(result) = formula::results(doc, root).get(&key) {
        report(&mut out, result);
    }
    Ok(out)
}

fn report(out: &mut Value, result: &Result<Worth, Fault>) {
    match result {
        Ok(Worth::Number(value)) => out["value"] = json!(value),
        Ok(day) => out["value"] = json!(day.text()),
        Err(fault) => out["problem"] = json!(explain(fault)),
    }
}

/// `formula.list`：画布上的公式和得数。
pub(super) fn list(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let doc = session.doc();
    let root = doc.sheets()[page].root;
    let results = formula::results(doc, root);
    let all: Vec<Value> = doc
        .walk(root)
        .filter_map(|k| {
            let topic = doc.topic(k)?;
            let mut row = json!({
                "topic": topic.id, "title": topic.title_str(),
                "expr": formula::text_of(&topic.extra)?,
            });
            report(&mut row, results.get(&k)?);
            Some(row)
        })
        .collect();
    Ok(json!({"formulas": all}))
}
