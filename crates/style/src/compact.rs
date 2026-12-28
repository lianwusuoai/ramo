//! 主题怎么收起来、怎么排：长标题只显示几行、缩成小点、标记放在标题上方、下级靠哪头对齐。
//!
//! 都存在千枝自己的扩展里（格式见 docs/format/02 §13），Xmind 里看不到，
//! 另存后留不留未经原版确认。

use crate::numbers::extension;
use mm_model::Extra;
use serde_json::Value;

/// 标题最多显示几行：`{"lines": 2}`。
pub const CLAMP: &str = "ramo.clamp";
/// 缩成小点：`{"enabled": true}`。
pub const DOT: &str = "ramo.dot";
/// 标记放哪里，主题和画布都能写：`{"at": "above"}` 或 `{"at": "beside"}`。
pub const MARKER_PLACE: &str = "ramo.markerPlace";
/// 下级和它对齐哪里：`{"at": "first"}` 或 `{"at": "last"}`。
pub const CHILD_ALIGN: &str = "ramo.childAlign";

fn place<'a>(extra: &'a Extra, provider: &str) -> Option<&'a str> {
    extension(extra, provider)?.get("at")?.as_str()
}

pub fn clamp(extra: &Extra) -> Option<usize> {
    let lines = extension(extra, CLAMP)?.get("lines")?.as_u64()?;
    (1..=100).contains(&lines).then_some(lines as usize)
}

pub fn is_dot(extra: &Extra) -> bool {
    extension(extra, DOT).and_then(|c| c.get("enabled")) == Some(&Value::Bool(true))
}

/// 自己写了的照自己的，没写就是 `None`，看画布的。
pub fn markers_above(extra: &Extra) -> Option<bool> {
    match place(extra, MARKER_PLACE)? {
        "above" => Some(true),
        "beside" => Some(false),
        _ => None,
    }
}

/// 主题对着第一个下级、最后一个下级，还是正中间。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChildAlign {
    First,
    #[default]
    Middle,
    Last,
}

pub fn child_align(extra: &Extra) -> ChildAlign {
    match place(extra, CHILD_ALIGN) {
        Some("first") => ChildAlign::First,
        Some("last") => ChildAlign::Last,
        _ => ChildAlign::Middle,
    }
}
