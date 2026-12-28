//! 用主题的下级画一张图：维恩图、洋葱图、漏斗图和金字塔。
//!
//! 画好的是主题上的一张 PNG，别的软件也看得见；画的是哪一种记在扩展里，下级改了再画一次。

use super::fields::{Owner, field, set_extension, set_field};
use super::{Args, id_of, required_topic, text};
use crate::{CommandError, Session};
use mm_export::{DiagramKind, DiagramPart, RasterFormat, diagram_svg, svg_to_raster};
use mm_layout::numbers::extension;
use serde_json::{Value, json};

const DIAGRAM: &str = "ramo.diagram";
/// 图片按显示大小的两倍存，放大一些也清楚。
const SHOWN: (u32, u32) = (360, 270);

pub(super) fn insert(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let topic = session.doc().topic(key);
    let topic = topic.ok_or(mm_model::ModelError::NoSuchTopic)?;
    let known = extension(&topic.extra, DIAGRAM).and_then(|c| c.get("kind")?.as_str());
    let kind = text(args, "kind").or(known).unwrap_or("venn").to_owned();
    let shape = DiagramKind::parse(&kind).ok_or_else(|| {
        CommandError::BadArgs("kind 只能是 venn、onion、funnel 或 pyramid".into())
    })?;
    // 已经有别的图片时不盖掉。
    if known.is_none() && field(session, Owner::Topic(key), "image").is_some() {
        return Err(CommandError::BadArgs(
            "这个主题已经有图片了，请先去掉图片，或换一个主题".into(),
        ));
    }
    let doc = session.doc();
    let parts: Vec<DiagramPart> = topic
        .children()
        .iter()
        .filter_map(|k| doc.topic(*k))
        .map(|t| {
            let (name, number) = mm_layout::formula::titled(t.title_str());
            DiagramPart {
                name: name.to_owned(),
                number,
            }
        })
        .collect();
    let (least, most) = shape.limits();
    if parts.len() < least || parts.len() > most {
        return Err(CommandError::BadArgs(format!(
            "这种图要 {least} 到 {most} 个下级主题，现在有 {} 个",
            parts.len()
        )));
    }
    let svg = diagram_svg(shape, &parts, 2.0);
    let (png, ..) = svg_to_raster(&svg, RasterFormat::Png).map_err(CommandError::BadArgs)?;
    let (_, src) = session.stage_resource(png, Some("diagram.png"));
    let old = field(session, Owner::Topic(key), "image");
    let mut image = old.and_then(Value::as_object).cloned().unwrap_or_default();
    image.insert("src".into(), json!(src));
    // 用户拉过大小的，更新时不改回去。
    image.entry("width").or_insert(json!(SHOWN.0));
    image.entry("height").or_insert(json!(SHOWN.1));
    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(image)),
    )?;
    let content = Some(json!({ "kind": kind }));
    set_extension(session, Owner::Topic(key), DIAGRAM, content)?;
    Ok(json!({"topic": id_of(session, key), "kind": kind, "parts": parts.len()}))
}
