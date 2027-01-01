//! 帮新用户找到路：按名字找功能、第一次打开的引导、更新说明、报告问题、接入 AI 助手。

use crate::i18n::{message, tr};
use crate::{Action, App, theme};
use eframe::egui;
use mm_agent::setup::{self, Client, Env};
use mm_session::{Launch, pinyin};
use std::path::{Path, PathBuf};

const ISSUES: &str = "https://github.com/wang5333/ramo/issues/new";

/// 每一版用户能看到的变化，新的在前。
const NOTES: &[(&str, &[&str])] = &[
    (
        "0.20.2",
        &[
            "将「检查更新…」与「关于」移至「帮助」菜单并在更新说明弹窗中提供更新入口，窗口菜单栏支持滚动防止长菜单底部被裁切",
        ],
    ),
    (
        "0.20.1",
        &["检查更新支持官方发布页备用源，在 GitHub API 限流或共享代理出口下也能正常检测并在线升级"],
    ),
    (
        "0.20",
        &[
            "应用内支持检查更新并一键在线升级，下载后自动按 SHA-256 校验",
            "默认显示桌面标签栏，支持加号新建、关闭按钮、右键批量关闭和新标签模板首页",
            "修复桌面端点击网页链接无法打开默认浏览器的问题",
            "修复 AI Agent 审阅弹窗在长标题和小窗口下的布局溢出",
        ],
    ),
    (
        "0.19",
        &[
            "按文字、标签和自定义属性组合过滤，还能存下条件",
            "把 Excel 或 CSV 表格导入成导图",
            "主题里可以放小表格",
            "可以只给一个分支加密码",
            "给主题设提醒，打开导图时到点提示",
            "把演说录成视频",
            "导出的 PDF 里，网址和主题链接可以点",
        ],
    ),
    (
        "0.18",
        &[
            "用一句话新增或改名，先预览再采用",
            "从 Word、Markdown 或纯文本生成分支",
            "跨导图查找相关主题，确认后建立链接",
            "并排阅读两份导图，或只看选中的分支",
        ],
    ),
    (
        "0.17",
        &[
            "可以自动保存到原文件，在偏好设置里打开",
            "文件在别处被改过时马上提醒，可以重新载入",
            "按名字查找任何功能，支持拼音首字母",
            "在窗口里点一下就能接入 AI 助手",
            "异常退出后，每个窗口的草稿都能找回",
            "自动检查新版本，可以关掉",
            "一次搜遍所有导图，按条件自动变色，花费和工时自动合计",
            "同一个主题可以放在多处，改一处全都变",
            "甘特图、看板、复习模式和六种演说风格",
            "导出成能展开折叠的网页，也可以直接打印",
            "快速记录小窗、录语音备注、检查拼写",
            "可以给文件设密码，Word 导入导出保留层级、备注和图片",
        ],
    ),
];

/// 从 Xmind 换过来最常问的几件事。
const FROM_XMIND: &[&str] = &[
    "直接打开原来的 .xmind 文件就能改，存回去还是 .xmind。",
    "常用快捷键一样：Tab 加子主题，回车加同级主题，空格改标题。",
    "很早的 Xmind 文件（XMind 8 及更早）先点「转换为可编辑副本」，原文件不会动。",
    "字体和复杂排版可能和 Xmind 有些不同，重要文件先用副本试。",
    "没有云同步。文件放在网盘文件夹里，别处改过时会提醒你重新载入。",
];

pub(crate) enum HelpView {
    Finder {
        query: String,
        row: usize,
    },
    FromXmind,
    Notes,
    Report {
        text: String,
    },
    Agents {
        note: Option<Result<String, String>>,
    },
}

#[derive(Default)]
pub(crate) struct Help {
    pub view: Option<HelpView>,
    recent: Vec<Action>,
    /// 第一次用，在首页显示引导。
    pub welcome: bool,
    /// 刚更新，右下角提一句。
    pub updated: bool,
    crash_log: Option<PathBuf>,
}

/// 查找结果里的一条：菜单路径、名字、快捷键、动作。
struct Found {
    path: String,
    label: &'static str,
    shortcut: Option<crate::Shortcut>,
    action: Action,
}

/// 出错退出时留一条记录，只有版本、出错位置和原因，留在本机。用户报告问题时能看到再决定发不发。
pub fn log_crashes(path: PathBuf) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let why = info
            .payload_as_str()
            .unwrap_or_default()
            .chars()
            .take(300)
            .collect::<String>();
        let _ = std::fs::write(
            &path,
            format!("{} · {place}\n{why}\n", mm_session::display_version()),
        );
        usual(info);
    }));
}

/// 程序自己就能当 MCP 服务：AI 助手用 `Ramo mcp --attach` 启动它，连到打开的窗口。
/// 返回 `None` 表示不是这种启动方式，照常开窗口。
pub fn serve_agent_if_asked(args: &[std::ffi::OsString]) -> Option<std::io::Result<()>> {
    if args.get(1)? != "mcp" {
        return None;
    }
    let host = mm_agent::bridge::LazyRemote::new(mm_agent::bridge::endpoint_file());
    Some(
        mm_agent::mcp::Server::attached(host)
            .serve(std::io::stdin().lock(), std::io::stdout().lock()),
    )
}

/// 从安装盘或系统的临时位置直接运行时，路径下次就变了，不能写进别的软件的配置。
fn unstable(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("/AppTranslocation/") || text.starts_with("/Volumes/")
}

impl App {
    /// 桌面入口在读完偏好后调用一次。
    pub fn greet(&mut self, crash_log: Option<PathBuf>) {
        self.help.crash_log = crash_log;
        match self.session.note_launch(mm_session::display_version()) {
            Launch::First => self.help.welcome = true,
            Launch::Updated => self.help.updated = true,
            Launch::Same => {}
        }
    }

    pub(crate) fn open_help(&mut self, view: HelpView) {
        self.help.view = Some(view);
    }

    pub(crate) fn report_text(&self) -> String {
        let mut text = format!(
            "{}\n\n\n----\n{} {} · {} {} · {}\n",
            tr("发生了什么？怎样能再现？"),
            tr("千枝 · Ramo"),
            mm_session::display_version(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.language().code(),
        );
        if let Some(log) = self
            .help
            .crash_log
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
        {
            text.push_str(&format!("{}\n{log}", tr("上次出错退出的记录：")));
        }
        text
    }

    /// 菜单里现在能用的、名字对得上的功能。
    fn find_commands(&self, query: &str) -> Vec<Found> {
        let query = query.trim().to_lowercase();
        let mut found = Vec::new();
        for menu in self.menus() {
            let mut add = |path: String, entry: &crate::MenuEntry| {
                if !entry.enabled || matches!(entry.action, Action::FindCommand) {
                    return;
                }
                let place = pinyin::matches(&path, &query);
                let named = pinyin::matches(entry.label, &query);
                let id = entry
                    .action
                    .command()
                    .is_some_and(|id| id.to_lowercase().contains(&query));
                let aliases = match entry.action.command().unwrap_or_default() {
                    "project.split" => "并排 左右 双屏 对比 split compare",
                    "project.views" => "书签 进度 bookmark",
                    "project.week" => "周总结 汇报 周计划 weekly",
                    "project.today" => "今日待办 过期 日程 todo",
                    "project.health" => "体检 故障 丢失 附件 repair",
                    "project.repeat" => "循环 周期 定期 repeat",
                    "assist.selection" => "智能助手 扩写 总结 润色 agent prompt",
                    "assist.scope" => "隐私 私密 授权 privacy",
                    "knowledge.graph" => "知识图谱 网络 graph",
                    "knowledge.links" => "双向 互链 backlink",
                    "knowledge.history" => "备份 找回 恢复 restore",
                    "knowledge.collection" => "筛选 过滤 filter",
                    "knowledge.similar" => "近似 关联 相近",
                    _ => "",
                };
                if query.is_empty() || named || place || id || aliases.contains(&query) {
                    // 名字对上的排前面。
                    let rank = if entry.label.to_lowercase().starts_with(&query) {
                        0
                    } else if named {
                        1
                    } else {
                        2
                    };
                    let recent = self
                        .help
                        .recent
                        .iter()
                        .position(|action| action == &entry.action)
                        .unwrap_or(10);
                    found.push((
                        (rank, recent),
                        Found {
                            path,
                            label: entry.label,
                            shortcut: entry.shortcut,
                            action: entry.action.clone(),
                        },
                    ));
                }
            };
            for item in &menu.items {
                match item {
                    crate::MenuItem::Entry(e) => add(menu.title.to_owned(), e),
                    crate::MenuItem::Submenu(title, items) => {
                        for e in items {
                            if let crate::MenuItem::Entry(e) = e {
                                add(format!("{} › {title}", menu.title), e);
                            }
                        }
                    }
                    crate::MenuItem::Separator => {}
                }
            }
        }
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, f)| f).collect()
    }

    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        let Some(view) = self.help.view.take() else {
            return;
        };
        match view {
            HelpView::Finder { query, row } => self.finder(ctx, query, row),
            HelpView::FromXmind => {
                if self.lines_window(ctx, tr("从 Xmind 换过来"), &[(None, FROM_XMIND)], false) {
                    self.help.view = Some(HelpView::FromXmind);
                }
            }
            HelpView::Notes => {
                let parts: Vec<_> = NOTES.iter().map(|(v, l)| (Some(*v), *l)).collect();
                if self.lines_window(ctx, tr("更新说明"), &parts, true) {
                    self.help.view = Some(HelpView::Notes);
                }
            }
            HelpView::Report { text } => self.report_window(ctx, text),
            HelpView::Agents { note } => self.agents_window(ctx, note),
        }
    }

    fn finder(&mut self, ctx: &egui::Context, mut query: String, mut row: usize) {
        let (down, up, enter) = ctx.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                pressed(egui::Key::ArrowDown),
                pressed(egui::Key::ArrowUp),
                pressed(egui::Key::Enter),
            )
        });
        let found = self.find_commands(&query);
        let mut chosen = None;
        let response = egui::Modal::new(egui::Id::unique("finder")).show(ctx, |ui| {
            ui.set_width(460.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text(tr("输入功能名字或拼音首字母"))
                    .desired_width(f32::INFINITY),
            );
            field.request_focus();
            if field.changed() {
                row = 0;
            }
            row = (row + usize::from(down)).min(found.len().saturating_sub(1));
            row = row.saturating_sub(usize::from(up));
            if found.is_empty() {
                ui.label(tr("没有这个功能，或现在不能用"));
            }
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (i, item) in found.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let line = ui.selectable_label(i == row, item.label);
                            ui.weak(&item.path);
                            if let Some(shortcut) = item.shortcut {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| ui.weak(ctx.format_shortcut(&shortcut.egui())),
                                );
                            }
                            if i == row && (down || up) {
                                line.scroll_to_me(None);
                            }
                            if line.clicked() {
                                chosen = Some(i);
                            }
                        });
                    }
                });
        });
        if enter && !found.is_empty() {
            chosen = Some(row);
        }
        match chosen.and_then(|i| found.into_iter().nth(i)) {
            Some(item) => {
                self.help.recent.retain(|a| a != &item.action);
                self.help.recent.insert(0, item.action.clone());
                self.help.recent.truncate(8);
                self.perform(item.action);
            }
            None if response.should_close() => {}
            None => self.help.view = Some(HelpView::Finder { query, row }),
        }
    }

    /// 几段短文字。返回要不要继续开着。
    fn lines_window(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        parts: &[(Option<&str>, &[&str])],
        offer_check_updates: bool,
    ) -> bool {
        let mut check_updates = false;
        let response = egui::Modal::new(egui::Id::unique("help-lines")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(title);
            ui.add_space(theme::GRID);
            let max_height = (ctx.content_rect().height() - 130.0).max(80.0);
            // 不设下限时，第一帧偏矮，下一帧才长高，「知道了」会从指针下面跑开。
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .min_scrolled_height(max_height)
                .show(ui, |ui| {
                    for (head, lines) in parts {
                        if let Some(head) = head {
                            ui.strong(*head);
                        }
                        for line in *lines {
                            ui.label(format!("• {}", tr(line)));
                        }
                        ui.add_space(theme::GRID);
                    }
                });
            let mut close = false;
            ui.horizontal(|ui| {
                close |= ui.button(tr("知道了")).clicked();
                if offer_check_updates && ui.button(tr("检查更新…")).clicked() {
                    check_updates = true;
                    close = true;
                }
            });
            close
        });
        if check_updates {
            self.check_updates();
        }
        !(response.inner || response.should_close())
    }

    fn report_window(&mut self, ctx: &egui::Context, mut text: String) {
        let response = egui::Modal::new(egui::Id::unique("report")).show(ctx, |ui| {
            ui.set_width(460.0);
            let title = ui.heading(tr("报告问题"));
            ui.label(tr(
                "千枝不会自动发送任何内容。写好后拷贝，再贴到反馈页面。反馈是公开的，不要写私人信息。",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(9)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(title.id);
            let mut close = false;
            ui.horizontal(|ui| {
                if ui.button(tr("拷贝并打开反馈页面")).clicked() {
                    self.copy_text = Some(text.clone());
                    self.open_url = Some(ISSUES.to_owned());
                    close = true;
                }
                close |= ui.button(tr("取消")).clicked();
            });
            close
        });
        if !(response.inner || response.should_close()) {
            self.help.view = Some(HelpView::Report { text });
        }
    }

    fn agents_window(&mut self, ctx: &egui::Context, mut note: Option<Result<String, String>>) {
        let env = Env::current();
        let program = std::env::current_exe().unwrap_or_default();
        let response = egui::Modal::new(egui::Id::unique("agents")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(tr("接入 AI 助手"));
            ui.label(tr(
                "接好后，AI 助手能看到并修改打开的导图，改动当场显示，可以撤销。导图内容会交给你选的助手处理。",
            ));
            ui.add_space(theme::GRID);
            if unstable(&program) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr("请先把千枝拖进「应用程序」文件夹，再从那里打开。"),
                );
                return ui.button(tr("知道了")).clicked();
            }
            for client in Client::ALL {
                let name = match client {
                    Client::Generic => tr("其他助手"),
                    Client::ClaudeDesktop => "Claude Desktop",
                    Client::VsCode => "VS Code (Copilot)",
                    other => other.name(),
                };
                ui.horizontal(|ui| {
                    ui.label(name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let direct = client.config_path(&env).is_some();
                        let label = if direct {
                            tr("接入")
                        } else if client == Client::ClaudeCode {
                            tr("拷贝命令")
                        } else {
                            tr("拷贝配置")
                        };
                        let button = ui.button(label);
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("{label} {name}"),
                            )
                        });
                        if !button.clicked() {
                            return;
                        }
                        note = Some(if direct {
                            setup::write(client, &env, &program, true).map(|done| {
                                message(
                                    "已写进 {}，重启 {} 后生效。",
                                    &[&done.path.display(), &name],
                                )
                            })
                        } else {
                            self.copy_text = Some(setup::snippet(client, &program, true));
                            Ok(if client == Client::ClaudeCode {
                                tr("已拷贝。到终端里粘贴运行一次。").to_owned()
                            } else {
                                message("已拷贝。贴到 {} 的 MCP 设置里。", &[&name])
                            })
                        });
                    });
                });
            }
            ui.add_space(theme::GRID);
            match &note {
                Some(Ok(text)) => {
                    ui.label(text);
                }
                Some(Err(why)) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        message("没有接好：{e}", &[&crate::i18n::explain(why)]),
                    );
                }
                None => {}
            }
            ui.button(tr("关闭")).clicked()
        });
        if !(response.inner || response.should_close()) {
            self.help.view = Some(HelpView::Agents { note });
        }
    }

    /// 首页上第一次用的引导。
    pub(crate) fn welcome_bar(&mut self, ui: &mut egui::Ui) {
        if !self.help.welcome {
            return;
        }
        let mut sample = false;
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr("第一次用千枝？"));
                sample = ui.button(tr("看入门导图")).clicked();
                if ui.button(tr("从 Xmind 换过来")).clicked() {
                    self.open_help(HelpView::FromXmind);
                }
                if ui.button(tr("接入 AI 助手")).clicked() {
                    self.open_help(HelpView::Agents { note: None });
                }
                if ui.button(tr("不用了")).clicked() {
                    self.help.welcome = false;
                }
            });
        });
        ui.add_space(theme::GRID);
        if sample {
            self.help.welcome = false;
            self.open_sample();
        }
    }

    pub(crate) fn open_sample(&mut self) {
        self.show_home = false;
        self.new_from("file.newFromTemplate", "getting-started");
    }

    /// 更新后第一次打开，右下角提一句。
    pub(crate) fn updated_notice(&mut self, ui: &mut egui::Ui) {
        if !self.help.updated {
            return;
        }
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.label(message("已更新到 {}", &[&mm_session::display_version()]));
            ui.horizontal(|ui| {
                if ui.button(tr("看看有什么新的")).clicked() {
                    self.help.updated = false;
                    self.open_help(HelpView::Notes);
                }
                if ui.button(tr("关闭提示")).clicked() {
                    self.help.updated = false;
                }
            });
        });
    }

    /// 打开过的窗口里有没有盖住画布的帮助窗口。
    pub(crate) fn help_open(&self) -> bool {
        self.help.view.is_some()
    }

    #[doc(hidden)]
    pub fn show_welcome_for_test(&mut self) {
        self.help.welcome = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_program_locations_are_not_written_into_other_apps() {
        assert!(unstable(Path::new(
            "/private/var/folders/x/AppTranslocation/1/d/Ramo.app/Contents/MacOS/Ramo"
        )));
        assert!(unstable(Path::new(
            "/Volumes/Ramo/Ramo.app/Contents/MacOS/Ramo"
        )));
        assert!(!unstable(Path::new(
            "/Applications/Ramo.app/Contents/MacOS/Ramo"
        )));
        assert!(serve_agent_if_asked(&["Ramo".into(), "a.xmind".into()]).is_none());
    }
}
