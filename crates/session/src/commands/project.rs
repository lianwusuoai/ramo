//! 项目工具。读取当前文档，重复规则只在完成时向前推进一次。
use super::{
    Args, FontMeasurer, Metrics, clipboard, elements,
    fields::{self, Owner},
    flag, id_of, required_topic, task,
    tasks::{day_text, parse_day, set_due},
    text,
};
use crate::{CommandError, Session, library, local_history};
use mm_model::{Op, Slot, TopicKey};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
type Result<T> = std::result::Result<T, CommandError>;
fn bad(reason: &str) -> CommandError {
    CommandError::BadArgs(reason.into())
}
fn date(a: &Args) -> Result<i64> {
    match text(a, "date") {
        Some(v) => parse_day(v).ok_or_else(|| bad("日期格式应为 YYYY-MM-DD")),
        None => Ok(mm_layout::dates::today() as i64),
    }
}
fn task_rows(s: &Session) -> BTreeMap<String, Value> {
    s.tasks_here(true)
        .into_iter()
        .map(|t| {
            let data = s
                .doc()
                .find(&t.topic)
                .and_then(|k| task::read_task_content(s, k).ok().flatten())
                .unwrap_or_default();
            let progress = if t.done {
                1.0
            } else {
                data.get("progress")
                    .and_then(Value::as_f64)
                    .unwrap_or_default()
                    .clamp(0., 1.)
            };
            let row = json!({
                "topic":t.topic, "title":t.title,"under":t.under,"sheet":t.sheet,
                "priority":t.priority, "day":t.due, "due":t.due.map(day_text),
                "done":t.done, "progress":progress, "dependencies":data.get("dependencies")
            });
            (t.topic, row)
        })
        .collect()
}
fn schedule(s: &Session, a: &Args, risks: bool) -> Result<Value> {
    let now = date(a)?;
    let all = task_rows(s);
    let mut items = vec![];
    for row in all.values().filter(|v| v["done"] == false) {
        let due = row["day"].as_i64();
        let late = due.is_some_and(|d| d < now);
        let mut blocked = vec![];
        if risks {
            for dep in row["dependencies"].as_array().into_iter().flatten() {
                if let Some(id) = dep["id"].as_str()
                    && all.get(id).is_none_or(|r| r["done"] != true)
                {
                    blocked.push(
                        all.get(id)
                            .map(|r| r["title"].clone())
                            .unwrap_or_else(|| json!(id)),
                    );
                }
            }
        }
        if late
            || if risks {
                !blocked.is_empty()
            } else {
                due == Some(now)
            }
        {
            let mut item = row.clone();
            item["late"] = json!(late);
            item["waiting"] = json!(blocked);
            items.push(item);
        }
    }
    items.sort_by_key(|v| v["day"].as_i64().unwrap_or(i64::MAX));
    let recent = s
        .history
        .undo
        .iter()
        .rev()
        .take(8)
        .map(|e| e.label)
        .collect::<Vec<_>>();
    Ok(json!({"date":day_text(now),"items":items,"recent":recent}))
}
pub(super) fn today(s: &mut Session, a: &Args) -> Result<Value> {
    schedule(s, a, false)
}
pub(super) fn risks(s: &mut Session, a: &Args) -> Result<Value> {
    schedule(s, a, true)
}
pub(super) fn progress(s: &mut Session, a: &Args) -> Result<Value> {
    let root = required_topic(s, a, "topic")?;
    let mut all = task_rows(s);
    let items = s
        .doc()
        .walk(root)
        .filter_map(|k| all.remove(&id_of(s, k)))
        .collect::<Vec<_>>();
    let done = items.iter().filter(|v| v["done"] == true).count();
    let percent = (100.
        * items
            .iter()
            .filter_map(|v| v["progress"].as_f64())
            .sum::<f64>()
        / items.len().max(1) as f64)
        .round() as usize;
    Ok(json!({"items":items,"done":done,"count":items.len(),"percent":percent}))
}
pub(super) fn number(s: &mut Session, a: &Args) -> Result<Value> {
    let root = required_topic(s, a, "topic")?;
    let enabled = flag(a, "enabled").unwrap_or(true);
    let ids = s
        .doc()
        .walk(root)
        .skip(1)
        .filter_map(|k| s.doc().topic(k))
        .filter(|t| t.slot() == &Slot::Attached)
        .map(|t| t.id.clone())
        .collect::<Vec<_>>();
    for id in &ids {
        let args = Args::from_iter([
            ("topic".into(), json!(id)),
            ("pattern".into(), json!("numeral-arabic")),
            ("enabled".into(), json!(true)),
        ]);
        if enabled {
            elements::set_pattern(s, &args)?;
            elements::tiered(s, &args)?;
        } else {
            elements::remove_numbering(s, &args)?;
        }
    }
    Ok(json!({"count":ids.len()}))
}

const REPEAT: &str = "ramo.repeat";
pub(super) fn repeat(s: &mut Session, a: &Args) -> Result<Value> {
    let key = required_topic(s, a, "topic")?;
    let frequency = text(a, "frequency").unwrap_or_default();
    if frequency == "off" {
        fields::set_extension(s, Owner::Topic(key), REPEAT, None)?;
        return Ok(json!({"frequency":"off"}));
    }
    if !matches!(frequency, "daily" | "weekly" | "monthly") {
        return Err(bad("请选择每日、每周或每月"));
    }
    let t = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if t.parent().is_none() || t.slot() != &Slot::Attached {
        return Err(bad("请选择普通子主题"));
    }
    let prev = task::read_task_content(s, key)?;
    if let Some(m) = &prev
        && (m.get("status").is_some_and(|v| v != "todo")
            || m.get("summary") == Some(&json!(true))
            || m.get("progress")
                .and_then(Value::as_f64)
                .is_some_and(|v| v >= 1.))
    {
        return Err(bad("请选择未完成的普通任务"));
    }
    let due = prev
        .as_ref()
        .and_then(|m| m.get("due"))
        .and_then(Value::as_i64)
        .map(|d| mm_layout::dates::civil_ms(d).div_euclid(86400000));
    if prev.is_none() {
        task::insert_todo(s, a)?;
    }
    let day = if !a.contains_key("date")
        && let Some(d) = due
    {
        d
    } else {
        let d = date(a)?;
        let mut args = a.clone();
        args.insert("date".into(), json!(day_text(d)));
        set_due(s, &args)?;
        d
    };
    let rule = json!({"frequency":frequency,"anchor":mm_export::gantt_civil_from_days(day).2});
    fields::set_extension(s, Owner::Topic(key), REPEAT, Some(rule.clone()))?;
    Ok(rule)
}
fn following(day: i64, rule: &Value) -> Option<i64> {
    let next = match rule["frequency"].as_str()? {
        "daily" => day + 1,
        "weekly" => day + 7,
        "monthly" => {
            let (y, m, d) = mm_export::gantt_civil_from_days(day);
            let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            let anchor = rule["anchor"].as_i64().unwrap_or(i64::from(d)).clamp(1, 31);
            (1..=anchor)
                .rev()
                .find_map(|n| parse_day(&format!("{y}-{m:02}-{n:02}")))?
        }
        _ => return None,
    };
    parse_day(&day_text(next))
}
/// 将重复规则移交下一项，反复勾选旧任务不会重复创建。
pub(super) fn advance(s: &mut Session, key: TopicKey) -> Result<()> {
    let Some((_, rule)) = fields::extension(s, Owner::Topic(key), REPEAT)? else {
        return Ok(());
    };
    let Some(content) = task::read_task_content(s, key)? else {
        return Ok(());
    };
    let Some(next) = content
        .get("due")
        .and_then(Value::as_i64)
        .filter(|v| (0..=253402300799999).contains(v))
        .and_then(|d| following(mm_layout::dates::civil_ms(d).div_euclid(86400000), &rule))
    else {
        return Ok(());
    };
    let t = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let Some(parent) = t.parent() else {
        return Ok(());
    };
    let index = s
        .doc()
        .topic(parent)
        .and_then(|p| p.children().iter().position(|k| *k == key))
        .ok_or_else(|| bad("重复任务需要普通子主题"))?;
    let (new, _) = s.new_topic(t.title_str().to_owned())?;
    s.apply(Op::Attach {
        topic: new,
        parent,
        index: index + 1,
    })?;
    let mut data = Args::from_iter([
        ("status".into(), json!("todo")),
        ("due".into(), json!(next * 86400000)),
    ]);
    if let Some(p) = content.get("priority") {
        data.insert("priority".into(), p.clone());
    }
    task::commit_task_content(s, new, None, Some(data))?;
    fields::set_extension(s, Owner::Topic(new), REPEAT, Some(rule))?;
    fields::set_extension(s, Owner::Topic(key), REPEAT, None)?;
    Ok(())
}

pub(super) fn week(s: &mut Session, a: &Args) -> Result<Value> {
    let day = date(a)?;
    let start = day - (day + 3).rem_euclid(7);
    let mut args = Args::new();
    if let Some(id) = text(a, "version") {
        args.insert("version".into(), json!(id));
    } else if s.path().is_some() && s.prefs_dir().is_some() && !s.protected() {
        let history = local_history::run(s, &args)?;
        let entries = history["versions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(v) = entries
            .iter()
            .find(|v| {
                v["time"]
                    .as_i64()
                    .is_some_and(|t| mm_layout::dates::civil_ms(t * 1000) / 86400000 <= start)
            })
            .or_else(|| entries.last())
        {
            args.insert("version".into(), v["id"].clone());
            args.insert("time".into(), v["time"].clone());
        }
    }
    let mut report = format!(
        "# 任务周报 · {} 至 {}\n\n",
        day_text(start),
        day_text(start + 6)
    );
    let current = task_rows(s);
    if let Some(id) = args.get("version") {
        let old = task_rows(&local_history::load_version(s, &args)?);
        let since = args
            .get("time")
            .and_then(Value::as_i64)
            .map(|t| day_text(mm_layout::dates::civil_ms(t * 1000) / 86400000))
            .unwrap_or_else(|| "指定版本".into());
        report.push_str(&format!(
            "对比基准 {since} · {}\n\n## 相对基准的变动\n",
            id.as_str().unwrap_or_default()
        ));
        for (key, row) in &current {
            let what = match old.get(key) {
                None => "新增",
                Some(prev) if prev == row => continue,
                Some(prev) if prev["done"] == false && row["done"] == true => "完成",
                Some(prev) if prev["done"] == true && row["done"] == false => "重新打开",
                _ => "调整",
            };
            bullet(&mut report, what, row);
        }
        for (key, row) in old {
            if !current.contains_key(&key) {
                bullet(&mut report, "移除或取消", &row);
            }
        }
    } else {
        report.push_str("无历史基准，仅列当前状态。\n");
    }
    report.push_str("\n## 本周到期和逾期\n");
    for v in current.values() {
        if let Some(d) = v["day"].as_i64()
            && d <= start + 6
            && (d >= start || v["done"] == false)
        {
            bullet(
                &mut report,
                if v["done"] == true {
                    "已完成"
                } else if d < day {
                    "逾期"
                } else {
                    "待办"
                },
                v,
            );
        }
    }
    Ok(json!({"markdown":report,"baseline":args.get("version")}))
}
fn bullet(report: &mut String, tag: &str, v: &Value) {
    let title = v["title"]
        .as_str()
        .unwrap_or_default()
        .replace(['\r', '\n'], " ")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('[', "\\[");
    let due = v["due"].as_str().unwrap_or("无日期");
    report.push_str(&format!("- {tag} · {title} · {due}\n"));
}

fn view_key(s: &Session) -> Result<String> {
    if s.protected() {
        return Err(bad("受保护文档不保存阅读位置"));
    }
    let key = if let Some(path) = s.path() {
        mm_format_xmind::sha256_hex(path.as_os_str().as_encoded_bytes())
    } else {
        let sheet = s
            .doc()
            .sheets()
            .first()
            .ok_or(mm_model::ModelError::NoSuchSheet)?;
        id_of(s, sheet.root)
    };
    Ok(format!("reading.{key}"))
}
pub(super) fn views(s: &mut Session, _: &Args) -> Result<Value> {
    let rows = s
        .preference(&view_key(s)?)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(json!({"items":rows}))
}
pub(super) fn save_view(s: &mut Session, a: &Args) -> Result<Value> {
    let key = required_topic(s, a, "topic")?;
    let name = text(a, "name").unwrap_or_default().trim();
    if name.is_empty() || name.len() > 256 {
        return Err(bad("请填写简短的位置名称"));
    }
    let number = |k: &str| {
        a.get(k)
            .and_then(Value::as_f64)
            .filter(|v| v.abs() <= 1e9)
            .ok_or_else(|| bad("阅读位置超出范围"))
    };
    let zoom = number("zoom")?;
    if !(0.1..=4.).contains(&zoom) {
        return Err(bad("缩放范围为 10% 到 400%"));
    }
    let row =
        json!({"topic":id_of(s,key),"name":name,"zoom":zoom,"x":number("x")?,"y":number("y")?});
    let mut items = views(s, a)?["items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    items.retain(|v| v["name"] != name);
    items.insert(0, row.clone());
    if items.len() > 100 {
        return Err(bad("每份导图最多保存 100 个位置"));
    }
    s.set_preference(&view_key(s)?, json!(items))?;
    Ok(row)
}
pub(super) fn restore_view(s: &mut Session, a: &Args) -> Result<Value> {
    let v = views(s, a)?;
    v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| {
            r["name"].as_str() == text(a, "name")
                && r["topic"]
                    .as_str()
                    .is_some_and(|id| s.doc().find(id).is_some())
        })
        .cloned()
        .ok_or_else(|| bad("位置或主题已不存在"))
}
pub(super) fn window(s: &mut Session, a: &Args) -> Result<Value> {
    required_topic(s, a, "topic")?;
    split(s, a)
}
pub(super) fn split(s: &mut Session, a: &Args) -> Result<Value> {
    let other;
    let (doc, sheet, root) = if let Some(p) = text(a, "path") {
        if a.contains_key("topic") {
            return Err(bad("请选择当前分支或另一份文件"));
        }
        other =
            library::read_map(std::path::Path::new(p)).ok_or_else(|| bad("无法读取对照导图"))?;
        (
            &other,
            a.get("sheet").and_then(Value::as_u64).unwrap_or(0) as usize,
            None,
        )
    } else {
        let k = required_topic(s, a, "topic")?;
        (
            s.doc(),
            s.doc()
                .sheet_of(k)
                .ok_or(mm_model::ModelError::NoSuchSheet)?,
            Some(k),
        )
    };
    let map = mm_layout::layout_branch(doc, sheet, root, &FontMeasurer, &Metrics::default())
        .ok_or_else(|| bad("无法获取画布布局"))?;
    let nodes = map
        .nodes
        .iter()
        .filter_map(|n| {
            let t = doc.topic(n.topic)?;
            let r = n.rect;
            Some(json!({
                "id":t.id, "title":t.title_str(),
                "parent":t.parent().and_then(|p|doc.topic(p)).map(|p|&p.id),
                "x":r.x+r.w/2., "y":r.y+r.h/2., "width":r.w, "height":r.h
            }))
        })
        .collect::<Vec<_>>();
    let b = map.bounds;
    Ok(
        json!({"nodes":nodes,"x":b.x+b.w/2.,"y":b.y+b.h/2.,"width":b.w,"height":b.h,"sheets":doc.sheets().len(),"sheet":sheet}),
    )
}
pub(super) fn health(s: &mut Session, _: &Args) -> Result<Value> {
    let mut items = vec![];
    let files = s
        .package()
        .entries()
        .iter()
        .map(|e| e.name.as_str())
        .collect::<HashSet<_>>();
    let mut staged = HashMap::new();
    for sheet in s.doc().sheets() {
        let mut positions = HashSet::new();
        for key in s.doc().walk(sheet.root) {
            let Some(t) = s.doc().topic(key) else {
                continue;
            };
            let mut issue =
                |kind: &str| items.push(json!({"kind":kind,"topic":t.id,"title":t.title_str()}));
            if t.title_str().trim().is_empty() {
                issue("empty")
            }
            if let Some(p) = t.extra.get("position") {
                match (p["x"].as_f64(), p["y"].as_f64()) {
                    (Some(x), Some(y)) if x.abs() < 1e6 && y.abs() < 1e6 => {
                        if !positions.insert((x.round() as i64, y.round() as i64)) {
                            issue("overlap")
                        }
                    }
                    _ => issue("position"),
                }
            }
            if t.extra
                .get("href")
                .and_then(Value::as_str)
                .and_then(|v| v.strip_prefix("xmind:#"))
                .is_some_and(|id| s.doc().find(id).is_none())
            {
                issue("link")
            }
            for path in clipboard::extra_strings(&t.extra)
                .filter_map(|v| v.strip_prefix("xap:"))
                .filter(|p| p.starts_with("resources/"))
            {
                if !files.contains(path)
                    && !*staged
                        .entry(path)
                        .or_insert_with(|| s.package().entry_bytes(path).ok().flatten().is_some())
                {
                    issue("resource");
                    break;
                }
            }
        }
    }
    Ok(json!({"items":items}))
}
