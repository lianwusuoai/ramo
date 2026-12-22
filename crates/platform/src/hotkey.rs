//! 全局快捷键：千枝在后台时也能叫出快速记录。macOS 是 ⌃⌥N，Windows 是 Ctrl+Alt+空格。
//! 不用 Ctrl+Alt 加字母：不少欧洲键盘用它打字；也不能和「新画布」重复。
//! Linux 各桌面做法不一，不支持；可以在系统设置里给 `Ramo --quick` 配快捷键。
//!
//! 未经 Mac 和 Windows 真机确认。

use std::io;

/// 登记着的快捷键，丢掉就取消。
pub struct Hotkey {
    _registered: system::Hotkey,
}

impl Hotkey {
    /// `pressed` 可能在别的线程上被调用，应当只做唤醒窗口这样的小事。要在主线程上登记。
    pub fn register(pressed: impl Fn() + Send + 'static) -> io::Result<Self> {
        system::Hotkey::register(Box::new(pressed)).map(|_registered| Self { _registered })
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::MainThreadMarker;
    use std::ffi::c_void;
    use std::io;

    type Pressed = Box<dyn Fn() + Send>;
    type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    #[repr(C)]
    struct EventHotKeyId {
        signature: u32,
        id: u32,
    }

    // SAFETY: 声明照抄 Carbon 的 CarbonEvents.h，这几个函数在 64 位系统上仍受支持。
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            handler: Handler,
            count: usize,
            list: *const EventTypeSpec,
            user: *mut c_void,
            out: *mut *mut c_void,
        ) -> i32;
        fn RemoveEventHandler(handler: *mut c_void) -> i32;
        fn RegisterEventHotKey(
            code: u32,
            modifiers: u32,
            id: EventHotKeyId,
            target: *mut c_void,
            options: u32,
            out: *mut *mut c_void,
        ) -> i32;
        fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    }

    const KEY_N: u32 = 0x2D;
    const CONTROL: u32 = 1 << 12;
    const OPTION: u32 = 1 << 11;
    const HOT_KEY_PRESSED: u32 = 5;

    pub struct Hotkey {
        key: *mut c_void,
        handler: *mut c_void,
        /// 处理函数拿着它的地址，要活得比处理函数久。
        _pressed: Box<Pressed>,
    }

    extern "C" fn on_press(_next: *mut c_void, _event: *mut c_void, user: *mut c_void) -> i32 {
        // SAFETY: user 是登记时传入的 `Box<Pressed>` 的地址，处理函数移除前一直有效。
        if let Some(pressed) = unsafe { user.cast::<Pressed>().as_ref() } {
            pressed();
        }
        0
    }

    impl Hotkey {
        pub fn register(pressed: Pressed) -> io::Result<Self> {
            if MainThreadMarker::new().is_none() {
                return Err(io::Error::other("要在主线程上登记快捷键"));
            }
            let mut pressed = Box::new(pressed);
            let user: *mut Pressed = &mut *pressed;
            let list = EventTypeSpec {
                class: u32::from_be_bytes(*b"keyb"),
                kind: HOT_KEY_PRESSED,
            };
            // SAFETY: 无参数，返回应用自己的事件目标。
            let target = unsafe { GetApplicationEventTarget() };
            let mut handler = std::ptr::null_mut();
            // SAFETY: list 有 1 项，user 指向堆上的闭包，handler 是可写的输出位置。
            let status = unsafe {
                InstallEventHandler(target, on_press, 1, &list, user.cast(), &mut handler)
            };
            if status != 0 {
                return Err(io::Error::other("快捷键登记不上"));
            }
            let id = EventHotKeyId {
                signature: u32::from_be_bytes(*b"Ramo"),
                id: 1,
            };
            let mut key = std::ptr::null_mut();
            // SAFETY: 参数取值来自 HIToolbox 的常量，key 是可写的输出位置。
            let status =
                unsafe { RegisterEventHotKey(KEY_N, CONTROL | OPTION, id, target, 0, &mut key) };
            if status != 0 {
                // SAFETY: handler 刚刚装上，只移除一次。
                unsafe { RemoveEventHandler(handler) };
                return Err(io::Error::other("快捷键被别的软件占用了"));
            }
            Ok(Self {
                key,
                handler,
                _pressed: pressed,
            })
        }
    }

    impl Drop for Hotkey {
        fn drop(&mut self) {
            // SAFETY: key 由 RegisterEventHotKey 给出，只取消一次。
            unsafe { UnregisterEventHotKey(self.key) };
            // SAFETY: handler 由 InstallEventHandler 给出，只移除一次；之后才释放闭包。
            unsafe { RemoveEventHandler(self.handler) };
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::io;
    use std::sync::mpsc::channel;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_SPACE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
    };

    pub struct Hotkey {
        thread: u32,
    }

    impl Hotkey {
        /// 快捷键消息发给登记它的线程，所以单开一个线程等，不碰窗口库的消息循环。
        pub fn register(pressed: Box<dyn Fn() + Send>) -> io::Result<Self> {
            let (tell, told) = channel();
            std::thread::spawn(move || {
                let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                // SAFETY: 不绑定窗口，消息进本线程的队列；线程结束时系统自动取消登记。
                let done = unsafe { RegisterHotKey(None, 1, modifiers, u32::from(VK_SPACE.0)) };
                // SAFETY: 无参数，只读取本线程编号。
                let thread = unsafe { GetCurrentThreadId() };
                let ok = done.is_ok();
                let _ = tell.send(done.map(|()| thread));
                if !ok {
                    return;
                }
                let mut message = MSG::default();
                loop {
                    // SAFETY: message 可写；收到 WM_QUIT 返回 0，出错返回 -1，两者都退出。
                    let more = unsafe { GetMessageW(&mut message, None, 0, 0) };
                    if more.0 <= 0 {
                        return;
                    }
                    if message.message == WM_HOTKEY {
                        pressed();
                    }
                }
            });
            match told.recv() {
                Ok(Ok(thread)) => Ok(Self { thread }),
                _ => Err(io::Error::other("快捷键被别的软件占用了")),
            }
        }
    }

    impl Drop for Hotkey {
        fn drop(&mut self) {
            // SAFETY: 线程编号来自登记成功的线程，它只会因为这条消息退出。
            let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    pub struct Hotkey;

    impl Hotkey {
        pub fn register(_pressed: Box<dyn Fn() + Send>) -> std::io::Result<Self> {
            Err(std::io::Error::other(
                "这个系统上请在系统设置里给「Ramo --quick」配一个快捷键",
            ))
        }
    }
}
