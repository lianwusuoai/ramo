//! 内置 AI 的对话模式：`ai.agent`、`ai.agent.discussion`、`ai.agent.idea`、`ai.agent.depth`。
//! 已冻结，见 [`crate::tiers`]。

use serde_json::{Map, Value, json};

use super::{flag, text};
use crate::{Args, CommandError, Session};

pub(super) const AI_STATE_KEY: &str = "ai.state";

const AI_MOODS: &[&str] = &["neutral", "creative", "analytical", "playful", "focused"];
const AI_DEPTHS: &[&str] = &["fast", "deep"];

pub(super) fn load_ai_state(session: &Session) -> Map<String, Value> {
    session
        .preference(AI_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn save_ai_state(
    session: &mut Session,
    state: Map<String, Value>,
) -> Result<(), CommandError> {
    session.set_preference(AI_STATE_KEY, Value::Object(state))?;
    Ok(())
}

/// 当智能体处于讨论模式（`ai.agent.discussion` 开启）时，严格禁止一切 AI 写文档操作。
/// 执行层（`Session::run_internal`）对所有 AI 来源的写入命令统一调用此检查。
pub(crate) fn reject_if_discussion_mode(session: &Session) -> Result<(), CommandError> {
    let discussion = load_ai_state(session)
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if discussion {
        return Err(CommandError::BadArgs(
            "当前处于智能体讨论模式（仅对话），禁止修改导图内容".into(),
        ));
    }
    Ok(())
}

/// 7. `ai.agent`：智能体对话面板——真实模型流式对话 + 受控命令提案（提案-确认-执行管线）。
///
/// 行为契约：
/// - 未配置 provider 明确报错，绝不模板拼接冒充回答；
/// - 回复真实走流式管线（SSE/ndjson），逐块证据随结果返回；
/// - 心情/灵感模式/推理深度/导图上下文/附件内容真实进入请求体；
/// - 模型可返回 `{"reply":..., "proposals":[{command,args}]}`；写操作默认不执行，
///   经 `action=confirmProposals` 确认或 `autoConfirm: true` 后才走命令事务落笔，可撤销；
/// - 讨论模式下执行层硬拒绝一切提案写入；危险命令（file./cloud./account./tools./app./edit.undo 等）
///   与未知命令在确认前校验即拒绝。
pub(super) fn ai_agent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur_open = state
        .get("agentOpen")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let open = flag(args, "enabled").unwrap_or(if text(args, "prompt").is_some() {
        true
    } else {
        !cur_open
    });
    let discussion_only = state
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let depth = state
        .get("depth")
        .and_then(Value::as_str)
        .unwrap_or("fast")
        .to_string();

    // 确认并执行提案：与对话分开的显式确认步骤
    if text(args, "action") == Some("confirmProposals") {
        if discussion_only {
            return Err(CommandError::BadArgs(
                "当前处于智能体讨论模式（仅对话），执行层拒绝一切提案写入".into(),
            ));
        }
        let proposals = args
            .get("proposals")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| {
                CommandError::BadArgs("confirmProposals 需要 proposals 数组参数".into())
            })?;
        let summary = super::ai_ops_ext::execute_proposals(session, &proposals)?;
        state.insert("agentOpen".into(), json!(open));
        save_ai_state(session, state)?;
        return Ok(json!({
            "open": open,
            "action": "confirmProposals",
            "executed": true,
            "executedCount": summary.0,
            "results": summary.1,
        }));
    }

    let mut reply: Option<String> = None;
    let mut model_used = false;
    let mut provider_meta: Option<Value> = None;
    let mut streamed = false;
    let mut stream_events: Vec<String> = Vec::new();
    let mut depth_report = json!({ "requested": depth });
    let mut proposals_json = json!([]);
    let mut executed = false;
    let mut executed_count = 0usize;
    let mut rejected_writes = 0usize;
    let mut exec_results: Vec<Value> = Vec::new();
    let mut session_id: Option<String> = None;

    if let Some(prompt) = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let cfg = crate::ai_provider::require_provider(session)?;

        // 会话上下文：按文件隔离的真实持久化会话
        let file_key = super::ai_ops_ext::chat_file_key(session);
        let store_dir = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
        let mut index = super::ai_ops_ext::load_session_index(&store_dir, &file_key)?;
        let active = text(args, "sessionId")
            .map(str::to_string)
            .or_else(|| {
                index
                    .get("activeSessionId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| {
                index
                    .get("sessions")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.last())
                    .and_then(|s| s.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let active_id = match active {
            Some(id) => id,
            None => {
                // 首次对话自动创建会话（真实落盘）
                let seq = index.get("seq").and_then(Value::as_u64).unwrap_or(0) + 1;
                index.insert("seq".into(), json!(seq));
                let id = format!("ai-sess-{seq}");
                let mut arr = index
                    .get("sessions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                arr.push(json!({ "id": id, "title": format!("会话 {seq}") }));
                index.insert("sessions".into(), json!(arr));
                index.insert("activeSessionId".into(), json!(id));
                id
            }
        };
        session_id = Some(active_id.clone());
        let mut messages =
            super::ai_ops_ext::load_session_messages(&store_dir, &file_key, &active_id)?;

        // 系统提示：模式/心情/深度/导图真实大纲（含主题 ID，供提案引用）
        let idea_on = state
            .get("ideaMode")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mood = state
            .get("ideaMood")
            .and_then(Value::as_str)
            .unwrap_or("creative");
        let outline = super::ai_ops_ext::outline_with_ids(session, 24);
        let sys = format!(
            "你是思维导图助{}。当前模式：{}，推理深度：{}。{}{}当前导图共 {} 个主题。\n导图大纲（含主题 ID，供命令提案引用）：\n{}\n\
            当你希望修改导图时，回复必须是 JSON：{{\"reply\":\"给用户的中文说明\",\"proposals\":[{{\"command\":\"命令ID\",\"args\":{{...}}}}]}}；\
            只使用 mindmap 命令（topic./insert./sheet./style./text./structure./doc. 前缀），禁止 file./cloud./account./tools./edit.undo。\
            不需要修改导图时直接回复中文说明即可。",
            if idea_on {
                "手（灵感模式）"
            } else {
                "手"
            },
            if discussion_only {
                "仅讨论（只读，绝不修改导图）"
            } else {
                "读写协作"
            },
            depth,
            if idea_on {
                format!("灵感模式已开启，心情：{mood}。")
            } else {
                String::new()
            },
            if discussion_only {
                "讨论模式下你提出的任何写入都不会被执行。"
            } else {
                ""
            },
            session.doc().live_count(),
            outline,
        );

        // 附件真实内容按模型能力装载
        let attachments = super::ai_ops_ext::load_attachments_for_chat(session)?;

        // 组装消息历史（最近 20 条）+ 本次输入
        let mut chat_msgs: Vec<crate::ai_provider::ChatMessage> = messages
            .iter()
            .rev()
            .take(20)
            .rev()
            .filter_map(|m| {
                Some(crate::ai_provider::ChatMessage {
                    role: m.get("role")?.as_str()?.to_string(),
                    content: m.get("content")?.as_str()?.to_string(),
                })
            })
            .collect();
        chat_msgs.push(crate::ai_provider::ChatMessage {
            role: "user".into(),
            content: prompt.to_string(),
        });

        let outcome = crate::ai_provider::chat(
            &cfg,
            &crate::ai_provider::ChatRequest {
                task: "agent.chat",
                system: &sys,
                messages: &chat_msgs,
                attachments: &attachments,
                depth: &depth,
            },
        )?;
        model_used = true;
        streamed = outcome.streamed;
        stream_events = outcome.stream_events.clone();
        depth_report = json!({
            "requested": depth,
            "applied": outcome.depth_applied,
            "note": outcome.depth_note,
        });
        provider_meta = Some(json!({
            "protocol": outcome.meta.protocol,
            "model": outcome.meta.model,
            "target": outcome.meta.endpoint_or_cmd,
            "usage": outcome.meta.usage,
        }));

        // 解析结构化提案；非 JSON 回复整体作为纯文本回答
        let mut answer = outcome.text.clone();
        let mut proposals: Vec<Value> = Vec::new();
        let trimmed = outcome.text.trim();
        let unwrapped = trimmed
            .strip_prefix("```json")
            .or_else(|| trimmed.strip_prefix("```"))
            .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
            .unwrap_or(trimmed);
        if let Ok(v) = serde_json::from_str::<Value>(unwrapped)
            && v.is_object()
        {
            if let Some(r) = v.get("reply").and_then(Value::as_str) {
                answer = r.to_string();
            }
            if let Some(arr) = v.get("proposals").and_then(Value::as_array) {
                proposals = arr.clone();
            }
        }
        proposals_json = json!(proposals);

        // 持久化真实消息（按文件/会话隔离）
        messages.push(json!({ "role": "user", "content": prompt }));
        messages.push(json!({ "role": "assistant", "content": answer }));
        super::ai_ops_ext::save_session_messages(&store_dir, &file_key, &active_id, &messages)?;
        index.insert("activeSessionId".into(), json!(active_id.clone()));
        super::ai_ops_ext::save_session_index(&store_dir, &file_key, &index)?;

        // 记录真实思考/工具轨迹（供 ai.thinking 展示与复制）
        super::ai_ops_ext::record_trace(
            session,
            "agent.chat",
            &json!({
                "model": provider_meta.as_ref().and_then(|p| p.get("model").cloned()),
                "streamed": streamed,
                "streamChunks": stream_events.len(),
                "usage": provider_meta.as_ref().and_then(|p| p.get("usage").cloned()),
                "proposalCount": proposals.len(),
            }),
        );

        // autoConfirm：立即走命令事务执行（讨论模式下全部记为执行层拒绝）
        if flag(args, "autoConfirm") == Some(true) && !proposals.is_empty() {
            if discussion_only {
                rejected_writes = proposals.len();
            } else {
                let summary = super::ai_ops_ext::execute_proposals(session, &proposals)?;
                executed = true;
                executed_count = summary.0;
                exec_results = summary.1;
            }
        }
        reply = Some(answer);
    }

    state.insert("agentOpen".into(), json!(open));
    save_ai_state(session, state)?;

    Ok(json!({
        "open": open,
        "discussionOnly": discussion_only,
        "depth": depth_report,
        "modelUsed": model_used,
        "provider": provider_meta,
        "reply": reply,
        "streamed": streamed,
        "streamChunks": stream_events.len(),
        "streamEvents": stream_events,
        "proposals": proposals_json,
        "executed": executed,
        "executedCount": executed_count,
        "rejectedWrites": rejected_writes,
        "results": exec_results,
        "sessionId": session_id,
    }))
}

/// 8. `ai.agent.discussion`：智能体讨论模式（只对话不修改导图内容）。
pub(super) fn ai_agent_discussion(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur = state
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    state.insert("discussionMode".into(), json!(enabled));
    save_ai_state(session, state)?;
    Ok(json!({
        "discussionMode": enabled,
        "canMutateMap": !enabled,
    }))
}

/// 9. `ai.agent.idea`：智能体灵感模式与心情选择。
pub(super) fn ai_agent_idea(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur_enabled = state
        .get("ideaMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(if text(args, "mood").is_some() {
        true
    } else {
        !cur_enabled
    });
    let mood = match text(args, "mood") {
        Some(m) => {
            if !AI_MOODS.contains(&m) {
                return Err(CommandError::BadArgs(format!(
                    "mood 仅支持 {}，收到 {m}",
                    AI_MOODS.join("/")
                )));
            }
            m.to_string()
        }
        None => state
            .get("ideaMood")
            .and_then(Value::as_str)
            .unwrap_or("creative")
            .to_string(),
    };

    state.insert("ideaMode".into(), json!(enabled));
    state.insert("ideaMood".into(), json!(mood));
    save_ai_state(session, state)?;

    Ok(json!({
        "enabled": enabled,
        "mood": mood,
    }))
}

/// 10. `ai.agent.depth`：智能体快速/深度模式切换。
pub(super) fn ai_agent_depth(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let mode = match text(args, "mode") {
        Some(m) => {
            if !AI_DEPTHS.contains(&m) {
                return Err(CommandError::BadArgs(format!(
                    "mode 仅支持 {}，收到 {m}",
                    AI_DEPTHS.join("/")
                )));
            }
            m
        }
        None => {
            let cur = state.get("depth").and_then(Value::as_str).unwrap_or("fast");
            if cur == "fast" { "deep" } else { "fast" }
        }
    };
    state.insert("depth".into(), json!(mode));
    save_ai_state(session, state)?;
    Ok(json!({
        "mode": mode,
    }))
}
