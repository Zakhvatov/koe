use anyhow::{ensure, Result};
use arboard::Clipboard;
use koe_core::config::{Config, PasteMode::*};
use std::{sync::Mutex, thread::sleep, time::Duration};
static CLIP: Mutex<Option<Clipboard>> = Mutex::new(None);
pub fn paste(text: &str, c: &Config, target: Option<usize>) -> Result<()> {
    let mut guard = CLIP.lock().unwrap();
    if guard.is_none() {
        *guard = Some(Clipboard::new()?)
    }
    let clip = guard.as_mut().unwrap();
    let old = if c.paste_mode == AutoPasteRestore {
        clip.get_text().ok()
    } else {
        None
    };
    clip.set_text(text.to_owned())?;
    if c.paste_mode == CopyOnly {
        return Ok(());
    }
    sleep(Duration::from_millis(c.paste_delay_ms));
    if let Some(h) = target.filter(|h| *h != 0) {
        ensure!(
            crate::window::active().is_some_and(|w| w.handle == h),
            "Фокус изменился, фраза скопирована"
        )
    }
    ensure!(
        clip.get_text().as_deref().ok() == Some(text),
        "Буфер уже изменён"
    );
    inject()?;
    if let Some(old) = old {
        let expected = text.to_owned();
        let delay = Duration::from_millis(c.restore_clipboard_delay_ms);
        std::thread::spawn(move || {
            sleep(delay);
            if let Some(clip) = CLIP.lock().unwrap().as_mut() {
                if clip.get_text().ok().as_ref() == Some(&expected) {
                    let _ = clip.set_text(old);
                }
            }
        });
    }
    Ok(())
}
#[cfg(windows)]
pub(crate) const PASTE_INPUT: usize = 0x4b4f4501;
#[cfg(windows)]
fn inject() -> Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        let key = |vk, up| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: PASTE_INPUT,
                },
            },
        };
        let mut keys = vec![];
        for v in [
            VK_LMENU,
            VK_RMENU,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LWIN,
            VK_RWIN,
        ] {
            if GetAsyncKeyState(v as i32) < 0 {
                keys.push(key(v, true))
            }
        }
        keys.extend([
            key(VK_LCONTROL, false),
            key(VK_V, false),
            key(VK_V, true),
            key(VK_LCONTROL, true),
        ]);
        ensure!(
            SendInput(
                keys.len() as _,
                keys.as_ptr(),
                std::mem::size_of::<INPUT>() as _
            ) == keys.len() as u32,
            "SendInput заблокирован"
        );
        Ok(())
    }
}
#[cfg(target_os = "macos")]
fn inject() -> Result<()> {
    use core_graphics::{event::*, event_source::*};
    for down in [true, false] {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| anyhow::anyhow!("CGEventSource"))?;
        let e =
            CGEvent::new_keyboard_event(source, 9, down).map_err(|_| anyhow::anyhow!("CGEvent"))?;
        e.set_flags(CGEventFlags::CGEventFlagCommand);
        e.post(CGEventTapLocation::HID)
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn inject() -> Result<()> {
    use x11rb::{
        connection::Connection,
        protocol::{xproto::*, xtest::ConnectionExt as _},
    };
    let app = crate::window::active()
        .and_then(|w| w.app_name)
        .unwrap_or_default()
        .to_lowercase();
    let terminal = ["term", "konsole", "kitty", "alacritty", "tilix"]
        .iter()
        .any(|s| app.contains(s));
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ensure!(
            std::process::Command::new("wtype")
                .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
                .status()?
                .success(),
            "wtype"
        );
        return Ok(());
    }
    let (c, _) = x11rb::connect(None)?;
    let mut keys = vec![37];
    if terminal {
        keys.push(50)
    }
    keys.push(55);
    for &k in &keys {
        c.xtest_fake_input(KEY_PRESS_EVENT, k, 0, 0, 0, 0, 0)?;
    }
    for k in keys.into_iter().rev() {
        c.xtest_fake_input(KEY_RELEASE_EVENT, k, 0, 0, 0, 0, 0)?;
    }
    c.flush()?;
    Ok(())
}
