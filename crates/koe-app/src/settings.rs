//! Native Shell is mounted only while settings are visible. Winit owns
//! the outer frame and process lifetime. GTK owns its own top-level.
mod controls;
mod pages;
mod window;
use crate::{fonts, App, Msg, Proxy};
use anyhow::Result;
use koe_core::{audio, config::*, history::Entry};
#[cfg(target_os = "linux")]
use nsh_platform_linux as native;
#[cfg(target_os = "macos")]
use nsh_platform_macos as native;
#[cfg(windows)]
use nsh_platform_windows as native;
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};
#[cfg(target_os = "linux")]
pub use window::pump;
use winit::event_loop::ActiveEventLoop;

pub(super) enum Action {
    Tab(usize),
    Close,
    Capture(bool),
    RefreshDevices,
    Meter,
    Level(f32),
    Edit {
        edit: Box<dyn FnOnce(&mut Config) + Send>,
        refresh: bool,
    },
    #[cfg(windows)]
    Drag,
    #[cfg(windows)]
    Resize,
    #[cfg(windows)]
    Minimize,
    #[cfg(windows)]
    Maximize,
}
pub(super) struct Settings {
    view: Rc<native::AppView>,
    pub window: window::Frame,
    data: Arc<Mutex<Model>>,
    tab: usize,
    pub capture: Option<bool>,
    pub preview: Vec<Modifier>,
    devices: Vec<String>,
    meter: Option<Box<dyn std::any::Any>>,
    #[cfg(windows)]
    _ole: window::Ole,
}

struct Model {
    runtime: koe_core::polish::RuntimeStatus,
    runtime_installed: bool,
    download: Option<koe_core::polish::Progress>,
    installed: [bool; 2],
    polish_error: String,
    config: Config,
    tab: usize,
    dark: bool,
    ready: bool,
    busy: bool,
    simd: String,
    info: String,
    hot_error: String,
    server_error: Option<String>,
    release: Option<String>,
    update_status: String,
    updating: bool,
    progress: Option<f32>,
    entries: Vec<Entry>,
    playing: Option<u64>,
    capture: Option<bool>,
    preview: Vec<Modifier>,
    devices: Vec<String>,
    testing: bool,
    models: PathBuf,
}
impl Model {
    fn new(a: &App, tab: usize, models: PathBuf) -> Self {
        Self {
            runtime: a.polisher.runtime(),
            runtime_installed: a.polisher.runtime_installed(a.c.polishing.device),
            download: a.polisher.progress(),
            installed: koe_core::polish::MODELS.map(|m| a.polisher.installed(m)),
            polish_error: a.polish_error.clone(),
            config: a.c.clone(),
            tab,
            dark: a.dark,
            ready: a.ready,
            busy: a.busy(),
            simd: a.simd.clone(),
            info: a.info.clone(),
            hot_error: a.hot_error.clone(),
            server_error: a.server.error.clone(),
            release: a.updates.release.as_ref().map(|r| r.version.to_string()),
            update_status: a.updates.status.clone(),
            updating: a.updates.checking || a.updates.progress.is_some(),
            progress: a.updates.progress,
            entries: a.entries.clone(),
            playing: a.playing,
            capture: None,
            preview: vec![],
            devices: vec![],
            testing: false,
            models,
        }
    }
}
impl Settings {
    pub fn new(el: &ActiveEventLoop, tab: usize, a: &App) -> Result<Self> {
        let models = Paths::new(a.cli.config.clone(), a.cli.models.clone())?.models;
        let mut model = Model::new(a, tab, models);
        model.devices = audio::devices().unwrap_or_default();
        let devices = model.devices.clone();
        let data = Arc::new(Mutex::new(model));
        let bridge = (data.clone(), a.proxy.clone());
        let mut root = native::Root::new::<pages::Koe>(move || pages::Mount(Some(bridge.clone())));
        for font in fonts::ALL {
            root = root.font(font);
        }
        let options = native::AppOptions {
            app_id: "dev.koe.settings".into(),
            title: window::TITLE.into(),
            size: (540, 540),
            appearance: appearance(a.dark),
            ..Default::default()
        };
        #[cfg(windows)]
        let ole = window::Ole::new()?;
        let scale = if a.cli.settings_smoke {
            a.cli.scale.unwrap_or(1.)
        } else {
            1.
        };
        let (window, view) = window::mount(el, options, a.proxy.clone(), scale)?;
        if scale != 1. {
            view.set_ui_scale(scale);
        }
        view.load(native::App::Rust(root));
        let result = Self {
            view,
            window,
            tab,
            data,
            devices,
            capture: None,
            preview: vec![],
            meter: None,
            #[cfg(windows)]
            _ole: ole,
        };
        result.focus();
        Ok(result)
    }
    pub fn select(&mut self, tab: usize) {
        if self.tab != tab {
            self.tab = tab;
            self.meter = None;
            self.capture = None;
            let mut data = self.data.lock().unwrap();
            data.tab = tab;
            data.testing = false;
            data.capture = None;
            drop(data);
            let _ = self.view.host().send("refresh", serde_json::Value::Null);
        }
    }
    pub fn refresh(&self, a: &App) {
        let mut data = self.data.lock().unwrap();
        let dark = data.dark;
        *data = Model {
            capture: self.capture,
            preview: self.preview.clone(),
            devices: self.devices.clone(),
            testing: self.meter.is_some(),
            ..Model::new(a, self.tab, data.models.clone())
        };
        drop(data);
        if dark != a.dark {
            self.view.set_appearance(appearance(a.dark));
        }
        let _ = self.view.host().send("refresh", serde_json::Value::Null);
    }
}
fn appearance(dark: bool) -> native::Appearance {
    if dark {
        native::Appearance::Dark
    } else {
        native::Appearance::Light
    }
}
impl App {
    pub(super) fn ui(&mut self, action: Action) -> Result<()> {
        use Action::*;
        let Some(s) = self.settings.as_mut() else {
            return Ok(());
        };
        match action {
            Tab(tab) => {
                if let Some(keys) = &self.keys {
                    keys.lock().unwrap().cancel();
                }
                s.select(tab);
            }
            Close => self.close_settings(),
            Capture(history) => {
                if let Some(keys) = &self.keys {
                    let mut keys = keys.lock().unwrap();
                    if s.capture == Some(history) {
                        keys.cancel();
                        s.capture = None;
                    } else {
                        keys.capture(history);
                        s.capture = Some(history);
                    }
                    s.preview.clear();
                }
                self.redraw();
            }
            Edit { edit, refresh } => {
                let old = self.c.clone();
                edit(&mut self.c);
                if old.input_device != self.c.input_device {
                    s.meter = None;
                }
                if !refresh {
                    s.data.lock().unwrap().config = self.c.clone();
                }
                self.apply(old, refresh)?;
            }
            RefreshDevices => {
                s.devices = audio::devices()?;
                self.redraw();
            }
            Meter => {
                if s.meter.take().is_none() {
                    let proxy = self.proxy.clone();
                    let stream = audio::capture(self.c.input_device.as_deref(), move |chunk| {
                        let msg = match chunk {
                            Ok((_, bands)) => Msg::Ui(Level(bands.iter().sum::<f32>() / 5.)),
                            Err(e) => Msg::Error(e.to_string()),
                        };
                        let _ = proxy.send_event(msg);
                    })?;
                    s.meter = Some(Box::new(stream));
                }
                self.redraw();
            }
            Level(v) => {
                let _ = s.view.host().send("level", serde_json::json!(v));
            }
            #[cfg(windows)]
            Drag => {
                let _ = s.window.drag_window();
            }
            #[cfg(windows)]
            Resize => {
                let _ = s
                    .window
                    .drag_resize_window(winit::window::ResizeDirection::SouthEast);
            }
            #[cfg(windows)]
            Minimize => s.window.set_minimized(true),
            #[cfg(windows)]
            Maximize => s.window.set_maximized(!s.window.is_maximized()),
        }
        Ok(())
    }
}
type Bridge = (Arc<Mutex<Model>>, Proxy);

/// Return unused heap segments once Native Shell has been destroyed,
/// without evicting the resident speech model.
#[cfg(windows)]
pub(super) fn release_heap() {
    use windows_sys::Win32::System::{
        Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
    };
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    unsafe {
        HeapSetInformation(
            GetProcessHeap(),
            HeapOptimizeResources,
            std::ptr::from_ref(&info).cast(),
            std::mem::size_of_val(&info),
        );
    }
}
