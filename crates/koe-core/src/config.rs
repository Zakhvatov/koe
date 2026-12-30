use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

macro_rules! choices {($name:ident:$($v:ident),*)=>{
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub enum $name {$($v),*}
}}
choices!(HotkeyKey:
    LeftAlt,RightAlt,LeftOption,RightOption,LeftCtrl,RightCtrl,LeftShift,RightShift,LeftMeta,RightMeta,
    F1,F2,F3,F4,F5,F6,F7,F8,F9,F10,F11,F12,Digit0,Digit1,Digit2,Digit3,Digit4,Digit5,Digit6,Digit7,Digit8,Digit9,
    A,B,C,D,E,F,G,H,I,J,K,L,M,N,O,P,Q,R,S,T,U,V,W,X,Y,Z,
    CapsLock,Space,Tab,Grave,Insert,Delete,Home,End,PageUp,PageDown,Pause,ScrollLock,Minus,Equal,
    BracketLeft,BracketRight,Backslash,Semicolon,Quote,Comma,Period,Slash,Mouse4,Mouse5);
choices!(Modifier:Ctrl,Alt,Shift,Meta);
choices!(ActivationMode:Hold,Toggle);
choices!(Theme:System,Dark,Light);
choices!(Position:BottomCenter,TopCenter);
choices!(PasteMode:AutoPasteRestore,AutoPasteKeepClipboard,CopyOnly);
choices!(PolishMode:PunctuationAndFillers,PunctuationOnly,Formal,Off);
choices!(PolishModel:Qwen3_4B,Tlite21);
choices!(PolishDevice:AutoGpu,Cpu);
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub key: HotkeyKey,
    pub modifiers: Vec<Modifier>,
    pub mode: ActivationMode,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub position: Position,
    pub theme: Theme,
    pub show_window_ctx: bool,
    pub show_timer: bool,
    pub done_flash_ms: u64,
}
impl Default for Overlay {
    fn default() -> Self {
        Self {
            position: Position::BottomCenter,
            theme: Theme::System,
            show_window_ctx: true,
            show_timer: true,
            done_flash_ms: 900,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Polishing {
    pub enabled: bool,
    pub mode: PolishMode,
    pub model: PolishModel,
    pub device: PolishDevice,
    pub idle_unload_minutes: u32,
    pub external_enabled: bool,
    pub external_url: String,
    pub external_model: String,
    pub external_api_key: String,
}
impl Default for Polishing {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: PolishMode::PunctuationAndFillers,
            model: PolishModel::Qwen3_4B,
            device: PolishDevice::AutoGpu,
            idle_unload_minutes: 5,
            external_enabled: false,
            external_url: String::new(),
            external_model: String::new(),
            external_api_key: String::new(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub enabled: bool,
    pub port: u16,
    pub api_key: String,
    pub save_to_history: bool,
}
impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 2610,
            api_key: String::new(),
            save_to_history: true,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    pub hotkey: HotkeyBinding,
    pub history_hotkey: Option<HotkeyBinding>,
    pub language: String,
    pub beam: usize,
    pub threads: usize,
    pub paste_mode: PasteMode,
    pub paste_delay_ms: u64,
    pub restore_clipboard_delay_ms: u64,
    pub context_window_title: bool,
    pub context_vocab: String,
    pub context_score: f32,
    pub overlay: Overlay,
    pub input_device: Option<String>,
    pub auto_check_updates: bool,
    pub update_repo: String,
    pub autostart: bool,
    pub save_history: bool,
    pub history_limit: usize,
    pub save_audio_recordings: bool,
    pub polishing: Polishing,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: HotkeyBinding {
                key: if cfg!(target_os = "macos") {
                    HotkeyKey::RightOption
                } else {
                    HotkeyKey::RightAlt
                },
                modifiers: vec![],
                mode: ActivationMode::Hold,
            },
            history_hotkey: Some(HotkeyBinding {
                key: HotkeyKey::H,
                modifiers: vec![Modifier::Ctrl, Modifier::Alt],
                mode: ActivationMode::Toggle,
            }),
            language: "ru".into(),
            beam: 4,
            threads: 0,
            paste_mode: PasteMode::AutoPasteRestore,
            paste_delay_ms: 40,
            restore_clipboard_delay_ms: 220,
            context_window_title: true,
            context_vocab: String::new(),
            context_score: 1.5,
            overlay: Overlay::default(),
            input_device: None,
            auto_check_updates: true,
            update_repo: "d0kur0/koe".into(),
            autostart: false,
            server: ServerConfig::default(),
            save_history: true,
            history_limit: 50,
            save_audio_recordings: true,
            polishing: Polishing::default(),
        }
    }
}
#[derive(Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub models: PathBuf,
}
impl Paths {
    pub fn new(config: Option<PathBuf>, models: Option<PathBuf>) -> Result<Self> {
        let dirs = directories::ProjectDirs::from("dev", "koe", "Koe")
            .ok_or_else(|| anyhow::anyhow!("Нет домашнего каталога"))?;
        let config = config.or_else(|| std::env::var_os("KOE_CONFIG_DIR").map(Into::into));
        let data = config
            .clone()
            .unwrap_or_else(|| dirs.data_local_dir().into());
        let models = models
            .or_else(|| std::env::var_os("KOE_MODELS_DIR").map(Into::into))
            .unwrap_or_else(|| {
                #[cfg(windows)]
                if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                    return PathBuf::from(base).join("Koe").join("models");
                }
                dirs.data_local_dir().join("models")
            });
        Ok(Self {
            data,
            models,
            config: config
                .as_deref()
                .unwrap_or(dirs.config_dir())
                .join("config.toml"),
        })
    }
}
pub fn atomic(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
impl Config {
    fn validate(&self) -> Result<()> {
        ensure!(self.server.port >= 1024, "server.port: 1024..65535");
        ensure!(
            matches!(self.language.as_str(), "ru" | "en" | "uk")
                && (1..=8).contains(&self.beam)
                && (0.0..=5.).contains(&self.context_score)
                && self.history_limit > 0
                && self.threads <= 256,
            "Некорректный config.toml"
        );
        Ok(())
    }
    pub fn load(p: &Path) -> Result<Self> {
        if !p.try_exists()? {
            return Ok(Self::default());
        }
        let mut table: toml::Table = toml::from_str(&fs::read_to_string(p)?)?;
        let disabled = table
            .remove("history_hotkey_disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let mut c: Self = table.try_into()?;
        if disabled {
            c.history_hotkey = None
        }
        c.validate()?;
        Ok(c)
    }
    pub fn save(&self, p: &Path) -> Result<()> {
        use std::io::Write;
        self.validate()?;
        atomic(p, |f| {
            if self.history_hotkey.is_none() {
                writeln!(f, "history_hotkey_disabled = true")?
            }
            f.write_all(toml::to_string_pretty(self)?.as_bytes())?;
            Ok(())
        })
    }
    pub fn threads(&self) -> usize {
        if self.threads == 0 {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(4)
        } else {
            self.threads
        }
    }
}
#[test]
fn legacy_and_extended_config() {
    let mut c: Config = toml::from_str("[polishing]\nenabled=false\nmode='Off'").unwrap();
    assert_eq!(
        c.polishing,
        Polishing {
            mode: PolishMode::Off,
            ..Default::default()
        }
    );
    c.polishing.model = PolishModel::Tlite21;
    c.polishing.device = PolishDevice::Cpu;
    c.polishing.idle_unload_minutes = 0;
    for key in [
        HotkeyKey::RightOption,
        HotkeyKey::RightAlt,
        HotkeyKey::Mouse5,
        HotkeyKey::LeftMeta,
        HotkeyKey::Digit0,
    ] {
        c.hotkey.key = key;
        assert_eq!(c, toml::from_str(&toml::to_string(&c).unwrap()).unwrap());
    }
}
#[test]
fn roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config.toml");
    let mut c = Config::default();
    for _ in 0..2 {
        c.save(&p).unwrap();
        assert_eq!(c, Config::load(&p).unwrap());
        c.history_hotkey = None;
    }
    c.beam = 9;
    assert!(c.save(&p).is_err());
    assert!(Config::load(&p).is_ok())
}
