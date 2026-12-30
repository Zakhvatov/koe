use crate::{
    brand::{tray_icon, TrayStatus},
    Msg, Proxy,
};
use tray_icon::{menu::*, *};
pub struct Tray {
    tray: TrayIcon,
    status: MenuItem,
    pub updates: MenuItem,
    pub pause: CheckMenuItem,
    mode: TrayStatus,
}
impl Tray {
    pub fn paused(&self) -> bool {
        self.pause.is_checked()
    }
    pub fn pause(&self, paused: bool) {
        self.pause.set_checked(paused);
    }
    pub fn updates(&self, title: &str) {
        self.updates.set_text(title);
    }
    pub fn new(proxy: Proxy) -> anyhow::Result<Self> {
        let menu = Menu::new();
        let status = MenuItem::new("Koe · Загрузка модели…", false, None);
        let lang = Submenu::new("Язык", true);
        let pause = CheckMenuItem::with_id("pause", "Пауза хоткея", true, false, None);
        let item = |id: &str, title: &str| MenuItem::with_id(id, title, true, None);
        let updates = item("updates", "Проверить обновления");
        lang.append_items(&[
            &item("ru", "Русский (ru)"),
            &item("en", "English (en)"),
            &item("uk", "Українська (uk)"),
        ])?;
        menu.append_items(&[
            &status,
            &item("toggle", "Начать / остановить диктовку"),
            &lang,
            &item("copy", "Скопировать последнюю фразу"),
            &item("history", "История записей…"),
            &item("settings", "Настройки…"),
            &updates,
            &pause,
            &PredefinedMenuItem::separator(),
            &item("quit", "Выход"),
        ])?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("Koe · 声")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(tray_icon(TrayStatus::Busy))
            .build()?;
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let _ = p.send_event(Msg::Menu(e.id.0));
        }));
        TrayIconEvent::set_event_handler(Some(move |e| {
            if matches!(
                e,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                let _ = proxy.send_event(Msg::Menu("settings".into()));
            }
        }));
        Ok(Self {
            tray,
            status,
            updates,
            pause,
            mode: TrayStatus::Busy,
        })
    }
    pub fn update(&mut self, language: &str, message: &str, mode: TrayStatus) {
        let s = format!("Koe · {} · {}", language.to_uppercase(), message);
        self.status.set_text(&s);
        let _ = self.tray.set_tooltip(Some(s));
        if mode != self.mode && self.tray.set_icon(Some(tray_icon(mode))).is_ok() {
            self.mode = mode;
        }
    }
}
