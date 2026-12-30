#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
#[derive(Debug, Default, Clone)]
pub struct ActiveWindow {
    pub title: String,
    pub app_name: Option<String>,
    pub monitor_rect: Option<Rect>,
    pub sensitive: bool,
    pub handle: usize,
}
pub fn active() -> Option<ActiveWindow> {
    let mut a = query()?;
    a.sensitive = sensitive(&a.title, a.app_name.as_deref().unwrap_or_default());
    if a.sensitive {
        a.title.clear()
    }
    Some(a)
}
fn sensitive(title: &str, app: &str) -> bool {
    let s = format!("{app} {title}")
        .to_lowercase()
        .replace([' ', '-', '_'], "");
    [
        "keepass",
        "1password",
        "bitwarden",
        "enpass",
        "protonpass",
        "dashlane",
    ]
    .iter()
    .any(|v| s.contains(v))
}
#[test]
fn privacy() {
    for s in [
        "Bitwarden.exe",
        "KeePassXC",
        "1Password",
        "Enpass",
        "Proton Pass",
        "dashlane",
    ] {
        assert!(sensitive(s, "") && sensitive("", s))
    }
    assert!(!sensitive("GitLab", "Chrome"))
}
#[cfg(windows)]
fn query() -> Option<ActiveWindow> {
    use windows_sys::Win32::{
        Foundation::CloseHandle, Graphics::Gdi::*, System::Threading::*, UI::WindowsAndMessaging::*,
    };
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return None;
        }
        let mut title = [0u16; 1024];
        let n = GetWindowTextW(h, title.as_mut_ptr(), 1024);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut app_name = None;
        if !p.is_null() {
            let mut path = [0u16; 2048];
            let mut len = 2048;
            if QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut len) != 0 {
                app_name = String::from_utf16_lossy(&path[..len as usize])
                    .rsplit('\\')
                    .next()
                    .map(str::to_owned)
            }
            CloseHandle(p);
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as _;
        let monitor_rect =
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
                let r = info.rcWork;
                Some(Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                })
            } else {
                None
            };
        Some(ActiveWindow {
            title: String::from_utf16_lossy(&title[..n as usize]),
            app_name,
            monitor_rect,
            handle: h as _,
            sensitive: false,
        })
    }
}
#[cfg(windows)]
pub fn focus(h: usize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe { h != 0 && (GetForegroundWindow() == h as _ || SetForegroundWindow(h as _) != 0) }
}
#[cfg(target_os = "linux")]
fn query() -> Option<ActiveWindow> {
    use x11rb::{connection::Connection, protocol::xproto::*};
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return None;
    }
    let (c, i) = x11rb::connect(None).ok()?;
    let root = c.setup().roots[i].root;
    let prop = |w: u32, name: &[u8]| {
        let atom = c.intern_atom(false, name).ok()?.reply().ok()?.atom;
        c.get_property(false, w, atom, AtomEnum::ANY, 0, 1024)
            .ok()?
            .reply()
            .ok()
    };
    let w = prop(root, b"_NET_ACTIVE_WINDOW")?.value32()?.next()?;
    let string =
        |name: &[u8]| prop(w, name).map(|p| String::from_utf8_lossy(&p.value).replace('\0', " "));
    Some(ActiveWindow {
        handle: w as _,
        title: string(b"_NET_WM_NAME").unwrap_or_default(),
        app_name: string(b"WM_CLASS"),
        ..Default::default()
    })
}
#[cfg(target_os = "linux")]
pub fn focus(h: usize) -> bool {
    use x11rb::{connection::Connection, protocol::xproto::*};
    if h == 0 {
        return std::env::var_os("WAYLAND_DISPLAY").is_some();
    }
    let Ok((c, i)) = x11rb::connect(None) else {
        return false;
    };
    let root = c.setup().roots[i].root;
    let Ok(atom) = c.intern_atom(false, b"_NET_ACTIVE_WINDOW") else {
        return false;
    };
    let Ok(a) = atom.reply() else { return false };
    let ev = ClientMessageEvent::new(32, h as u32, a.atom, [2, 0, 0, 0, 0]);
    let sent = c
        .send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            ev,
        )
        .is_ok();
    sent && c.flush().is_ok()
}
#[cfg(target_os = "macos")]
fn query() -> Option<ActiveWindow> {
    use core_foundation::{
        base::TCFType, dictionary::CFDictionary, number::CFNumber, string::CFString,
    };
    use core_graphics::window::*;
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    unsafe {
        let ws: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: *mut Object = msg_send![ws, frontmostApplication];
        if app.is_null() {
            return None;
        }
        let pid: i32 = msg_send![app, processIdentifier];
        let name: *mut Object = msg_send![app, localizedName];
        let ptr: *const std::ffi::c_char = msg_send![name, UTF8String];
        let app_name =
            (!ptr.is_null()).then(|| std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned());
        let mut active = ActiveWindow {
            handle: pid as usize,
            app_name,
            ..Default::default()
        };
        if let Some(list) = copy_window_info(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
            0,
        ) {
            for raw in list.iter() {
                let dict: CFDictionary = CFDictionary::wrap_under_get_rule(*raw as _);
                let number = |key: &str| {
                    dict.find(CFString::new(key).as_concrete_TypeRef() as *const std::ffi::c_void)
                        .and_then(|v| CFNumber::wrap_under_get_rule(*v as _).to_i32())
                };
                if number("kCGWindowOwnerPID") == Some(pid) && number("kCGWindowLayer") == Some(0) {
                    if let Some(v) = dict.find(CFString::new("kCGWindowName").as_concrete_TypeRef()
                        as *const std::ffi::c_void)
                    {
                        active.title = CFString::wrap_under_get_rule(*v as _).to_string()
                    }
                    break;
                }
            }
        }
        Some(active)
    }
}
#[cfg(target_os = "macos")]
pub fn focus(h: usize) -> bool {
    use objc::{
        class, msg_send,
        runtime::{Object, BOOL, YES},
        sel, sel_impl,
    };
    unsafe {
        let app: *mut Object = msg_send![class!(NSRunningApplication),runningApplicationWithProcessIdentifier:h as i32];
        let ok: BOOL = msg_send![app,activateWithOptions:2usize];
        ok == YES
    }
}
