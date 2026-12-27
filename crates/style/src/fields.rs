//! 自定义属性：主题上的「名字：值」。
//!
//! 存在主题扩展 `ramo.fields`：`{"list": [{"name": "单价", "value": 12.5}, …]}`，值是文字或数字，
//! 日期写成 `2026-12-27` 这样的文字。画布扩展同名，存显示哪些：
//! `{"show": "none"}` 或 `{"show": ["单价"]}`，不写就是全部显示；`{"empty": true}` 连空的也显示。
//! provider 是千枝自己的，原版会不会显示、另存后留不留，未经原版确认。

use crate::dates;
use crate::numbers::{self, extension, plain};
use mm_model::Extra;
use serde_json::Value;

pub const FIELDS: &str = "ramo.fields";
/// 画布上一个主题最多显示几个属性、一个值最多显示几个字，免得把主题撑得很宽。
const SHOWN: usize = 6;
const SHOWN_CHARS: usize = 24;

/// 能参与计算的值。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Worth {
    Number(f64),
    /// 日期，1970-01-01 起第几天。
    Day(f64),
}

impl Worth {
    pub fn number(self) -> f64 {
        match self {
            Worth::Number(v) | Worth::Day(v) => v,
        }
    }

    pub fn text(self) -> String {
        match self {
            Worth::Number(v) => plain(v),
            Worth::Day(v) => dates::day_text(v.round() as i64),
        }
    }
}

/// 主题自己的属性，按文件里的顺序。写法不认识的条目跳过，不丢。
pub fn list(extra: &Extra) -> impl Iterator<Item = (&str, &Value)> {
    extension(extra, FIELDS)
        .and_then(|c| c.get("list")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((
                f.get("name")?.as_str()?,
                f.get("value").unwrap_or(&Value::Null),
            ))
        })
}

/// 名字对不对得上：不看大小写和两头的空格。
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim() == b.trim() || a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub fn get<'a>(extra: &'a Extra, name: &str) -> Option<&'a Value> {
    list(extra)
        .find(|(n, _)| same_name(n, name))
        .map(|(_, v)| v)
}

/// 值写成文字。没有填的是空串。
pub fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(v) if v.fract() == 0.0 && v.abs() < 1e15 => format!("{v:.0}"),
            _ => n.to_string(),
        },
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// 值能不能算：数字，或者写成年月日的日期。
pub fn worth(value: &Value) -> Option<Worth> {
    match value {
        Value::Number(n) => n.as_f64().map(Worth::Number),
        Value::String(s) => match dates::parse_day(s) {
            Some(day) => Some(Worth::Day(day as f64)),
            None => {
                let number: f64 = s.trim().replace(',', "").parse().ok()?;
                number.is_finite().then_some(Worth::Number(number))
            }
        },
        _ => None,
    }
}

/// 软件自带的属性，和自定义属性用同样的写法取：花费、工时、开始、到期、进度（0–100）、优先级。
pub fn builtin(extra: &Extra, name: &str) -> Option<Worth> {
    let task = |key: &str| extension(extra, "org.xmind.ui.task")?.get(key)?.as_f64();
    let day = |key: &str| task(key).map(|ms| Worth::Day(dates::day_of(ms as i64) as f64));
    match name.trim().to_lowercase().as_str() {
        "花费" | "花費" | "cost" => numbers::own(extra).cost.map(Worth::Number),
        "工时" | "工時" | "hours" => numbers::own(extra).hours.map(Worth::Number),
        "开始" | "開始" | "start" => day("start"),
        "到期" | "截止" | "due" => day("due"),
        "进度" | "進度" | "progress" => task("progress").map(|p| Worth::Number(p * 100.0)),
        "优先级" | "優先級" | "priority" => task("priority").map(Worth::Number),
        _ => None,
    }
}

/// 按名字取能算的值：自己填的同名属性优先，其次软件自带的。
pub fn worth_of(extra: &Extra, name: &str) -> Option<Worth> {
    match get(extra, name) {
        Some(value) => worth(value),
        None => builtin(extra, name),
    }
}

/// 这张画布显示哪些属性。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    /// `None` 全部显示；空的列表是都不显示。
    pub only: Option<Vec<String>>,
    /// 没有填值的也显示。
    pub empty: bool,
}

impl Display {
    pub fn of(sheet: &Extra) -> Self {
        let content = extension(sheet, FIELDS);
        let names = |list: &Vec<Value>| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        Self {
            only: match content.and_then(|c| c.get("show")) {
                Some(Value::String(s)) if s == "none" => Some(Vec::new()),
                Some(Value::Array(list)) => Some(names(list)),
                _ => None,
            },
            empty: content
                .and_then(|c| c.get("empty"))
                .and_then(Value::as_bool)
                == Some(true),
        }
    }

    /// 主题下面那一行，例如 `单价 12.5 · 供应商 甲`。没有要显示的返回 `None`。
    pub fn line(&self, extra: &Extra) -> Option<String> {
        let mut parts = Vec::new();
        let mut more = 0;
        for (name, value) in list(extra) {
            let shown = self
                .only
                .as_ref()
                .is_none_or(|l| l.iter().any(|n| same_name(n, name)));
            let value = match value {
                Value::Number(n) => plain(n.as_f64().unwrap_or(0.0)),
                other => text(other).split_whitespace().collect::<Vec<_>>().join(" "),
            };
            if !shown || (value.is_empty() && !self.empty) {
                continue;
            }
            if parts.len() == SHOWN {
                more += 1;
                continue;
            }
            let mut short: String = value.chars().take(SHOWN_CHARS).collect();
            if short.len() < value.len() {
                short.push('…');
            }
            let short = if short.is_empty() { "–" } else { &short };
            parts.push(format!("{} {short}", name.trim()));
        }
        if more > 0 {
            parts.push(format!("+{more}"));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn extra(content: Value) -> Extra {
        let ext = json!([{"provider": FIELDS, "content": content}]);
        Extra::from_iter([("extensions".to_owned(), ext)])
    }

    #[test]
    fn empty_fields_take_no_room_unless_asked() {
        let topic = extra(json!({"list": [
            {"name": "单价", "value": 1200.5}, {"name": "备注", "value": " "},
            {"name": "交货", "value": "2026-12-27"}, {"odd": 1}
        ]}));
        let line = |sheet: Value| Display::of(&extra(sheet)).line(&topic);
        assert_eq!(
            line(json!({})).as_deref(),
            Some("单价 1,200.5 · 交货 2026-12-27")
        );
        assert_eq!(line(json!({"show": "none"})), None);
        assert_eq!(line(json!({"show": ["备注"]})), None);
        assert_eq!(
            line(json!({"show": ["备注"], "empty": true})).as_deref(),
            Some("备注 –")
        );
        assert_eq!(worth_of(&topic, "交货"), Some(Worth::Day(20_814.0)));
        assert_eq!(worth_of(&topic, "备注"), None);
    }
}
