//! 风格编辑器：在一张小样图上预览风格，不改当前导图。
//!
//! 样图含中心、分支、细分、自由主题和外框、概要、联系线，风格里的每一类都看得到。

use super::fields::Owner;
use super::{Args, palette, sheet, text, theme_ext};
use crate::{CommandError, Session};
use mm_export::Overlays;
use mm_model::{Document, Extra, ModelError, Sheet, Slot, Topic, TopicKey};
use serde_json::{Map, Value, json};

/// 预览类别和它在风格里对应的类。
const CATEGORIES: &[(&str, &str)] = &[
    ("topic", "mainTopic"),
    ("central", "centralTopic"),
    ("main", "mainTopic"),
    ("sub", "subTopic"),
    ("floating", "floatingTopic"),
    ("callout", "calloutTopic"),
    ("summaryTopic", "summaryTopic"),
    ("boundary", "boundary"),
    ("relationship", "relationship"),
    ("summary", "summary"),
    ("map", "map"),
];

/// 把改动并进风格。`changes` 是 `{类: {键: 值}}`，值为 null 时去掉这个键。
pub(super) fn merge(theme: &mut Value, changes: &Map<String, Value>) -> Result<(), CommandError> {
    for (class, props) in changes {
        if class != "global" && !CATEGORIES.iter().any(|(_, c)| c == class) {
            return Err(CommandError::BadArgs(format!("风格里没有类别 {class}")));
        }
        let props = props
            .as_object()
            .ok_or_else(|| CommandError::BadArgs(format!("{class} 的样式要写成对象")))?;
        for (key, value) in props {
            match value {
                Value::Null => {
                    let own = theme.pointer_mut(&format!("/{class}/properties"));
                    if let Some(map) = own.and_then(Value::as_object_mut) {
                        map.shift_remove(key);
                    }
                }
                Value::String(value) => palette::put(theme, class, key, value)?,
                Value::Number(n) => palette::put(theme, class, key, &n.to_string())?,
                _ => return Err(CommandError::BadArgs(format!("{key} 的值要写成文字"))),
            }
        }
    }
    Ok(())
}

fn grow(
    doc: &mut Document,
    parent: TopicKey,
    slot: Slot,
    (id, title): (&str, &str),
    extra: Value,
) -> Result<TopicKey, ModelError> {
    let mut topic = Topic::new(id, Some(title.into()));
    if let Value::Object(map) = extra {
        topic.extra = map.into_iter().collect::<Extra>();
    }
    let key = doc.alloc(topic)?;
    doc.link(parent, slot, key)?;
    Ok(key)
}

/// 用这套风格画出的样图。
fn sample(session: &Session, theme: Value) -> Result<Document, ModelError> {
    let names = session.new_names();
    let mut doc = Document::new();
    let root = doc.alloc(Topic::new("r", Some(names.central.into())))?;
    let aux = |kind: &str| Slot::Aux(kind.into());
    let none = Value::Null;
    let parts = json!({
        "summaries": [{"id": "s1", "range": "(0,1)", "topicId": "s"}],
    });
    let a = grow(&mut doc, root, Slot::Attached, ("a", names.main), parts)?;
    grow(&mut doc, a, Slot::Attached, ("a1", names.sub), none.clone())?;
    grow(&mut doc, a, Slot::Attached, ("a2", names.sub), none.clone())?;
    grow(
        &mut doc,
        a,
        aux("summary"),
        ("s", names.summary),
        none.clone(),
    )?;
    let framed = json!({"boundaries": [{"id": "b1", "range": "(0,0)"}]});
    let b = grow(&mut doc, root, Slot::Attached, ("b", names.main), framed)?;
    grow(&mut doc, b, Slot::Attached, ("b1", names.sub), none.clone())?;
    let c = grow(
        &mut doc,
        root,
        Slot::Attached,
        ("c", names.main),
        none.clone(),
    )?;
    grow(&mut doc, c, aux("callout"), ("n", names.callout), none)?;
    let at = json!({"position": {"x": 0, "y": 150}});
    grow(&mut doc, root, aux("detached"), ("f", names.floating), at)?;
    let mut extra = Extra::default();
    extra.insert("theme".into(), theme);
    let line = json!([{"id": "l", "end1Id": "c", "end2Id": "f"}]);
    extra.insert("relationships".into(), line);
    doc.push_sheet(Sheet {
        id: "sheet".into(),
        title: None,
        root,
        extra,
    })?;
    Ok(doc)
}

/// `theme.themeEditor.preview`：把改动并进当前风格，在样图上画出来，返回图片。
pub(super) fn preview(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let category = text(args, "category").unwrap_or("topic");
    let class = CATEGORIES
        .iter()
        .find(|(name, _)| *name == category)
        .map(|(_, class)| *class)
        .ok_or_else(|| {
            let known: Vec<&str> = CATEGORIES.iter().map(|(name, _)| *name).collect();
            CommandError::BadArgs(format!("category 取 {}，收到 {category}", known.join("/")))
        })?;
    let enabled = super::flag(args, "enabled").unwrap_or(true);
    let mut theme = match text(args, "id") {
        Some(id) => theme_ext::saved_theme(session, id)
            .ok_or_else(|| CommandError::BadArgs(format!("找不到自定义风格 {id}")))?,
        None => palette::load_theme(session, Owner::Sheet(sheet(session, args)?))?,
    };
    let given = args.get("properties").and_then(Value::as_object);
    if let Some(props) = given.filter(|_| enabled) {
        // 只写一类时可以省掉外面那层类名。
        let nested = props.values().all(Value::is_object);
        let changes = if nested {
            props.clone()
        } else {
            Map::from_iter([(class.to_string(), Value::Object(props.clone()))])
        };
        merge(&mut theme, &changes)?;
    }
    let doc = sample(session, theme.clone())?;
    let (layout, adornments) = super::export_helpers::layout_doc_with_adornments(&doc, 0)?;
    let scene = mm_export::SceneInput {
        doc: &doc,
        layout: &layout,
        image: &|_| None,
        adornments: Some(&adornments),
        overlays: &Overlays::default(),
    };
    let (png, width, height) =
        mm_export::preview_png(&scene, 900).map_err(CommandError::Internal)?;
    Ok(json!({
        "enabled": enabled,
        "category": category,
        "theme": theme,
        "mimeType": "image/png",
        "data": mm_export::base64(&png),
        "width": width,
        "height": height,
    }))
}
