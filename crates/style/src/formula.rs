//! 主题里的公式：`[单价] * [数量]`、`合计()`、`花费 * 1.06`。
//!
//! 存在主题扩展 `ramo.formula`：`{"expr": "…"}`，只存算式，得数现算，画在主题下面。
//! `[名字]` 指同一张画布上标题叫这个名字的主题，先找离得近的。主题的值是它自己公式的得数；
//! 没有公式时取标题里的数或日期，例如「单价：12.5 元」是 12.5，名字是「单价」。
//! 主题可以起固定别名（扩展 `ramo.alias`：`{"name": "单价"}`），`[别名]` 先于标题，改标题也不会断。
//!
//! `@价格` 是主题自己的属性，`[主题]@价格` 是别的主题的，`合计(下级@价格)` 是子主题的；
//! 属性名里有空格时写 `@[含税 单价]`。花费、工时、开始、到期、进度、优先级也能这样取。
//! 日期可以相减得天数、加减天数：`[验收]@到期 - 今天()`、`日期(2026-12-27) + 7`。

mod run;

use crate::dates;
use crate::fields::{self, Worth};
use crate::numbers::{Numbers, extension, totals};
use mm_model::{Document, Extra, Topic, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

pub const FORMULA: &str = "ramo.formula";
pub const ALIAS: &str = "ramo.alias";
/// 画布上记着的、从别的导图读来的数。`[预算!单价]` 在这里找。
pub const OUTSIDE: &str = "ramo.outside";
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
    /// 日期只能相减，或者加减天数。
    Dates,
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
    /// 自己的属性。
    Field(String),
    /// 别的主题的属性：主题、属性名。
    TopicField(String, String),
    /// 子主题的属性，整个交给函数算。
    CallField(Func, String),
    Day(i64),
    Today,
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
                    let name = name.trim().to_owned();
                    skip_spaces(&mut chars);
                    out.push(if at_sign(&mut chars) {
                        Step::TopicField(name, field_name(&mut chars)?)
                    } else {
                        Step::Topic(name)
                    });
                    want_value = false;
                } else if c == '@' || c == '＠' {
                    out.push(Step::Field(field_name(&mut chars)?));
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
                    skip_spaces(&mut chars);
                    if matches!(name.as_str(), "children" | "下级" | "下級") && at_sign(&mut chars)
                    {
                        let field = field_name(&mut chars)?;
                        skip_spaces(&mut chars);
                        // 子主题有好几个，只能整个交给函数。
                        let closed = chars.next_if(|c| matches!(c, ')' | '）')).is_some();
                        match held.pop() {
                            Some(Held::Call(f, 0)) if closed && f != Func::Round => {
                                out.push(Step::CallField(f, field));
                            }
                            _ => return Err(Fault::Syntax),
                        }
                        want_value = false;
                        continue;
                    }
                    let called = chars.next_if(|c| matches!(c, '(' | '（')).is_some();
                    match (func(&name), called, name.as_str()) {
                        (Some(f), true, _) => held.push(Held::Call(f, 0)),
                        (None, true, "today" | "今天" | "date" | "日期") => {
                            let inside = until_closed(&mut chars)?;
                            let today = matches!(name.as_str(), "today" | "今天");
                            out.push(match (today, inside.is_empty()) {
                                (true, true) => Step::Today,
                                (false, false) => {
                                    Step::Day(dates::parse_day(&inside).ok_or(Fault::Syntax)?)
                                }
                                _ => return Err(Fault::Syntax),
                            });
                            want_value = false;
                        }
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

    /// 只取了属性的主题，不用等它的公式。
    fn field_topics(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|s| match s {
            Step::TopicField(name, _) => Some(name.as_str()),
            _ => None,
        })
    }

    /// 不写参数的函数要用子主题的值。
    fn uses_children(&self) -> bool {
        self.0.iter().any(|s| matches!(s, Step::Call(_, 0)))
    }

    fn uses_child_fields(&self) -> bool {
        self.0.iter().any(|s| matches!(s, Step::CallField(..)))
    }
}

type Letters<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn skip_spaces(chars: &mut Letters) {
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
}

fn at_sign(chars: &mut Letters) -> bool {
    chars.next_if(|c| matches!(c, '@' | '＠')).is_some()
}

/// `@` 后面的属性名：连着的字，或者用方括号括起来。
fn field_name(chars: &mut Letters) -> Result<String, Fault> {
    let mut name = String::new();
    if chars.next_if(|c| matches!(c, '[' | '【')).is_some() {
        loop {
            match chars.next().ok_or(Fault::Syntax)? {
                ']' | '】' => break,
                c => name.push(c),
            }
        }
    } else {
        while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || *c == '_') {
            name.push(c);
        }
    }
    let name = name.trim();
    (!name.is_empty())
        .then(|| name.to_owned())
        .ok_or(Fault::Syntax)
}

/// 把算式里的 `@旧名` 换成 `@新名`，方括号里的主题名不动。没有用到返回空。
pub fn rename_field(expr: &str, old: &str, new: &str) -> Option<String> {
    let mut out = String::with_capacity(expr.len());
    let mut chars = expr.chars().peekable();
    let mut changed = false;
    while let Some(c) = chars.next() {
        out.push(c);
        if matches!(c, '[' | '【') {
            for c in chars.by_ref() {
                out.push(c);
                if matches!(c, ']' | '】') {
                    break;
                }
            }
        } else if matches!(c, '@' | '＠') {
            let mut ahead = chars.clone();
            if field_name(&mut ahead).is_ok_and(|n| crate::fields::same_name(&n, old)) {
                chars = ahead;
                let plain = new.chars().all(|c| c.is_alphanumeric() || c == '_');
                out.push_str(&if plain {
                    new.to_owned()
                } else {
                    format!("[{new}]")
                });
                changed = true;
            } else if matches!(chars.peek(), Some('[' | '【')) {
                for c in chars.by_ref() {
                    out.push(c);
                    if matches!(c, ']' | '】') {
                        break;
                    }
                }
            }
        }
    }
    changed.then_some(out)
}

/// 日期函数括号里的字，去掉引号和空格，逗号当横线。
fn until_closed(chars: &mut Letters) -> Result<String, Fault> {
    let mut text = String::new();
    loop {
        match chars.next().ok_or(Fault::Syntax)? {
            ')' | '）' => return Ok(text),
            ',' | '，' => text.push('-'),
            '"' | '“' | '”' => {}
            c if c.is_whitespace() => {}
            c => text.push(c),
        }
    }
}

/// 主题的固定别名。
pub fn alias_of(extra: &Extra) -> Option<&str> {
    extension(extra, ALIAS)?.get("name")?.as_str()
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

/// 标题里能算的值：冒号后面整个是日期的算日期，否则取数。
fn title_worth(title: &str) -> Option<Worth> {
    let rest = title.split_once([':', '：', '=', '＝']).map(|(_, r)| r);
    if let Some(day) = rest.and_then(dates::parse_day) {
        return Some(Worth::Day(day as f64));
    }
    read_title(title).1.map(Worth::Number)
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

/// 一张画布上能被引用的名字。
struct Names<'a> {
    doc: &'a Document,
    aliases: HashMap<String, TopicKey>,
    titles: HashMap<String, Vec<TopicKey>>,
    /// 别的导图里的数，名字小写。属性写成 `预算!单价@价格`。
    outside: HashMap<String, Worth>,
}

impl<'a> Names<'a> {
    fn of(doc: &'a Document, root: TopicKey) -> Self {
        let mut names = Self {
            doc,
            aliases: HashMap::new(),
            titles: HashMap::new(),
            outside: outside(doc, root),
        };
        for key in doc.walk(root) {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            if let Some(alias) = alias_of(&topic.extra) {
                // 别名重复时用先出现的。
                names
                    .aliases
                    .entry(alias.trim().to_lowercase())
                    .or_insert(key);
            }
            let name = read_title(topic.title_str()).0.to_lowercase();
            names.titles.entry(name).or_default().push(key);
        }
        names
    }

    fn find(&self, from: TopicKey, name: &str) -> Option<TopicKey> {
        let name = name.trim().to_lowercase();
        self.aliases
            .get(&name)
            .copied()
            .or_else(|| nearest(self.doc, self.titles.get(&name)?, from))
    }

    fn children(&self, key: TopicKey) -> &'a [TopicKey] {
        self.doc.topic(key).map_or(&[], Topic::children)
    }
}

fn outside(doc: &Document, root: TopicKey) -> HashMap<String, Worth> {
    let sheet = doc.sheet_of(root).and_then(|i| doc.sheets().get(i));
    let content = sheet.and_then(|s| extension(&s.extra, OUTSIDE));
    let values = content
        .and_then(|c| c.get("values"))
        .and_then(Value::as_array);
    let one = |v: &Value| {
        let number = |key: &str| v.get(key).and_then(Value::as_f64);
        let worth = number("number")
            .map(Worth::Number)
            .or_else(|| number("day").map(Worth::Day))?;
        Some((v.get("name")?.as_str()?.to_lowercase(), worth))
    };
    values.into_iter().flatten().filter_map(one).collect()
}

/// 标题里的名字和数：`单价：12` 是「单价」和 12，没有数时整个是名字。
pub fn titled(title: &str) -> (&str, Option<f64>) {
    let (name, _) = read_title(title);
    match title_worth(title) {
        Some(Worth::Number(n)) if !name.is_empty() => (name, Some(n)),
        _ => (title, None),
    }
}

/// 一份导图里能被别处引用的数：带数的主题、有公式的主题和主题的属性，每个名字取第一个。
pub fn offers(doc: &Document, limit: usize) -> Vec<(String, Worth)> {
    let mut out: Vec<(String, Worth)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for sheet in doc.sheets() {
        let done = results(doc, sheet.root);
        for key in doc.walk(sheet.root) {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            let name = alias_of(&topic.extra).unwrap_or(read_title(topic.title_str()).0);
            if name.is_empty() || name.contains(['[', ']', '【', '】', '@', '!', '！']) {
                continue;
            }
            let own = match done.get(&key) {
                Some(result) => result.clone().ok(),
                None => title_worth(topic.title_str()),
            };
            let own = own.map(|w| (name.to_owned(), w));
            let fields = fields::list(&topic.extra)
                .filter_map(|(field, v)| Some((format!("{name}@{field}"), fields::worth(v)?)));
            for (name, worth) in own.into_iter().chain(fields) {
                if out.len() >= limit {
                    return out;
                }
                if seen.insert(name.to_lowercase()) {
                    out.push((name, worth));
                }
            }
        }
    }
    out
}

/// 按名字找 [`offers`] 里的一个数。公式算不出来时返回原因。
pub fn look_up(doc: &Document, name: &str) -> Option<Result<Worth, Fault>> {
    let (topic, field) = match name.split_once('@') {
        Some((topic, field)) => (topic.trim(), Some(field.trim())),
        None => (name.trim(), None),
    };
    doc.sheets().iter().find_map(|sheet| {
        let names = Names::of(doc, sheet.root);
        let wanted = topic.to_lowercase();
        let own = names.aliases.get(&wanted).copied();
        let mut all = own
            .into_iter()
            .chain(names.titles.get(&wanted).into_iter().flatten().copied());
        if let Some(field) = field {
            return all.find_map(|k| fields::worth_of(&doc.topic(k)?.extra, field).map(Ok));
        }
        let done = results(doc, sheet.root);
        all.find_map(|k| match done.get(&k) {
            Some(result) => Some(result.clone()),
            None => title_worth(doc.topic(k)?.title_str()).map(Ok),
        })
    })
}

/// 在 `from` 的算式里写 `[name]`，指的是哪个主题。
pub fn named(doc: &Document, root: TopicKey, from: TopicKey, name: &str) -> Option<TopicKey> {
    if name.contains([']', '】']) {
        return None;
    }
    Names::of(doc, root).find(from, name)
}

/// 每个公式用到了哪些主题，按写公式的主题在大纲里的先后。
pub fn uses(doc: &Document, root: TopicKey) -> Vec<(TopicKey, Vec<TopicKey>)> {
    let names = Names::of(doc, root);
    doc.walk(root)
        .filter_map(|key| {
            let formula = Formula::parse(text_of(&doc.topic(key)?.extra)?).ok()?;
            let mut used: Vec<TopicKey> = Vec::new();
            let named = formula.names().chain(formula.field_topics());
            let children = formula.uses_children() || formula.uses_child_fields();
            let below = names.children(key).iter().filter(|_| children).copied();
            for topic in named.filter_map(|n| names.find(key, n)).chain(below) {
                if !used.contains(&topic) {
                    used.push(topic);
                }
            }
            Some((key, used))
        })
        .collect()
}

/// 算一个公式时能看到的东西。
struct Around<'a> {
    names: &'a Names<'a>,
    key: TopicKey,
    done: &'a HashMap<TopicKey, Result<Worth, Fault>>,
    sums: Numbers,
}

impl Around<'_> {
    fn value(&self, key: TopicKey) -> Option<Result<Worth, Fault>> {
        match self.done.get(&key) {
            Some(result) => Some(result.clone()),
            None => title_worth(self.names.doc.topic(key)?.title_str()).map(Ok),
        }
    }

    fn named(&self, name: &str) -> Result<TopicKey, Fault> {
        let found = self.names.find(self.key, name);
        found.ok_or_else(|| Fault::Missing(name.into()))
    }
}

impl run::World for Around<'_> {
    fn topic(&self, name: &str) -> Result<Worth, Fault> {
        if let Some(worth) = self.names.outside.get(&name.to_lowercase()) {
            return Ok(*worth);
        }
        self.value(self.named(name)?)
            .unwrap_or_else(|| Err(Fault::NoNumber(name.into())))
    }

    fn field(&self, topic: Option<&str>, name: &str) -> Result<Worth, Fault> {
        if let Some(topic) = topic {
            let outside = format!("{topic}@{name}").to_lowercase();
            if let Some(worth) = self.names.outside.get(&outside) {
                return Ok(*worth);
            }
        }
        let key = topic.map_or(Ok(self.key), |t| self.named(t))?;
        let topic = self.names.doc.topic(key);
        topic
            .and_then(|t| fields::worth_of(&t.extra, name))
            .ok_or_else(|| Fault::NoNumber(format!("@{name}")))
    }

    fn children(&self) -> Result<Vec<Worth>, Fault> {
        let below = self.names.children(self.key).iter();
        below.filter_map(|k| self.value(*k)).collect()
    }

    fn child_fields(&self, name: &str) -> Vec<Worth> {
        let below = self.names.children(self.key).iter();
        below
            .filter_map(|k| fields::worth_of(&self.names.doc.topic(*k)?.extra, name))
            .collect()
    }

    fn sums(&self) -> Numbers {
        self.sums
    }
}

/// 整张画布的公式得数。
pub fn results(doc: &Document, root: TopicKey) -> HashMap<TopicKey, Result<Worth, Fault>> {
    let mut done = HashMap::new();
    let mut formulas: HashMap<TopicKey, Result<Formula, Fault>> = HashMap::new();
    let mut order = Vec::new();
    for key in doc.walk(root) {
        if let Some(text) = doc.topic(key).and_then(|t| text_of(&t.extra)) {
            formulas.insert(key, Formula::parse(text));
            order.push(key);
        }
    }
    if order.is_empty() {
        return done;
    }
    let names = Names::of(doc, root);
    let sums = totals(doc, root);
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
            let mut needs: Vec<TopicKey> =
                formula.names().filter_map(|n| names.find(key, n)).collect();
            if formula.uses_children() {
                needs.extend(names.children(key));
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
            let around = Around {
                names: &names,
                key,
                done: &done,
                sums: sums.get(&key).copied().unwrap_or_default(),
            };
            let result = formula.run(&around);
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
pub fn line(result: &Result<Worth, Fault>) -> String {
    match result {
        Ok(value) => format!("= {}", value.text()),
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

    struct Fixed;

    impl run::World for Fixed {
        fn topic(&self, _: &str) -> Result<Worth, Fault> {
            Ok(Worth::Number(3.0))
        }
        fn field(&self, topic: Option<&str>, name: &str) -> Result<Worth, Fault> {
            Ok(match (topic, name) {
                (None, "到期") => Worth::Day(20_814.0),
                (None, _) => Worth::Number(5.0),
                _ => Worth::Number(7.0),
            })
        }
        fn children(&self) -> Result<Vec<Worth>, Fault> {
            Ok([1.0, 2.0, 6.0].map(Worth::Number).to_vec())
        }
        fn child_fields(&self, name: &str) -> Vec<Worth> {
            match name {
                "到期" => vec![Worth::Day(20_000.0), Worth::Day(20_100.0)],
                _ => vec![Worth::Number(10.0), Worth::Number(20.0)],
            }
        }
        fn sums(&self) -> Numbers {
            Numbers {
                cost: Some(200.0),
                hours: None,
            }
        }
    }

    fn worth(text: &str) -> Result<Worth, Fault> {
        Formula::parse(text)?.run(&Fixed)
    }

    fn calc(text: &str) -> Result<f64, Fault> {
        worth(text).map(Worth::number)
    }

    #[test]
    fn fields_and_dates_join_in() {
        for (text, want) in [
            ("@单价 * 2", "10"),
            ("[A]@[含税 单价] + 1", "8"),
            ("合计(下级@单价)", "30"),
            ("max( children@到期 )", "2025-01-12"),
            ("日期(2026-12-27) + 7", "2027-01-03"),
            ("date(\"2027/1/3\") - date(2026, 12, 27)", "7"),
            ("@到期 - 1", "2026-12-26"),
            ("今天() - 今天()", "0"),
            ("个数(下级@到期)", "2"),
        ] {
            assert_eq!(worth(text).map(Worth::text).as_deref(), Ok(want), "{text}");
        }
        for text in [
            "@到期 + 今天()",
            "@到期 * 2",
            "-@到期",
            "合计(下级@到期)",
            "max(@到期, 3)",
        ] {
            assert_eq!(calc(text), Err(Fault::Dates), "{text}");
        }
        for text in [
            "下级@单价",
            "合计(下级@单价 + 1)",
            "合计(1, 下级@单价)",
            "@",
            "[A]@",
            "日期()",
            "今天(1)",
            "日期(2026-13-01)",
        ] {
            assert_eq!(calc(text), Err(Fault::Syntax), "{text}");
        }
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
