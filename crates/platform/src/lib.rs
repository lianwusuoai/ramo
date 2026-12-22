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
