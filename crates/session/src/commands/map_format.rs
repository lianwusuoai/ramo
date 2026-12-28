//! 画布格式与全局任务设置引擎命令。
//!
//! 覆盖：
//! - 任务显示与全局日历设置：`task.displayInTopic`、`task.globalSettings`、`task.workingDays`
//! - 画布水印、全局字体与分支线粗细：`map.watermark`、`map.globalFont`、`map.branchLineWidth`
//! - 画布排版与显示开关：`map.uniformLength`、`map.freeBranch`、`map.handDrawn`、`map.showBoundaryTitle`

use super::fields::{
    Owner, extension, field, own_style, set_extension, set_field, set_style, unknown_shape,
};
use super::{Args, flag, sheet, text};
use crate::{CommandError, Session};
use serde_json::{Map, Value, json};

const TASK_SETTINGS_PROVIDER: &str = "org.xmind.ui.task.settings";
const TASK_CALENDAR_PROVIDER: &str = "org.xmind.ui.task.calendar";
const WATERMARK_PROVIDER: &str = "org.xmind.ui.watermark";

const WATERMARK_DENSITIES: &[&str] = &["sparse", "normal", "dense"];
const EXCEPTION_REPEATS: &[&str] = &["none", "daily", "weekly", "monthly", "yearly"];

fn read_ext_obj(
    session: &Session,
    owner: Owner,
    provider: &str,
) -> Result<Map<String, Value>, CommandError> {
    match extension(session, owner, provider)? {
        None => Ok(Map::new()),
        Some((_, Value::Object(map))) => Ok(map),
        Some(_) => Err(unknown_shape(provider)),
    }
}

fn validate_color(value: &str) -> Result<String, CommandError> {
    let hex = value.strip_prefix('#').unwrap_or("");
    if (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的颜色（#RRGGBB 或 #RRGGBBAA）"
        )))
    }
}

fn validate_line_width(raw: &str) -> Result<String, CommandError> {
    match raw {
        "thin" => return Ok("1pt".into()),
        "medium" => return Ok("2pt".into()),
        "thick" => return Ok("4pt".into()),
        "extra-thin" => return Ok("0.5pt".into()),
        "extra-thick" => return Ok("6pt".into()),
        _ => {}
    }
    let num_str = raw.strip_suffix("pt").unwrap_or(raw);
    let n: f64 = num_str
        .parse()
        .map_err(|_| CommandError::BadArgs(format!("线宽 {raw} 格式无效")))?;
    if !n.is_finite() || n <= 0.0 || n > 100.0 {
        return Err(CommandError::BadArgs(format!(
            "线宽 {raw} 必须是 0 到 100 之间的正数"
        )));
    }
    if raw.ends_with("pt") {
        Ok(raw.to_string())
    } else {
        Ok(format!("{num_str}pt"))
    }
}

fn opt_f64(args: &Args, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是有限数字"))),
    }
}

fn sheet_switch(
    session: &mut Session,
    args: &Args,
    key: &str,
    on: Value,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current = field(session, owner, key) == Some(&on);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let changed = if enabled != current {
        set_field(session, owner, key, enabled.then_some(on))?
    } else {
        false
    };
    Ok(json!({ "sheetIndex": sheet_idx, "enabled": enabled, "changed": changed }))
}

/// 1. `task.displayInTopic`：切换画布上是否在主题中显示任务信息。
pub(super) fn task_display_in_topic(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let prev = read_ext_obj(session, owner, TASK_SETTINGS_PROVIDER)?;
    let current = prev
        .get("displayInTopic")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let mut next = prev.clone();
    next.insert("displayInTopic".into(), Value::Bool(enabled));
    let changed = if next == prev && extension(session, owner, TASK_SETTINGS_PROVIDER)?.is_some() {
        false
    } else {
        set_extension(
            session,
            owner,
            TASK_SETTINGS_PROVIDER,
            Some(Value::Object(next.clone())),
        )?
    };
    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": enabled,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 2. `task.globalSettings`：设置全局任务选项（跳过非工作日、隐藏创建者、项目日历名）。
pub(super) fn task_global_settings(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let skip = flag(args, "skipNonWorkingDays");
    let hide_creator = flag(args, "hideCreator");
    let calendar = text(args, "calendar");
    if skip.is_none() && hide_creator.is_none() && calendar.is_none() {
        return Err(CommandError::BadArgs(
            "至少需要提供 skipNonWorkingDays、hideCreator 或 calendar 之一".into(),
        ));
    }

    let owner = Owner::Sheet(sheet_idx);
    let prev = read_ext_obj(session, owner, TASK_SETTINGS_PROVIDER)?;
    let mut next = prev.clone();
    if let Some(v) = skip {
        next.insert("skipNonWorkingDays".into(), Value::Bool(v));
    }
    if let Some(v) = hide_creator {
        next.insert("hideCreator".into(), Value::Bool(v));
    }
    if let Some(cal) = calendar {
        let trimmed = cal.trim();
        if trimmed.is_empty() {
            next.shift_remove("calendar");
        } else {
            next.insert("calendar".into(), Value::String(trimmed.to_string()));
        }
    }

    let changed = if next == prev && extension(session, owner, TASK_SETTINGS_PROVIDER)?.is_some() {
        false
    } else {
        set_extension(
            session,
            owner,
            TASK_SETTINGS_PROVIDER,
            Some(Value::Object(next.clone())),
        )?
    };
    Ok(json!({
        "sheetIndex": sheet_idx,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 3. `task.workingDays`：设置项目工作日日历（周工作日列表与例外规则）。
pub(super) fn task_working_days(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let days_arg = args.get("workingDays");
    let exceptions_arg = args.get("exceptions");
    let name_arg = text(args, "name");
    if days_arg.is_none() && exceptions_arg.is_none() && name_arg.is_none() {
        return Err(CommandError::BadArgs(
            "至少需要提供 workingDays、exceptions 或 name 之一".into(),
        ));
    }

    let owner = Owner::Sheet(sheet_idx);
    let prev = read_ext_obj(session, owner, TASK_CALENDAR_PROVIDER)?;
    let mut next = prev.clone();

    if let Some(raw_days) = days_arg {
        let arr = raw_days
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("workingDays 必须是 0–6 的整数数组".into()))?;
        let mut days = Vec::with_capacity(arr.len());
        for item in arr {
            let d = item
                .as_u64()
                .filter(|&n| n <= 6)
                .ok_or_else(|| CommandError::BadArgs("workingDays 成员必须是 0–6 的整数".into()))?;
            if !days.contains(&d) {
                days.push(d);
            }
        }
        days.sort_unstable();
        next.insert(
            "workingDays".into(),
            Value::Array(days.into_iter().map(|d| json!(d)).collect()),
        );
    }

    if let Some(raw_exc) = exceptions_arg {
        let arr = raw_exc
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("exceptions 必须是对象数组".into()))?;
        let mut parsed = Vec::with_capacity(arr.len());
        for item in arr {
            let obj = item
                .as_object()
                .ok_or_else(|| CommandError::BadArgs("exceptions 每项必须是对象".into()))?;
            let date = obj
                .get("date")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| CommandError::BadArgs("例外规则缺少非空 date".into()))?;
            let working = obj
                .get("working")
                .and_then(Value::as_bool)
                .ok_or_else(|| CommandError::BadArgs("例外规则缺少布尔字段 working".into()))?;
            let repeat = obj.get("repeat").and_then(Value::as_str).unwrap_or("none");
            if !EXCEPTION_REPEATS.contains(&repeat) {
                return Err(CommandError::BadArgs(format!(
                    "例外规则 repeat 仅支持 {}，收到 {repeat}",
                    EXCEPTION_REPEATS.join("、")
                )));
            }
            let mut entry = Map::new();
            entry.insert("date".into(), Value::String(date.to_string()));
            entry.insert("working".into(), Value::Bool(working));
            if repeat != "none" {
                entry.insert("repeat".into(), Value::String(repeat.to_string()));
            }
            parsed.push(Value::Object(entry));
        }
        next.insert("exceptions".into(), Value::Array(parsed));
    }

    if let Some(name) = name_arg {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            next.shift_remove("name");
        } else {
            next.insert("name".into(), Value::String(trimmed.to_string()));
        }
    }

    let changed = if next == prev && extension(session, owner, TASK_CALENDAR_PROVIDER)?.is_some() {
        false
    } else {
        set_extension(
            session,
            owner,
            TASK_CALENDAR_PROVIDER,
            Some(Value::Object(next.clone())),
        )?
    };
    Ok(json!({
        "sheetIndex": sheet_idx,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 4. `map.watermark`：设置或清除画布水印（`org.xmind.ui.watermark`）。
pub(super) fn map_watermark(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Some(on) = flag(args, "forNew") {
        return watermark_for_new(session, args, on);
    }
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);

    if flag(args, "enabled") == Some(false) {
        let changed = set_extension(session, owner, WATERMARK_PROVIDER, None)?;
        return Ok(json!({ "sheetIndex": sheet_idx, "enabled": false, "changed": changed }));
    }

    let kind = text(args, "kind");
    let wm_text = text(args, "text");
    let src = text(args, "src");
    let font_family = text(args, "fontFamily");
    let font_size = opt_f64(args, "fontSize")?;
    let color = text(args, "color").map(validate_color).transpose()?;
    let opacity = opt_f64(args, "opacity")?;
    let rotation = opt_f64(args, "rotation")?;
    let scale = opt_f64(args, "scale")?;
    let density = text(args, "density");

    if let Some(k) = kind
        && !matches!(k, "text" | "image")
    {
        return Err(CommandError::BadArgs(format!(
            "kind 仅支持 text 或 image，收到 {k}"
        )));
    }
    if let Some(sz) = font_size
        && !(6.0..=200.0).contains(&sz)
    {
        return Err(CommandError::BadArgs(
            "fontSize 必须在 6 到 200 之间".into(),
        ));
    }
    if let Some(op) = opacity
        && !(0.0..=1.0).contains(&op)
    {
        return Err(CommandError::BadArgs(
            "opacity 必须在 0.0 到 1.0 之间".into(),
        ));
    }
    if let Some(rot) = rotation
        && !(-180.0..=180.0).contains(&rot)
    {
        return Err(CommandError::BadArgs(
            "rotation 必须在 -180 到 180 之间".into(),
        ));
    }
    if let Some(sc) = scale
        && !(0.1..=5.0).contains(&sc)
    {
        return Err(CommandError::BadArgs("scale 必须在 0.1 到 5.0 之间".into()));
    }
    if let Some(d) = density
        && !WATERMARK_DENSITIES.contains(&d)
    {
        return Err(CommandError::BadArgs(format!(
            "density 仅支持 {}，收到 {d}",
            WATERMARK_DENSITIES.join("、")
        )));
    }

    let prev = read_ext_obj(session, owner, WATERMARK_PROVIDER)?;
    let mut next = prev.clone();
    let eff_kind = kind
        .or_else(|| next.get("kind").and_then(Value::as_str))
        .unwrap_or_else(|| if src.is_some() { "image" } else { "text" });
    next.insert("kind".into(), Value::String(eff_kind.to_string()));
    if let Some(t) = wm_text {
        next.insert("text".into(), Value::String(t.to_string()));
    }
    if let Some(s) = src {
        next.insert("src".into(), Value::String(s.to_string()));
    }
    if let Some(ff) = font_family {
        next.insert("fontFamily".into(), Value::String(ff.to_string()));
    }
    if let Some(sz) = font_size {
        next.insert("fontSize".into(), json!(sz));
    }
    if let Some(c) = color {
        next.insert("color".into(), Value::String(c));
    }
    if let Some(op) = opacity {
        next.insert("opacity".into(), json!(op));
    }
    if let Some(rot) = rotation {
        next.insert("rotation".into(), json!(rot));
    }
    if let Some(sc) = scale {
        next.insert("scale".into(), json!(sc));
    }
    if let Some(d) = density {
        next.insert("density".into(), Value::String(d.to_string()));
    }

    let changed = if next == prev && extension(session, owner, WATERMARK_PROVIDER)?.is_some() {
        false
    } else {
        set_extension(
            session,
            owner,
            WATERMARK_PROVIDER,
            Some(Value::Object(next.clone())),
        )?
    };
    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": true,
        "changed": changed,
        "content": Value::Object(next),
    }))
}

/// 新导图默认水印存在设置里的键。
pub(super) const NEW_WATERMARK: &str = "newMapWatermark";

/// `map.watermark` 给了 `forNew`：把当前画布的水印记成新导图的默认水印。
fn watermark_for_new(session: &mut Session, args: &Args, on: bool) -> Result<Value, CommandError> {
    let mark = if on {
        let mark = read_ext_obj(
            session,
            Owner::Sheet(sheet(session, args)?),
            WATERMARK_PROVIDER,
        )?;
        if mark.is_empty() {
            return Err(CommandError::BadArgs(
                "这张画布还没有水印，先加上水印再设为默认".into(),
            ));
        }
        // 图片存在这份导图的文件里，别的导图拿不到。
        if mark.get("kind").and_then(Value::as_str) == Some("image") {
            return Err(CommandError::BadArgs(
                "图片水印不能设为默认，请用文字水印".into(),
            ));
        }
        Value::Object(mark)
    } else {
        Value::Null
    };
    session.set_preference(NEW_WATERMARK, mark.clone())?;
    Ok(json!({"enabled": on, "watermark": mark}))
}

/// 给刚新建的空白导图加上默认水印。
pub(super) fn stamp_new(session: &mut Session, mark: Value) -> Result<(), CommandError> {
    set_extension(session, Owner::Sheet(0), WATERMARK_PROVIDER, Some(mark)).map(|_| ())
}

/// 5. `map.globalFont`：设置或清除画布全局字体（`style.properties["fo:font-family"]`）。
pub(super) fn map_global_font(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let value = match text(args, "value") {
        None => None,
        Some(v) if v.trim().is_empty() => None,
        Some(v) => Some(v.trim().to_string()),
    };
    let changed = set_style(
        session,
        Owner::Sheet(sheet_idx),
        "fo:font-family",
        value.clone(),
    )?;
    Ok(json!({ "sheetIndex": sheet_idx, "value": value, "changed": changed }))
}

/// 6. `map.branchLineWidth`：设置或清除画布全局分支线粗细及渐细开关。
pub(super) fn map_branch_line_width(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let raw_value = text(args, "value");
    let tapered = flag(args, "tapered");

    let mut changed = false;
    let width_out = if args.contains_key("value") {
        let next = match raw_value {
            Some(v) if !v.trim().is_empty() => Some(validate_line_width(v.trim())?),
            _ => None,
        };
        if set_style(session, owner, "line-width", next.clone())? {
            changed = true;
        }
        next
    } else if tapered.is_none() {
        // 省略所有参数时清除全局线宽设置
        if set_style(session, owner, "line-width", None)? {
            changed = true;
        }
        None
    } else {
        own_style(session, owner, "line-width")?
    };

    if let Some(on) = tapered {
        let val = if on {
            Some("tapered".to_string())
        } else {
            Some("none".to_string())
        };
        if set_style(session, owner, "line-tapered", val)? {
            changed = true;
        }
    }

    Ok(json!({
        "sheetIndex": sheet_idx,
        "width": width_out,
        "tapered": tapered,
        "changed": changed,
    }))
}

/// 7. `map.uniformLength`：切换画布统一同级主题长度（`uniformTopicWidth`）。
pub(super) fn map_uniform_length(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    sheet_switch(session, args, "uniformTopicWidth", Value::Bool(true))
}

/// 8. `map.freeBranch`：切换画布分支自由布局（`topicPositioning: "free"`）。
pub(super) fn map_free_branch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    sheet_switch(session, args, "topicPositioning", json!("free"))
}

/// 手绘风格涉及的样式键，和「普通写法 → 手绘写法」。第一对是没写时用的默认值。
const SKETCHED: &[(&str, &[(&str, &str)])] = &[
    (
        "line-pattern",
        &[("solid", "handdrawn-solid"), ("dash", "handdrawn-dash")],
    ),
    (
        "border-line-pattern",
        &[("solid", "handdrawn-solid"), ("dash", "handdrawn-dash")],
    ),
    ("fill-pattern", &[("solid", "solid-hand-drawn")]),
];

/// 把画布风格里各类主题的分支线、边框和填充换成手绘写法，或换回来。
/// 只换认得的取值：点线、斜线填充等原样留着。
fn sketch_theme(theme: &mut Value, on: bool) -> Result<(), CommandError> {
    let classes = theme
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?;
    for class in [
        "centralTopic",
        "mainTopic",
        "subTopic",
        "floatingTopic",
        "summaryTopic",
    ] {
        let entry = classes.entry(class).or_insert_with(|| json!({}));
        let props = entry
            .as_object_mut()
            .ok_or_else(|| unknown_shape("theme"))?
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| unknown_shape("theme"))?;
        for (key, pairs) in SKETCHED {
            let now = props
                .get(*key)
                .and_then(Value::as_str)
                .unwrap_or(pairs[0].0);
            let next = pairs
                .iter()
                .find(|(plain, drawn)| now == if on { *plain } else { *drawn })
                .map(|(plain, drawn)| if on { *drawn } else { *plain });
            if let Some(next) = next {
                props.insert((*key).into(), json!(next));
            }
        }
    }
    Ok(())
}

/// `map.handDrawn`：切换画布手绘风格。画布分支线写 `handdrawn-solid`，
/// 画布风格里各类主题的分支线、边框、填充换成对应的手绘写法。
pub(super) fn map_hand_drawn(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current = own_style(session, owner, "line-pattern")?.as_deref() == Some("handdrawn-solid");
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let changed = if enabled != current {
        let next = enabled.then(|| "handdrawn-solid".to_string());
        set_style(session, owner, "line-pattern", next)?;
        let mut theme = super::palette::load_theme(session, owner)?;
        sketch_theme(&mut theme, enabled)?;
        // 原来没有画布风格的文件，关掉手绘后恢复成没有，外观才和原来完全一样。
        let mut plain = mm_layout::builtin_theme();
        sketch_theme(&mut plain, true)?;
        sketch_theme(&mut plain, false)?;
        set_field(session, owner, "theme", (theme != plain).then_some(theme))?;
        true
    } else {
        false
    };
    Ok(json!({ "sheetIndex": sheet_idx, "enabled": enabled, "changed": changed }))
}

/// 10. `map.showBoundaryTitle`：切换是否显示外框标题（`showBoundaryTitle`）。
pub(super) fn map_show_boundary_title(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current = field(session, owner, "showBoundaryTitle")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let changed = if enabled != current {
        let next = if enabled {
            None
        } else {
            Some(Value::Bool(false))
        };
        set_field(session, owner, "showBoundaryTitle", next)?
    } else {
        false
    };
    Ok(json!({ "sheetIndex": sheet_idx, "enabled": enabled, "changed": changed }))
}

// ==================== 兼容引用（P1 迁移期） ====================
// task.displayInTopic / task.globalSettings / task.workingDays 的注册已由
// task_ext 模块的原版字段实现接管；以下包装保留原实现为 crate 公共引用，
// 供审计与迁移比对使用，行为与接管前完全一致。

/// 兼容引用：`task.displayInTopic` 接管前的原实现（只写自定义扩展）。
pub fn legacy_task_display_in_topic(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    task_display_in_topic(session, args)
}

/// 兼容引用：`task.globalSettings` 接管前的原实现（只写自定义扩展）。
pub fn legacy_task_global_settings(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    task_global_settings(session, args)
}

/// 兼容引用：`task.workingDays` 接管前的原实现（无 ICS 导入导出）。
pub fn legacy_task_working_days(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    task_working_days(session, args)
}
