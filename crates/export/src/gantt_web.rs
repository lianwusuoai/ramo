//! 甘特图写成一个网页：能折叠、搜索、缩放，点一条任务看它前后连着谁。不联网。

use crate::gantt::{GanttTask, GanttWords, resolve_gantt_scale};
use serde_json::json;

const CSS: &str = include_str!("gantt_web.css");
const SCRIPT: &str = include_str!("gantt_web.js");

/// `title` 是画布名。日期和进度的算法与图片、PDF 相同。
pub fn gantt_web_page(title: &str, tasks: &[GanttTask], words: &GanttWords) -> String {
    let scale = resolve_gantt_scale(tasks);
    let rows: Vec<_> = tasks
        .iter()
        .zip(&scale.resolved)
        .map(|(task, (start, end))| {
            json!({
                "id": task.id,
                "title": task.title.replace(['\r', '\n'], " "),
                "depth": task.depth,
                "start": start,
                "end": end,
                "progress": crate::gantt::normalize_progress(task.progress),
                "summary": task.summary,
                "who": task.assignees.join(", "),
                "after": task.dependencies,
            })
        })
        .collect();
    let data = json!({
        "tasks": rows,
        "minDay": scale.min_day,
        "maxDay": scale.max_day,
        "dayPx": scale.day_px,
    });
    // 主题里写了 </script> 也不会提前结束脚本块。
    let data = data.to_string().replace('<', "\\u003c");
    let name = crate::escape(title);
    let empty = if tasks.is_empty() { words.empty } else { "" };
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
         style-src 'unsafe-inline'; script-src 'unsafe-inline'\">\
         <title>{name}</title><style>{CSS}</style></head><body>\
         <nav><h1>{} — {name}</h1><input id=\"find\" type=\"search\" placeholder=\"⌕\" aria-label=\"⌕\">\
         <button id=\"open\">▾</button><button id=\"close\">▸</button>\
         <button id=\"out\">－</button><button id=\"in\">＋</button></nav>\
         <div id=\"view\"><div id=\"head\"><div class=\"names\"><span>{}</span><span>{}</span>\
         <span>{}</span></div><div class=\"time\"></div></div>\
         <div id=\"list\"></div><svg id=\"links\"></svg><p>{empty}</p></div><div id=\"tip\"></div>\
         <script type=\"application/json\" id=\"data\">{data}</script>\
         <script>{SCRIPT}</script></body></html>\n",
        words.heading, words.task, words.date, words.progress,
    )
}
