use super::*;
use anyhow::ensure;
use koe_platform::ipc::{Mode, Reply, Request, Response, Tab};
use serde_json::json;

impl App {
    pub(super) fn control(
        &mut self,
        el: &ActiveEventLoop,
        req: Request,
        tx: &Reply,
    ) -> Result<Option<Response>> {
        use Request::*;
        let paused = self.tray.as_ref().is_some_and(|t| t.pause.is_checked());
        match req {
            Status => {
                return Ok(Some(Response::Status {
                    fields: json!({
                    "server":self.server.status(&self.c.server),
                    "running":true,"version":env!("CARGO_PKG_VERSION"),"phase":format!("{:?}",self.state.phase),
                    "language":self.c.language,"beam":self.c.beam,"threads":self.c.threads,"paused":paused,
                    "ready":self.ready,"simd":self.simd,"hotkey":options::binding(&self.c.hotkey),
                    "history_hotkey":self.c.history_hotkey.as_ref().map(options::binding),"paste_mode":options::get(&self.c,"paste_mode")?,
                    "input_device":self.c.input_device,"models_dir":Paths::new(self.cli.config.clone(),self.cli.models.clone())?.models,
                    "config_path":std::path::absolute(&self.path)?,"history_count":self.entries.len(),"update_available":self.updates.release.is_some()
                    }),
                }))
            }
            Pause { mode } => {
                let paused = match mode {
                    Mode::On => true,
                    Mode::Off => false,
                    Mode::Toggle => !paused,
                };
                self.tray
                    .as_ref()
                    .context("tray")?
                    .pause
                    .set_checked(paused);
                self.rebind();
                return Ok(Some(Response::Paused { paused }));
            }
            ReloadConfig => {
                let c = Config::load(&self.path)?;
                if c.autostart != self.c.autostart {
                    autostart::set(c.autostart)?
                }
                if c.history_limit != self.c.history_limit {
                    self.send(Job::Trim(c.history_limit))
                }
                self.c = c;
                self.server.configure(&self.c);
                self.dark = is_dark(&self.c);
                if let Some(s) = &mut self.settings {
                    s.controls.capture = None;
                }
                self.rebind();
                self.status();
                self.redraw();
                if self.busy() {
                    self.render(el)?
                }
            }
            ReloadHistory => {
                self.entries = koe_core::history::History::open(&self.path_data()?)?.entries;
                self.last = self
                    .entries
                    .iter()
                    .find(|e| !e.text.is_empty())
                    .map(|e| e.text.clone())
                    .unwrap_or_default();
                self.send(Job::Reload);
                self.redraw()
            }
            HistoryCopy { id } | HistoryInsert { id } => {
                let history = koe_core::history::History::open(&self.path_data()?)?;
                let e = history
                    .entries
                    .into_iter()
                    .find(|e| e.id == id)
                    .context("unknown id")?;
                ensure!(!e.text.is_empty(), "empty transcript");
                let mut c = self.c.clone();
                if matches!(req, HistoryCopy { .. }) {
                    c.paste_mode = PasteMode::CopyOnly
                } else if c.paste_mode == PasteMode::CopyOnly {
                    c.paste_mode = PasteMode::AutoPasteRestore
                }
                paste::paste(&e.text, &c, None)?
            }
            OpenUi { tab } => self.open(el, if tab == Tab::Settings { 0 } else { 2 })?,
            Quit => {
                ensure!(self.updates.progress.is_none(), "update in progress");
                self.event(el, Msg::Menu("quit".into()))?;
            }
            RecordCancel => {
                ensure!(self.state.phase == Phase::Listening, "not recording");
                self.stopping = true;
                self.state.phase = Phase::Finishing;
                self.stop_reply = Some(tx.clone());
                self.send(Job::Cancel);
                return Ok(None);
            }
            RecordStart | RecordToggle | RecordStop { .. } => {
                ensure!(self.updates.progress.is_none(), "update in progress");
                if matches!(req, RecordStop { .. })
                    || req == RecordToggle && self.state.phase == Phase::Listening
                {
                    ensure!(self.state.phase == Phase::Listening, "not recording");
                    self.action(el, Command::Stop)?;
                    if matches!(req, RecordStop { wait: true, .. }) {
                        self.stop_reply = Some(tx.clone());
                        return Ok(None);
                    }
                } else {
                    ensure!(self.ready && !self.busy(), "Koe is busy or not ready");
                    self.action(el, Command::Start)?;
                    self.started_reply = Some(tx.clone());
                    return Ok(None);
                }
            }
        }
        Ok(Some(Response::Ok))
    }
    fn path_data(&self) -> Result<PathBuf> {
        Ok(Paths::new(self.cli.config.clone(), self.cli.models.clone())?.data)
    }
}
