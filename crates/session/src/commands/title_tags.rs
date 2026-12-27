//! 标题尾部的 @负责人 和 #标签，显式确认后才转换。普通回车原样保留。
use super::{Args, CommandError, Session, elements, task};
use serde_json::Value;

/// 返回原始标题中后缀标记开始的位置。邮箱、C#、# 标题都不算。
pub fn suffix(text: &str) -> Option<usize> {
    let mut start = None;
    let mut end = text.trim_end();
    while !end.is_empty() {
        let token = end
            .rsplit_once(char::is_whitespace)
            .map_or(end, |(_, token)| token);
        if !token.starts_with(['@', '#']) || token.len() <= 1 {
            break;
        }
        let offset = end.len() - token.len();
        start = Some(offset);
        end = end[..offset].trim_end();
    }
    start
}

pub(super) fn apply<'a>(
    session: &mut Session,
    args: &Args,
    title: &'a str,
) -> Result<Option<&'a str>, CommandError> {
    let Some(offset) = suffix(title) else {
        return Ok(Some(title));
    };
    let mut params = Args::new();
    let topic = super::required_topic(session, args, "topic")?;
    params.insert("topic".into(), Value::String(super::id_of(session, topic)));
    let mut task_exists = false;
    for token in title[offset..].split_whitespace() {
        let value = Value::String(token[1..].to_owned());
        if token.starts_with('#') {
            params.insert("label".into(), value);
            elements::insert_label(session, &params)?;
            params.remove("label");
        } else {
            if !task_exists {
                let key = super::required_topic(session, &params, "topic")?;
                if task::read_task_content(session, key)?.is_none() {
                    task::insert_task(session, &params)?;
                }
                task_exists = true;
            }
            params.insert("add".into(), value);
            task::task_assignee(session, &params)?;
            params.remove("add");
        }
    }
    let title = title[..offset].trim_end();
    Ok((!title.is_empty()).then_some(title))
}
