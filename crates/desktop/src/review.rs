//! Agent 改动审阅：列出 AI Agent 通过 `mm mcp --attach` 做过的每一次修改，
//! 逐条保留或撤回。全部操作都调用 `ai.agent.review` 这一条命令：
//! 预览用 `preview`，保留用 `accept`，撤回用 `revert`（带上当前文档版本，
//! 版本对不上时引擎会拒绝，不会误撤人工改动），评价用 `feedback`。

use crate::i18n::{message, tr};
use crate::{App, theme};
use eframe::egui;
use serde_json::{Value, json};

// 引擎的 label 是给调用方看的完整命令说明。审阅列表和状态栏只显示操作名。
fn action_name<'a>(command: &str, label: &'a str) -> &'a str {
    if command == "edit.batch" {
        return tr("批量修改");
    }
    let name = label
        .split(['：', '。', '（'])
        .next()
        .unwrap_or_default()
        .trim();
    tr(name)
}

// 只识别引擎生成的字段修改行，标题里的分隔符和 href 原样保留。
fn field_change(change: &str) -> Option<(&str, &str)> {
    change.strip_prefix("修改  ")?.rsplit_once(" · ")
}

fn change_text(change: &str) -> String {
    let Some((topic, field)) = field_change(change) else {
        return change.to_owned();
    };
    let name = match field {
        "href" => tr("链接"),
        "labels" => tr("标签"),
        "markers" => tr("标记"),
        "notes" => tr("备注"),
        "image" => tr("图片"),
        "style" => tr("样式"),
        _ => return change.to_owned(),
    };
    message("修改「{}」的{}", &[&topic, &name])
}

fn review_card(ui: &mut egui::Ui, txn: &Value, current: &Value) -> Option<Value> {
    let t = theme::of(ui);
    let id = txn["txnId"].as_str().unwrap_or_default();
    let command = txn["commandId"].as_str().unwrap_or_default();
    let count = txn["opCount"].as_u64().unwrap_or_default();
    let changes = txn["changes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    // 预览只列出前 12 个操作中的部分内容，不能据此推断其他操作也在改链接。
    let links_only = command == "edit.batch"
        && count > 0
        && count == changes.len() as u64
        && changes
            .iter()
            .all(|v| matches!(v.as_str().and_then(field_change), Some((_, "href"))));
    let title = if links_only {
        tr("批量修改链接")
    } else {
        action_name(command, txn["label"].as_str().unwrap_or(command))
    };
    let status = txn["status"].as_str().unwrap_or_default();
    let pending = status == "pending";
    let state = match status {
        "pending" => tr("待审阅"),
        "accepted" => tr("已保留"),
        "reverted" => tr("已撤回"),
        other => other,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(title).strong());
        ui.small(message("{} 个操作", &[&count]));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(state)
                    .size(theme::size::CAPTION)
                    .color(if pending { t.accent } else { t.secondary }),
            );
        });
    });
    ui.add_space(theme::GRID / 2.0);
    for change in changes.iter().filter_map(Value::as_str) {
        ui.add(egui::Label::new(change_text(change)).wrap());
    }
    if count > changes.len() as u64 {
        ui.weak(tr("仅显示部分操作"));
    }
    if !pending {
        return None;
    }
    let independent = txn["canReverseTitle"] == true;
    let safe = independent || txn["canRevertSafely"] == true;
    let reason = txn["conflictReason"]
        .as_str()
        .unwrap_or(tr("这次改动之后有别的修改，不能单独撤回"));
    ui.add_space(theme::GRID / 2.0);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let keep = ui.add(
                egui::Button::new(egui::RichText::new(tr("保留")).color(t.on_accent))
                    .fill(t.accent),
            );
            keep.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, message("保留 {id}", &[&id]))
            });
            let revert = ui
                .add_enabled(safe, egui::Button::new(tr("撤回")))
                .on_disabled_hover_text(reason);
            revert.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, safe, message("撤回 {id}", &[&id]))
            });
            let action = if keep.clicked() {
                "accept"
            } else if revert.clicked() {
                if independent {
                    "reverseTitle"
                } else {
                    "revert"
                }
            } else {
                return None;
            };
            Some(json!({"action":action, "txnId":id, "expectedState":current}))
        },
    )
    .inner
}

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
                    &[&action_name(
                        result["commandId"].as_str().unwrap_or_default(),
                        result["revertedCommand"].as_str().unwrap_or_default(),
                    )],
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
        let room = ctx.content_rect().size();
        let width = (room.x - 32.0).clamp(200.0, 496.0);
        let response = egui::Window::new(tr("审阅 Agent 改动"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .min_width(width)
            .max_width(width)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                if transactions.is_empty() {
                    theme::empty_state(
                        ui,
                        tr("还没有 Agent 改动"),
                        tr("Agent 通过 mm mcp --attach 修改后，会在这里逐条列出"),
                    );
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height((room.y - 156.0).clamp(64.0, 420.0))
                    .show(ui, |ui| {
                        for txn in transactions.iter().rev() {
                            if let Some(args) =
                                theme::group(ui, |ui| review_card(ui, txn, &current))
                            {
                                action = Some(args);
                            }
                            ui.add_space(theme::GRID);
                        }
                    });
                theme::hairline(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(tr("评价这次 Agent 的表现")).color(t.secondary));
                    if ui.button(tr("有帮助")).clicked() {
                        action = Some(json!({"action": "feedback", "rating": "up"}));
                    }
                    if ui.button(tr("没帮助")).clicked() {
                        action = Some(json!({"action": "feedback", "rating": "down"}));
                    }
                });
            });
        if let Some(shown) = response {
            theme::settle(ctx, &shown.response);
        }
        if let Some(args) = action {
            self.review_action(args);
        }
        if !open {
            self.show_review = false;
        }
    }
}
