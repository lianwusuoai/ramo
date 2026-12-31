//! macOS 顶部菜单栏。内容取自 [`App::menus`]，点菜单或按快捷键都变成 [`Action`]，
//! 和窗口里的按钮走同一条路。
//!
//! 只在 macOS 上编译。Windows 上 muda 挂菜单的 `init_for_hwnd` 是 unsafe 函数，
//! 本工作区禁用 unsafe，所以 Windows 继续用窗口里的菜单栏。
//!
//! 不带 ⌘/⌥ 的快捷键（Tab、Enter、空格、删除）不交给系统菜单：系统菜单会在
//! 输入框之前把它们抢走，打字时就没法换行、删字了。这些键只写在菜单文字里，
//! 由窗口自己处理。光标在输入框里时，撤销、删除这类菜单项暂时变灰，
//! 对应的键就会落到输入框里。

use crate::i18n::tr;
use crate::{Action, App, MenuItem as Item, Shortcut};
use eframe::egui;
use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

/// 挂在系统上的菜单。必须在主线程上创建和使用。
pub struct NativeMenu {
    /// 菜单对象要一直活着，否则系统菜单会被释放。
    language: crate::i18n::Language,
    _menu: Menu,
    /// 和 [`App::menus`] 里的条目一一对应，顺序相同。
    entries: Vec<Slot>,
    events: Receiver<MenuId>,
}

struct Slot {
    id: String,
    item: MenuItem,
    action: Action,
    enabled: bool,
    /// 菜单上的名字（不含快捷键提示）。有的项随选中对象换名字，例如「移至最前 / 置于顶层」。
    label: &'static str,
    shortcut: Option<Shortcut>,
}

fn code(key: egui::Key) -> Option<Code> {
    use egui::Key as K;
    Some(match key {
        K::E => Code::KeyE,
        K::G => Code::KeyG,
        K::J => Code::KeyJ,
        K::P => Code::KeyP,
        K::X => Code::KeyX,
        K::A => Code::KeyA,
        K::B => Code::KeyB,
        K::C => Code::KeyC,
        K::D => Code::KeyD,
        K::F => Code::KeyF,
        K::H => Code::KeyH,
        K::I => Code::KeyI,
        K::K => Code::KeyK,
        K::L => Code::KeyL,
        K::M => Code::KeyM,
        K::N => Code::KeyN,
        K::O => Code::KeyO,
        K::Q => Code::KeyQ,
        K::R => Code::KeyR,
        K::S => Code::KeyS,
        K::T => Code::KeyT,
        K::V => Code::KeyV,
        K::W => Code::KeyW,
        K::U => Code::KeyU,
        K::Y => Code::KeyY,
        K::Z => Code::KeyZ,
        K::Num0 => Code::Digit0,
        K::Num1 => Code::Digit1,
        K::Num2 => Code::Digit2,
        K::Num3 => Code::Digit3,
        K::Num4 => Code::Digit4,
        K::Num5 => Code::Digit5,
        K::Num6 => Code::Digit6,
        K::Num7 => Code::Digit7,
        K::Num8 => Code::Digit8,
        K::Num9 => Code::Digit9,
        K::Equals => Code::Equal,
        K::Minus => Code::Minus,
        K::Period => Code::Period,
        K::Semicolon => Code::Semicolon,
        K::Comma => Code::Comma,
        K::Slash => Code::Slash,
        K::CloseBracket => Code::BracketRight,
        K::OpenBracket => Code::BracketLeft,
        K::Enter => Code::Enter,
        K::Backspace => Code::Backspace,
        K::Delete => Code::Delete,
        K::Tab => Code::Tab,
        K::Space => Code::Space,
        K::ArrowUp => Code::ArrowUp,
        K::ArrowDown => Code::ArrowDown,
        K::ArrowLeft => Code::ArrowLeft,
        K::ArrowRight => Code::ArrowRight,
        K::F1 => Code::F1,
        K::F2 => Code::F2,
        K::F3 => Code::F3,
        K::F4 => Code::F4,
        K::F5 => Code::F5,
        K::F6 => Code::F6,
        K::F7 => Code::F7,
        K::F8 => Code::F8,
        K::F9 => Code::F9,
        K::F10 => Code::F10,
        K::F11 => Code::F11,
        K::F12 => Code::F12,
        K::F13 => Code::F13,
        K::F14 => Code::F14,
        K::F15 => Code::F15,
        K::F16 => Code::F16,
        K::F17 => Code::F17,
        K::F18 => Code::F18,
        K::F19 => Code::F19,
        K::F20 => Code::F20,
        _ => return None,
    })
}

fn accelerator(shortcut: Shortcut) -> Option<Accelerator> {
    let mut mods = Modifiers::empty();
    if shortcut.modifiers.command || shortcut.modifiers.mac_cmd {
        mods |= Modifiers::META;
    }
    if shortcut.modifiers.shift {
        mods |= Modifiers::SHIFT;
    }
    if shortcut.modifiers.alt {
        mods |= Modifiers::ALT;
    }
    if shortcut.modifiers.ctrl {
        mods |= Modifiers::CONTROL;
    }
    Some(Accelerator::new(mods, code(shortcut.key)?))
}

/// 不交给系统的按键写进菜单文字，例如「子主题（Tab）」。
fn plain_hint(key: egui::Key, shift: bool) -> String {
    let name = match key {
        egui::Key::Tab => "Tab",
        egui::Key::Enter => "↩",
        egui::Key::Space => tr("空格"),
        egui::Key::Backspace => "⌫",
        other => other.name(),
    };
    if shift {
        format!("⇧{name}")
    } else {
        name.to_string()
    }
}

/// 一个菜单项对应的系统菜单项。不交给系统的按键写进文字里。
fn native_item(id: String, entry: &crate::MenuEntry) -> Slot {
    let (label, accel) = match entry.shortcut {
        Some(s) if s.is_plain() => (
            format!(
                "{}（{}）",
                entry.label,
                plain_hint(s.key, s.modifiers.shift)
            ),
            None,
        ),
        Some(s) => (entry.label.to_string(), accelerator(s)),
        None => (entry.label.to_string(), None),
    };
    let item = MenuItem::with_id(MenuId::new(&id), label, entry.enabled, accel);
    Slot {
        id,
        item,
        action: entry.action.clone(),
        enabled: entry.enabled,
        label: entry.label,
        shortcut: entry.shortcut,
    }
}

impl NativeMenu {
    /// 建好菜单并挂到系统菜单栏上。`wake` 在菜单被点时调用，用来叫醒界面。
    pub fn install(app: &App, wake: impl Fn() + Send + Sync + 'static) -> muda::Result<Self> {
        let (menu, entries) = Self::build(app)?;
        let (sender, events) = channel();
        let sender = Mutex::new(sender);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Ok(sender) = sender.lock() {
                let _ = sender.send(event.id);
            }
            wake();
        })));
        Ok(Self {
            language: app.language(),
            _menu: menu,
            entries,
            events,
        })
    }
    fn build(app: &App) -> muda::Result<(Menu, Vec<Slot>)> {
        let _language = app.language_scope();
        let menu = Menu::new();

        // 第一个子菜单在 macOS 上就是以应用名命名的那一个。
        let app_menu = Submenu::new("Ramo", true);
        app_menu.append_items(&[
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(Some(tr("服务"))),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some(tr("隐藏千枝 · Ramo"))),
            &PredefinedMenuItem::hide_others(Some(tr("隐藏其他"))),
            &PredefinedMenuItem::show_all(Some(tr("全部显示"))),
            &PredefinedMenuItem::separator(),
        ])?;
        menu.append(&app_menu)?;

        let window = Submenu::new(tr("窗口"), true);
        let mut entries = Vec::new();
        for (m, group) in app.menus().iter().enumerate() {
            let submenu = Submenu::new(group.title, true);
            for (i, item) in group.items.iter().enumerate() {
                match item {
                    Item::Separator => submenu.append(&PredefinedMenuItem::separator())?,
                    Item::Entry(entry) => {
                        let native = native_item(format!("{m}.{i}"), entry);
                        // 保留系统菜单位置，动作仍由统一的命令入口处理。
                        match entry.action {
                            Action::ZoomWindow | Action::WindowList | Action::Minimize => {
                                window.append(&native.item)?
                            }
                            Action::Preferences | Action::CheckUpdates | Action::About => {
                                app_menu.insert(&native.item, 0)?
                            }
                            Action::Quit => app_menu.append(&native.item)?,
                            _ => submenu.append(&native.item)?,
                        }
                        entries.push(native);
                    }
                    Item::Submenu(title, items) => {
                        let nested = Submenu::new(*title, true);
                        for (j, item) in items.iter().enumerate() {
                            match item {
                                Item::Entry(entry) => {
                                    let native = native_item(format!("{m}.{i}.{j}"), entry);
                                    nested.append(&native.item)?;
                                    entries.push(native);
                                }
                                _ => nested.append(&PredefinedMenuItem::separator())?,
                            }
                        }
                        submenu.append(&nested)?;
                    }
                }
            }
            menu.append(&submenu)?;
        }

        window.append(&PredefinedMenuItem::maximize(Some(tr("缩放"))))?;
        menu.append(&window)?;
        window.set_as_windows_menu_for_nsapp();

        menu.init_for_nsapp();

        Ok((menu, entries))
    }

    /// 取出用户点过的菜单项。
    pub fn take_actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Ok(id) = self.events.try_recv() {
            if let Some(slot) = self.entries.iter().find(|slot| slot.id == id.as_ref()) {
                actions.push(slot.action.clone());
            }
        }
        actions
    }

    /// 每帧调用：按当前状态更新可用与否，以及带画布序号的动作。
    pub fn update(&mut self, app: &App) {
        let typing = app.is_typing();
        let menus = app.menus();
        let entries = menus.iter().flat_map(|menu| menu.entries()).cloned();
        // macOS 上设为 None 不会清空已经安装的系统快捷键。只在语言或键位变化时
        // 重建菜单，保留原来的事件通道和窗口唤醒回调。
        if (self.language != app.language()
            || self
                .entries
                .iter()
                .zip(menus.iter().flat_map(|menu| menu.entries()))
                .any(|(slot, e)| slot.shortcut != e.shortcut))
            && let Ok((menu, slots)) = Self::build(app)
        {
            self.language = app.language();
            self._menu = menu;
            self.entries = slots;
        }
        for (slot, entry) in self.entries.iter_mut().zip(entries) {
            let enabled = entry.enabled && (entry.while_typing || !typing);
            if slot.enabled != enabled {
                slot.item.set_enabled(enabled);
                slot.enabled = enabled;
            }
            if slot.label != entry.label && entry.shortcut.is_none_or(|s| !s.is_plain()) {
                slot.item.set_text(entry.label);
                slot.label = entry.label;
            }
            slot.action = entry.action;
        }
    }
}
