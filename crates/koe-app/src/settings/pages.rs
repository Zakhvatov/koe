use super::{controls::*, Action, Bridge, Model};
use crate::{brand, engine::Job, Msg};
use koe_core::config::Position;
use koe_core::polish::Action as Polish;
use koe_core::{
    config::*,
    history::{Entry, Status},
};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

// This Rust-only root has a typed connection to the host, no serialized props.
use nsh_core::element::{AnyValue, Children, PropError, PropSpec, Props, Slot, TsTypes};
#[derive(Clone)]
pub(super) struct Mount(pub Option<Bridge>);
impl PartialEq for Mount {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some((a, _)), Some((b, _))) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl Props for Mount {
    fn spec(_: &mut TsTypes) -> Vec<PropSpec> {
        vec![]
    }
    fn initial() -> Self {
        Self(None)
    }
    fn set(&mut self, name: &str, v: Option<AnyValue>) -> Result<bool, PropError> {
        ().set(name, v)
    }
    fn set_slot(&mut self, _: &str, _: Option<Slot>) -> bool {
        false
    }
    fn set_children(&mut self, _: Children) -> bool {
        false
    }
}
pub(super) struct Koe;
impl Component for Koe {
    type Props = Mount;
    type Event = NoEvent;
    fn view(props: Mount, _: Scope<NoEvent>) -> impl IntoElement {
        let (data, proxy) = props.0.expect("settings bridge");
        let proxy = stored(proxy);
        let revision = signal(0u64);
        let query = signal(String::new());
        let level = signal(0f32);
        let expanded = signal(data.lock().unwrap().config.polishing.external_enabled);
        on_host_event("refresh", move |_| revision.update(|n| *n += 1));
        on_host_event("level", move |v| {
            level.set(v.as_f64().unwrap_or_default() as f32)
        });
        dynamic(move || {
            revision.get();
            let m = data.lock().unwrap();
            let u = Ui::new(proxy, m.dark);
            let page = match m.tab {
                0 => general(u, &m, level),
                1 => dictionary(u, &m),
                2 => history(u, &m, query),
                _ => polishing(u, &m, expanded),
            };
            let root = col(0.)
                .size_full()
                .bg(rgb(u.bg))
                .child(header(u, &m))
                .when(m.tab >= 2 && !m.polish_error.is_empty(), |r| {
                    r.child(
                        row(8.)
                            .px(px(14.))
                            .py(px(6.))
                            .bg(rgb(u.tint))
                            .justify_between()
                            .child(label(&m.polish_error, 11., u.danger).flex_1())
                            .child(u.small("✕", u.fg, move || {
                                u.send(Msg::PolishError(String::new()))
                            })),
                    )
                })
                .child(
                    scroll()
                        .key(format!("tab-{}", m.tab))
                        .flex_1()
                        .min_h(px(0.))
                        .child(page.px(px(14.)).py(px(12.))),
                );
            #[cfg(windows)]
            let root = root.child(
                view()
                    .absolute()
                    .bottom(px(0.))
                    .right(px(0.))
                    .size(px(12.))
                    .on_press_down(move || u.action(Action::Resize)),
            );
            root
        })
    }
}
fn header(u: Ui, m: &Model) -> View {
    let simd = if m.simd.contains("Avx512") {
        "AVX-512"
    } else if m.simd.contains("Avx2") {
        "AVX2"
    } else if m.simd.is_empty() {
        "CPU"
    } else {
        m.simd.as_str()
    };
    let logo = ImageSrc::rgba(64, 64, brand::tray_pixels(brand::TrayStatus::Idle));
    let bar = row(8.)
        .flex_1()
        .h_full()
        .child(image(logo).size(px(18.)))
        .child(label("Koe", 12., u.fg).font_weight(FontWeight::SEMIBOLD))
        .child(mono(concat!("v", env!("CARGO_PKG_VERSION")), 10.5, u.faint))
        .child(view().flex_1())
        .child(
            row(5.)
                .h(px(20.))
                .px(px(8.))
                .rounded_full()
                .bg(rgb(u.tint))
                .child(dot(if m.ready { u.ok } else { u.faint }, 6.))
                .child(mono(
                    format!(
                        "{simd} · {}",
                        m.runtime
                            .backend
                            .map_or("0 VRAM".into(), |b| format!("LLM {b}"))
                    ),
                    10.,
                    u.fg,
                )),
        );
    #[cfg(windows)]
    let bar = bar.on_press_down(move || u.action(Action::Drag));
    let title = row(8.)
        .px(px(12.))
        .h(px(34.))
        .border_b_1()
        .border_color(rgb(u.line))
        .child(bar);
    #[cfg(windows)]
    let title = title.child(
        row(2.)
            .child(
                u.small("—", u.muted, move || u.action(Action::Minimize))
                    .w(px(26.))
                    .justify_center(),
            )
            .child(
                u.small("□", u.muted, move || u.action(Action::Maximize))
                    .w(px(26.))
                    .justify_center(),
            )
            .child(
                u.small("✕", u.muted, move || u.action(Action::Close))
                    .w(px(26.))
                    .justify_center()
                    .hover(move |s| s.bg(rgb(u.danger))),
            ),
    );
    col(0.)
        .flex_none()
        .bg(rgb(u.surface))
        .border_b_1()
        .border_color(rgb(u.line))
        .child(title)
        .child(col(0.).px(px(14.)).py(px(10.)).child(u.segments(
            &[
                "Основное",
                "Словарь",
                &format!("История  {}", m.entries.len()),
                "Полишинг",
            ],
            m.tab,
            true,
            move |i| u.action(Action::Tab(i)),
        )))
}
fn general(u: Ui, m: &Model, level: Signal<f32>) -> View {
    let c = &m.config;
    let key = |history: bool, b: Option<&HotkeyBinding>| {
        let recording = m.capture == Some(history);
        let name = if recording {
            if m.preview.is_empty() {
                "● Нажмите клавишу…".into()
            } else {
                format!(
                    "{} + …",
                    m.preview
                        .iter()
                        .map(|m| format!("{m:?}"))
                        .collect::<Vec<_>>()
                        .join(" + ")
                )
            }
        } else {
            b.map_or_else(
                || "Назначить".into(),
                |b| {
                    crate::options::binding(b)
                        .replace('+', " + ")
                        .replace("Right", "Right ")
                        .replace("Left", "Left ")
                        .replace("Digit", "")
                },
            )
        };
        row(0.)
            .h(px(26.))
            .px(px(9.))
            .rounded(px(6.))
            .border_1()
            .border_b(px(2.))
            .border_color(rgb(if recording { u.accent } else { u.input }))
            .bg(rgb(if recording { u.tint } else { u.raised }))
            .cursor_pointer()
            .hover(move |s| s.border_color(rgb(u.accent)))
            .child(mono(name, 11., if recording { u.accent } else { u.fg }))
            .on_press(move || u.action(Action::Capture(history)))
    };
    let keys = u
        .card()
        .child(
            u.line(false)
                .child(u.legend("Диктовка", "Любая клавиша, модификатор или комбо"))
                .child(key(false, Some(&c.hotkey)))
                .child(u.segments(
                    &["Удерж.", "Нажат."],
                    usize::from(c.hotkey.mode == ActivationMode::Toggle),
                    false,
                    move |i| {
                        u.edit(move |c| {
                            c.hotkey.mode = if i == 0 {
                                ActivationMode::Hold
                            } else {
                                ActivationMode::Toggle
                            }
                        })
                    },
                )),
        )
        .child(
            u.line(true)
                .child(u.legend("Окно истории", ""))
                .child(key(true, c.history_hotkey.as_ref()))
                .child(u.button("↺", move || {
                    u.edit(|c| c.history_hotkey = Config::default().history_hotkey)
                }))
                .child(u.button("✕", move || u.edit(|c| c.history_hotkey = None))),
        )
        .child(u.line(true).child(u.title("Вставка текста")).child(u.pick(
            265.,
            &[
                "Авто-вставка с возвратом буфера",
                "Авто-вставка (оставить в буфере)",
                "Только копировать в буфер",
            ],
            c.paste_mode as usize,
            move |i| {
                u.edit(move |c| {
                    c.paste_mode = [
                        PasteMode::AutoPasteRestore,
                        PasteMode::AutoPasteKeepClipboard,
                        PasteMode::CopyOnly,
                    ][i]
                })
            },
        )));
    let mut devices = vec!["Системный микрофон"];
    devices.extend(m.devices.iter().map(String::as_str));
    let selected = if let Some(current) = &c.input_device {
        devices
            .iter()
            .position(|v| *v == current)
            .unwrap_or_else(|| {
                devices.push(current);
                devices.len() - 1
            })
    } else {
        0
    };
    let names = devices.iter().map(|v| v.to_string()).collect::<Vec<_>>();
    let langs = ["ru", "en", "uk"];
    let audio = u
        .card()
        .child(
            u.line(false)
                .child(u.pick(323., &devices, selected, move |i| {
                    let name = (i > 0).then(|| names[i].clone());
                    u.edit(move |c| c.input_device = name)
                }))
                .child(u.button("↻", move || u.action(Action::RefreshDevices)))
                .child(u.button(if m.testing { "Стоп" } else { "Тест" }, move || {
                    u.action(Action::Meter)
                })),
        )
        .when(m.testing, |v| {
            v.child(
                row(8.)
                    .px(px(12.))
                    .pb(px(8.))
                    .child(u.sub("Уровень"))
                    .child(
                        view()
                            .flex_1()
                            .h(px(5.))
                            .rounded_full()
                            .bg(rgb(u.track))
                            .child(
                                view()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(u.ok))
                                    .w(move || relative(level.get().clamp(0., 1.))),
                            ),
                    ),
            )
        })
        .child(
            u.line(true)
                .child(u.legend("Язык и декодер", ""))
                .child(u.segments(
                    &["RU", "EN", "UK"],
                    langs.iter().position(|s| *s == c.language).unwrap_or(0),
                    false,
                    move |i| u.edit(move |c| c.language = langs[i].into()),
                ))
                .child(u.segments(
                    &["Beam 4", "Beam 1"],
                    match c.beam {
                        4 => 0,
                        1 => 1,
                        _ => 2,
                    },
                    false,
                    move |i| u.edit(move |c| c.beam = [4, 1][i]),
                ))
                .child(u.pick(
                    78.,
                    &[
                        "Авто", "1 CPU", "2 CPU", "3 CPU", "4 CPU", "5 CPU", "6 CPU", "7 CPU",
                        "8 CPU",
                    ],
                    c.threads,
                    move |i| u.edit(move |c| c.threads = i),
                )),
        );
    let system = u
        .card()
        .child(
            u.line(false)
                .child(u.legend("Позиция и тема", ""))
                .child(u.segments(
                    &["Внизу", "Вверху"],
                    c.overlay.position as usize,
                    false,
                    move |i| {
                        u.edit(move |c| {
                            c.overlay.position = [Position::BottomCenter, Position::TopCenter][i]
                        })
                    },
                ))
                .child(u.pick(
                    120.,
                    &["Системная", "Тёмная", "Светлая"],
                    c.overlay.theme as usize,
                    move |i| {
                        u.edit(move |c| {
                            c.overlay.theme = [Theme::System, Theme::Dark, Theme::Light][i]
                        })
                    },
                )),
        )
        .child(
            u.line(true)
                .child(u.legend(
                    "Таймер и бейдж активного окна",
                    "Показывать в плавающей пилюле при записи",
                ))
                .child(u.sub("Таймер"))
                .child(u.switch(c.overlay.show_timer, |c, v| c.overlay.show_timer = v))
                .child(u.sub("Окно"))
                .child(u.switch(c.overlay.show_window_ctx, |c, v| {
                    c.overlay.show_window_ctx = v
                })),
        )
        .child(
            u.line(true)
                .child(u.legend(
                    "Автозапуск в трей",
                    "Запускать свёрнутым при входе в систему",
                ))
                .child(u.switch(c.autostart, |c, v| c.autostart = v)),
        );
    col(11.)
        .when_some(m.release.as_ref(), |v, version| {
            v.child(
                u.card().bg(rgb(u.tint)).child(
                    u.line(false)
                        .child(
                            u.legend(&format!("Доступно обновление v{version}"), &m.update_status),
                        )
                        .when(!m.busy && !m.updating, |r| {
                            r.child(u.primary("↓ Обновить", move || u.send(Msg::Install)))
                        })
                        .when_some(m.progress, |r, n| {
                            r.child(u.title(format!("{:.0}%", n * 100.)))
                        }),
                ),
            )
        })
        .when(!m.hot_error.is_empty(), |v| {
            v.child(label(&m.hot_error, 11., u.danger))
        })
        .child(u.section(
            "Горячие клавиши и ввод",
            "Кликните по клавише для записи",
            keys,
        ))
        .child(u.section("Микрофон и распознавание", "", audio))
        .child(u.section("Оверлей и система", "", system))
        .child(server(u, m))
}
fn server(u: Ui, m: &Model) -> View {
    let c = &m.config;
    let api = &c.server;
    let url = crate::server::url(api.port);
    let status = if !api.enabled {
        u.badge("Выкл", u.muted)
    } else if m.server_error.is_some() {
        u.badge("Ошибка", u.danger)
    } else {
        u.badge("Работает", u.ok)
    };
    let port = signal(api.port.to_string());
    let saved = api.port;
    let commit = move || match port.get().parse::<u16>() {
        Ok(p) if p >= 1024 => u.edit(move |c| c.server.port = p),
        _ => port.set(saved.to_string()),
    };
    let card = u
        .card()
        .child(
            u.line(false)
                .child(u.legend(
                    "Включить HTTP API",
                    "Бэкенд для Orca Desktop и локальных утилит",
                ))
                .child(status)
                .child(u.switch(api.enabled, |c, v| c.server.enabled = v)),
        )
        .when_some(m.server_error.as_ref(), |v, e| {
            v.child(label(e, 11., u.danger).px(px(12.)))
        })
        .child(
            u.line(true)
                .child(mono(&url, 11., u.fg).flex_1())
                .child(u.sub("Порт"))
                .child(
                    u.field("", "2610", move |s| port.set(s.into()))
                        .value(move || port.get())
                        .w(px(62.))
                        .on_blur(commit)
                        .on_submit(move |_: &str| commit()),
                )
                .child(u.button("Копировать", move || {
                    u.send(Msg::Copy(url.clone()))
                })),
        )
        .child(
            u.line(true)
                .child(u.sub("API-ключ"))
                .child(
                    u.field(&api.api_key, "Необязательно", move |s| {
                        let v = s.to_owned();
                        u.live(move |c| c.server.api_key = v)
                    })
                    .masked(true)
                    .flex_1(),
                )
                .child(u.sub("В историю"))
                .child(u.switch(api.save_to_history, |c, v| c.server.save_to_history = v)),
        );
    col(11.)
        .child(u.section("Локальный API-сервер (OpenAI / Orca)", "", card))
        .child(
            u.card().child(
                u.line(false)
                    .child(u.legend(
                        "Обновления · GitHub Releases",
                        if m.update_status.is_empty() {
                            concat!("Установлена версия v", env!("CARGO_PKG_VERSION"))
                        } else {
                            &m.update_status
                        },
                    ))
                    .child(u.sub("Авто"))
                    .child(u.switch(c.auto_check_updates, |c, v| c.auto_check_updates = v))
                    .child(u.button("Проверить", move || u.send(Msg::Check(false)))),
            ),
        )
}
fn dictionary(u: Ui, m: &Model) -> View {
    use nsh_base::{slider, SliderValue};
    let c = &m.config;
    let count = |s: &str| {
        s.split([',', '\n'])
            .filter(|t| !t.trim().is_empty())
            .count()
    };
    let terms = signal(count(&c.context_vocab));
    let score = signal(c.context_score.clamp(0., 3.));
    let bias = u
        .card()
        .child(
            u.line(false)
                .child(u.legend(
                    "Брать заголовок активного окна",
                    "Парольные менеджеры и приватные окна исключаются",
                ))
                .child(u.switch(c.context_window_title, |c, v| c.context_window_title = v)),
        )
        .child(
            u.block()
                .child(
                    row(4.)
                        .justify_between()
                        .child(u.title("Термины проекта"))
                        .child(u.sub("Через запятую или с новой строки")),
                )
                .child(
                    u.field(
                        &c.context_vocab,
                        "GitLab, MCP, Kubernetes, Native Shell…",
                        move |s| {
                            terms.set(count(s));
                            let v = s.to_owned();
                            u.live(move |c| c.context_vocab = v)
                        },
                    )
                    .multiline(true)
                    .h(px(100.))
                    .px(px(11.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .line_height(px(18.)),
                ),
        )
        .child(
            u.line(true)
                .child(u.legend("Сила подсказки", "Вес бустинга (0.0–3.0)"))
                .child(
                    slider()
                        .default_value(SliderValue::Single(score.get_untracked() as f64))
                        .min(0.)
                        .max(3.)
                        .step(0.05)
                        .track_style(|s| s.w(px(185.)).h(px(26.)).justify_center())
                        .indicator_style(move |s| s.h(px(4.)).rounded_full().bg(rgb(u.track)))
                        .range_style(move |s| s.rounded_full().bg(rgb(u.accent)))
                        .thumb_style(move |s| {
                            s.size(px(14.))
                                .rounded_full()
                                .bg(rgb(0xffffff))
                                .border_2()
                                .border_color(rgb(u.accent))
                        })
                        .on_change(move |v: &SliderValue| score.set(v.start() as f32))
                        .on_change_end(move |v: &SliderValue| {
                            let n = v.start() as f32;
                            u.live(move |c| c.context_score = n)
                        }),
                )
                .child(dynamic(move || {
                    mono(format!("{:.2}", score.get()), 12., u.fg).w(px(38.))
                })),
        );
    let path = m.models.clone();
    let info = if m.ready && m.info.contains('·') {
        format!(
            "Готово · {}",
            m.info.split('·').nth(1).unwrap_or_default().trim()
        )
    } else {
        m.info.lines().next().unwrap_or("").to_string()
    };
    let models = u
        .card()
        .child(
            u.line(false)
                .child(u.legend(
                    "en-ru-uk.tzf · silero_vad.onnx · tinypar.tpar",
                    &format!("CPU {} · 0 МБ VRAM", m.simd),
                ))
                .child(u.button("Проверить", move || u.send(Msg::Job(Job::Check)))),
        )
        .child(
            u.line(true)
                .child(
                    mono(path.display().to_string(), 10.5, u.muted)
                        .flex_1()
                        .selectable(true),
                )
                .child(u.button("Открыть папку", move || {
                    let _ = open_path(path.clone());
                })),
        );
    col(11.)
        .child(
            col(5.)
                .child(
                    row(4.)
                        .px(px(3.))
                        .justify_between()
                        .child(
                            label("Словарь · Context Biasing", 11.5, u.muted)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(dynamic(move || {
                            mono(format!("Терминов: {} · +0 мс", terms.get()), 10.5, u.faint)
                        })),
                )
                .child(bias),
        )
        .child(u.section("Модели распознавания (TinyASR)", &info, models))
}
fn history(u: Ui, m: &Model, query: Signal<String>) -> View {
    let c = &m.config;
    let confirm = signal(false);
    let busy = m.busy;
    let limit = signal(c.history_limit.to_string());
    let previous = c.history_limit;
    let commit = move || {
        if let Ok(n @ 10..=500) = limit.get().parse::<usize>() {
            u.edit(move |c| c.history_limit = n)
        } else {
            limit.set(previous.to_string())
        }
    };
    let controls = u
        .card()
        .child(
            u.line(false)
                .child(
                    u.field(
                        &query.get_untracked(),
                        "Поиск по истории…",
                        move |s| query.set(s.to_owned()),
                    )
                    .flex_1(),
                )
                .child(u.sub("Лимит"))
                .child(
                    u.field("", "50", move |s| limit.set(s.into()))
                        .value(move || limit.get())
                        .on_blur(commit)
                        .on_submit(move |_: &str| commit())
                        .w(px(52.)),
                )
                .when(!busy, |r| {
                    r.child(dynamic(move || {
                        if confirm.get() {
                            row(3.)
                                .child(u.small("Удалить всё", u.danger, move || {
                                    confirm.set(false);
                                    u.send(Msg::Job(Job::Remove(None)));
                                }))
                                .child(u.small("Отмена", u.muted, move || confirm.set(false)))
                        } else {
                            row(0.).child(u.small("Очистить", u.danger, move || confirm.set(true)))
                        }
                    }))
                }),
        )
        .child(
            u.line(true)
                .child(u.title("Сохранять историю"))
                .child(u.switch(c.save_history, |c, v| c.save_history = v))
                .child(view().flex_1())
                .child(u.title("Сохранять WAV-аудио"))
                .child(u.switch(c.save_audio_recordings, |c, v| c.save_audio_recordings = v)),
        );
    let entries = m.entries.clone();
    let playing = m.playing;
    let cfg = std::rc::Rc::new(c.clone());
    col(10.).child(controls).child(dynamic(move || {
        let q = query.get().trim().to_lowercase();
        let cards = entries
            .iter()
            .filter(|e| {
                e.text.to_lowercase().contains(&q) || e.window_title.to_lowercase().contains(&q)
            })
            .map(|e| entry(u, e, playing == Some(e.id), busy, cfg.clone()))
            .collect::<Vec<_>>();
        let empty = cards.is_empty();
        col(9.).children(cards).when(empty, |v| {
            v.child(
                col(6.)
                    .items_center()
                    .py(px(52.))
                    .child(u.title(if q.is_empty() {
                        "История пока пуста"
                    } else {
                        "Ничего не найдено"
                    }))
                    .child(u.sub(if q.is_empty() {
                        "Здесь появятся сохранённые записи диктовки"
                    } else {
                        "Попробуйте другой запрос"
                    })),
            )
        })
    }))
}
fn entry(u: Ui, e: &Entry, playing: bool, busy: bool, c: std::rc::Rc<Config>) -> View {
    let id = e.id;
    let (state, color) = match &e.status {
        Status::Ok if e.polished => ("✦ Отполировано", u.accent),
        Status::Ok => ("OK", u.ok),
        Status::Empty => ("Пусто", u.muted),
        Status::Failed(_) if e.audio_file.is_some() => ("Ошибка · WAV сохранён", u.danger),
        Status::Failed(_) => ("Ошибка", u.danger),
    };
    let time = e.timestamp_utc.get(11..16).unwrap_or(&e.timestamp_utc);
    let meta = format!(
        "{time} UTC · {} · {:.1} с · {} мс",
        e.lang.to_uppercase(),
        e.audio_ms as f32 / 1000.,
        e.finish_ms
    );
    let mut card = u.card().key(id.to_string()).p(px(11.)).gap(px(8.)).child(
        row(7.)
            .child(u.badge(state, color))
            .child(u.sub(meta))
            .when(!e.window_title.is_empty(), |r| {
                let mut title = e.window_title.chars();
                let mut short = title
                    .by_ref()
                    .take(if e.polished { 16 } else { 24 })
                    .collect::<String>();
                if title.next().is_some() {
                    short.push('…');
                }
                r.child(
                    u.badge(format!("ctx: {short}"), u.muted)
                        .max_w(px(if e.polished { 154. } else { 220. })),
                )
            }),
    );
    if let Status::Failed(reason) = &e.status {
        card = card.child(label(reason, 12., u.danger));
    }
    let mut actions = row(3.).flex_wrap();
    if !e.text.is_empty() {
        card = card.child(
            label(&e.text, 13., u.fg)
                .line_height(px(19.))
                .selectable(true),
        );
        let copy = e.text.clone();
        let insert = copy.clone();
        actions = actions
            .child(u.primary("↵ Вставить", move || {
                u.send(Msg::Insert(insert.clone()))
            }))
            .child(u.small("Копировать", u.fg, move || {
                u.send(Msg::Copy(copy.clone()))
            }));
    }
    if e.audio_file.is_some() {
        actions = actions.child(u.small("↻ Перепрогнать", u.fg, move || {
            u.send(Msg::Job(Job::Rerun(id, Box::new((*c).clone()))))
        }));
    }
    if !e.text.is_empty() {
        actions = actions.child(u.small("✦ Отполировать", u.accent, move || {
            u.send(Msg::Polish(Polish::History(id)))
        }));
    }
    if e.audio_file.is_some() {
        actions = actions.child(u.small(if playing { "■" } else { "▶" }, u.fg, move || {
            u.send(Msg::Job(Job::Play((!playing).then_some(id))))
        }));
    }
    card.when(!busy, |v| {
        v.child(actions.child(u.small("Удалить", u.danger, move || {
            u.send(Msg::Job(Job::Remove(Some(id))))
        })))
    })
}
fn polishing(u: Ui, m: &Model, expanded: Signal<bool>) -> View {
    let p = &m.config.polishing;
    let status = if m.runtime.fallback && m.runtime.loaded {
        "В памяти · CPU fallback".into()
    } else if let Some(b) = m.runtime.backend {
        format!(
            "{} · {b}",
            if m.runtime.loaded {
                "В памяти"
            } else {
                "Запуск"
            }
        )
    } else if !p.enabled || p.mode == PolishMode::Off {
        "Выкл · 0 VRAM".into()
    } else if p.external_enabled {
        "Внешний API".into()
    } else if m.installed[p.model as usize] && !m.runtime_installed {
        "Скачайте llama.cpp".into()
    } else if m.installed[p.model as usize] && m.runtime.unloaded {
        "Выгружена · 0 VRAM".into()
    } else if m.installed[p.model as usize] {
        format!("Готово · {}", p.model.title())
    } else {
        "Скачайте модель".into()
    };
    let modes = [
        PolishMode::PunctuationAndFillers,
        PolishMode::PunctuationOnly,
        PolishMode::Formal,
    ];
    let style = u
        .card()
        .child(
            u.line(false)
                .child(u.legend(
                    "Включить полишинг после диктовки",
                    "Встроенный llama.cpp · без Ollama, портов и API-ключей",
                ))
                .child(u.switch(p.enabled, |c, v| {
                    c.polishing.enabled = v;
                    if v && c.polishing.mode == PolishMode::Off {
                        c.polishing.mode = PolishMode::PunctuationAndFillers;
                    }
                })),
        )
        .child(
            u.line(true)
                .child(u.legend("Стиль правки", "Без цензуры · мат, сленг и интонация"))
                .child(u.pick(
                    260.,
                    &[
                        "Пунктуация и оговорки (без цензуры)",
                        "Только пунктуация и опечатки",
                        "Аккуратный деловой стиль",
                    ],
                    modes.iter().position(|v| *v == p.mode).unwrap_or(0),
                    move |i| u.edit(move |c| c.polishing.mode = modes[i]),
                )),
        );
    let model = |value: PolishModel, title: &str, sub: &str| {
        let chosen = p.model == value;
        let installed = m.installed[value as usize];
        let progress = m.download.filter(|d| d.model == value);
        u.card()
            .when(chosen, |v| v.border_color(rgb(u.accent)).bg(rgb(u.tint)))
            .child(
                u.line(false)
                    .child(
                        row(9.)
                            .flex_1()
                            .cursor_pointer()
                            .child(
                                row(0.)
                                    .size(px(15.))
                                    .rounded_full()
                                    .justify_center()
                                    .border_1()
                                    .border_color(rgb(if chosen { u.accent } else { u.faint }))
                                    .when(chosen, |v| v.child(dot(u.accent, 9.))),
                            )
                            .child(u.legend(title, sub))
                            .on_press(move || u.edit(move |c| c.polishing.model = value)),
                    )
                    .child(u.sub(if let Some(d) = progress {
                        if d.stage == "runtime" {
                            "llama.cpp"
                        } else {
                            "Загрузка"
                        }
                    } else if installed {
                        "Скачана"
                    } else {
                        "Не загружена"
                    }))
                    .when(progress.is_some(), |r| {
                        r.child(u.button("Отмена", move || u.send(Msg::Polish(Polish::Cancel))))
                    })
                    .when(m.download.is_none(), |r| {
                        if installed {
                            r.when(!m.runtime_installed, |r| {
                                r.child(u.button("↓ llama.cpp", move || {
                                    u.send(Msg::Polish(Polish::Download(value)))
                                }))
                            })
                            .child(
                                u.button("Удалить", move || {
                                    u.send(Msg::Polish(Polish::Delete(value)))
                                }),
                            )
                        } else {
                            r.child(u.button("↓ Скачать", move || {
                                u.send(Msg::Polish(Polish::Download(value)))
                            }))
                        }
                    }),
            )
            .when_some(progress, |v, d| {
                let ratio = d.downloaded_bytes as f32 / d.total_bytes as f32;
                let (unit, name) = if d.stage == "model" {
                    (1e9, "ГБ")
                } else {
                    (1e6, "МБ")
                };
                v.child(
                    row(10.)
                        .px(px(12.))
                        .pb(px(8.))
                        .child(
                            view()
                                .flex_1()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgb(u.track))
                                .child(
                                    view()
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(u.accent))
                                        .w(relative(ratio)),
                                ),
                        )
                        .child(u.sub(format!(
                            "{:.1} / {:.1} {name} · {:.0}%",
                            d.downloaded_bytes as f64 / unit,
                            d.total_bytes as f64 / unit,
                            ratio * 100.
                        ))),
                )
            })
    };
    let models = col(6.)
        .child(model(
            PolishModel::Qwen3_4B,
            "Qwen3-4B · Q4_K_M",
            "2.5 ГБ · Баланс скорости и качества",
        ))
        .child(model(
            PolishModel::Tlite21,
            "T-lite-it-2.1 · Q4_K_M",
            "4.8 ГБ · Русский сленг, англицизмы и оговорки",
        ));
    let times = [1, 5, 15, 0];
    let device = u
        .card()
        .child(
            u.line(false)
                .child(u.legend("Ускоритель", "Metal / Vulkan или процессор"))
                .child(u.segments(
                    &["Авто (GPU)", "Только CPU"],
                    p.device as usize,
                    false,
                    move |i| {
                        u.edit(move |c| {
                            c.polishing.device = [PolishDevice::AutoGpu, PolishDevice::Cpu][i]
                        })
                    },
                )),
        )
        .child(
            u.line(true)
                .child(u.legend(
                    "Авто-выгрузка при простое",
                    "Освобождает VRAM, пока вы не диктуете",
                ))
                .child(
                    u.pick(
                        121.,
                        &["Через 1 мин", "Через 5 мин", "Через 15 мин", "Не выгружать"],
                        times
                            .iter()
                            .position(|t| *t == p.idle_unload_minutes)
                            .unwrap_or(4),
                        move |i| u.edit(move |c| c.polishing.idle_unload_minutes = times[i]),
                    ),
                )
                .child(u.button("Выгрузить", move || {
                    u.send(Msg::Polish(Polish::Unload))
                })),
        );
    let p = p.clone();
    let external = u.card().child(dynamic(move || {
        let open = expanded.get();
        col(0.)
            .child(
                u.line(false)
                    .cursor_pointer()
                    .child(u.title("Внешний OpenAI-совместимый API"))
                    .child(u.sub(format!(
                        "{}  {}",
                        if p.external_enabled {
                            "Вкл"
                        } else {
                            "Выкл"
                        },
                        if open { "⌃" } else { "⌄" }
                    )))
                    .on_press(move || expanded.set(!open)),
            )
            .when(open, |v| {
                v.child(
                    u.block()
                        .child(
                            row(8.)
                                .justify_between()
                                .child(u.sub("Использовать внешний API"))
                                .child(u.switch(p.external_enabled, |c, v| {
                                    c.polishing.external_enabled = v
                                })),
                        )
                        .child(u.field(&p.external_url, "URL · https://…/v1", move |s| {
                            let v = s.to_owned();
                            u.live(move |c| c.polishing.external_url = v)
                        }))
                        .child(u.field(&p.external_model, "Имя модели", move |s| {
                            let v = s.to_owned();
                            u.live(move |c| c.polishing.external_model = v)
                        }))
                        .child(
                            u.field(&p.external_api_key, "API-ключ", move |s| {
                                let v = s.to_owned();
                                u.live(move |c| c.polishing.external_api_key = v)
                            })
                            .masked(true),
                        ),
                )
            })
    }));
    col(11.)
        .child(u.section("Локальная правка текста (LLM)", &status, style))
        .child(u.section(
            "Модель GGUF (скачивание в 1 клик)",
            "Hugging Face · SHA-256",
            models,
        ))
        .child(u.section("Устройство и видеопамять (VRAM)", "", device))
        .child(external)
}
