mod brand;
mod cli;
mod control;
mod engine;
mod fonts;
mod help;
mod options;
mod overlay;
mod server;
mod settings;
#[cfg_attr(target_os = "linux", path = "linux_tray.rs")]
mod tray;
use anyhow::{Context, Result};
use engine::Job;
use koe_core::{config::*, history::Entry, state::*};
use koe_platform::{
    autostart, hotkey,
    ipc::{self, Command},
    paste, theme, window,
};
use std::{
    path::PathBuf,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::WindowId,
};
type Proxy = EventLoopProxy<Msg>;
use koe_core::updater::{self, Release};
#[derive(Default)]
struct Updates {
    release: Option<Release>,
    status: String,
    checking: bool,
    progress: Option<f32>,
    child: Option<std::process::Child>,
}
enum Msg {
    Polish(koe_core::polish::Action),
    PolishRefresh,
    ReloadEntries,
    PolishError(String),
    Check(bool),
    Checked(anyhow::Result<Option<Release>>),
    Install,
    Progress(f32),
    Installed(anyhow::Result<std::process::Child>),
    Job(Job),
    Request(ipc::Request, ipc::Reply),
    Recorded(ipc::Response),
    Started,
    Hot(hotkey::Event),
    Menu(String),
    Ui(settings::Action),
    Ready(String, std::sync::Arc<koe_core::asr::Engine>),
    Info(String),
    Error(String),
    Retryable(String, u64),
    Last(String),
    Frame(OverlayState),
    Entries(Vec<Entry>),
    Played(Option<u64>),
    Copy(String),
    Insert(String),
    Exit,
}
#[derive(Default)]
struct Cli {
    addr: Option<String>,
    models: Option<PathBuf>,
    config: Option<PathBuf>,
    smoke: bool,
    settings_smoke: bool,
    tab: usize,
    scale: Option<f32>,
    screenshot: Option<PathBuf>,
    theme: Option<Theme>,
}
struct App {
    polisher: std::sync::Arc<koe_core::polish::Polisher>,
    polish_error: String,
    started_reply: Option<ipc::Reply>,
    stop_reply: Option<ipc::Reply>,
    simd: String,
    updates: Updates,
    proxy: Proxy,
    c: Config,
    path: PathBuf,
    cli: Cli,
    keys: Option<hotkey::Handle>,
    worker: Option<Sender<Job>>,
    server: server::Api,
    tray: Option<tray::Tray>,
    settings: Option<settings::Settings>,
    pill: Option<overlay::Pill>,
    state: OverlayState,
    active: window::ActiveWindow,
    previous: usize,
    entries: Vec<Entry>,
    playing: Option<u64>,
    last: String,
    info: String,
    hot_error: String,
    ready: bool,
    dark: bool,
    until: Option<Instant>,
    fatal: Option<String>,
    started: bool,
    stopping: bool,
}
impl App {
    fn busy(&self) -> bool {
        matches!(
            self.state.phase,
            Phase::Listening | Phase::Finishing | Phase::Polishing
        )
    }
    fn send(&self, j: Job) {
        if let Some(tx) = &self.worker {
            let _ = tx.send(j);
        }
    }
    fn error(&self, e: impl ToString) {
        let _ = self.proxy.send_event(Msg::Error(e.to_string()));
    }
    fn redraw(&self) {
        if let Some(s) = &self.settings {
            s.refresh(self)
        }
    }
    fn save(&mut self, old: Config) -> Result<()> {
        self.apply(old, true)
    }
    fn apply(&mut self, old: Config, refresh: bool) -> Result<()> {
        if old == self.c {
            return Ok(());
        }
        if old.autostart != self.c.autostart {
            if let Err(e) = autostart::set(self.c.autostart) {
                self.c.autostart = old.autostart;
                self.error(e)
            }
        }
        if let Err(e) = self.c.save(&self.path) {
            if old.autostart != self.c.autostart {
                if let Err(rollback) = autostart::set(old.autostart) {
                    self.error(rollback);
                }
            }
            self.c = old;
            return Err(e);
        }
        if old.history_limit != self.c.history_limit {
            self.send(Job::Trim(self.c.history_limit))
        }
        if old.hotkey != self.c.hotkey || old.history_hotkey != self.c.history_hotkey {
            self.rebind()
        }
        self.dark = is_dark(&self.c);
        self.polisher.configure(&old.polishing, &self.c.polishing);
        self.server.configure(&self.c);
        if refresh {
            self.redraw();
        }
        self.status();
        Ok(())
    }
    fn rebind(&self) {
        if let Some(k) = &self.keys {
            k.lock()
                .unwrap()
                .update(&self.c, self.tray.as_ref().is_some_and(|t| t.paused()))
        }
    }
    fn open(&mut self, el: &ActiveEventLoop, tab: usize) -> Result<()> {
        if let Some(s) = self.settings.as_mut() {
            if let Some(keys) = &self.keys {
                keys.lock().unwrap().cancel();
            }
            s.select(tab);
            s.focus();
        } else {
            self.previous = window::active().map_or(0, |w| w.handle);
            self.settings = Some(settings::Settings::new(el, tab, self)?);
        }
        Ok(())
    }
    fn close_settings(&mut self) {
        if let Some(k) = &self.keys {
            k.lock().unwrap().cancel();
        }
        if let Some(window) = self.settings.take() {
            drop(window);
            #[cfg(windows)]
            settings::release_heap();
        }
    }
    fn status(&mut self) {
        use brand::TrayStatus::{Busy, Idle, Recording};
        let (text, mode) = match self.state.phase {
            Phase::Listening => ("идёт запись", Recording),
            Phase::Finishing => ("обработка…", Busy),
            Phase::Polishing => ("полировка…", Busy),
            Phase::DownloadingModels => ("загрузка модели…", Busy),
            _ if self.updates.progress.is_some() => ("загрузка обновления…", Busy),
            Phase::Error => (&self.state.message[..], Busy),
            _ if !self.ready => ("модель недоступна", Busy),
            _ => ("готов", Idle),
        };
        if let Some(t) = &mut self.tray {
            t.update(&self.c.language, text, mode)
        }
    }
    fn render(&mut self, el: &ActiveEventLoop) -> Result<()> {
        if self.pill.is_none() {
            self.pill = Some(overlay::Pill::new(el)?)
        }
        let pill = self.pill.as_mut().unwrap();
        pill.set_scale(
            self.active.monitor_rect,
            self.cli
                .scale
                .or_else(|| self.cli.screenshot.as_ref().map(|_| 2.)),
        );
        let frame = pill.frame(
            &self.state,
            &self.c,
            self.dark,
            self.cli.smoke
                || matches!(
                    self.state.phase,
                    Phase::DoneFlash | Phase::Error | Phase::Polishing
                ),
        );
        pill.show(&frame, self.active.monitor_rect, self.c.overlay.position)?;
        if let Some(p) = self.cli.screenshot.take() {
            frame.save_png(p)?
        }
        Ok(())
    }
    fn action(&mut self, el: &ActiveEventLoop, cmd: Command) -> Result<()> {
        if self.updates.progress.is_some() {
            return Ok(());
        }
        if cmd == Command::History {
            return self.open(el, 2);
        }
        if matches!(cmd, Command::Stop | Command::Toggle) && self.state.phase == Phase::Listening {
            self.state.phase = Phase::Finishing;
            self.stopping = true;
            self.send(Job::Stop);
            self.status();
        } else if cmd != Command::Stop && self.ready && self.state.phase.start() {
            self.stopping = false;
            self.until = None;
            self.dark = is_dark(&self.c);
            self.active = window::active().unwrap_or_default();
            self.state = OverlayState {
                phase: Phase::Listening,
                badge: if self.c.context_window_title {
                    koe_core::asr::badge(&self.active.title)
                } else {
                    String::new()
                },
                ..Default::default()
            };
            self.send(Job::Start(Box::new(self.c.clone()), self.active.clone()));
            self.status();
            self.render(el)?
        }
        Ok(())
    }
    fn event(&mut self, el: &ActiveEventLoop, msg: Msg) -> Result<()> {
        match msg {
            Msg::Polish(action) => self.polish(action, None),
            Msg::PolishRefresh => self.redraw(),
            Msg::ReloadEntries => self.reload_history()?,
            Msg::PolishError(err) => {
                self.polish_error = err;
                self.redraw();
            }
            Msg::Ui(action) => self.ui(action)?,
            Msg::Check(auto) => {
                if self.updates.checking
                    || self.updates.progress.is_some()
                    || auto && !self.c.auto_check_updates
                {
                    return Ok(());
                }
                self.updates.checking = true;
                self.updates.status = "Проверка…".into();
                self.redraw();
                let repo = self.c.update_repo.clone();
                let p = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = p.send_event(Msg::Checked(updater::check(&repo)));
                });
            }
            Msg::Checked(result) => {
                self.updates.checking = false;
                match result {
                    Ok(release) => {
                        let title = release
                            .as_ref()
                            .map(|r| format!("↓ Обновление v{}…", r.version));
                        self.updates.status = title
                            .clone()
                            .unwrap_or_else(|| "Установлена последняя версия".into());
                        if let Some(t) = &self.tray {
                            t.updates(title.as_deref().unwrap_or("Проверить обновления"))
                        }
                        self.updates.release = release;
                    }
                    Err(e) => self.updates.status = format!("Проверка не удалась · {e}"),
                }
                self.redraw()
            }
            Msg::Install => {
                if self.busy() || self.updates.checking || self.updates.progress.is_some() {
                    return Ok(());
                }
                if let Some(release) = self.updates.release.clone() {
                    self.updates.progress = Some(0.);
                    self.updates.status = "Загрузка…".into();
                    self.status();
                    let p = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = release.install(|n| {
                            let _ = p.send_event(Msg::Progress(n));
                        });
                        let _ = p.send_event(Msg::Installed(result));
                    });
                    self.redraw()
                }
            }
            Msg::Progress(n) => {
                self.updates.progress = Some(n);
                self.redraw()
            }
            Msg::Installed(result) => match result {
                Ok(child) => {
                    self.updates.child = Some(child);
                    if self
                        .worker
                        .as_ref()
                        .is_none_or(|tx| tx.send(Job::Quit).is_err())
                    {
                        el.exit()
                    }
                }
                Err(e) => {
                    self.updates.progress = None;
                    self.updates.status = format!("Не удалось обновить · {e}");
                    self.status();
                    self.redraw()
                }
            },
            Msg::Request(req, tx) => match self.control(el, req, &tx) {
                Ok(None) => {}
                Ok(Some(r)) => {
                    let _ = tx.send(r);
                }
                Err(e) => {
                    let _ = tx.send(ipc::Response::Error {
                        error: format!("{e:#}"),
                    });
                }
            },
            Msg::Started => {
                if let Some(tx) = self.started_reply.take() {
                    let _ = tx.send(ipc::Response::Ok);
                }
            }
            Msg::Recorded(result) => {
                if let Some(tx) = self.stop_reply.take() {
                    let _ = tx.send(result);
                }
            }
            Msg::Hot(hotkey::Event::Action(cmd)) => self.action(el, cmd)?,
            Msg::Hot(hotkey::Event::Error(s)) => {
                self.hot_error = s;
                self.redraw()
            }
            Msg::Hot(hotkey::Event::Preview(mods)) => {
                if let Some(s) = &mut self.settings {
                    s.preview = mods;
                }
                self.redraw();
            }
            Msg::Hot(hotkey::Event::Cancelled) => {
                if let Some(s) = &mut self.settings {
                    s.capture = None;
                }
                self.redraw();
            }
            Msg::Hot(hotkey::Event::Captured(history, b)) => {
                if let Some(s) = &mut self.settings {
                    if s.capture.take() != Some(history) {
                        return Ok(());
                    }
                    let old = self.c.clone();
                    if history {
                        self.c.history_hotkey = Some(b)
                    } else {
                        self.c.hotkey = b
                    }
                    self.apply(old, false)?;
                    self.redraw()
                }
            }
            Msg::Menu(id) => match id.as_str() {
                "updates" => {
                    self.open(el, 0)?;
                    if self.updates.release.is_none() {
                        self.event(el, Msg::Check(false))?
                    }
                }
                "quit" if self.updates.progress.is_none() => {
                    self.polisher.shutdown();
                    if self
                        .worker
                        .as_ref()
                        .is_none_or(|tx| tx.send(Job::Quit).is_err())
                    {
                        el.exit()
                    }
                }
                "toggle" => self.action(el, Command::Toggle)?,
                "settings" => self.open(el, 0)?,
                "history" => self.open(el, 2)?,
                "pause" => self.rebind(),
                "copy" if !self.last.is_empty() => self.event(el, Msg::Copy(self.last.clone()))?,
                "ru" | "en" | "uk" => {
                    let old = self.c.clone();
                    self.c.language = id;
                    self.save(old)?
                }
                _ => {}
            },
            Msg::Job(job) => {
                if !self.busy() {
                    self.send(job)
                }
            }
            Msg::Info(info) => {
                self.info = info;
                self.redraw()
            }
            Msg::Ready(info, engine) => {
                self.simd = engine.simd.clone();
                self.server.ready(engine);
                self.until = None;
                if let Some(p) = &mut self.pill {
                    p.hide()
                }
                self.ready = true;
                self.state.phase = Phase::Idle;
                self.info = info;
                self.status();
                self.redraw()
            }
            Msg::Entries(entries) => {
                if self.last.is_empty() {
                    if let Some(e) = entries.iter().find(|e| !e.text.is_empty()) {
                        self.last = e.text.clone()
                    }
                }
                self.entries = entries;
                self.redraw()
            }
            Msg::Played(id) => {
                self.playing = id;
                self.redraw()
            }
            Msg::Last(text) => self.last = text,
            Msg::Frame(state) => {
                if self.stopping && state.phase == Phase::Listening {
                    return Ok(());
                }
                if state.phase == Phase::DownloadingModels {
                    self.until = None;
                }
                let changed = state.phase != self.state.phase;
                self.state = state;
                if changed {
                    self.status();
                    self.redraw()
                }
                match self.state.phase {
                    Phase::Idle => {
                        if let Some(p) = &mut self.pill {
                            p.hide()
                        }
                    }
                    Phase::DoneFlash => {
                        self.until = Some(
                            Instant::now() + Duration::from_millis(self.c.overlay.done_flash_ms),
                        );
                        self.render(el)?
                    }
                    _ => self.render(el)?,
                }
            }
            failure @ (Msg::Error(_) | Msg::Retryable(..)) => {
                let (message, retry_entry_id) = match failure {
                    Msg::Error(message) => (message, None),
                    Msg::Retryable(message, id) => (message, Some(id)),
                    _ => unreachable!(),
                };
                for tx in [self.started_reply.take(), self.stop_reply.take()]
                    .into_iter()
                    .flatten()
                {
                    let _ = tx.send(ipc::Response::Error {
                        error: message.clone(),
                    });
                }
                eprintln!("{message}");
                self.info = message.clone();
                self.redraw();
                self.state = OverlayState {
                    phase: Phase::Error,
                    retry_entry_id,
                    message,
                    ..Default::default()
                };
                self.until = Some(
                    Instant::now()
                        + Duration::from_secs(if retry_entry_id.is_some() { 8 } else { 3 }),
                );
                self.status();
                self.render(el)?
            }
            Msg::Copy(text) => {
                let mut c = self.c.clone();
                c.paste_mode = PasteMode::CopyOnly;
                paste::paste(&text, &c, None)?
            }
            Msg::Insert(text) => {
                self.close_settings();
                let mut c = self.c.clone();
                if c.paste_mode == PasteMode::CopyOnly {
                    c.paste_mode = PasteMode::AutoPasteRestore
                }
                let h = self.previous;
                let ok = window::focus(h);
                let p = self.proxy.clone();
                std::thread::spawn(move || {
                    let r = if ok {
                        paste::paste(&text, &c, Some(h))
                    } else {
                        c.paste_mode = PasteMode::CopyOnly;
                        paste::paste(&text, &c, None)
                            .and_then(|_| anyhow::bail!("Окно недоступно, текст скопирован"))
                    };
                    if let Err(e) = r {
                        let _ = p.send_event(Msg::Error(e.to_string()));
                    }
                });
            }
            Msg::Exit => el.exit(),
        }
        Ok(())
    }
    fn init(&mut self, el: &ActiveEventLoop) -> Result<()> {
        if self.cli.smoke {
            self.active = window::active().unwrap_or_default();
            self.state = OverlayState {
                phase: Phase::Listening,
                committed: "В пятницу проверим голосовой ввод и добавим".into(),
                partial: "новые термины".into(),
                tail: "в словарь проекта.".into(),
                badge: "ctx: GitLab".into(),
                elapsed: 3200,
                bands: [0.3, 0.65, 1., 0.48, 0.22],
                ..Default::default()
            };
            self.render(el)?;
            self.until = Some(Instant::now() + Duration::from_secs(2));
            return Ok(());
        }
        if self.cli.settings_smoke {
            self.open(el, self.cli.tab)?;
            self.until = Some(Instant::now() + Duration::from_millis(900));
            return Ok(());
        }
        let p = self.proxy.clone();
        ipc::listen(self.cli.addr.as_deref(), move |req, tx| {
            let _ = p.send_event(Msg::Request(req, tx));
        })?;
        self.tray = Some(tray::Tray::new(self.proxy.clone())?);
        let p = self.proxy.clone();
        self.keys = Some(hotkey::install(&self.c, move |ev| {
            let _ = p.send_event(Msg::Hot(ev));
        }));
        let paths = Paths::new(self.cli.config.clone(), self.cli.models.clone())?;
        if !self.path.exists() {
            self.c.save(&self.path)?
        }
        if self.c.auto_check_updates {
            let p = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let _ = p.send_event(Msg::Check(true));
            });
        }
        let data = paths.data.clone();
        koe_core::polish::Polisher::monitor(&self.polisher);
        self.worker = Some(engine::spawn(
            paths,
            self.proxy.clone(),
            self.c.history_limit,
            self.polisher.clone(),
        ));
        self.server = server::Api::new(data, self.worker.clone());
        self.server.configure(&self.c);
        Ok(())
    }
    fn fail(&mut self, el: &ActiveEventLoop, e: anyhow::Error) {
        self.fatal = Some(format!("{e:#}"));
        el.exit()
    }
}
impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.started = true;
            if let Err(e) = self.init(el) {
                self.fail(el, e)
            }
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, msg: Msg) {
        let fatal = matches!(msg, Msg::Error(_));
        if let Err(e) = self.event(el, msg) {
            if fatal {
                self.fail(el, e)
            } else {
                self.error(e)
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, ev: WindowEvent) {
        if let Some(pill) = self.pill.as_mut().filter(|p| p.accepts(id)) {
            use overlay::Hit;
            use winit::event::{ElementState, MouseButton};
            match ev {
                WindowEvent::CursorMoved { .. } | WindowEvent::CursorLeft { .. } => {
                    let pos = if let WindowEvent::CursorMoved { position, .. } = ev {
                        Some(position)
                    } else {
                        None
                    };
                    if pill.pointer(pos) {
                        self.until = pill
                            .hovered()
                            .is_none()
                            .then(|| Instant::now() + Duration::from_secs(8));
                        if let Err(e) = self.render(el) {
                            self.error(e)
                        }
                    }
                }
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state: ElementState::Pressed,
                    ..
                } => {
                    let Some(entry) = self.state.retry_entry_id else {
                        return;
                    };
                    let Some(button @ (Hit::Retry | Hit::Close)) = pill.hovered() else {
                        return;
                    };
                    self.until = None;
                    pill.hide();
                    self.state = OverlayState {
                        phase: Phase::Idle,
                        ..Default::default()
                    };
                    if button == Hit::Retry {
                        self.state.phase = Phase::Finishing;
                        self.send(Job::RerunAndPaste(
                            entry,
                            Box::new(self.c.clone()),
                            self.active.clone(),
                        ));
                        if let Err(e) = self.render(el) {
                            self.error(e)
                        }
                    }
                    self.status();
                    self.redraw();
                }
                _ => {}
            }
            return;
        }
        #[cfg(not(target_os = "linux"))]
        if let Some(s) = self.settings.as_mut().filter(|s| s.window.id() == id) {
            match ev {
                WindowEvent::CloseRequested => self.close_settings(),
                WindowEvent::Resized(_) => s.resize(),
                _ => {}
            }
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.polisher.shutdown();
        self.close_settings();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.until.is_some_and(|t| Instant::now() >= t) {
            self.until = None;
            if self.cli.settings_smoke {
                if let Err(e) = self
                    .settings
                    .as_ref()
                    .context("settings closed")
                    .and_then(|s| {
                        s.screenshot(self.cli.screenshot.as_deref().context("--screenshot")?)
                    })
                {
                    self.fail(el, e);
                }
                el.exit();
                return;
            }
            if self.cli.smoke {
                el.exit();
                return;
            }
            self.state.phase = Phase::Idle;
            self.state.retry_entry_id = None;
            if let Some(p) = &mut self.pill {
                p.hide()
            }
            self.status()
        }
        #[allow(unused_mut)]
        let mut flow = self.until.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        #[cfg(target_os = "linux")]
        if self.settings.is_some() {
            settings::pump();
            let tick = Instant::now() + Duration::from_millis(8);
            flow = match flow {
                ControlFlow::WaitUntil(deadline) => ControlFlow::WaitUntil(deadline.min(tick)),
                _ => ControlFlow::WaitUntil(tick),
            };
        }
        el.set_control_flow(flow);
    }
}
fn is_dark(c: &Config) -> bool {
    match c.overlay.theme {
        Theme::System => theme::dark(),
        Theme::Dark => true,
        Theme::Light => false,
    }
}
fn run(console: bool) -> Result<()> {
    let mut cli = Cli {
        addr: std::env::var("KOE_IPC_ADDR").ok(),
        ..Default::default()
    };
    let mut command = Vec::new();
    let mut json = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--updated" => {
                std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
            }
            "--ipc-addr" => {
                cli.addr = Some(
                    args.next()
                        .context("ipc-addr")?
                        .to_string_lossy()
                        .into_owned(),
                )
            }
            "--json" => json = true,
            "--models-dir" => cli.models = Some(args.next().context("models-dir")?.into()),
            "--config-dir" => cli.config = Some(args.next().context("config-dir")?.into()),
            "--smoke-settings" => cli.settings_smoke = true,
            "--scale" => {
                let n: f32 = args.next().context("scale")?.to_string_lossy().parse()?;
                anyhow::ensure!(n.is_finite());
                cli.scale = Some(n.clamp(1., 3.));
            }
            "--tab" => {
                cli.tab = args.next().context("tab")?.to_string_lossy().parse()?;
                anyhow::ensure!(cli.tab <= 3);
            }
            "--smoke-overlay" => cli.smoke = true,
            "--screenshot" => cli.screenshot = Some(args.next().context("screenshot")?.into()),
            "--theme" => {
                cli.theme = Some(
                    match args.next().context("theme")?.to_string_lossy().as_ref() {
                        "light" => Theme::Light,
                        "dark" => Theme::Dark,
                        _ => anyhow::bail!("light | dark"),
                    },
                )
            }
            _ => command.push(
                arg.into_string()
                    .map_err(|_| anyhow::anyhow!("Expected UTF-8 argument"))?,
            ),
        }
    }
    if console && command.is_empty() && !json {
        command.push("--help".into());
    }
    if !command.is_empty() || json {
        let args = command.iter().map(String::as_str).collect::<Vec<_>>();
        return cli::run(&args, &cli, json);
    }
    if !cli.smoke && !cli.settings_smoke {
        updater::cleanup_old();
    }
    let path = Paths::new(cli.config.clone(), cli.models.clone())?.config;
    let mut c = Config::load(&path)?;
    if let Some(theme) = cli.theme {
        c.overlay.theme = theme
    }
    let mut builder = EventLoop::<Msg>::with_user_event();
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        // Winit supplies a pointer to the MSG it is about to translate.
        builder.with_msg_hook(|msg| hotkey::window_message(unsafe { &*msg.cast() }));
    }
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_activate_ignoring_other_apps(false);
    }
    let el = builder.build()?;
    let proxy = el.create_proxy();
    let mut app = App {
        polisher: koe_core::polish::Polisher::new(
            Paths::new(cli.config.clone(), cli.models.clone())?,
            &c.polishing,
            move || {
                let _ = proxy.send_event(Msg::PolishRefresh);
            },
        ),
        polish_error: String::new(),
        started_reply: None,
        stop_reply: None,
        simd: String::new(),
        updates: Default::default(),
        proxy: el.create_proxy(),
        dark: is_dark(&c),
        c,
        path,
        cli,
        keys: None,
        worker: None,
        server: Default::default(),
        tray: None,
        settings: None,
        pill: None,
        state: OverlayState::default(),
        active: Default::default(),
        previous: 0,
        entries: vec![],
        playing: None,
        last: String::new(),
        info: "Загрузка модели…".into(),
        hot_error: String::new(),
        ready: false,
        until: None,
        fatal: None,
        started: false,
        stopping: false,
    };
    el.run_app(&mut app)?;
    if let Some(e) = app.fatal {
        anyhow::bail!("{e}")
    }
    Ok(())
}
pub fn main(console: bool) {
    if let Err(e) = run(console) {
        if std::env::args_os().any(|a| a == "--json" || a == "--help-json") {
            println!(
                "{}",
                serde_json::json!({"ok":false,"error":format!("{e:#}")})
            )
        } else {
            eprintln!("Koe · {e:#}");
        }
        std::process::exit(1)
    }
}
