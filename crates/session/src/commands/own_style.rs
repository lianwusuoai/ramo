//! 整套换风格时，主题自己改过的样式怎么办：保留，或者跟回新风格。

use super::fields::{Owner, field, set_field};
use super::{Args, sheet, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Value, json};

/// 换配色时会和新配色打架的键。
const COLOR_KEYS: &[&str] = &[
    "svg:fill",
    "fo:color",
    "line-color",
    "border-line-color",
    "multi-line-colors",
];
/// 换骨架时会和新骨架打架的键。
const SHAPE_KEYS: &[&str] = &[
    "shape-class",
    "line-class",
    "line-width",
    "line-pattern",
    "border-line-width",
    "border-line-pattern",
    "fill-pattern",
];

#[derive(Clone, Copy)]
pub(super) enum Scope {
    Colors,
    Shapes,
    All,
}

impl Scope {
    fn parse(name: &str) -> Result<Scope, CommandError> {
        match name {
            "colors" => Ok(Scope::Colors),
            "shapes" => Ok(Scope::Shapes),
            "all" => Ok(Scope::All),
            other => Err(CommandError::BadArgs(format!(
                "scope 取 colors、shapes 或 all，收到 {other}"
            ))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Scope::Colors => "colors",
            Scope::Shapes => "shapes",
            Scope::All => "all",
        }
    }

    /// 画布上单独指定的中文字体不属于风格，哪种都不清。
    fn covers(self, key: &str) -> bool {
        match self {
            Scope::Colors => COLOR_KEYS.contains(&key),
            Scope::Shapes => SHAPE_KEYS.contains(&key),
            Scope::All => key != "cjk-font-family",
        }
    }

    fn touches(self, style: Option<&Value>) -> bool {
        style
            .and_then(|s| s.get("properties"))
            .and_then(Value::as_object)
            .is_some_and(|p| p.keys().any(|k| self.covers(k)))
    }

    /// 去掉一个 `style` 里被新风格盖住的键；什么也不剩时返回 `None`。
    fn trim(self, style: &Value) -> Option<Value> {
        let mut style = style.clone();
        let props = style.get_mut("properties")?.as_object_mut()?;
        props.retain(|k, _| !self.covers(k));
        let bare = props.is_empty();
        let keep = !bare
            || style
                .as_object()?
                .keys()
                .any(|k| k != "id" && k != "properties");
        keep.then_some(style)
    }
}

fn styled_topics(session: &Session, index: usize, scope: Scope) -> Vec<TopicKey> {
    let doc = session.doc();
    let root = doc.sheets().get(index).map(|s| s.root);
    root.into_iter()
        .flat_map(|root| doc.walk(root))
        .filter(|&k| {
            doc.topic(k)
                .is_some_and(|t| scope.touches(t.extra.get("style")))
        })
        .collect()
}

/// 清掉主题、画布和联系线自己改过的样式，返回改了几个主题。
fn clear(session: &mut Session, index: usize, scope: Scope) -> Result<usize, CommandError> {
    let topics = styled_topics(session, index, scope);
    let sheet = Owner::Sheet(index);
    for owner in topics.iter().map(|&k| Owner::Topic(k)).chain([sheet]) {
        let next = match field(session, owner, "style") {
            Some(style) if scope.touches(Some(style)) => scope.trim(style),
            _ => continue,
        };
        set_field(session, owner, "style", next)?;
    }
    if let Some(Value::Array(list)) = field(session, sheet, "relationships") {
        let mut list = list.clone();
        for item in list.iter_mut().filter_map(Value::as_object_mut) {
            if !scope.touches(item.get("style")) {
                continue;
            }
            match item.get("style").and_then(|s| scope.trim(s)) {
                Some(style) => item.insert("style".into(), style),
                None => item.shift_remove("style"),
            };
        }
        set_field(session, sheet, "relationships", Some(Value::Array(list)))?;
    }
    Ok(topics.len())
}

/// 换完风格后处理主题自己改过的样式，返回写进命令结果的 `ownStyles`。
/// 设置成「每次询问」又没指明时先保留，`asked` 为真，界面据此再问一句。
pub(super) fn settle(
    session: &mut Session,
    index: usize,
    scope: Scope,
    args: &Args,
) -> Result<Value, CommandError> {
    let setting = session
        .preference("themeChangeAction")
        .and_then(Value::as_str);
    let mode = match (text(args, "ownStyles"), setting) {
        (Some("overwrite"), _) | (None, Some("overwrite")) => "overwrite",
        (None, Some("ask")) => "ask",
        (Some("keep") | None, _) => "keep",
        (Some(other), _) => {
            return Err(CommandError::BadArgs(format!(
                "ownStyles 取 keep 或 overwrite，收到 {other}"
            )));
        }
    };
    let overwrite = mode == "overwrite";
    let topics = if overwrite {
        clear(session, index, scope)?
    } else {
        styled_topics(session, index, scope).len()
    };
    Ok(json!({
        "action": if overwrite { "overwritten" } else { "kept" },
        "asked": mode == "ask" && topics > 0,
        "topics": topics,
        "scope": scope.name(),
    }))
}

/// `theme.clearOwnStyles`：让全部主题跟回画布风格。
pub(super) fn clear_all(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let scope = Scope::parse(text(args, "scope").unwrap_or("colors"))?;
    let topics = clear(session, index, scope)?;
    Ok(json!({"sheetIndex": index, "topics": topics}))
}
