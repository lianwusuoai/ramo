//! 主题里的公式：`[单价] * [数量]`、`合计()`、`花费 * 1.06`。
//!
//! 存在主题扩展 `ramo.formula`：`{"expr": "…"}`，只存算式，得数现算，画在主题下面。
//! `[名字]` 指同一张画布上标题叫这个名字的主题，先找离得近的。主题的值是它自己公式的得数；
//! 没有公式时取标题里的数，例如「单价：12.5 元」是 12.5，名字是「单价」。

use crate::numbers::{Numbers, extension, plain, totals};
use mm_model::{Document, Extra, Topic, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

pub const FORMULA: &str = "ramo.formula";
pub const MAX_LENGTH: usize = 500;

/// 算不出来的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// 算式写法不对。
    Syntax,
    /// 没有叫这个名字的主题。
    Missing(String),
    /// 这个主题里没有数。
    NoNumber(String),
    /// 几个公式互相指着，转圈了。
    Cycle,
    DivideByZero,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Sum,
    Average,
    Max,
    Min,
    Count,
    Round,
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Number(f64),
    Topic(String),
    Cost,
    Hours,
    Negate,
    Percent,
    Binary(char),
    Call(Func, usize),
}

/// 解析好的算式，按计算先后排（后缀写法）。
#[derive(Clone, Debug, PartialEq)]
pub struct Formula(Vec<Step>);

enum Held {
    Binary(char),
    Negate,
    Open,
    /// 函数的括号：函数、已有几个参数。
    Call(Func, usize),
}

fn weight(op: char) -> u8 {
    if matches!(op, '+' | '-') { 1 } else { 2 }
}

fn func(name: &str) -> Option<Func> {
    Some(match name {
        "sum" | "合计" | "合計" | "求和" => Func::Sum,
        "avg" | "average" | "平均" => Func::Average,
        "max" | "最大" => Func::Max,
        "min" | "最小" => Func::Min,
        "count" | "个数" | "個數" => Func::Count,
        "round" | "取整" => Func::Round,
        _ => return None,
    })
}

impl Formula {
    /// 解析算式。开头的等号可写可不写。
    pub fn parse(text: &str) -> Result<Formula, Fault> {
        if text.chars().count() > MAX_LENGTH {
            return Err(Fault::Syntax);
        }
        let text = text.trim();
        let text = text.strip_prefix(['=', '＝']).unwrap_or(text);
        let mut chars = text.chars().peekable();
        let mut out = Vec::new();
        let mut held: Vec<Held> = Vec::new();
        // 接下来该是一个数，还是一个运算符。
        let mut want_value = true;
        let release = |held: &mut Vec<Held>, out: &mut Vec<Step>, floor: u8| {
            loop {
                match held.last() {
                    Some(Held::Negate) => out.push(Step::Negate),
                    Some(Held::Binary(op)) if weight(*op) >= floor => out.push(Step::Binary(*op)),
                    _ => return,
                }
                held.pop();
            }
        };
        while let Some(c) = chars.next() {
            if c.is_whitespace() {
                continue;
            }
            if want_value {
                if c.is_ascii_digit() || c == '.' {
                    let mut number = String::from(c);
                    while let Some(d) =
                        chars.next_if(|d| d.is_ascii_digit() || *d == '.' || *d == '_')
                    {
                        number.push(d);
                    }
                    let value: f64 = number.parse().map_err(|_| Fault::Syntax)?;
                    out.push(Step::Number(value));
                    want_value = false;
                } else if c == '[' || c == '【' {
                    let mut name = String::new();
                    loop {
                        match chars.next() {
                            Some(']' | '】') => break,
                            Some(c) => name.push(c),
                            None => return Err(Fault::Syntax),
                        }
                    }
                    if name.trim().is_empty() {
                        return Err(Fault::Syntax);
                    }
                    out.push(Step::Topic(name.trim().to_owned()));
                    want_value = false;
                } else if c == '-' || c == '－' {
                    held.push(Held::Negate);
                } else if c == '(' || c == '（' {
                    held.push(Held::Open);
                } else if (c == ')' || c == '）') && matches!(held.last(), Some(Held::Call(_, 0)))
                {
                    // `合计()`：不写参数。
                    if let Some(Held::Call(f, _)) = held.pop() {
                        out.push(Step::Call(f, 0));
                    }
                    want_value = false;
                } else if c.is_alphabetic() {
                    let mut name: String = c.to_lowercase().collect();
                    while let Some(c) = chars.next_if(|c| c.is_alphanumeric()) {
                        name.extend(c.to_lowercase());
                    }
                    while chars.next_if(|c| c.is_whitespace()).is_some() {}
                    let called = chars.next_if(|c| matches!(c, '(' | '（')).is_some();
                    match (func(&name), called, name.as_str()) {
                        (Some(f), true, _) => held.push(Held::Call(f, 0)),
                        (None, false, "cost" | "花费" | "花費") => {
                            out.push(Step::Cost);
                            want_value = false;
                        }
                        (None, false, "hours" | "工时" | "工時") => {
                            out.push(Step::Hours);
                            want_value = false;
                        }
                        _ => return Err(Fault::Syntax),
                    }
                } else {
                    return Err(Fault::Syntax);
                }
                continue;
            }
            let op = match c {
                '×' | '＊' => '*',
                '÷' | '／' => '/',
                '＋' => '+',
                '－' => '-',
                c => c,
            };
            match op {
                '+' | '-' | '*' | '/' => {
                    release(&mut held, &mut out, weight(op));
                    held.push(Held::Binary(op));
                    want_value = true;
                }
                '%' | '％' => out.push(Step::Percent),
                ',' | '，' => {
                    release(&mut held, &mut out, 0);
                    let Some(Held::Call(_, given)) = held.last_mut() else {
                        return Err(Fault::Syntax);
                    };
                    *given += 1;
                    want_value = true;
                }
                ')' | '）' => {
                    release(&mut held, &mut out, 0);
                    match held.pop() {
                        Some(Held::Open) => {}
                        Some(Held::Call(f, given)) => out.push(Step::Call(f, given + 1)),
                        _ => return Err(Fault::Syntax),
                    }
                }
                _ => return Err(Fault::Syntax),
            }
        }
        release(&mut held, &mut out, 0);
        let bad_round = |s: &Step| matches!(s, Step::Call(Func::Round, n) if !(1..=2).contains(n));
        if want_value || !held.is_empty() || out.iter().any(bad_round) {
            return Err(Fault::Syntax);
        }
        Ok(Formula(out))
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|s| match s {
            Step::Topic(name) => Some(name.as_str()),
            _ => None,
        })
    }

    /// 不写参数的函数要用子主题的值。
    fn uses_children(&self) -> bool {
        self.0.iter().any(|s| matches!(s, Step::Call(_, 0)))
    }

    fn run(
        &self,
        named: &dyn Fn(&str) -> Result<f64, Fault>,
        children: &[f64],
        sum: Numbers,
    ) -> Result<f64, Fault> {
        let mut stack: Vec<f64> = Vec::new();
        for step in &self.0 {
            let value = match step {
                Step::Number(v) => *v,
                Step::Topic(name) => named(name)?,
                Step::Cost => sum.cost.unwrap_or(0.0),
                Step::Hours => sum.hours.unwrap_or(0.0),
                Step::Negate => -stack.pop().ok_or(Fault::Syntax)?,
                Step::Percent => stack.pop().ok_or(Fault::Syntax)? / 100.0,
                Step::Binary(op) => {
                    let b = stack.pop().ok_or(Fault::Syntax)?;
                    let a = stack.pop().ok_or(Fault::Syntax)?;
                    match op {
                        '+' => a + b,
                        '-' => a - b,
                        '*' => a * b,
                        _ if b == 0.0 => return Err(Fault::DivideByZero),
                        _ => a / b,
                    }
                }
                Step::Call(f, given) => {
                    let at = stack.len().checked_sub(*given).ok_or(Fault::Syntax)?;
                    let own = stack.split_off(at);
                    let values = if *given == 0 { children } else { &own };
                    match f {
                        Func::Sum => values.iter().sum(),
                        Func::Count => values.len() as f64,
                        // 一个数也没有时没有平均、最大可言。
                        Func::Average if values.is_empty() => return Err(Fault::DivideByZero),
                        Func::Average => values.iter().sum::<f64>() / values.len() as f64,
                        Func::Max => values.iter().copied().reduce(f64::max).unwrap_or(0.0),
                        Func::Min => values.iter().copied().reduce(f64::min).unwrap_or(0.0),
                        Func::Round => {
                            let places = own.get(1).copied().unwrap_or(0.0).clamp(0.0, 9.0) as i32;
                            let scale = 10f64.powi(places);
                            (own.first().copied().unwrap_or(0.0) * scale).round() / scale
                        }
                    }
                }
            };
            if !value.is_finite() {
                return Err(Fault::Syntax);
            }
            stack.push(value);
        }
        stack.pop().ok_or(Fault::Syntax)
    }
}

/// 主题上写的算式。
pub fn text_of(extra: &Extra) -> Option<&str> {
    extension(extra, FORMULA)?.get("expr")?.as_str()
}

/// `root` 下面有没有公式。
pub fn any(doc: &Document, root: TopicKey) -> bool {
    doc.walk(root)
        .filter_map(|k| doc.topic(k))
        .any(|t| text_of(&t.extra).is_some())
}

/// 标题分成名字和数：「单价：12.5 元」是（单价，12.5）。没有冒号时名字是整个标题。
pub fn read_title(title: &str) -> (&str, Option<f64>) {
    let title = title.trim();
    if let Some((name, rest)) = title.split_once([':', '：', '=', '＝']) {
        return (name.trim(), number_in(rest));
    }
    (title, number_in(title))
}

/// 文字里最后一个数。认千位分隔、负号和百分号。
fn number_in(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let end = chars.iter().rposition(char::is_ascii_digit)?;
    let mut start = end;
    while start > 0 {
        let c = chars[start - 1];
        let joined = c.is_ascii_digit()
            || (matches!(c, '.' | ',') && start > 1 && chars[start - 2].is_ascii_digit());
        if !joined {
            break;
        }
        start -= 1;
    }
    let digits: String = chars[start..=end].iter().filter(|c| **c != ',').collect();
    let mut value: f64 = digits.parse().ok()?;
    // 「2-3 天」里的横线不是负号。
    let minus = start > 0
        && matches!(chars[start - 1], '-' | '－' | '−')
        && (start == 1 || !chars[start - 2].is_alphanumeric());
    if minus {
        value = -value;
    }
    if matches!(chars.get(end + 1), Some('%' | '％')) {
        value /= 100.0;
    }
    Some(value)
}

/// 整张画布的公式得数。
pub fn results(doc: &Document, root: TopicKey) -> HashMap<TopicKey, Result<f64, Fault>> {
    let mut done = HashMap::new();
    if !any(doc, root) {
        return done;
    }
    let mut formulas: HashMap<TopicKey, Result<Formula, Fault>> = HashMap::new();
    let mut named: HashMap<String, Vec<TopicKey>> = HashMap::new();
    let mut order = Vec::new();
    for key in doc.walk(root) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        if let Some(text) = text_of(&topic.extra) {
            formulas.insert(key, Formula::parse(text));
            order.push(key);
        }
        let name = read_title(topic.title_str()).0.to_lowercase();
        named.entry(name).or_default().push(key);
    }
    let sums = totals(doc, root);
    let find = |from: TopicKey, name: &str| nearest(doc, named.get(&name.to_lowercase())?, from);
    let children = |key: TopicKey| doc.topic(key).map_or(&[][..], Topic::children);
    // 先算被用到的。进来时标记正在算，再碰到就是转圈。
    let mut busy: HashMap<TopicKey, bool> = HashMap::new();
    for start in order {
        let mut stack = vec![start];
        while let Some(&key) = stack.last() {
            if done.contains_key(&key) {
                stack.pop();
                continue;
            }
            let formula = match formulas.get(&key) {
                Some(Ok(formula)) => formula,
                Some(Err(fault)) => {
                    done.insert(key, Err(fault.clone()));
                    continue;
                }
                None => {
                    stack.pop();
                    continue;
                }
            };
            let mut needs: Vec<TopicKey> = formula.names().filter_map(|n| find(key, n)).collect();
            if formula.uses_children() {
                needs.extend(children(key));
            }
            needs.retain(|k| formulas.contains_key(k) && !done.contains_key(k));
            if busy.insert(key, true).is_none() && !needs.is_empty() {
                if needs.iter().any(|k| busy.contains_key(k)) {
                    done.insert(key, Err(Fault::Cycle));
                } else {
                    stack.extend(needs);
                }
                continue;
            }
            if !needs.is_empty() {
                done.insert(key, Err(Fault::Cycle));
                continue;
            }
            let value_of = |k: TopicKey| match done.get(&k) {
                Some(result) => Some(result.clone()),
                None => read_title(doc.topic(k)?.title_str()).1.map(Ok),
            };
            let result = (|| {
                let mut own = Vec::new();
                if formula.uses_children() {
                    for child in children(key) {
                        if let Some(value) = value_of(*child) {
                            own.push(value?);
                        }
                    }
                }
                let look = |name: &str| {
                    let topic = find(key, name).ok_or_else(|| Fault::Missing(name.into()))?;
                    value_of(topic).unwrap_or_else(|| Err(Fault::NoNumber(name.into())))
                };
                formula.run(&look, &own, sums.get(&key).copied().unwrap_or_default())
            })();
            done.insert(key, result);
        }
    }
    done
}

/// 同名的主题里离得最近的一个：共同的上级越靠下越近。不算自己。
fn nearest(doc: &Document, all: &[TopicKey], from: TopicKey) -> Option<TopicKey> {
    let mut above: HashMap<TopicKey, usize> = HashMap::new();
    let mut at = Some(from);
    while let Some(key) = at {
        above.insert(key, above.len());
        at = doc.topic(key).and_then(Topic::parent);
    }
    all.iter().copied().filter(|k| *k != from).min_by_key(|k| {
        let mut at = Some(*k);
        while let Some(key) = at {
            if let Some(distance) = above.get(&key) {
                return *distance;
            }
            at = doc.topic(key).and_then(Topic::parent);
        }
        usize::MAX
    })
}

/// 主题下面那一行。算不出来时写问号，原因在公式窗口里说。
pub fn line(result: &Result<f64, Fault>) -> String {
    match result {
        Ok(value) => format!("= {}", plain(*value)),
        Err(_) => "= ?".into(),
    }
}

/// 主题的公式内容，写进扩展用。
pub fn content(expr: &str) -> Value {
    serde_json::json!({ "expr": expr })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(text: &str) -> Result<f64, Fault> {
        let sum = Numbers {
            cost: Some(200.0),
            hours: None,
        };
        Formula::parse(text)?.run(&|_| Ok(3.0), &[1.0, 2.0, 6.0], sum)
    }

    #[test]
    fn precedence_signs_functions_and_full_width_signs() {
        for (text, want) in [
            ("1+2*3", 7.0),
            ("=(1+2)*3", 9.0),
            ("10-4-3", 3.0),
            ("2*-3+1", -5.0),
            ("-2*3-1", -7.0),
            ("８", f64::NAN),
            ("花费×6％", 12.0),
            ("合计()+平均（）", 12.0),
            ("max([a],7,2)-min()", 6.0),
            ("round(10/3, 2)", 3.33),
            ("cost + hours", 200.0),
            ("count()", 3.0),
        ] {
            match calc(text) {
                Ok(got) => assert!((got - want).abs() < 1e-9, "{text} = {got}"),
                Err(_) => assert!(want.is_nan(), "{text}"),
            }
        }
        for bad in [
            "", "1+", "(1", "1)", "1 2", "foo()", "sum(,)", "[a", "1..2", "sum", "round()",
        ] {
            assert_eq!(calc(bad), Err(Fault::Syntax), "{bad}");
        }
        assert_eq!(calc("1/(2-2)"), Err(Fault::DivideByZero));
        assert!(calc(&"(".repeat(400)).is_err());
    }

    #[test]
    fn numbers_are_read_from_titles() {
        for (title, want) in [
            ("单价：12.5 元", ("单价", Some(12.5))),
            ("预算 = 1,200,000", ("预算", Some(1_200_000.0))),
            ("3 个人", ("3 个人", Some(3.0))),
            ("折扣: 85%", ("折扣", Some(0.85))),
            ("温差：-4", ("温差", Some(-4.0))),
            ("用 2-3 天", ("用 2-3 天", Some(3.0))),
            ("随便", ("随便", None)),
        ] {
            assert_eq!(read_title(title), want);
        }
    }
}
