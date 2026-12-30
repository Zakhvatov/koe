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
    Preview(Vec<Modifier>),
    Cancelled,
    Captured(bool, HotkeyBinding),
    Error(String),
}
pub struct Keys {
    dict: HotkeyBinding,
    history: Option<HotkeyBinding>,
    pub paused: bool,
    capture: Option<bool>,
    pending: Vec<HotkeyKey>,
    escape_down: bool,
    #[cfg(windows)]
    altgr: AltGr,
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
        pending: Vec::new(),
        escape_down: false,
        #[cfg(windows)]
        altgr: Default::default(),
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
        self.refresh()
    }
    pub fn capture(&mut self, history: bool) {
        self.pending.clear();
        self.capture = Some(history);
        self.refresh()
    }
    pub fn cancel(&mut self) {
        self.pending.clear();
        if self.capture.take().is_some() {
            self.end_capture();
            (self.send)(Event::Cancelled);
        }
    }
    fn end_capture(&mut self) {
        // X11 won't deliver the corresponding releases once we have
        // ungrabbed the keyboard. Leave no stale capture keys behind.
        #[cfg(target_os = "linux")]
        if X11.get().is_some() {
            self.down.retain(|(_, hold)| *hold);
            self.escape_down = false;
        }
        self.refresh();
    }
    fn escape(&mut self, pressed: bool) -> bool {
        if !pressed {
            return std::mem::take(&mut self.escape_down);
        }
        if self.capture.is_some() {
            self.escape_down = true;
            self.cancel();
        }
        self.escape_down
    }
    fn refresh(&self) {
        #[cfg(target_os = "linux")]
        if let Err(e) = grab(self) {
            (self.send)(Event::Error(e.to_string()));
        }
    }
    fn key(&mut self, key: HotkeyKey, mut mods: Vec<Modifier>, pressed: bool) -> bool {
        if let Some(i) = self.down.iter().position(|v| v.0 == key) {
            if !pressed {
                if self.down.remove(i).1 {
                    (self.send)(Event::Action(Command::Stop));
                } else if self.capture.is_some() && self.pending.contains(&key) {
                    self.pending.retain(|&k| k != key);
                    self.commit(key, self.modifiers());
                }
            }
            return true;
        }
        if !pressed {
            return false;
        }
        if self.capture.is_some() {
            self.down.push((key, false));
            if modifier(key).is_some() {
                self.pending.push(key);
                (self.send)(Event::Preview(self.modifiers()));
            } else {
                // Capture swallows modifiers, so the OS key state may not contain them.
                for m in self.modifiers() {
                    if !mods.contains(&m) {
                        mods.push(m)
                    }
                }
                self.commit(key, mods);
            }
            return true;
        }
        mods.retain(|&m| Some(m) != modifier(key));
        if self.paused {
            return false;
        }
        let matches = |b: &HotkeyBinding| {
            physical(b.key) == physical(key)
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
    fn modifiers(&self) -> Vec<Modifier> {
        let mut mods = Vec::new();
        for m in self.pending.iter().copied().filter_map(modifier) {
            if !mods.contains(&m) {
                mods.push(m)
            }
        }
        mods
    }
    fn commit(&mut self, key: HotkeyKey, mut modifiers: Vec<Modifier>) {
        modifiers.retain(|&m| Some(m) != modifier(key));
        let history = self.capture.take().unwrap();
        self.pending.clear();
        (self.send)(Event::Captured(
            history,
            HotkeyBinding {
                key,
                modifiers,
                mode: if history { Toggle } else { self.dict.mode },
            },
        ));
        self.end_capture();
    }
}
fn physical(key: HotkeyKey) -> HotkeyKey {
    match key {
        LeftOption => LeftAlt,
        RightOption => RightAlt,
        k => k,
    }
}
fn modifier(key: HotkeyKey) -> Option<Modifier> {
    Some(match physical(key) {
        LeftCtrl | RightCtrl => Ctrl,
        LeftShift | RightShift => Shift,
        LeftMeta | RightMeta => Meta,
        LeftAlt | RightAlt => Alt,
        _ => return None,
    })
}
// Windows VK, X11 keycode, macOS hardware keycode.
macro_rules! keymap {
    ($($key:ident:$vk:literal,$x:literal,$mac:literal;)*)=>{
        const CODES:&[(HotkeyKey,u16)]=&[$(($key, {
            #[cfg(windows)] { $vk }
            #[cfg(target_os="linux")] { $x }
            #[cfg(target_os="macos")] { $mac }
        })),*];
    }
}
keymap! {
    LeftAlt:164,64,58; RightAlt:165,108,61; LeftCtrl:162,37,59; RightCtrl:163,105,62;
    LeftShift:160,50,56; RightShift:161,62,60; LeftMeta:91,133,55; RightMeta:92,134,54;
    F1:112,67,122; F2:113,68,120; F3:114,69,99; F4:115,70,118; F5:116,71,96; F6:117,72,97;
    F7:118,73,98; F8:119,74,100; F9:120,75,101; F10:121,76,109; F11:122,95,103; F12:123,96,111;
    Digit0:48,19,29; Digit1:49,10,18; Digit2:50,11,19; Digit3:51,12,20; Digit4:52,13,21;
    Digit5:53,14,23; Digit6:54,15,22; Digit7:55,16,26; Digit8:56,17,28; Digit9:57,18,25;
    A:65,38,0; B:66,56,11; C:67,54,8; D:68,40,2; E:69,26,14; F:70,41,3; G:71,42,5;
    H:72,43,4; I:73,31,34; J:74,44,38; K:75,45,40; L:76,46,37; M:77,58,46; N:78,57,45;
    O:79,32,31; P:80,33,35; Q:81,24,12; R:82,27,15; S:83,39,1; T:84,28,17; U:85,30,32;
    V:86,55,9; W:87,25,13; X:88,53,7; Y:89,29,16; Z:90,52,6;
    CapsLock:20,66,57; Space:32,65,49; Tab:9,23,48; Grave:192,49,50; Insert:45,118,114; Delete:46,119,117;
    Home:36,110,115; End:35,115,119; PageUp:33,112,116; PageDown:34,117,121; Pause:19,127,113; ScrollLock:145,78,107;
    Minus:189,20,27; Equal:187,21,24; BracketLeft:219,34,33; BracketRight:221,35,30; Backslash:220,51,42;
    Semicolon:186,47,41; Quote:222,48,39; Comma:188,59,43; Period:190,60,47; Slash:191,61,44;
}
fn decode(code: u16) -> Option<HotkeyKey> {
    let &(key, _) = CODES.iter().find(|(_, v)| *v == code)?;
    #[cfg(target_os = "macos")]
    let key = match key {
        LeftAlt => LeftOption,
        RightAlt => RightOption,
        k => k,
    };
    Some(key)
}
#[cfg(windows)]
#[derive(Default)]
struct AltGr {
    ctrl_time: Option<u32>,
    companion: bool,
}
#[cfg(windows)]
impl Keys {
    fn windows_key(
        &mut self,
        key: HotkeyKey,
        scan: u32,
        time: u32,
        pressed: bool,
        mut mods: Vec<Modifier>,
        right_ctrl: bool,
    ) -> bool {
        if key == LeftCtrl {
            self.altgr.ctrl_time = pressed.then_some(time);
            if scan & 0x200 != 0 {
                self.altgr.companion = pressed;
                return self.capture.is_some()
                    || (!self.paused
                        && std::iter::once(&self.dict)
                            .chain(self.history.iter())
                            .any(|b| physical(b.key) == RightAlt));
            }
            if !pressed {
                self.altgr.companion = false;
            }
        }
        if key == RightAlt && pressed && self.altgr.ctrl_time.take() == Some(time) {
            self.altgr.companion = true;
            self.pending.retain(|&v| v != LeftCtrl);
        }
        if self.altgr.companion && !right_ctrl {
            mods.retain(|&m| m != Ctrl);
        }
        self.key(key, mods, pressed)
    }
}
#[cfg(windows)]
static HOOK: std::sync::OnceLock<Handle> = std::sync::OnceLock::new();

/// Handle input delivered to our own UI when a desktop does not forward
/// it to the low-level hook. Events eaten by the hook never reach here.
#[cfg(windows)]
pub fn window_message(msg: &windows_sys::Win32::UI::WindowsAndMessaging::MSG) -> bool {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let pressed = match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_XBUTTONDOWN => true,
        WM_KEYUP | WM_SYSKEYUP | WM_XBUTTONUP => false,
        _ => return false,
    };
    let Some(handle) = HOOK.get() else {
        return false;
    };
    let mut keys = handle.lock().unwrap();
    if keys.capture.is_none() && !keys.escape_down && keys.down.is_empty() {
        return false;
    }
    let scan = ((msg.lParam >> 16) & 255) as u32;
    let extended = msg.lParam & (1 << 24) != 0;
    let key = if matches!(msg.message, WM_XBUTTONDOWN | WM_XBUTTONUP) {
        match (msg.wParam >> 16) as u16 {
            XBUTTON1 => Mouse4,
            XBUTTON2 => Mouse5,
            _ => return false,
        }
    } else {
        match msg.wParam as u16 {
            VK_ESCAPE => return keys.escape(pressed),
            VK_SHIFT => {
                if scan == 0x36 {
                    RightShift
                } else {
                    LeftShift
                }
            }
            VK_CONTROL => {
                if extended {
                    RightCtrl
                } else {
                    LeftCtrl
                }
            }
            VK_MENU => {
                if extended {
                    RightAlt
                } else {
                    LeftAlt
                }
            }
            vk => match decode(vk) {
                Some(k) => k,
                None => return false,
            },
        }
    };
    if keys.capture.is_none() && !keys.down.iter().any(|v| v.0 == key) {
        return false;
    }
    let right_ctrl = keys.pending.contains(&RightCtrl);
    keys.windows_key(key, scan, msg.time, pressed, vec![], right_ctrl)
}

#[cfg(windows)]
fn run(k: Handle) -> anyhow::Result<()> {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    unsafe fn modifiers() -> Vec<Modifier> {
        [
            (VK_CONTROL, Ctrl),
            (VK_MENU, Alt),
            (VK_SHIFT, Shift),
            (VK_LWIN, Meta),
            (VK_RWIN, Meta),
        ]
        .into_iter()
        .fold(vec![], |mut v, (vk, m)| {
            if GetAsyncKeyState(vk as i32) < 0 && !v.contains(&m) {
                v.push(m)
            }
            v
        })
    }
    unsafe extern "system" fn callback(code: i32, w: usize, l: isize) -> isize {
        if code >= 0 {
            let info = &*(l as *const KBDLLHOOKSTRUCT);
            if info.dwExtraInfo == crate::paste::PASTE_INPUT {
                return CallNextHookEx(null_mut(), code, w, l);
            }
            let mut k = HOOK.get().unwrap().lock().unwrap();
            let pressed = info.flags & LLKHF_UP == 0;
            if info.vkCode == VK_ESCAPE as u32 {
                if k.escape(pressed) {
                    return 1;
                }
            } else if let Some(key) = decode(info.vkCode as u16) {
                if k.windows_key(
                    key,
                    info.scanCode,
                    info.time,
                    pressed,
                    modifiers(),
                    GetAsyncKeyState(VK_RCONTROL as i32) < 0,
                ) {
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
    unsafe extern "system" fn mouse(code: i32, w: usize, l: isize) -> isize {
        if code >= 0 && matches!(w as u32, WM_XBUTTONDOWN | WM_XBUTTONUP) {
            let info = &*(l as *const MSLLHOOKSTRUCT);
            let key = match (info.mouseData >> 16) as u16 {
                XBUTTON1 => Some(Mouse4),
                XBUTTON2 => Some(Mouse5),
                _ => None,
            };
            if let Some(key) = key {
                if HOOK.get().unwrap().lock().unwrap().key(
                    key,
                    modifiers(),
                    w as u32 == WM_XBUTTONDOWN,
                ) {
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
    let _ = HOOK.set(k);
    unsafe {
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(callback), null_mut(), 0);
        if h.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), null_mut(), 0);
        if mouse_hook.is_null() {
            let err = std::io::Error::last_os_error();
            (HOOK.get().unwrap().lock().unwrap().send)(Event::Error(err.to_string()));
        }
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !mouse_hook.is_null() {
            UnhookWindowsHookEx(mouse_hook);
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
            if let Some(&(_, code)) = CODES.iter().find(|(key, _)| *key == physical(b.key)) {
                for locks in [0, 2, 16, 18] {
                    c.grab_key(
                        false,
                        root,
                        ModMask::from(mask | locks),
                        code as u8,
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
            if e.detail == 9 {
                k.lock().unwrap().escape(down);
            }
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
            if code == 53 && k.lock().unwrap().escape(matches!(ty, CGEventType::KeyDown)) {
                e.set_type(CGEventType::Null);
                return None;
            }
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
        pending: Vec::new(),
        escape_down: false,
        #[cfg(windows)]
        altgr: Default::default(),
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
#[cfg(test)]
mod tests {
    use super::*;
    fn recorder() -> (Keys, std::sync::mpsc::Receiver<Event>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let c = Config::default();
        let mut keys = Keys {
            dict: c.hotkey,
            history: c.history_hotkey,
            paused: false,
            capture: None,
            pending: vec![],
            escape_down: false,
            #[cfg(windows)]
            altgr: Default::default(),
            down: vec![],
            send: Box::new(move |e| tx.send(e).unwrap()),
        };
        keys.capture(false);
        (keys, rx)
    }
    fn captured(rx: &std::sync::mpsc::Receiver<Event>) -> HotkeyBinding {
        rx.try_iter()
            .find_map(|e| {
                if let Event::Captured(false, b) = e {
                    Some(b)
                } else {
                    None
                }
            })
            .unwrap()
    }
    #[test]
    fn release_modifier_or_cancel() {
        for key in [
            RightAlt,
            LeftAlt,
            LeftCtrl,
            RightShift,
            LeftMeta,
            RightOption,
        ] {
            let (mut k, rx) = recorder();
            assert!(k.key(key, vec![], true));
            assert!(matches!(rx.try_recv(), Ok(Event::Preview(_))));
            k.update(&Config::default(), false);
            assert!(k.key(key, vec![], false));
            assert_eq!(
                captured(&rx),
                HotkeyBinding {
                    key,
                    modifiers: vec![],
                    mode: Hold
                }
            );
            k.capture(false);
            k.key(key, vec![], true);
            assert!(k.escape(true) && k.escape(false));
            assert!(k.key(key, vec![], false));
            assert!(rx
                .try_iter()
                .all(|e| matches!(e, Event::Preview(_) | Event::Cancelled)));
            assert!(!k.escape(true));
        }
    }
    #[test]
    fn combos_and_mouse() {
        for (prefix, key, mods) in [
            (vec![LeftCtrl, LeftShift], Space, vec![Ctrl, Shift]),
            (vec![RightCtrl], H, vec![Ctrl]),
            (vec![RightCtrl], Mouse4, vec![Ctrl]),
            (vec![], Mouse5, vec![]),
            (vec![], F4, vec![]),
        ] {
            let (mut k, rx) = recorder();
            for &m in &prefix {
                k.key(m, vec![], true);
            }
            assert!(k.key(key, vec![], true));
            let b = captured(&rx);
            assert_eq!(
                b,
                HotkeyBinding {
                    key,
                    modifiers: mods.clone(),
                    mode: Hold
                }
            );
            k.dict = b;
            for &m in &prefix {
                k.key(m, vec![], false);
            }
            k.key(key, vec![], false);
            for mode in [Hold, Toggle] {
                k.dict.mode = mode;
                for d in [true, true, false] {
                    assert!(k.key(key, mods.clone(), d));
                }
            }
            assert!(matches!(rx.try_recv(), Ok(Event::Action(Command::Start))));
            assert!(matches!(rx.try_recv(), Ok(Event::Action(Command::Stop))));
            assert!(matches!(rx.try_recv(), Ok(Event::Action(Command::Toggle))));
            assert!(rx.try_recv().is_err());
        }
    }
    #[cfg(windows)]
    #[test]
    fn altgr_companion() {
        for (scan, time) in [(0x21d, 10), (0x1d, 9)] {
            let (mut k, rx) = recorder();
            k.windows_key(LeftCtrl, scan, 9, true, vec![], false);
            k.windows_key(RightAlt, 56, time, true, vec![Ctrl], false);
            k.windows_key(LeftCtrl, scan, 11, false, vec![Alt], false);
            k.windows_key(RightAlt, 56, 11, false, vec![Ctrl], false);
            let b = captured(&rx);
            assert_eq!((b.key, b.modifiers), (RightAlt, vec![]));
        }
    }
}
