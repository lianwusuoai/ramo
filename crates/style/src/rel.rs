//! 联系线附加画法的存法：两端各写几个字，交叉处画跳线。
//!
//! 两端的文字存在联系自己的扩展 `ramo.relEnds`：`{"start": "1", "end": "多"}`；
//! 跳线存在画布扩展 `ramo.relJumps`：`{"style": "arc"}`。原版看不到这两样。

use crate::numbers::extension;
use mm_model::Extra;
use serde_json::Value;

pub const REL_ENDS: &str = "ramo.relEnds";
/// 联系线的笔记：`{"text": "…"}`。原版看不到。
pub const REL_NOTE: &str = "ramo.relNote";
pub const REL_JUMPS: &str = "ramo.relJumps";

/// 交叉处怎么画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    /// 后画的线拱起一小段弧，从先画的线上跨过去。
    Arc,
    /// 后画的线在交叉处断开。
    Gap,
}

/// 画布的跳线设置，没设时为 `None`。
pub fn jump_of(extra: &Extra) -> Option<Jump> {
    match extension(extra, REL_JUMPS)?.get("style")?.as_str()? {
        "arc" => Some(Jump::Arc),
        "gap" => Some(Jump::Gap),
        _ => None,
    }
}

/// 联系两端写的字，没写的为空。
pub fn end_texts(rel: &Value) -> [&str; 2] {
    let content = rel.as_object().and_then(|r| extension(r, REL_ENDS));
    ["start", "end"].map(|key| {
        content
            .and_then(|c| c.get(key)?.as_str())
            .unwrap_or_default()
    })
}

/// 联系线上的笔记，没写时为 `None`。
pub fn rel_note(rel: &Value) -> Option<&str> {
    let content = extension(rel.as_object()?, REL_NOTE)?;
    content.get("text")?.as_str().filter(|t| !t.is_empty())
}
