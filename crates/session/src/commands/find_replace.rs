//! 查找和替换共用同一套匹配规则。精确匹配按整个字段比较，查找顺序和大小写规则
//! 是本软件的约定，未经原版确认。docs/observed/01 只记录了面板开关的 C 档探针。

use super::elements::RICH_NOTES;
use super::fields::{Owner, set_field};
use super::{Args, flag, index, text};
use crate::{CommandError, Session};
use mm_model::{Op, Topic, TopicKey};
use mm_style::textmatch::{Matcher, Options};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::ops::Range;

struct Pattern {
    needle: String,
    advanced: Option<Matcher>,
    preserve: bool,
    unfinished: bool,
    case_sensitive: bool,
    exact: bool,
    notes: bool,
}

impl Pattern {
    fn new(args: &Args) -> Self {
        let needle = text(args, "text").unwrap_or_default();
        let case_sensitive = flag(args, "caseSensitive") == Some(true);
        let options = Options {
            case: case_sensitive,
            exact: flag(args, "exact") == Some(true),
            word: flag(args, "wholeWord") == Some(true),
            accents: flag(args, "ignoreAccents") == Some(true),
            spaces: flag(args, "ignoreCjkSpaces") == Some(true),
        };
        Self {
            advanced: (options.accents || options.word || options.spaces)
                .then(|| Matcher::new(needle, options)),
            preserve: flag(args, "preserveStyles") == Some(true),
            unfinished: flag(args, "unfinished") == Some(true),
            needle: if case_sensitive {
                needle.into()
            } else {
                needle.to_lowercase()
            },
            case_sensitive,
            exact: flag(args, "exact") == Some(true),
            notes: flag(args, "includeNotes") == Some(true),
        }
    }

    fn normalized<'a>(&self, value: &'a str) -> Cow<'a, str> {
        if self.case_sensitive || self.advanced.is_some() {
            Cow::Borrowed(value)
        } else {
            Cow::Owned(value.to_lowercase())
        }
    }

    fn accepts(&self, node: &Topic) -> bool {
        if !self.unfinished {
            return true;
        }
        let task = mm_style::numbers::extension(&node.extra, "org.xmind.ui.task");
        mm_style::conditions::done(task) == Some(false)
            && task.and_then(|v| v.get("status")?.as_str()) != Some("cancelled")
    }
    fn contains(&self, value: &str) -> bool {
        if let Some(m) = &self.advanced {
            return if m.is_empty() {
                self.needle.is_empty() && (!self.exact || value.is_empty())
            } else {
                m.contains(value)
            };
        }
        let normalized = self.normalized(value);
        self.ranges(value, &normalized).next().is_some()
    }

    /// 大小写转换可能改变字节数，甚至把一个字符变成多个码点（如 İ）。
    /// 按匹配顺序同步推进原文游标，只接受两端都对应原文字符边界的结果。
    fn ranges<'a>(
        &'a self,
        original: &'a str,
        normalized: &'a str,
    ) -> impl Iterator<Item = Range<usize>> + 'a {
        let direct = self.case_sensitive || original.is_ascii();
        let mut chars = original.chars();
        let (mut source, mut lower) = (0, 0);
        let mut offset = move |target| {
            if direct {
                return Some(target);
            }
            while lower < target {
                let c = chars.next()?;
                source += c.len_utf8();
                lower += c.to_lowercase().map(char::len_utf8).sum::<usize>();
            }
            (lower == target).then_some(source)
        };
        let advanced = self.advanced.as_ref().map(|m| m.ranges(original));
        let plain = normalized
            .match_indices(&self.needle)
            .filter_map(move |(start, m)| {
                if self.exact && m.len() != normalized.len() {
                    return None;
                }
                Some(offset(start)?..offset(start + m.len())?)
            });
        advanced
            .into_iter()
            .flatten()
            .chain(plain.take(if self.advanced.is_none() {
                usize::MAX
            } else {
                0
            }))
    }
}

fn roots<'a>(
    session: &'a Session,
    args: &Args,
) -> Result<impl Iterator<Item = (&'a mm_model::Sheet, TopicKey)>, CommandError> {
    let doc = session.doc();
    let branch = super::topic(session, args, "branch")?;
    let target = branch.and_then(|k| doc.sheet_of(k));
    Ok(doc
        .sheets()
        .iter()
        .enumerate()
        .filter_map(move |(i, sheet)| {
            (branch.is_none() || target == Some(i)).then_some((sheet, branch.unwrap_or(sheet.root)))
        }))
}

fn linked(node: &Topic) -> bool {
    mm_style::numbers::extension(&node.extra, mm_layout::TITLE_LINKS).is_some()
}

fn note(node: &Topic) -> Option<&str> {
    node.extra.get("notes")?.pointer("/plain/content")?.as_str()
}

pub(super) fn search(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let pattern = Pattern::new(args);
    let tabs = flag(args, "allTabs") == Some(true);
    if tabs && (args.contains_key("occurrence") || args.contains_key("branch"))
        || args.contains_key("offset") && args.contains_key("occurrence")
    {
        return Err(CommandError::BadArgs("跨导图或分页查找的范围有冲突".into()));
    }
    if args.contains_key("occurrence") {
        if args.contains_key("limit") {
            return Err(CommandError::BadArgs("按位置查找时不能指定 limit".into()));
        }
        return scan(session, args, &pattern, None);
    }
    // 保留 doc.search 原有的按主题返回数组、空串列出全部主题的用法。
    let limit = index(args, "limit").unwrap_or(100);
    let mut skip = index(args, "offset").unwrap_or_default();
    let mut hits = Vec::new();
    'maps: for (tab, page) in session.tabs().enumerate() {
        if !tabs && tab != session.tab_index() {
            continue;
        }
        let doc = page.doc();
        let name = doc
            .sheets()
            .first()
            .and_then(|s| doc.topic(s.root))
            .map(Topic::title_str)
            .unwrap_or_default();
        for (sheet, root) in roots(page, args)? {
            for key in doc.walk(root) {
                if hits.len() >= limit {
                    break 'maps;
                }
                let Some(node) = doc.topic(key).filter(|node| pattern.accepts(node)) else {
                    continue;
                };
                if pattern.contains(node.title_str())
                    || (pattern.notes && note(node).is_some_and(|n| pattern.contains(n)))
                {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let mut row = json!({"id":node.id,"title":node.title,"sheet":sheet.id});
                    if tabs {
                        row["tab"] = json!(tab);
                        row["map"] = json!(name.chars().take(100).collect::<String>());
                        row["page"] = json!(sheet.title);
                    }
                    hits.push(row);
                }
            }
        }
    }
    Ok(Value::Array(hits))
}

pub(super) fn replace(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    scan(
        session,
        args,
        &Pattern::new(args),
        text(args, "replacement"),
    )
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Note,
}

impl Field {
    fn protected(self, node: &Topic, preserve: bool) -> bool {
        match self {
            Self::Title => {
                !preserve
                    && (node
                        .extra
                        .get("attributedTitle")
                        .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
                        || linked(node))
            }
            Self::Note => node
                .extra
                .get("notes")
                .is_some_and(|notes| RICH_NOTES.iter().any(|k| notes.get(*k).is_some())),
        }
    }

    fn apply(
        self,
        session: &mut Session,
        key: TopicKey,
        updated: String,
    ) -> Result<(), CommandError> {
        let owner = Owner::Topic(key);
        match self {
            Self::Title => {
                session.apply(Op::SetTitle {
                    topic: key,
                    title: Some(updated),
                })?;
                if super::fields::field(session, owner, "titleUnedited") == Some(&Value::Bool(true))
                {
                    set_field(session, owner, "titleUnedited", None)?;
                }
            }
            Self::Note => {
                let mut notes = super::fields::field(session, owner, "notes")
                    .cloned()
                    .ok_or_else(|| super::fields::unknown_shape("notes"))?;
                let content = notes
                    .pointer_mut("/plain/content")
                    .ok_or_else(|| super::fields::unknown_shape("notes.plain"))?;
                *content = Value::String(updated);
                set_field(session, owner, "notes", Some(notes))?;
            }
        }
        Ok(())
    }
}

/// 限制一次命令生成的文本总量，避免短查找词搭配超长替换串耗尽内存。
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

fn append(out: &mut String, part: &str, remaining: &mut usize) -> Result<(), CommandError> {
    *remaining = remaining
        .checked_sub(part.len())
        .ok_or_else(|| CommandError::BadArgs("替换后的文本总量超过 64 MiB，请分次替换".into()))?;
    out.push_str(part);
    Ok(())
}

fn scan(
    session: &mut Session,
    args: &Args,
    pattern: &Pattern,
    replacement: Option<&str>,
) -> Result<Value, CommandError> {
    if pattern.needle.is_empty() || pattern.advanced.as_ref().is_some_and(Matcher::is_empty) {
        return Err(CommandError::BadArgs("查找文字不能为空".into()));
    }
    let all = flag(args, "all") == Some(true);
    let occurrence = index(args, "occurrence");
    if all && occurrence.is_some() {
        return Err(CommandError::BadArgs(
            "全部替换时不能指定 occurrence".into(),
        ));
    }
    let target = occurrence.unwrap_or(0);
    let doc = session.doc();
    let mut count = 0usize;
    let mut next = target.saturating_add(1);
    let mut skipped_notes = 0usize;
    let mut replaced = 0usize;
    let mut hit = Value::Null;
    let mut changes = Vec::new();
    let mut remaining = MAX_OUTPUT;
    for (sheet, root) in roots(session, args)? {
        for key in doc.walk(root) {
            let Some(node) = doc.topic(key).filter(|node| pattern.accepts(node)) else {
                continue;
            };
            let plain = if pattern.notes { note(node) } else { None };
            if pattern.notes && plain.is_none() && node.extra.contains_key("notes") {
                skipped_notes += 1;
            }
            let fields = [(Field::Title, Some(node.title_str())), (Field::Note, plain)];
            for (field, value) in fields {
                let Some(value) = value else { continue };
                let normalized = pattern.normalized(value);
                let field_start = count;
                let mut updated = String::new();
                let rich = matches!(field, Field::Title)
                    && pattern.preserve
                    && (node.extra.contains_key("attributedTitle") || linked(node));
                let mut edits = Vec::new();
                let mut cursor = 0;
                for range in pattern.ranges(value, &normalized) {
                    let selected = count == target;
                    count += 1;
                    if !all && !selected {
                        continue;
                    }
                    let matched = &value[range.clone()];
                    let Some(new) = replacement else {
                        let before = &value[..range.start];
                        let start = before.char_indices().rev().nth(17).map_or(0, |(i, _)| i);
                        hit = json!({
                            "id": node.id,
                            "sheet": sheet.id,
                            "field": match field { Field::Title => "title", Field::Note => "note" },
                            "protected": field.protected(node,pattern.preserve),
                            "before": &before[start..],
                            "matched": matched,
                            "after": value[range.end..].chars().take(18).collect::<String>(),
                        });
                        continue;
                    };
                    if matched == new {
                        continue;
                    }
                    if field.protected(node, pattern.preserve) {
                        return Err(CommandError::BadArgs(format!(
                            "主题 {} 命中富文本，不能安全替换，未修改文档",
                            node.id
                        )));
                    }
                    append(&mut updated, &value[cursor..range.start], &mut remaining)?;
                    append(&mut updated, new, &mut remaining)?;
                    cursor = range.end;
                    if rich {
                        edits.push(range);
                    }
                    replaced += 1;
                }
                if cursor != 0 {
                    let inserted_end = updated.len();
                    append(&mut updated, &value[cursor..], &mut remaining)?;
                    // 单次替换后从新文字的末尾继续，不重复选中新插入的匹配。
                    if !all {
                        let normalized = pattern.normalized(&updated);
                        next = field_start
                            + pattern
                                .ranges(&updated, &normalized)
                                .take_while(|r| r.start < inserted_end)
                                .count();
                    }
                    changes.push((field, key, updated, edits));
                }
            }
        }
    }
    if replacement.is_none() {
        return Ok(json!({"count": count, "match": hit, "skippedNotes": skipped_notes}));
    }
    if occurrence.is_some() && target >= count {
        return Err(CommandError::BadArgs(format!(
            "只有 {count} 处匹配，找不到序号 {target}"
        )));
    }
    for (field, key, updated, edits) in changes {
        if edits.is_empty() {
            field.apply(session, key, updated)?;
        } else {
            super::rich_title::replace_ranges(
                session,
                key,
                &edits,
                replacement.unwrap_or_default(),
            )?;
            if super::fields::field(session, Owner::Topic(key), "titleUnedited")
                == Some(&Value::Bool(true))
            {
                set_field(session, Owner::Topic(key), "titleUnedited", None)?;
            }
        }
    }
    Ok(json!({
        "count": count,
        "replaced": replaced,
        "nextOccurrence": (!all && count > 0).then_some(next),
        "skippedNotes": skipped_notes,
    }))
}
