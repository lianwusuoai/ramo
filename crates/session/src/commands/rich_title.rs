//! 标题里的局部格式：一部分文字加粗、加底色、加链接，或者整个标题用 Markdown 写。
//!
//! 样式存在原版的 `attributedTitle` 分段里（底色是 `fo:background-color`，行内代码是
//! 等宽字体）。原版的分段没有链接，局部链接存在主题扩展 `ramo.titleLinks`：
//! `{"links": [{"at": 3, "text": "官网", "url": "https://…"}]}`，`at` 是第几个字。

use super::fields::{Owner, set_extension, set_field, unknown_shape};
use super::{Args, required_topic, text};
use crate::{CommandError, Session};
use mm_layout::{TITLE_LINKS, title_links};
use mm_model::{Op, Topic, TopicKey};
use serde_json::{Map, Value, json};

const WEIGHT: &str = "fo:font-weight";
const SLANT: &str = "fo:font-style";
const LINES: &str = "fo:text-decoration";
const FAMILY: &str = "fo:font-family";
const PAPER: &str = "fo:background-color";
pub(super) const MONO: &str = "monospace";
pub(super) const MARK: &str = "#FFF176";

/// 一个字的样式：分段上除 `text` 外的键，加上链接。
#[derive(Clone, Default, PartialEq)]
struct Look {
    props: Map<String, Value>,
    link: Option<String>,
}

/// 逐字的标题：每个字和它的样式在 `looks` 里的下标。
struct Rich {
    chars: Vec<(char, usize)>,
    looks: Vec<Look>,
}

impl Rich {
    fn of(topic: &Topic) -> Result<Rich, CommandError> {
        let title = topic.title_str();
        let mut rich = Rich {
            chars: Vec::new(),
            looks: Vec::new(),
        };
        match topic.extra.get("attributedTitle") {
            None | Some(Value::Null) => {}
            Some(Value::Array(runs)) => {
                for run in runs {
                    let mut props = run
                        .as_object()
                        .ok_or_else(|| unknown_shape("attributedTitle"))?
                        .clone();
                    let Some(Value::String(text)) = props.shift_remove("text") else {
                        return Err(unknown_shape("attributedTitle"));
                    };
                    rich.push(&text, Look { props, link: None });
                }
            }
            Some(_) => return Err(unknown_shape("attributedTitle")),
        }
        // 分段和标题对不上（别的软件只改了标题）时以标题为准。
        if !rich.chars.iter().map(|c| c.0).eq(title.chars()) {
            rich = Rich {
                chars: Vec::new(),
                looks: Vec::new(),
            };
            rich.push(title, Look::default());
        }
        let links = title_links(topic);
        if let Some(items) = topic.extra.get("extensions").and_then(Value::as_array) {
            for item in items
                .iter()
                .filter(|e| e.get("provider").and_then(Value::as_str) == Some(TITLE_LINKS))
            {
                let known = item
                    .get("content")
                    .and_then(Value::as_object)
                    .filter(|o| o.len() == 1)
                    .and_then(|o| o.get("links"))
                    .and_then(Value::as_array)
                    .is_some_and(|a| {
                        a.len() == links.len()
                            && a.iter()
                                .all(|l| l.as_object().is_some_and(|o| o.len() == 3))
                    });
                if !known {
                    return Err(unknown_shape(TITLE_LINKS));
                }
            }
        }
        for (range, url) in links {
            rich.edit(range, |look| look.link = Some(url.to_string()));
        }
        Ok(rich)
    }

    fn push(&mut self, text: &str, look: Look) {
        self.looks.push(look);
        let at = self.looks.len() - 1;
        self.chars.extend(text.chars().map(|c| (c, at)));
    }

    fn edit(&mut self, range: std::ops::Range<usize>, mut change: impl FnMut(&mut Look)) {
        let base = self.looks.len();
        // 旧样式下标 → 改过的新样式下标。
        let mut moved = std::collections::HashMap::new();
        let end = range.end.min(self.chars.len());
        for i in range.start.min(end)..end {
            let old = self.chars[i].1;
            let new = match moved.get(&old) {
                Some(to) => *to,
                None => {
                    let mut look = self.looks[old].clone();
                    change(&mut look);
                    self.looks.push(look);
                    moved.insert(old, base + moved.len());
                    base + moved.len() - 1
                }
            };
            self.chars[i].1 = new;
        }
    }

    /// 相邻同样式的字并成一段。
    fn runs(&self) -> Vec<(String, &Look)> {
        let mut out: Vec<(String, &Look)> = Vec::new();
        for &(c, at) in &self.chars {
            let look = &self.looks[at];
            match out.last_mut() {
                Some((text, last)) if *last == look => text.push(c),
                _ => out.push((c.to_string(), look)),
            }
        }
        out
    }

    fn save(&self, session: &mut Session, key: TopicKey) -> Result<bool, CommandError> {
        let owner = Owner::Topic(key);
        let runs = self.runs();
        let title: String = self.chars.iter().map(|c| c.0).collect();
        let mut changed = false;
        if session
            .doc()
            .topic(key)
            .is_some_and(|t| t.title_str() != title)
        {
            let title = Some(title);
            session.apply(Op::SetTitle { topic: key, title })?;
            changed = true;
        }
        let styled = runs.iter().any(|(_, look)| !look.props.is_empty());
        let parts = runs.iter().map(|(text, look)| {
            let mut part = Map::new();
            part.insert("text".into(), json!(text));
            part.extend(look.props.clone());
            Value::Object(part)
        });
        let parts = styled.then(|| Value::Array(parts.collect()));
        let had = session
            .doc()
            .topic(key)
            .and_then(|t| t.extra.get("attributedTitle"));
        // 原来就是空数组的留着，不为没变的东西改文件。
        if !(parts.is_none() && had.is_some_and(|v| *v == json!([]))) {
            changed |= set_field(session, owner, "attributedTitle", parts)?;
        }
        let mut at = 0;
        let mut links = Vec::new();
        for (text, look) in &runs {
            if let Some(url) = &look.link {
                links.push(json!({"at": at, "text": text, "url": url}));
            }
            at += text.chars().count();
        }
        let links = (!links.is_empty()).then(|| json!({ "links": links }));
        Ok(set_extension(session, owner, TITLE_LINKS, links)? || changed)
    }
}

fn topic_of(session: &Session, key: TopicKey) -> Result<&Topic, CommandError> {
    let topic = session.doc().topic(key);
    topic.ok_or_else(|| mm_model::ModelError::NoSuchTopic.into())
}

/// 改标题文字，没动到的部分保留局部格式和链接；新打的字跟前一个字的样式走。
pub(super) fn retitle(session: &mut Session, key: TopicKey, new: &str) -> Result<(), CommandError> {
    let mut rich = Rich::of(topic_of(session, key)?)?;
    let new: Vec<char> = new.chars().collect();
    let old = &rich.chars;
    let head = old.iter().zip(&new).take_while(|(a, b)| a.0 == **b).count();
    let room = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take(room).take_while(|(a, b)| a.0 == **b).count();
    let (from, to) = (head, old.len() - tail);
    let near = match head {
        0 => old.first(),
        _ => old.get(head - 1),
    };
    let near = near.map(|c| c.1);
    let mut look = near.map(|at| rich.looks[at].clone()).unwrap_or_default();
    // 接在链接后面打字，不把链接拉长。
    if from == to {
        look.link = None;
    }
    rich.looks.push(look);
    let at = rich.looks.len() - 1;
    let middle = new[head..new.len() - tail].iter().map(|c| (*c, at));
    rich.chars.splice(from..to, middle);
    rich.save(session, key)?;
    Ok(())
}

/// 局部链接只收网页和邮件地址。
fn check_url(url: &str) -> Result<(), CommandError> {
    if mm_layout::valid_title_url(url) {
        return Ok(());
    }
    Err(CommandError::BadArgs(format!(
        "请写完整地址，如 https://example.com，而不是 {url}"
    )))
}

fn word<'a>(look: &'a Look, key: &str) -> &'a str {
    look.props
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn is_bold(look: &Look) -> bool {
    mm_layout::font_weight(word(look, WEIGHT)).is_some_and(|w| w >= 600)
}

/// 打开或关掉装饰线里的一种，另一种不动。
fn set_line(look: &mut Look, line: &str, on: bool) {
    let old = word(look, LINES).to_string();
    let mut lines: Vec<&str> = old
        .split_whitespace()
        .filter(|w| *w != line && *w != "none")
        .collect();
    if on {
        lines.push(line);
    }
    match lines.is_empty() {
        true => look.props.shift_remove(LINES),
        false => look.props.insert(LINES.into(), json!(lines.join(" "))),
    };
}

fn put(look: &mut Look, key: &str, value: Option<&str>) {
    match value {
        Some(value) => look.props.insert(key.into(), json!(value)),
        None => look.props.shift_remove(key),
    };
}

/// `text.part`：标题里第几个字到第几个字换样式。样式已经全有时去掉。
pub(super) fn part(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut rich = Rich::of(topic_of(session, key)?)?;
    let count = rich.chars.len();
    let index = |name: &str, default: usize| {
        let n = args.get(name).and_then(Value::as_u64);
        n.map_or(default, |n| usize::try_from(n).unwrap_or(usize::MAX))
    };
    let (start, end) = (index("fromChar", 0), index("toChar", count));
    if start >= end || end > count {
        return Err(CommandError::BadArgs(format!(
            "标题有 {count} 个字，选的范围 {start} 到 {end} 不对"
        )));
    }
    let format = text(args, "format").unwrap_or_default();
    let value = text(args, "value").map(str::trim).filter(|v| !v.is_empty());
    let looks = || rich.chars[start..end].iter().map(|c| &rich.looks[c.1]);
    let all = |test: &dyn Fn(&Look) -> bool| looks().all(test);
    let line = |name: &'static str| move |l: &Look| word(l, LINES).contains(name);
    let on = match format {
        "bold" => !all(&is_bold),
        "italic" => !all(&|l| word(l, SLANT) == "italic"),
        "underline" => !all(&line("underline")),
        "strike" => !all(&line("line-through")),
        "code" => !all(&|l| word(l, FAMILY) == MONO),
        "highlight" => value.is_some() || !all(&|l| !word(l, PAPER).is_empty()),
        "color" => value.is_some(),
        "link" => value.is_some(),
        "clear" => false,
        other => {
            return Err(CommandError::BadArgs(format!(
                "没有 {other} 这种局部格式，可用：bold、italic、underline、strike、code、highlight、color、link、clear"
            )));
        }
    };
    if matches!(format, "highlight" | "color")
        && let Some(v) = value
        && mm_layout::Color::parse(v).is_none()
    {
        return Err(CommandError::BadArgs(format!(
            "{v} 不是有效的颜色（#RRGGBB 或 #RRGGBBAA）"
        )));
    }
    if format == "link"
        && let Some(url) = value
    {
        check_url(url)?;
    }
    rich.edit(start..end, |look| match format {
        "bold" => put(look, WEIGHT, on.then_some("700")),
        "italic" => put(look, SLANT, on.then_some("italic")),
        "underline" => set_line(look, "underline", on),
        "strike" => set_line(look, "line-through", on),
        "code" => put(look, FAMILY, on.then_some(MONO)),
        "highlight" => put(look, PAPER, on.then_some(value.unwrap_or(MARK))),
        "color" => put(look, "fo:color", value),
        "link" => look.link = value.map(str::to_string),
        _ => *look = Look::default(),
    });
    let changed = rich.save(session, key)?;
    Ok(json!({"changed": changed, "on": on, "markdown": session.title_markdown(key)}))
}

/// `topic.markdown`：整个标题按 Markdown 写。块级的写法（标题、列表）不解释，照字面显示。
pub(super) fn markdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let raw = text(args, "markdown").unwrap_or_default();
    let source = if super::flag(args, "parseTags") == Some(true) {
        let Some(source) = super::title_tags::apply(session, args, raw)? else {
            return Ok(
                json!({"changed":true,"title":topic_of(session,key)?.title_str(),"markdown":session.title_markdown(key)}),
            );
        };
        source
    } else {
        raw
    };
    let spans = mm_import::inline(source);
    let title: String = spans.iter().map(|s| s.text.as_str()).collect();
    // 颜色、字号这些 Markdown 写不出的，文字没动过的部分照旧留着。
    let text_changed = topic_of(session, key)?.title_str() != title;
    retitle(session, key, &title)?;
    let mut rich = Rich::of(topic_of(session, key)?)?;
    let mut at = 0;
    for span in spans {
        let end = at + span.text.chars().count();
        rich.edit(at..end, |look| {
            if span.bold != is_bold(look) {
                put(look, WEIGHT, span.bold.then_some("700"));
            }
            put(look, SLANT, span.italic.then_some("italic"));
            set_line(look, "line-through", span.strike);
            if span.code != (word(look, FAMILY) == MONO) {
                put(look, FAMILY, span.code.then_some(MONO));
            }
            if span.mark == word(look, PAPER).is_empty() {
                put(look, PAPER, span.mark.then_some(MARK));
            }
            look.link = span.link.clone().filter(|url| check_url(url).is_ok());
        });
        at = end;
    }
    let changed = rich.save(session, key)? || text_changed;
    super::topic_edit::clear_callout_placeholder(session, key)?;
    let markdown = session.title_markdown(key);
    Ok(json!({"changed": changed, "title": title, "markdown": markdown}))
}

/// 普通文字里会被当成格式的符号前面加反斜杠；不加也读得对就不加。
fn escaped(text: &str) -> String {
    let spans = mm_import::inline(text);
    let plain: String = spans.iter().map(|s| s.text.as_str()).collect();
    if plain == text && spans.iter().all(|s| !s.is_styled() && s.link.is_none()) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `pref.markdownTitles`：编辑标题时用 Markdown 写。
pub(super) fn preference(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = super::flag(args, "enabled").unwrap_or(!session.markdown_titles());
    session.set_preference("markdownTitles", json!(enabled))?;
    Ok(json!({ "enabled": enabled }))
}

impl Session {
    pub fn markdown_titles(&self) -> bool {
        self.preference("markdownTitles") == Some(&Value::Bool(true))
    }

    /// 标题有没有局部格式或局部链接。
    pub fn has_rich_title(&self, key: TopicKey) -> bool {
        let topic = self.doc().topic(key);
        topic.is_some_and(|t| {
            let runs = t.extra.get("attributedTitle").and_then(Value::as_array);
            runs.is_some_and(|r| !r.is_empty()) || !title_links(t).is_empty()
        })
    }

    /// 标题的 Markdown 写法，编辑框里显示用。
    pub fn title_markdown(&self, key: TopicKey) -> String {
        let topic = self.doc().topic(key);
        let Some(rich) = topic.and_then(|t| Rich::of(t).ok()) else {
            return topic.map(|t| t.title_str().to_string()).unwrap_or_default();
        };
        let mut out = String::new();
        for (text, look) in rich.runs() {
            // 记号要紧贴文字，前后的空白放到外面。
            let body = text.trim();
            let lead = &text[..text.len() - text.trim_start().len()];
            let rest = &text[lead.len() + body.len()..];
            let code = word(look, FAMILY) == MONO && !body.contains('`');
            let marks = [
                ("**", is_bold(look)),
                ("*", word(look, SLANT) == "italic"),
                ("~~", word(look, LINES).contains("line-through")),
                ("==", !word(look, PAPER).is_empty()),
                ("`", code),
            ];
            let marks = marks.iter().filter(|(_, on)| *on && !body.is_empty());
            let open: String = marks.clone().map(|(m, _)| *m).collect();
            let close: String = marks.rev().map(|(m, _)| *m).collect();
            let body = match code {
                true => body.to_string(),
                false => escaped(body),
            };
            out.push_str(lead);
            out.push_str(&match &look.link {
                Some(url) => format!("[{open}{body}{close}](<{url}>)"),
                None => format!("{open}{body}{close}"),
            });
            out.push_str(rest);
        }
        out
    }
}

/// 千枝自己的主题说明，未经原版确认。新版本添加的字段即使收起时也要留下。
fn read_details(s: &Session, key: TopicKey) -> Result<Map<String, Value>, CommandError> {
    match super::fields::extension(s, Owner::Topic(key), mm_layout::DETAILS)? {
        None => Ok(Map::new()),
        Some((_, Value::Object(o)))
            if o.get("text").is_some_and(Value::is_string)
                && o.get("collapsed").is_none_or(Value::is_boolean) =>
        {
            Ok(o)
        }
        _ => Err(unknown_shape(mm_layout::DETAILS)),
    }
}
pub(super) fn details(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let text = text(args, "text").unwrap_or_default();
    let mut o = read_details(s, key)?;
    if text.is_empty()
        && o.keys()
            .any(|k| !matches!(k.as_str(), "text" | "collapsed"))
    {
        return Err(unknown_shape(mm_layout::DETAILS));
    }
    o.insert("text".into(), json!(text));
    o.insert("collapsed".into(), json!(false));
    set_extension(
        s,
        Owner::Topic(key),
        mm_layout::DETAILS,
        (!text.is_empty()).then(|| Value::Object(o)),
    )?;
    Ok(json!({"text":text,"collapsed":false}))
}
pub(super) fn toggle_details(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let mut o = read_details(s, key)?;
    if o.is_empty() {
        return Ok(json!({"changed":false}));
    }
    let collapsed = super::flag(args, "collapsed")
        .unwrap_or(o.get("collapsed").and_then(Value::as_bool) != Some(true));
    o.insert("collapsed".into(), json!(collapsed));
    let changed = set_extension(
        s,
        Owner::Topic(key),
        mm_layout::DETAILS,
        Some(Value::Object(o)),
    )?;
    Ok(json!({"changed":changed,"collapsed":collapsed}))
}

/// 命中范围按原文的字节计算。单次扫描替换，区间外逐字保留原样式及链接。
pub(super) fn replace_ranges(
    session: &mut Session,
    key: TopicKey,
    edits: &[std::ops::Range<usize>],
    replacement: &str,
) -> Result<(), CommandError> {
    let topic = topic_of(session, key)?;
    let text = topic.title_str();
    if let Some(runs) = topic.extra.get("attributedTitle").and_then(Value::as_array)
        && !runs.is_empty()
        && !runs
            .iter()
            .filter_map(|v| v.get("text")?.as_str())
            .flat_map(str::chars)
            .eq(text.chars())
    {
        return Err(unknown_shape("attributedTitle"));
    }
    let mut rich = Rich::of(topic)?;
    let mut out = Vec::new();
    let (mut byte, mut at) = (0, 0);
    for r in edits {
        let first = at + text[byte..r.start].chars().count();
        out.extend_from_slice(&rich.chars[at..first]);
        let style = rich.chars[first].1;
        out.extend(replacement.chars().map(|c| (c, style)));
        at = first + text[r.clone()].chars().count();
        byte = r.end;
    }
    out.extend_from_slice(&rich.chars[at..]);
    rich.chars = out;
    rich.save(session, key)?;
    Ok(())
}
