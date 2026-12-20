//! Agent 改动审阅：列出 AI Agent 通过 `mm mcp --attach` 做过的每一次修改，
//! 逐条保留或撤回。全部操作都调用 `ai.agent.review` 这一条命令：
//! 预览用 `preview`，保留用 `accept`，撤回用 `revert`（带上当前文档版本，
//! 版本对不上时引擎会拒绝，不会误撤人工改动），评价用 `feedback`。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::{Value, json};

impl App {
    /// 打开审阅窗口。
    pub(crate) fn open_review(&mut self) {
        self.show_review = true;
        self.review = None;
    }

    pub fn review_open(&self) -> bool {
        self.show_review
    }

    /// 待审阅的 Agent 改动条数（工具栏角标用）。按文档版本缓存，不每帧重算。
    pub(crate) fn pending_reviews(&mut self) -> u64 {
        self.refresh_review();
        self.review
            .as_ref()
            .and_then(|(_, v)| v.get("pendingCount"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    }

    fn refresh_review(&mut self) {
        let stamp = (self.epoch, self.session.doc().revision());
        if self.review.as_ref().is_some_and(|(s, _)| *s == stamp) {
            return;
        }
        let mut args = mm_session::commands::Args::new();
        args.insert("action".into(), json!("preview"));
        if let Ok(value) = self.session.run("ai.agent.review", &args) {
            self.review = Some((stamp, value));
        }
    }

    fn review_action(&mut self, args: Value) {
        if let Some(result) = self.run("ai.agent.review", args) {
            self.status = Some(match result.get("decision").and_then(Value::as_str) {
                Some("reverted") => message(
                    "已撤回 Agent 的改动：{}",
                    &[&(result
                        .get("revertedCommand")
                        .and_then(Value::as_str)
                        .unwrap_or(""))],
                ),
                Some("accepted") => tr("已保留 Agent 的改动").to_string(),
                _ => tr("已记录评价").to_string(),
            });
        }
        self.review = None;
    }

    pub(crate) fn review_window(&mut self, ctx: &egui::Context) {
        if !self.show_review {
            return;
        }
        self.refresh_review();
        let t = theme::tokens(ctx.theme() == egui::Theme::Dark);
        let data = self.review.as_ref().map(|(_, v)| v).unwrap_or(&Value::Null);
        let current = data.get("currentState").cloned().unwrap_or(Value::Null);
        let transactions: &[Value] = data
            .get("transactions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut open = true;
        let mut action: Option<Value> = None;
        egui::Window::new(tr("审阅 Agent 改动"))
            .open(&mut open)
            .collapsible(false)
            .default_width(420.0)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-280.0, 96.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        tr("AI Agent 通过 mm mcp --attach 对这份导图做的修改会列在这里。每条显示前 12 个操作中可预览的内容。不同主题的简单改名可单独撤回，存在冲突时会保留人工修改。"),
                    )
                    .size(theme::size::CAPTION)
                    .color(t.secondary),
                );
                ui.add_space(theme::GRID);
                if transactions.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(theme::GRID * 2.0);
                        theme::empty_state(ui, tr("还没有 Agent 改动"), tr("Agent 通过 mm mcp --attach 修改后，会在这里逐条列出"));
                        ui.add_space(theme::GRID * 2.0);
                    });
                    return;
                }
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for txn in transactions.iter().rev() {
                        let id = txn.get("txnId").and_then(Value::as_str).unwrap_or("");
                        let label = txn
                            .get("label")
                            .and_then(Value::as_str)
                            .or_else(|| txn.get("commandId").and_then(Value::as_str))
                            .unwrap_or("");
                        let status = txn.get("status").and_then(Value::as_str).unwrap_or("");
                        let safe = txn.get("canRevertSafely") == Some(&Value::Bool(true));
                        let reason = txn
                            .get("conflictReason")
                            .and_then(Value::as_str)
                            .unwrap_or(tr("这次改动之后有别的修改，不能单独撤回"));
                        theme::group(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(label).strong());
                                ui.label(
                                    egui::RichText::new(match status {
                                        "pending" => tr("待审阅"),
                                        "accepted" => tr("已保留"),
                                        "reverted" => tr("已撤回"),
                                        other => other,
                                    })
                                    .size(theme::size::CAPTION)
                                    .color(t.secondary),
                                );
                            });
                            ui.label(
                                egui::RichText::new(message("{id} · {} 个操作",&[&id, &txn.get("opCount").and_then(Value::as_u64).unwrap_or(0)]))
                                .size(theme::size::CAPTION)
                                .color(t.tertiary),
                            );
                            for change in txn["changes"].as_array().into_iter().flatten().filter_map(Value::as_str){
                                ui.label(change);
                            }
                            let independent=txn["canReverseTitle"]==true;
                            if status == "pending" {
                                ui.horizontal(|ui| {
                                    let revert = ui
                                        .add_enabled(safe || independent, egui::Button::new(message("撤回 {id}",&[&id])))
                                        .on_disabled_hover_text(reason);
                                    if revert.clicked() {
                                        action = Some(json!({
                                            "action": if independent {"reverseTitle"}else{"revert"},
                                            "txnId": id,
                                            "expectedState": current,
                                        }));
                                    }
                                    if ui.button(message("保留 {id}",&[&id])).clicked() {
                                        action = Some(json!({"action": "accept", "txnId": id, "expectedState":current}));
                                    }
                                });
                            }
                        });
                        ui.add_space(theme::GRID / 2.0);
                    }
                });
                ui.add_space(theme::GRID / 2.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr("评价这次 Agent 的表现")).color(t.secondary));
                    if ui.button(tr("有帮助")).clicked() {
                        action = Some(json!({"action": "feedback", "rating": "up"}));
                    }
                    if ui.button(tr("没帮助")).clicked() {
                        action = Some(json!({"action": "feedback", "rating": "down"}));
                    }
                });
            });
        if let Some(args) = action {
            self.review_action(args);
        }
        if !open {
            self.show_review = false;
        }
    }
}
