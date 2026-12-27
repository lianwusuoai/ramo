//! 只录单主题的外观、标记、标签和任务状态。不会记录标题和笔记、文件路径、目标 ID。
//! 回放始终选用当前主题，每一步都重新核对命令种类和参数；一组只记一次撤销。
use super::{Args, Effect, find, flag, id_of, required_topic};
use crate::{CommandError, Session};
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Recorder {
    last: Option<Value>,
    draft: Option<Vec<Value>>,
    overflow: bool,
}

const MAX: usize = 128;
fn permitted(id: &str) -> bool {
    matches!(
        id,
        "insert.marker"
            | "insert.label"
            | "text.bold"
            | "text.italic"
            | "text.underline"
            | "text.strikethrough"
            | "text.align"
            | "text.color"
            | "text.fontFamily"
            | "text.fontSize"
            | "text.fontWeight"
            | "style.shape"
            | "style.fillColor"
            | "style.fillPattern"
            | "style.borderColor"
            | "style.borderWidth"
            | "style.borderPattern"
            | "style.branchShape"
            | "style.branchColor"
            | "style.branchPattern"
            | "task.priority"
            | "task.progress"
            | "todo.check"
            | "todo.uncheck"
    )
}

impl Recorder {
    pub(crate) fn capture(&mut self, id: &str, args: &Args) {
        if !permitted(id) || !args.get("topic").is_some_and(Value::is_string) {
            return;
        }
        let mut data = args.clone();
        data.remove("topic");
        let step = json!({"id":id,"args":data});
        if let Some(steps) = &mut self.draft {
            if steps.len() >= MAX {
                self.overflow = true;
            } else {
                steps.push(step.clone());
            }
        }
        self.last = Some(step);
    }
}

impl Session {
    pub fn recording_steps(&self) -> bool {
        self.recorder.draft.is_some()
    }
    pub fn can_repeat_step(&self) -> bool {
        self.recorder.last.is_some()
    }
    pub fn has_recorded_steps(&self) -> bool {
        self.preference("recordedSteps")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
    }
}

fn invalid() -> CommandError {
    CommandError::BadArgs("没有可重放的操作".into())
}

pub(super) fn record(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "discard") == Some(true) {
        s.recorder.draft = None;
        s.recorder.overflow = false;
        return Ok(json!({"recording":false,"count":0}));
    }
    let enable = flag(args, "enabled").unwrap_or(!s.recording_steps());
    if enable {
        let draft = s.recorder.draft.get_or_insert_with(Vec::new);
        return Ok(json!({"recording":true,"count":draft.len()}));
    }
    let Some(steps) = &s.recorder.draft else {
        return Err(invalid());
    };
    if s.recorder.overflow {
        return Err(CommandError::BadArgs(
            "录制超过 128 步，请取消后分段录制".into(),
        ));
    }
    let count = steps.len();
    if count > 0 {
        s.set_preference("recordedSteps", Value::Array(steps.clone()))?;
    }
    s.recorder.draft = None;
    Ok(json!({"recording":false,"count":count}))
}

pub(super) fn replay(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let id = id_of(s, key);
    let steps = if flag(args, "last") == Some(true) {
        vec![s.recorder.last.clone().ok_or_else(invalid)?]
    } else {
        s.preference("recordedSteps")
            .and_then(Value::as_array)
            .filter(|v| !v.is_empty() && v.len() <= MAX)
            .cloned()
            .ok_or_else(invalid)?
    };
    for step in &steps {
        let name = step["id"]
            .as_str()
            .filter(|name| permitted(name))
            .ok_or_else(invalid)?;
        let command = find(name)
            .filter(|c| c.effect == Effect::Edit)
            .ok_or_else(invalid)?;
        let mut params = step["args"].as_object().cloned().ok_or_else(invalid)?;
        params.insert("topic".into(), json!(id));
        command.check_args(&params)?;
        (command.run)(s, &params)?;
    }
    Ok(json!({"topic":id,"count":steps.len()}))
}
