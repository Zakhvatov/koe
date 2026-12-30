use crate::{brand, engine::Job, paint::Painter, Msg, Proxy};
use anyhow::Result;
use egui::{ComboBox, RichText, Ui};
use koe_core::{
    audio,
    config::*,
    history::{Entry, Status},
};
use koe_platform::hotkey;
use std::sync::{
    mpsc::{self, Receiver},
    Arc,
};
use winit::{dpi::LogicalSize, event_loop::ActiveEventLoop, window::Window};
pub struct Settings {
    pub window: Arc<Window>,
    pub input: egui_winit::State,
    ctx: egui::Context,
    logo: egui::TextureHandle,
    painter: Painter,
    pub controls: Controls,
}
#[derive(Default)]
pub struct Controls {
    pub tab: usize,
    query: String,
    devices: Vec<String>,
    pub capture: Option<bool>,
    meter: Option<(Box<dyn std::any::Any>, Receiver<f32>)>,
    level: f32,
    confirm: bool,
    notice: String,
}
pub struct View<'a> {
    pub server_error: Option<&'a str>,
    pub entries: &'a [Entry],
    pub info: &'a str,
    pub hot_error: &'a str,
    pub playing: Option<u64>,
    pub dark: bool,
    pub keys: Option<&'a hotkey::Handle>,
    pub updates: &'a crate::Updates,
    pub proxy: Option<&'a Proxy>,
    pub busy: bool,
}
fn select<T: PartialEq + Clone>(ui: &mut Ui, name: &str, current: &mut T, options: &[(T, &str)]) {
    let title = options
        .iter()
        .find(|v| v.0 == *current)
        .map_or("Другой", |v| v.1);
    ui.horizontal(|ui| {
        ui.label(name);
        ComboBox::from_id_salt(name)
            .selected_text(title)
            .width(210.)
            .show_ui(ui, |ui| {
                for (v, title) in options {
                    ui.selectable_value(current, v.clone(), *title);
                }
            });
    });
}
fn key(b: &HotkeyBinding) -> String {
    let mut items = b
        .modifiers
        .iter()
        .map(|m| format!("{m:?}"))
        .collect::<Vec<_>>();
    items.push(format!("{:?}", b.key));
    items.join(" + ").replace("Right", "Right ")
}
impl Settings {
    pub fn new(el: &ActiveEventLoop, tab: usize) -> Result<Self> {
        let icon = brand::window_icon();
        let attrs = Window::default_attributes()
            .with_title("Koe  ·  Голосовой ввод")
            .with_inner_size(LogicalSize::new(810., 820.))
            .with_min_inner_size(LogicalSize::new(700., 420.));
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_taskbar_icon(Some(icon.clone()))
        };
        let window = Arc::new(el.create_window(attrs.with_window_icon(Some(icon)))?);
        let ctx = context();
        let logo = brand::settings_texture(&ctx);
        let input = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let painter = Painter::new(window.clone())?;
        Ok(Self {
            window,
            ctx,
            logo,
            input,
            painter,
            controls: Controls {
                tab,
                devices: audio::devices().unwrap_or_default(),
                ..Default::default()
            },
        })
    }
    pub fn draw(&mut self, c: &mut Config, v: View<'_>) -> Result<()> {
        let raw = self.input.take_egui_input(&self.window);
        let ctx = self.ctx.clone();
        let out = ctx.run(raw, |ctx| {
            self.controls
                .frame(ctx, &self.logo, c, &v, Some(&self.window))
        });
        self.input
            .handle_platform_output(&self.window, out.platform_output.clone());
        self.painter.paint(&ctx, out, &self.window)
    }
}
use egui::{vec2, Button, Color32 as Color, FontFamily, Frame, Stroke};
fn context() -> egui::Context {
    use crate::fonts::*;
    let ctx = egui::Context::default();
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("Inter", REGULAR),
        ("Medium", MEDIUM),
        ("Bold", BOLD),
        ("Mono", MONO),
    ] {
        f.font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    f.families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "Inter".into());
    f.families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .insert(0, "Mono".into());
    for name in ["Medium", "Bold"] {
        let mut list = f.families[&FontFamily::Proportional].clone();
        list.insert(0, name.into());
        f.families.insert(FontFamily::Name(name.into()), list);
    }
    ctx.set_fonts(f);
    ctx
}
fn rgb(v: u32) -> Color {
    Color::from_rgb((v >> 16) as _, (v >> 8) as _, v as _)
}
#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    card: Color,
    input: Color,
    fg: Color,
    sub: Color,
    muted: Color,
    accent: Color,
    soft: Color,
    tint: Color,
    ok: Color,
    error: Color,
    line: Color,
    edge: Color,
}
fn palette(dark: bool) -> Palette {
    let [bg, card, input, fg, sub, muted, accent, soft, tint, ok, error] = if dark {
        [
            0x14151c, 0x1b1d27, 0x212432, 0xf4f5fa, 0xa4aac0, 0x798099, 0x7c6ef6, 0x272442,
            0xc9c2ff, 0x4ade80, 0xfb7185,
        ]
    } else {
        [
            0xf4f6fb, 0xffffff, 0xeef1f8, 0x141624, 0x525970, 0x68728b, 0x5b4ce0, 0xeeeaff,
            0x5341cf, 0x15803d, 0xdc2626,
        ]
    }
    .map(rgb);
    let line = if dark {
        Color::from_rgba_premultiplied(23, 23, 23, 23)
    } else {
        Color::from_rgba_unmultiplied(15, 23, 42, 26)
    };
    let edge = if dark {
        Color::from_rgba_premultiplied(38, 38, 38, 38)
    } else {
        Color::from_rgba_unmultiplied(15, 23, 42, 46)
    };
    Palette {
        bg,
        card,
        input,
        fg,
        sub,
        muted,
        accent,
        soft,
        tint,
        ok,
        error,
        line,
        edge,
    }
}
fn bold(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s)
        .family(FontFamily::Name("Bold".into()))
        .size(size)
}
fn pill(ui: &mut Ui, label: &str, fg: Color, bg: Color) {
    Frame::new()
        .fill(bg)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(bold(label, 12.).color(fg));
        });
}
fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let p = palette(ui.visuals().dark_mode);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1f32, p.line))
        .corner_radius(10)
        .inner_margin(15)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(bold(title, 16.).color(p.fg));
                ui.add_space(2.);
            }
            body(ui)
        });
}
fn primary(label: &str, p: Palette) -> Button<'static> {
    Button::new(bold(label.to_owned(), 13.).color(Color::WHITE))
        .fill(p.accent)
        .stroke(Stroke::NONE)
}
fn segment<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, label: &str) {
    let p = palette(ui.visuals().dark_mode);
    let on = *current == value;
    if ui
        .add(
            Button::new(bold(label, 13.).color(if on { p.tint } else { p.sub }))
                .fill(if on { p.soft } else { p.input })
                .stroke(Stroke::new(1f32, if on { p.accent } else { p.line })),
        )
        .clicked()
    {
        *current = value
    }
}
impl Controls {
    fn frame(
        &mut self,
        ctx: &egui::Context,
        logo: &egui::TextureHandle,
        c: &mut Config,
        v: &View<'_>,
        window: Option<&Arc<Window>>,
    ) {
        let p = palette(v.dark);
        let mut visuals = if v.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = p.bg;
        visuals.window_fill = p.card;
        visuals.extreme_bg_color = p.input;
        visuals.faint_bg_color = p.input;
        visuals.selection.bg_fill = p.accent;
        visuals.selection.stroke = Stroke::new(1f32, Color::WHITE);
        for w in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            w.corner_radius = 7.into();
            w.bg_fill = p.input;
            w.weak_bg_fill = p.input;
            w.bg_stroke = Stroke::new(1f32, p.edge);
            w.fg_stroke = Stroke::new(1.5f32, p.fg);
        }
        visuals.widgets.hovered.weak_bg_fill = p.soft;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1f32, p.accent);
        visuals.widgets.active.weak_bg_fill = p.accent;
        ctx.set_visuals(visuals);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(8., 9.);
            s.spacing.button_padding = vec2(10., 6.);
            s.spacing.interact_size.y = 27.;
            s.text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
            s.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::new(13., FontFamily::Name("Medium".into())),
            );
        });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.card)
                    .inner_margin(egui::Margin::symmetric(22, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.image((logo.id(), vec2(34., 34.)));
                            ui.label(bold("Koe", 22.));
                            ui.colored_label(p.muted, format!("v{}", env!("CARGO_PKG_VERSION")));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let simd = v
                                        .info
                                        .lines()
                                        .next()
                                        .unwrap_or("")
                                        .split(" · ")
                                        .nth(2)
                                        .unwrap_or("CPU");
                                    pill(ui, &format!("{simd}  ·  0 VRAM"), p.tint, p.soft);
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            for (i, name) in
                                ["Основное", "Словарь и контекст", "История", "Полишинг"]
                                    .iter()
                                    .enumerate()
                            {
                                let on = self.tab == i;
                                if ui
                                    .add(
                                        Button::new(bold(*name, 14.).color(if on {
                                            Color::WHITE
                                        } else {
                                            p.sub
                                        }))
                                        .fill(if on { p.accent } else { p.card })
                                        .stroke(Stroke::NONE)
                                        .corner_radius(16),
                                    )
                                    .clicked()
                                {
                                    self.tab = i;
                                    self.meter = None
                                }
                            }
                        });
                    });
                egui::ScrollArea::vertical()
                    .id_salt(self.tab)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(egui::Margin::symmetric(20, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if !self.notice.is_empty() {
                                    ui.colored_label(p.error, &self.notice);
                                }
                                self.panels(ui, c, v, window);
                            });
                    });
            });
    }
    fn general(&mut self, ui: &mut Ui, c: &mut Config, v: &View<'_>, window: Option<&Arc<Window>>) {
        let p = palette(v.dark);
        let u = v.updates;
        let demo = v.proxy.is_none();
        if demo || u.release.is_some() {
            let banner = Frame::new()
                .fill(p.soft)
                .corner_radius(10)
                .stroke(Stroke::new(1f32, p.accent))
                .inner_margin(15);
            banner.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let ver = u.release.as_ref().map_or("0.2.0", |r| r.version.as_str());
                    ui.label(bold(format!("Доступно обновление v{ver}"), 16.).color(p.tint));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(n) = u.progress {
                            ui.add(
                                egui::ProgressBar::new(n)
                                    .desired_width(220.)
                                    .show_percentage(),
                            );
                        } else if ui
                            .add_enabled(
                                !v.busy && !u.checking,
                                primary(
                                    if cfg!(target_os = "macos") {
                                        "↓  Открыть DMG и выйти"
                                    } else {
                                        "↓  Обновить и перезапустить"
                                    },
                                    p,
                                ),
                            )
                            .clicked()
                        {
                            v.send(Msg::Install)
                        }
                    });
                });
                #[cfg(target_os = "macos")]
                ui.label("Перетащите Koe.app в «Программы» и запустите новую версию.");
                let example =
                    "Более чёткий текст на HiDPI, быстрый поиск по истории и улучшенные подсказки.";
                let notes = u.release.as_ref().map_or(example, |r| r.notes.as_str());
                for line in notes
                    .lines()
                    .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                    .take(2)
                {
                    ui.colored_label(p.tint, line.chars().take(100).collect::<String>());
                }
            });
        }
        card(ui, "Горячие клавиши и ввод", |ui| {
            for history in [false, true] {
                ui.horizontal(|ui| {
                    ui.label(if history {
                        "История"
                    } else {
                        "Диктовка"
                    });
                    let b = if history {
                        c.history_hotkey.as_ref()
                    } else {
                        Some(&c.hotkey)
                    };
                    Frame::new()
                        .corner_radius(6)
                        .fill(p.input)
                        .stroke(Stroke::new(1f32, p.edge))
                        .inner_margin(egui::Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.label(
                                bold(b.map_or("Отключено".to_owned(), key), 13.).color(p.tint),
                            );
                        });
                    if ui
                        .button(if self.capture == Some(history) {
                            "Нажмите клавишу…"
                        } else {
                            "Назначить клавишу"
                        })
                        .clicked()
                    {
                        self.capture = Some(history);
                        v.keys.unwrap().lock().unwrap().capture(history)
                    }
                    if history {
                        if ui.button("Сбросить").clicked() {
                            c.history_hotkey = Config::default().history_hotkey
                        }
                        if ui.button("Отключить").clicked() {
                            c.history_hotkey = None
                        }
                    } else {
                        segment(ui, &mut c.hotkey.mode, ActivationMode::Hold, "Удержание");
                        segment(
                            ui,
                            &mut c.hotkey.mode,
                            ActivationMode::Toggle,
                            "Переключение",
                        );
                    }
                });
            }
            select(
                ui,
                "Вставка",
                &mut c.paste_mode,
                &[
                    (
                        PasteMode::AutoPasteRestore,
                        "Авто-вставка с возвратом буфера",
                    ),
                    (PasteMode::AutoPasteKeepClipboard, "Авто-вставка"),
                    (PasteMode::CopyOnly, "Только буфер"),
                ],
            );
        });
        card(ui, "Микрофон и распознавание", |ui| {
            ui.horizontal(|ui| {
                let old = c.input_device.clone();
                ComboBox::from_id_salt("input")
                    .width(300.)
                    .selected_text(c.input_device.as_deref().unwrap_or("Системный микрофон"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.input_device, None, "Системный микрофон");
                        for dev in &self.devices {
                            ui.selectable_value(&mut c.input_device, Some(dev.clone()), dev);
                        }
                    });
                if ui.button("Обновить").clicked() {
                    self.devices = audio::devices().unwrap_or_default()
                }
                if old != c.input_device {
                    self.meter = None
                }
                if ui
                    .button(if self.meter.is_some() {
                        "Стоп"
                    } else {
                        "Проверка уровня"
                    })
                    .clicked()
                    && self.meter.take().is_none()
                {
                    let (tx, rx) = mpsc::sync_channel(2);
                    let w = window.unwrap().clone();
                    match audio::capture(c.input_device.as_deref(), move |chunk| {
                        if let Ok((_, bands)) = chunk {
                            if tx.try_send(bands.iter().sum::<f32>() / 5.).is_ok() {
                                w.request_redraw()
                            }
                        }
                    }) {
                        Ok(stream) => self.meter = Some((Box::new(stream), rx)),
                        Err(e) => self.notice = e.to_string(),
                    }
                }
            });
            if let Some((_, rx)) = &self.meter {
                if let Some(v) = rx.try_iter().last() {
                    self.level = v
                }
                ui.add(
                    egui::ProgressBar::new(self.level)
                        .fill(if self.level > 0.9 { p.error } else { p.ok })
                        .desired_width(300.)
                        .desired_height(5.),
                );
            }
            ui.horizontal(|ui| {
                ui.label("Язык");
                for name in ["RU", "EN", "UK"] {
                    segment(ui, &mut c.language, name.to_lowercase(), name)
                }
                ui.add_space(18.);
                segment(ui, &mut c.beam, 4, "Beam 4 · точнее");
                segment(ui, &mut c.beam, 1, "Beam 1 · быстрее");
            });
            ui.horizontal(|ui| {
                ui.label("Потоки CPU");
                for n in 0..=8 {
                    ui.selectable_value(
                        &mut c.threads,
                        n,
                        if n == 0 {
                            "Авто".into()
                        } else {
                            n.to_string()
                        },
                    );
                }
            });
        });
        card(ui, "Оверлей и система", |ui| {
            ui.horizontal(|ui| {
                select(
                    ui,
                    "Позиция",
                    &mut c.overlay.position,
                    &[
                        (Position::BottomCenter, "Внизу по центру"),
                        (Position::TopCenter, "Вверху по центру"),
                    ],
                );
                select(
                    ui,
                    "Тема",
                    &mut c.overlay.theme,
                    &[
                        (Theme::System, "Системная"),
                        (Theme::Dark, "Тёмная"),
                        (Theme::Light, "Светлая"),
                    ],
                );
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.overlay.show_timer, "Таймер");
                ui.checkbox(&mut c.overlay.show_window_ctx, "Бейдж окна");
                ui.checkbox(&mut c.autostart, "Автозапуск в трей при входе в систему");
            });
        });
        card(
            ui,
            "Локальный API-сервер (OpenAI-compatible)",
            |ui| {
                let s = &mut c.server;
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut s.enabled,
                        "Включить локальный сервер (для Orca и других приложений)",
                    );
                    ui.label("Порт");
                    ui.add(egui::DragValue::new(&mut s.port).range(1024..=65535));
                });
                ui.horizontal(|ui| {
                    let url = crate::server::url(s.port);
                    if ui.button("Копировать URL").clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    if !s.enabled {
                        ui.colored_label(p.sub, "Выключен");
                    } else if let Some(error) = v.server_error {
                        ui.colored_label(p.error, error);
                    } else {
                        ui.colored_label(p.ok, format!("Слушает {url}"));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("API-ключ");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.api_key)
                            .password(true)
                            .desired_width(345.)
                            .hint_text("Необязательно — пусто для доступа без ключа"),
                    );
                });
                ui.add_enabled(
                    c.save_history,
                    egui::Checkbox::new(
                        &mut s.save_to_history,
                        "Сохранять API-запросы в историю Koe",
                    ),
                )
                .on_hover_text("Сохраняет текст и WAV при включённой истории");
            },
        );
        card(ui, "Обновления", |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(p.sub, format!("v{}", env!("CARGO_PKG_VERSION")));
                ui.checkbox(
                    &mut c.auto_check_updates,
                    "Проверять обновления автоматически",
                );
                if ui
                    .add_enabled(
                        !u.checking && u.progress.is_none(),
                        Button::new("Проверить сейчас"),
                    )
                    .clicked()
                {
                    v.send(Msg::Check(false))
                }
            });
            if !u.status.is_empty() {
                ui.colored_label(p.sub, &u.status);
            }
        });
        if !v.hot_error.is_empty() {
            ui.colored_label(p.error, v.hot_error);
        }
    }
    fn history(&mut self, ui: &mut Ui, c: &mut Config, v: &View<'_>) {
        let send = |msg| {
            v.send(msg);
        };
        let p = palette(v.dark);
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Поиск по тексту"));
                ui.label("Лимит");
                ui.add_enabled(
                    !v.busy,
                    egui::DragValue::new(&mut c.history_limit).range(10..=500),
                );
                if ui
                    .add_enabled(
                        !v.busy,
                        egui::Button::new(if self.confirm {
                            "Подтвердить очистку"
                        } else {
                            "Очистить всё"
                        }),
                    )
                    .clicked()
                {
                    if self.confirm {
                        send(Msg::Job(Job::Remove(None)))
                    }
                    self.confirm = !self.confirm;
                }
                if self.confirm && ui.button("Отмена").clicked() {
                    self.confirm = false
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.save_history, "Сохранять историю");
                ui.add_enabled_ui(c.save_history, |ui| {
                    ui.checkbox(&mut c.save_audio_recordings, "Сохранять аудиозаписи");
                });
            });
        });
        if v.entries.is_empty() {
            ui.weak("Записей пока нет");
        }
        let query = self.query.to_lowercase();
        for e in v
            .entries
            .iter()
            .filter(|e| e.text.to_lowercase().contains(&query))
        {
            ui.push_id(e.id, |ui| {
                let failed = matches!(e.status, Status::Failed(_));
                Frame::new()
                    .fill(p.card)
                    .inner_margin(15)
                    .corner_radius(10)
                    .stroke(Stroke::new(1f32, if failed { p.error } else { p.line }))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let (label, color) = match &e.status {
                            Status::Ok => ("OK", p.ok),
                            Status::Empty => ("Пусто", p.sub),
                            Status::Failed(_) if e.audio_file.is_some() => {
                                ("Ошибка · WAV сохранён", p.error)
                            }
                            _ => ("Ошибка", p.error),
                        };
                        ui.horizontal_wrapped(|ui| {
                            pill(ui, label, color, color.gamma_multiply(0.13));
                            ui.colored_label(
                                p.sub,
                                format!(
                                    "{}  ·  {}  ·  {:.1} с  ·  {} мс",
                                    e.timestamp_utc,
                                    e.lang.to_uppercase(),
                                    e.audio_ms as f32 / 1000.,
                                    e.finish_ms
                                ),
                            );
                            if !e.window_title.is_empty() {
                                pill(
                                    ui,
                                    &format!(
                                        "ctx: {}",
                                        e.window_title.chars().take(24).collect::<String>()
                                    ),
                                    p.tint,
                                    p.soft,
                                );
                            }
                        });
                        if let Status::Failed(err) = &e.status {
                            ui.colored_label(p.error, err);
                        }
                        if !e.text.is_empty() {
                            ui.label(RichText::new(&e.text).size(16.));
                        }
                        ui.add_enabled_ui(!v.busy, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if !e.text.is_empty() {
                                    if ui.add(primary("↵  Вставить", p)).clicked() {
                                        send(Msg::Insert(e.text.clone()))
                                    }
                                    if ui.button("Копировать").clicked() {
                                        send(Msg::Copy(e.text.clone()))
                                    }
                                }
                                if e.audio_file.is_some() {
                                    if ui.button("↻  Перепрогнать").clicked() {
                                        send(Msg::Job(Job::Rerun(e.id, Box::new(c.clone()))))
                                    }
                                    let playing = v.playing == Some(e.id);
                                    if ui
                                        .button(if playing {
                                            "■ Стоп"
                                        } else {
                                            "▶ Прослушать"
                                        })
                                        .clicked()
                                    {
                                        send(Msg::Job(Job::Play((!playing).then_some(e.id))))
                                    }
                                }
                                if ui.button(RichText::new("Удалить").color(p.error)).clicked()
                                {
                                    send(Msg::Job(Job::Remove(Some(e.id))))
                                }
                            });
                        });
                    });
            });
        }
    }
    fn panels(&mut self, ui: &mut Ui, c: &mut Config, v: &View<'_>, window: Option<&Arc<Window>>) {
        let send = |msg| {
            v.send(msg);
        };
        match self.tab {
            0 => self.general(ui, c, v, window),
            1 => {
                card(ui, "Словарь · Context Biasing", |ui| {
                    ui.checkbox(
                        &mut c.context_window_title,
                        "Брать заголовок активного окна",
                    );
                    ui.weak("Заголовки известных менеджеров паролей исключаются.");
                    ui.label("Термины через запятую или с новой строки");
                    ui.add(
                        egui::TextEdit::multiline(&mut c.context_vocab)
                            .desired_rows(9)
                            .desired_width(f32::INFINITY)
                            .hint_text("GitLab, MCP, Kubernetes…"),
                    );
                    ui.add(
                        egui::Slider::new(&mut c.context_score, 0.0..=3.0).text("Сила подсказки"),
                    );
                });
                card(ui, "Модель · en-ru-uk.tzf", |ui| {
                    ui.label(v.info);
                    if ui
                        .add_enabled(!v.busy, egui::Button::new("Проверить / скачать модели"))
                        .clicked()
                    {
                        send(Msg::Job(Job::Check))
                    }
                });
            }
            2 => self.history(ui, c, v),
            _ => {
                card(ui, "Полишинг · Этап 2", |ui| {
                    ui.strong("Выключено — ультра-лайтовый режим (0 МБ VRAM)");
                    ui.label("Планируется локальная правка текста в один клик через GGUF (Qwen3-4B или T-lite) с автоматической выгрузкой модели из видеопамяти. Сейчас текст передаётся напрямую из TinyASR.");
                });
            }
        }
    }
}
impl View<'_> {
    fn send(&self, msg: Msg) {
        if let Some(p) = self.proxy {
            let _ = p.send_event(msg);
        }
    }
}
pub fn smoke(tab: usize, dark: bool, scale: f32, path: &std::path::Path) -> Result<()> {
    let ctx = context();
    let logo = brand::settings_texture(&ctx);
    let mut controls = Controls {
        tab,
        ..Default::default()
    };
    let entries = [
        (
            "14:32",
            "GitLab",
            Status::Ok,
            "В пятницу проверим голосовой ввод и добавим новые термины в словарь проекта.",
        ),
        (
            "14:21",
            "Заметки",
            Status::Ok,
            "Отправить макеты команде до конца дня.",
        ),
        (
            "13:58",
            "Terminal",
            Status::Failed("Не удалось завершить распознавание. Попробуйте ещё раз.".into()),
            "",
        ),
        ("13:47", "", Status::Empty, ""),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (time, title, status, text))| Entry {
        id: i as u64,
        timestamp_utc: format!("Сегодня, {time}"),
        lang: "ru".into(),
        status,
        text: text.into(),
        audio_ms: [4800, 2600, 3200, 500][i],
        finish_ms: [52, 44, 0, 18][i],
        window_title: title.into(),
        audio_file: Some("demo.wav".into()),
    })
    .collect::<Vec<_>>();
    let v = View {
        server_error: None,
        entries: &entries,
        info: "en-ru-uk · 134 мс · AVX-512 VNNI",
        hot_error: "",
        playing: None,
        dark,
        keys: None,
        proxy: None,
        busy: false,
        updates: &Default::default(),
    };
    let mut config = Config::default();
    // Include all general settings in the documentation capture.
    let height = if tab == 0 { 1010. } else { 820. };
    let size = winit::dpi::PhysicalSize::new(
        (810. * scale).round() as u32,
        (height * scale).round() as u32,
    );
    let mut buf = vec![0; (size.width * size.height) as usize];
    let mut canvas = crate::paint::Canvas::default();
    for _ in 0..2 {
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(810., height),
            )),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let out = ctx.run(raw, |ctx| controls.frame(ctx, &logo, &mut config, &v, None));
        canvas.render(&ctx, out, size, &mut buf);
    }
    let mut pix = tiny_skia::Pixmap::new(size.width, size.height).unwrap();
    for (pixel, value) in pix.data_mut().chunks_exact_mut(4).zip(buf) {
        pixel.copy_from_slice(&[(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]);
    }
    pix.save_png(path)?;
    Ok(())
}
