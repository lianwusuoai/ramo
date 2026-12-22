//! 内置 AI 的图像处理与开发工具：`ai.illustration`、`ai.mapRefine`、`ai.reorganize`、
//! `ai.removeImageBackground`、`ai.thinking`、`ai.mcp`、`ai.cli`。已冻结，见 [`crate::tiers`]。

use mm_model::Op;
use serde_json::{Map, Value, json};

use super::cloud_ai_ext::{load_ai_state, reject_if_discussion_mode, save_ai_state};
use super::fields::{Owner, object_field, set_field};
use super::{flag, index, required_topic, sheet, text, topic};
use crate::{Args, CommandError, Session};
use std::path::{Path, PathBuf};

const ILLUSTRATION_STYLES: &[&str] = &["flat", "handDrawn", "3d", "minimal", "watercolor"];

/// 1. `ai.illustration`：为主题生成配图 / 图片（接入自选开放图像模型，验证像素并真实入包，可撤销）。
pub(super) fn ai_illustration(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let style = text(args, "style").unwrap_or("flat");
    if !ILLUSTRATION_STYLES.contains(&style) {
        return Err(CommandError::BadArgs(format!(
            "style 仅支持 {}，收到 {style}",
            ILLUSTRATION_STYLES.join("/")
        )));
    }
    let prompt = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                session
                    .doc()
                    .topic(target)
                    .map(|t| t.title_str().to_string())
                    .unwrap_or_else(|| "illustration".to_string())
            },
            str::to_string,
        );
    let width = index(args, "width").unwrap_or(240).clamp(32, 2048);
    let height = index(args, "height").unwrap_or(180).clamp(32, 2048);
    let require_provider = flag(args, "requireProvider") == Some(true);

    let (img_bytes, model_used, provider_name, model_name, usage) =
        if let Some(cfg) = crate::ai_provider::AiProviderConfig::from_session(session) {
            let (bytes, meta) =
                crate::ai_provider::generate_image(&cfg, &prompt, style, width, height)?;
            (bytes, true, meta.protocol, Some(meta.model), meta.usage)
        } else if require_provider {
            return Err(CommandError::BadArgs(
            "尚未配置自选图像模型；请先调用 ai.provider 配置 openai-compat 或 command 图像适配器"
                .into(),
        ));
        } else {
            let png = crate::ai_provider::render_offline_card_png(style, &prompt, width, height)?;
            (png, false, "unconfigured".to_string(), None, Value::Null)
        };

    // 严格解码验证真实像素、格式与宽高，绝不写入损坏或虚构图像地址
    let info = mm_export::decode_image_info(&img_bytes).map_err(CommandError::BadArgs)?;
    let hint_name = format!("ai_{style}.{}", info.format);
    let byte_len = img_bytes.len();
    let (entry_path, src) = session.stage_resource(img_bytes, Some(&hint_name));

    let image_val = json!({
        "src": src,
        "width": info.width,
        "height": info.height,
        "aiGenerated": true,
        "modelUsed": model_used,
        "provider": provider_name,
        "style": style,
        "prompt": prompt,
    });
    set_field(session, Owner::Topic(target), "image", Some(image_val))?;

    Ok(json!({
        "src": src,
        "entry": entry_path,
        "embedded": true,
        "bytes": byte_len,
        "format": info.format,
        "modelUsed": model_used,
        "provider": provider_name,
        "model": model_name,
        "usage": usage,
        "style": style,
        "prompt": prompt,
        "width": info.width,
        "height": info.height,
    }))
}

/// 3. `ai.mapRefine`：导图精修——可预览的语义修改建议（提案-确认管线）。
///
/// 默认只生成预览建议不落笔；`confirm=true` 后经命令事务逐条写入（可撤销）。
/// `strategy=whitespace` 保留非 AI 的空白规范化路径；语义模式必须配置真实模型。
pub(super) fn ai_map_refine(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let root_key = match topic(session, args, "topic")? {
        Some(k) => k,
        None => {
            let idx = sheet(session, args)?;
            session.doc().sheets()[idx].root
        }
    };
    let prompt = text(args, "prompt").unwrap_or("").trim().to_string();
    let strategy = text(args, "strategy").unwrap_or("semantic");
    let confirm = flag(args, "confirm") == Some(true) || flag(args, "autoConfirm") == Some(true);

    // 非 AI 的机械规范化路径：语义无关，不需要模型
    if strategy == "whitespace" {
        let keys: Vec<_> = session.doc().walk(root_key).collect();
        let mut refined = 0usize;
        for key in keys {
            let Some(orig) = session.doc().topic(key).and_then(|t| t.title.clone()) else {
                continue;
            };
            let normalized: String = orig.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized != orig {
                session.apply(Op::SetTitle {
                    topic: key,
                    title: Some(normalized),
                })?;
                refined += 1;
            }
        }
        return Ok(json!({
            "mode": "confirmed",
            "strategy": "whitespace",
            "refinedCount": refined,
            "appliedCount": refined,
            "modelUsed": false,
        }));
    }
    if strategy != "semantic" {
        return Err(CommandError::BadArgs(format!(
            "strategy 仅支持 semantic/whitespace，收到 {strategy}"
        )));
    }

    // 语义模式：收集真实标题清单（id|title），调用模型产出结构化修改建议
    let cfg = crate::ai_provider::require_provider(session)?;
    let keys: Vec<_> = session.doc().walk(root_key).collect();
    let mut catalog: Vec<(String, String)> = Vec::new();
    for key in &keys {
        if let Some(t) = session.doc().topic(*key) {
            catalog.push((t.id.clone(), t.title_str().to_string()));
        }
    }
    if catalog.is_empty() {
        return Err(CommandError::BadArgs("目标范围内没有可精修的主题".into()));
    }
    let listing = catalog
        .iter()
        .map(|(id, title)| format!("{id}|{title}"))
        .collect::<Vec<_>>()
        .join("\n");
    let sys = format!(
        "你是思维导图语义精修助手。下面是主题清单（每行 id|标题）。{}        请找出需要修改的标题（冗余前缀、语义重复、含糊不清、风格不一致等），        仅返回 JSON 数组：[{{\"topicId\":\"...\",\"from\":\"原标题\",\"to\":\"新标题\",\"reason\":\"修改理由\"}}]。        没有需要修改的返回空数组。不要修改不需要改的标题。",
        if prompt.is_empty() {
            String::new()
        } else {
            format!("用户精修要求：{prompt}。")
        }
    );
    let (raw, meta) = crate::ai_provider::generate_text(&cfg, "ai.mapRefine", &sys, &listing)?;
    super::ai_ops_ext::record_trace(
        session,
        "ai.mapRefine",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
        }),
    );
    let proposals = parse_refine_proposals(&raw, &catalog)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });

    if !confirm {
        return Ok(json!({
            "mode": "preview",
            "confirmed": false,
            "proposals": proposals,
            "count": proposals.len(),
            "modelUsed": true,
            "provider": provider_meta,
            "hint": "确认后用 confirm=true 重新调用即可逐条写入；写入走命令事务可撤销",
        }));
    }

    // 确认执行：逐条真实写入（事务内全部 Op，可整组撤销）
    let mut applied = 0usize;
    for p in &proposals {
        let topic_id = p["topicId"].as_str().unwrap_or("");
        let new_title = p["to"].as_str().unwrap_or("").to_string();
        let Some(key) = session.doc().find(topic_id) else {
            continue;
        };
        session.apply(Op::SetTitle {
            topic: key,
            title: Some(new_title),
        })?;
        applied += 1;
    }
    Ok(json!({
        "mode": "confirmed",
        "confirmed": true,
        "proposals": proposals,
        "appliedCount": applied,
        "refinedCount": applied,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}

/// 解析并严格校验语义精修建议：id 必须真实存在、from/to 一致、去重；
/// 任何条目不合法都明确报错，绝不允许带病写入。
fn parse_refine_proposals(
    raw: &str,
    catalog: &[(String, String)],
) -> Result<Vec<Value>, CommandError> {
    let trimmed = raw.trim();
    let unwrapped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);
    let v: Value = serde_json::from_str(unwrapped).map_err(|e| {
        CommandError::BadArgs(format!("模型返回的精修建议不是合法 JSON：{e}，已拒绝"))
    })?;
    let arr = v.as_array().cloned().unwrap_or_else(|| {
        v.get("proposals")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    });
    let mut out: Vec<Value> = Vec::new();
    for item in &arr {
        let topic_id = item
            .get("topicId")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("精修建议缺少 topicId，已拒绝".into()))?;
        let from = item.get("from").and_then(Value::as_str).unwrap_or("");
        let to = item
            .get("to")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("精修建议缺少有效 to 标题，已拒绝".into()))?;
        let Some((_id, actual)) = catalog.iter().find(|(id, _)| id == topic_id) else {
            return Err(CommandError::BadArgs(format!(
                "精修建议引用了不存在的主题 {topic_id}，已拒绝"
            )));
        };
        if to == actual {
            continue; // 无实际变化的建议直接丢弃
        }
        if !from.is_empty() && from != actual {
            return Err(CommandError::BadArgs(format!(
                "精修建议的 from（{from}）与主题 {topic_id} 当前标题（{actual}）不一致，为防止误改已拒绝"
            )));
        }
        out.push(json!({
            "topicId": topic_id,
            "from": actual,
            "to": to,
            "reason": item.get("reason").and_then(Value::as_str).unwrap_or(""),
        }));
    }
    Ok(out)
}

/// 4. `ai.reorganize`：重新组织（对整图或选中主题的子主题按标题排序或切换结构，可撤销）。
pub(super) fn ai_reorganize(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let target = match topic(session, args, "topic")? {
        Some(k) => k,
        None => {
            let idx = sheet(session, args)?;
            session.doc().sheets()[idx].root
        }
    };
    let strategy = text(args, "strategy").unwrap_or("alphabetical");
    if !["alphabetical", "reverse", "shortestFirst", "semantic"].contains(&strategy) {
        return Err(CommandError::BadArgs(format!(
            "strategy 仅支持 alphabetical/reverse/shortestFirst/semantic，收到 {strategy}"
        )));
    }

    let mut children: Vec<_> = session
        .doc()
        .topic(target)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    let original = children.clone();

    let mut semantic_provider: Option<Value> = None;
    if strategy == "semantic" {
        // 语义重组：调用真实模型给出子主题顺序；输出必须是目标子主题 ID 的精确排列，
        // 校验失败（缺少/多余/未知 ID）明确拒绝、绝不动笔。移动走 Op::Move 命令事务，
        // 主题 ID 不变，因此关系线/链接/附件等引用天然不失效。
        let cfg = crate::ai_provider::require_provider(session)?;
        if children.len() < 2 {
            return Err(CommandError::BadArgs(
                "目标主题子分支少于 2 个，无需语义重组".into(),
            ));
        }
        let listing = children
            .iter()
            .filter_map(|k| {
                session
                    .doc()
                    .topic(*k)
                    .map(|t| format!("{}|{}", t.id, t.title_str()))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let sys = "你是思维导图语义重组助手。下面是同一父主题下的子主题清单（每行 id|标题）。            请按语义逻辑（时间线、依赖关系、重要性、分类聚类）给出合理的排列顺序，            仅返回 JSON 字符串数组，数组必须恰好包含全部给出的 id，不多不少。";
        let (raw, meta) = crate::ai_provider::generate_text(&cfg, "ai.reorganize", sys, &listing)?;
        super::ai_ops_ext::record_trace(
            session,
            "ai.reorganize",
            &json!({
                "model": meta.model,
                "usage": meta.usage,
            }),
        );
        let ordered = parse_semantic_order(&raw, &children, session)?;
        children = ordered;
        semantic_provider =
            Some(json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage }));
    } else {
        children.sort_by(|&a, &b| {
            let ta = session.doc().topic(a).map_or("", |t| t.title_str());
            let tb = session.doc().topic(b).map_or("", |t| t.title_str());
            match strategy {
                "reverse" => tb.cmp(ta),
                "shortestFirst" => ta.chars().count().cmp(&tb.chars().count()).then(ta.cmp(tb)),
                _ => ta.cmp(tb),
            }
        });
    }

    let moved = if children != original {
        for (idx, child) in children.iter().enumerate() {
            session.apply(Op::Move {
                topic: *child,
                parent: target,
                index: idx,
            })?;
        }
        children.len()
    } else {
        0
    };

    if let Some(structure) = text(args, "structure")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        session.apply(Op::SetStructure {
            topic: target,
            structure: Some(structure.to_string()),
        })?;
    }

    Ok(json!({
        "strategy": strategy,
        "reordered": moved,
        "childCount": children.len(),
        "modelUsed": semantic_provider.is_some(),
        "provider": semantic_provider,
    }))
}

/// 解析并校验语义重组顺序：必须是目标子主题 ID 的精确排列（全集、无重复、无未知）。
fn parse_semantic_order(
    raw: &str,
    children: &[mm_model::TopicKey],
    session: &Session,
) -> Result<Vec<mm_model::TopicKey>, CommandError> {
    let trimmed = raw.trim();
    let unwrapped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);
    let v: Value = serde_json::from_str(unwrapped).map_err(|e| {
        CommandError::BadArgs(format!("模型返回的重组顺序不是合法 JSON：{e}，已拒绝动笔"))
    })?;
    let arr = v.as_array().cloned().unwrap_or_else(|| {
        v.get("order")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    });
    let ids: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
    if ids.len() != arr.len() {
        return Err(CommandError::BadArgs(
            "模型返回的重组顺序包含非字符串元素，校验失败已拒绝".into(),
        ));
    }
    // 建 id → key 映射
    let mut by_id: std::collections::HashMap<String, mm_model::TopicKey> =
        std::collections::HashMap::new();
    for key in children {
        if let Some(t) = session.doc().topic(*key) {
            by_id.insert(t.id.clone(), *key);
        }
    }
    let mut ordered: Vec<mm_model::TopicKey> = Vec::with_capacity(children.len());
    let mut seen: Vec<&str> = Vec::new();
    for id in &ids {
        if seen.contains(id) {
            return Err(CommandError::BadArgs(format!(
                "模型返回的重组顺序重复包含 {id}，校验失败已拒绝"
            )));
        }
        seen.push(id);
        let Some(key) = by_id.get(*id) else {
            return Err(CommandError::BadArgs(format!(
                "模型返回的重组顺序包含未知主题 id {id}（不在目标子主题集中），校验失败已拒绝"
            )));
        };
        ordered.push(*key);
    }
    if ordered.len() != children.len() {
        return Err(CommandError::BadArgs(format!(
            "模型返回的重组顺序只有 {} 个主题，与目标子主题数 {} 不一致，校验失败已拒绝",
            ordered.len(),
            children.len()
        )));
    }
    Ok(ordered)
}

/// 5. `ai.removeImageBackground`：真实像素级移除主题图片背景并打包为透明 RGBA PNG（可撤销）。
pub(super) fn ai_remove_image_background(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let mut img = object_field(session, Owner::Topic(target), "image")?
        .ok_or_else(|| CommandError::BadArgs("该主题没有可处理的图片".into()))?;
    if img
        .get("isMathJaxImage")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err(CommandError::BadArgs(
            "不支持对数学公式渲染图移除背景".into(),
        ));
    }

    let src_url = img
        .get("src")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::BadArgs("图片缺少 src 地址".into()))?
        .to_string();
    let entry_name = src_url
        .strip_prefix("xap:")
        .filter(|s| s.starts_with("resources/"))
        .ok_or_else(|| {
            CommandError::BadArgs(format!(
                "图片 {src_url} 不是包内真实资源，无法执行像素级去背；请先通过 insert.localImage 嵌入图片"
            ))
        })?;
    let raw_bytes = session
        .package()
        .entry_bytes(entry_name)?
        .ok_or_else(|| CommandError::BadArgs(format!("包内找不到图片资源：{entry_name}")))?;

    let tolerance = index(args, "tolerance").unwrap_or(36).clamp(8, 120) as u8;
    let (png_bytes, width, height, transparent_pixels) =
        mm_export::remove_image_background(&raw_bytes, tolerance).map_err(CommandError::BadArgs)?;
    let out_len = png_bytes.len();
    let (new_entry, new_src) = session.stage_resource(png_bytes, Some("nobg.png"));

    img.insert("src".into(), json!(new_src));
    img.insert("width".into(), json!(width));
    img.insert("height".into(), json!(height));
    img.insert("backgroundRemoved".into(), json!(true));
    set_field(
        session,
        Owner::Topic(target),
        "image",
        Some(Value::Object(img)),
    )?;
    Ok(json!({
        "backgroundRemoved": true,
        "src": new_src,
        "entry": new_entry,
        "width": width,
        "height": height,
        "bytes": out_len,
        "transparentPixels": transparent_pixels,
        "hasTransparency": transparent_pixels > 0,
    }))
}

/// 6. `ai.thinking`：思考过程面板——展示真实 AI 活动轨迹（模型/用量/流式块数/工具记录）。
///
/// 复制与加入笔记真实有效；没有任何真实记录时明确报错，绝不用固定步骤编造。
pub(super) fn ai_thinking(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("toggle");
    let mut state = load_ai_state(session);

    // 汇总真实轨迹：traceEvents（AI 调用记录）优先；显式 content 为用户自选内容
    let events: Vec<Value> = state
        .get("traceEvents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let trace_from_events = |events: &[Value]| -> String {
        let mut lines = Vec::new();
        for (i, ev) in events.iter().enumerate() {
            let task = ev.get("task").and_then(Value::as_str).unwrap_or("ai");
            let detail = ev.get("detail").cloned().unwrap_or(Value::Null);
            let model = detail.get("model").and_then(Value::as_str).unwrap_or("");
            let mut parts = vec![format!("{}. {task}", i + 1)];
            if !model.is_empty() {
                parts.push(format!("模型 {model}"));
            }
            if let Some(usage) = detail.get("usage").filter(|u| !u.is_null()) {
                parts.push(format!("用量 {}", usage));
            }
            if let Some(chunks) = detail.get("streamChunks").and_then(Value::as_u64) {
                parts.push(format!("流式 {chunks} 块"));
            }
            if let Some(n) = detail.get("proposalCount").and_then(Value::as_u64) {
                parts.push(format!("提案 {n} 条"));
            }
            if let Some(n) = detail.get("itemCount").and_then(Value::as_u64) {
                parts.push(format!("生成 {n} 项"));
            }
            lines.push(parts.join("，"));
        }
        lines.join("\n")
    };

    let explicit = text(args, "content")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let trace: Option<String> = explicit.or_else(|| {
        if events.is_empty() {
            None
        } else {
            Some(trace_from_events(&events))
        }
    });

    match action {
        "toggle" => {
            let cur = state
                .get("thinkingOpen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let enabled = flag(args, "enabled").unwrap_or(!cur);
            state.insert("thinkingOpen".into(), json!(enabled));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "toggle",
                "open": enabled,
                "content": trace,
                "eventCount": events.len(),
            }))
        }
        "list" => Ok(json!({
            "action": "list",
            "events": events,
            "count": events.len(),
        })),
        "copy" => {
            let content = trace.ok_or_else(|| {
                CommandError::BadArgs(
                    "当前没有任何真实 AI 活动记录，无可复制的思考过程（不会编造固定步骤）".into(),
                )
            })?;
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "copy",
                "copied": true,
                "content": content,
                "source": "traceEvents",
            }))
        }
        "addToNote" => {
            let content = trace.ok_or_else(|| {
                CommandError::BadArgs("当前没有任何真实 AI 活动记录，拒绝向笔记写入编造内容".into())
            })?;
            let target = required_topic(session, args, "topic")?;
            // 保留原有笔记内容：真实追加而非覆盖丢失
            let existing = session
                .doc()
                .topic(target)
                .and_then(|t| t.extra.get("notes"))
                .and_then(|n| n.pointer("/plain/content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let merged = if existing.trim().is_empty() {
                content.clone()
            } else {
                format!("{existing}\n\n--- 思考过程记录 ---\n{content}")
            };
            set_field(
                session,
                Owner::Topic(target),
                "notes",
                Some(json!({ "plain": { "content": merged } })),
            )?;
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "addToNote",
                "addedToNote": true,
                "content": content,
                "appendedToExisting": !existing.trim().is_empty(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 toggle/list/copy/addToNote，收到 {other}"
        ))),
    }
}

/// 7. `ai.mcp`：Xmind MCP 服务器配置（开关、端口与传输模式）。
pub(super) fn ai_mcp(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let mut mcp = state
        .get("mcp")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("enabled".into(), json!(false));
            m.insert("transport".into(), json!("stdio"));
            m.insert("port".into(), json!(38765));
            m
        });

    if let Some(en) = flag(args, "enabled") {
        mcp.insert("enabled".into(), json!(en));
    }
    if let Some(tr) = text(args, "transport") {
        if tr != "stdio" && tr != "sse" && tr != "http" {
            return Err(CommandError::BadArgs(format!(
                "transport 仅支持 stdio/sse/http，收到 {tr}"
            )));
        }
        mcp.insert("transport".into(), json!(tr));
    }
    if let Some(port) = index(args, "port") {
        if !(1024..=65535).contains(&port) {
            return Err(CommandError::BadArgs("port 须在 1024 到 65535 之间".into()));
        }
        mcp.insert("port".into(), json!(port));
    }

    let endpoint = format!(
        "xmind://mcp/{}/{}",
        mcp.get("transport")
            .and_then(Value::as_str)
            .unwrap_or("stdio"),
        mcp.get("port").and_then(Value::as_u64).unwrap_or(38765)
    );
    mcp.insert("endpoint".into(), json!(endpoint));
    state.insert("mcp".into(), Value::Object(mcp.clone()));
    save_ai_state(session, state)?;

    Ok(Value::Object(mcp))
}

/// 8. `ai.cli`：CLI 真实安装检测与可验证的 Agent 使用包。
///
/// status 真实探测可执行文件并运行验证；install 复制真实字节并验证；skillPackage 生成
/// 真实可用的 SKILL.md + 命令注册表导出。绝不靠翻转布尔值冒充安装。
pub(super) fn ai_cli(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("status");
    let mut state = load_ai_state(session);

    /// 真实验证一个可执行文件：运行 --help，输出必须提到 mm/导图 才算数。
    fn verify_binary(path: &Path) -> Option<String> {
        // Linux 上刚写完的可执行文件可能被同时 fork 的别的线程继承了写句柄，
        // 立即执行会得到「文件忙」(ETXTBSY)。稍等重试，其他错误照常放弃。
        let mut attempt = 0;
        let output = loop {
            match std::process::Command::new(path).arg("--help").output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 20 => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                other => break other.ok()?,
            }
        };
        if !output.status.success() {
            return None;
        }
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if text.contains("mm") || text.contains("导图") || text.contains("mindmap") {
            let first: String = text.lines().take(3).collect::<Vec<_>>().join("\n");
            Some(first.chars().take(200).collect())
        } else {
            None
        }
    }

    /// 在 PATH 里寻找 mm 可执行文件。
    fn find_in_path() -> Option<PathBuf> {
        let paths = std::env::var("PATH").unwrap_or_default();
        for dir in paths.split(if cfg!(windows) { ';' } else { ':' }) {
            if dir.is_empty() {
                continue;
            }
            // Windows 上可执行文件带 .exe 后缀。
            let candidate = Path::new(dir).join(format!("mm{}", std::env::consts::EXE_SUFFIX));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    match action {
        "status" => {
            // 优先用已登记的安装位置，其次探测 PATH
            let recorded = state
                .get("cli")
                .and_then(Value::as_object)
                .and_then(|c| c.get("installPath"))
                .and_then(Value::as_str)
                .map(PathBuf::from);
            let candidate = recorded.filter(|p| p.is_file()).or_else(find_in_path);
            let (installed, install_path, verified, version_output) = match candidate {
                Some(path) => {
                    let verify = verify_binary(&path);
                    (
                        true,
                        Some(path.display().to_string()),
                        verify.is_some(),
                        verify,
                    )
                }
                None => (false, None, false, None),
            };
            Ok(json!({
                "action": "status",
                "installed": installed,
                "installPath": install_path,
                "verified": verified,
                "versionOutput": version_output,
                "note": "安装检测基于真实执行 mm --help 的输出验证",
            }))
        }
        "install" => {
            let source = text(args, "binaryPath")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CommandError::BadArgs(
                        "install 需要 binaryPath 参数（mm 可执行文件的来源路径）；本软件不会凭空创建安装状态".into(),
                    )
                })?;
            let source_path = Path::new(source);
            if !source_path.is_file() {
                return Err(CommandError::BadArgs(format!(
                    "binaryPath 不存在或不是文件：{source}"
                )));
            }
            // 安装前先验证源文件确实是可用的 mm
            if verify_binary(source_path).is_none() {
                return Err(CommandError::BadArgs(format!(
                    "binaryPath 验证失败：{source} 无法执行或输出不含 mm 标识，拒绝安装来源不明的文件"
                )));
            }
            let target_dir = text(args, "targetDir")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CommandError::BadArgs(
                        "install 需要 targetDir 参数（显式选择安装目录，避免覆盖系统位置）".into(),
                    )
                })?;
            let dir_path = Path::new(target_dir);
            std::fs::create_dir_all(dir_path)?;
            // Windows 上装成 mm.exe，否则系统不会把它当可执行文件运行。
            let dest = dir_path.join(format!("mm{}", std::env::consts::EXE_SUFFIX));
            let bytes = std::fs::read(source_path)?;
            std::fs::write(&dest, &bytes)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
            }
            // 安装后真实验证
            let verified = verify_binary(&dest);
            if verified.is_none() {
                let _ = std::fs::remove_file(&dest);
                return Err(CommandError::BadArgs(
                    "安装后的文件无法通过执行验证，已移除并放弃安装".into(),
                ));
            }
            let install_path = dest.display().to_string();
            let mut cli = state
                .get("cli")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            cli.insert("installPath".into(), json!(install_path));
            state.insert("cli".into(), Value::Object(cli));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "install",
                "installed": true,
                "installPath": install_path,
                "verified": true,
                "bytes": bytes.len() as u64,
                "versionOutput": verified,
            }))
        }
        "skillPackage" => {
            let target_dir = text(args, "targetDir")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("skillPackage 需要 targetDir 参数".into()))?;
            let dir_path = Path::new(target_dir);
            std::fs::create_dir_all(dir_path)?;

            // 真实命令注册表导出（不看源码也能用对的参数文档）
            let mut commands_out: Vec<Value> = Vec::new();
            for spec in crate::commands::registry() {
                let params: Vec<Value> = spec
                    .params
                    .iter()
                    .map(|p| {
                        json!({
                            "name": p.name,
                            "kind": format!("{:?}", p.kind),
                            "required": p.required,
                            "doc": p.doc,
                        })
                    })
                    .collect();
                commands_out.push(json!({
                    "id": spec.id,
                    "title": spec.title,
                    "effect": format!("{:?}", spec.effect),
                    "params": params,
                }));
            }
            let commands_bytes = serde_json::to_vec_pretty(&Value::Array(commands_out))
                .map_err(|e| CommandError::Internal(format!("序列化命令清单失败：{e}")))?;
            crate::store::write_atomic(&dir_path.join("mm-commands.json"), &commands_bytes)?;

            let skill_md = [
                "# mm（mindmap-rs）Agent 使用包",
                "",
                "用纯 Rust 实现的思维导图软件控制接口。所有能力都是命令，界面、CLI 与 Agent 调用同一条命令。",
                "",
                "## 启动 MCP 服务",
                "",
                "```sh",
                "mm mcp                 # 标准输入输出 MCP 服务（空白会话）",
                "mm mcp 文件.xmind       # 直接打开文件",
                "```",
                "",
                "## 工具",
                "",
                "1. `mindmap_commands`：不带参数返回分组目录，用 filter 查某组命令的参数",
                "2. `mindmap_run`：按顺序执行命令数组，形如",
                "",
                "```json",
                "{ \"commands\": [",
                "  { \"id\": \"topic.addChild\", \"args\": { \"parent\": \"<主题ID>\", \"title\": \"分支\" } },",
                "  { \"id\": \"doc.outline\" }",
                "] }",
                "```",
                "",
                "一组命令里有一条失败就停下；已执行的不会自动撤销。",
                "改完用 file.save 保存；edit.undo 撤销。只读文件与受保护结构会明确拒绝。",
                "",
                "## 命令清单",
                "",
                "同目录 `mm-commands.json` 为完整命令注册表导出（id/标题/参数/类型/是否必填）。",
                "",
                "## 命令行用法",
                "",
                "```sh",
                "mm commands                 # 列出全部命令",
                "mm run -c 'doc.stats'       # 直接执行命令",
                "mm inspect 文件.xmind        # 查看文件结构",
                "mm render 文件.xmind 输出.svg",
                "```",
                "",
            ]
            .join("\n");
            crate::store::write_atomic(&dir_path.join("SKILL.md"), skill_md.as_bytes())?;

            Ok(json!({
                "action": "skillPackage",
                "written": true,
                "dir": target_dir,
                "files": ["SKILL.md", "mm-commands.json"],
                "commandCount": crate::commands::registry().len(),
            }))
        }
        "uninstall" => {
            let recorded = state
                .get("cli")
                .and_then(Value::as_object)
                .and_then(|c| c.get("installPath"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut removed = false;
            if let Some(path_str) = recorded {
                let path = Path::new(&path_str);
                if path.is_file() {
                    // 删除前再验证一次确实是我们安装的 mm，避免误删
                    if verify_binary(path).is_some() {
                        std::fs::remove_file(path)?;
                        removed = true;
                    } else {
                        return Err(CommandError::BadArgs(format!(
                            "{path_str} 不再是可验证的 mm，为避免误删已保留；请手动检查"
                        )));
                    }
                }
            }
            let mut cli = state
                .get("cli")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            cli.remove("installPath");
            state.insert("cli".into(), Value::Object(cli));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "uninstall",
                "installed": false,
                "removed": removed,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 status/install/uninstall/skillPackage，收到 {other}"
        ))),
    }
}
