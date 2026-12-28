//! 每一层预设的样式。画布扩展 `ramo.levels`：
//! `{"2": {"properties": {"svg:fill": "#FFE08A"}, "deeper": true}}`，键是第几层
//! （中心主题是 0），`deeper` 表示更深的、没有单独预设的层也用它。
//! 属性名和主题自己的样式相同。Xmind 里看不到，另存后留不留未经原版确认。

use crate::numbers::extension;
use mm_model::Extra;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const LEVELS: &str = "ramo.levels";

#[derive(Default)]
pub(crate) struct Levels<'a> {
    list: BTreeMap<usize, (&'a Map<String, Value>, bool)>,
}

impl<'a> Levels<'a> {
    pub(crate) fn of(extra: &'a Extra) -> Self {
        let written = extension(extra, LEVELS).and_then(Value::as_object);
        let list = written
            .into_iter()
            .flatten()
            .filter_map(|(level, look)| {
                let deeper = look.get("deeper") == Some(&Value::Bool(true));
                let properties = look.get("properties")?.as_object()?;
                Some((level.parse().ok()?, (properties, deeper)))
            })
            .collect();
        Self { list }
    }

    pub(crate) fn at(&self, depth: usize) -> Option<&'a Map<String, Value>> {
        if let Some((exact, _)) = self.list.get(&depth) {
            return Some(exact);
        }
        let mut above = self.list.range(..depth).rev();
        above.find(|(_, (_, deeper))| *deeper).map(|(_, (p, _))| *p)
    }
}
