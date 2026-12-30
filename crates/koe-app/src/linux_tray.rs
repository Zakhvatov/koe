use crate::{
    brand::{tray_pixels, TrayStatus},
    Msg, Proxy,
};
use ksni::{
    blocking::{Handle, TrayMethods},
    menu::*,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct Menu {
    proxy: Proxy,
    status: String,
    updates: String,
    paused: Arc<AtomicBool>,
    mode: TrayStatus,
}
impl Menu {
    fn send(&self, id: &str) {
        let _ = self.proxy.send_event(Msg::Menu(id.into()));
    }
}
impl ksni::Tray for Menu {
    fn id(&self) -> String {
        "koe".into()
    }
    fn title(&self) -> String {
        self.status.clone()
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.send("settings");
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = tray_pixels(self.mode);
        for rgba in data.chunks_exact_mut(4) {
            rgba.rotate_right(1);
        }
        vec![ksni::Icon {
            width: 64,
            height: 64,
            data,
        }]
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |id: &'static str, label: &str| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |m: &mut Menu| m.send(id)),
                ..Default::default()
            }
            .into()
        };
        vec![
            StandardItem {
                label: self.status.clone(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            item("toggle", "Начать / остановить диктовку"),
            SubMenu {
                label: "Язык".into(),
                submenu: vec![
                    item("ru", "Русский (ru)"),
                    item("en", "English (en)"),
                    item("uk", "Українська (uk)"),
                ],
                ..Default::default()
            }
            .into(),
            item("copy", "Скопировать последнюю фразу"),
            item("history", "История записей…"),
            item("settings", "Настройки…"),
            item("updates", &self.updates),
            CheckmarkItem {
                label: "Пауза хоткея".into(),
                checked: self.paused.load(Ordering::Relaxed),
                activate: Box::new(|m: &mut Menu| {
                    m.paused.fetch_xor(true, Ordering::Relaxed);
                    m.send("pause");
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            item("quit", "Выход"),
        ]
    }
}
pub struct Tray {
    handle: Option<Handle<Menu>>,
    paused: Arc<AtomicBool>,
}
impl Tray {
    pub fn new(proxy: Proxy) -> anyhow::Result<Self> {
        let paused = Arc::new(AtomicBool::new(false));
        let menu = Menu {
            proxy,
            status: "Koe · Загрузка модели…".into(),
            updates: "Проверить обновления".into(),
            mode: TrayStatus::Busy,
            paused: paused.clone(),
        };
        let handle = menu
            .spawn()
            .map_err(|e| eprintln!("Koe · трей недоступен ({e}), используйте koe-ctl ui settings"))
            .ok();
        Ok(Self { handle, paused })
    }
    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }
    pub fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
        if let Some(h) = &self.handle {
            h.update(|_| ());
        }
    }
    pub fn updates(&self, title: &str) {
        if let Some(h) = &self.handle {
            h.update(|menu| menu.updates = title.into());
        }
    }
    pub fn update(&mut self, language: &str, message: &str, mode: TrayStatus) {
        if let Some(h) = &self.handle {
            h.update(|menu| {
                menu.status = format!("Koe · {} · {}", language.to_uppercase(), message);
                menu.mode = mode;
            });
        }
    }
}
