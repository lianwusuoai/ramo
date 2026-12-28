//! `pref.menus`：工具栏和右键菜单放哪些项。只存与默认不同的部分，默认变了跟着变。

use super::{Args, flag, text};
use crate::{CommandError, Session};
use serde_json::{Map, Value, json};

const KEY: &str = "menuChoices";
const PLACES: [&str; 2] = ["toolbar", "context"];
/// 每处最多加几项，再多就放不下了。
const MOST: usize = 24;

/// 存着的一组名字。写法不认识的当没有。
fn names(data: &Value, place: &str, kind: &str) -> Vec<String> {
    let list = data.get(place).and_then(|p| p.get(kind));
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

impl Session {
    /// `place` 是 toolbar 或 context；`kind` 是 add（加进来的）或 hide（藏起来的）。
    pub fn menu_choices(&self, place: &str, kind: &str) -> Vec<String> {
        self.preference(KEY)
            .map(|data| names(data, place, kind))
            .unwrap_or_default()
    }
}

pub(super) fn choose(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let bad = |s: &str| CommandError::BadArgs(s.into());
    let mut data = Map::new();
    for place in PLACES {
        let kinds = ["add", "hide"].map(|k| (k.to_owned(), json!(session.menu_choices(place, k))));
        data.insert(place.into(), Value::Object(kinds.into_iter().collect()));
    }
    let mut data = Value::Object(data);
    if args.is_empty() {
        return Ok(data);
    }
    let place = text(args, "place").unwrap_or_default();
    if !PLACES.contains(&place) {
        return Err(bad("place 只能是 toolbar 或 context"));
    }
    if flag(args, "reset") == Some(true) {
        data[place] = json!({"add": [], "hide": []});
    } else {
        let item = text(args, "item").unwrap_or_default().trim();
        if item.is_empty() || item.len() > 1024 {
            return Err(bad("请指明菜单项"));
        }
        let change = text(args, "change").unwrap_or_default();
        if !["add", "hide", "default"].contains(&change) {
            return Err(bad("change 只能是 add、hide 或 default"));
        }
        for kind in ["add", "hide"] {
            let mut list = names(&data, place, kind);
            let there = list.iter().any(|n| n == item);
            if kind != change {
                list.retain(|n| n != item);
            } else if !there {
                if kind == "add" && list.len() >= MOST {
                    return Err(CommandError::BadArgs(format!("最多加 {MOST} 项")));
                }
                list.push(item.to_owned());
            }
            data[place][kind] = json!(list);
        }
    }
    session.set_preference(KEY, data.clone())?;
    Ok(data)
}
