use crate::ipc::Command;
use koe_core::config::{
    ActivationMode::*,
    Config, HotkeyBinding,
    HotkeyKey::{self, *},
    Modifier::{self, *},
};
use std::sync::{Arc, Mutex};
#[derive(Debug)]
pub enum Event {
    Action(Command),
    Captured(bool, HotkeyBinding),
    Error(String),
}
pub struct Keys {
    dict: HotkeyBinding,
    history: Option<HotkeyBinding>,
    pub paused: bool,
    capture: Option<bool>,
    down: Vec<(HotkeyKey, bool)>,
    send: Box<dyn Fn(Event) + Send + Sync>,
}
pub type Handle = Arc<Mutex<Keys>>;
pub fn install(c: &Config, send: impl Fn(Event) + Send + Sync + 'static) -> Handle {
    let keys = Arc::new(Mutex::new(Keys {
        dict: c.hotkey.clone(),
        history: c.history_hotkey.clone(),
        paused: false,
        capture: None,
        down: vec![],
        send: Box::new(send),
    }));
    let k = keys.clone();
    std::thread::spawn(move || {
        if let Err(err) = run(k.clone()) {
            (k.lock().unwrap().send)(Event::Error(err.to_string()))
        }
    });
    keys
}
impl Keys {
    pub fn update(&mut self, c: &Config, paused: bool) {
        self.dict = c.hotkey.clone();
        self.history = c.history_hotkey.clone();
        self.paused = paused;
        self.capture = None;
        self.refresh()
    }
    pub fn capture(&mut self, history: bool) {
        self.capture = Some(history);
        self.refresh()
    }
    fn refresh(&self) {
        #[cfg(target_os = "linux")]
        let _ = grab(self);
    }
    fn key(&mut self, key: HotkeyKey, mut mods: Vec<Modifier>, pressed: bool) -> bool {
        if let Some(i) = self.down.iter().position(|v| v.0 == key) {
            if !pressed && self.down.remove(i).1 {
                (self.send)(Event::Action(Command::Stop))
            }
            return true;
        }
        if !pressed {
            return false;
        }
        mods.retain(|m| {
            !matches!(
                (key, *m),
                (RightAlt | RightOption, Alt) | (RightCtrl, Ctrl) | (RightShift, Shift)
            )
        });
        if let Some(history) = self.capture.take() {
            self.down.push((key, false));
            (self.send)(Event::Captured(
                history,
                HotkeyBinding {
                    key,
                    modifiers: mods,
                    mode: if history { Toggle } else { self.dict.mode },
                },
            ));
            return true;
        }
        if self.paused {
            return false;
        }
        let matches = |b: &HotkeyBinding| {
            b.key == key
                && b.modifiers.len() == mods.len()
                && mods.iter().all(|m| b.modifiers.contains(m))
        };
        let cmd = if self.history.as_ref().is_some_and(matches) {
            Command::History
        } else if matches(&self.dict) {
            if self.dict.mode == Hold {
                Command::Start
            } else {
                Command::Toggle
            }
        } else {
            return false;
        };
        self.down.push((key, cmd == Command::Start));
        (self.send)(Event::Action(cmd));
        true
    }
}
const KEYS: [HotkeyKey; 38] = [
    RightAlt, RightCtrl, RightShift, CapsLock, F8, F9, F10, F11, F12, Pause, ScrollLock, Space, A,
    B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
];
#[cfg(windows)]
const CODES: [u16; 38] = [
    165, 163, 161, 20, 119, 120, 121, 122, 123, 19, 145, 32, 65, 66, 67, 68, 69, 70, 71, 72, 73,
    74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90,
];
#[cfg(target_os = "linux")]
const CODES: [u16; 38] = [
    108, 105, 62, 66, 74, 75, 76, 95, 96, 127, 78, 65, 38, 56, 54, 40, 26, 41, 42, 43, 31, 44, 45,
    46, 58, 57, 32, 33, 24, 27, 39, 28, 30, 55, 25, 53, 29, 52,
];
#[cfg(target_os = "macos")]
const CODES: [u16; 38] = [
    61, 62, 60, 57, 100, 101, 109, 103, 111, 113, 107, 49, 0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40,
    37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
];
fn decode(code: u16) -> Option<HotkeyKey> {
    let k = KEYS[CODES.iter().position(|v| *v == code)?];
    Some(if cfg!(target_os = "macos") && k == RightAlt {
        RightOption
    } else {
        k
    })
}
#[cfg(windows)]
fn run(k: Handle) -> anyhow::Result<()> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };
    static HOOK: std::sync::OnceLock<Handle> = std::sync::OnceLock::new();
    use std::sync::atomic::{AtomicU32, Ordering};
    static CTRL_TIME: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn callback(code: i32, w: usize, l: isize) -> isize {
        if code >= 0 {
            let info = &*(l as *const KBDLLHOOKSTRUCT);
            if info.flags & LLKHF_INJECTED == 0 {
                if info.vkCode == VK_LCONTROL as u32 && info.flags & LLKHF_UP == 0 {
                    CTRL_TIME.store(info.time, Ordering::Relaxed);
                }
                // AltGr layouts can mark the companion left Ctrl scan code with 0x200.
                // Only consume that synthetic modifier when Koe owns Right Alt.
                if info.vkCode == VK_LCONTROL as u32 && info.scanCode & 0x200 != 0 {
                    let k = HOOK.get().unwrap().lock().unwrap();
                    if k.capture.is_some()
                        || (!k.paused
                            && std::iter::once(&k.dict)
                                .chain(k.history.iter())
                                .any(|b| b.key == RightAlt && b.modifiers.is_empty()))
                    {
                        return 1;
                    }
                }
                if let Some(key) = decode(info.vkCode as u16) {
                    let mut mods = vec![];
                    for (v, m) in [
                        (VK_CONTROL, Ctrl),
                        (VK_MENU, Alt),
                        (VK_SHIFT, Shift),
                        (VK_LWIN, Meta),
                    ] {
                        let companion = key == RightAlt
                            && m == Ctrl
                            && CTRL_TIME.load(Ordering::Relaxed) == info.time
                            && GetAsyncKeyState(VK_RCONTROL as i32) >= 0;
                        if !companion && GetAsyncKeyState(v as i32) < 0 {
                            mods.push(m)
                        }
                    }
                    if HOOK.get().unwrap().lock().unwrap().key(
                        key,
                        mods,
                        info.flags & LLKHF_UP == 0,
                    ) {
                        return 1;
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
    let _ = HOOK.set(k);
    unsafe {
        let h = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(callback),
            GetModuleHandleW(null_mut()),
            0,
        );
        if h.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(h);
    }
    Ok(())
}
#[cfg(target_os = "linux")]
static X11: std::sync::OnceLock<x11rb::rust_connection::RustConnection> =
    std::sync::OnceLock::new();
#[cfg(target_os = "linux")]
fn grab(k: &Keys) -> anyhow::Result<()> {
    use x11rb::{connection::Connection, protocol::xproto::*};
    let Some(c) = X11.get() else { return Ok(()) };
    let root = c.setup().roots[0].root;
    c.ungrab_key(0u8, root, ModMask::ANY)?;
    c.ungrab_keyboard(0u32)?;
    if k.capture.is_some() {
        c.grab_keyboard(false, root, 0u32, GrabMode::ASYNC, GrabMode::ASYNC)?
            .reply()?;
    } else if !k.paused {
        for b in std::iter::once(&k.dict).chain(k.history.iter()) {
            let mask = b.modifiers.iter().fold(0u16, |v, m| {
                v | match m {
                    Ctrl => 4,
                    Alt => 8,
                    Shift => 1,
                    Meta => 64,
                }
            });
            if let Some(i) = KEYS.iter().position(|key| *key == b.key) {
                for locks in [0, 2, 16, 18] {
                    c.grab_key(
                        false,
                        root,
                        ModMask::from(mask | locks),
                        CODES[i] as u8,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )?
                    .check()?;
                }
            }
        }
    }
    c.flush()?;
    Ok(())
}
#[cfg(target_os = "linux")]
fn run(k: Handle) -> anyhow::Result<()> {
    use x11rb::{connection::Connection, protocol::Event as XEvent};
    anyhow::ensure!(
        std::env::var_os("WAYLAND_DISPLAY").is_none(),
        "Wayland · назначьте системный хоткей koe trigger"
    );
    let (c, _) = x11rb::connect(None)?;
    let _ = X11.set(c);
    grab(&k.lock().unwrap())?;
    let c = X11.get().unwrap();
    loop {
        let ev = c.wait_for_event()?;
        let down = matches!(ev, XEvent::KeyPress(_));
        if let XEvent::KeyPress(e) | XEvent::KeyRelease(e) = ev {
            if let Some(key) = decode(e.detail.into()) {
                let mods = [(4, Ctrl), (8, Alt), (1, Shift), (64, Meta)]
                    .into_iter()
                    .filter_map(|(bit, m)| (u16::from(e.state) & bit != 0).then_some(m))
                    .collect();
                k.lock().unwrap().key(key, mods, down);
            }
        }
    }
}
#[cfg(target_os = "macos")]
fn run(k: Handle) -> anyhow::Result<()> {
    use core_foundation::runloop::*;
    use core_graphics::event::*;
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    anyhow::ensure!(
        unsafe { AXIsProcessTrusted() },
        "Разрешите Koe доступ в Accessibility"
    );
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![
            CGEventType::KeyDown,
            CGEventType::KeyUp,
            CGEventType::FlagsChanged,
        ],
        move |_, ty, e| {
            let code = e.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
            if let Some(key) = decode(code as _) {
                let mut k = k.lock().unwrap();
                let down = if matches!(ty, CGEventType::FlagsChanged) {
                    !k.down.iter().any(|v| v.0 == key)
                } else {
                    matches!(ty, CGEventType::KeyDown)
                };
                let flags = e.get_flags().bits();
                let mods = [(18, Ctrl), (19, Alt), (17, Shift), (20, Meta)]
                    .into_iter()
                    .filter_map(|(bit, m)| (flags & (1u64 << bit) != 0).then_some(m))
                    .collect();
                if k.key(key, mods, down) {
                    e.set_type(CGEventType::Null);
                    return None;
                }
            }
            None
        },
    )
    .map_err(|_| anyhow::anyhow!("Проверьте Accessibility"))?;
    let src = tap
        .mach_port
        .create_runloop_source(0)
        .map_err(|_| anyhow::anyhow!("CGEventTap"))?;
    unsafe { CFRunLoop::get_current().add_source(&src, kCFRunLoopCommonModes) }
    tap.enable();
    CFRunLoop::run_current();
    Ok(())
}
#[test]
fn repeat_and_history() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut k = Keys {
        dict: HotkeyBinding {
            key: F8,
            mode: Hold,
            modifiers: vec![],
        },
        history: Config::default().history_hotkey,
        paused: false,
        capture: None,
        down: vec![],
        send: Box::new(move |e| {
            if let Event::Action(c) = e {
                tx.send(c).unwrap()
            }
        }),
    };
    for down in [true, true, false] {
        assert!(k.key(F8, vec![], down))
    }
    k.key(H, vec![Alt, Ctrl], true);
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [Command::Start, Command::Stop, Command::History]
    );
    let c = Config {
        hotkey: HotkeyBinding {
            key: Space,
            modifiers: vec![Ctrl, Shift],
            mode: Toggle,
        },
        ..Default::default()
    };
    k.update(&c, false);
    for down in [true, true, false, true, false] {
        assert!(k.key(Space, vec![Shift, Ctrl], down));
    }
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [Command::Toggle, Command::Toggle]
    );
    k.update(&c, true);
    assert!(!k.key(Space, vec![Ctrl, Shift], true));
}
