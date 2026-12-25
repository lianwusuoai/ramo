//! 平行方案：同一个主题下面做几版不同的内容，导图里只放当前这一版。
//!
//! 存在主题扩展 `ramo.variants`：
//! `{"active": "v1", "list": [{"id": "v1", "name": "A"}, {"id": "v2", "name": "B", "data": "…"}]}`。
//! 当前方案就是真实的下级主题，不存第二份；收起来的方案把下级写成一段文字放在 `data` 里
//! （写成文字，别的检查才不会把里面的主题 ID 当成真的引用）。`settled` 表示已经选定。
//! 原版打开时只看得到当前方案；原版另存后收起来的方案还在不在，未经原版确认。

use crate::numbers::extension;
use mm_model::Extra;
use serde_json::Value;

pub const VARIANTS: &str = "ramo.variants";

/// 主题下面那一行：当前是哪个方案、一共几个。选定以后就不标了。
pub fn line(extra: &Extra) -> Option<String> {
    let content = extension(extra, VARIANTS)?;
    if content.get("settled").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let list = content.get("list")?.as_array()?;
    let active = content.get("active")?.as_str()?;
    let at = list
        .iter()
        .position(|v| v.get("id").and_then(Value::as_str) == Some(active))?;
    let name = list[at].get("name")?.as_str()?;
    (list.len() > 1).then(|| format!("{name} ({}/{})", at + 1, list.len()))
}
