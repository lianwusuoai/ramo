//! 快捷输入、骨架、配色方案、智能配色与自定义风格编辑器命令。

use super::{
    Args,
    fields::{Owner, set_field},
    flag, id_of, look,
    own_style::{Scope, settle},
    palette::Colors,
    sheet, text, topic,
};
use crate::{CommandError, Session};
use mm_layout::Color;
use mm_model::Op;
use serde_json::{Value, json};

const CUSTOM_COLOR_THEMES_KEY: &str = "customColorThemes";
const FAVORITE_COLORS_KEY: &str = "favoriteColorThemes";
const CUSTOM_THEMES_KEY: &str = "customThemes";

// ---- 1. tools.quickEntry ----

pub(super) fn quick_entry(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let content = text(args, "text")
        .ok_or_else(|| CommandError::BadArgs("缺少快捷输入内容 text".into()))?
        .trim();
    if content.is_empty() {
        return Err(CommandError::BadArgs("快捷输入内容不能为空".into()));
    }
    let sheet_idx = sheet(session, args)?;
    let parent = match topic(session, args, "parent")? {
        Some(k) => k,
        None => session.doc().sheets()[sheet_idx].root,
    };
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let base_idx = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    let mut ids = Vec::with_capacity(lines.len());
    for (offset, line) in lines.into_iter().enumerate() {
        let (k, id) = session.new_topic(line.to_string())?;
        session.apply(Op::Attach {
            topic: k,
            parent,
            index: base_idx + offset,
        })?;
        ids.push(id);
    }

    Ok(json!({
        "sheetIndex": sheet_idx,
        "parent": id_of(session, parent),
        "count": ids.len(),
        "ids": ids,
    }))
}

// ---- 2. theme.skeleton ----

pub(super) fn theme_skeleton(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let name = text(args, "skeleton")
        .ok_or_else(|| CommandError::BadArgs("缺少骨架名称 skeleton".into()))?;
    let skeleton = super::skeletons::find(name)
        .ok_or_else(|| CommandError::BadArgs(format!("未知骨架 {name}")))?;
    look::put_on(session, sheet_idx, skeleton)?;
    let own = settle(session, sheet_idx, Scope::Shapes, args)?;
    look::remember(session, "skeleton", skeleton.id);
    Ok(json!({
        "sheetIndex": sheet_idx,
        "skeleton": skeleton.id,
        "structure": skeleton.structure_id(),
        "handDrawn": skeleton.hand_drawn,
        "ownStyles": own,
    }))
}

// ---- 3. theme.colorTheme ----

pub(super) fn theme_color_theme(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "list") == Some(true) {
        let all: Vec<Value> = super::PALETTES
            .iter()
            .map(|p| {
                let lines: Vec<&str> = p.lines.split(' ').collect();
                json!({"id": p.id, "name": p.name, "group": p.group(), "background": p.paper,
                    "ink": p.ink, "main": p.main, "lines": lines})
            })
            .collect();
        return Ok(json!({"palettes": all, "changed": false}));
    }
    let sheet_idx = sheet(session, args)?;
    let theme_id =
        text(args, "id").ok_or_else(|| CommandError::BadArgs("缺少配色方案 id".into()))?;

    let colors = colors_of(session, theme_id)
        .ok_or_else(|| CommandError::BadArgs(format!("找不到配色方案 {theme_id}")))?;
    super::palette::recolor(session, sheet_idx, Some(theme_id), &colors)?;
    let own = settle(session, sheet_idx, Scope::Colors, args)?;
    look::remember(session, "colorTheme", theme_id);

    Ok(json!({
        "sheetIndex": sheet_idx,
        "id": theme_id,
        "background": colors.paper,
        "lines": colors.lines,
        "ink": colors.ink,
        "ownStyles": own,
    }))
}

/// 内置或自定义配色。自定义配色的六个颜色依次是底色、墨色和四条分支线色。
pub(super) fn colors_of(session: &Session, id: &str) -> Option<Colors> {
    if let Some(p) = super::PALETTES.iter().find(|p| p.id == id) {
        return Some(p.colors());
    }
    let item = saved(session, CUSTOM_COLOR_THEMES_KEY, id)?;
    let list = item.get("colors")?.as_array()?;
    let colors: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
    let [paper, ink, lines @ ..] = colors.as_slice() else {
        return None;
    };
    Some(Colors {
        paper: (*paper).into(),
        ink: (*ink).into(),
        main: tint(lines.first()?, paper)?,
        lines: lines.join(" "),
    })
}

/// 分支主题的浅底：两成线色铺在底色上。
fn tint(line: &str, paper: &str) -> Option<String> {
    let (line, paper) = (Color::parse(line)?, Color::parse(paper)?);
    Some(line.with_alpha(0.2).over(paper).to_hex())
}

fn saved<'a>(session: &'a Session, key: &str, id: &str) -> Option<&'a Value> {
    let list = session.preference(key)?.as_array()?;
    list.iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
}

/// 存下来的自定义风格。
pub(super) fn saved_theme(session: &Session, id: &str) -> Option<Value> {
    saved(session, CUSTOM_THEMES_KEY, id).cloned()
}

// ---- 4. theme.smartColorTheme ----

pub(super) fn theme_smart_color_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let seed = text(args, "seed").unwrap_or("#2563EB");
    let (r, g, b) = parse_hex_rgb(seed)
        .ok_or_else(|| CommandError::BadArgs(format!("seed 须为 #RRGGBB 颜色，收到 {seed}")))?;

    let paper = format!(
        "#{:02X}{:02X}{:02X}",
        ((u16::from(r) + 255 * 7) / 8) as u8,
        ((u16::from(g) + 255 * 7) / 8) as u8,
        ((u16::from(b) + 255 * 7) / 8) as u8
    );
    let c1 = format!("#{r:02X}{g:02X}{b:02X}");
    let c2 = format!("#{g:02X}{b:02X}{r:02X}");
    let c3 = format!("#{b:02X}{r:02X}{g:02X}");
    let c4 = format!("#{:02X}{:02X}{:02X}", r / 2, g / 2, b / 2);
    let lines = format!("{c1} {c2} {c3} {c4}");
    let ink = "#111827";

    let colors = Colors {
        main: tint(&c1, &paper).unwrap_or_else(|| paper.clone()),
        paper: paper.clone(),
        ink: ink.into(),
        lines,
    };
    super::palette::recolor(session, sheet_idx, Some("smart"), &colors)?;
    let own = settle(session, sheet_idx, Scope::Colors, args)?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "seed": seed,
        "background": paper,
        "colors": [c1, c2, c3, c4],
        "ownStyles": own,
    }))
}

// ---- 5. theme.createColorTheme ----

pub(super) fn theme_create_color_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少配色方案名称 name".into()))?
        .trim();
    if name.is_empty() {
        return Err(CommandError::BadArgs("配色方案名称不能为空".into()));
    }
    let colors_val = args
        .get("colors")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("colors 必须为 6 个 #RRGGBB 颜色数组".into()))?;
    if colors_val.len() != 6 {
        return Err(CommandError::BadArgs("colors 必须恰好包含 6 个颜色".into()));
    }
    let mut colors = Vec::with_capacity(6);
    for c in colors_val {
        let s = c
            .as_str()
            .ok_or_else(|| CommandError::BadArgs("颜色项必须是字符串".into()))?;
        if parse_hex_rgb(s).is_none() {
            return Err(CommandError::BadArgs(format!("非法颜色值 {s}")));
        }
        colors.push(s.to_string());
    }

    let id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("color-{}", session.fresh_id()));

    let mut list = session
        .preference(CUSTOM_COLOR_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entry = json!({
        "id": id,
        "name": name,
        "colors": colors,
    });
    if let Some(pos) = list
        .iter()
        .position(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        list[pos] = entry.clone();
    } else {
        list.push(entry.clone());
    }
    session.set_preference(CUSTOM_COLOR_THEMES_KEY, Value::Array(list.clone()))?;

    Ok(json!({
        "theme": entry,
        "count": list.len(),
    }))
}

// ---- 6. theme.favoriteColor ----

pub(super) fn theme_favorite_color(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let color_id = text(args, "id")
        .ok_or_else(|| CommandError::BadArgs("缺少配色方案 id".into()))?
        .trim();
    if color_id.is_empty() {
        return Err(CommandError::BadArgs("配色方案 id 不能为空".into()));
    }
    let mut favs = session
        .preference(FAVORITE_COLORS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let exists = favs.iter().any(|v| v.as_str() == Some(color_id));
    let favorited = flag(args, "enabled").unwrap_or(!exists);

    if favorited && !exists {
        favs.push(json!(color_id));
    } else if !favorited {
        favs.retain(|v| v.as_str() != Some(color_id));
    }
    session.set_preference(FAVORITE_COLORS_KEY, Value::Array(favs.clone()))?;

    Ok(json!({
        "id": color_id,
        "favorited": favorited,
        "favorites": favs,
    }))
}

// ---- 7. theme.customTheme ----

pub(super) fn theme_custom_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少自定义风格名称 name".into()))?
        .trim();
    if name.is_empty() {
        return Err(CommandError::BadArgs("风格名称不能为空".into()));
    }
    let sheet_idx = sheet(session, args)?;
    let apply = flag(args, "apply").unwrap_or(true);
    let background = text(args, "background").unwrap_or("#FFFFFF");
    let primary = text(args, "primaryColor").unwrap_or("#2563EB");
    let id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("theme-{}", session.fresh_id()));

    let mut theme_obj = json!({
        "id": id,
        "title": name,
        "map": {
            "properties": {
                "svg:fill": background,
                "multi-line-colors": primary,
            }
        },
        "centralTopic": {
            "properties": {
                "svg:fill": primary,
                "fo:color": "#FFFFFF",
            }
        },
    });

    if let Some(changes) = args.get("properties").and_then(Value::as_object) {
        super::theme_sample::merge(&mut theme_obj, changes)?;
    }

    let mut saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(pos) = saved
        .iter()
        .position(|t| t.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        saved[pos] = theme_obj.clone();
    } else {
        saved.push(theme_obj.clone());
    }
    session.set_preference(CUSTOM_THEMES_KEY, Value::Array(saved.clone()))?;

    if apply {
        set_field(
            session,
            Owner::Sheet(sheet_idx),
            "theme",
            Some(theme_obj.clone()),
        )?;
    }

    Ok(json!({
        "id": id,
        "name": name,
        "applied": apply,
        "count": saved.len(),
    }))
}

// ---- 8. theme.createFromCurrent ----

pub(super) fn theme_create_from_current(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let name = text(args, "name")
        .unwrap_or("基于当前画布的风格")
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(CommandError::BadArgs("风格名称不能为空".into()));
    }

    let id = format!("theme-{}", session.fresh_id());
    let mut snapshot = session.doc().sheets()[sheet_idx]
        .extra
        .get("theme")
        .and_then(Value::as_object)
        .cloned()
        .or_else(|| mm_layout::builtin_theme().as_object().cloned())
        .unwrap_or_default();
    snapshot.insert("id".into(), json!(id));
    snapshot.insert("title".into(), json!(name));
    let entry = Value::Object(snapshot);

    let mut saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    saved.push(entry.clone());
    session.set_preference(CUSTOM_THEMES_KEY, Value::Array(saved.clone()))?;

    Ok(json!({
        "id": id,
        "name": name,
        "sheetIndex": sheet_idx,
        "count": saved.len(),
    }))
}

// ---- 9. theme.customList ----

pub(super) fn theme_custom_list(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if let Some(apply_id) = text(args, "applyId") {
        let found = saved_theme(session, apply_id)
            .ok_or_else(|| CommandError::BadArgs(format!("找不到自定义风格 {apply_id}")))?;
        set_field(session, Owner::Sheet(sheet_idx), "theme", Some(found))?;
        let own = settle(session, sheet_idx, Scope::All, args)?;
        look::remember(session, "customTheme", apply_id);
        return Ok(json!({
            "applied": apply_id,
            "ownStyles": own,
            "sheetIndex": sheet_idx,
            "themes": saved,
        }));
    }

    Ok(json!({
        "count": saved.len(),
        "themes": saved,
    }))
}

fn parse_hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}
