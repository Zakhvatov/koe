use anyhow::{bail, ensure, Context, Result};
use koe_core::config::*;
use serde_json::{json, Value};

const HOTKEY: &str = concat!(
    "[Ctrl+][Alt+][Shift+][Meta+]",
    "LeftAlt|RightAlt|LeftOption|RightOption|LeftCtrl|RightCtrl|LeftShift|RightShift|LeftMeta|RightMeta|",
    "F1..F12|Digit0..Digit9|A..Z|CapsLock|Space|Tab|Grave|Insert|Delete|Home|End|PageUp|PageDown|Pause|",
    "ScrollLock|Minus|Equal|BracketLeft|BracketRight|Backslash|Semicolon|Quote|Comma|Period|Slash|Mouse4|Mouse5"
);
const KEYS: &[(&str, &str, &str)] = &[
    ("language", "string", "ru|en|uk"),
    ("beam", "integer", "1..8"),
    ("threads", "integer", "0..8|auto"),
    (
        "paste_mode",
        "string",
        "auto_paste_restore|auto_paste_keep_clipboard|copy_only",
    ),
    ("paste_delay_ms", "integer", "0..9223372036854775807"),
    (
        "restore_clipboard_delay_ms",
        "integer",
        "0..9223372036854775807",
    ),
    ("hotkey", "string", HOTKEY),
    ("hotkey.mode", "string", "hold|toggle"),
    ("history_hotkey", "string", "hotkey|none|off"),
    ("input_device", "string", "name|default|none"),
    ("context_window_title", "boolean", "true|false"),
    ("context_vocab", "string", "comma or newline separated"),
    ("context_score", "number", "0..5"),
    ("overlay.position", "string", "bottom_center|top_center"),
    ("overlay.theme", "string", "system|dark|light"),
    ("overlay.show_window_ctx", "boolean", "true|false"),
    ("overlay.show_timer", "boolean", "true|false"),
    ("overlay.done_flash_ms", "integer", "0..9223372036854775807"),
    ("autostart", "boolean", "true|false"),
    ("server.enabled", "boolean", "true|false"),
    ("server.port", "integer", "1024..65535"),
    (
        "server.api_key",
        "string",
        "Bearer key, empty|off|none to disable",
    ),
    ("server.save_to_history", "boolean", "true|false"),
    ("save_history", "boolean", "true|false"),
    ("save_audio_recordings", "boolean", "true|false"),
    ("history_limit", "integer", "10..500"),
    ("auto_check_updates", "boolean", "true|false"),
    ("update_repo", "string", "owner/repo"),
    ("polishing.enabled", "boolean", "true|false"),
    (
        "polishing.mode",
        "string",
        "PunctuationAndFillers|PunctuationOnly|Formal|Off",
    ),
    ("polishing.model", "string", "Qwen3_4B|Tlite21"),
    ("polishing.device", "string", "AutoGpu|Cpu"),
    ("polishing.idle_unload_minutes", "integer", "0..4294967295"),
    ("polishing.external_enabled", "boolean", "true|false"),
    (
        "polishing.external_url",
        "string",
        "OpenAI-compatible base URL",
    ),
    ("polishing.external_model", "string", "model id"),
    ("polishing.external_api_key", "string", "Bearer key"),
];
pub fn keys() -> Value {
    json!(KEYS
        .iter()
        .map(|(key, ty, allowed)| json!({"key":key,"type":ty,"allowed":allowed}))
        .collect::<Vec<_>>())
}
pub fn binding(b: &HotkeyBinding) -> String {
    b.modifiers
        .iter()
        .map(|m| format!("{m:?}"))
        .chain([format!("{:?}", b.key)])
        .collect::<Vec<_>>()
        .join("+")
}
fn parse(s: &str, mode: ActivationMode) -> Result<HotkeyBinding> {
    let mut tokens = s.split('+').map(str::trim);
    let last = tokens.next_back().context("missing key")?;
    let key = serde_json::from_value(json!(last)).context("invalid hotkey")?;
    let mut modifiers = vec![];
    for m in tokens {
        let m = serde_json::from_value(json!(m)).context("invalid modifier")?;
        ensure!(!modifiers.contains(&m), "duplicate modifier");
        modifiers.push(m)
    }
    Ok(HotkeyBinding {
        key,
        modifiers,
        mode,
    })
}
pub fn get(c: &Config, k: &str) -> Result<Value> {
    Ok(match k {
        "hotkey" => json!(binding(&c.hotkey)),
        "history_hotkey" => json!(c.history_hotkey.as_ref().map(binding)),
        "hotkey.mode" => json!(match c.hotkey.mode {
            ActivationMode::Hold => "hold",
            ActivationMode::Toggle => "toggle",
        }),
        "paste_mode" => json!(match c.paste_mode {
            PasteMode::CopyOnly => "copy_only",
            PasteMode::AutoPasteRestore => "auto_paste_restore",
            PasteMode::AutoPasteKeepClipboard => "auto_paste_keep_clipboard",
        }),
        "overlay.theme" => json!(format!("{:?}", c.overlay.theme).to_lowercase()),
        "overlay.position" => json!(match c.overlay.position {
            Position::TopCenter => "top_center",
            Position::BottomCenter => "bottom_center",
        }),
        _ => {
            ensure!(KEYS.iter().any(|entry| entry.0 == k), "unknown key {k}");
            json!(c)
                .pointer(&format!("/{}", k.replace('.', "/")))
                .context("key")?
                .clone()
        }
    })
}
pub fn set(c: &mut Config, k: &str, s: &str) -> Result<()> {
    let (_, ty, allowed) = KEYS
        .iter()
        .find(|e| e.0 == k)
        .with_context(|| format!("unknown key {k}"))?;
    let invalid = || anyhow::anyhow!("{k}: expected {allowed}");
    match k {
        "hotkey" => c.hotkey = parse(s, c.hotkey.mode)?,
        "history_hotkey" => {
            c.history_hotkey = if matches!(s, "none" | "off") {
                None
            } else {
                Some(parse(s, ActivationMode::Toggle)?)
            }
        }
        "input_device" => {
            ensure!(!s.trim().is_empty(), "empty input device");
            c.input_device = (!matches!(s, "default" | "none")).then(|| s.into())
        }
        "hotkey.mode" => {
            c.hotkey.mode = match s {
                "hold" => ActivationMode::Hold,
                "toggle" => ActivationMode::Toggle,
                _ => return Err(invalid()),
            }
        }
        "paste_mode" => {
            c.paste_mode = match s {
                "auto_paste_keep_clipboard" => PasteMode::AutoPasteKeepClipboard,
                "auto_paste_restore" => PasteMode::AutoPasteRestore,
                "copy_only" => PasteMode::CopyOnly,
                _ => return Err(invalid()),
            }
        }
        "overlay.theme" => {
            c.overlay.theme = match s {
                "system" => Theme::System,
                "dark" => Theme::Dark,
                "light" => Theme::Light,
                _ => return Err(invalid()),
            }
        }
        "overlay.position" => {
            c.overlay.position = match s {
                "top_center" => Position::TopCenter,
                "bottom_center" => Position::BottomCenter,
                _ => return Err(invalid()),
            }
        }
        "update_repo" => {
            koe_core::updater::validate_repo(s)?;
            c.update_repo = s.into()
        }
        "language" => {
            ensure!(matches!(s, "ru" | "en" | "uk"), "language: ru|en|uk");
            c.language = s.into()
        }
        "context_vocab" => c.context_vocab = s.into(),
        "server.api_key" => {
            c.server.api_key = if matches!(s, "off" | "none") {
                String::new()
            } else {
                s.into()
            }
        }
        "context_score" => {
            let v = s.parse()?;
            ensure!((0.0..=5.).contains(&v), "score: 0..5");
            c.context_score = v
        }
        _ => {
            let mut value = json!(c);
            *value
                .pointer_mut(&format!("/{}", k.replace('.', "/")))
                .context("key")? = match *ty {
                "boolean" => json!(s.parse::<bool>()?),
                "string" if k.starts_with("polishing.") => json!(s),
                "integer" => {
                    let n = if k == "threads" && s == "auto" {
                        0
                    } else {
                        s.parse::<i64>()?
                    };
                    let valid = match k {
                        "threads" => (0..=8).contains(&n),
                        "beam" => (1..=8).contains(&n),
                        "history_limit" => (10..=500).contains(&n),
                        "server.port" => (1024..=65535).contains(&n),
                        _ => n >= 0,
                    };
                    if !valid {
                        return Err(invalid());
                    }
                    json!(n)
                }
                _ => bail!("unknown key {k}"),
            };
            *c = serde_json::from_value(value)?
        }
    }
    Ok(())
}

#[test]
fn config_keys() {
    let mut c = Config::default();
    for (k, _, _) in KEYS {
        let v = get(&c, k).unwrap();
        let s = if v.is_null() {
            "none".into()
        } else {
            v.as_str()
                .map(String::from)
                .unwrap_or_else(|| v.to_string())
        };
        set(&mut c, k, &s).unwrap();
    }
    assert_eq!(c, Config::default());
    for key in ["RightAlt", "Ctrl+Shift+Space", "F8"] {
        set(&mut c, "hotkey", key).unwrap();
        assert_eq!(get(&c, "hotkey").unwrap(), key)
    }
    for key in ["Ctrl+Ctrl+Space", "F20", "Ctrl+"] {
        assert!(set(&mut c, "hotkey", key).is_err())
    }
}
