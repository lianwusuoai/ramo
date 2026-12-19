//! macOS：用 Apple 事件接住「打开文件」（kCoreEventClass / kAEOpenDocuments）。
//!
//! 为什么不实现 `application:openURLs:`：那要求给 NSApplication 设一个自己的委托，
//! 而 winit 0.30 已经设了自己的委托（`WinitApplicationDelegate`）并靠它驱动事件循环，
//! 替换它会让窗口起不来；往 winit 的委托类上动态添加方法又依赖它的私有类名和创建时机。
//! 所以选 NSAppleEventManager：Finder 双击、拖到程序坞、`open -a` 最终都发一个
//! 「打开文档」Apple 事件，NSApplication 默认的处理函数再转给委托。我们在
//! NSApplicationWillFinishLaunchingNotification 里注册自己的处理函数，替换掉默认的那个
//! （苹果文档建议的时机：这时冷启动的打开事件还没派发，NSApplication 自己的处理函数已装好），
//! 完全不碰 winit 的委托。程序已经在运行时再双击，事件走同一个处理函数。
//!
//! 只写了这里需要的最少几个调用；未经 Mac 真机确认。

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter,
    NSObjectProtocol, NSString,
};
use std::path::PathBuf;

/// 四字代码（AEEventClass、AEEventID、AEKeyword 都是 UInt32）。
const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}
const K_CORE_EVENT_CLASS: u32 = four_cc(b"aevt");
const K_AE_OPEN_DOCUMENTS: u32 = four_cc(b"odoc");
const KEY_DIRECT_OBJECT: u32 = four_cc(b"----");

type OnOpen = Box<dyn Fn(Vec<PathBuf>)>;

pub struct Ivars {
    on_open: OnOpen,
}

define_class!(
    // SAFETY: 父类是 NSObject，没有额外的子类化要求；本类不实现 dealloc。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RamoOpenFilesHandler"]
    #[ivars = Ivars]
    struct Handler;

    impl Handler {
        /// NSApplicationWillFinishLaunchingNotification 的回调：装上「打开文档」处理函数。
        // SAFETY: 签名与通知中心要求的 `- (void)xxx:(NSNotification *)note` 一致。
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn will_finish_launching(&self, _note: Option<&NSNotification>) {
            self.register_apple_event_handler();
        }

        /// `handleOpenDocuments:withReplyEvent:`：收到「打开文档」Apple 事件。
        // SAFETY: 签名与 NSAppleEventManager 要求的
        // `- (void)xxx:(NSAppleEventDescriptor *)event withReplyEvent:(NSAppleEventDescriptor *)reply` 一致。
        #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
        fn handle_open_documents(
            &self,
            event: Option<&NSAppleEventDescriptor>,
            _reply: Option<&NSAppleEventDescriptor>,
        ) {
            // 参数按可空接收：系统传 nil 时不能当成引用用。
            let paths = event.map(paths_in).unwrap_or_default();
            if !paths.is_empty() {
                (self.ivars().on_open)(paths);
            }
        }
    }

    // SAFETY: NSObjectProtocol 没有额外要求。
    unsafe impl NSObjectProtocol for Handler {}
);

impl Handler {
    fn new(mtm: MainThreadMarker, on_open: OnOpen) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { on_open });
        // SAFETY: NSObject 的 init 没有参数，返回初始化好的同一个对象。
        unsafe { msg_send![super(this), init] }
    }

    fn register_apple_event_handler(&self) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: handler 是 self（活到程序结束，见 install 里的 forget）；选择子
        // handleOpenDocuments:withReplyEvent: 在上面定义，签名符合要求；事件类和事件号是
        // UInt32 四字代码，与 Foundation 声明的 AEEventClass/AEEventID 类型一致。
        unsafe {
            let _: () = msg_send![
                &*manager,
                setEventHandler: self,
                andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                forEventClass: K_CORE_EVENT_CLASS,
                andEventID: K_AE_OPEN_DOCUMENTS
            ];
        }
    }
}

/// 从「打开文档」事件的直接参数里取出文件路径。直接参数通常是文件 URL 的列表，
/// 也可能是单个文件。取不出路径的条目跳过。
fn paths_in(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // SAFETY: paramDescriptorForKeyword: 接收 UInt32 关键字，返回可能为空的描述符。
    let direct: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(direct) = direct else {
        return Vec::new();
    };
    let count = direct.numberOfItems();
    let items: Vec<Retained<NSAppleEventDescriptor>> = if count > 0 {
        // 描述符列表的下标从 1 开始。
        (1..=count)
            .filter_map(|i| direct.descriptorAtIndex(i))
            .collect()
    } else {
        vec![direct]
    };
    items
        .iter()
        .filter_map(|item| item.fileURLValue())
        .filter_map(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

pub fn install(on_open: OnOpen) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let handler = Handler::new(mtm, on_open);
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    // SAFETY: 观察者是上面定义的 Handler，选择子 applicationWillFinishLaunching: 在类里
    // 定义且接收一个 NSNotification；object 为 nil 表示不限发送者。通知中心不持有观察者，
    // 所以下面用 forget 让它活到程序结束。
    unsafe {
        center.addObserver_selector_name_object(
            &handler,
            sel!(applicationWillFinishLaunching:),
            Some(&name),
            None,
        );
    }
    // 万一 install 晚于启动（通知已经发过），这里先直接注册一次；正常在启动前调用时，
    // 这次注册会被 NSApplication 自己的默认处理函数覆盖，再由通知回调里的注册换回来。
    handler.register_apple_event_handler();
    std::mem::forget(handler);
    true
}
