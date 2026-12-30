use crate::{Msg, Proxy};
use anyhow::{Context, Result};
use koe_core::{
    asr::{badge, Engine, Live},
    audio,
    config::{Config, PasteMode, Paths},
    history::History,
    models,
    state::{OverlayState, Phase},
};
use koe_platform::{paste, window::ActiveWindow};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
pub enum Job {
    Start(Box<Config>, ActiveWindow),
    Stop,
    Cancel,
    Reload,
    Trim(usize),
    Remove(Option<u64>),
    Rerun(u64, Box<Config>),
    RerunAndPaste(u64, Box<Config>, ActiveWindow),
    Play(Option<u64>),
    Check,
    Quit,
}
pub fn spawn(
    paths: Paths,
    proxy: Proxy,
    limit: usize,
    polisher: std::sync::Arc<koe_core::polish::Polisher>,
) -> Sender<Job> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("koe-asr".into())
        .stack_size(12 << 20)
        .spawn(move || {
            let emit = |event| {
                let _ = proxy.send_event(event);
            };
            let mut history = match History::open(&paths.data) {
                Ok(h) => h,
                Err(e) => {
                    emit(Msg::Error(format!("history.json · {e}")));
                    return;
                }
            };
            if let Err(e) = history.trim(limit) {
                emit(Msg::Error(e.to_string()))
            }
            emit(Msg::Entries(history.entries.clone()));
            let download = || {
                let mut last = None;
                models::ensure_models(&paths.models, |file, n, total| {
                    if n > 0
                        && last.is_some_and(|t: Instant| t.elapsed() < Duration::from_millis(50))
                    {
                        return;
                    }
                    last = Some(Instant::now());
                    emit(Msg::Frame(OverlayState {
                        phase: Phase::DownloadingModels,
                        message: format!("Загрузка {file}…"),
                        download_progress: total.filter(|&v| v > 0).map(|v| n as f32 / v as f32),
                        ..Default::default()
                    }));
                    emit(Msg::Info(format!(
                        "Загрузка {file} · {} / {} КБ",
                        n / 1024,
                        total.unwrap_or(0) / 1024
                    )))
                })
            };
            let load = || -> Result<std::sync::Arc<Engine>> {
                download()?;
                let engine = std::sync::Arc::new(Engine::load(&paths.models)?);
                emit(Msg::Ready(
                    format!(
                        "en-ru-uk · {} мс · {}\n{}",
                        engine.model_load_ms,
                        engine.simd,
                        paths.models.display()
                    ),
                    engine.clone(),
                ));
                Ok(engine)
            };
            let mut engine = load().map_err(|e| emit(Msg::Error(e.to_string()))).ok();
            let mut playback = None;
            loop {
                let job = if playback.is_some() {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(j) => j,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(_) => {
                            if playback.as_ref().is_some_and(|p: &audio::Playback| {
                                p.done.load(std::sync::atomic::Ordering::Relaxed)
                            }) {
                                playback = None;
                                emit(Msg::Played(None))
                            }
                            continue;
                        }
                    }
                } else {
                    match rx.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    }
                };
                if matches!(job, Job::Quit) {
                    break;
                }
                let mut quit = false;
                let mut retry_id = None;
                let result = (|| -> Result<()> {
                    match job {
                        Job::Check => {
                            if engine.is_none() {
                                engine = Some(load()?)
                            } else {
                                download()?;
                                emit(Msg::Frame(OverlayState {
                                    phase: Phase::Idle,
                                    ..Default::default()
                                }));
                                emit(Msg::Info("Модели проверены".into()))
                            }
                        }
                        Job::Start(c, active) => {
                            playback = None;
                            emit(Msg::Played(None));
                            let e = engine.as_ref().context("Модель недоступна")?;
                            record(
                                &c,
                                e,
                                &mut history,
                                active,
                                &rx,
                                &emit,
                                &mut quit,
                                &polisher,
                                &mut retry_id,
                            )?
                        }
                        Job::RerunAndPaste(id, c, active) => {
                            playback = None;
                            emit(Msg::Played(None));
                            history.reload()?;
                            retry_id = Some(id);
                            history.rerun_entry(
                                id,
                                &c,
                                engine.as_ref().context("Модель недоступна")?,
                            )?;
                            let e = history
                                .entries
                                .iter()
                                .find(|e| e.id == id)
                                .context("Запись удалена")?;
                            let (text, ms, audio_ms) = (e.text.clone(), e.finish_ms, e.audio_ms);
                            let state = OverlayState {
                                phase: Phase::Finishing,
                                ..Default::default()
                            };
                            finish(
                                &c,
                                &mut history,
                                Some(id),
                                &active,
                                &emit,
                                &polisher,
                                state,
                                text,
                                ms,
                                audio_ms,
                                false,
                            )?;
                        }
                        Job::Reload => history.reload()?,
                        Job::Trim(n) => history.trim(n)?,
                        Job::Remove(id) => {
                            playback = None;
                            emit(Msg::Played(None));
                            history.remove(id)?
                        }
                        Job::Rerun(id, c) => history.rerun_entry(
                            id,
                            &c,
                            engine.as_ref().context("Модель недоступна")?,
                        )?,
                        Job::Play(id) => {
                            playback = None;
                            playback = match id {
                                Some(id) => Some(audio::Playback::start(history.audio(id)?)?),
                                None => None,
                            };
                            emit(Msg::Played(id))
                        }
                        _ => {}
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    if let Some(id) = retry_id.filter(|id| history.wav(*id).is_file()) {
                        emit(Msg::Retryable(e.to_string(), id))
                    } else {
                        emit(Msg::Error(e.to_string()))
                    }
                }
                emit(Msg::Entries(history.entries.clone()));
                if quit {
                    break;
                }
            }
            emit(Msg::Exit);
        })
        .unwrap();
    tx
}

fn record(
    c: &Config,
    e: &Engine,
    h: &mut History,
    active: ActiveWindow,
    rx: &Receiver<Job>,
    emit: &impl Fn(Msg),
    quit: &mut bool,
    polisher: &koe_core::polish::Polisher,
    retry_id: &mut Option<u64>,
) -> Result<()> {
    let title = if c.context_window_title {
        active.title.as_str()
    } else {
        ""
    };
    let (tx, audio) = mpsc::channel();
    let stream = audio::capture(c.input_device.as_deref(), move |v| {
        let _ = tx.send(v);
    })?;
    emit(Msg::Started);
    let models = e.models.with_thread_count(c.threads());
    let mut live = catch_unwind(AssertUnwindSafe(|| Live::new(&models, c, title)))
        .ok()
        .and_then(Result::ok);
    let mut pcm = Vec::new();
    let mut state = OverlayState {
        phase: Phase::Listening,
        badge: badge(title),
        ..Default::default()
    };
    let mut last = Instant::now();
    let mut error = None;
    loop {
        match rx.try_recv() {
            Ok(Job::Stop) => break,
            Ok(Job::Cancel) => {
                state.phase.cancel();
                emit(Msg::Frame(state));
                emit(Msg::Recorded(koe_platform::ipc::Response::Ok));
                return Ok(());
            }
            Ok(Job::Reload) => {
                h.reload()?;
                emit(Msg::Entries(h.entries.clone()))
            }
            Ok(Job::Trim(n)) => {
                h.trim(n)?;
                emit(Msg::Entries(h.entries.clone()))
            }
            Ok(Job::Quit) | Err(mpsc::TryRecvError::Disconnected) => {
                *quit = true;
                break;
            }
            _ => {}
        }
        match audio.recv_timeout(Duration::from_millis(20)) {
            Ok(Ok((chunk, bands))) => {
                pcm.extend_from_slice(&chunk);
                state.elapsed = pcm.len() as u64 / 16;
                state.bands = bands;
                if let Some(decoder) = live.as_mut() {
                    if catch_unwind(AssertUnwindSafe(|| decoder.push(&chunk, &mut state))).is_err()
                    {
                        live = None
                    }
                }
                if last.elapsed() >= Duration::from_millis(32) {
                    emit(Msg::Frame(state.clone()));
                    last = Instant::now()
                }
            }
            Ok(Err(e)) => {
                error = Some(e);
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                error = Some(anyhow::anyhow!("Потерян микрофон"));
                break;
            }
            _ => {}
        }
    }
    drop(stream);
    let end = pcm.len();
    for (chunk, _) in audio.try_iter().flatten() {
        pcm.extend(chunk)
    }
    if !state.phase.stop(pcm.len() as u64 / 16) {
        if let Some(e) = error {
            return Err(e);
        }
        emit(Msg::Frame(state));
        emit(Msg::Recorded(koe_platform::ipc::Response::RecordResult {
            id: None,
            status: "empty".into(),
            text: String::new(),
            audio_ms: pcm.len() as u64 / 16,
            finish_ms: 0,
            wav_path: None,
            pasted: false,
        }));
        return Ok(());
    }
    emit(Msg::Frame(state.clone()));
    let started = Instant::now();
    let id = h.stage(c, title, &pcm)?;
    *retry_id = id.filter(|_| c.save_audio_recordings);
    let result = match live {
        Some(mut decoder) => catch_unwind(AssertUnwindSafe(|| {
            if end < pcm.len() {
                decoder.push(&pcm[end..], &mut state)
            }
            decoder.finish(&mut state)
        }))
        .map_err(|_| "Ошибка TinyASR".to_owned()),
        None => Err("Ошибка декодера".to_owned()),
    };
    let ms = started.elapsed().as_millis() as u64;
    if let Some(id) = id {
        h.complete(id, &c.language, result.clone(), ms)?
    }
    if let Some(err) = error {
        return Err(err);
    }
    let text = result.map_err(anyhow::Error::msg)?;
    finish(
        c,
        h,
        id,
        &active,
        emit,
        polisher,
        state,
        text,
        ms,
        pcm.len() as u64 / 16,
        *quit,
    )
}

fn finish(
    c: &Config,
    h: &mut History,
    id: Option<u64>,
    active: &ActiveWindow,
    emit: &impl Fn(Msg),
    polisher: &koe_core::polish::Polisher,
    mut state: OverlayState,
    mut text: String,
    ms: u64,
    audio_ms: u64,
    quit: bool,
) -> Result<()> {
    let title = if c.context_window_title {
        &active.title
    } else {
        ""
    };
    if !quit && !text.trim().is_empty() && polisher.available(&c.polishing) {
        state.phase = Phase::Polishing;
        state.committed = text.clone();
        state.partial.clear();
        state.tail.clear();
        emit(Msg::Frame(state.clone()));
        let out = polisher.polish_text(&text, &c.language, &c.polishing, &c.context_vocab, title);
        if out.ok {
            if let Some(id) = id {
                if let Err(e) = h.save_polish(id, &out) {
                    eprintln!("Koe · история: {e}");
                }
            }
            text = out.text;
        }
    }
    let result = koe_platform::ipc::Response::RecordResult {
        id,
        status: if text.is_empty() { "empty" } else { "ok" }.into(),
        text: text.clone(),
        audio_ms,
        finish_ms: ms,
        wav_path: id.filter(|_| c.save_audio_recordings).map(|i| h.wav(i)),
        pasted: !text.is_empty() && c.paste_mode != PasteMode::CopyOnly,
    };
    if text.is_empty() || quit {
        state.phase.cancel();
        emit(Msg::Frame(state));
        emit(Msg::Recorded(result));
        return Ok(());
    }
    emit(Msg::Last(text.clone()));
    paste::paste(&text, c, Some(active.handle))?;
    state.phase.finish(true);
    state.message = format!(
        "{} · {ms} мс",
        if c.paste_mode == PasteMode::CopyOnly {
            "Скопировано"
        } else {
            "Вставлено"
        }
    );
    emit(Msg::Frame(state));
    emit(Msg::Recorded(result));
    Ok(())
}
