//! 右键菜单的内容，以及「自定义工具栏和右键菜单」窗口。
//!
//! 放在工具栏和右键菜单里的每一项都取自菜单栏，所以名称、可用与否永远一致。

use crate::file_tools::Tool;
use crate::i18n::tr;
use crate::{Action, App, Menu, MenuItem, theme};
use eframe::egui;
use serde_json::json;

/// 工具栏上本来就有的。
const TOOLBAR: [Action; 17] = [
    Action::Undo,
    Action::Redo,
    Action::AddSibling { before: false },
    Action::AddChild,
    Action::Run("rel.add"),
    Action::Run("topic.addSummary"),
    Action::Run("boundary.add"),
    Action::Run("topic.addCallout"),
    Action::MarkerPanel,
    Action::MindMap,
    Action::Outliner,
    Action::ZoomOut,
    Action::FitScreen,
    Action::ZoomIn,
    Action::PitchWindowed,
    Action::AgentReview,
    Action::TogglePanel,
];

/// 一个菜单项存进设置里的名字：命令，带预设的再空一格写预设。
pub(crate) fn menu_key(action: &Action) -> Option<String> {
    match action {
        Action::RunWith(id, preset) => Some(format!("{id} {preset}")),
        Action::AddSibling { before: true } => Some("topic.addSiblingBefore".into()),
        other => other.command().map(str::to_owned),
    }
}

/// 去掉藏起来的项，再收掉多余的分隔线和空的二级菜单。
fn without(items: Vec<MenuItem>, hidden: &[String]) -> Vec<MenuItem> {
    let gone = |a: &Action| menu_key(a).is_some_and(|k| hidden.contains(&k));
    let mut out: Vec<MenuItem> = Vec::new();
    for item in items {
        match item {
            MenuItem::Entry(e) if gone(&e.action) => {}
            MenuItem::Submenu(title, mut nested) => {
                nested.retain(|n| !matches!(n, MenuItem::Entry(e) if gone(&e.action)));
                if nested.iter().any(|n| matches!(n, MenuItem::Entry(_))) {
                    out.push(MenuItem::Submenu(title, nested));
                }
            }
            MenuItem::Separator if matches!(out.last(), None | Some(MenuItem::Separator)) => {}
            other => out.push(other),
        }
    }
    if matches!(out.last(), Some(MenuItem::Separator)) {
        out.pop();
    }
    out
}

struct Row {
    key: String,
    label: &'static str,
    /// 在哪个菜单里，重名的靠它分清。
    menu: &'static str,
    /// 工具栏、右键菜单里本来有没有。
    stock: [bool; 2],
}

impl App {
    /// 右键菜单：按选中的对象给出常用操作，加上自己选的，去掉自己藏起来的。
    pub(crate) fn context_items(&self, menus: &[Menu]) -> Vec<MenuItem> {
        let has = self.selected.is_some();
        let relationship = self.relationships.len() == 1 && !has;
        let hidden = self.session.menu_choices("context", "hide");
        let stock = without(self.stock_items(menus, has, relationship), &hidden);
        let mut items = self.added_items(menus, "context");
        if !items.is_empty() {
            items.push(MenuItem::Separator);
        }
        items.extend(stock);
        items
    }

    /// 自己加到这一处的菜单项。换了版本以后没有的跳过。
    pub(crate) fn added_items(&self, menus: &[Menu], place: &str) -> Vec<MenuItem> {
        let entries = || menus.iter().flat_map(|m| m.entries());
        let keys = self.session.menu_choices(place, "add");
        keys.iter()
            .filter_map(|key| entries().find(|e| menu_key(&e.action).as_ref() == Some(key)))
            .map(|e| MenuItem::Entry(e.clone()))
            .collect()
    }

    /// 菜单里执行这条命令、现在可用的那一项。
    pub(crate) fn menu_action(&self, id: &str) -> Option<Action> {
        let menus = self.menus();
        let mut entries = menus.iter().flat_map(|m| m.entries());
        entries
            .find(|e| e.enabled && e.action.command() == Some(id))
            .map(|e| e.action.clone())
    }

    fn stock_items(&self, menus: &[Menu], has: bool, relationship: bool) -> Vec<MenuItem> {
        // 右键菜单按选中的对象给出常用操作；每一项都取自菜单栏里的同一项，
        // 可用与否和菜单栏一致。动作分组给出，组与组之间画分隔线。
        let pick = |groups: &[&[Action]]| -> Vec<MenuItem> {
            let mut items = Vec::new();
            for group in groups {
                if !items.is_empty() {
                    items.push(MenuItem::Separator);
                }
                items.extend(group.iter().filter_map(|action| {
                    menus
                        .iter()
                        .flat_map(|m| m.entries())
                        .find(|e| e.action == *action)
                        .map(|e| MenuItem::Entry(e.clone()))
                }));
            }
            items
        };
        let submenu = |title: &str| {
            menus
                .iter()
                .flat_map(|m| m.items.iter())
                .find(|item| matches!(item, MenuItem::Submenu(t, _) if *t == title))
                .cloned()
        };
        // 自己组一个二级菜单：标题加若干菜单栏里已有的项（与原版右键菜单的「插入 ▸」一致）。
        let gather = |title: &'static str, actions: &[Action]| -> Option<MenuItem> {
            let entries: Vec<MenuItem> = actions
                .iter()
                .filter_map(|action| {
                    menus
                        .iter()
                        .flat_map(|m| m.entries())
                        .find(|e| e.action == *action)
                        .map(|e| MenuItem::Entry(e.clone()))
                })
                .collect();
            (!entries.is_empty()).then_some(MenuItem::Submenu(title, entries))
        };
        if relationship {
            pick(&[
                &[
                    Action::EditRelationship,
                    Action::Run("rel.note"),
                    Action::Run("rel.endTexts"),
                ],
                &[Action::SelectRelationships],
            ])
        } else if has {
            let mut items: Vec<MenuItem> = gather(
                tr("插入"),
                &[
                    Action::RunWith(
                        "topic.floatingToolbar",
                        r#"{"topic":"$selected","action":"note"}"#,
                    ),
                    Action::Run("insert.label"),
                    Action::Run("insert.todo"),
                    Action::Run("insert.task"),
                    Action::Run("insert.webLink"),
                    Action::Run("insert.topicLink"),
                    Action::LinkMap,
                    Action::Run("insert.fileLink"),
                    Action::Run("insert.localImage"),
                    Action::Run("insert.attachment"),
                    Action::Run("insert.sticker"),
                    Action::Run("insert.illustration"),
                    Action::Run("insert.equation"),
                ],
            )
            .into_iter()
            .collect();
            items.extend(pick(&[&[
                Action::FocusBranch,
                Action::CopyTopicPath,
                Action::Workspace("assist.context"),
                Action::TitleAffixes,
            ]]));
            items.extend(submenu(tr("标记")));
            items.push(MenuItem::Separator);
            items.extend(pick(&[
                &[
                    Action::AddChild,
                    Action::AddSibling { before: false },
                    Action::AddSibling { before: true },
                    Action::AddParent,
                ],
                &[
                    Action::Run("rel.add"),
                    Action::Run("topic.addSummary"),
                    Action::Run("boundary.add"),
                    Action::Run("topic.addCallout"),
                    Action::Run("zone.fromSelection"),
                ],
            ]));
            items.push(MenuItem::Separator);
            items.extend(submenu(tr("编号")));
            items.extend(submenu(tr("快速样式")));
            items.extend(submenu(tr("结构")));
            items.extend(submenu(tr("排列")));
            items.extend(submenu(tr("排序子主题")));
            items.push(MenuItem::Separator);
            items.extend(pick(&[
                &[Action::OpenLink, Action::Mentions],
                &[
                    Action::RunWith("bookmark.set", r#"{"topic":"$selected"}"#),
                    Action::Formula,
                    Action::Branches,
                    Action::SplitMap,
                ],
                &[Action::Variants, Action::Decide],
                &[
                    Action::StartEdit,
                    Action::ToggleFold,
                    Action::Cut,
                    Action::Copy,
                    Action::Paste,
                    Action::CopyStyle,
                    Action::PasteStyle,
                ],
                &[
                    Action::Run("topic.newSheetFromTopic"),
                    Action::Run("export.branch"),
                    Action::RunWith(
                        "export.copyAsImage",
                        r#"{"format":"png","topic":"$selected"}"#,
                    ),
                ],
            ]));
            items.extend(submenu(tr("移除")));
            items.extend(submenu(tr("待办状态")));
            items.push(MenuItem::Separator);
            items.extend(pick(&[&[Action::Delete]]));
            items
        } else {
            let mut items = pick(&[
                &[Action::Paste],
                &[Action::Run("zone.create"), Action::Run("rel.add")],
                &[
                    Action::ToggleFoldAll,
                    Action::GoToCentral,
                    Action::FitScreen,
                ],
            ]);
            items.extend(submenu(tr("选择")));
            items.push(MenuItem::Separator);
            items.extend(pick(&[
                &[Action::MapPanel, Action::ColorThemePanel],
                &[
                    Action::Run("export.pdf"),
                    Action::RunWith("export.copyAsImage", r#"{"format":"png"}"#),
                    Action::AgentReview,
                ],
            ]));
            items
        }
    }

    pub(crate) fn open_my_menus(&mut self) {
        self.commit_edit();
        self.tool = Some(Tool::Menus(String::new()));
    }

    fn menu_rows(&self) -> Vec<Row> {
        let menus = self.menus();
        let toolbar: Vec<String> = TOOLBAR.iter().filter_map(menu_key).collect();
        let mut context: Vec<String> = Vec::new();
        for (has, relationship) in [(true, false), (false, false), (false, true)] {
            for item in self.stock_items(&menus, has, relationship) {
                let inside = Menu {
                    title: "",
                    items: vec![item],
                };
                context.extend(inside.entries().filter_map(|e| menu_key(&e.action)));
            }
        }
        let mut rows: Vec<Row> = Vec::new();
        for menu in &menus {
            for entry in menu.entries() {
                let Some(key) = menu_key(&entry.action) else {
                    continue;
                };
                if rows.iter().any(|r| r.key == key) {
                    continue;
                }
                rows.push(Row {
                    stock: [toolbar.contains(&key), context.contains(&key)],
                    key,
                    label: entry.label,
                    menu: menu.title,
                });
            }
        }
        rows
    }

    pub(crate) fn my_menus_window(
        &mut self,
        ctx: &egui::Context,
        mut query: String,
    ) -> Option<String> {
        const PLACES: [&str; 2] = ["toolbar", "context"];
        let rows = self.menu_rows();
        let state = PLACES.map(|place| {
            (
                self.session.menu_choices(place, "add"),
                self.session.menu_choices(place, "hide"),
            )
        });
        let names = [tr("工具栏"), tr("右键菜单")];
        let mut step = None;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("my-menus")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(260., 520.));
            ui.heading(tr("工具栏和右键菜单"));
            ui.weak(tr("勾上就放进去，去掉就藏起来。菜单栏里始终都有"));
            ui.add(egui::TextEdit::singleline(&mut query).hint_text(tr("搜索菜单项")));
            ui.add_space(theme::GRID);
            let wanted = query.trim().to_lowercase();
            let room = (ctx.content_rect().height() - 230.0).clamp(40.0, 380.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let hits = rows.iter().filter(|r| {
                        r.label.to_lowercase().contains(&wanted)
                            || r.menu.to_lowercase().contains(&wanted)
                    });
                    for row in hits {
                        ui.horizontal(|ui| {
                            ui.label(row.label.trim_end_matches('…'));
                            ui.weak(row.menu);
                            let right = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(right, |ui| {
                                // 从右往左排，所以先画右键菜单。
                                for i in [1, 0] {
                                    let (add, hide) = &state[i];
                                    let stock = row.stock[i];
                                    let mut on = match stock {
                                        true => !hide.contains(&row.key),
                                        false => add.contains(&row.key),
                                    };
                                    let check = ui.checkbox(&mut on, names[i]);
                                    let spoken = format!("{} · {}", row.label, names[i]);
                                    check.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::CheckBox,
                                            true,
                                            on,
                                            &spoken,
                                        )
                                    });
                                    if check.changed() {
                                        let change = match (on, stock) {
                                            (true, false) => "add",
                                            (false, true) => "hide",
                                            _ => "default",
                                        };
                                        step = Some(json!({"place": PLACES[i],
                                            "item": row.key, "change": change}));
                                    }
                                }
                            });
                        });
                    }
                });
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                close = ui.button(tr("关闭")).clicked();
                for (i, label) in [tr("工具栏恢复默认"), tr("右键菜单恢复默认")]
                    .into_iter()
                    .enumerate()
                {
                    let (add, hide) = &state[i];
                    let changed = !add.is_empty() || !hide.is_empty();
                    if ui.add_enabled(changed, egui::Button::new(label)).clicked() {
                        step = Some(json!({"place": PLACES[i], "reset": true}));
                    }
                }
            });
        });
        if let Some(args) = step {
            self.run("pref.menus", args);
        }
        (!close && !response.should_close()).then_some(query)
    }
}
