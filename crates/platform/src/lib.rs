//! 平台适配：和操作系统打交道、必须写 `unsafe` 的少量代码集中在这里。
//!
//! 2026-12-18 老板决定放宽「全工作区禁用 unsafe」：只有本 crate 允许 unsafe，
//! 每段 unsafe 都要写 `// SAFETY:` 说明；其余 crate 仍是 `unsafe_code = "forbid"`，
//! `cargo xtask unsafe`（在 gate 里）检查别处没有出现 unsafe。
//!
//! 目前有这几件事：
//! - 接住 macOS 的「打开文件」事件（双击 `.xmind`、拖到程序坞图标、`open -a`），把文件
//!   路径交给调用方。其他系统上这些路径走启动参数，这里什么也不做。
//! - 系统词典的拼写检查（[`spelling`]）、麦克风录音（[`recorder`]）、全局快捷键（[`hotkey`]）。

use std::path::PathBuf;

pub mod hotkey;
pub mod recorder;
pub mod spelling;

#[cfg(target_os = "macos")]
mod macos;

/// 注册「打开文件」事件的处理函数。`on_open` 在主线程上被调用，参数是这次要打开的
/// 全部文件路径（至少一个）。
///
/// 必须在主线程、窗口库启动之前调用一次，这样冷启动时（双击文件启动程序）的那一次
/// 事件也能收到；程序运行中再双击文件同样会调用 `on_open`。
///
/// 返回是否真的注册了：只有 macOS 需要并支持，其他系统返回 `false`
/// （Windows 和 Linux 的文件关联把路径放在启动参数里）。
pub fn install_open_files_handler(on_open: impl Fn(Vec<PathBuf>) + 'static) -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::install(Box::new(on_open))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_open;
        false
    }
}

/// 在 macOS 主线程读取系统「减少动态效果」，无 AppKit 的测试进程使用默认动效。
pub fn reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    if objc2::MainThreadMarker::new().is_some()
        && let Some(class) = objc2::runtime::AnyClass::get(c"NSWorkspace")
    {
        // SAFETY: 已限定主线程和 AppKit 的 NSWorkspace 类，sharedWorkspace 返回系统持有的单例。
        let workspace: objc2::rc::Retained<objc2::runtime::NSObject> =
            unsafe { objc2::msg_send![class, sharedWorkspace] };
        // SAFETY: workspace 在本作用域内存活，此无参属性在支持的 macOS 版本中返回 BOOL。
        return unsafe { objc2::msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] };
    }
    false
}

/// 窗口调用一次的系统动作。不能在下次启动时根据历史偏好重新隐藏应用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Hide(bool),
    Others(bool),
    ShowAll,
}

/// 只有正在运行的 Mac 桌面窗口可以分发这些操作。无图形环境时返回未执行。
pub fn apply_visibility(action: Visibility) -> bool {
    #[cfg(target_os = "macos")]
    if objc2::MainThreadMarker::new().is_some()
        && let Some(class) = objc2::runtime::AnyClass::get(c"NSApplication")
    {
        // SAFETY: 仅主线程调用 NSApplication.sharedApplication，单例在下文发送消息时保持存活。
        let app: objc2::rc::Retained<objc2::runtime::NSObject> =
            unsafe { objc2::msg_send![class, sharedApplication] };
        let sender: Option<&objc2::runtime::AnyObject> = None;
        let _: () = match action {
            // SAFETY: 主线程的 NSApplication.hide: 接受可空的 sender，返回 void。
            Visibility::Hide(true) => unsafe { objc2::msg_send![&*app, hide: sender] },
            // SAFETY: 主线程的 NSApplication.unhide: 接受可空的 sender，返回 void。
            Visibility::Hide(false) => unsafe { objc2::msg_send![&*app, unhide: sender] },
            // SAFETY: 主线程的 NSApplication.hideOtherApplications: 接受可空的 sender，返回 void。
            Visibility::Others(true) => unsafe {
                objc2::msg_send![&*app, hideOtherApplications: sender]
            },
            // SAFETY: 主线程的 NSApplication.unhideAllApplications: 接受可空的 sender，返回 void。
            Visibility::Others(false) | Visibility::ShowAll => unsafe {
                objc2::msg_send![&*app, unhideAllApplications: sender]
            },
        };
        return true;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = action;
    false
}
