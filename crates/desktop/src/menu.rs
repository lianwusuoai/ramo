//! 菜单的内容：每一项对应一个 [`Action`]，动作再落到引擎命令或窗口动作上。
//!
//! 同一份菜单有两种画法：macOS 上交给系统顶部菜单栏（`native_menu`），
//! 其他系统画在窗口顶部（egui 菜单栏）。带修饰键的快捷键也从这里取，
//! 菜单上写的和实际按的永远一致。

use crate::i18n::tr;
use crate::{Action, App};
use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use mm_format_xmind::Access;

// 排序的几种方式。
const BY_TITLE: &str = r#"{"topic":"$selected","by":"title"}"#;
const BY_TITLE_DOWN: &str = r#"{"topic":"$selected","by":"title","descending":true}"#;
const BY_PRIORITY: &str = r#"{"topic":"$selected","by":"priority"}"#;
const BY_DUE: &str = r#"{"topic":"$selected","by":"due"}"#;
const BY_PROGRESS: &str = r#"{"topic":"$selected","by":"progress"}"#;
const BY_COST: &str = r#"{"topic":"$selected","by":"cost","descending":true}"#;
const BY_HOURS: &str = r#"{"topic":"$selected","by":"hours","descending":true}"#;
const BY_SIZE: &str = r#"{"topic":"$selected","by":"size","descending":true}"#;
const BY_TITLE_DEEP: &str = r#"{"topic":"$selected","by":"title","deep":true}"#;

/// 一个快捷键。`modifiers.command` 在 macOS 上是 ⌘，其他系统是 Ctrl。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    const fn new(modifiers: Modifiers, key: Key) -> Self {
        Self { modifiers, key }
    }

    /// 不带 ⌘/Ctrl/⌥ 的按键（Tab、Enter、空格……）。这类键在输入框里也要用，
    /// 不能交给系统菜单去抢，只写在菜单文字里提示，由窗口自己处理。
    pub fn is_plain(&self) -> bool {
        !(self.modifiers.command || self.modifiers.alt || self.modifiers.ctrl)
    }

    pub fn egui(&self) -> KeyboardShortcut {
        KeyboardShortcut::new(self.modifiers, self.key)
    }

    /// 修饰键越多越要先匹配，否则 ⇧⌘Z 会被 ⌘Z 抢走。
    fn weight(&self) -> u8 {
        u8::from(self.modifiers.command)
            + u8::from(self.modifiers.shift)
            + u8::from(self.modifiers.alt)
            + u8::from(self.modifiers.ctrl)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub label: &'static str,
    pub action: Action,
    pub shortcut: Option<Shortcut>,
    pub enabled: bool,
    /// 光标在输入框里时这一项是否仍然有效。撤销、删除这类键在输入框里
    /// 应该由输入框自己处理，所以为假。
    pub while_typing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Entry(MenuEntry),
    Separator,
    /// 二级菜单（只有一层：里面只放菜单项和分隔线）。
    Submenu(&'static str, Vec<MenuItem>),
}

impl MenuItem {
    /// 这一项（二级菜单则是其中的各项）里的菜单项。
    fn entries(&self) -> impl Iterator<Item = &MenuEntry> {
        let (own, nested): (Option<&MenuEntry>, &[MenuItem]) = match self {
            MenuItem::Entry(entry) => (Some(entry), &[]),
            MenuItem::Separator => (None, &[]),
            MenuItem::Submenu(_, items) => (None, items.as_slice()),
        };
        own.into_iter()
            .chain(nested.iter().filter_map(|item| match item {
                MenuItem::Entry(entry) => Some(entry),
                _ => None,
            }))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<MenuItem>,
}

impl Menu {
    /// 全部菜单项，二级菜单里的按出现位置展开。
    pub fn entries(&self) -> impl Iterator<Item = &MenuEntry> {
        self.items.iter().flat_map(MenuItem::entries)
    }
}

impl Action {
    /// 这个动作调用的引擎命令。纯窗口动作返回 `None`。
    pub fn command(&self) -> Option<&'static str> {
        Some(match self {
            Action::PrevTab => "window.prevTab",
            Action::NextTab => "window.nextTab",
            Action::NewTab | Action::NewHomeTab => "file.newTab",
            Action::ActivateTab(_) => "file.newTab",
            Action::CloseWindow => "file.closeWindow",
            Action::New => "file.new",
            Action::ClearRecent => "file.clearRecent",
            Action::OpenHome => "file.openHome",
            Action::OpenRecent => "file.openRecent",
            Action::SearchMaps => "home.searchContent",
            Action::LinkMap => "insert.mapLink",
            Action::EmbedBranch => "insert.mapBranch",
            Action::CheckMapLinks => "link.checkMaps",
            Action::Mentions => "link.mentions",
            Action::StartReview | Action::SpacedReview => "review.start",
            Action::PlayGrowth => "export.growth",
            Action::Decide => "decide.report",
            Action::Variants => "variant.compare",
            Action::Bookmarks => "bookmark.list",
            Action::Branches => "branch.list",
            Action::SplitMap => "topic.splitToMap",
            Action::Duplicates => "tools.duplicates",
            Action::CompareMaps => "tools.compareMaps",
            Action::Properties => "fields.list",
            Action::CropImage => "image.crop",
            Action::TopicTable => "topic.table",
            Action::RollupMarkers => "marker.rollup",
            Action::LabelBook => "label.report",
            Action::Formula => "formula.set",
            Action::Overview => "project.overview",
            Action::Reminders => "task.reminders",
            Action::AllTodos | Action::TaskCalendar => "home.tasks",
            Action::ColorRules => "rules.list",
            Action::SpellCheck => "edit.spellCheck",
            Action::QuickNote => "app.openQuickEntry",
            Action::Record => "insert.audioNote",
            Action::Kanban => "kanban.open",
            Action::Totals => "numbers.report",
            Action::StyleEditor => "theme.themeEditor.preview",
            Action::NextPlace => "sync.places",
            Action::Open | Action::OpenPath(_) => "file.open",
            Action::Save => "file.save",
            Action::SaveAs => "file.saveAs",
            Action::SaveAll => "file.saveAll",
            Action::OpenLink => "link.open",
            Action::FetchPreview => "link.refresh",
            Action::RemoveAttachment => "attachment.remove",
            Action::SaveAttachment => "export.saveAttachment",
            Action::PreviewImage => "image.preview",
            Action::SaveTopicImage => "export.saveTopicImage",
            Action::ExportPng => "export.png",
            Action::ExportJpeg => "export.jpeg",
            Action::ExportSvg => "file.export.svg",
            Action::ExportMarkdown => "export.markdown",
            Action::ExportOpml => "export.opml",
            Action::RecordSteps | Action::CancelSteps => "edit.recordSteps",
            Action::RunSteps | Action::RepeatStep => "edit.runSteps",
            Action::Undo => "edit.undo",
            Action::Redo => "edit.redo",
            Action::EqualWidth => "topic.equalWidth",
            Action::AlignLeft => "topic.alignLeft",
            Action::AlignCenter => "topic.alignCenter",
            Action::AlignRight => "topic.alignRight",
            Action::AlignTop => "topic.alignTop",
            Action::AlignMiddle => "topic.alignMiddle",
            Action::DistributeV => "topic.distributeV",
            Action::DistributeH => "topic.distributeH",
            Action::AlignBottom => "topic.alignBottom",
            Action::AddFloating => "topic.addFloating",
            Action::AddChild => "topic.addChild",
            Action::AddSibling { .. } => "topic.addSibling",
            Action::AddParent => "topic.addParent",
            Action::Delete => "topic.delete",
            Action::DeleteSingle => "edit.deleteSingleTopic",
            Action::Duplicate => "edit.duplicate",
            Action::MoveUp => "topic.moveUp",
            Action::MoveDown => "topic.moveDown",
            Action::MoveLeft => "topic.moveLeft",
            Action::MoveRight => "topic.moveRight",
            Action::ToggleFold => "topic.setFolded",
            Action::ToggleFoldAll => "view.toggleFoldAll",
            Action::FontSizeUp => "text.fontSizeUp",
            Action::FontSizeDown => "text.fontSizeDown",
            Action::Bold => "text.bold",
            Action::Italic => "text.italic",
            Action::Underline => "text.underline",
            Action::Cut => "edit.cut",
            Action::Copy => "edit.copy",
            Action::Paste => "edit.paste",
            Action::CopyStyle => "edit.copyStyle",
            Action::PasteStyle => "edit.pasteStyle",
            Action::KeepTextOnly => "edit.keepTextOnly",
            Action::UpdateSameLevel => "style.updateSameLevel",
            Action::UpdateSameType => "style.updateSameType",
            Action::UpdateSubtopics => "style.updateSubtopics",
            Action::ResetStyle => "edit.resetStyle",
            Action::StartEdit => "topic.setTitle",
            Action::EditRelationship => "rel.editTitle",
            Action::PreviousSheet => "sheet.prev",
            Action::NextSheet => "sheet.next",
            Action::CopySheet(_) => "sheet.copy",
            Action::PasteSheet(_) => "sheet.paste",
            Action::DuplicateSheet(_) => "sheet.duplicate",
            Action::AddSheet => "sheet.add",
            Action::RemoveSheet(_) => "sheet.remove",
            Action::RenameSheet(_) => "sheet.rename",
            Action::GoToCentral => "edit.goToCentral",
            Action::ToggleCounts => "map.topicCount",
            Action::ToolbarStyle(_) => "view.toolbarStyle",
            Action::ToggleBeginner => "view.beginnerMode",
            Action::ToggleAddTopicButton => "pref.addTopicButton",
            Action::ToggleAlwaysGuideline => "pref.guideline",
            Action::ToggleGuideline => "topic.smartGuideline",
            Action::Workspace(id) => id,
            Action::CopyTopicPath => "topic.path",
            Action::CopyTopicAddress => "topic.address",
            Action::PasteTopicAddress => "insert.topicAddress",
            Action::AddMapBacklink => "insert.mapLink",
            Action::TitleAffixes => "topic.applyAffixes",
            Action::FocusBranch => "view.focusBranch",
            Action::ShowBranchOnly => "view.showBranchOnly",
            Action::ToggleOverview => "map.overview",
            Action::ToggleTabBar => "view.tabBar",
            Action::ToggleSheetBar => "view.sheetBar",
            Action::ZoomIn => "view.zoomIn",
            Action::ZoomOut => "view.zoomOut",
            Action::ZoomReset => "view.actualSize",
            Action::FitScreen => "view.fitMap",
            Action::WindowList => "window.list",
            Action::ZoomWindow => "window.zoom",
            Action::Minimize => "window.minimize",
            Action::MinimizeAll => "window.minimizeAll",
            Action::BringAllFront => "window.bringAllFront",
            Action::PitchPresent => "pitch.present",
            Action::PitchWindowed => "pitch.presentWindowed",
            Action::ToggleZen => "zen.toggle",
            Action::ToggleFullScreen => "view.fullScreen",
            Action::ToggleStatusBar => "view.statusBar",
            Action::ToggleOutline => "view.navPanel.topic",
            Action::ToggleNotes => "view.navPanel.notes",
            Action::ToggleTags => "view.navPanel.markers",
            Action::TogglePanel => "view.formatPanel.style",
            Action::ColorThemePanel => "view.formatPanel.colorTheme",
            Action::MarkerPanel => "view.markerPanel",
            Action::MapPanel => "view.formatPanel.map",
            Action::Outliner => "view.outliner",
            Action::MindMap => "view.mindMap",
            Action::SwitchRepresentation => "view.switchMapOutliner",
            Action::SelectAll => "select.all",
            Action::SelectDescendants => "select.descendants",
            Action::SelectSiblings => "select.siblings",
            Action::SelectLevel => "select.sameLevel",
            Action::SelectFloating => "select.floating",
            Action::SelectSummaries => "select.summaries",
            Action::SelectRelationships => "select.relationships",
            Action::SelectImages => "select.images",
            Action::SelectCallouts => "select.callouts",
            Action::Find => "edit.findReplace",
            Action::Preferences => "app.preferences",
            Action::KeyAssist => "tools.keyAssist",
            Action::Shortcuts => "pref.shortcuts",
            Action::MyMenus => "pref.menus",
            Action::FieldNames => "fields.names",
            Action::About => "app.about",
            Action::Quit => "app.quit",
            Action::Run(id) | Action::RunWith(id, _) => id,
            Action::AgentReview => "ai.agent.review",
            Action::LocalHistory => "file.localHistory",
            Action::SetPassword => "file.setPassword",
            Action::Print => "print.map",
            Action::MapShot => "tools.mapShot",
            Action::Gantt => "gantt.open",
            Action::CheckUpdates => "app.checkForUpdates",
            Action::DefaultApp => "app.setDefaultApp",
            Action::SwitchSheet(_)
            | Action::FindCommand
            | Action::Welcome
            | Action::FromXmind
            | Action::ReleaseNotes
            | Action::ReportProblem
            | Action::ConnectAgents => return None,
            // W8：纯窗口交互动作，不对应引擎命令。
            Action::ZoneTool | Action::GoBack | Action::GoForward => {
                return None;
            }
        })
    }
}

/// 改键时用的名字：清单里的写法。例如「折叠」在清单里叫 `view.toggleFold`，
/// 由 `topic.setFolded` 实现。清单里没有的返回空，不能改键。
pub(crate) fn shortcut_id(action: &Action) -> Option<&'static str> {
    match action {
        Action::AddSibling { before: true } => Some("topic.addSiblingBefore"),
        Action::AddSibling { before: false } => Some("topic.addSiblingAfter"),
        other => mm_session::commands::item_for(other.command()?),
    }
}

const NONE: Modifiers = Modifiers::NONE;
const CMD: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;

fn mods(command: bool, shift: bool, alt: bool) -> Modifiers {
    Modifiers {
        alt,
        shift,
        command,
        mac_cmd: false,
        ctrl: false,
    }
}

impl App {
    /// 当前状态下的整套菜单。可用与否随选中、只读、能否撤销而变。
    pub fn menus(&self) -> Vec<Menu> {
        let _language = self.language_scope();
        let mut menus = self.default_menus();
        for menu in &mut menus {
            menu.title = tr(menu.title);
            for item in &mut menu.items {
                match item {
                    MenuItem::Entry(e) => e.label = tr(e.label),
                    MenuItem::Submenu(title, items) => {
                        *title = tr(title);
                        for child in items {
                            if let MenuItem::Entry(e) = child {
                                e.label = tr(e.label);
                            }
                        }
                    }
                    MenuItem::Separator => (),
                }
            }
        }
        let (custom, _) = crate::drag_shortcut_hooks::custom_shortcut_bindings(
            self.session.preference_value("customShortcuts"),
        );
        if custom.is_empty() {
            return menus;
        }
        let mut used = std::collections::HashSet::new();
        let mut update = |entry: &mut MenuEntry| {
            if let Some(cmd) = entry.action.command()
                && let Some(binding) = custom.iter().find(|b| b.is_for(&entry.action))
            {
                let cmd = shortcut_id(&entry.action).unwrap_or(cmd);
                entry.shortcut = used
                    .insert(cmd)
                    .then(|| Shortcut::new(binding.modifiers, binding.key));
            } else if entry.shortcut.is_some_and(|s| {
                custom
                    .iter()
                    .any(|b| s == Shortcut::new(b.modifiers, b.key))
            }) {
                entry.shortcut = None;
            }
        };
        for m in &mut menus {
            for item in &mut m.items {
                match item {
                    MenuItem::Entry(e) => update(e),
                    MenuItem::Submenu(_, items) => {
                        for item in items {
                            if let MenuItem::Entry(e) = item {
                                update(e);
                            }
                        }
                    }
                    MenuItem::Separator => {}
                }
            }
        }
        menus
    }

    fn default_menus(&self) -> Vec<Menu> {
        let editable = matches!(self.session.access(), Access::Editable);
        let selected = self.selected_key().is_some();
        let edit_topic = editable && selected;
        let can_align = editable
            && !self.session.view().outliner
            && self.multiple.len() >= 2
            && self.multiple.iter().all(|&key| {
                self.session
                    .doc()
                    .topic(key)
                    .is_some_and(|t| matches!(t.slot(), mm_model::Slot::Aux(k) if k=="detached"))
            });
        let several_sheets = self.session.doc().sheets().len() > 1;
        let sheet = self.sheet;

        let entry = |label, action, shortcut: Option<Shortcut>, enabled, while_typing| {
            let enabled = enabled
                && (self.session.view().zen.is_none()
                    || !matches!(
                        action,
                        Action::Outliner
                            | Action::SwitchRepresentation
                            | Action::ToggleFullScreen
                            | Action::TogglePanel
                            | Action::ToggleOverview
                            | Action::ToggleOutline
                            | Action::ToggleNotes
                            | Action::ToggleTags
                            | Action::ToggleSheetBar
                            | Action::ToggleTabBar
                            | Action::ToggleStatusBar
                            | Action::ToggleBeginner
                            | Action::MapPanel
                            | Action::MarkerPanel
                            | Action::ColorThemePanel
                            | Action::ToolbarStyle(_)
                    ));
            MenuItem::Entry(MenuEntry {
                label,
                action,
                shortcut,
                enabled,
                while_typing,
            })
        };
        let key = |modifiers, key| Some(Shortcut::new(modifiers, key));

        // 主题上已有的内容，决定「移除…」各项是否可用。
        let topic = self.selected_topic();
        let has = |field: &str| {
            topic
                .and_then(|t| t.extra.get(field))
                .is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
        };
        let web_link = topic
            .and_then(|t| t.extra.get("href")?.as_str())
            .is_some_and(|u| u.starts_with("https://") || u.starts_with("http://"));
        let has_todo = topic
            .and_then(|t| t.extra.get("extensions"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|e| {
                    e.get("provider").and_then(serde_json::Value::as_str)
                        == Some("org.xmind.ui.task")
                })
            });
        let not_root = self.selected_key().is_some_and(|k| !self.is_root(k));
        let has_zones =
            !crate::relzone_canvas::sheet_zones(self.session.doc(), self.sheet).is_empty();
        let on_map = !self.session.view().outliner;
        let run = |label, id, enabled| entry(label, Action::Run(id), None, enabled, false);
        let run_key =
            |label, id, shortcut, enabled| entry(label, Action::Run(id), shortcut, enabled, false);
        let with = |label, id, preset, enabled| {
            entry(label, Action::RunWith(id, preset), None, enabled, false)
        };
        let with_key = |label, id, preset, shortcut, enabled| {
            entry(label, Action::RunWith(id, preset), shortcut, enabled, false)
        };
        let alt_cmd = mods(true, false, true);
        let alt_shift = mods(false, true, true);
        let floating =
            topic.is_some_and(|t| matches!(t.slot(), mm_model::Slot::Aux(k) if k == "detached"));
        let sortable = edit_topic && topic.is_some_and(|t| t.children().len() > 1);
        let outliner = self.session.view().outliner;
        let has_image = has("image");
        let edit_zone = editable && has_zones;
        let matrix = edit_topic
            && topic
                .and_then(|t| t.structure.as_deref())
                .is_some_and(|s| s.starts_with("org.xmind.ui.spreadsheet"));
        let can_note = edit_topic;
        // ⌘1…⌘7 标记优先级（与原版一致）。
        let priorities: Vec<MenuItem> = [
            (Key::Num1, "优先级 1", r#"{"number":1}"#),
            (Key::Num2, "优先级 2", r#"{"number":2}"#),
            (Key::Num3, "优先级 3", r#"{"number":3}"#),
            (Key::Num4, "优先级 4", r#"{"number":4}"#),
            (Key::Num5, "优先级 5", r#"{"number":5}"#),
            (Key::Num6, "优先级 6", r#"{"number":6}"#),
            (Key::Num7, "优先级 7", r#"{"number":7}"#),
        ]
        .into_iter()
        .map(|(k, label, preset)| {
            with_key(
                label,
                "marker.priorityByNumber",
                preset,
                key(CMD, k),
                edit_topic,
            )
        })
        .collect();
        let open = self
            .selected_key()
            .is_some_and(|k| mm_session::commands::keeps_open(&self.session, k));
        let keep_open = if open {
            "取消永远展开"
        } else {
            "折叠时跳过这个主题"
        };
        // ⌥⌘1…⌥⌘9 折叠到第 N 级（与原版一致）。
        let levels: Vec<MenuItem> = [
            (Key::Num1, "显示到第 1 级", r#"{"level":1}"#),
            (Key::Num2, "显示到第 2 级", r#"{"level":2}"#),
            (Key::Num3, "显示到第 3 级", r#"{"level":3}"#),
            (Key::Num4, "显示到第 4 级", r#"{"level":4}"#),
            (Key::Num5, "显示到第 5 级", r#"{"level":5}"#),
            (Key::Num6, "显示到第 6 级", r#"{"level":6}"#),
            (Key::Num7, "显示到第 7 级", r#"{"level":7}"#),
            (Key::Num8, "显示到第 8 级", r#"{"level":8}"#),
            (Key::Num9, "显示到第 9 级", r#"{"level":9}"#),
        ]
        .into_iter()
        .map(|(k, label, preset)| {
            with_key(
                label,
                "view.foldToLevel",
                preset,
                key(alt_cmd, k),
                editable && on_map,
            )
        })
        .collect();

        let follows = self.session.doc().sheets().get(self.sheet);
        let follows = follows
            .is_some_and(|s| mm_layout::numbers::extension(&s.extra, "ramo.followLook").is_some());
        let locked = self
            .selected_key()
            .is_some_and(|k| mm_session::commands::outside::is_locked(&self.session, k));
        vec![
            Menu {
                title: "文件",
                items: vec![
                    entry("新建", Action::New, key(CMD, Key::N), true, true),
                    entry(
                        "新建标签页",
                        Action::NewHomeTab,
                        key(CMD, Key::T),
                        true,
                        true,
                    ),
                    run("从模板新建…", "file.newFromTemplate", true),
                    run("从图库新建…", "file.newFromLibrary", true),
                    entry("打开…", Action::Open, key(CMD, Key::O), true, true),
                    run("从网址打开…", "file.openUrl", true),
                    entry("最近打开…", Action::OpenRecent, None, true, false),
                    entry(
                        "搜索所有导图…",
                        Action::SearchMaps,
                        key(CMD | SHIFT, Key::F),
                        true,
                        true,
                    ),
                    entry("所有导图的待办…", Action::AllTodos, None, true, false),
                    entry("主题提醒", Action::Reminders, None, true, false),
                    entry("任务月历…", Action::TaskCalendar, None, true, false),
                    entry(
                        "打开主页",
                        Action::OpenHome,
                        key(
                            if cfg!(target_os = "windows") {
                                CMD
                            } else {
                                CMD | SHIFT
                            },
                            Key::H,
                        ),
                        true,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "关闭当前标签页或窗口",
                        Action::CloseWindow,
                        key(CMD, Key::W),
                        true,
                        true,
                    ),
                    entry("保存", Action::Save, key(CMD, Key::S), editable, true),
                    entry(
                        "另存为…",
                        Action::SaveAs,
                        key(CMD | SHIFT, Key::S),
                        true,
                        true,
                    ),
                    entry("保存全部", Action::SaveAll, None, true, true),
                    run("当前画布另存为…", "file.saveSheetAs", true),
                    entry(
                        "本机保存历史…",
                        Action::LocalHistory,
                        None,
                        self.session.path().is_some(),
                        true,
                    ),
                    entry("设置密码…", Action::SetPassword, None, editable, false),
                    run("给选中的分支加密码…", "topic.lock", edit_topic && !locked),
                    run("打开加密的分支…", "topic.unlock", edit_topic && locked),
                    run("文件属性…", "file.properties", true),
                    run(
                        "打开所在文件夹",
                        "file.reveal",
                        self.session.path().is_some(),
                    ),
                    run("关闭文件", "file.closeFile", true),
                    entry(
                        "重新打开关闭的标签页",
                        Action::Run("file.reopenClosed"),
                        None,
                        self.session.closed_tabs().next().is_some(),
                        true,
                    ),
                    entry(
                        "关闭所有窗口",
                        Action::Run("app.closeAllWindows"),
                        key(CMD | SHIFT, Key::W),
                        true,
                        false,
                    ),
                    MenuItem::Separator,
                    MenuItem::Submenu(
                        "导入",
                        vec![
                            run("Markdown…", "import.markdown", editable),
                            run("Markdown 实时预览", "file.previewMarkdown", true),
                            run("Mermaid (.mmd)…", "import.mermaid", editable),
                            run("OPML…", "import.opml", editable),
                            run("文件夹结构…", "import.folderTree", editable),
                            run("浏览器书签…", "import.bookmarks", editable),
                            run("CSV 表格…", "import.csv", editable),
                            run("Excel 表格…", "import.excel", editable),
                            run("FreeMind…", "import.freeMind", editable),
                            run("TextBundle…", "import.textBundle", editable),
                            MenuItem::Separator,
                            run("粘贴缩进文本…", "import.pasteContent", editable),
                        ],
                    ),
                    MenuItem::Submenu(
                        "导出",
                        vec![
                            entry("导出 PNG…", Action::ExportPng, None, true, true),
                            entry("导出 JPEG…", Action::ExportJpeg, None, true, true),
                            entry("导出 SVG…", Action::ExportSvg, None, true, true),
                            with(
                                "导出 SVG（文字转轮廓）…",
                                "file.export.svg",
                                r#"{"outlineText":true}"#,
                                true,
                            ),
                            run("导出 PDF…", "export.pdf", true),
                            entry("导出 Markdown…", Action::ExportMarkdown, None, true, true),
                            entry(
                                "导出 Mermaid 层级…",
                                Action::Run("export.mermaid"),
                                None,
                                true,
                                true,
                            ),
                            entry("导出 OPML…", Action::ExportOpml, None, true, true),
                            run("导出 CSV…", "export.csv", true),
                            run("导出 Org 模式…", "export.org", true),
                            run("导出纯文本…", "export.plain", true),
                            run("导出 TextBundle…", "export.textBundle", true),
                            run("导出网页（可展开折叠）…", "export.webPage", true),
                            run("复制网页嵌入代码…", "export.embedCode", true),
                            MenuItem::Separator,
                            run("导出选中分支…", "export.branch", selected),
                            run("导出专区…", "export.zone", has_zones),
                            run("按主分支拆分导出…", "export.image.splitByMainBranch", true),
                            MenuItem::Separator,
                            run("PDF 背景…", "export.pdf.background", true),
                            run("PDF 画布范围…", "export.pdf.scope", true),
                            run("图片内容范围…", "export.image.content", true),
                            run("图片品牌标识…", "export.image.branding", true),
                            run("移除水印…", "export.removeWatermark", true),
                            MenuItem::Separator,
                            run("大纲打印为 PDF…", "outline.exportPrint", true),
                            run("方程图片另存为…", "export.saveEquation", has_image),
                            run("语音备注另存为…", "export.saveAudio", selected),
                        ],
                    ),
                    // 实验档的命令只能放在写明「试用」的子菜单里，见 tiers.rs。
                    MenuItem::Submenu(
                        "更多导入（试用）",
                        vec![
                            run("Word 文档…", "import.word", editable),
                            run("其他思维导图软件…", "import.otherMindMap", editable),
                            run("合并其他 .xmind 文件…", "tools.mergeFiles", editable),
                            run("模板文件…", "import.template", editable),
                            run("风格文件…", "import.customTheme", editable),
                        ],
                    ),
                    MenuItem::Submenu(
                        "更多导出（试用）",
                        vec![
                            run("导出 Word…", "export.word", true),
                            run("导出 Excel…", "export.excel", true),
                            run("导出 PowerPoint…", "export.powerpoint", true),
                            run("任务导出为 Excel…", "export.taskExcel", true),
                            run("任务导出为日历…", "export.taskCalendar", true),
                            run("导出风格文件…", "export.customTheme", true),
                        ],
                    ),
                    // 打码规则只认得常见写法，发出去之前要自己看一遍，所以也标试用。
                    MenuItem::Submenu(
                        "隐私打码（试用）",
                        vec![
                            with(
                                "打码副本：邮箱、电话和数字…",
                                "tools.dataMasking",
                                r#"{"level":"sensitive"}"#,
                                editable,
                            ),
                            with(
                                "打码副本：全部文字…",
                                "tools.dataMasking",
                                r#"{"level":"strict"}"#,
                                editable,
                            ),
                            with(
                                "打码副本：另外盖住这些词…",
                                "tools.dataMasking",
                                r#"{"level":"sensitive","words":""}"#,
                                editable,
                            ),
                        ],
                    ),
                    entry("打印…", Action::Print, key(CMD, Key::P), true, false),
                    entry(
                        "截图分享…",
                        Action::MapShot,
                        key(CMD | SHIFT, Key::P),
                        true,
                        false,
                    ),
                    entry(
                        "拷贝画布为图片",
                        Action::RunWith("export.copyAsImage", r#"{"format":"png"}"#),
                        None,
                        true,
                        false,
                    ),
                    entry(
                        "拷贝分支为图片",
                        Action::RunWith(
                            "export.copyAsImage",
                            r#"{"format":"png","topic":"$selected"}"#,
                        ),
                        None,
                        selected,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "另存附件…",
                        Action::SaveAttachment,
                        None,
                        editable
                            && self
                                .selected_topic()
                                .and_then(mm_session::commands::attachment_entry)
                                .is_some(),
                        false,
                    ),
                    entry(
                        "预览图片",
                        Action::PreviewImage,
                        None,
                        self.selected_topic()
                            .and_then(mm_session::commands::topic_image_entry)
                            .is_some(),
                        false,
                    ),
                    entry(
                        "另存主题图片…",
                        Action::SaveTopicImage,
                        None,
                        editable
                            && self
                                .selected_topic()
                                .and_then(mm_session::commands::topic_image_entry)
                                .is_some(),
                        false,
                    ),
                    run("打开附件…", "file.openAttachment", selected),
                    run("链接安全检查…", "file.securityPrompt", true),
                    MenuItem::Separator,
                    entry(
                        "偏好设置…",
                        Action::Preferences,
                        key(CMD, Key::Comma),
                        true,
                        false,
                    ),
                    entry(
                        "快捷键助手…",
                        Action::KeyAssist,
                        key(Modifiers::CTRL | SHIFT, Key::Slash),
                        true,
                        false,
                    ),
                    entry("自定义快捷键…", Action::Shortcuts, None, true, false),
                    entry(
                        "自定义工具栏和右键菜单…",
                        Action::MyMenus,
                        None,
                        true,
                        false,
                    ),
                    run("项目日历…", "pref.calendars", true),
                    entry("检查更新…", Action::CheckUpdates, None, true, true),
                    entry(
                        "默认用千枝打开 .xmind…",
                        Action::DefaultApp,
                        None,
                        true,
                        true,
                    ),
                    entry("关于千枝 · Ramo", Action::About, None, true, true),
                    entry("退出", Action::Quit, key(CMD, Key::Q), true, true),
                ],
            },
            Menu {
                title: "编辑",
                items: vec![
                    entry(
                        "撤销",
                        Action::Undo,
                        key(CMD, Key::Z),
                        self.session.can_undo(),
                        false,
                    ),
                    entry(
                        "重做",
                        Action::Redo,
                        key(CMD | SHIFT, Key::Z),
                        self.session.can_redo(),
                        false,
                    ),
                    entry(
                        "重复上次可录操作",
                        Action::RepeatStep,
                        None,
                        edit_topic && self.session.can_repeat_step(),
                        false,
                    ),
                    entry(
                        if self.session.recording_steps() {
                            "结束并保存录制"
                        } else {
                            "录制操作"
                        },
                        Action::RecordSteps,
                        None,
                        editable,
                        false,
                    ),
                    entry(
                        "取消录制",
                        Action::CancelSteps,
                        None,
                        self.session.recording_steps(),
                        false,
                    ),
                    entry(
                        "重放操作",
                        Action::RunSteps,
                        None,
                        edit_topic && self.session.has_recorded_steps(),
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "剪切",
                        Action::Cut,
                        key(CMD, Key::X),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "拷贝",
                        Action::Copy,
                        key(CMD, Key::C),
                        self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "粘贴",
                        Action::Paste,
                        key(CMD, Key::V),
                        editable && self.selection_count() > 0 && self.session.has_copied_topics(),
                        false,
                    ),
                    run(
                        "粘贴为同步主题",
                        "sync.clone",
                        edit_topic && self.session.can_paste_synced(),
                    ),
                    MenuItem::Submenu(
                        "AI 协作",
                        vec![
                            entry(
                                "自然语言操作…",
                                Action::Workspace("assist.intent"),
                                None,
                                selected && editable,
                                false,
                            ),
                            entry(
                                "文档生成导图…",
                                Action::Workspace("assist.document"),
                                None,
                                selected && editable,
                                false,
                            ),
                            entry(
                                "分支问答…",
                                Action::Workspace("assist.question"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "复制 AI 上下文",
                                Action::Workspace("assist.context"),
                                None,
                                selected,
                                false,
                            ),
                            entry(
                                "AI 协作面板…",
                                Action::Workspace("assist.selection"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "限制 AI 修改范围…",
                                Action::Workspace("assist.scope"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "审阅 AI 建议…",
                                Action::Workspace("assist.pending"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "AI 操作记录…",
                                Action::Workspace("assist.log"),
                                None,
                                true,
                                false,
                            ),
                        ],
                    ),
                    MenuItem::Submenu(
                        "任务与阅读",
                        vec![
                            entry(
                                "今日工作台",
                                Action::Workspace("project.today"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "甘特图风险",
                                Action::Workspace("project.risks"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "关键路径",
                                Action::Workspace("project.criticalPath"),
                                None,
                                true,
                                false,
                            ),
                            entry("项目总览", Action::Overview, None, edit_topic, false),
                            entry(
                                "分支进度",
                                Action::Workspace("project.progress"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "重复任务",
                                Action::Workspace("project.repeat"),
                                None,
                                edit_topic,
                                false,
                            ),
                            entry(
                                "任务周报",
                                Action::Workspace("project.week"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "分支分级编号",
                                Action::Workspace("project.number"),
                                None,
                                edit_topic,
                                false,
                            ),
                            entry(
                                "分屏对照",
                                Action::Workspace("project.split"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "分支独立窗口",
                                Action::Workspace("project.window"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "阅读位置",
                                Action::Workspace("project.views"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "导图健康检查",
                                Action::Workspace("project.health"),
                                None,
                                true,
                                false,
                            ),
                        ],
                    ),
                    MenuItem::Submenu(
                        "知识管理",
                        vec![
                            entry(
                                "跨图语义搜索…",
                                Action::Workspace("knowledge.semantic"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "智能知识关联…",
                                Action::Workspace("knowledge.recommend"),
                                None,
                                selected,
                                false,
                            ),
                            entry(
                                "标签与组合搜索…",
                                Action::Workspace("knowledge.index"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "导图关系图谱…",
                                Action::Workspace("knowledge.graph"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "双链搜索…",
                                Action::Workspace("knowledge.links"),
                                None,
                                edit_topic,
                                false,
                            ),
                            entry(
                                "智能收藏…",
                                Action::Workspace("knowledge.collection"),
                                None,
                                true,
                                false,
                            ),
                            entry(
                                "分支历史…",
                                Action::Workspace("knowledge.history"),
                                None,
                                selected,
                                false,
                            ),
                            entry(
                                "相似主题…",
                                Action::Workspace("knowledge.similar"),
                                None,
                                selected,
                                false,
                            ),
                            entry(
                                "孤立主题…",
                                Action::Workspace("knowledge.orphans"),
                                None,
                                true,
                                false,
                            ),
                        ],
                    ),
                    entry("复制主题路径", Action::CopyTopicPath, None, selected, false),
                    entry(
                        "复制主题地址",
                        Action::CopyTopicAddress,
                        None,
                        selected,
                        false,
                    ),
                    entry(
                        "粘贴主题地址",
                        Action::PasteTopicAddress,
                        None,
                        edit_topic,
                        false,
                    ),
                    entry(
                        "打开目标并添加返回链接",
                        Action::AddMapBacklink,
                        None,
                        self.session.path().is_some()
                            && self.selected_topic().is_some_and(|t| {
                                mm_layout::numbers::extension(
                                    &t.extra,
                                    mm_session::map_link::MAP_LINK,
                                )
                                .is_some_and(|note| {
                                    note.get("href") == t.extra.get("href")
                                        && note.get("topic").is_some()
                                })
                            }),
                        false,
                    ),
                    entry(
                        "批量添加标题前后缀…",
                        Action::TitleAffixes,
                        None,
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    MenuItem::Submenu(
                        "排序子主题",
                        vec![
                            with("按名称", "topic.sort", BY_TITLE, sortable),
                            with("按名称倒着排", "topic.sort", BY_TITLE_DOWN, sortable),
                            with("按优先级", "topic.sort", BY_PRIORITY, sortable),
                            with("按截止日期", "topic.sort", BY_DUE, sortable),
                            with("按进度", "topic.sort", BY_PROGRESS, sortable),
                            with("按花费（多的在前）", "topic.sort", BY_COST, sortable),
                            with("按工时（多的在前）", "topic.sort", BY_HOURS, sortable),
                            with("按下级多少（多的在前）", "topic.sort", BY_SIZE, sortable),
                            MenuItem::Separator,
                            with("每一级都按名称排", "topic.sort", BY_TITLE_DEEP, sortable),
                        ],
                    ),
                    MenuItem::Submenu(
                        "同步主题",
                        vec![
                            entry(
                                "去下一处",
                                Action::NextPlace,
                                None,
                                self.selected_synced(),
                                false,
                            ),
                            run(
                                "这一份不再同步",
                                "sync.unlink",
                                edit_topic && self.selected_synced(),
                            ),
                        ],
                    ),
                    entry(
                        "复制主题",
                        Action::Duplicate,
                        key(CMD, Key::D),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        "拷贝样式",
                        Action::CopyStyle,
                        key(mods(true, false, true), Key::C),
                        selected && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "粘贴样式",
                        Action::PasteStyle,
                        key(mods(true, false, true), Key::V),
                        editable && self.selection_count() > 0 && self.session.has_copied_style(),
                        false,
                    ),
                    entry(
                        "只保留文本",
                        Action::KeepTextOnly,
                        key(mods(true, true, false), Key::Minus),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    MenuItem::Separator,
                    entry(
                        if self.relationships.len() == 1 {
                            "编辑联系标题"
                        } else {
                            "编辑标题"
                        },
                        if self.relationships.len() == 1 {
                            Action::EditRelationship
                        } else {
                            Action::StartEdit
                        },
                        key(NONE, Key::Space),
                        edit_topic || (editable && self.relationships.len() == 1),
                        false,
                    ),
                    entry(
                        "删除",
                        Action::Delete,
                        key(NONE, Key::Backspace),
                        edit_topic || (editable && self.element_deletable()),
                        false,
                    ),
                    entry(
                        "删除单个主题",
                        Action::DeleteSingle,
                        key(CMD, Key::Backspace),
                        edit_topic,
                        false,
                    ),
                    entry("打开链接或附件", Action::OpenLink, None, has("href"), false),
                    entry(
                        "谁提到了我…",
                        Action::Mentions,
                        None,
                        self.selected_topic().is_some(),
                        false,
                    ),
                    entry(
                        "获取网页预览",
                        Action::FetchPreview,
                        None,
                        edit_topic && web_link,
                        false,
                    ),
                    MenuItem::Submenu(
                        "移除",
                        vec![
                            run(
                                "移除全部标签",
                                "edit.removeLabel",
                                edit_topic && has("labels"),
                            ),
                            run("删除一个标签…", "label.delete", edit_topic && has("labels")),
                            run("移除链接", "edit.removeLink", edit_topic && has("href")),
                            run("移除笔记", "edit.removeNote", edit_topic && has("notes")),
                            run(
                                "移除贴纸、图片或方程",
                                "edit.removeStickerImage",
                                edit_topic && has("image"),
                            ),
                            entry(
                                "移除附件",
                                Action::RemoveAttachment,
                                None,
                                editable
                                    && self
                                        .selected_topic()
                                        .and_then(mm_session::commands::attachment_entry)
                                        .is_some(),
                                false,
                            ),
                            run("移除待办", "todo.remove", edit_topic && has_todo),
                            run("移除任务", "task.remove", edit_topic && has_todo),
                            MenuItem::Separator,
                            run("清空文本", "edit.clearText", edit_topic),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "主题上移",
                        Action::MoveUp,
                        key(mods(false, false, true), Key::ArrowUp),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题下移",
                        Action::MoveDown,
                        key(mods(false, false, true), Key::ArrowDown),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题左移",
                        Action::MoveLeft,
                        key(mods(false, false, true), Key::ArrowLeft),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "主题右移",
                        Action::MoveRight,
                        key(mods(false, false, true), Key::ArrowRight),
                        edit_topic,
                        false,
                    ),
                    MenuItem::Submenu(
                        "排列",
                        vec![
                            // 同一个键：自由主题调层级，普通主题移到同级最前或最后（与原版一致）。
                            if floating {
                                run_key(
                                    "置于顶层",
                                    "topic.arrangeFront",
                                    key(alt_cmd, Key::ArrowUp),
                                    edit_topic,
                                )
                            } else {
                                run_key(
                                    "移至最前",
                                    "topic.moveToFirst",
                                    key(alt_cmd, Key::ArrowUp),
                                    edit_topic && not_root,
                                )
                            },
                            if floating {
                                run_key(
                                    "置于底层",
                                    "topic.arrangeBack",
                                    key(alt_cmd, Key::ArrowDown),
                                    edit_topic,
                                )
                            } else {
                                run_key(
                                    "移至最后",
                                    "topic.moveToLast",
                                    key(alt_cmd, Key::ArrowDown),
                                    edit_topic && not_root,
                                )
                            },
                            MenuItem::Separator,
                            run("上移一层", "topic.arrangeForward", edit_topic && floating),
                            run("下移一层", "topic.arrangeBackward", edit_topic && floating),
                            run("重设位置", "topic.resetPosition", edit_topic && not_root),
                        ],
                    ),
                    entry(
                        "缩进",
                        Action::Run("outline.indent"),
                        None,
                        edit_topic && outliner && not_root,
                        false,
                    ),
                    entry(
                        "减少缩进",
                        Action::Run("outline.outdent"),
                        None,
                        edit_topic && outliner && not_root,
                        false,
                    ),
                    run(
                        "在大纲中插入元素…",
                        "outline.insertElements",
                        edit_topic && outliner,
                    ),
                    MenuItem::Separator,
                    entry(
                        "定位中心主题",
                        Action::GoToCentral,
                        key(CMD, Key::R),
                        !self.session.doc().sheets().is_empty(),
                        true,
                    ),
                    entry("查找与替换…", Action::Find, key(CMD, Key::F), true, true),
                    entry("检查拼写…", Action::SpellCheck, None, true, true),
                    run("自动填充…", "edit.autofill", edit_topic),
                    MenuItem::Separator,
                    entry(
                        "审阅 Agent 改动…",
                        Action::AgentReview,
                        key(mods(true, false, true), Key::R),
                        true,
                        false,
                    ),
                ],
            },
            Menu {
                title: "插入",
                items: vec![
                    entry(
                        "子主题",
                        Action::AddChild,
                        key(NONE, Key::Tab),
                        editable,
                        false,
                    ),
                    entry(
                        "同级主题（之后）",
                        Action::AddSibling { before: false },
                        key(NONE, Key::Enter),
                        editable,
                        false,
                    ),
                    entry(
                        "同级主题（之前）",
                        Action::AddSibling { before: true },
                        key(SHIFT, Key::Enter),
                        editable,
                        false,
                    ),
                    entry(
                        "上级主题",
                        Action::AddParent,
                        key(CMD, Key::Enter),
                        edit_topic,
                        false,
                    ),
                    entry(
                        "自由主题",
                        Action::AddFloating,
                        None,
                        editable && on_map,
                        false,
                    ),
                    MenuItem::Separator,
                    run_key(
                        "联系",
                        "rel.add",
                        key(CMD | SHIFT, Key::R),
                        edit_topic && on_map,
                    ),
                    run(
                        "联系线上的笔记…",
                        "rel.note",
                        editable && self.relationships.len() == 1,
                    ),
                    run(
                        "联系线两端的文字…",
                        "rel.endTexts",
                        editable && self.relationships.len() == 1,
                    ),
                    run("概要", "topic.addSummary", edit_topic),
                    run_key(
                        "外框",
                        "boundary.add",
                        key(CMD | SHIFT, Key::B),
                        edit_topic && not_root,
                    ),
                    run("标注", "topic.addCallout", edit_topic),
                    MenuItem::Submenu(
                        "专区",
                        vec![
                            run_key(
                                "用所选主题创建专区",
                                "zone.fromSelection",
                                key(alt_cmd, Key::Z),
                                edit_topic && on_map,
                            ),
                            run("空白专区…", "zone.create", editable && on_map),
                            entry(
                                "专区（拖拽创建）",
                                Action::ZoneTool,
                                None,
                                editable && on_map,
                                false,
                            ),
                        ],
                    ),
                    MenuItem::Separator,
                    MenuItem::Submenu(
                        "笔记",
                        vec![
                            with_key(
                                "编辑笔记…",
                                "topic.floatingToolbar",
                                r#"{"topic":"$selected","action":"note"}"#,
                                key(CMD | SHIFT, Key::N),
                                can_note,
                            ),
                            run("笔记显示方式…", "note.edit", can_note && has("notes")),
                            run("富文本笔记…", "note.richText", can_note),
                        ],
                    ),
                    run_key(
                        "标签…",
                        "insert.label",
                        key(CMD | SHIFT, Key::L),
                        edit_topic,
                    ),
                    MenuItem::Submenu(
                        "标记",
                        priorities
                            .into_iter()
                            .chain([
                                MenuItem::Separator,
                                entry("标记面板", Action::MarkerPanel, None, true, true),
                                run("换成同组其他标记…", "marker.change", edit_topic),
                                run("从所有主题移除标记…", "marker.removeFromAll", editable),
                                run("自定义标记…", "marker.custom", editable),
                            ])
                            .collect(),
                    ),
                    MenuItem::Submenu(
                        "链接",
                        vec![
                            run("用标题中的网址创建链接", "insert.linkFromTitle", edit_topic),
                            run_key("网页链接…", "insert.webLink", key(CMD, Key::K), edit_topic),
                            run("点一下执行功能的链接…", "insert.commandLink", edit_topic),
                            run("主题链接…", "insert.topicLink", edit_topic),
                            entry("链接到别的导图…", Action::LinkMap, None, edit_topic, false),
                            entry(
                                "嵌入别的导图的分支…",
                                Action::EmbedBranch,
                                None,
                                edit_topic,
                                false,
                            ),
                            run("更新嵌入的分支", "branch.refreshEmbedded", editable),
                            run("本地文件链接…", "insert.fileLink", edit_topic),
                            run("本地文件夹链接…", "insert.folderLink", edit_topic),
                            MenuItem::Separator,
                            run("嵌入网页…", "insert.embedLink", edit_topic),
                            run("网页视频…", "insert.webVideo", edit_topic),
                        ],
                    ),
                    run_key(
                        "本地图片…",
                        "insert.localImage",
                        key(CMD | SHIFT, Key::I),
                        edit_topic,
                    ),
                    run("附件…", "insert.attachment", edit_topic),
                    entry(
                        "录音",
                        Action::Record,
                        None,
                        edit_topic && self.recording.is_none(),
                        false,
                    ),
                    run("语音备注…", "insert.audioNote", edit_topic),
                    run("贴纸…", "insert.sticker", edit_topic),
                    run("插画…", "insert.illustration", edit_topic),
                    run("方程…", "insert.equation", edit_topic),
                    MenuItem::Separator,
                    run("任务", "insert.task", edit_topic),
                    MenuItem::Submenu(
                        "任务信息",
                        vec![
                            run("负责人…", "task.assignee", edit_topic),
                            run("日期…", "task.dates", edit_topic),
                            run("时长…", "task.duration", edit_topic),
                            run("进度…", "task.progress", edit_topic),
                            run("优先级…", "task.priority", edit_topic),
                            run("依赖…", "task.dependency", edit_topic),
                            MenuItem::Separator,
                            run("移除任务", "task.remove", edit_topic && has_todo),
                        ],
                    ),
                    run("花费和工时…", "numbers.set", edit_topic),
                    entry("自定义属性…", Action::Properties, None, edit_topic, false),
                    entry("管理属性名和可选值…", Action::FieldNames, None, true, false),
                    run("把信息移到另一个主题…", "topic.moveInfo", edit_topic),
                    run("用下级画维恩图、漏斗图…", "insert.diagram", edit_topic),
                    entry("公式…", Action::Formula, None, edit_topic, false),
                    run("更新公式引用的数", "formula.refresh", editable),
                    entry("常用分支…", Action::Branches, None, true, false),
                    run_key(
                        "待办",
                        "insert.todo",
                        key(alt_cmd, Key::T),
                        edit_topic && !has_todo,
                    ),
                    MenuItem::Submenu(
                        "待办状态",
                        vec![
                            run("标记为已完成", "todo.check", edit_topic && has_todo),
                            run("标记为未完成", "todo.uncheck", edit_topic && has_todo),
                            run("标记为已取消", "todo.cancel", edit_topic && has_todo),
                            run("移除待办", "todo.remove", edit_topic && has_todo),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "新画布",
                        Action::AddSheet,
                        key(mods(true, false, true), Key::N),
                        editable,
                        true,
                    ),
                    run("从主题新建画布", "topic.newSheetFromTopic", edit_topic),
                ],
            },
            Menu {
                title: "格式",
                items: vec![
                    entry(
                        "加大字体",
                        Action::FontSizeUp,
                        key(CMD | SHIFT, Key::Period),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry(
                        "减小字体",
                        Action::FontSizeDown,
                        key(CMD | SHIFT, Key::Comma),
                        editable && self.selection_count() > 0,
                        false,
                    ),
                    entry("粗体", Action::Bold, key(CMD, Key::B), edit_topic, false),
                    entry("斜体", Action::Italic, key(CMD, Key::I), edit_topic, false),
                    entry(
                        "下划线",
                        Action::Underline,
                        key(CMD, Key::U),
                        edit_topic,
                        false,
                    ),
                    run("删除线", "text.strikethrough", edit_topic),
                    run("字重…", "text.fontWeight", edit_topic),
                    run("分段文字样式…", "topic.richText", edit_topic),
                    run("主题说明…", "topic.details", edit_topic),
                    entry("主题里的表格…", Action::TopicTable, None, edit_topic, false),
                    run(
                        "收起或展开说明",
                        "topic.toggleDetails",
                        edit_topic
                            && self.selected_topic().is_some_and(|t| {
                                mm_layout::numbers::extension(&t.extra, mm_layout::DETAILS)
                                    .is_some()
                            }),
                    ),
                    run("部分文字的格式…", "text.part", edit_topic),
                    run("用 SVG 当形状…", "style.shapeSvg", edit_topic),
                    run("标题用 Markdown 写…", "topic.markdown", edit_topic),
                    run("编辑标题时用 Markdown（开关）", "pref.markdownTitles", true),
                    MenuItem::Submenu(
                        "快速样式",
                        vec![
                            with_key(
                                "极其重要",
                                "style.preset",
                                r#"{"value":"important"}"#,
                                key(alt_shift, Key::Num1),
                                edit_topic,
                            ),
                            with_key(
                                "重要",
                                "style.preset",
                                r#"{"value":"minor"}"#,
                                key(alt_shift, Key::Num2),
                                edit_topic,
                            ),
                            with_key(
                                "删去",
                                "style.preset",
                                r#"{"value":"expired"}"#,
                                key(alt_shift, Key::Num3),
                                edit_topic,
                            ),
                            with_key(
                                "默认",
                                "style.preset",
                                r#"{"value":"default"}"#,
                                key(alt_shift, Key::Num0),
                                edit_topic,
                            ),
                        ],
                    ),
                    MenuItem::Separator,
                    MenuItem::Submenu(
                        "结构",
                        vec![
                            run("思维导图…", "structure.mindMap", editable),
                            run("逻辑图…", "structure.logic", editable),
                            run("括号图…", "structure.brace", editable),
                            run("组织结构图…", "structure.org", editable),
                            run("树形图…", "structure.tree", editable),
                            run("时间轴…", "structure.timeline", editable),
                            run("鱼骨图…", "structure.fishbone", editable),
                            run("矩阵…", "structure.matrix", editable),
                            run("网格…", "structure.grid", editable),
                            run("树型表格…", "structure.treeTable", editable),
                        ],
                    ),
                    MenuItem::Submenu(
                        "边框与填充",
                        vec![
                            run("边框粗细…", "style.borderWidth", edit_topic),
                            run("边框样式…", "style.borderPattern", edit_topic),
                            run("填充方式…", "style.fillPattern", edit_topic),
                            run("外框标题…", "boundary.editTitle", edit_topic),
                        ],
                    ),
                    MenuItem::Submenu(
                        "分支线",
                        vec![
                            run("分支线颜色…", "style.branchColor", edit_topic),
                            run("分支线粗细…", "style.branchWidth", edit_topic),
                        ],
                    ),
                    MenuItem::Submenu(
                        "编号",
                        vec![
                            with(
                                "1. 2. 3.",
                                "numbering.setPattern",
                                r#"{"pattern":"numeral-arabic"}"#,
                                edit_topic,
                            ),
                            with(
                                "A. B. C.",
                                "numbering.setPattern",
                                r#"{"pattern":"alphabet-uppercase"}"#,
                                edit_topic,
                            ),
                            with(
                                "a. b. c.",
                                "numbering.setPattern",
                                r#"{"pattern":"alphabet-lowercase"}"#,
                                edit_topic,
                            ),
                            with(
                                "I. II. III.",
                                "numbering.setPattern",
                                r#"{"pattern":"numeral-roman"}"#,
                                edit_topic,
                            ),
                            MenuItem::Separator,
                            run("分级编号", "numbering.tiered", edit_topic),
                            run("从这里重新编号", "numbering.restart", edit_topic),
                            run("应用到并列主题", "numbering.applyToSiblings", edit_topic),
                            run("移除编号", "numbering.none", edit_topic),
                        ],
                    ),
                    run("主题宽度…", "topic.width", edit_topic),
                    run("主题最窄和最宽…", "topic.widthRange", edit_topic),
                    MenuItem::Submenu(
                        "紧凑显示",
                        vec![
                            run("长标题只显示一行", "topic.clamp", edit_topic),
                            with("只显示三行", "topic.clamp", r#"{"lines":3}"#, edit_topic),
                            run("缩成小点", "topic.dot", edit_topic),
                        ],
                    ),
                    MenuItem::Submenu(
                        "对着下级的哪里",
                        vec![
                            with(
                                "第一个下级",
                                "topic.childAlign",
                                r#"{"at":"first"}"#,
                                edit_topic,
                            ),
                            with(
                                "正中间",
                                "topic.childAlign",
                                r#"{"at":"middle"}"#,
                                edit_topic,
                            ),
                            with(
                                "最后一个下级",
                                "topic.childAlign",
                                r#"{"at":"last"}"#,
                                edit_topic,
                            ),
                        ],
                    ),
                    MenuItem::Submenu(
                        "标记的位置",
                        vec![
                            with(
                                "标题上方",
                                "topic.markerPlace",
                                r#"{"at":"above"}"#,
                                edit_topic,
                            ),
                            with(
                                "标题左边",
                                "topic.markerPlace",
                                r#"{"at":"beside"}"#,
                                edit_topic,
                            ),
                            with(
                                "跟着画布",
                                "topic.markerPlace",
                                r#"{"at":"auto"}"#,
                                edit_topic,
                            ),
                            MenuItem::Separator,
                            with(
                                "整张画布放上方",
                                "map.markerPlace",
                                r#"{"at":"above"}"#,
                                editable,
                            ),
                            with(
                                "整张画布放左边",
                                "map.markerPlace",
                                r#"{"at":"beside"}"#,
                                editable,
                            ),
                        ],
                    ),
                    entry(
                        "统一所选主题宽度",
                        Action::EqualWidth,
                        None,
                        editable && !self.session.view().outliner && self.multiple.len() >= 2,
                        false,
                    ),
                    MenuItem::Submenu(
                        "图片",
                        vec![
                            run("替换图片…", "image.change", edit_topic && has_image),
                            entry(
                                "裁剪图片…",
                                Action::CropImage,
                                None,
                                edit_topic && has_image,
                                false,
                            ),
                            run("图片尺寸…", "image.size", edit_topic && has_image),
                            run("重设图片尺寸", "image.resetSize", edit_topic && has_image),
                            run("向左旋转", "image.rotateLeft", edit_topic && has_image),
                            run("图片边框…", "image.border", edit_topic && has_image),
                            with(
                                "显示阴影",
                                "image.shadow",
                                r#"{"shadowVisible":true}"#,
                                edit_topic && has_image,
                            ),
                            with(
                                "去掉阴影",
                                "image.shadow",
                                r#"{"shadowVisible":false}"#,
                                edit_topic && has_image,
                            ),
                            run("不透明度…", "image.opacity", edit_topic && has_image),
                            run("方程尺寸…", "equation.resize", edit_topic && has_image),
                        ],
                    ),
                    MenuItem::Submenu(
                        "风格",
                        vec![
                            run("骨架…", "theme.skeleton", editable),
                            run("配色方案…", "theme.colorTheme", editable),
                            run("智能配色…", "theme.smartColorTheme", editable),
                            run("自定义配色…", "theme.createColorTheme", true),
                            run("收藏配色…", "theme.favoriteColor", true),
                            MenuItem::Separator,
                            run("新建自定义风格…", "theme.customTheme", editable),
                            run("从当前画布创建风格…", "theme.createFromCurrent", true),
                            MenuItem::Separator,
                            run("从别的导图拿样式…", "look.fromMap", editable),
                            run("跟着别的导图的样式…", "look.follow", editable),
                            with(
                                "不再跟着别的导图",
                                "look.follow",
                                r#"{"enabled":false}"#,
                                editable && follows,
                            ),
                            run("我的风格…", "theme.customList", editable),
                            entry("风格编辑器…", Action::StyleEditor, None, editable, false),
                            MenuItem::Separator,
                            run("让主题跟回画布风格…", "theme.clearOwnStyles", editable),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "更新样式至所有同级主题",
                        Action::UpdateSameLevel,
                        None,
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "更新样式至所有同类主题",
                        Action::UpdateSameType,
                        key(mods(true, false, true), Key::U),
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    entry(
                        "更新样式至所有细分主题",
                        Action::UpdateSubtopics,
                        None,
                        edit_topic && self.selection_count() == 1,
                        false,
                    ),
                    MenuItem::Submenu(
                        "命名样式",
                        vec![
                            run(
                                "存为命名样式…",
                                "style.named.save",
                                edit_topic && self.selection_count() == 1,
                            ),
                            MenuItem::Submenu(
                                "这一层都用这个样式",
                                vec![
                                    with(
                                        "只这一层",
                                        "style.level",
                                        r#"{"deeper":false}"#,
                                        edit_topic,
                                    ),
                                    with(
                                        "这一层和更深的",
                                        "style.level",
                                        r#"{"deeper":true}"#,
                                        edit_topic,
                                    ),
                                    with(
                                        "去掉这一层的预设",
                                        "style.level",
                                        r#"{"clear":true}"#,
                                        edit_topic,
                                    ),
                                ],
                            ),
                            run("套用命名样式…", "style.named.apply", edit_topic),
                            run("新主题用的样式…", "style.named.forNew", editable),
                            run("删除命名样式…", "style.named.delete", editable),
                        ],
                    ),
                    MenuItem::Submenu(
                        "对齐自由主题",
                        vec![
                            entry("自由主题居左", Action::AlignLeft, None, can_align, false),
                            entry(
                                "自由主题垂直居中",
                                Action::AlignCenter,
                                None,
                                can_align,
                                false,
                            ),
                            entry("自由主题居右", Action::AlignRight, None, can_align, false),
                            MenuItem::Separator,
                            entry("自由主题居上", Action::AlignTop, None, can_align, false),
                            entry(
                                "自由主题水平居中",
                                Action::AlignMiddle,
                                None,
                                can_align,
                                false,
                            ),
                            entry("自由主题居下", Action::AlignBottom, None, can_align, false),
                            MenuItem::Separator,
                            entry(
                                "自由主题横向等距分布",
                                Action::DistributeH,
                                None,
                                can_align && self.multiple.len() >= 3,
                                false,
                            ),
                            entry(
                                "自由主题纵向等距分布",
                                Action::DistributeV,
                                None,
                                can_align && self.multiple.len() >= 3,
                                false,
                            ),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "重设样式",
                        Action::ResetStyle,
                        key(mods(true, false, true), Key::Num0),
                        edit_topic,
                        false,
                    ),
                ],
            },
            Menu {
                title: "视图",
                items: vec![
                    entry("导图视图", Action::MindMap, None, true, true),
                    entry("大纲视图", Action::Outliner, None, true, true),
                    entry(
                        "切换导图与大纲",
                        Action::SwitchRepresentation,
                        key(mods(true, true, false), Key::M),
                        true,
                        true,
                    ),
                    MenuItem::Separator,
                    entry("放大", Action::ZoomIn, key(CMD, Key::Equals), true, true),
                    entry("缩小", Action::ZoomOut, key(CMD, Key::Minus), true, true),
                    entry(
                        "实际大小",
                        Action::ZoomReset,
                        key(CMD, Key::Num0),
                        true,
                        true,
                    ),
                    entry("适应窗口", Action::FitScreen, None, true, true),
                    entry(
                        "甘特图",
                        Action::Gantt,
                        key(CMD | Modifiers::ALT, Key::G),
                        self.session.view().zen.is_none(),
                        false,
                    ),
                    entry("快速记录", Action::QuickNote, None, true, true),
                    entry(
                        "看板",
                        Action::Kanban,
                        None,
                        self.session.view().zen.is_none(),
                        false,
                    ),
                    MenuItem::Submenu("显示到第几级", levels),
                    run(keep_open, "topic.keepOpen", edit_topic),
                    run("过滤…", "view.navPanel.filter", on_map),
                    with("清除过滤", "view.filter", r#"{"clear":true}"#, on_map),
                    run("显示所有笔记", "note.displayAll", editable),
                    run("标记图例", "marker.legend", editable),
                    MenuItem::Submenu(
                        "任务",
                        vec![
                            run("在主题中显示任务信息", "task.displayInTopic", editable),
                            run("突出显示任务…", "task.highlight", editable),
                            run("任务设置…", "task.globalSettings", editable),
                            run("工作日…", "task.workingDays", editable),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "折叠或展开",
                        Action::ToggleFold,
                        key(CMD, Key::Slash),
                        edit_topic,
                        false,
                    ),
                    run("只露出下一个下级", "topic.showNext", edit_topic),
                    entry(
                        "折叠或展开所有次级分支",
                        Action::ToggleFoldAll,
                        key(mods(true, false, true), Key::Slash),
                        editable,
                        false,
                    ),
                    entry(
                        "聚焦分支",
                        Action::FocusBranch,
                        None,
                        selected || self.focus_branch.is_some(),
                        false,
                    ),
                    entry(
                        if self.native_menu {
                            "仅显示该分支 / 显示全部内容"
                        } else if self.session.branch_root(sheet).is_some() {
                            "显示全部内容"
                        } else {
                            "仅显示该分支"
                        },
                        Action::ShowBranchOnly,
                        key(CMD, Key::Semicolon),
                        selected || self.session.branch_root(sheet).is_some(),
                        false,
                    ),
                    MenuItem::Submenu(
                        "选择",
                        vec![
                            entry("全选主题", Action::SelectAll, key(CMD, Key::A), true, false),
                            entry(
                                "选择全部后代主题",
                                Action::SelectDescendants,
                                None,
                                selected,
                                false,
                            ),
                            entry(
                                "选择并列主题",
                                Action::SelectSiblings,
                                None,
                                selected,
                                false,
                            ),
                            entry("选择同级主题", Action::SelectLevel, None, selected, false),
                            MenuItem::Separator,
                            entry("选择自由主题", Action::SelectFloating, None, true, true),
                            entry("选择概要", Action::SelectSummaries, None, true, true),
                            entry("选择联系", Action::SelectRelationships, None, true, true),
                            entry("选择所有图片", Action::SelectImages, None, true, true),
                            entry("选择标注", Action::SelectCallouts, None, true, true),
                            run("选择所有外框", "select.boundaries", on_map),
                            run("选择所有方程", "select.equations", on_map),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "格式面板",
                        Action::TogglePanel,
                        key(CMD, Key::CloseBracket),
                        true,
                        true,
                    ),
                    MenuItem::Submenu(
                        "面板",
                        vec![
                            entry("画布格式", Action::MapPanel, None, true, true),
                            entry("配色方案", Action::ColorThemePanel, None, true, true),
                            entry("标记面板", Action::MarkerPanel, None, true, true),
                            MenuItem::Separator,
                            entry("主题导航", Action::ToggleOutline, None, true, true),
                            entry("笔记导航", Action::ToggleNotes, None, true, true),
                            entry("标记和标签导航", Action::ToggleTags, None, true, true),
                        ],
                    ),
                    MenuItem::Submenu(
                        "显示",
                        vec![
                            entry(
                                "工具栏仅显示图标",
                                Action::ToolbarStyle(false),
                                None,
                                self.session.toolbar_text(),
                                true,
                            ),
                            entry(
                                "工具栏显示图标和文字",
                                Action::ToolbarStyle(true),
                                None,
                                !self.session.toolbar_text(),
                                true,
                            ),
                            MenuItem::Separator,
                            entry(
                                "显示或隐藏标签页栏",
                                Action::ToggleTabBar,
                                key(CMD | SHIFT, Key::T),
                                true,
                                true,
                            ),
                            entry("显示或隐藏画布栏", Action::ToggleSheetBar, None, true, true),
                            entry(
                                "显示或隐藏状态栏",
                                Action::ToggleStatusBar,
                                None,
                                true,
                                true,
                            ),
                            entry(
                                "切换画布统计",
                                Action::ToggleCounts,
                                None,
                                !self.session.doc().sheets().is_empty(),
                                true,
                            ),
                            entry("画布概览", Action::ToggleOverview, None, true, true),
                            MenuItem::Submenu(
                                "窗口位置",
                                vec![
                                    with("左半边", "window.tile", r#"{"mode":"left"}"#, true),
                                    with("右半边", "window.tile", r#"{"mode":"right"}"#, true),
                                    with("上半边", "window.tile", r#"{"mode":"top"}"#, true),
                                    with("下半边", "window.tile", r#"{"mode":"bottom"}"#, true),
                                    with("居中", "window.tile", r#"{"mode":"center"}"#, true),
                                    with("占满屏幕", "window.tile", r#"{"mode":"fill"}"#, true),
                                ],
                            ),
                            entry("快速入门", Action::ToggleBeginner, None, true, true),
                            MenuItem::Separator,
                            entry(
                                "显示或隐藏添加主题按钮",
                                Action::ToggleAddTopicButton,
                                None,
                                true,
                                true,
                            ),
                            entry(
                                "当前标签页显示或隐藏智能辅助线",
                                Action::ToggleGuideline,
                                None,
                                !self.session.always_guideline(),
                                true,
                            ),
                            entry(
                                "始终显示智能辅助线（开关）",
                                Action::ToggleAlwaysGuideline,
                                None,
                                true,
                                true,
                            ),
                        ],
                    ),
                    MenuItem::Separator,
                    entry(
                        "全屏演说",
                        Action::PitchPresent,
                        key(CMD | Modifiers::ALT, Key::P),
                        self.session.view().zen.is_none() && self.session.view().pitch.is_none(),
                        false,
                    ),
                    entry(
                        "窗口演说",
                        Action::PitchWindowed,
                        None,
                        self.session.view().zen.is_none() && self.session.view().pitch.is_none(),
                        false,
                    ),
                    MenuItem::Submenu(
                        "演说设置",
                        vec![
                            with(
                                "风格和版式…",
                                "view.formatPanel.pitch",
                                r#"{"enabled":true}"#,
                                true,
                            ),
                            run("幻灯片预览", "pitch.preview", true),
                            with("录成视频…", "pitch.video", r#"{"h264":true}"#, true),
                            run("演说者视图", "pitch.presenterView", true),
                            run("结尾总结页", "pitch.summarySlide", true),
                            run("此主题单独成页", "pitch.topicSlide", selected),
                        ],
                    ),
                    MenuItem::Submenu(
                        "联系线和路线",
                        vec![
                            with(
                                "显示全部联系线",
                                "view.relationships",
                                r#"{"show":"all"}"#,
                                on_map,
                            ),
                            with(
                                "只显示选中主题的联系线",
                                "view.relationships",
                                r#"{"show":"selected"}"#,
                                on_map,
                            ),
                            with(
                                "只显示指向选中主题的联系线",
                                "view.relationships",
                                r#"{"show":"in"}"#,
                                on_map,
                            ),
                            with(
                                "只显示从选中主题出发的联系线",
                                "view.relationships",
                                r#"{"show":"out"}"#,
                                on_map,
                            ),
                            MenuItem::Separator,
                            run("标出选中主题到中心的路线", "view.highlightPath", on_map),
                            MenuItem::Separator,
                            with(
                                "联系线交叉处拱起",
                                "rel.jumps",
                                r#"{"style":"arc"}"#,
                                editable,
                            ),
                            with(
                                "联系线交叉处断开",
                                "rel.jumps",
                                r#"{"style":"gap"}"#,
                                editable,
                            ),
                            with(
                                "联系线交叉处照常",
                                "rel.jumps",
                                r#"{"style":"none"}"#,
                                editable,
                            ),
                        ],
                    ),
                    MenuItem::Submenu(
                        "书签和跳转",
                        vec![
                            with(
                                "加上或去掉书签",
                                "bookmark.set",
                                r#"{"topic":"$selected"}"#,
                                edit_topic,
                            ),
                            entry("书签列表…", Action::Bookmarks, None, true, false),
                            MenuItem::Separator,
                            entry(
                                "后退",
                                Action::GoBack,
                                key(alt_cmd, Key::ArrowLeft),
                                self.can_travel(true),
                                false,
                            ),
                            entry(
                                "前进",
                                Action::GoForward,
                                key(alt_cmd, Key::ArrowRight),
                                self.can_travel(false),
                                false,
                            ),
                        ],
                    ),
                    entry(
                        "生长回放（可导出视频）",
                        Action::PlayGrowth,
                        None,
                        on_map && self.session.view().zen.is_none(),
                        false,
                    ),
                    entry(
                        "间隔复习",
                        Action::SpacedReview,
                        None,
                        on_map && self.session.view().zen.is_none(),
                        false,
                    ),
                    entry(
                        "复习模式（遮住答案）",
                        Action::StartReview,
                        None,
                        on_map && self.session.view().zen.is_none(),
                        false,
                    ),
                    entry(
                        "专注模式",
                        Action::ToggleZen,
                        key(CMD | Modifiers::ALT, Key::F),
                        !self.session.view().outliner,
                        true,
                    ),
                    entry(
                        "切换全屏",
                        Action::ToggleFullScreen,
                        if cfg!(target_os = "macos") {
                            key(CMD | Modifiers::CTRL, Key::F)
                        } else {
                            key(Modifiers::NONE, Key::F11)
                        },
                        true,
                        true,
                    ),
                    MenuItem::Separator,
                    entry("窗口列表…", Action::WindowList, None, true, false),
                    entry(
                        "缩放窗口（所有标签页）",
                        Action::ZoomWindow,
                        None,
                        true,
                        true,
                    ),
                    entry("前置全部窗口", Action::BringAllFront, None, true, true),
                    with(
                        "切换到下一个窗口",
                        "window.switch",
                        r#"{"direction":"next"}"#,
                        true,
                    ),
                    with(
                        "关闭其他标签页",
                        "window.tabMenu",
                        r#"{"action":"closeOthers"}"#,
                        true,
                    ),
                    entry("最小化", Action::Minimize, key(CMD, Key::M), true, true),
                    entry(
                        "全部最小化",
                        Action::MinimizeAll,
                        key(CMD | Modifiers::ALT, Key::M),
                        true,
                        true,
                    ),
                    entry(
                        "上一个标签页",
                        Action::PrevTab,
                        key(Modifiers::CTRL | SHIFT, Key::Tab),
                        true,
                        false,
                    ),
                    entry(
                        "下一个标签页",
                        Action::NextTab,
                        key(Modifiers::CTRL, Key::Tab),
                        true,
                        false,
                    ),
                ],
            },
            Menu {
                title: "画布",
                items: vec![
                    entry(
                        "上一张画布",
                        Action::PreviousSheet,
                        key(CMD | SHIFT, Key::OpenBracket),
                        sheet > 0,
                        true,
                    ),
                    entry(
                        "下一张画布",
                        Action::NextSheet,
                        key(CMD | SHIFT, Key::CloseBracket),
                        sheet + 1 < self.session.doc().sheets().len(),
                        true,
                    ),
                    MenuItem::Separator,
                    entry("拷贝当前画布", Action::CopySheet(sheet), None, true, true),
                    entry(
                        "粘贴画布",
                        Action::PasteSheet(sheet),
                        None,
                        editable && self.session.has_copied_sheet(),
                        true,
                    ),
                    entry(
                        "复制当前画布",
                        Action::DuplicateSheet(sheet),
                        None,
                        editable,
                        true,
                    ),
                    entry(
                        "重命名当前画布…",
                        Action::RenameSheet(sheet),
                        None,
                        editable,
                        true,
                    ),
                    MenuItem::Separator,
                    MenuItem::Submenu(
                        "专区",
                        vec![
                            run("专区标题…", "zone.editTitle", edit_zone),
                            run("折叠专区", "zone.fold", edit_zone),
                            run("展开专区", "zone.unfold", edit_zone),
                            run("复制专区", "zone.duplicate", edit_zone),
                            run("自动调整大小…", "zone.autoFit", edit_zone),
                            run("按内容调整大小", "zone.resizeToFit", edit_zone),
                            MenuItem::Separator,
                            run("专区置于顶层", "zone.arrangeFront", edit_zone),
                            run("专区上移一层", "zone.arrangeForward", edit_zone),
                            run("专区下移一层", "zone.arrangeBackward", edit_zone),
                            run("专区置于底层", "zone.arrangeBack", edit_zone),
                            MenuItem::Separator,
                            run("清空专区内容", "zone.clearContent", edit_zone),
                            run("只删除专区", "zone.deleteOnly", edit_zone),
                        ],
                    ),
                    entry(
                        "帮我选…",
                        Action::Decide,
                        None,
                        self.decision_topic().is_some(),
                        false,
                    ),
                    entry(
                        "平行方案…",
                        Action::Variants,
                        None,
                        self.variant_topic().is_some(),
                        false,
                    ),
                    entry(
                        "拆成新导图…",
                        Action::SplitMap,
                        None,
                        edit_topic && not_root,
                        false,
                    ),
                    entry("找重复的主题…", Action::Duplicates, None, true, false),
                    entry("检查跨图链接…", Action::CheckMapLinks, None, true, false),
                    entry("和另一份导图对比…", Action::CompareMaps, None, true, false),
                    entry(
                        if self
                            .session
                            .doc()
                            .sheets()
                            .get(self.sheet)
                            .and_then(|sheet| {
                                mm_layout::numbers::extension(&sheet.extra, "ramo.markerRollup")
                            })
                            .is_some_and(|v| v["enabled"] == true)
                        {
                            "停止汇总下级标记"
                        } else {
                            "汇总下级标记"
                        },
                        Action::RollupMarkers,
                        None,
                        editable,
                        false,
                    ),
                    entry("标签分类和颜色…", Action::LabelBook, None, editable, false),
                    entry("按条件变样式…", Action::ColorRules, None, editable, false),
                    entry("花费和工时汇总…", Action::Totals, None, true, false),
                    run("花费和工时的显示…", "numbers.display", editable),
                    run("标题里显示 $数学式$", "map.inlineMath", editable),
                    MenuItem::Submenu(
                        "背景图片",
                        vec![
                            run("背景图片…", "map.backgroundImage", editable),
                            with(
                                "背景图片的摆放和深浅…",
                                "map.backgroundImage",
                                r#"{"clear":false}"#,
                                editable
                                    && self.layout.as_ref().is_some_and(|l| l.wallpaper.is_some()),
                            ),
                            with(
                                "去掉背景图片",
                                "map.backgroundImage",
                                r#"{"clear":true}"#,
                                editable
                                    && self.layout.as_ref().is_some_and(|l| l.wallpaper.is_some()),
                            ),
                        ],
                    ),
                    // 都是开关：再点一次就关掉。
                    MenuItem::Submenu(
                        "画面效果（试用）",
                        vec![
                            run("手绘风格", "map.handDrawn", editable),
                            run("同级主题一样长", "map.uniformLength", editable),
                            run("紧凑排版", "map.compact", editable),
                            run("主分支线条渐细", "map.taperedLine", editable),
                            run("主分支可以随意摆放", "map.freeBranch", editable),
                            run("主题可以叠放", "map.topicOverlap", editable),
                            run("自由主题自动上色", "map.autoColorFloating", editable),
                            MenuItem::Separator,
                            run("显示外框标题", "map.showBoundaryTitle", editable),
                            run("显示联系标题", "map.showRelTitle", editable),
                            run("联系线颜色跟随主题", "map.relLineFollowTopic", editable),
                            MenuItem::Separator,
                            with("方格背景", "map.texture", r#"{"style":"grid"}"#, editable),
                            with("圆点背景", "map.texture", r#"{"style":"dots"}"#, editable),
                            with("去掉背景", "map.texture", r#"{"style":"none"}"#, editable),
                            with("画布水印…", "map.watermark", r#"{"kind":"text"}"#, editable),
                            with(
                                "新导图都带这个水印",
                                "map.watermark",
                                r#"{"forNew":true}"#,
                                true,
                            ),
                            with(
                                "新导图不带水印",
                                "map.watermark",
                                r#"{"forNew":false}"#,
                                true,
                            ),
                            MenuItem::Separator,
                            with(
                                "矩阵：每个主题单独成格",
                                "style.matrix.borders",
                                r#"{"value":"unmerged"}"#,
                                matrix,
                            ),
                            with(
                                "矩阵：同类主题合成一格",
                                "style.matrix.borders",
                                r#"{"value":"merged"}"#,
                                matrix,
                            ),
                        ],
                    ),
                    run("画布大纲文本", "doc.outline", true),
                    run("主题详情", "topic.get", selected),
                    run("拷贝画面缩略图", "doc.preview", true),
                    run("执行命令组（JSON）…", "edit.batch", editable),
                    MenuItem::Separator,
                    entry(
                        "删除当前画布",
                        Action::RemoveSheet(sheet),
                        None,
                        editable && several_sheets,
                        true,
                    ),
                ],
            },
            Menu {
                title: "帮助",
                items: vec![
                    entry(
                        "查找功能…",
                        Action::FindCommand,
                        key(CMD | SHIFT, Key::K),
                        true,
                        true,
                    ),
                    MenuItem::Separator,
                    run("分步教程", "app.tutorial", true),
                    entry("入门导图", Action::Welcome, None, true, true),
                    entry("从 Xmind 换过来", Action::FromXmind, None, true, true),
                    entry("更新说明", Action::ReleaseNotes, None, true, true),
                    MenuItem::Separator,
                    entry("接入 AI 助手…", Action::ConnectAgents, None, true, true),
                    entry("报告问题…", Action::ReportProblem, None, true, true),
                ],
            },
        ]
    }

    /// 带 ⌘/Ctrl/⌥ 的快捷键，修饰键多的排在前面。同一个键只取第一次出现。
    pub(crate) fn modifier_shortcuts(&self) -> Vec<(Shortcut, MenuEntry)> {
        let mut all: Vec<(Shortcut, MenuEntry)> = Vec::new();
        for menu in self.default_menus() {
            for entry in menu.entries() {
                if let Some(shortcut) = entry.shortcut
                    && (!shortcut.is_plain() || shortcut.key == Key::F11)
                    && !all.iter().any(|(s, _)| *s == shortcut)
                {
                    all.push((shortcut, entry.clone()));
                }
            }
        }
        all.sort_by_key(|(shortcut, _)| std::cmp::Reverse(shortcut.weight()));
        all
    }
}
