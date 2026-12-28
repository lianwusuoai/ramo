//! 桌面端。
//!
//! 这里只有界面：把布局结果画出来，把鼠标和键盘翻译成引擎的命令。
//! 文档的每一次修改都通过 [`mm_session::Session::run`] 完成，和命令行、Agent 走同一条路，
//! 界面自己不改文档。
//!
//! [`App::ui`] 不依赖真实窗口，测试里用 `egui_kittest` 直接驱动。

use crate::i18n::{message, tr};
mod canvas;
mod canvas_focus;
mod column_drag;
mod command_ui;
mod decide_window;
pub mod drag_shortcut_hooks;
mod element_panel;
mod file_tools;
mod fonts;
mod gantt_window;
mod growth_window;
mod highlight;
mod home;
pub mod i18n;
mod icons;
mod image_loader;
mod kanban_window;
mod library;
mod link_check;
mod links;
mod measure;
mod tutorial;
mod variant_window;
pub use measure::EguiMeasurer;
pub use recording::Stop;
pub use system_clipboard::Clip;

/// Metal 下保留垂直同步，允许下一帧在上一帧等待显示时提交。
pub fn graphics_options() -> eframe::WgpuConfiguration {
    let surface = if cfg!(target_os = "macos") {
        eframe::SurfaceConfig::HIGH_THROUGHPUT
    } else {
        eframe::SurfaceConfig::LOW_LATENCY
    };
    eframe::WgpuConfiguration::default().with_surface_config(surface)
}
mod alarms;
mod collab;
mod compare_window;
mod condition_form;
mod crop_window;
mod damaged;
mod extra_view;
mod field_names_window;
mod file_guard;
mod filter_facets;
mod filter_panel;
mod filtering;
mod grid_window;
pub mod help;
mod knowledge;
mod label_window;
mod look_panel;
mod markdown_window;
mod menu;
mod my_menus;
#[cfg(target_os = "macos")]
pub mod native_menu;
mod note_code;
mod organize_window;
mod outliner;
mod overview;
mod palette_panel;
mod panel;
mod pitch;
mod pitch_slide;
mod preview_worker;
mod project;
mod project_dashboard;
mod properties_window;
pub mod quick;
mod raster;
mod recording;
pub mod relzone_canvas;
mod review;
mod rules_window;
mod save_all;
mod search;
mod shortcut_window;
mod spelling;
mod style_prefs;
mod style_window;
mod system_clipboard;
mod system_setup;
mod table_window;
mod temp_files;
mod theme;
mod times;
mod title_format;
mod title_window;
mod todo_window;
mod toolbar;
mod topic_text;
mod versions;
mod viewport_index;
mod wallpaper;
mod zen;
use search::Search;

use eframe::egui;
use mm_format_xmind::Access;
use mm_layout::{Metrics, Only, SheetLayout, layout_only};
use mm_model::TopicKey;
use mm_session::Session;
use mm_session::commands::Args;
use serde_json::{Value, json};
use std::path::PathBuf;

pub use canvas::View;
pub use menu::{Menu, MenuEntry, MenuItem, Shortcut};

/// 界面上能触发的全部动作。菜单、快捷键和按钮都先变成它，再由 [`App::perform`] 执行。
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    CloseWindow,
    ActivateTab(usize),
    NewTab,
    PrevTab,
    NextTab,
    New,
    Open,
    ClearRecent,
    OpenHome,
    OpenRecent,
    SearchMaps,
    LinkMap,
    EmbedBranch,
    CheckMapLinks,
    Mentions,
    StartReview,
    SpacedReview,
    PlayGrowth,
    Decide,
    Variants,
    /// 后退、前进：在跳过的地方之间来回。
    GoBack,
    GoForward,
    Bookmarks,
    Branches,
    SplitMap,
    Duplicates,
    CompareMaps,
    Properties,
    /// 裁剪选中主题的图片。
    CropImage,
    TopicTable,
    LabelBook,
    RollupMarkers,
    Formula,
    AllTodos,
    TaskCalendar,
    Reminders,
    Overview,
    ColorRules,
    QuickNote,
    SpellCheck,
    Record,
    Kanban,
    Totals,
    StyleEditor,
    NextPlace,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    SaveAll,
    SaveAttachment,
    RemoveAttachment,
    OpenLink,
    PreviewImage,
    SaveTopicImage,
    ExportPng,
    ExportJpeg,
    ExportSvg,
    ExportMarkdown,
    ExportOpml,
    Undo,
    Redo,
    RecordSteps,
    CancelSteps,
    RunSteps,
    RepeatStep,
    EqualWidth,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    DistributeV,
    DistributeH,
    AlignBottom,
    AddFloating,
    /// W8：切换专区创建工具（激活后空白拖拽创建专区）。
    ZoneTool,
    AddChild,
    AddSibling {
        before: bool,
    },
    AddParent,
    Delete,
    /// 只删选中的主题，子主题上提一级。
    DeleteSingle,
    Duplicate,
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    ToggleFold,
    ToggleFoldAll,
    FontSizeUp,
    FontSizeDown,
    Bold,
    Italic,
    Underline,
    Cut,
    Copy,
    Paste,
    CopyStyle,
    PasteStyle,
    KeepTextOnly,
    UpdateSameLevel,
    UpdateSameType,
    UpdateSubtopics,
    ResetStyle,
    StartEdit,
    EditRelationship,
    PreviousSheet,
    NextSheet,
    AddSheet,
    CopySheet(usize),
    PasteSheet(usize),
    DuplicateSheet(usize),
    RemoveSheet(usize),
    RenameSheet(usize),
    SwitchSheet(usize),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToolbarStyle(bool),
    ToggleBeginner,
    ToggleAddTopicButton,
    FocusBranch,
    CopyTopicPath,
    CopyTopicAddress,
    PasteTopicAddress,
    AddMapBacklink,
    TitleAffixes,
    Workspace(&'static str),
    ShowBranchOnly,
    ToggleOverview,
    ToggleGuideline,
    ToggleAlwaysGuideline,
    ToggleTabBar,
    ToggleSheetBar,
    WindowList,
    ZoomWindow,
    Minimize,
    MinimizeAll,
    BringAllFront,
    PitchPresent,
    PitchWindowed,
    ToggleZen,
    ToggleFullScreen,
    ToggleStatusBar,
    ToggleNotes,
    ToggleTags,
    MapPanel,
    ColorThemePanel,
    MarkerPanel,
    Outliner,
    MindMap,
    SwitchRepresentation,
    SelectAll,
    SelectDescendants,
    SelectSiblings,
    SelectLevel,
    SelectFloating,
    SelectSummaries,
    SelectRelationships,
    SelectImages,
    SelectCallouts,
    FitScreen,
    ToggleOutline,
    ToggleCounts,
    /// 收起或展开右侧的格式面板。
    TogglePanel,
    Find,
    GoToCentral,
    Preferences,
    KeyAssist,
    Shortcuts,
    /// 自定义工具栏和右键菜单。
    MyMenus,
    /// 管理这张画布的属性名和可选值。
    FieldNames,
    About,
    Quit,
    /// 直接对应一条引擎命令的入口（见 `command_ui.rs`）：参数从选中对象补，
    /// 缺的弹表单填。
    Run(&'static str),
    /// 同上，带一份预设参数（JSON 对象文本；值 `"$selected"` 换成选中的主题）。
    RunWith(&'static str, &'static str),
    /// 打开「审阅 Agent 改动」窗口（`ai.agent.review`）。
    AgentReview,
    LocalHistory,
    SetPassword,
    Print,
    MapShot,
    Gantt,
    /// 抓取所选主题链接的标题和预览图。
    FetchPreview,
    CheckUpdates,
    FindCommand,
    Welcome,
    FromXmind,
    ReleaseNotes,
    ReportProblem,
    ConnectAgents,
    DefaultApp,
}

/// 正在画布上编辑标题。
struct Editing {
    topic: String,
    text: String,
    /// 刚开始编辑，下一帧要把焦点交给输入框。
    focus: bool,
    /// 刚新建的主题：输入框是空的，什么都没输入就结束时保留默认标题。
    fresh: bool,
    caret: Option<usize>,
    selection: Option<std::ops::Range<usize>>,
    /// 编辑框里是标题的 Markdown 写法。
    markdown: bool,
}

/// 有未保存的修改时，被拦下来等用户决定的动作。
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    CloseTab,
    New,
    Open(Option<PathBuf>),
    /// 从损坏的文件里找回内容。
    Repair(PathBuf),
    Quit,
}

struct Rename {
    sheet: usize,
    text: String,
    focus: bool,
}

/// 窗口图标的位图，由 `cargo xtask icon` 从 `assets/icon.svg` 生成。
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

/// 窗口和程序坞用的图标。解不开时返回 `None`，窗口照常打开，只是没有图标。
pub fn app_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png).ok()?;
    let rgba = image.to_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// 从启动参数里找要打开的文件。
///
/// 「用本程序打开」和命令行都会把路径放在参数里。老版本 macOS 从访达启动时会带一个
/// `-psn_…` 参数，要跳过；也接受 `file://` 开头的网址形式。
/// 把 Mac 键位符号写成文字（⌘ → Cmd+、⌫ → Backspace……），给字体里没有这些符号的
/// 系统显示 Mac 默认键位参考用。方向键箭头和其余字符原样保留。
pub fn mac_shortcut_as_text(shortcut: &str) -> String {
    let mut out = String::with_capacity(shortcut.len() + 16);
    for c in shortcut.chars() {
        match c {
            '⌘' => out.push_str("Cmd+"),
            '⇧' => out.push_str("Shift+"),
            '⌥' => out.push_str("Option+"),
            '⌃' => out.push_str("Control+"),
            '⌫' => out.push_str("Backspace"),
            '⌦' => out.push_str("Delete"),
            '↩' | '⏎' => out.push_str("Return"),
            '⇥' => out.push_str("Tab"),
            '⎋' => out.push_str("Esc"),
            other => out.push(other),
        }
    }
    out
}

pub fn file_from_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<PathBuf> {
    args.into_iter().skip(1).find_map(|arg| {
        let text = arg.to_string_lossy();
        if text.starts_with("-psn_") || text.is_empty() {
            return None;
        }
        match text.strip_prefix("file://") {
            Some(rest) => Some(PathBuf::from(percent_decode(rest))),
            None if text.starts_with('-') => None,
            None => Some(PathBuf::from(arg)),
        }
    })
}

/// 把网址里的 %XX 还原成字节。坏的转义原样保留。
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match decoded {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 窗口菜单里的一项：文字、快捷键提示、可用与否。
fn menu_entry(ui: &mut egui::Ui, entry: &MenuEntry, chosen: &mut Option<Action>) {
    let keys = entry
        .shortcut
        .map(|s| ui.ctx().format_shortcut(&s.egui()))
        .unwrap_or_default();
    let button = egui::Button::new(entry.label).shortcut_text(keys);
    if ui.add_enabled(entry.enabled, button).clicked() {
        *chosen = Some(entry.action.clone());
        ui.close();
    }
}

/// 列表里显示的主题标题：换行换成空格，没有标题的说明一声，不留一行空白。
pub(crate) fn listed_title(title: &str) -> String {
    let line = title.replace(['\r', '\n'], " ");
    if line.trim().is_empty() {
        return tr("（无标题）").into();
    }
    line
}

/// 画一组菜单项（含二级菜单），被点的动作写进 `chosen`。菜单栏和工具栏下拉共用。
pub(crate) fn menu_items(ui: &mut egui::Ui, items: &[MenuItem], chosen: &mut Option<Action>) {
    for item in items {
        match item {
            MenuItem::Separator => {
                ui.separator();
            }
            MenuItem::Entry(entry) => menu_entry(ui, entry, chosen),
            MenuItem::Submenu(title, nested) => {
                ui.menu_button(*title, |ui| {
                    for item in nested {
                        match item {
                            MenuItem::Entry(entry) => menu_entry(ui, entry, chosen),
                            _ => {
                                ui.separator();
                            }
                        }
                    }
                });
            }
        }
    }
}

/// 文件对话框。测试里换成不弹窗的实现。
pub trait Dialogs {
    fn visibility(&mut self, _action: mm_platform::Visibility) -> bool {
        false
    }
    fn reveal(&mut self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other(tr("无法显示文件位置")))
    }
    fn open(&mut self) -> Option<PathBuf>;
    fn save(&mut self, suggested: &str, extension: &str) -> Option<PathBuf>;
    /// 打开任意类型的文件（导入、插入图片和附件）。`extensions` 为空表示不限。
    fn open_file(&mut self, _kind: &str, _extensions: &[&str]) -> Option<PathBuf> {
        self.open()
    }
    /// 一次选多个文件。
    fn open_files(&mut self, kind: &str, extensions: &[&str]) -> Vec<PathBuf> {
        self.open_file(kind, extensions).into_iter().collect()
    }
    /// 用系统默认程序打开文件。默认不做任何事，测试不会真的启动别的软件。
    fn launch(&mut self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other(tr("当前系统不支持")))
    }
    /// 读系统剪贴板。默认当作空的，测试不会碰到真正的剪贴板。
    fn clipboard(&mut self) -> Clip {
        Clip::Empty
    }
    /// 开始录音，返回停止用的函数。默认不支持，测试不会真的打开麦克风。
    fn record(&mut self, _path: &std::path::Path) -> std::io::Result<Stop> {
        Err(std::io::Error::other(tr("当前系统不支持")))
    }
    /// 登录系统后自动打开快速记录小窗。默认什么也不做，测试不会改系统设置。
    fn start_at_login(&mut self, _on: bool) -> std::io::Result<()> {
        Ok(())
    }
    /// 选一个文件夹。
    fn pick_folder(&mut self) -> Option<PathBuf> {
        self.open()
    }
}

/// 系统自带的文件对话框。
pub struct SystemDialogs;

impl Dialogs for SystemDialogs {
    fn visibility(&mut self, action: mm_platform::Visibility) -> bool {
        mm_platform::apply_visibility(action)
    }
    fn launch(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("/usr/bin/open");
        #[cfg(target_os = "windows")]
        let mut command = {
            let root = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| std::io::Error::other(tr("无法确定系统目录")))?;
            std::process::Command::new(root.join("explorer.exe"))
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        let mut child = command.arg(path).spawn()?;
        // 等它结束再回收，不占着界面。
        std::thread::spawn(move || child.wait());
        Ok(())
    }
    fn clipboard(&mut self) -> Clip {
        system_clipboard::read()
    }
    fn record(&mut self, path: &std::path::Path) -> std::io::Result<Stop> {
        let recorder = mm_platform::recorder::Recorder::start(path)?;
        Ok(Box::new(move || recorder.stop()))
    }
    fn start_at_login(&mut self, on: bool) -> std::io::Result<()> {
        quick::start_at_login(on)
    }
    fn reveal(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(path)
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other(tr("无法在访达中显示文件")))
            }
        }
        #[cfg(target_os = "windows")]
        {
            let root = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| std::io::Error::other(tr("无法确定系统目录")))?;
            let parent = path.parent().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, tr("路径无父目录"))
            })?;
            std::process::Command::new(root.join("explorer.exe"))
                .arg(parent)
                .spawn()
                .map(|_| ())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = path;
            Err(std::io::Error::other(tr("当前系统不支持")))
        }
    }
    fn open(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(tr("导图文件"), &["xmind"])
            .pick_file()
    }

    fn save(&mut self, suggested: &str, extension: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(extension, &[extension])
            .set_file_name(suggested)
            .save_file()
    }

    fn open_file(&mut self, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new();
        if extensions.is_empty() {
            dialog.pick_file()
        } else {
            dialog.add_filter(kind, extensions).pick_file()
        }
    }

    fn open_files(&mut self, kind: &str, extensions: &[&str]) -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(kind, extensions)
            .pick_files()
            .unwrap_or_default()
    }

    fn pick_folder(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new().pick_folder()
    }
}

#[derive(Default)]
struct TabUi {
    sheet: usize,
    selected: Option<String>,
    canvas_focus: Option<TopicKey>,
    multiple: std::collections::HashSet<TopicKey>,
    relationships: Vec<String>,
    outline_range: Option<(String, String)>,
    view: View,
    center_root: bool,
    search: Option<Search>,
    focus_branch: Option<highlight::Branch>,
    highlight: Option<highlight::Highlight>,
    reveal: Option<String>,
}
struct ReadingPosition {
    path: PathBuf,
    sheet_id: String,
    root_id: String,
    view: View,
}

pub struct App {
    // 仅在当前窗口内保留最近的阅读位置，不写进导图或本地历史文件。
    reading_positions: std::collections::VecDeque<ReadingPosition>,
    tabs: Vec<TabUi>,
    session: Session,
    dialogs: Box<dyn Dialogs>,
    sheet: usize,
    view: View,
    selected: Option<String>,
    canvas_focus: Option<TopicKey>,
    multiple: std::collections::HashSet<TopicKey>,
    relationships: Vec<String>,
    // 多选时不设置单选主题，另记起点和当前行，供连续扩选。
    outline_range: Option<(String, String)>,
    summary_drag: Option<(TopicKey, usize, usize)>,
    /// 画布上的概要范围拖动手柄正在拖的状态。
    summary_edge_drag: Option<canvas::SummaryEdgeDrag>,
    relationship_draft: Option<String>,
    editing: Option<Editing>,
    toolbar_reclicked: bool,
    note_draft: Option<(String, String, bool)>,
    layout: Option<SheetLayout>,
    /// 布局是按哪一版文档算的；`None` 表示要重算。
    viewport_index: viewport_index::ViewportIndex,
    dimensions: Option<measure::Dimensions>,
    layout_stamp: Option<(u64, usize, u64)>,
    /// 有条件变色时，这次排版按哪一天算的逾期。窗口开过夜要重新上色。
    layout_day: Option<u64>,
    /// 每次换文档加一，因为不同文档的版本号可能相同。
    epoch: u64,
    bookmark_cache: organize_window::BookmarkCache,
    frames: u64,
    /// 下一帧把这个主题移到画面中间。
    reveal: Option<String>,
    center_root: bool,
    preview: Option<egui::ColorImage>,
    preview_texture: Option<egui::TextureHandle>,
    show_home: bool,
    /// 主页当前的分页和搜索词。
    home_tab: home::HomeTab,
    covers: home::Covers,
    home_query: String,
    recent_query: String,
    recent_grid: bool,
    show_recent: bool,
    show_windows: bool,
    default_language: &'static str,
    show_preferences: bool,
    preference_query: String,
    key_page: String,
    key_query: String,
    show_keys: bool,
    about: Option<Value>,
    status: Option<String>,
    pending: Option<Pending>,
    rename: Option<Rename>,
    search: Option<Search>,
    focus_branch: Option<highlight::Branch>,
    highlight: Option<highlight::Highlight>,
    filtering: filtering::Filtering,
    times: times::Times,
    /// 只在文档、画布或版本变化时重新统计隐藏分支。
    counts: Option<((u64, usize, u64), String)>,
    /// 右侧格式面板是否展开。
    /// 菜单由系统顶部菜单栏显示时为真，窗口里就不再画一份。
    maximized: bool,
    pending_maximized: Option<bool>,
    full_screen: bool,
    pending_minimize: bool,
    pending_front: bool,
    pending_full_screen: Option<bool>,
    native_menu: bool,
    /// 上一帧光标是否在输入框里。
    typing: bool,
    blank_click: Option<(u64, usize, egui::Pos2)>,
    drag: Option<canvas::Drag>,
    /// W8：画布上选中的专区 id（点击专区本体/标题），用于显示 resize 手柄。
    zone_selected: Option<String>,
    /// 选中的外框：父主题 ID 和外框 ID。
    boundary_selected: Option<(String, String)>,
    /// W8：专区创建工具是否激活（激活时空白拖拽创建专区而非平移）。
    zone_tool: bool,
    /// 画布上一帧在窗口里的位置。
    canvas_area: egui::Rect,
    close_window: bool,
    quit: bool,
    /// AI Agent 连进来的通道。
    agent: Option<mm_agent::bridge::Bridge>,
    /// 主题图片的纹理，按文件包里的条目名存。解不出来的记 `None`，不反复重试。
    images: image_loader::ImageLoader,
    /// 贴纸、插画面板的缩略图。
    art: image_loader::ImageLoader,
    preview_worker: preview_worker::PreviewWorker,
    /// 纹理是给哪一份文档载入的。
    images_epoch: u64,
    /// 这场演说从什么时候开始，用来决定按钮何时收起。
    pitch_since: Option<std::time::Instant>,
    spelling: spelling::Spelling,
    recording: Option<recording::Recording>,
    quick: quick::Quick,
    quick_hotkey: Option<mm_platform::hotkey::Hotkey>,
    quick_hotkey_failed: bool,
    /// 全局快捷键按下后置位，下一帧打开小窗。
    quick_pressed: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// 正在填的命令表单。
    form: Option<command_ui::Form>,
    /// 添加联系：已选起点，等用户点终点。
    link_from: Option<String>,
    /// 「审阅 Agent 改动」窗口是否打开。
    local_versions: Option<(u64, Option<std::path::PathBuf>, Value)>,
    version_diff: Option<(Value, u64, Value)>,
    show_review: bool,
    /// 审阅数据，按（文档序号，版本）缓存。
    review: Option<((u64, u64), Value)>,
    /// 下一帧要写进系统剪贴板的图片。
    copy_image: Option<egui::ColorImage>,
    tool: Option<file_tools::Tool>,
    /// 已经为哪一份文档问过密码，取消后不再反复弹出。
    asked_password: Option<u64>,
    gantt: Option<gantt_window::Gantt>,
    kanban: Option<kanban_window::Kanban>,
    /// 正在后台抓网页的主题编号，和抓取结果。
    page_fetch: Option<(
        String,
        std::sync::mpsc::Receiver<Result<mm_session::commands::FetchedPage, String>>,
    )>,
    guard: file_guard::FileGuard,
    markdown: Option<markdown_window::Preview>,
    /// 刚才没能正常打开的文件，等用户决定要不要修复。
    damaged: Option<PathBuf>,
    /// 正按着空格；`true` 表示这次已经拖动过画布。
    space: Option<bool>,
    help: help::Help,
    library: Option<library::LibraryView>,
    growth: Option<growth_window::GrowthView>,
    decide: Option<decide_window::DecideForm>,
    variants: Option<variant_window::VariantForm>,
    organize: Option<organize_window::Organize>,
    overview: Option<project_dashboard::Overview>,
    alarms: alarms::Alarms,
    title_form: Option<title_window::Form>,
    collab: Option<collab::Panel>,
    knowledge: Option<knowledge::Panel>,
    project: Option<project::Panel>,
    /// 各自独立的分支窗口，可以同时开几个。
    branch_views: Vec<extra_view::ExtraView>,
    /// 主画布右边的第二个视图。
    split_view: Option<extra_view::ExtraView>,
    compare_reader: Option<project::Reader>,
    link_check: Option<link_check::Window>,
    compare: Option<compare_window::CompareForm>,
    todos: Option<todo_window::TodoView>,
    /// 这一帧要打开待办窗口；真表示先看月历。
    open_todo: Option<bool>,
    trail: organize_window::Trail,
    growth_export: growth_window::GrowthExport,
    open_library: Option<library::Purpose>,
    tutorial: tutorial::Tutorial,
    /// 等着照做的窗口摆法。
    tile: Option<String>,
    /// 文件打开后要跳到的主题。
    after_open: Option<(PathBuf, String)>,
    updates: Option<system_setup::UpdateCheck>,
    /// 自动检查发现的新版本：版本号和下载页。
    new_version: Option<(String, String)>,
    /// 下一帧要写进系统剪贴板的文字。
    copy_text: Option<String>,
    /// 下一帧要交给系统浏览器的网址。
    open_url: Option<String>,
    /// 交给别的程序打开的临时副本，关窗口时清掉。
    temp_files: temp_files::TempFiles,
    /// 上次复制主题时写进系统剪贴板的文字，用来认出「还是自己复制的」。
    copied_text: Option<String>,
    /// 查询类命令的结果（标题，按行展开的内容）。
    result_view: Option<(String, Vec<(usize, String)>)>,
}

impl Default for App {
    fn default() -> Self {
        Self::new(Session::blank(), Box::new(SystemDialogs))
    }
}

/// 底色上看得清的字色。
fn readable_on(c: mm_layout::Color) -> egui::Color32 {
    let light = u32::from(c.r) * 299 + u32::from(c.g) * 587 + u32::from(c.b) * 114;
    match light > 140_000 {
        true => egui::Color32::from_gray(25),
        false => egui::Color32::from_gray(245),
    }
}

impl App {
    pub fn new(session: Session, dialogs: Box<dyn Dialogs>) -> Self {
        let zoom = session.zoom();
        Self {
            tabs: Vec::new(),
            reading_positions: Default::default(),
            session,
            dialogs,
            sheet: 0,
            view: View {
                zoom,
                ..Default::default()
            },
            selected: None,
            multiple: Default::default(),
            relationships: Vec::new(),
            canvas_focus: None,
            outline_range: None,
            summary_drag: None,
            summary_edge_drag: None,
            relationship_draft: None,
            editing: None,
            toolbar_reclicked: false,
            note_draft: None,
            layout: None,
            viewport_index: Default::default(),
            dimensions: None,
            layout_stamp: None,
            layout_day: None,
            epoch: 0,
            bookmark_cache: Default::default(),
            frames: 0,
            reveal: None,
            center_root: true,
            preview: None,
            preview_texture: None,
            show_home: false,
            home_tab: home::HomeTab::New,
            covers: Default::default(),
            home_query: String::new(),
            recent_query: String::new(),
            recent_grid: false,
            show_recent: false,
            show_windows: false,
            default_language: "zh-CN",
            show_preferences: false,
            preference_query: String::new(),
            key_page: String::new(),
            key_query: String::new(),
            show_keys: false,
            about: None,
            status: None,
            pending: None,
            rename: None,
            search: None,
            focus_branch: None,
            highlight: None,
            filtering: Default::default(),
            times: Default::default(),
            counts: None,
            maximized: false,
            pending_maximized: None,
            full_screen: false,
            pending_minimize: false,
            pending_front: false,
            pending_full_screen: None,
            native_menu: false,
            typing: false,
            blank_click: None,
            drag: None,
            zone_selected: None,
            boundary_selected: None,
            zone_tool: false,
            canvas_area: egui::Rect::NOTHING,
            close_window: false,
            quit: false,
            agent: None,
            images: Default::default(),
            art: Default::default(),
            preview_worker: Default::default(),
            images_epoch: 0,
            pitch_since: None,
            spelling: Default::default(),
            recording: None,
            quick: Default::default(),
            quick_hotkey: None,
            quick_hotkey_failed: false,
            quick_pressed: None,
            form: None,
            link_from: None,
            local_versions: None,
            version_diff: None,
            show_review: false,
            review: None,
            copy_image: None,
            tool: None,
            asked_password: None,
            gantt: None,
            kanban: None,
            page_fetch: None,
            guard: Default::default(),
            markdown: None,
            damaged: None,
            space: None,
            help: Default::default(),
            library: None,
            growth: None,
            decide: None,
            variants: None,
            organize: None,
            overview: None,
            alarms: Default::default(),
            title_form: None,
            collab: None,
            knowledge: None,
            project: None,
            branch_views: Vec::new(),
            split_view: None,
            compare_reader: None,
            link_check: None,
            compare: None,
            todos: None,
            open_todo: None,
            trail: Default::default(),
            growth_export: Default::default(),
            open_library: None,
            tutorial: Default::default(),
            tile: None,
            after_open: None,
            updates: None,
            new_version: None,
            copy_text: None,
            open_url: None,
            temp_files: Default::default(),
            copied_text: None,
            result_view: None,
        }
    }

    /// 仅由桌面入口指定偏好路径，测试和独立命令默认只改内存。
    pub fn load_preferences(&mut self, path: PathBuf) {
        let _language = self.language_scope();
        match self.session.load_or_reset_preferences(path) {
            Err(error) => {
                self.status = Some(message("读取偏好设置失败：{error}", &[&error]));
            }
            Ok(damaged) => {
                self.view.set_zoom(self.session.zoom(), None);
                if let Some(kept) = damaged {
                    self.status = Some(message(
                        "设置文件损坏，已恢复默认设置。原文件留在 {}",
                        &[&kept.display()],
                    ));
                }
            }
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// 启动时在后台清掉以前崩溃留下的临时副本。
    pub fn sweep_old_copies() {
        std::thread::spawn(|| temp_files::TempFiles::default().sweep());
    }

    /// 窗口确定要关了：清掉交给别的程序打开过的临时副本。
    pub fn clean_copies(&mut self) {
        self.temp_files.clean();
    }

    fn select_one(&mut self, id: Option<String>) {
        self.multiple.clear();
        self.summary_drag = None;
        self.summary_edge_drag = None;
        self.relationship_draft = None;
        self.relationships.clear();
        self.boundary_selected = None;
        self.canvas_focus = None;
        self.outline_range = None;
        self.toolbar_reclicked = false;
        self.selected = id;
    }
    pub fn selection_count(&self) -> usize {
        if self.multiple.is_empty() {
            usize::from(self.selected.is_some())
        } else {
            self.multiple.len()
        }
    }
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn select(&mut self, id: Option<&str>) {
        self.select_one(id.map(str::to_string));
    }

    pub fn sheet(&self) -> usize {
        self.sheet
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// 格式面板是否展开。
    pub fn panel_open(&self) -> bool {
        self.session.view().format_panel.is_some()
    }

    /// 光标是否在输入框里（编辑标题、查找、重命名）。系统菜单据此让出
    /// 撤销、删除这类键，交给输入框自己处理。
    pub fn is_typing(&self) -> bool {
        self.typing
    }

    /// 外壳已经把菜单挂到系统菜单栏上，窗口里不再画菜单栏。
    pub fn use_native_menu(&mut self, on: bool) {
        self.native_menu = on;
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// 画布图片纹理当前占用的字节数（性能检查用）。
    pub fn image_texture_bytes(&self) -> usize {
        self.images.texture_bytes()
    }

    /// 当前导图小地图在窗口中的范围。
    pub fn overview_rect(&self) -> Option<egui::Rect> {
        if self.session.view().zen.is_some()
            || !self.session.view().overview
            || self.session.view().outliner
        {
            return None;
        }
        overview::Overview::new(self.canvas_area, self.layout()?.bounds, self.view).map(|o| o.frame)
    }

    pub fn layout(&self) -> Option<&SheetLayout> {
        self.layout.as_ref()
    }

    /// 主题上一帧画在窗口的什么位置。不在当前画布或被折叠时返回 `None`。
    pub fn topic_screen_rect(&self, id: &str) -> Option<egui::Rect> {
        let key = self.session.doc().find(id)?;
        let node = self
            .layout
            .as_ref()?
            .nodes
            .iter()
            .find(|n| n.topic == key)?;
        Some(self.view.to_screen(self.canvas_area.center(), node.rect))
    }

    /// 选中概要的两个画布拖动手柄（起点、终点）在窗口里的位置。
    /// 不是概要主题、或它的子主题不在布局里时返回 `None`。
    pub fn summary_handle_screen_rects(&self, id: &str) -> Option<(egui::Rect, egui::Rect)> {
        let key = self.session.doc().find(id)?;
        let layout = self.layout.as_ref()?;
        let (_, _, start, end) = self.session.doc().summary_range(key).ok()?;
        let geometry = canvas::summary_geometry(self.session.doc(), layout, key, start, end)?;
        let center = self.canvas_area.center();
        let to =
            |(x, y): (f32, f32)| center + self.view.pan + egui::Vec2::new(x, y) * self.view.zoom;
        let size = egui::Vec2::splat(canvas::SUMMARY_HANDLE_RADIUS * self.view.zoom * 2.0);
        Some((
            egui::Rect::from_center_size(to(geometry.start_point()), size),
            egui::Rect::from_center_size(to(geometry.end_point()), size),
        ))
    }

    /// 窗口标题：文件名，有未保存的修改时前面加圆点。
    pub fn window_title(&self) -> String {
        let _language = self.language_scope();
        let name = self
            .session
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("未命名").into());
        let dirty = if self.session.is_dirty() { "● " } else { "" };
        format!("{dirty}{name}")
    }

    /// 界面要求退出时为真。外壳看到后关闭窗口。
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// 用户点了窗口的关闭按钮。返回 `true` 表示可以直接关。
    pub fn request_quit(&mut self) -> bool {
        let _language = self.language_scope();
        self.perform(Action::Quit);
        self.quit
    }

    /// 执行一条引擎命令。失败时把原因显示在状态栏，不弹窗打断。
    fn run(&mut self, id: &str, args: Value) -> Option<Value> {
        let args: Args = match args {
            Value::Object(map) => map,
            _ => Args::new(),
        };
        match self.run_window(id, &args) {
            Ok(value) => {
                self.status = None;
                if let Some(ask) = style_prefs::Ask::from_result(&value, self.sheet) {
                    self.tool = Some(file_tools::Tool::OwnStyles(ask));
                }
                Some(value)
            }
            Err(error) => {
                self.status = Some(i18n::explain(&error.to_string()));
                None
            }
        }
    }

    /// 窗口和连接到窗口的 Agent 用同一条路径处理依赖当前画布的命令。
    fn run_window(&mut self, id: &str, args: &Args) -> Result<Value, mm_session::CommandError> {
        if self.quit || self.close_window {
            return Err(mm_session::CommandError::BadArgs(tr("窗口正在退出").into()));
        }
        if matches!(id, "file.open" | "file.new" | "file.closeWindow") {
            self.remember_view();
        } else if id == "file.clearRecent" {
            self.reading_positions.clear();
        }
        if matches!(id, "pitch.present" | "pitch.presentWindowed") {
            let mut args = args.clone();
            args.entry("sheet").or_insert(json!(self.sheet));
            return self.session.run(id, &args);
        }
        if matches!(id, "rel.editTitle" | "rel.resetPoints") {
            let mut args = args.clone();
            args.entry("sheet").or_insert(json!(self.sheet));
            return self.session.run(id, &args);
        }
        if id == "app.openQuickEntry" {
            let result = self.session.run(id, args)?;
            let open = result["open"] == true;
            self.show_quick(open, result["draft"].as_str().unwrap_or_default());
            return Ok(result);
        }
        if id == "pref.reset" {
            let login = self.session.setting_changed("pref.quickEntryAtLogin")
                && (args.get("setting").and_then(Value::as_str) == Some("pref.quickEntryAtLogin")
                    || (args.get("setting").is_none()
                        && args.get("all") == Some(&Value::Bool(true))));
            if login {
                self.dialogs.start_at_login(false)?;
            }
            return match self.session.run(id, args) {
                Ok(value) => {
                    if value["reset"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|id| id == "pref.floatingToolbar"))
                    {
                        self.toolbar_reclicked = false;
                    }
                    Ok(value)
                }
                Err(e) => {
                    if login {
                        self.dialogs.start_at_login(true)?;
                    }
                    Err(e)
                }
            };
        }
        if id == "pref.quickEntryAtLogin" {
            let result = self.session.run(id, args)?;
            let on = result["enabled"] == true;
            if let Err(e) = self.dialogs.start_at_login(on) {
                // 系统那边没设成，开关也要拨回去，不能显示成已经打开。
                let mut back = Args::new();
                back.insert("enabled".into(), json!(!on));
                self.session.run(id, &back)?;
                return Err(e.into());
            }
            return Ok(result);
        }
        if id == "image.preview" {
            return self.preview_image(args);
        }
        if id == "pref.floatingToolbar" {
            let result = self.session.run(id, args)?;
            self.toolbar_reclicked = false;
            return Ok(result);
        }
        if id == "topic.floatingToolbar" {
            if let Access::ReadOnly(reason) = self.session.access() {
                return Err(mm_session::CommandError::ReadOnly(reason.clone()));
            }
            if self.editing.is_some()
                || self.rename.is_some()
                || self.note_draft.is_some()
                || self.pending.is_some()
            {
                return Err(mm_session::CommandError::BadArgs(
                    tr("当前有编辑、重命名、笔记草稿或待处理操作，请先完成").into(),
                ));
            }

            let result = self.session.run(id, args)?;

            let topic = result
                .get("topic")
                .and_then(|v| v.as_str())
                .ok_or_else(|| mm_session::CommandError::BadArgs(tr("缺少 topic 字段").into()))?
                .to_owned();

            let action = result
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or_else(|| mm_session::CommandError::BadArgs(tr("缺少 action 字段").into()))?;

            // 切换到结果 sheet 并选中主题
            if let Some(idx) = result.get("sheetIndex").and_then(|v| v.as_u64()) {
                self.switch_sheet(idx as usize);
            }
            if self.selected() != Some(topic.as_str()) || self.selection_count() != 1 {
                self.select_one(Some(topic.clone()));
                self.reveal = Some(topic.clone());
            }

            // 笔记动作：设置草稿
            if action == "note" {
                let text = result
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned();
                self.note_draft = Some((topic, text, true));
            }

            return Ok(result);
        }

        if id == "file.closeWindow" {
            return self.close_current(args);
        }
        if matches!(id, "file.reopenClosed" | "file.openUrl") {
            if self.pending.is_some() || self.is_editing() || self.rename.is_some() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            return self.change_tab(id, args);
        }
        if id == "file.reveal" {
            let result = self.session.run(id, args)?;
            if let Some(path) = result["path"].as_str() {
                self.dialogs.reveal(std::path::Path::new(path))?;
            }
            return Ok(result);
        }
        if id == "file.closeFile" {
            if self.pending.is_some() || self.is_editing() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            if !args.contains_key("discardChanges") {
                self.auto_save_now();
            }
            let old = self.session.tab_index();
            let result = self.session.run(id, args)?;
            if result["needsConfirmation"] == true {
                // 和关闭标签页一样，先问要不要保存。
                self.pending = Some(Pending::CloseTab);
            } else if result["tabClosed"] == true {
                self.after_close(old);
            } else {
                self.document_replaced();
            }
            return Ok(result);
        }
        if id == "app.closeAllWindows" {
            if self.pending.is_some() || self.is_editing() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            let result = self.session.run(id, args)?;
            if result["needsConfirmation"] == true {
                let dirty = result["dirtyTabs"].as_u64().unwrap_or(0);
                self.status = Some(message(
                    "有 {dirty} 个标签页还没保存，请先保存或逐个关闭",
                    &[&dirty],
                ));
            } else {
                self.tabs = vec![TabUi::default()];
                self.document_replaced();
            }
            return Ok(result);
        }
        if id == "window.tabMenu" {
            if self.is_editing() || self.pending.is_some() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            let before = self.session.tab_index();
            let result = self.session.run(id, args)?;
            // 关掉了别的标签页：留下的只有当前这一页，界面状态按新的标签页数重排。
            let count = self.session.tabs().count();
            let current = self.session.tab_index();
            let mut kept: Vec<TabUi> = (0..count).map(|_| TabUi::default()).collect();
            if before != current
                && let Some(slot) = kept.get_mut(current)
            {
                slot.center_root = true;
            }
            self.tabs = kept;
            return Ok(result);
        }
        if matches!(
            id,
            "file.newTab" | "window.nextTab" | "window.prevTab" | "window.list" | "window.switch"
        ) || (id == "file.localHistory"
            && args.get("action").and_then(Value::as_str) == Some("copy"))
        {
            if id != "file.newTab" && self.is_typing() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束输入").into()));
            }
            if self.editing.is_some() || self.rename.is_some() || self.pending.is_some() {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束编辑或处理对话框").into(),
                ));
            }
            let result = self.change_tab(id, args)?;
            if id == "window.list" {
                self.show_windows = !args.contains_key("activateIndex");
            }
            return Ok(result);
        }
        if matches!(id, "bookmark.setHome" | "bookmark.goHome") {
            if self.is_editing() || self.rename.is_some() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            let mut current = args.clone();
            current.entry("sheet").or_insert(json!(self.sheet));
            if id == "bookmark.setHome"
                && current.get("clear") != Some(&Value::Bool(true))
                && ["panX", "panY", "zoom"]
                    .iter()
                    .all(|k| !args.contains_key(*k))
                && (current["sheet"] == self.sheet
                    || self
                        .session
                        .doc()
                        .sheets()
                        .get(self.sheet)
                        .is_some_and(|s| current["sheet"] == s.id))
            {
                current.insert("panX".into(), json!(self.view.pan.x));
                current.insert("panY".into(), json!(self.view.pan.y));
                current.insert("zoom".into(), json!(self.view.zoom));
            }
            let result = self.session.run(id, &current)?;
            if id == "bookmark.goHome"
                && let Some(index) = result["sheetIndex"].as_u64()
                && let Some((x, y, zoom)) = self.session.home_view(index as usize)
            {
                self.leave_branch();
                self.switch_sheet(index as usize);
                self.center_root = false;
                self.reveal = None;
                self.view = View {
                    pan: egui::vec2(x, y),
                    zoom,
                    ..Default::default()
                };
                self.session.sync_zoom(zoom);
            }
            return Ok(result);
        }
        if id == "view.focusBranch" {
            if self.is_editing() || self.rename.is_some() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            let result = self.session.run(id, args)?;
            if let Some(index) = result["sheetIndex"].as_u64() {
                self.switch_sheet(index as usize);
            }
            self.focus_result(&result);
            return Ok(result);
        }
        if id == "view.showBranchOnly" {
            self.leave_branch();
            if self.editing.is_some() || self.rename.is_some() {
                return Err(mm_session::CommandError::BadArgs(tr("请先结束编辑").into()));
            }
            let result = self.session.run(id, args)?;
            self.drag = None;
            self.reveal = None;
            if let Some(idx) = result.get("sheetIndex").and_then(|v| v.as_u64()) {
                self.switch_sheet(idx as usize);
            }
            if let Some(t) = result.get("topic").and_then(|v| v.as_str()) {
                self.select_one(Some(t.to_string()));
            } else {
                self.select_one(None);
            }
            self.layout_stamp = None;
            self.center_root = true;
            self.view.pan = egui::Vec2::ZERO;
            return Ok(result);
        }
        if id == "home.openFolder" {
            let result = self.session.run(id, args)?;
            let path = result["path"].as_str().ok_or_else(|| {
                mm_session::CommandError::BadArgs(tr("返回缺少 path 字段").into())
            })?;
            self.dialogs.reveal(std::path::Path::new(path))?;
            self.show_recent = false;
            return Ok(result);
        }
        if id == "home.search" {
            let result = self.session.run(id, args)?;
            self.show_home = false;
            self.show_recent = true;
            self.recent_query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            return Ok(result);
        }
        if id == "home.recent" {
            let result = self.session.run(id, args)?;
            self.show_home = false;
            self.show_recent = true;
            self.recent_grid = result.get("grid").and_then(Value::as_bool).unwrap_or(false);
            return Ok(result);
        }
        if id == "file.openHome" {
            let result = self.session.run(id, args)?;
            self.show_recent = false;
            self.show_home = true;
            return Ok(result);
        }

        if id == "app.preferences" {
            let result = self.session.run(id, args)?;
            self.preference_query.clear();
            self.show_preferences = true;
            return Ok(result);
        }
        if id == "tools.keyAssist" {
            let result = self.session.run(id, args)?;
            self.show_keys = true;
            self.key_page = result["page"].as_str().unwrap_or("导图").into();
            self.key_query = result["query"].as_str().unwrap_or_default().into();
            return Ok(result);
        }
        if matches!(id, "app.hide" | "app.hideOthers" | "app.showAll") {
            use mm_platform::Visibility;
            let mut result = self.session.run(id, args)?;
            let action = match id {
                "app.hide" => Visibility::Hide(result["hidden"] == true),
                "app.hideOthers" => Visibility::Others(result["othersHidden"] == true),
                _ => Visibility::ShowAll,
            };
            result["applied"] = json!(self.dialogs.visibility(action));
            return Ok(result);
        }
        if id == "app.about" {
            let result = self.session.run(id, args)?;
            self.about = Some(result.clone());
            return Ok(result);
        }
        if id == "app.quit" {
            let mut value = self.session.run(id, args)?;
            if self.editing.is_some() || self.rename.is_some() || self.pending.is_some() {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束编辑或处理对话框").into(),
                ));
            }
            self.refuse_while_recording()?;
            self.confirm_quit_from(0);
            value["quitRequested"] = json!(self.quit);
            return Ok(value);
        }
        if id == "window.zoom" {
            self.session.sync_maximized(self.maximized);
            let result = self.session.run(id, args)?;
            self.maximized = self.session.view().maximized;
            self.pending_maximized = Some(self.maximized);
            return Ok(result);
        }
        if id == "window.bringAllFront" {
            let v = self.session.run(id, args)?;
            self.pending_minimize = false;
            self.pending_front = true;
            return Ok(v);
        }

        if matches!(id, "window.minimize" | "window.minimizeAll") {
            let value = self.session.run(id, args)?;
            self.pending_minimize = self.session.view().minimized;
            self.pending_front = false;
            return Ok(value);
        }
        if id == "zen.toggle" {
            self.session.sync_full_screen(self.full_screen);
            let value = self.session.run(id, args)?;
            let new_full = self.session.view().full_screen;
            if new_full != self.full_screen {
                self.pending_full_screen = Some(new_full);
                self.full_screen = new_full;
            }
            return Ok(value);
        }
        if id == "view.fullScreen" {
            self.session.sync_full_screen(self.full_screen);
            let value = self.session.run(id, args)?;
            self.full_screen = self.session.view().full_screen;
            self.pending_full_screen = Some(self.full_screen);
            return Ok(value);
        }

        if id == "view.fitMap" {
            if self.session.view().outliner {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先切回导图视图再适应画布").into(),
                ));
            }
            if args.keys().any(|k| k != "topic") {
                return Err(mm_session::CommandError::BadArgs(
                    tr("连接窗口时仅可指定分支主题").into(),
                ));
            }
            let layout = self
                .layout
                .as_ref()
                .filter(|_| {
                    self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                        revision == self.session.doc().revision() && sheet == self.sheet
                    })
                })
                .ok_or_else(|| {
                    mm_session::CommandError::BadArgs(tr("画布布局尚未更新，请稍后重试").into())
                })?;
            let bounds = match args.get("topic") {
                None => layout.bounds,
                Some(topic) => topic
                    .as_str()
                    .and_then(|id| self.session.doc().find(id))
                    .and_then(|key| layout.branch_bounds(self.session.doc(), key))
                    .ok_or_else(|| {
                        mm_session::CommandError::BadArgs(tr("分支在当前画布不可见").into())
                    })?,
            };
            return self.fit_map(bounds, self.canvas_area);
        }
        if matches!(
            id,
            "view.zoomIn" | "view.zoomOut" | "view.zoomScale" | "view.actualSize" | "doc.stats"
        ) {
            self.session.sync_zoom(self.view.zoom);
            let result = self.session.run(id, args)?;
            if id != "doc.stats"
                && let Some(zoom) = result["zoom"].as_f64()
            {
                self.view.fit_requested = false;
                self.view.set_zoom(zoom as f32, None);
            }
            return Ok(result);
        }
        if matches!(
            id,
            "view.mindMap" | "view.switchMapOutliner" | "view.outliner"
        ) {
            self.session.sync_zoom(self.view.zoom);
            let result = self.session.run(id, args)?;
            if let Some(id) = self.selected.clone() {
                self.center_root = false;
                self.reveal = Some(id);
            }
            return Ok(result);
        }
        if matches!(
            id,
            "outline.moveToEnd" | "edit.moveCaretStart" | "edit.moveCaretEnd"
        ) {
            if id == "outline.moveToEnd" {
                if !self.session.view().outliner
                    || !matches!(self.session.access(), Access::Editable)
                {
                    return Err(mm_session::CommandError::BadArgs(
                        tr("请打开可编辑的大纲").into(),
                    ));
                }
            } else if self.editing.is_none() {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先编辑指定标题").into(),
                ));
            }
            let mut args = args.clone();
            if let Some(edit) = &self.editing {
                if args.get("topic").and_then(Value::as_str) != Some(&edit.topic) {
                    return Err(mm_session::CommandError::BadArgs(
                        tr("请先结束当前标题编辑").into(),
                    ));
                }
                if id != "edit.moveCaretStart" {
                    args.insert("draft".into(), json!(edit.text));
                }
            } else if args.contains_key("draft") {
                return Err(mm_session::CommandError::BadArgs(
                    tr("窗口中请直接编辑标题").into(),
                ));
            }
            let result = self.session.run(id, &args)?;
            if self.editing.is_none()
                && let Some(topic) = result["topic"].as_str()
            {
                if let Some(index) = result["sheetIndex"].as_u64() {
                    self.switch_sheet(index as usize);
                }
                self.start_edit(topic, None);
                self.reveal = Some(topic.into());
            }
            if let Some(edit) = &mut self.editing {
                edit.focus = true;
                edit.caret = result["offset"].as_u64().map(|n| n as usize);
            }
            return Ok(result);
        }
        if id == "edit.lineBreak"
            && let Some(edit) = &mut self.editing
        {
            if args.get("topic").and_then(Value::as_str) != Some(edit.topic.as_str()) {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束当前标题编辑").into(),
                ));
            }
            let mut args = args.clone();
            args.insert("draft".into(), json!(edit.text));
            if !args.contains_key("start")
                && let Some(range) = &edit.selection
            {
                args.insert("start".into(), json!(range.start));
                args.entry("end").or_insert(json!(range.end));
            }
            let result = self.session.run(id, &args)?;
            if let Some(title) = result["title"].as_str() {
                edit.text = title.into();
                edit.caret = result["offset"].as_u64().map(|n| n as usize);
            }
            return Ok(result);
        }
        if id == "outline.moveToNextSameLevel" {
            if self.editing.is_some() {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束标题编辑").into(),
                ));
            }
            let result = self.session.run(id, args)?;
            if let Some(index) = result["sheetIndex"].as_u64() {
                self.switch_sheet(index as usize);
            }
            self.select_one(result["topic"].as_str().map(str::to_owned));
            self.reveal = self.selected.clone();
            self.center_root = false;
            return Ok(result);
        }
        if matches!(id, "topic.delete" | "edit.cut" | "outline.quickDelete") {
            self.guard_hidden(args)?;
        }
        if id == "edit.cut" {
            if self.is_typing()
                || self.editing.is_some()
                || self.rename.is_some()
                || self.note_draft.is_some()
            {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束文本编辑").into(),
                ));
            }
            let result = self.session.run(id, args)?;
            if let Some(next) = result["next"].as_str()
                && let Some(key) = self.session.doc().find(next)
                && self.session.doc().sheet_of(key) == Some(self.sheet)
            {
                self.select_one(Some(next.to_owned()));
                self.reveal = self.selected.clone();
            }
            return Ok(result);
        }
        if id.starts_with("select.")
            || matches!(id, "outline.multiSelectUp" | "outline.multiSelectDown")
        {
            if self.editing.is_some()
                || (id == "select.boxSelect" && (self.is_typing() || self.rename.is_some()))
            {
                return Err(mm_session::CommandError::BadArgs(
                    tr("请先结束文本编辑").into(),
                ));
            }
            let mut args = args.clone();
            if matches!(
                id,
                "select.all"
                    | "select.floating"
                    | "select.summaries"
                    | "select.relationships"
                    | "select.images"
                    | "select.callouts"
                    | "select.boxSelect"
            ) || (id == "select.matching" && !args.contains_key("branch"))
            {
                args.entry("sheet").or_insert(json!(self.sheet));
            }
            let directional = matches!(id, "select.navigate" | "select.extend");
            let result = if directional || id == "select.boxSelect" {
                if directional && !args.contains_key("topic") && !args.contains_key("sheet") {
                    self.direction_origin(id, &mut args);
                }
                if let Some(layout) = self.layout.as_ref().filter(|_| {
                    self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                        revision == self.session.doc().revision() && sheet == self.sheet
                    })
                }) {
                    mm_session::commands::navigate_with_layout(&self.session, id, &args, layout)?
                } else {
                    self.session.run(id, &args)?
                }
            } else {
                self.session.run(id, &args)?
            };
            if let Some(page) = result["sheetIndex"].as_u64() {
                self.switch_sheet(page as usize);
            }
            let ids = result["topics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str);
            self.select_one(None);
            self.multiple = ids.filter_map(|id| self.session.doc().find(id)).collect();
            // 按条件选中的可以是藏起来的，选中后会露出来；其余选择只选看得见的。
            if id != "select.matching" {
                self.drop_hidden_selection();
            }
            if id == "select.relationships" {
                self.relationships = result["relationships"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
            if self.multiple.len() == 1
                && let Some(&key) = self.multiple.iter().next()
            {
                self.select_one(self.id_of(key));
            }
            if directional {
                self.reveal = result["focus"].as_str().map(str::to_owned);
                self.canvas_focus = self
                    .reveal
                    .as_deref()
                    .and_then(|id| self.session.doc().find(id));
                self.center_root = false;
            } else if let (Some(topic), Some(focus)) = (
                args.get("topic").and_then(Value::as_str),
                result["focus"].as_str(),
            ) {
                self.outline_range = Some((topic.to_owned(), focus.to_owned()));
                self.reveal = Some(focus.to_owned());
            }
            return Ok(result);
        }
        if matches!(id, "edit.undo" | "edit.redo") {
            let active = self
                .session
                .doc()
                .sheets()
                .get(self.sheet)
                .map(|s| s.id.clone());
            let result = self.session.run(id, args)?;
            // 复制发生在中间时，撤销后同序号已是另一张画布。优先跟随原画布，
            // 副本被撤销时回到它的左邻（源画布）。
            if let Some(active) = active {
                let next = self
                    .session
                    .doc()
                    .sheets()
                    .iter()
                    .position(|s| s.id == active)
                    .unwrap_or_else(|| self.sheet.saturating_sub(1));
                self.switch_sheet(next);
            }
            self.after_history();
            return Ok(result);
        }
        if !matches!(
            id,
            "edit.goToCentral"
                | "topic.addFloating"
                | "sheet.copy"
                | "sheet.paste"
                | "sheet.duplicate"
                | "sheet.prev"
                | "sheet.next"
                | "map.topicCount"
                | "label.highlight"
                | "marker.highlight"
        ) {
            let layout = self.layout.as_ref().filter(|_| {
                self.layout_stamp.is_some_and(|(revision, sheet, _)| {
                    revision == self.session.doc().revision() && sheet == self.sheet
                })
            });
            let here = matches!(
                id,
                "structure.unbalancedRightCount" | "map.balance" | "view.filter" | "filter.save"
            ) || (id == "edit.applyToMatching" && !args.contains_key("branch"));
            if here && !args.contains_key("sheet") {
                let mut current = args.clone();
                current.insert("sheet".into(), json!(self.sheet));
                return self.session.run_with_layout(id, &current, layout);
            }
            return self.session.run_with_layout(id, args, layout);
        }
        if self.editing.is_some() {
            return Err(mm_session::CommandError::BadArgs(
                tr("请先结束标题编辑").into(),
            ));
        }
        let mut args = args.clone();
        args.entry("sheet").or_insert_with(|| json!(self.sheet));
        let result = self.session.run(id, &args)?;
        // 右键复制相邻画布时，新画布的序号可能恰好等于当前序号。先定位源，
        // 让 switch_sheet 一定能清空旧选区和高亮。
        if matches!(id, "sheet.duplicate" | "sheet.paste")
            && let Some(source) = result["sourceIndex"].as_u64()
        {
            self.sheet = source as usize;
        }
        if let Some(index) = result["sheetIndex"].as_u64() {
            self.switch_sheet(index as usize);
        }
        if id == "label.highlight" {
            self.set_highlight("label.highlight", &result);
        } else if id == "marker.highlight" {
            self.set_highlight("marker.highlight", &result);
        }
        if id == "map.topicCount" {
            self.cache_counts(&result);
        }
        if id == "edit.goToCentral" {
            self.select_one(result["rootTopic"].as_str().map(str::to_owned));
            self.view.fit_requested = false;
            self.reveal = None;
            self.center_root = true;
        }
        Ok(result)
    }

    pub(crate) fn multiple_ids(&self) -> Vec<String> {
        // 多选集合没有顺序，按文档顺序收集并把上次焦点放到末尾。
        let doc = self.session.doc();
        let mut ids = Vec::with_capacity(self.multiple.len());
        let mut focus = None;
        if let Some(page) = doc.sheets().get(self.sheet) {
            for key in doc.walk(page.root).filter(|k| self.multiple.contains(k)) {
                if Some(key) == self.canvas_focus {
                    focus = self.id_of(key);
                } else if let Some(id) = self.id_of(key) {
                    ids.push(id);
                }
            }
        }
        ids.extend(focus);
        ids
    }

    fn direction_origin(&self, id: &str, args: &mut Args) {
        if id == "select.extend" && !self.multiple.is_empty() {
            let ids = self.multiple_ids();
            if ids.is_empty() {
                args.insert("sheet".into(), json!(self.sheet));
            } else {
                args.insert("topic".into(), json!(ids));
            }
        } else if let Some(topic) = self.selected_id() {
            args.insert("topic".into(), json!(topic));
        } else {
            args.insert("sheet".into(), json!(self.sheet));
        }
    }

    fn selected_key(&self) -> Option<TopicKey> {
        let key = self.session.doc().find(self.selected.as_deref()?)?;
        self.session.doc().is_live(key).then_some(key)
    }

    /// 选中且仍然存在的主题 ID。
    fn selected_id(&self) -> Option<String> {
        self.selected_key().and_then(|key| self.id_of(key))
    }

    fn id_of(&self, key: TopicKey) -> Option<String> {
        self.session.doc().topic(key).map(|t| t.id.clone())
    }

    fn root_id(&self) -> Option<String> {
        let root = self.session.doc().sheets().get(self.sheet)?.root;
        self.id_of(self.session.branch_root(self.sheet).unwrap_or(root))
    }

    fn is_root(&self, key: TopicKey) -> bool {
        self.session
            .doc()
            .sheets()
            .iter()
            .any(|sheet| sheet.root == key)
    }

    /// 换了文档之后，界面状态回到初始。
    /// 只恢复到不关联原文件的副本，已有工作的窗口另开标签。
    pub fn restore_draft(
        &mut self,
        recovery: &mut mm_session::recovery::Recovery,
        id: &str,
    ) -> Result<(), mm_session::CommandError> {
        let _language = self.language_scope();
        if self.pending.is_some() || self.is_typing() {
            return Err(mm_session::CommandError::BadArgs(
                tr("请先结束编辑或处理对话框").into(),
            ));
        }
        if self.session.path().is_some() || self.session.is_dirty() {
            self.run_window("file.newTab", &Args::new())?;
        }
        recovery.restore(&mut self.session, id)?;
        self.document_replaced();
        self.status = Some(tr("已恢复为独立草稿，请另存到新位置").into());
        Ok(())
    }

    fn document_replaced(&mut self) {
        self.focus_branch = None;
        self.preview = None;
        self.preview_texture = None;
        self.layout_stamp = None;
        self.dimensions = None;
        self.epoch += 1;
        self.sheet = 0;
        // 换了文档（新建、打开、从模板新建）就离开主页。
        self.show_home = false;
        self.select_one(None);
        self.editing = None;
        self.search = None;
        self.rename = None;
        self.restore_reading_position(self.session.zoom());
    }

    fn reading_key(&self) -> Option<(&std::path::Path, &str, &str)> {
        let path = self.session.path()?;
        let doc = self.session.doc();
        let sheet = doc.sheets().get(self.sheet)?;
        if self.session.branch_root(self.sheet).is_some() {
            return None;
        }
        Some((path, &sheet.id, &doc.topic(sheet.root)?.id))
    }

    fn remember_view(&mut self) {
        if self.center_root
            || self.view.fit_requested
            || self.layout_stamp.is_none_or(|(rev, sheet, _)| {
                rev != self.session.doc().revision() || sheet != self.sheet
            })
        {
            return;
        }
        let Some((path, sheet, root)) = self.reading_key() else {
            return;
        };
        let entry = ReadingPosition {
            path: path.to_owned(),
            sheet_id: sheet.to_owned(),
            root_id: root.to_owned(),
            view: self.view,
        };
        self.reading_positions
            .retain(|p| p.path != entry.path || p.sheet_id != entry.sheet_id);
        self.reading_positions.push_front(entry);
        self.reading_positions.truncate(64);
    }

    fn restore_reading_position(&mut self, zoom: f32) {
        let saved = self.reading_key().and_then(|(path, sheet, root)| {
            self.reading_positions
                .iter()
                .find(|p| p.path == path && p.sheet_id == sheet && p.root_id == root)
                .map(|p| p.view)
        });
        self.reveal = None;
        self.center_root = saved.is_none();
        self.view = saved.unwrap_or(View {
            zoom,
            ..Default::default()
        });
        self.session.sync_zoom(self.view.zoom);
    }

    fn start_edit(&mut self, id: &str, replace_with: Option<&str>) {
        self.spelling.refresh(&self.session);
        let Some(key) = self.session.doc().find(id) else {
            return;
        };
        if let Access::ReadOnly(reason) = self.session.access() {
            self.status = Some(message("文件只读：{reason}", &[&i18n::explain(reason)]));
            return;
        }
        let markdown = self.session.markdown_titles();
        let current = match self.session.doc().topic(key) {
            Some(_) if markdown => self.session.title_markdown(key),
            Some(topic) => topic.title_str().to_string(),
            None => String::new(),
        };
        self.select_one(Some(id.to_string()));
        self.editing = Some(Editing {
            topic: id.to_string(),
            text: replace_with.map_or(current, str::to_string),
            focus: true,
            fresh: false,
            caret: None,
            selection: None,
            markdown,
        });
    }

    /// 结束标题编辑。标题没变就不产生撤销步骤。
    fn commit_edit(&mut self) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        let key = self.session.doc().find(&edit.topic);
        if edit.markdown {
            let unchanged = key.is_none_or(|key| self.session.title_markdown(key) == edit.text);
            if !unchanged && !(edit.fresh && edit.text.is_empty()) {
                let args = json!({ "topic": edit.topic, "markdown": edit.text });
                self.run("topic.markdown", args);
            }
            return;
        }
        let unchanged = key
            .and_then(|key| self.session.doc().topic(key))
            .is_none_or(|topic| topic.title_str() == edit.text);
        if !unchanged && !(edit.fresh && edit.text.is_empty()) {
            self.run(
                "topic.setTitle",
                json!({ "topic": edit.topic, "title": edit.text }),
            );
        }
    }

    fn cancel_edit(&mut self) {
        self.editing = None;
    }

    pub fn perform(&mut self, action: Action) {
        let _language = self.language_scope();
        if self.relationship_draft.is_some() {
            return;
        }
        if self.pending.is_some() || self.note_draft.is_some() || self.quit || self.close_window {
            return;
        }
        if matches!(
            action,
            Action::PrevTab
                | Action::NextTab
                | Action::Cut
                | Action::Copy
                | Action::Paste
                | Action::EqualWidth
                | Action::AlignLeft
                | Action::AlignCenter
                | Action::AlignRight
                | Action::AlignTop
                | Action::AlignMiddle
                | Action::DistributeV
                | Action::DistributeH
                | Action::AlignBottom
                | Action::KeepTextOnly
        ) && (self.editing.is_some() || self.rename.is_some() || self.is_typing())
        {
            return;
        }
        if !matches!(action, Action::StartEdit) {
            self.commit_edit();
        }
        match action {
            Action::PrevTab => {
                self.run("window.prevTab", json!({}));
            }
            Action::NextTab => {
                self.run("window.nextTab", json!({}));
            }
            Action::NewTab => {
                self.run("file.newTab", json!({}));
            }
            Action::ActivateTab(index) => {
                self.run("file.newTab", json!({"activateIndex":index}));
            }
            Action::CloseWindow => {
                self.run("file.closeWindow", json!({}));
            }
            Action::New => self.guarded(Pending::New),
            Action::ClearRecent => {
                self.run("file.clearRecent", json!({}));
            }
            Action::OpenHome => {
                self.run("file.openHome", json!({}));
            }
            Action::OpenRecent => {
                self.recent_query.clear();
                self.run("home.recent", json!({}));
            }
            Action::Open => self.guarded(Pending::Open(None)),
            Action::OpenPath(path) => self.guarded(Pending::Open(Some(path))),
            Action::Save => {
                self.save();
            }
            Action::SaveAll => self.save_all(),
            Action::SaveAs => {
                self.save_as();
            }
            Action::SaveAttachment => self.export_resource(
                "export.saveAttachment",
                tr("附件"),
                mm_session::commands::attachment_entry,
            ),
            Action::PreviewImage => {
                if let Some(topic) = self.selected_id() {
                    self.run("image.preview", json!({"topic":topic}));
                }
            }
            Action::SaveTopicImage => self.export_resource(
                "export.saveTopicImage",
                tr("图片"),
                mm_session::commands::topic_image_entry,
            ),
            Action::ExportPng => self.export(tr("导图.png"), "png", "export.png"),
            Action::ExportJpeg => self.export(tr("导图.jpeg"), "jpeg", "export.jpeg"),
            Action::ExportSvg => self.export(tr("导图.svg"), "svg", "file.export.svg"),
            Action::ExportMarkdown => self.export(tr("导图.md"), "md", "export.markdown"),
            Action::ExportOpml => self.export(tr("导图.opml"), "opml", "export.opml"),
            Action::RecordSteps | Action::CancelSteps => {
                if let Some(output) = self.run(
                    "edit.recordSteps",
                    json!({"discard":action==Action::CancelSteps}),
                ) {
                    if output["recording"] == true {
                        self.status =
                            Some(tr("正在录制单主题样式、标记、标签和任务状态").to_owned());
                    } else if action != Action::CancelSteps {
                        self.status = Some(message("已保存的操作步数 {}", &[&output["count"]]));
                    }
                }
            }
            Action::RunSteps | Action::RepeatStep => {
                if let Some(topic) = self.selected_id() {
                    self.run(
                        "edit.runSteps",
                        json!({"topic":topic,"last":action==Action::RepeatStep}),
                    );
                }
            }
            Action::Undo => {
                self.run("edit.undo", json!({}));
            }
            Action::Redo => {
                self.run("edit.redo", json!({}));
            }
            Action::AddFloating => {
                if !self.session.view().outliner {
                    self.add_floating(self.floating_menu_point());
                }
            }
            Action::ZoneTool => {
                self.zone_tool = !self.zone_tool;
                self.status = Some(if self.zone_tool {
                    tr("专区创建：在空白处拖出矩形").to_string()
                } else {
                    tr("已退出专区创建").to_string()
                });
            }
            Action::AddChild => self.add_child(),
            Action::AddSibling { before } => self.add_sibling(before),
            Action::AddParent => {
                if let Some(id) = self.selected_id()
                    && let Some(result) = self.run("topic.addParent", json!({ "topic": id }))
                {
                    self.edit_new(&result);
                }
            }
            Action::OpenLink => self.open_link(),
            Action::RemoveAttachment => {
                self.run("attachment.remove", json!({"topic":self.selected}));
            }
            Action::Delete => self.delete_selected(),
            Action::DeleteSingle => {
                if let Some(id) = self.selected_id()
                    && self
                        .run("edit.deleteSingleTopic", json!({ "topic": id }))
                        .is_some()
                {
                    self.select_one(None);
                }
            }
            Action::Duplicate => {
                if let Some(id) = self.selected_id()
                    && let Some(result) = self.run("edit.duplicate", json!({ "topic": id }))
                    && let Some(new_id) = result.get("id").and_then(Value::as_str)
                {
                    self.reveal = Some(new_id.to_string());
                    self.select_one(Some(new_id.to_string()));
                }
            }
            Action::ToggleFold => {
                if let Some(id) = self.selected.clone() {
                    self.run("topic.setFolded", json!({ "topic": id }));
                }
            }
            Action::ToggleFoldAll => {
                let args = match self.selected_id() {
                    Some(id) => json!({ "topic": id }),
                    None => json!({ "sheet": self.sheet }),
                };
                self.run("view.toggleFoldAll", args);
            }
            Action::Cut | Action::Copy => {
                let ids = if !self.multiple.is_empty() {
                    self.multiple_ids()
                } else if let Some(id) = self.selected_id() {
                    vec![id]
                } else {
                    return;
                };
                let text = self.copied_outline(&ids);
                let command = if matches!(action, Action::Cut) {
                    "edit.cut"
                } else {
                    "edit.copy"
                };
                if self.run(command, json!({ "topic": ids })).is_some() {
                    self.publish_copy(text);
                }
            }
            Action::Paste => {
                let clip = self.dialogs.clipboard();
                self.paste_clip(clip);
            }
            Action::AlignCenter
            | Action::EqualWidth
            | Action::AlignLeft
            | Action::PasteStyle
            | Action::AlignRight
            | Action::AlignTop
            | Action::AlignMiddle
            | Action::DistributeV
            | Action::DistributeH
            | Action::AlignBottom
            | Action::FontSizeUp
            | Action::FontSizeDown
            | Action::KeepTextOnly => {
                if let Some(command) = action.command() {
                    if !self.multiple.is_empty() {
                        self.run(command, json!({"topic":self.multiple_ids()}));
                    } else if let Some(id) = self.selected_id() {
                        self.run(command, json!({"topic":id}));
                    }
                }
            }
            Action::MoveUp
            | Action::MoveDown
            | Action::MoveLeft
            | Action::MoveRight
            | Action::Bold
            | Action::Italic
            | Action::Underline
            | Action::CopyStyle
            | Action::UpdateSameLevel
            | Action::UpdateSameType
            | Action::UpdateSubtopics
            | Action::ResetStyle => {
                if let Some(id) = self.selected_id()
                    && let Some(command) = action.command()
                {
                    self.run(command, json!({ "topic": id }));
                }
            }
            Action::EditRelationship => self.begin_relationship_edit(),
            Action::StartEdit => {
                if self.relationships.len() == 1 {
                    self.begin_relationship_edit();
                    return;
                }
                if self.editing.is_none()
                    && let Some(id) = self.selected.clone()
                {
                    self.start_edit(&id, None);
                }
            }
            Action::PreviousSheet => {
                self.run("sheet.prev", json!({}));
            }
            Action::NextSheet => {
                self.run("sheet.next", json!({}));
            }
            Action::AddSheet => {
                if self.run("sheet.add", json!({})).is_some() {
                    self.switch_sheet(self.session.doc().sheets().len().saturating_sub(1));
                }
            }
            Action::CopySheet(index) => {
                if let Some(result) = self.run("sheet.copy", json!({"sheet":index})) {
                    self.status = Some(message("已拷贝画布，共 {} 个主题", &[&result["count"]]));
                }
            }
            Action::PasteSheet(index) => {
                self.run("sheet.paste", json!({"sheet":index}));
            }
            Action::DuplicateSheet(index) => {
                self.run("sheet.duplicate", json!({"sheet":index}));
            }
            Action::RemoveSheet(index) => {
                if self
                    .run("sheet.remove", json!({ "sheet": index }))
                    .is_some()
                {
                    let last = self.session.doc().sheets().len().saturating_sub(1);
                    self.switch_sheet(self.sheet.min(last));
                }
            }
            Action::RenameSheet(index) => {
                if let Some(sheet) = self.session.doc().sheets().get(index) {
                    self.rename = Some(Rename {
                        sheet: index,
                        text: sheet.title.clone().unwrap_or_default(),
                        focus: true,
                    });
                }
            }
            Action::SwitchSheet(index) => self.switch_sheet(index),
            Action::ZoomIn => {
                self.run("view.zoomIn", json!({}));
            }
            Action::ZoomOut => {
                self.run("view.zoomOut", json!({}));
            }
            Action::ZoomReset => {
                self.run("view.actualSize", json!({}));
            }
            Action::ToolbarStyle(text) => {
                self.run(
                    "view.toolbarStyle",
                    json!({"style": if text { "iconsAndText" } else { "icons" }}),
                );
            }
            Action::ToggleAddTopicButton => {
                self.run("pref.addTopicButton", json!({}));
            }
            Action::ToggleAlwaysGuideline => {
                if self.run("pref.guideline", json!({})).is_some() {
                    self.status = Some(if self.session.always_guideline() {
                        tr("拖动主题时始终显示智能辅助线").into()
                    } else {
                        tr("智能辅助线已恢复各标签页的设置").into()
                    });
                }
            }
            Action::ToggleGuideline => {
                self.run("topic.smartGuideline", json!({}));
            }
            Action::CopyTopicPath => self.copy_topic_path(),
            Action::CopyTopicAddress => {
                if let Some(id) = self.selected_id()
                    && let Some(v) = self.run("topic.address", json!({"topic":id}))
                    && let Some(address) = v["address"].as_str()
                {
                    self.copy_text = Some(address.to_owned());
                    self.status = Some(
                        tr(if v["local"] == true {
                            "已复制图内地址"
                        } else {
                            "已复制主题地址"
                        })
                        .to_owned(),
                    );
                }
            }
            Action::PasteTopicAddress => {
                let address = if let Clip::Text(text) = self.dialogs.clipboard() {
                    text
                } else {
                    String::new()
                };
                if let Some(id) = self.selected_id() {
                    self.run("insert.topicAddress", json!({"topic":id,"address":address}));
                }
            }
            Action::AddMapBacklink => self.add_map_backlink(),
            Action::TitleAffixes => self.open_title_form(),
            Action::Workspace(id) => self.workspace(id),
            Action::FocusBranch => {
                let topic = self.selected_id().filter(|id| !self.focused_on(id));
                self.run(
                    "view.focusBranch",
                    topic.map_or_else(|| json!({}), |id| json!({"topic":id})),
                );
            }
            Action::ShowBranchOnly => {
                if self.session.branch_root(self.sheet).is_some() {
                    self.run("view.showBranchOnly", json!({}));
                } else if let Some(t) = self.selected_id() {
                    self.run("view.showBranchOnly", json!({"topic":t}));
                }
            }
            Action::ToggleOverview => {
                self.run("map.overview", json!({}));
            }
            Action::ToggleBeginner => {
                self.run("view.beginnerMode", json!({}));
            }
            Action::ToggleTabBar => {
                self.run("view.tabBar", json!({}));
            }
            Action::ToggleSheetBar => {
                self.run("view.sheetBar", json!({}));
            }
            Action::WindowList => {
                self.run("window.list", json!({}));
            }
            Action::ZoomWindow => {
                self.run("window.zoom", json!({}));
            }
            Action::BringAllFront => {
                self.run("window.bringAllFront", json!({}));
            }
            Action::MinimizeAll => {
                self.run("window.minimizeAll", json!({}));
            }
            Action::Minimize => {
                self.run("window.minimize", json!({}));
            }
            Action::PitchPresent => {
                self.run("pitch.present", json!({}));
            }
            Action::PitchWindowed => {
                self.run("pitch.presentWindowed", json!({}));
            }
            Action::ToggleZen => {
                self.run("zen.toggle", json!({}));
            }
            Action::ToggleFullScreen => {
                self.run("view.fullScreen", json!({}));
            }
            Action::ToggleStatusBar => {
                self.run("view.statusBar", json!({}));
            }
            Action::ToggleNotes => {
                self.run("view.navPanel.notes", json!({}));
            }
            Action::ToggleTags => {
                self.run("view.navPanel.markers", json!({}));
            }
            Action::ColorThemePanel => {
                self.run("view.formatPanel.colorTheme", json!({}));
            }
            Action::MarkerPanel => {
                self.run("view.markerPanel", json!({}));
            }
            Action::MapPanel => {
                self.run("view.formatPanel.map", json!({}));
            }
            Action::Outliner => {
                self.run("view.outliner", json!({}));
            }
            Action::MindMap => {
                self.run("view.mindMap", json!({}));
            }
            Action::SwitchRepresentation => {
                self.run("view.switchMapOutliner", json!({}));
            }
            Action::SelectAll => {
                self.run("select.all", json!({}));
            }
            Action::SelectDescendants => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.descendants", json!({"topic":id}));
                }
            }
            Action::SelectSiblings => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.siblings", json!({"topic":id}));
                }
            }
            Action::SelectLevel => {
                if let Some(id) = self.selected.clone() {
                    self.run("select.sameLevel", json!({"topic":id}));
                }
            }
            Action::SelectFloating => {
                self.run("select.floating", json!({}));
            }
            Action::SelectRelationships => {
                self.run("select.relationships", json!({}));
            }
            Action::SelectSummaries => {
                self.run("select.summaries", json!({}));
            }
            Action::SelectImages => {
                self.run("select.images", json!({}));
            }
            Action::SelectCallouts => {
                self.run("select.callouts", json!({}));
            }
            Action::FitScreen => {
                if self.session.view().outliner {
                    self.status = Some(tr("请先切回导图视图再适应画布").into());
                } else {
                    self.view.fit_requested = true;
                }
            }
            Action::ToggleCounts => {
                self.run("map.topicCount", json!({"enabled": self.counts.is_none()}));
            }
            Action::ToggleOutline => {
                self.run("view.navPanel.topic", json!({}));
            }
            Action::TogglePanel => {
                self.run("view.formatPanel.style", json!({}));
            }
            Action::GoToCentral => {
                self.run("edit.goToCentral", json!({}));
            }
            Action::Find => {
                self.search.get_or_insert_default().focus = true;
            }
            Action::Preferences => {
                self.run("app.preferences", json!({}));
            }
            Action::Shortcuts => self.open_shortcuts(),
            Action::MyMenus => self.open_my_menus(),
            Action::FieldNames => self.open_field_names(),
            Action::KeyAssist => {
                self.run("tools.keyAssist", json!({}));
            }
            Action::About => {
                self.run("app.about", json!({}));
            }
            Action::Quit => {
                self.run("app.quit", json!({}));
            }
            Action::Run(id) => self.invoke(id, ""),
            Action::RunWith(id, preset) => self.invoke(id, preset),
            Action::AgentReview => self.open_review(),
            Action::SetPassword => self.open_lock(),
            Action::Print => self.open_print("current"),
            Action::MapShot => self.open_shot(),
            Action::Gantt => {
                let open = !self.session.view().gantt_open;
                self.commit_edit();
                self.run(
                    "gantt.open",
                    json!({ "sheet": self.sheet, "enabled": open }),
                );
            }
            Action::FetchPreview => self.fetch_preview(),
            Action::CheckUpdates => self.check_updates(),
            Action::SearchMaps => self.open_library = Some(library::Purpose::Search),
            Action::CheckMapLinks => self.start_check(None),
            Action::EmbedBranch => self.open_embed(),
            Action::LinkMap | Action::Mentions => self.open_map_links(action == Action::LinkMap),
            Action::StartReview | Action::SpacedReview => {
                self.start_review(action == Action::SpacedReview)
            }
            Action::PlayGrowth => self.start_growth(),
            Action::Decide => self.open_decide(),
            Action::Variants => self.open_variants(),
            Action::GoBack | Action::GoForward => self.travel(action == Action::GoBack),
            Action::Bookmarks => {
                self.open_organize(organize_window::Organize::Bookmarks { renaming: None });
            }
            Action::Branches => self.open_branches(),
            Action::SplitMap => self.split_map(),
            Action::Duplicates => self.open_organize(organize_window::Organize::Duplicates {
                loose: false,
                keep: Default::default(),
                report: None,
            }),
            Action::CompareMaps => self.open_compare(),
            Action::Properties => self.open_properties(),
            Action::CropImage => self.open_crop(),
            Action::TopicTable => {
                if let Some(id) = self.selected_id() {
                    self.open_grid(&id, None);
                }
            }
            Action::RollupMarkers => {
                self.run("marker.rollup", json!({"sheet":self.sheet}));
            }
            Action::LabelBook => {
                self.commit_edit();
                self.tool = Some(file_tools::Tool::LabelBook(Box::default()));
            }
            Action::Formula => self.open_formula(),
            Action::Overview => self.open_overview(),
            Action::Reminders => {
                self.alarms.open = true;
            }
            Action::AllTodos | Action::TaskCalendar => {
                self.open_todo = Some(action == Action::TaskCalendar);
            }
            Action::Kanban => {
                let open = self.session.view().kanban.is_none();
                self.commit_edit();
                self.run("kanban.open", json!({"sheet": self.sheet, "enabled": open}));
            }
            Action::QuickNote => {
                self.run("app.openQuickEntry", json!({"enabled": true}));
            }
            Action::Record => self.start_recording(),
            Action::SpellCheck => {
                self.commit_edit();
                self.spelling.window = Some(spelling::Window::default());
            }
            Action::ColorRules => self.open_rules(),
            Action::Totals => self.tool = Some(file_tools::Tool::Totals),
            Action::StyleEditor => self.open_style_editor(),
            Action::NextPlace => self.next_place(),
            Action::FindCommand => self.open_help(help::HelpView::Finder {
                query: String::new(),
                row: 0,
            }),
            Action::Welcome => self.open_sample(),
            Action::FromXmind => self.open_help(help::HelpView::FromXmind),
            Action::ReleaseNotes => self.open_help(help::HelpView::Notes),
            Action::ReportProblem => {
                let text = self.report_text();
                self.open_help(help::HelpView::Report { text });
            }
            Action::ConnectAgents => self.open_help(help::HelpView::Agents { note: None }),
            Action::DefaultApp => self.make_default_app(),
            Action::LocalHistory => {
                self.commit_edit();
                self.version_diff = None;
                self.local_versions = self
                    .run("file.localHistory", json!({}))
                    .map(|list| (self.epoch, self.session.path().map(|p| p.to_owned()), list));
            }
        }
    }

    /// 撤销或重做之后，选中的主题可能已经不在了。
    fn after_history(&mut self) {
        if self.selected.is_some() && self.selected_key().is_none() {
            self.select_one(None);
        }
        let sheets = self.session.doc().sheets().len();
        if self.sheet >= sheets {
            self.sheet = sheets.saturating_sub(1);
            self.center_root = true;
        }
    }

    fn switch_sheet(&mut self, index: usize) {
        if index < self.session.doc().sheets().len() && index != self.sheet {
            self.leave_branch();
            self.remember_view();
            self.blank_click = None;
            self.drag = None;
            self.sheet = index;
            self.highlight = None;
            self.select_one(None);
            self.restore_reading_position(1.0);
        }
    }

    fn add_floating(&mut self, at: egui::Pos2) {
        let point = (at - self.canvas_area.center() - self.view.pan) / self.view.zoom;
        let result = self.run(
            "topic.addFloating",
            json!({"sheet":self.sheet,"x":point.x,"y":point.y}),
        );
        if let Some(value) = result {
            self.edit_new(&value);
        }
    }

    fn floating_menu_point(&self) -> egui::Pos2 {
        let center = self.canvas_area.center();
        let layout = match self.layout.as_ref() {
            Some(l) => l,
            None => return center,
        };
        let offset = 120.0 * self.view.zoom;
        let max_attempts = 48usize;
        for attempt in 0..max_attempts {
            let angle = (attempt as f32) * std::f32::consts::FRAC_PI_4;
            let radius = offset * (1 + attempt / 8) as f32;
            let candidate = egui::pos2(
                center.x + angle.cos() * radius,
                center.y + angle.sin() * radius,
            );
            let target =
                egui::Rect::from_center_size(candidate, egui::vec2(120., 60.) * self.view.zoom);
            if !self.canvas_area.contains_rect(target) {
                continue;
            }
            if !layout
                .nodes
                .iter()
                .any(|node| self.view.to_screen(center, node.rect).intersects(target))
            {
                return candidate;
            }
        }
        self.view.to_screen(center, layout.bounds).right_center() + egui::vec2(offset, 0.)
    }

    fn add_child(&mut self) {
        let Some(parent) = self.selected.clone().or_else(|| self.root_id()) else {
            return;
        };
        // 父主题折叠着的话先展开，否则新主题看不见。
        let folded = self
            .session
            .doc()
            .find(&parent)
            .and_then(|key| self.session.doc().topic(key))
            .is_some_and(|topic| topic.folded);
        if folded {
            self.run(
                "topic.setFolded",
                json!({ "topic": parent, "folded": false }),
            );
        }
        if let Some(result) = self.run("topic.addChild", json!({ "parent": parent })) {
            self.edit_new(&result);
        }
    }

    fn add_sibling(&mut self, before: bool) {
        if self.session.view().outliner && !before {
            if let Some(id) = self.selected.clone().or_else(|| self.root_id())
                && let Some(result) = self.run("outline.createTopic", json!({"topic":id}))
            {
                self.edit_new(&result);
            }
            return;
        }
        let Some(key) = self.selected_key() else {
            return self.add_child();
        };
        // 中心主题没有同级，按原版的习惯改为加子主题。
        if self.is_root(key) {
            return self.add_child();
        }
        let Some(id) = self.id_of(key) else { return };
        if let Some(result) = self.run("topic.addSibling", json!({ "topic": id, "before": before }))
        {
            self.edit_new(&result);
        }
    }

    fn edit_new(&mut self, result: &Value) {
        if let Some(id) = result.get("id").and_then(Value::as_str) {
            let id = id.to_string();
            self.note_fresh(&id);
            self.reveal = Some(id.clone());
            // 新主题带着默认标题。输入框从空开始，打字就是替换，和原版直接打字的效果一样。
            self.start_edit(&id, Some(""));
            if let Some(edit) = self.editing.as_mut() {
                edit.fresh = true;
            }
        }
    }

    fn delete_selected(&mut self) {
        let Some(key) = self.selected_key() else {
            self.delete_element();
            return;
        };
        let Some(id) = self.id_of(key) else { return };
        if self.session.view().outliner {
            if let Some(result) = self.run("outline.quickDelete", json!({"topic":id})) {
                self.select_one(result["next"].as_str().map(str::to_owned));
                self.reveal = self.selected.clone();
            }
            return;
        }
        // 删除后选中相邻的主题，方便连续操作。
        let doc = self.session.doc();
        let next = doc.topic(key).and_then(|topic| {
            let parent = topic.parent()?;
            let siblings: Vec<TopicKey> = doc
                .topic(parent)?
                .children()
                .iter()
                .copied()
                .filter(|k| self.passes_filter(*k))
                .collect();
            let at = siblings.iter().position(|k| *k == key)?;
            let neighbour = siblings
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| siblings.get(i)))
                .copied()
                .unwrap_or(parent);
            doc.topic(neighbour).map(|t| t.id.clone())
        });
        if self.run("topic.delete", json!({ "topic": id })).is_some() {
            self.select_one(next);
        }
    }

    /// 会丢掉当前文档的动作：有未保存的修改时先问。
    fn guarded(&mut self, pending: Pending) {
        self.auto_save_now();
        if self.session.is_dirty() {
            self.pending = Some(pending);
        } else {
            self.proceed(pending);
        }
    }

    fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::New => {
                if self
                    .run("file.new", json!({ "discardChanges": true }))
                    .is_some()
                {
                    self.document_replaced();
                }
            }
            Pending::Open(path) => {
                let Some(path) = path.or_else(|| self.dialogs.open()) else {
                    return;
                };
                let opened = self.run(
                    "file.open",
                    json!({ "path": path.display().to_string(), "discardChanges": true }),
                );
                self.note_damage(path, opened.is_some());
                if opened.is_some() {
                    self.document_replaced();
                    if let Access::ReadOnly(reason) = self.session.access() {
                        self.status =
                            Some(message("文件只读：{reason}", &[&i18n::explain(reason)]));
                    }
                }
            }
            Pending::Repair(path) => self.repair_open(path),
            Pending::CloseTab => {
                let old = self.session.tab_index();
                if self.session.confirm_close_tab() {
                    self.after_close(old);
                } else {
                    self.close_window = true;
                }
            }
            Pending::Quit => self.confirm_quit_from(self.session.tab_index() + 1),
        }
    }

    /// 保存。返回是否成功。
    fn save(&mut self) -> bool {
        if self.session.path().is_none() {
            return self.save_as();
        }
        let saved = self.run("file.save", json!({})).is_some();
        if saved {
            self.status = Some(tr("已保存").into());
            self.offer_auto_save();
        }
        saved
    }

    fn convert_legacy(&mut self) {
        let Some(result) = self.run("file.convertLegacy", json!({})) else {
            return;
        };
        let lost: usize = result["skipped"].as_object().map_or(0, |m| {
            m.values().filter_map(Value::as_u64).sum::<u64>() as usize
        });
        self.status = Some(match lost {
            0 => tr("已转换，原文件没有改动").into(),
            n => message("已转换，原文件没有改动；有 {n} 处内容没能带过来", &[&n]),
        });
    }

    fn save_as(&mut self) -> bool {
        let suggested = self
            .session
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| self.session.suggested_name().map(str::to_owned))
            .unwrap_or_else(|| tr("未命名.xmind").into());
        let Some(mut path) = self.dialogs.save(&suggested, "xmind") else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension("xmind");
        }
        // 系统的保存对话框已经问过是否覆盖。
        let saved = self
            .run(
                "file.saveAs",
                json!({ "path": path.display().to_string(), "overwrite": true }),
            )
            .is_some();
        if saved {
            self.status = Some(message("已保存到 {}", &[&path.display()]));
            self.offer_auto_save();
        }
        saved
    }

    fn selected_topic(&self) -> Option<&mm_model::Topic> {
        self.session.doc().topic(self.selected_key()?)
    }

    fn export_resource(
        &mut self,
        command: &str,
        kind: &str,
        entry: fn(&mm_model::Topic) -> Option<&str>,
    ) {
        let Some(name) = self.selected_topic().and_then(entry) else {
            self.status = Some(message("请先选择带包内{kind}的主题", &[&kind]));
            return;
        };
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .filter(|ext| {
                !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .unwrap_or("bin")
            .to_owned();
        let Some(path) = self.dialogs.save(&format!("{kind}.{ext}"), &ext) else {
            return;
        };
        if self
            .run(
                command,
                json!({"topic":self.selected,"path":path.display().to_string(),"overwrite":true}),
            )
            .is_some()
        {
            self.status = Some(message("已另存到 {}", &[&path.display()]));
        }
    }

    fn export(&mut self, suggested: &str, extension: &str, command: &str) {
        let Some(path) = self.dialogs.save(suggested, extension) else {
            return;
        };
        let done = self.run(
            command,
            json!({ "path": path.display().to_string(), "sheet": self.sheet, "overwrite": true }),
        );
        if let Some(result) = done {
            let mut message = message("已导出到 {}", &[&path.display()]);
            if result["skippedTopics"].as_u64().unwrap_or(0) > 0
                || result["skippedImages"].as_u64().unwrap_or(0) > 0
                || result["skippedRelationships"].as_u64().unwrap_or(0) > 0
                || !result["unsupportedStructure"].is_null()
            {
                message.push_str(tr("（部分主题、图片、联系线或结构无法完整绘制）"));
            }
            if let Some(percent) = result["shrunkToPercent"].as_u64() {
                message.push_str(&i18n::message(
                    "（图太大，已缩小到 {percent}%。要看清细节请导出 PDF 或 SVG）",
                    &[&percent],
                ));
            }
            self.status = Some(message);
        }
    }

    fn refresh_layout(&mut self, ctx: &egui::Context) {
        self.refresh_filter();
        let shown = self.session.hiding(self.sheet);
        let doc = self.session.doc();
        let large = doc.live_count() >= 256;
        // 独立字体引擎同步量字，无需按帧重复预热。屏幕密度或字体变化时重新量。
        if large != self.dimensions.is_some()
            || self.dimensions.as_ref().is_some_and(|d| !d.matches(ctx))
        {
            self.dimensions = large.then(|| measure::Dimensions::new(ctx));
            self.layout_stamp = None;
        }
        let day = mm_layout::rules::has_rules(doc, self.sheet).then(mm_layout::dates::today);
        if day != self.layout_day {
            self.layout_day = day;
            self.layout_stamp = None;
        }
        let warmup = if large { 0 } else { self.frames.min(8) };
        let stamp = (doc.revision(), self.sheet, self.epoch + warmup * 1_000_003);
        if self.layout_stamp == Some(stamp) && self.layout.is_some() {
            return;
        }
        let shown = search::preview(self, shown);
        let direct = measure::EguiMeasurer::new(ctx);
        let measurer: &dyn mm_layout::TextMeasurer = match &self.dimensions {
            Some(m) => m,
            None => &direct,
        };
        let t = std::time::Instant::now();
        if large
            && let Some((revision, sheet, epoch)) = self.layout_stamp
            // 过滤集合变动已经清掉 layout_stamp。集合没变时，改标题
            // 可以增量排版，移动分支仍需按过滤结果完整重建。
            && (shown.is_none() || doc.single_title_since(revision).is_some())
            && sheet == self.sheet
            && epoch == stamp.2
            && let Some(layout) = self.layout.as_mut()
            && let Some(changed) = layout.refresh_edit(doc, sheet, revision, measurer)
        {
            if !changed {
                self.layout_stamp = Some(stamp);
                return;
            }
        } else {
            self.layout = layout_only(
                doc,
                self.sheet,
                self.session.branch_root(self.sheet),
                measurer,
                &Metrics::default(),
                self.layout.take(),
                shown.as_deref().map(|s| Only {
                    kept: &s.kept,
                    open: &s.open,
                }),
            );
        }
        let l = t.elapsed();
        let previous_hidden = self.viewport_index.hidden_topics;
        self.viewport_index = self
            .layout
            .as_ref()
            .map(viewport_index::ViewportIndex::build)
            .unwrap_or_default();
        if let Some(layout) = &self.layout {
            self.viewport_index
                .note_folded_table(layout, self.session.doc());
        }
        // 状态栏先于本帧排版绘制，折叠变化后刷新它的可见数和总数。
        if self.viewport_index.hidden_topics != previous_hidden {
            ctx.request_repaint();
        }
        if std::env::var_os("RAMO_PROFILE").is_some() {
            eprintln!(
                "布局替换 {:?} 索引 {:?} 字形缓存 {}",
                l,
                t.elapsed() - l,
                ctx.fonts(|f| f.num_galleys_in_cache())
            );
        }
        self.layout_stamp = Some(stamp);
    }

    /// 画出整个界面并处理输入。每帧调用一次。
    /// 让 AI Agent 能通过这个通道控制窗口。
    pub fn attach_agent(&mut self, bridge: mm_agent::bridge::Bridge) {
        self.agent = Some(bridge);
    }

    /// 执行 Agent 发来的命令。和菜单、快捷键走的是同一个引擎，能撤销。
    pub fn run_for_agent(&mut self, id: &str, args: &Args) -> Result<Value, mm_agent::Failure> {
        let _language = self.language_scope();
        if self.pending.is_some() {
            return Err(
                mm_session::CommandError::BadArgs(tr("请等待用户处理未保存修改").into()).into(),
            );
        }
        if self.relationship_draft.is_some() {
            return Err(mm_session::CommandError::BadArgs(tr("请先结束联系编辑").into()).into());
        }
        if self.note_draft.is_some()
            && mm_session::commands::find(id).is_none_or(|c| c.effect != mm_session::Effect::Query)
        {
            return Err(mm_session::CommandError::BadArgs(tr("请先结束笔记编辑").into()).into());
        }
        use mm_session::Effect;
        if (self.editing.is_some() || self.rename.is_some())
            && mm_session::commands::find(id)
                .is_some_and(|c| matches!(c.effect, Effect::Edit | Effect::History | Effect::File))
        {
            return Err(
                mm_session::CommandError::BadArgs(tr("请等待用户结束编辑或重命名").into()).into(),
            );
        }
        self.session.check_agent(id, args)?;
        if id == "assist.selection" {
            let ids = if self.multiple.is_empty() {
                self.selected_id().into_iter().collect()
            } else {
                self.multiple_ids()
            };
            return Ok(self.session.agent_selection(&ids));
        }
        self.session.set_agent_origin(true);
        let run_res = self.run_window(id, args);
        self.session.set_agent_origin(false);
        if id == "window.tile" {
            let done = self.session.run(id, args)?;
            self.tile = done["mode"].as_str().map(str::to_owned);
            return Ok(done);
        }
        if id == "ai.agent.review" {
            self.review = None;
        }
        let result = run_res?;
        if id == "home.recent" {
            self.recent_query.clear();
        }
        let unlocked = id == "file.openEncrypted" && result.get("unlocked") == Some(&json!(true));
        if unlocked || matches!(id, "file.new" | "file.open") {
            self.document_replaced();
        }
        self.status = Some(message("AI Agent 执行了：{id}", &[&id]));
        Ok(result)
    }

    fn serve_agent(&mut self) {
        while let Some(request) = self.agent.as_ref().and_then(|bridge| bridge.try_next()) {
            self.session.agent_name(&request.client);
            let result = self.run_for_agent(&request.id, &request.args);
            request.respond(result);
        }
    }

    /// 系统可自行进出全屏。保留本帧尚未发出的请求。
    pub fn observe_full_screen(&mut self, ctx: &egui::Context) {
        self.observe_zoom(ctx);
        let reported = ctx.input(|i| i.viewport().fullscreen);
        if self.pending_full_screen.is_none()
            && let Some(actual) = reported
        {
            if self.session.view().zen.is_some() {
                return;
            }
            self.full_screen = actual;
            self.session.sync_full_screen(actual);
        }
    }

    fn observe_zoom(&mut self, ctx: &egui::Context) {
        if self.pending_maximized.is_none() {
            let vp = ctx.input(|i| i.viewport().maximized);
            if let Some(m) = vp {
                self.session.sync_maximized(m);
                self.maximized = m;
            }
        }
    }

    fn flush_zoom(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.pending_maximized.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(target));
        }
    }
    fn flush_minimize(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.pending_front) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            return;
        }

        if std::mem::take(&mut self.pending_minimize) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        } else if let Some(value) = ctx.input(|i| i.viewport().minimized) {
            self.session.sync_minimized(value);
        }
    }

    fn flush_full_screen(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.pending_full_screen.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(target));
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        theme::install(ui.ctx());
        self.observe_full_screen(ui.ctx());
        self.frames += 1;
        self.serve_agent();
        let _language = self.language_scope();
        self.apply_appearance(ui.ctx());
        self.multiple.retain(|&k| {
            self.session
                .doc()
                .topic(k)
                .is_some_and(|topic| self.session.doc().find(&topic.id) == Some(k))
        });
        let ctx = ui.ctx().clone();
        if self.sheet >= self.session.doc().sheets().len() {
            self.sheet = 0;
        }

        let link_only = ctx.input(|i| i.modifiers.alt);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            egui::Area::new(egui::Id::unique("drag_hint"))
                .order(egui::Order::Tooltip)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0., -40.))
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(tr(
                            "拖入附件时按住 Alt 或 Option 仅创建链接，移动原文件会使链接失效",
                        ));
                    });
                });
        }
        for file in ctx.input(|i| i.raw.dropped_files.clone()) {
            let path = file.path().to_path_buf();
            let is_xmind = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("xmind"));
            if is_xmind {
                self.perform(Action::OpenPath(path));
            } else if let Some(parent) = self.selected.clone().or_else(|| self.root_id()) {
                let path_text = path.display().to_string();
                if path.is_dir() {
                    self.run(
                        "import.dragFolder",
                        json!({ "parent": parent, "path": path_text }),
                    );
                } else if path.is_file() {
                    self.run(
                        "import.dragFile",
                        json!({ "parent": parent, "path": path_text, "mode": if link_only {"link"} else {"attachment"} }),
                    );
                    if link_only && self.status.is_none() {
                        self.status = Some(tr("仅创建了链接，移动原文件会使链接失效").into());
                    }
                }
            }
        }
        if self.note_draft.is_none()
            && self.markdown.is_none()
            && self.form.is_none()
            && !self.tool_open()
            && !self.help_open()
            && self.library.is_none()
            && self.open_library.is_none()
            && !self.show_home
            && !self.show_recent
            && !self.show_windows
            && !self.show_preferences
            && !self.show_keys
            && self.about.is_none()
            && self.preview_size().is_none()
            && (!ctx.embed_viewports() || self.session.view().pitch.is_none())
        {
            self.handle_shortcuts(&ctx);
        }

        // 主页和专注模式里也要看得到，不然忘了还在录。
        self.recording_bar(ui);
        if self.show_home {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| self.home_page(ui));
        } else {
            self.editor_page(ui, &ctx);
        }
        self.recent_dialog(&ctx);
        self.window_list_dialog(&ctx);
        self.preferences_dialog(&ctx);
        self.keys_dialog(&ctx);
        self.about_dialog(&ctx);
        self.note_dialog(&ctx);
        self.unsaved_dialog(&ctx);
        self.rename_dialog(&ctx);
        self.command_form(&ctx);
        self.result_window(&ctx);
        self.review_window(&ctx);
        self.versions_window(&ctx);
        self.ask_password_if_locked();
        self.tool_window(&ctx);
        self.markdown_window(&ctx);
        self.gantt_window(&ctx);
        self.kanban_window(&ctx);
        self.decide_window(&ctx);
        self.variant_window(&ctx);
        self.organize_window(&ctx);
        self.title_window(&ctx);
        self.collab_window(&ctx);
        self.knowledge_window(&ctx);
        self.project_window(&ctx);
        self.overview_window(&ctx);
        self.compare_window(&ctx);
        self.check_window(&ctx);
        self.todo_window(&ctx);
        self.show_alarms(&ctx);
        self.quick_window(&ctx);
        self.spelling_window(&ctx);
        self.receive_updates(&ctx);
        self.help_window(&ctx);
        self.tutorial_window(&ctx);
        self.place_window(&ctx);
        self.receive_growth_export();
        self.finish_jump();
        self.library_window(&ctx);
        self.guard_files(&ctx);
        self.notices(&ctx);
        self.receive_preview(&ctx);
        if let Some(image) = self.copy_image.take() {
            ctx.copy_image(image);
        }
        if let Some(text) = self.copy_text.take() {
            ctx.copy_text(text);
        }
        if let Some(url) = self.open_url.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        self.preview_worker.tick(&mut self.session, &ctx);
        self.flush_zoom(&ctx);
        self.flush_full_screen(&ctx);
        self.flush_minimize(&ctx);
        self.typing = self.typing_text(&ctx);
    }

    fn editor_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let zen = self.session.view().zen.is_some();
        if zen {
            egui::Panel::top("zen").show(ui, |ui| self.zen_bar(ui));
        } else {
            if !self.native_menu {
                egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            }
            egui::Panel::top("toolbar")
                .frame(
                    egui::Frame::new()
                        .fill(theme::of(ui).chrome)
                        .inner_margin(egui::Margin::symmetric(8, 7)),
                )
                .show(ui, |ui| self.toolbar(ui));
            if self.session.tab_bar_visible() {
                egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
            }
        }
        if let Access::ReadOnly(reason) = self.session.access() {
            let reason = reason.clone();
            egui::Panel::top("readonly").show(ui, |ui| {
                let legacy = self
                    .session
                    .run("file.legacyWarning", &Args::new())
                    .ok()
                    .and_then(|v| v["warning"].as_str().map(|text| tr(text).to_owned()));
                let convertible = legacy.is_some() && self.session.is_readable();
                let message = legacy.unwrap_or_else(|| {
                    message(
                        "只读：{reason}。可以查看和另存，不能修改。",
                        &[&i18n::explain(&reason)],
                    )
                });
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, message);
                    if convertible && ui.button(tr("转换为可编辑副本")).clicked() {
                        self.convert_legacy();
                    }
                });
            });
        }
        if !zen && (self.session.view().sheet_bar || self.session.view().status_bar) {
            egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_bar(ui));
        }
        // 隐藏状态栏时，系统菜单模式下仍须显示错误和操作结果。
        if !zen
            && self.native_menu
            && !self.session.view().status_bar
            && let Some(message) = &self.status
        {
            egui::Panel::bottom("notice").show(ui, |ui| {
                ui.label(message);
            });
        }
        if self.search.is_some() {
            egui::Panel::top("search").show(ui, |ui| self.search_bar(ui));
        }

        if !zen {
            if self.session.view().beginner_mode {
                self.beginner_bar(ui);
            }
            self.auxiliary_selection(ui);
            self.relationship_selection(ui);
            self.summary_handles(ui);
            self.collab_bar(ui);
            self.bookmark_bar(ui);
            self.branch_bar(ui);
            self.filter_bar(ui);
            if self.focus_branch.is_none() {
                self.highlight_bar(ui);
            }
            self.review_bar(ui);
        }
        self.check_growth();
        self.growth_bar(ui);
        self.refresh_layout(ctx);
        self.growth_frame(ctx);
        if !zen {
            let before = self.panel_open();
            let mut expanded = before;
            egui::Panel::show_switched(
                ui,
                &mut expanded,
                egui::Panel::right("format-rail")
                    .resizable(true)
                    .exact_size(28.0),
                egui::Panel::right("format")
                    .resizable(true)
                    .default_size(264.0)
                    .size_range(264.0..=412.0),
                |ui, _| self.format_panel(ui),
            );
            if expanded != self.panel_open() && expanded != before {
                self.set_panel_open(expanded);
            }
            if let Some(current) = self.session.view().navigation {
                egui::Panel::left("navigation")
                    .default_size(270.0)
                    .size_range(200.0..=420.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (name, title, cmd) in [
                                ("topic", tr("主题树"), "view.navPanel.topic"),
                                ("notes", tr("笔记列表"), "view.navPanel.notes"),
                                ("markers", tr("标签与标记"), "view.navPanel.markers"),
                                ("filter", tr("过滤"), "view.navPanel.filter"),
                            ] {
                                if ui.selectable_label(current == name, title).clicked() {
                                    self.run(cmd, json!({}));
                                }
                            }
                        });
                        ui.separator();
                        match self.session.view().navigation {
                            Some("topic") => self.outline(ui),
                            Some("notes") => self.notes_panel(ui),
                            Some("markers") => self.tags_panel(ui),
                            Some("filter") => self.filter_panel(ui),
                            _ => {}
                        }
                    });
            }
        }
        if !zen {
            self.compare_panel(ui);
        }
        // 画布自己铺设导图底色，大纲要使用当前主题的不透明背景。
        let frame = if self.session.view().outliner {
            egui::Frame::central_panel(ui.style()).inner_margin(12)
        } else {
            egui::Frame::NONE
        };
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if self.session.view().outliner {
                self.outliner(ui);
            } else {
                self.canvas(ui);
            }
        });

        self.pitch_window(ctx);
        self.zen_popover(ctx);
        self.zen_shortcuts(ctx);
        self.show_preview(ctx);
    }
    // Ctrl+Tab 也会让普通按钮获得焦点，只有文本输入需要让出切页键。
    fn typing_text(&self, ctx: &egui::Context) -> bool {
        if self.relationship_draft.is_some() {
            return true;
        }
        if self.note_draft.is_some() {
            return true;
        }
        if self.editing.is_some() || self.rename.is_some() {
            return true;
        }
        let focused_id = ctx.memory(|m| m.focused());
        focused_id.is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut as Shortcut, Modifiers};
        // 带修饰键的快捷键取自菜单（见 menu.rs），菜单上写的和实际按的一致。
        // macOS 上挂了系统菜单时，这些键先被系统菜单接走，到不了这里；
        // 菜单项不可用时才落到这里，结果一样。
        for (key, cmd) in [
            (Key::Enter, "edit.lineBreak"),
            (Key::ArrowLeft, "edit.moveCaretStart"),
            (Key::ArrowRight, "edit.moveCaretEnd"),
        ] {
            if let Some(edit) = &self.editing
                && ctx.input_mut(|i| i.consume_shortcut(&Shortcut::new(Modifiers::COMMAND, key)))
            {
                self.run(cmd, json!({"topic":edit.topic}));
                return;
            }
        }
        let typing = self.typing_text(ctx);
        if !typing && (self.review_keys(ctx) || self.growth_keys(ctx)) {
            return;
        }
        // 窗口框架把 ⌘V 读到的内容直接放在事件里；文件列表事件里没有，再问一次剪贴板。
        // 在文本框里打字时由文本框自己处理。
        if !typing
            && let Some(pasted) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(text) => Some(Clip::Text(text.clone())),
                    egui::Event::PasteImage(image) => Some(Clip::Image(image.clone())),
                    _ => None,
                })
            })
        {
            let clip = match self.dialogs.clipboard() {
                clip @ (Clip::Files(_) | Clip::Rich { .. }) => clip,
                _ => pasted,
            };
            self.paste_clip(clip);
            return;
        }
        if !typing
            && let Some(action) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Cut => Some(Action::Cut),
                    egui::Event::Copy => Some(Action::Copy),
                    _ => None,
                })
            })
        {
            self.perform(action);
            return;
        }
        // 用户在「自定义快捷键」里改过的键先生效，被改掉的默认键不再响应（与原版一致）。
        let (custom, _) = drag_shortcut_hooks::custom_shortcut_bindings(
            self.session.preference_value("customShortcuts"),
        );
        let menus = self.menus();
        for binding in &custom {
            if typing {
                break;
            }
            let shortcut = Shortcut::new(binding.modifiers, binding.key);
            if !ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                continue;
            }
            let entry = menus
                .iter()
                .flat_map(|m| m.entries())
                .find(|e| binding.is_for(&e.action))
                .cloned();
            match entry {
                Some(entry) if entry.enabled => self.perform(entry.action),
                Some(_) => {}
                None => match mm_session::commands::find(&binding.command) {
                    Some(spec)
                        if mm_session::tiers::classify(spec.id).0
                            == mm_session::tiers::Tier::Stable =>
                    {
                        self.invoke(spec.id, "");
                    }
                    _ => {
                        self.status =
                            Some(message("快捷键对应的命令不可用：{}", &[&binding.command]))
                    }
                },
            }
            return;
        }
        // 被改掉的默认键照样吃掉、但不执行，免得落到修饰键更少的别的快捷键上（⌥⌘T → ⌘T）。
        let mut global: Vec<(Shortcut, Action, bool)> = self
            .modifier_shortcuts()
            .into_iter()
            .map(|(shortcut, entry)| {
                let replaced = custom.iter().any(|b| b.is_for(&entry.action));
                let action = if replaced {
                    Action::Run("")
                } else {
                    entry.action
                };
                (shortcut.egui(), action, entry.while_typing)
            })
            .collect();
        // 不同键盘布局把加号上报成 Plus 或 Shift+Equals，保留自定义快捷键优先级。
        if !typing && !custom.iter().any(|b| b.command == "view.zoomIn") {
            global.insert(
                0,
                (
                    Shortcut::new(Modifiers::COMMAND, Key::Plus),
                    Action::ZoomIn,
                    false,
                ),
            );
            global.insert(
                0,
                (
                    Shortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Equals),
                    Action::ZoomIn,
                    false,
                ),
            );
        }
        // Windows 习惯用 Ctrl+Y 重做，菜单上只写 ⇧⌘Z。
        global.push((
            Shortcut::new(Modifiers::COMMAND, Key::Y),
            Action::Redo,
            false,
        ));
        for (shortcut, action, while_typing) in global {
            // 在输入框里，撤销、删除这类键交给输入框自己处理。
            if typing && !while_typing {
                // 避免 ⇧⌘- 落到允许在输入中执行的 ⌘-，触发缩小并提交标题。
                if action == Action::KeepTextOnly {
                    ctx.input_mut(|i| i.consume_shortcut(&shortcut));
                }
                continue;
            }
            // 先吃掉按键，再看要不要执行（被改掉的默认键只吃不执行）。
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) && action != Action::Run("") {
                self.perform(action);
            }
        }
        // 大纲视图里 Tab 缩进、⇧Tab 减少缩进（与原版大纲一致），不再新建子主题。
        // egui 会把 Tab 当成切换焦点，所以放在焦点检查之前，处理完把焦点还给画布。
        if !typing
            && self.pending.is_none()
            && self.session.view().outliner
            && let Some(id) = self.selected_id()
        {
            for (modifiers, command) in [
                (Modifiers::SHIFT, "outline.outdent"),
                (Modifiers::NONE, "outline.indent"),
            ] {
                if ctx.input_mut(|i| i.consume_key(modifiers, Key::Tab)) {
                    ctx.memory_mut(|m| {
                        if let Some(focused) = m.focused() {
                            m.surrender_focus(focused);
                        }
                    });
                    self.run(command, json!({ "topic": id }));
                    return;
                }
            }
        }
        if typing || ctx.egui_wants_keyboard_input() || self.pending.is_some() {
            self.space = None;
            return;
        }

        let none = Modifiers::NONE;
        let plain = [
            (
                Shortcut::new(Modifiers::SHIFT, Key::Enter),
                Action::AddSibling { before: true },
            ),
            (Shortcut::new(none, Key::Tab), Action::AddChild),
            (
                Shortcut::new(none, Key::Enter),
                Action::AddSibling { before: false },
            ),
            (Shortcut::new(none, Key::Delete), Action::Delete),
            (Shortcut::new(none, Key::Backspace), Action::Delete),
            (Shortcut::new(none, Key::F2), Action::StartEdit),
        ];
        // 空格按下先不动：按着拖鼠标是移动画布，松开时没拖过才开始编辑。
        if ctx.input_mut(|i| i.consume_key(none, Key::Space)) {
            self.space.get_or_insert(false);
        }
        if let Some(moved) = self.space
            && !ctx.input(|i| i.key_down(Key::Space))
        {
            self.space = None;
            if !moved && ctx.input(|i| i.focused) {
                self.perform(Action::StartEdit);
                return;
            }
        }
        for (shortcut, action) in plain {
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                self.perform(action);
                return;
            }
        }
        if self.session.view().outliner {
            for (key, command) in [
                (Key::ArrowUp, "outline.multiSelectUp"),
                (Key::ArrowDown, "outline.multiSelectDown"),
            ] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key)) {
                    self.outline_extend(command);
                    return;
                }
            }
        }
        for (key, direction) in [
            (Key::ArrowUp, "up"),
            (Key::ArrowDown, "down"),
            (Key::ArrowLeft, "left"),
            (Key::ArrowRight, "right"),
        ] {
            if !self.session.view().outliner
                && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key))
            {
                self.run("select.extend", json!({"direction":direction}));
                return;
            }
            if ctx.input_mut(|i| i.consume_key(none, key)) {
                if self.session.view().outliner && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                    self.outline_step(key == Key::ArrowDown);
                } else {
                    self.run("select.navigate", json!({"direction":direction}));
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(none, Key::Escape)) {
            if self.search.take().is_some() {
                self.close_search_preview();
                return;
            }
            if self.cancel_link() {
                return;
            }
            if self.focus_branch.is_some() {
                self.leave_branch();
                return;
            }
            if self.session.view().zen.is_some() {
                self.perform(Action::ToggleZen);
                return;
            }
            self.select_one(None);
        }

        // 选中主题后直接打字：开始编辑并替换原标题。
        if self.selected.is_some() {
            let typed: String = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Text(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect()
            });
            if !typed.trim().is_empty()
                && let Some(id) = self.selected.clone()
            {
                self.start_edit(&id, Some(&typed));
            }
        }
    }

    /// 窗口里的菜单栏（不用系统菜单栏时，即 Windows 等）。内容和系统菜单同源。
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let menus = self.menus();
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in &menus {
                ui.menu_button(menu.title, |ui| {
                    menu_items(ui, &menu.items, &mut chosen);
                });
            }
            if let Some(status) = &self.status {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(status).weak());
                });
            }
        });
        if let Some(action) = chosen {
            self.perform(action);
        }
    }

    fn cache_counts(&mut self, result: &Value) {
        self.counts = (result["enabled"] == true).then(|| {
            ((self.epoch, self.sheet, self.session.doc().revision()), {
                let mut label = message(
                    "{} 个主题 · {} 字 · {} 字符",
                    &[&result["topics"], &result["words"], &result["characters"]],
                );
                if result["noteCharacters"].as_u64().is_some_and(|c| c > 0) {
                    label.push_str(" · ");
                    label.push_str(&message("笔记 {} 字", &[&result["noteWords"]]));
                }
                label
            })
        });
    }

    /// 根据 session 外观设置同步 egui 主题
    fn apply_appearance(&self, ctx: &egui::Context) {
        let pref = match self
            .session
            .view()
            .zen
            .map(|_| self.session.view().zen_style)
        {
            Some("dark" | "black") => egui::ThemePreference::Dark,
            Some("light" | "white") => egui::ThemePreference::Light,
            _ => match self.session.appearance() {
                "dark" => egui::ThemePreference::Dark,
                "default" => egui::ThemePreference::Light,
                _ => egui::ThemePreference::System,
            },
        };
        let current = ctx.options(|o| o.theme_preference);
        if current != pref {
            ctx.set_theme(pref);
            ctx.request_repaint();
        }
    }

    fn sheet_bar(&mut self, ui: &mut egui::Ui) {
        let stamp = (self.epoch, self.sheet, self.session.doc().revision());
        if self
            .counts
            .as_ref()
            .is_some_and(|(stamp_before, _)| *stamp_before != stamp)
        {
            let mut args = Args::new();
            args.insert("sheet".into(), json!(self.sheet));
            match self.session.run("map.topicCount", &args) {
                Ok(result) => self.cache_counts(&result),
                Err(_) => self.counts = None,
            }
        }
        let mut chosen = None;
        let mut locate = None;
        let titles: Vec<String> = self
            .session
            .doc()
            .sheets()
            .iter()
            .map(|sheet| sheet.title.clone().unwrap_or_default())
            .collect();
        let several = titles.len() > 1;
        ui.horizontal(|ui| {
            if self.session.view().sheet_bar {
                for (index, title) in titles.iter().enumerate() {
                    let label = if title.is_empty() {
                        tr("未命名画布")
                    } else {
                        title
                    };
                    let tab = ui.selectable_label(index == self.sheet, label);
                    if tab.clicked() {
                        chosen = Some(Action::SwitchSheet(index));
                    }
                    if tab.double_clicked() {
                        chosen = Some(Action::RenameSheet(index));
                    }
                    tab.context_menu(|ui| {
                        if ui.button(tr("拷贝画布")).clicked() {
                            chosen = Some(Action::CopySheet(index));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                self.session.has_copied_sheet()
                                    && matches!(self.session.access(), Access::Editable),
                                egui::Button::new(tr("粘贴画布")),
                            )
                            .clicked()
                        {
                            chosen = Some(Action::PasteSheet(index));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                matches!(self.session.access(), Access::Editable),
                                egui::Button::new(tr("复制画布")),
                            )
                            .clicked()
                        {
                            chosen = Some(Action::DuplicateSheet(index));
                            ui.close();
                        }
                        if ui.button(tr("重命名…")).clicked() {
                            chosen = Some(Action::RenameSheet(index));
                            ui.close();
                        }
                        if ui
                            .add_enabled(several, egui::Button::new(tr("删除")))
                            .clicked()
                        {
                            chosen = Some(Action::RemoveSheet(index));
                            ui.close();
                        }
                    });
                }
                if ui.button("＋").on_hover_text(tr("新画布")).clicked() {
                    chosen = Some(Action::AddSheet);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.session.view().status_bar {
                    return;
                }
                let mut percent = (self.view.zoom * 100.0).round() as u32;
                let previous = percent;
                ui.menu_button(tr("比例"), |ui| {
                    ui.menu_button(tr("默认缩放"), |ui| {
                        let current = self.session.default_zoom();
                        for pct in Session::DEFAULT_ZOOMS {
                            if ui
                                .selectable_label(current == pct, message("默认 {pct}%", &[&pct]))
                                .clicked()
                            {
                                self.run("pref.defaultZoom", json!({"percent":pct}));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    for value in [25, 50, 80, 100, 120, 150, 200, 300, 400] {
                        if ui
                            .selectable_value(&mut percent, value, format!("{value}%"))
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
                ui.add(
                    egui::DragValue::new(&mut percent)
                        .range(10..=400)
                        .suffix("%"),
                )
                .on_hover_text(tr("拖动调整，点击输入比例"));
                if previous != percent {
                    self.run("view.zoomScale", json!({"percent":percent}));
                }
                // 用系统菜单栏时窗口里没有菜单栏，状态消息改放在这里。
                if self.native_menu
                    && let Some(status) = &self.status
                {
                    ui.label(egui::RichText::new(status).weak());
                }
                if let Some(times) = self.selected_times() {
                    ui.weak(times);
                }
                if let Some(layout) = &self.layout {
                    if self.single_visible_floating() {
                        ui.label(tr("已选附属主题 1"));
                    } else if !self.multiple.is_empty() {
                        ui.label(message("已选 {} 个主题", &[&self.multiple.len()]));
                    }
                    let label = self
                        .counts
                        .as_ref()
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| {
                            let visible = layout.nodes.len();
                            let hidden = self.viewport_index.hidden_topics;
                            if hidden > 0 && self.session.branch_root(self.sheet).is_none() {
                                message(
                                    "可见 {visible} · 本画布共 {} 个主题",
                                    &[&visible, &(visible + hidden)],
                                )
                            } else {
                                message("可见 {visible} 个主题", &[&visible])
                            }
                        });
                    if ui
                        .button(label)
                        .on_hover_text(tr("切换可见主题数和整张画布的标题统计"))
                        .clicked()
                    {
                        chosen = Some(Action::ToggleCounts);
                    }
                    if let Some(name) = &layout.unsupported_structure {
                        let table = name.starts_with("org.xmind.ui.spreadsheet")
                            || name.starts_with("org.xmind.ui.treetable")
                            || name.starts_with("org.xmind.ui.grid");
                        let (message, button) = if table {
                            (
                                tr("部分表格按分支显示，布局可能与原图不同"),
                                tr("定位到表格"),
                            )
                        } else {
                            (
                                tr("部分结构按分支显示，布局可能与原图不同"),
                                tr("定位到主题"),
                            )
                        };
                        if ui.small_button(button).clicked() {
                            locate = layout.nodes.iter().find_map(|node| {
                                let topic = self.session.doc().topic(node.topic)?;
                                (topic.structure.as_ref() == Some(name)).then(|| topic.id.clone())
                            });
                        }
                        ui.colored_label(ui.visuals().warn_fg_color, message)
                            .on_hover_text(i18n::message("暂不支持的结构 · {name}", &[&name]));
                    } else if let Some(table) = self.viewport_index.folded_table
                        && let Some(topic) = self.session.doc().topic(table)
                        && ui.small_button(tr("定位到表格")).clicked()
                    {
                        locate = Some(topic.id.clone());
                    }
                    if layout.skipped_aux > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            message("{} 个概要、标注或自由主题暂不显示", &[&layout.skipped_aux]),
                        );
                    }
                }
            });
        });
        if let Some(id) = locate {
            self.select_one(Some(id.clone()));
            self.reveal = Some(id);
        }
        if let Some(action) = chosen {
            self.perform(action);
        }
    }

    fn tags_panel(&mut self, ui: &mut egui::Ui) {
        let rows = self.session.tag_rows();
        if rows.is_empty() {
            ui.label(tr("没有标签或标记"));
        }
        let mut target = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (page, topic, kind, value) in rows {
                let category = if kind == "labels" {
                    tr("标签")
                } else {
                    tr("标记")
                };
                let label = format!(
                    "{category} · {value}　{} · {}",
                    page + 1,
                    listed_title(topic.title_str())
                );
                if ui
                    .selectable_label(self.selected.as_deref() == Some(&topic.id), label)
                    .clicked()
                {
                    target = Some((page, topic.id.clone()));
                }
            }
        });
        if let Some((page, id)) = target {
            self.commit_edit();
            self.switch_sheet(page);
            self.center_root = false;
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn edit_relationship(&mut self, ui: &mut egui::Ui) {
        let id = match self.relationships.first() {
            Some(r) => r,
            None => return,
        };
        let Some(draft) = self.relationship_draft.as_mut() else {
            return;
        };
        let label = ui.label(tr("联系文字"));
        ui.text_edit_singleline(draft)
            .labelled_by(label.id)
            .request_focus();
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.relationship_draft = None;
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) || ui.button(tr("确定修改联系")).clicked()
        {
            let args = json!({
                "sheet": self.sheet, "relationship": id, "title": draft
            });
            if self.run("rel.editTitle", args).is_some() {
                self.relationship_draft = None;
            }
        }
    }
    fn begin_relationship_edit(&mut self) {
        if let [id] = self.relationships.as_slice()
            && matches!(self.session.access(), Access::Editable)
            && let Some(item) = self.session.doc().sheets()[self.sheet]
                .extra
                .get("relationships")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().find(|v| v["id"] == id.as_str()))
        {
            self.relationship_draft = Some(item["title"].as_str().unwrap_or_default().to_owned());
        }
    }
    // 画布上能直接点选的自由主题在状态栏显示选区，避免插入时顶部面板把落点推开。
    fn relationship_selection(&mut self, ui: &mut egui::Ui) {
        if self.relationship_draft.is_some() {
            egui::Panel::top("rel_edit").show(ui, |ui| {
                ui.horizontal(|ui| self.edit_relationship(ui));
            });
            return;
        }
        if self.relationships.is_empty() {
            return;
        }
        let rel_val = self.session.doc().sheets()[self.sheet]
            .extra
            .get("relationships")
            .and_then(|v| v.as_array());
        // 构建 id→title 映射，缺标题时显示 id
        let mut map: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        if let Some(arr) = rel_val {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    let title = item
                        .get("title")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id);
                    map.insert(id, title);
                }
            }
        }
        self.relationships
            .retain(|id| map.contains_key(id.as_str()));
        let n = self.relationships.len();
        if n == 0 {
            return;
        }
        let mut clear = false;
        let mut selected_id: Option<String> = None;
        let mut edit = false;
        let mut reset = None;
        egui::Panel::top("rel_sel").show(ui, |panel_ui| {
            panel_ui.horizontal(|h| {
                if h.button(tr("取消选择")).clicked() {
                    clear = true;
                }
                h.label(message("已选联系 {}", &[&n]));
                if n == 1 && matches!(self.session.access(), Access::Editable) {
                    edit = h.button(tr("编辑联系标题")).clicked();
                    if h.button(tr("重设控制点")).clicked() {
                        reset = self.relationships.first().cloned();
                    }
                }
                egui::ScrollArea::horizontal().show(h, |sa| {
                    sa.horizontal(|row| {
                        for id in &self.relationships {
                            let title = map.get(id.as_str()).copied().unwrap_or(id);
                            let button = row.button(title);
                            if matches!(self.session.access(), Access::Editable) {
                                button.context_menu(|ui| {
                                    if ui.button(tr("重设控制点")).clicked() {
                                        reset = Some(id.clone());
                                        ui.close();
                                    }
                                    if ui.button(tr("编辑联系文字")).clicked() {
                                        selected_id = Some(id.clone());
                                        edit = true;
                                        ui.close();
                                    }
                                });
                            }
                            if button.clicked() {
                                selected_id = Some(id.clone());
                            }
                        }
                    });
                });
            });
        });
        if clear {
            self.relationships.clear();
        } else if let Some(id) = selected_id {
            self.relationships = vec![id];
        }
        if let Some(id) = reset {
            self.run("rel.resetPoints", json!({"relationship":id}));
        }
        if edit {
            self.begin_relationship_edit();
        }
    }
    fn single_visible_floating(&self) -> bool {
        self.multiple.is_empty()
            && !self.session.view().outliner
            && self.selected_topic().is_some_and(|t| {
                matches!(t.slot(),mm_model::Slot::Aux(k) if k=="detached")
                    && self.topic_screen_rect(&t.id).is_some()
            })
    }

    // 附属对象没有画布节点时仍显示可见的选区，便于在多选中定位单个对象。
    fn auxiliary_selection(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let mut objects: Vec<_> = self
            .selected_key()
            .into_iter()
            .chain(self.multiple.iter().copied())
            .filter_map(|k| doc.topic(k))
            .filter(|t| matches!(t.slot(), mm_model::Slot::Aux(_)))
            .collect();
        if objects.is_empty() || self.single_visible_floating() {
            return;
        }
        objects.sort_by_key(|t| &t.id);
        let mut chosen = None;
        let mut clear = false;
        egui::Panel::top("aux_selected").show(ui, |ui| {
            ui.horizontal(|ui| {
                clear = ui.button(tr("取消选择")).clicked();
                ui.label(message("已选附属主题 {}", &[&objects.len()]));
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    for topic in objects {
                        let title = topic.title_str();
                        if ui
                            .button(if title.is_empty() { &topic.id } else { title })
                            .clicked()
                        {
                            chosen = Some(topic.id.clone());
                        }
                    }
                });
            });
        });
        if clear || chosen.is_some() {
            self.select_one(chosen);
        }
    }
    /// `window.tile` 选好的摆法，照着摆一次窗口。
    fn place_window(&mut self, ctx: &egui::Context) {
        let Some(mode) = self.tile.take() else {
            return;
        };
        if mode.starts_with("fullScreen") {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            return;
        }
        let screen = ctx.input(|i| i.viewport().monitor_size);
        let Some(screen) = screen.filter(|s| s.x > 200.0 && s.y > 200.0) else {
            self.status = Some(tr("系统没有告诉屏幕多大，请自己拖窗口").into());
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        if mode == "fill" {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            return;
        }
        let half = |on: bool| if on { 0.5 } else { 1.0 };
        let (w, h) = match mode.as_str() {
            "center" | "reset" => (0.7, 0.8),
            m => (
                half(m.to_lowercase().contains("left") || m.to_lowercase().contains("right")),
                half(m.starts_with("top") || m.starts_with("bottom")),
            ),
        };
        let size = egui::vec2(screen.x * w, screen.y * h);
        let room = screen - size;
        let lower = mode.to_lowercase();
        let at = match mode.as_str() {
            "center" | "reset" => room * 0.5,
            _ => egui::vec2(
                if lower.contains("right") { room.x } else { 0.0 },
                if lower.starts_with("bottom") {
                    room.y
                } else {
                    0.0
                },
            ),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(at.to_pos2()));
    }

    fn notes_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("笔记"));
        let mut filter = self.session.view().note_filter.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut filter).hint_text(tr("搜索所有画布的笔记")))
            .changed()
        {
            self.run("view.navPanel.notes", json!({"enabled":true,"text":filter}));
        }
        let rows = self.session.note_rows();
        if rows.is_empty() {
            ui.label(if filter.is_empty() {
                tr("没有笔记")
            } else {
                tr("没有匹配的笔记")
            });
        }
        let mut target = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for r in rows {
                let label = format!(
                    "{} · {}\n{}",
                    r.sheet + 1,
                    listed_title(r.topic.title_str()),
                    r.content.unwrap_or(tr("该笔记没有纯文本预览"))
                );
                let key = self.session.doc().find(&r.topic.id);
                let color = key.and_then(|k| self.session.note_color(k));
                let label = match color {
                    Some(c) => egui::RichText::new(label)
                        .background_color(egui::Color32::from_rgb(c.r, c.g, c.b))
                        .color(readable_on(c)),
                    None => egui::RichText::new(label),
                };
                if ui
                    .selectable_label(self.selected.as_deref() == Some(&r.topic.id), label)
                    .clicked()
                {
                    target = Some((r.sheet, r.topic.id.clone()));
                }
            }
        });
        if let Some((sheet, id)) = target {
            self.commit_edit();
            self.switch_sheet(sheet);
            self.center_root = false;
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn outline(&mut self, ui: &mut egui::Ui) {
        let Some(layout) = &self.layout else { return };
        let doc = self.session.doc();
        let selected = self.selected_key();
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let mut clicked = None;
        ui.heading(tr("大纲"));
        // 标题太长就截断，不把侧栏撑宽。
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_height,
            layout.nodes.len(),
            |ui, rows| {
                for node in &layout.nodes[rows] {
                    let Some(topic) = doc.topic(node.topic) else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(node.depth.min(24) as f32 * 14.0);
                        let mut title = listed_title(topic.title_str());
                        if node.depth == 0
                            && let Some(sheet) = doc
                                .sheets()
                                .get(self.sheet)
                                .and_then(|s| s.title.as_deref())
                        {
                            title = format!("{sheet} · {title}");
                        }
                        if node.hidden > 0 {
                            title = format!("{title}　+{}", node.hidden);
                        }
                        if ui
                            .selectable_label(
                                selected == Some(node.topic) || self.multiple.contains(&node.topic),
                                title,
                            )
                            .clicked()
                        {
                            clicked = Some(topic.id.clone());
                        }
                    });
                }
            },
        );
        if let Some(id) = clicked {
            self.commit_edit();
            self.reveal = Some(id.clone());
            self.select_one(Some(id));
        }
    }

    fn preview_image(&mut self, args: &Args) -> Result<Value, mm_session::CommandError> {
        let result = self.session.run("image.preview", args)?;
        // 预览命令已把静态 SVG 渲染成 PNG，不要再次从文件读取原图。
        let bytes = result
            .get("dataUrl")
            .and_then(Value::as_str)
            .and_then(|url| url.split_once(";base64,"))
            .and_then(|(_, data)| command_ui::base64_decode(data))
            .ok_or_else(|| mm_session::CommandError::BadArgs(tr("缺少可解码的图片预览").into()))?;

        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| mm_session::CommandError::BadArgs(e.to_string()))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let img = reader
            .decode()
            .map_err(|e| mm_session::CommandError::BadArgs(e.to_string()))?;

        let (w, h) = (img.width(), img.height());
        let rgba = img.to_rgba8();
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
        self.preview = Some(color_image);
        self.preview_texture = None;
        Ok(result)
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        if let Some(image) = self.preview.take() {
            self.preview_texture = Some(ctx.load_texture("preview", image, Default::default()));
        }
        let Some(texture) = self.preview_texture.as_ref() else {
            return;
        };
        let mut should_close = false;
        let response = egui::Modal::new(egui::Id::unique("image_preview")).show(ctx, |ui| {
            let avail = ctx.content_rect().size() - egui::vec2(40.0, 84.0);
            let tex_size = texture.resolution_vec2();
            let scale = (avail.x / tex_size.x)
                .min(avail.y / tex_size.y)
                .clamp(0.0, 1.0);
            let size = tex_size * scale;
            ui.image((texture.id(), size));
            if ui.button(tr("关闭预览")).clicked() {
                should_close = true;
            }
        });

        if should_close || response.should_close() {
            self.preview_texture = None;
        }
    }

    pub fn preview_size(&self) -> Option<[usize; 2]> {
        self.preview
            .as_ref()
            .map(|im| im.resolution())
            .or_else(|| self.preview_texture.as_ref().map(|t| t.resolution()))
    }

    fn recent_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_recent {
            return;
        }
        let mut selected: Option<String> = None;
        let mut should_close = false;
        let response = egui::Modal::new(egui::Id::unique("recent")).show(ctx, |ui| {
            ui.heading(tr("最近文件"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.recent_query)
                        .hint_text(tr("搜索导图与文件夹")),
                );
                if !self.recent_query.is_empty() && ui.button(tr("清除搜索")).clicked() {
                    self.recent_query.clear();
                }
            });
            let mut args = Args::new();
            args.insert("query".into(), json!(self.recent_query));
            let search = if self.recent_query.is_empty() {
                self.session.run("file.openRecent", &Args::new())
            } else {
                self.session.run("home.search", &args)
            };
            let result = match search {
                Ok(v) => v,
                Err(e) => {
                    ui.label(message("搜索失败，{e}", &[&e]));
                    return;
                }
            };
            let folders: Vec<String> = result
                .get("folders")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();

            let paths: Vec<String> = result
                .get("paths")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            ui.horizontal(|ui| {
                if ui.selectable_label(!self.recent_grid, tr("列表")).clicked() {
                    self.run("home.recent", json!({"grid": false}));
                }
                if ui.selectable_label(self.recent_grid, tr("栅格")).clicked() {
                    self.run("home.recent", json!({"grid": true}));
                }
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .max_height(350.0)
                .show(ui, |ui| {
                    for folder in &folders {
                        ui.label(message("文件夹　{folder}", &[&folder]));
                    }
                    if paths.is_empty() {
                        ui.label(if self.recent_query.trim().is_empty() {
                            tr("暂无最近文件")
                        } else {
                            tr("未找到匹配项")
                        });
                    } else if self.recent_grid {
                        egui::Grid::new("recent_grid").show(ui, |ui| {
                            for (i, path) in paths.iter().enumerate() {
                                let name = std::path::Path::new(path)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(path);
                                ui.push_id(path.as_str(), |ui| {
                                    ui.vertical(|ui| {
                                        if ui
                                            .add_sized(
                                                [150.0, 56.0],
                                                egui::Button::new(name).truncate(),
                                            )
                                            .on_hover_text(path)
                                            .clicked()
                                        {
                                            selected = Some(path.clone());
                                        }
                                        if ui.button(tr("显示位置")).clicked() {
                                            self.run("home.openFolder", json!({"path":path}));
                                        }
                                    });
                                });
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    } else {
                        for path in &paths {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        [330., 24.],
                                        egui::Button::new(path.as_str()).truncate(),
                                    )
                                    .on_hover_text(path)
                                    .clicked()
                                {
                                    selected = Some(path.clone());
                                }
                                if ui.button(tr("显示位置")).clicked() {
                                    self.run("home.openFolder", json!({"path": path}));
                                }
                            });
                        }
                    }
                });
            if self.recent_query.trim().is_empty()
                && !paths.is_empty()
                && ui.button(tr("清空最近打开")).clicked()
            {
                self.perform(Action::ClearRecent);
            }
            if ui.button(tr("关闭列表")).clicked() {
                should_close = true;
            }
        });
        if should_close || response.should_close() {
            self.show_recent = false;
        }
        if let Some(path) = selected {
            self.show_recent = false;
            self.perform(Action::OpenPath(PathBuf::from(path)));
        }
    }
    fn window_list_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_windows {
            return;
        }
        let v = match self.session.run("window.list", &Args::new()) {
            Ok(v) => v,
            Err(_) => return,
        };
        let Some(files) = v["files"].as_array() else {
            return;
        };
        let active = v["active"].as_u64().unwrap_or(0) as usize;
        let mut selected: Option<usize> = None;

        let response = egui::Modal::new(egui::Id::unique("windows")).show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(350.0)
                .show(ui, |ui| {
                    for (i, f) in files.iter().enumerate() {
                        let title = f["title"].as_str().unwrap_or(tr("未命名"));
                        let dirty = if f["dirty"].as_bool().unwrap_or(false) {
                            " ●"
                        } else {
                            ""
                        };
                        if ui
                            .selectable_label(
                                i == active,
                                message("文件 {} · {}{}", &[&(i + 1), &title, &dirty]),
                            )
                            .clicked()
                        {
                            selected = Some(i);
                        }
                    }
                });
            ui.button(tr("关闭列表")).clicked()
        });
        if let Some(i) = selected {
            self.show_windows = false;
            self.run("window.list", json!({"activateIndex": i}));
        } else if response.inner || response.should_close() {
            self.show_windows = false;
        }
    }

    fn preferences_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_preferences {
            return;
        }

        // 内容放不下时往下滚，「完成设置」留在外面，窗口多矮都点得到。
        let room = (ctx.content_rect().height() - 150.0).max(80.0);
        let response = egui::Modal::new(egui::Id::unique("prefs")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(240.0, 480.0));
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr("偏好设置"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.preference_query)
                        .hint_text(tr("搜索设置"))
                        .desired_width(205.),
                );
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                // 弹窗记着上一帧的大小，不写这句会一帧长高一截，点击落空。
                .min_scrolled_height(room)
                .show(ui, |ui| self.preferences_body(ui));
            ui.add_space(8.0);
            ui.button(tr("完成设置")).clicked()
        });
        if response.inner || response.should_close() {
            self.show_preferences = false;
        }
    }

    fn preferences_body(&mut self, ui: &mut egui::Ui) {
        let mut found = false;
        if self.matches_setting("pref.language", &[tr("界面语言"), tr("跟随系统")]) {
            found = true;
            ui.horizontal_wrapped(|ui| {
                self.language_picker(ui);
                self.reset_button(ui, "pref.language", tr("界面语言"));
            });
        }
        if self.matches_setting(
            "pref.appearance",
            &[tr("外观模式"), tr("跟随系统"), tr("浅色"), tr("深色")],
        ) {
            found = true;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("外观模式"));
                self.reset_button(ui, "pref.appearance", tr("外观模式"));
            });
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    ("auto", tr("跟随系统")),
                    ("default", tr("浅色")),
                    ("dark", tr("深色")),
                ] {
                    if ui
                        .selectable_label(self.session.appearance() == mode, label)
                        .clicked()
                    {
                        self.run("pref.appearance", json!({"mode": mode}));
                    }
                }
            });
        }
        if self.matches_setting(
            "pref.floatingToolbar",
            &[tr("浮动工具栏"), tr("始终"), tr("再次点击"), tr("从不")],
        ) {
            found = true;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("浮动工具栏"));
                self.reset_button(ui, "pref.floatingToolbar", tr("浮动工具栏"));
            });
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    ("always", tr("始终")),
                    ("reclick", tr("再次点击")),
                    ("never", tr("从不")),
                ] {
                    if ui
                        .selectable_label(self.session.floating_toolbar_mode() == mode, label)
                        .clicked()
                    {
                        self.run("pref.floatingToolbar", json!({"mode": mode}));
                    }
                }
            });
        }
        if self.matches_setting("pref.defaultZoom", &[tr("默认缩放")]) {
            found = true;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("默认缩放"));
                self.reset_button(ui, "pref.defaultZoom", tr("默认缩放"));
            });
            ui.horizontal_wrapped(|ui| {
                for z in Session::DEFAULT_ZOOMS {
                    let pct = format!("{}%", z);
                    if ui
                        .selectable_label(self.session.default_zoom() == z, pct)
                        .clicked()
                    {
                        self.run("pref.defaultZoom", json!({"percent": z}));
                    }
                }
            });
        }
        ui.add_space(4.0);
        for (id, label, value) in [
            (
                "pref.guideline",
                tr("始终显示智能辅助线"),
                self.session.always_guideline(),
            ),
            (
                "pref.addTopicButton",
                tr("显示添加主题按钮"),
                self.session.add_topic_button(),
            ),
            (
                "pref.autoSave",
                tr("自动保存到原文件（停手几秒后）"),
                self.session.auto_save(),
            ),
            (
                "pref.updateReminder",
                tr("自动检查更新（每天最多一次）"),
                self.session.update_reminder(),
            ),
        ] {
            found |= self.preference_toggle(ui, id, label, value);
        }
        found |= quick::preferences(self, ui);
        if self.matches_setting("pref.shortcuts", &[tr("快捷键"), tr("自定义快捷键…")]) {
            found = true;
            if ui.button(tr("自定义快捷键…")).clicked() {
                self.show_preferences = false;
                self.open_shortcuts();
            }
        }
        if !found {
            ui.label(tr("无匹配结果"));
        }
    }

    fn matches_setting(&self, id: &str, labels: &[&str]) -> bool {
        let q = self.preference_query.trim().to_lowercase();
        q.is_empty()
            || id.to_lowercase().contains(&q)
            || labels.iter().any(|s| s.to_lowercase().contains(&q))
    }

    fn reset_button(&mut self, ui: &mut egui::Ui, id: &str, label: &str) {
        if self.session.setting_changed(id) {
            let response = ui.small_button(tr("恢复默认"));
            let spoken = format!("{} {label}", tr("恢复默认"));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
            if response.clicked() {
                self.run("pref.reset", json!({"setting":id}));
            }
        }
    }

    fn preference_toggle(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        label: &str,
        mut value: bool,
    ) -> bool {
        if !self.matches_setting(id, &[label]) {
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut value, label).changed() {
                self.run(id, json!({"enabled":value}));
            }
            self.reset_button(ui, id, label);
        });
        true
    }

    fn keys_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_keys {
            return;
        }

        let response = egui::Modal::new(egui::Id::unique("keys")).show(ctx, |ui| {
            ui.heading(tr("快捷键助手"));
            ui.horizontal(|ui| {
                for p in ["导图", "大纲", "演说"] {
                    if ui.selectable_label(self.key_page == p, tr(p)).clicked() {
                        self.key_page = p.to_string();
                    }
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.key_query)
                    .hint_text(tr("搜索名称、命令或快捷键")),
            );
            ui.label(tr("优先显示本机菜单快捷键，其余为 Mac 默认键位参考。"));
            let mut args = Args::new();
            args.insert("page".into(), json!(self.key_page));
            let query = self.key_query.trim().to_lowercase();
            let menus = self.menus();
            let labels: std::collections::HashMap<_, _> = menus
                .iter()
                .flat_map(|m| m.entries())
                .filter_map(|e| Some((e.action.command()?, e.label)))
                .collect();
            let shortcuts: std::collections::HashMap<_, _> = menus
                .iter()
                .flat_map(|m| m.entries())
                .filter_map(|e| {
                    Some((
                        e.action.command()?,
                        ctx.format_shortcut(&e.shortcut?.egui()),
                    ))
                })
                .collect();
            if let Ok(result) = self.session.run("tools.keyAssist", &args) {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        let Some(items) = result["items"].as_array() else {
                            return;
                        };
                        let mut found = false;
                        for it in items {
                            let id = it["id"].as_str().unwrap_or_default();
                            let title = it["title"].as_str().unwrap_or_default();
                            let label = if i18n::source_language() {
                                title
                            } else {
                                labels.get(id).copied().unwrap_or_else(|| tr(title))
                            };
                            let actual = shortcuts.get(id);
                            if !query.is_empty()
                                && ![
                                    id,
                                    title,
                                    label,
                                    it["english"].as_str().unwrap_or_default(),
                                    it["shortcut"].as_str().unwrap_or_default(),
                                    actual.map_or("", String::as_str),
                                ]
                                .iter()
                                .any(|s| s.to_lowercase().contains(&query))
                            {
                                continue;
                            }
                            found = true;
                            ui.horizontal(|ui| {
                                ui.label(label);
                                // Mac 默认键位参考里的 ⌘⇧⌫ 等符号，Windows 的系统字体大多没有，
                                // 会画成方块：不在 Mac 上时改写成文字。
                                let reference = it["shortcut"].as_str().map(|s| {
                                    if ctx.os().is_mac() {
                                        s.to_string()
                                    } else {
                                        mac_shortcut_as_text(s)
                                    }
                                });
                                ui.label(actual.cloned().or(reference).unwrap_or_default());
                                if it["connected"].as_bool() != Some(true) {
                                    ui.colored_label(egui::Color32::GRAY, tr("未接通"));
                                }
                            });
                        }
                        if !found {
                            ui.label(tr("无匹配结果"));
                        }
                    });
            }
            ui.button(tr("关闭助手")).clicked()
        });
        if response.inner || response.should_close() {
            self.show_keys = false;
        }
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        let Some(v) = &self.about else {
            return;
        };
        let response = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
            ui.heading(tr("关于千枝 · Ramo"));

            for (k, label) in [
                ("displayVersion", tr("版本")),
                ("os", tr("系统")),
                ("arch", tr("架构")),
            ] {
                if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
                    ui.label(format!("{label}  {s}"));
                }
            }
            ui.button(tr("关闭关于")).clicked()
        });
        if response.inner || response.should_close() {
            self.about = None;
        }
    }
    fn note_dialog(&mut self, ctx: &egui::Context) {
        let Some((topic, mut new_text, first_open)) = self.note_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let (mut paper, mut ground) = (None, None);

        egui::Modal::new(egui::Id::unique("note_draft")).show(ctx, |ui| {
            let heading_resp = ui.heading(tr("主题笔记"));
            // 每次改一处：样式和底色都只看当前光标在哪一行。
            let mut styled = None;
            ui.horizontal(|ui| {
                for (name, style) in note_code::STYLES {
                    if ui.small_button(tr(name)).clicked() {
                        styled = Some(*style);
                    }
                }
                ui.separator();
                let key = self.session.doc().find(&topic);
                let now = key.and_then(|k| self.session.note_color(k));
                let label = ui.label(tr("底色"));
                let mut rgb = now.map_or([255, 255, 255], |c| [c.r, c.g, c.b]);
                if ui
                    .color_edit_button_srgb(&mut rgb)
                    .labelled_by(label.id)
                    .changed()
                {
                    let [r, g, b] = rgb;
                    paper = Some(json!(format!("#{r:02x}{g:02x}{b:02x}")));
                }
                if now.is_some() && ui.small_button(tr("去掉底色")).clicked() {
                    paper = Some(serde_json::Value::Null);
                }
                ground = now;
            });
            if let Some(msg) = &self.status {
                ui.label(msg);
            }
            let id = ui.scope_id().with("note-text");
            let caret = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .map(|r| r.primary.index.0);
            let wrong = self.spelling.wrong(&self.session, &new_text, caret);
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = match ground {
                Some(c) => readable_on(c),
                None => ui.visuals().widgets.inactive.text_color(),
            };
            if let Some(style) = styled {
                note_code::put(&mut new_text, caret, style);
            }
            let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, width: f32| {
                // 这一帧刚打的字还没查过，位置可能对不上，先按没有错字排。
                let marks = if spelling::fits(buffer.as_str(), &wrong) {
                    &wrong[..]
                } else {
                    &[]
                };
                let mut job = spelling::job(buffer.as_str(), marks, &font, color, width);
                note_code::format(&mut job);
                ui.painter().layout_job(job)
            };
            let edit = egui::TextEdit::multiline(&mut new_text)
                .id(id)
                .desired_rows(6)
                .desired_width(400.0)
                .layouter(&mut layouter);
            let edit = match ground {
                Some(c) => edit.background_color(egui::Color32::from_rgb(c.r, c.g, c.b)),
                None => edit,
            };
            let shown = edit.show(ui);
            let response = shown.response.response.labelled_by(heading_resp.id);
            if let Some(picked) = self.spelling.menu(
                &self.session,
                &response,
                &new_text,
                Some(&shown.galley),
                shown.galley_pos,
            ) && let Some((range, word)) = self.spelling.apply(&mut self.session, picked)
                && new_text.get(range.clone()).is_some()
            {
                new_text.replace_range(range, &word);
            }
            if first_open {
                response.request_focus();
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!new_text.is_empty(), egui::Button::new(tr("保存笔记")))
                    .clicked()
                {
                    save = true;
                }
                if ui.button(tr("取消笔记")).clicked() {
                    cancel = true;
                }
            });
        });

        if let Some(value) = paper {
            let mut args = json!({ "topic": topic });
            if value.is_string() {
                args["value"] = value;
            }
            self.run("note.background", args);
        }
        // Esc 取消
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }

        if cancel
            || (save
                && self
                    .run("insert.note", json!({"topic":topic,"text":new_text}))
                    .is_some())
        {
            return;
        }
        self.note_draft = Some((topic, new_text, false));
    }
    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.heading(tr("有未保存的修改"));
            ui.label(message(
                "「{}」的修改还没有保存。",
                &[&(self.window_title().trim_start_matches("● "))],
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("保存")).clicked() {
                    choice = Some(0);
                }
                if ui.button(tr("不保存")).clicked() {
                    choice = Some(1);
                }
                if ui.button(tr("取消")).clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                // 保存失败或取消了保存对话框，就不继续，免得丢修改。
                if self.save() {
                    self.proceed(pending);
                }
            }
            Some(1) => {
                self.pending = None;
                self.proceed(pending);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut rename) = self.rename.take() else {
            return;
        };
        let mut done = None;
        egui::Modal::new(egui::Id::unique("rename-sheet")).show(ctx, |ui| {
            let title = ui.heading(tr("重命名画布"));
            let field = ui
                .text_edit_singleline(&mut rename.text)
                .labelled_by(title.id);
            if rename.focus {
                field.request_focus();
                rename.focus = false;
            }
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if ui.button(tr("确定")).clicked() || entered {
                    done = Some(true);
                }
                if ui.button(tr("取消")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) => {
                self.run(
                    "sheet.rename",
                    json!({ "sheet": rename.sheet, "title": rename.text }),
                );
            }
            Some(false) => {}
            None => self.rename = Some(rename),
        }
    }
}

impl Editing {
    fn apply_caret(&mut self, ctx: &egui::Context, id: egui::Id) {
        use egui::text::{CCursor, CCursorRange};
        if let Some(index) = self.caret.take() {
            let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(
                    index.min(self.text.chars().count()),
                ))));
            state.store(ctx, id);
        }
        self.selection = egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let span = r.as_sorted_char_range();
                span.start.0..span.end.0
            });
    }
}

impl App {
    /// 切换标签页：执行命令后调整 tabs 长度，
    /// 索引变化时保存旧页 UI 并恢复新页，首次新页 center_root=true。
    fn change_tab(&mut self, id: &str, args: &Args) -> Result<Value, mm_session::CommandError> {
        let old = self.session.tab_index();
        let result = self.session.run(id, args)?;
        let new = self.session.tab_index();

        if old != new {
            let zoom = self.session.zoom();
            self.tabs
                .resize_with(self.session.tabs().count(), || TabUi {
                    view: View {
                        zoom,
                        ..Default::default()
                    },
                    center_root: true,
                    ..Default::default()
                });
            self.tabs[old] = TabUi {
                sheet: std::mem::take(&mut self.sheet),
                selected: std::mem::take(&mut self.selected),
                multiple: std::mem::take(&mut self.multiple),
                relationships: std::mem::take(&mut self.relationships),
                canvas_focus: self.canvas_focus.take(),
                outline_range: std::mem::take(&mut self.outline_range),
                view: std::mem::take(&mut self.view),
                center_root: std::mem::take(&mut self.center_root),
                search: std::mem::take(&mut self.search),
                focus_branch: self.focus_branch.take(),
                highlight: std::mem::take(&mut self.highlight),
                reveal: std::mem::take(&mut self.reveal),
            };
            self.restore_tab(new);
        }
        Ok(result)
    }

    fn beginner_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("quick_start").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr("快速入门"));
                if matches!(self.session.access(), Access::ReadOnly(_)) {
                    ui.label(tr("只读模式，可通过主题导航浏览内容"));
                } else if self.is_editing() {
                    ui.label(tr("Enter 确认，Esc 取消编辑"));
                } else if self.selected().is_none() {
                    ui.label(tr("单击选中主题，双击修改标题"));
                } else {
                    ui.label(tr(
                        "按空格改标题，按 Tab 添加子主题。用「视图」中的「适应窗口」查看全图。",
                    ));
                }
                if ui.button(tr("关闭提示")).clicked() {
                    self.perform(Action::ToggleBeginner);
                }
            });
        });
    }

    /// 标签栏：横向滚动，每页显示带序号标题和脏标记，
    /// 点击触发 ActivateTab，末尾加号触发 NewTab。
    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // 收集标签信息（避免迭代器借用冲突）
            let tab_infos: Vec<(String, bool)> = self
                .session
                .tabs()
                .enumerate()
                .map(|(i, s)| {
                    let title = s
                        .path()
                        .and_then(|p| p.file_name())
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| tr("未命名").to_owned());
                    (format!("{} · {title}", i + 1), s.is_dirty())
                })
                .collect();

            let current = self.session.tab_index();

            // 横向滚动区域
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, (title, dirty)) in tab_infos.into_iter().enumerate() {
                        let label = if dirty {
                            format!("{} ●", title)
                        } else {
                            title
                        };

                        let response = ui.selectable_label(i == current, label);
                        if response.clicked() && i != current {
                            self.perform(Action::ActivateTab(i));
                        }
                    }

                    // 加号按钮：新建标签页
                    if ui.button("+").clicked() {
                        self.perform(Action::NewTab);
                    }
                });
            });
        });
    }

    /// 从指定序号（含自身）向后查找第一个脏页，
    /// 找到则激活该页并设置 pending quit，
    /// 没有脏页则直接退出。
    fn confirm_quit_from(&mut self, start: usize) {
        self.auto_save_now();
        // 借用结束后再调用 run，避免双重借用
        let dirty_index = self
            .session
            .tabs()
            .enumerate()
            .skip(start)
            .find(|(_, s)| s.is_dirty())
            .map(|(i, _)| i);

        match dirty_index {
            Some(index) => {
                // 激活脏页并挂起退出
                if self
                    .run("file.newTab", json!({"activateIndex": index}))
                    .is_none()
                {
                    return;
                }
                self.pending = Some(Pending::Quit);
            }
            None => {
                // 所有页均无脏修改，直接退出
                self.quit = true;
            }
        }
    }
}

impl App {
    pub fn should_close_window(&self) -> bool {
        self.close_window
    }
    fn restore_tab(&mut self, new: usize) {
        self.preview = None;
        self.preview_texture = None;
        let page = std::mem::take(&mut self.tabs[new]);
        self.sheet = page.sheet;
        self.toolbar_reclicked = false;
        self.selected = page.selected;
        self.multiple = page.multiple;
        self.relationships = page.relationships;
        self.canvas_focus = page.canvas_focus;
        self.outline_range = page.outline_range;
        self.view = page.view;
        self.center_root = page.center_root;
        self.search = page.search;
        self.focus_branch = page.focus_branch;
        self.highlight = page.highlight;
        self.reveal = page.reveal;
        self.drag = None;
        self.summary_edge_drag = None;
        self.layout = None;
        self.layout_stamp = None;
        self.counts = None;
        self.dimensions = None;
        self.epoch += 1;
        self.session.sync_full_screen(self.full_screen);
    }
    fn after_close(&mut self, old: usize) {
        self.tabs
            .resize_with(self.session.tabs().count() + 1, || TabUi {
                center_root: true,
                ..Default::default()
            });
        self.tabs.remove(old);
        self.restore_tab(self.session.tab_index());
    }
    fn close_current(&mut self, args: &Args) -> Result<Value, mm_session::CommandError> {
        if self.pending.is_some() || self.rename.is_some() || self.editing.is_some() {
            return Err(mm_session::CommandError::BadArgs(String::from(tr(
                "存在待确认操作、重命名或编辑状态",
            ))));
        }
        if self.session.tabs().count() == 1 {
            // 关最后一个标签页就是关窗口。
            self.refuse_while_recording()?;
        }
        if !args.contains_key("discardChanges") {
            self.auto_save_now();
        }
        let old = self.session.tab_index();
        let mut result = self.session.run("file.closeWindow", args)?;
        if result["needsConfirmation"] == true {
            self.pending = Some(Pending::CloseTab);
            return Ok(result);
        }
        if result["tabClosed"] == true {
            self.after_close(old);
        } else {
            self.close_window = true;
            result["windowCloseRequested"] = json!(true);
        }
        Ok(result)
    }
}

impl App {
    fn summary_handles(&mut self, ui: &mut egui::Ui) {
        if !matches!(self.session.access(), Access::Editable) {
            return;
        }
        let topic = match self.selected_key() {
            Some(t) => t,
            None => return,
        };
        let (parent, _idx, start, end) = match self.session.doc().summary_range(topic) {
            Ok(v) => v,
            Err(_) => return,
        };
        let parent_topic = match self.session.doc().topic(parent) {
            Some(t) => t,
            None => return,
        };
        let len = parent_topic.children().len();
        let id = match self.selected_id() {
            Some(id) => id,
            None => return,
        };
        let (mut cur_start, mut cur_end) = match &self.summary_drag {
            Some((key, s, e)) if *key == topic && *e < len => (*s, *e),
            _ => (start, end),
        };
        egui::Panel::top("summary_range").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Slider::new(&mut cur_start, 0..=cur_end)
                        .text(tr("概要起点"))
                        .show_value(false),
                );
                ui.label(format!("{}", cur_start + 1));
                ui.add(
                    egui::Slider::new(&mut cur_end, cur_start..=(len - 1))
                        .text(tr("概要终点"))
                        .show_value(false),
                );
                ui.label(format!("{}", cur_end + 1));
            });
        });
        self.summary_drag = None;
        if cur_start != start || cur_end != end {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                return;
            }
            if ui.input(|i| i.pointer.primary_down()) {
                self.summary_drag = Some((topic, cur_start, cur_end));
                return;
            }
            self.run(
                "summary.resize",
                json!({"topic": id, "start": cur_start, "end": cur_end}),
            );
        }
    }
}
