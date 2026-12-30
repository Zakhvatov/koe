use crate::{
    options::{self, get, set},
    Cli,
};
use anyhow::{bail, ensure, Context, Result};
use koe_core::{
    asr::Engine,
    audio,
    config::*,
    decode,
    history::{Entry, History, Status},
    models, updater,
};
use koe_platform::{
    autostart,
    ipc::{self, Mode, Request, Request::*, Tab},
    paste,
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");
pub fn run(args: &[&str], cli: &Cli, json_mode: bool) -> Result<()> {
    if args.first() == Some(&"help")
        || args
            .iter()
            .any(|a| matches!(*a, "--help-json" | "--help" | "-h"))
    {
        return crate::help::print(args, json_mode || args.contains(&"--help-json"));
    }
    let mut value = execute(args, cli)?;
    if json_mode {
        if value.get("ok").is_none() {
            value["ok"] = json!(true);
        }
        println!("{value}")
    } else if let Some(text) = value["text"].as_str() {
        if args.contains(&"--timestamps") {
            for w in value["words"].as_array().context("words")? {
                println!(
                    "[{:.2}–{:.2}] {}",
                    w["start"].as_f64().unwrap_or_default(),
                    w["end"].as_f64().unwrap_or_default(),
                    w["text"].as_str().unwrap_or_default()
                )
            }
        } else {
            println!("{text}")
        }
    } else if let Some(v) = value.get("value") {
        println!(
            "{}",
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
        )
    } else if value == json!({}) {
        println!("OK")
    } else {
        println!("{}", serde_json::to_string_pretty(&value)?)
    }
    if value["ok"] == false {
        if !json_mode {
            eprintln!(
                "Koe · {}",
                value["error"].as_str().unwrap_or("Ошибка полишинга")
            );
        }
        std::process::exit(1)
    }
    Ok(())
}
fn polish_action(args: &[&str]) -> Result<koe_core::polish::Action> {
    use koe_core::polish::{Action, MODELS};
    let model = |s: &str| {
        MODELS
            .into_iter()
            .find(|m| m.id() == s)
            .context("qwen3-4b | t-lite-2.1")
    };
    Ok(match args {
        ["polish", "status"] => Action::Status,
        ["polish", "download", id] => Action::Download(model(id)?),
        ["polish", "delete", id] => Action::Delete(model(id)?),
        ["polish", "unload"] => Action::Unload,
        ["polish", "cancel"] => Action::Cancel,
        ["polish", "text", raw, opts @ ..] => Action::Text {
            raw: (*raw).into(),
            mode: match opts {
                [] => None,
                ["--mode", m] => Some(match *m {
                    "PunctuationAndFillers" | "fillers" | "punctuation-and-fillers" => {
                        PolishMode::PunctuationAndFillers
                    }
                    "PunctuationOnly" | "punctuation" | "punctuation-only" => {
                        PolishMode::PunctuationOnly
                    }
                    "Formal" | "formal" => PolishMode::Formal,
                    _ => bail!("mode: fillers | punctuation | formal"),
                }),
                _ => bail!("expected --mode MODE"),
            },
        },
        ["history", "polish", id] => Action::History(id.parse()?),
        _ => bail!("koe-ctl help polish"),
    })
}

#[test]
fn polish_commands() {
    use koe_core::polish::Action;
    assert_eq!(
        polish_action(&["polish", "text", "да", "--mode", "formal"]).unwrap(),
        Action::Text {
            raw: "да".into(),
            mode: Some(PolishMode::Formal)
        }
    );
    assert_eq!(
        polish_action(&["history", "polish", "4"]).unwrap(),
        Action::History(4)
    );
    assert_eq!(
        polish_action(&["polish", "download", "qwen3-4b"]).unwrap(),
        Action::Download(PolishModel::Qwen3_4B)
    );
    assert_eq!(
        polish_action(&["polish", "delete", "t-lite-2.1"]).unwrap(),
        Action::Delete(PolishModel::Tlite21)
    );
    assert!(polish_action(&["polish", "text", "да", "--mode", "bad"]).is_err());
    assert!(polish_action(&["polish", "delete", "../outside"]).is_err());
}

fn execute(args: &[&str], cli: &Cli) -> Result<Value> {
    if args.contains(&"--version") || args.contains(&"-V") {
        return Ok(json!({"version":VERSION,"text":format!("koe-ctl {VERSION}")}));
    }
    let p = Paths::new(cli.config.clone(), cli.models.clone())?;
    let call = |r| ipc::call(cli.addr.as_deref(), r);
    let live = |r| -> Result<Value> {
        let mut v = json!(call(r)?.context("Koe is not running")?);
        v.as_object_mut().unwrap().remove("type");
        Ok(v)
    };
    let same_profile = |fields: &Value| {
        fields["config_path"].as_str().is_some_and(|s| {
            let other = std::path::Path::new(s);
            other
                .canonicalize()
                .is_ok_and(|a| p.config.canonicalize().is_ok_and(|b| a == b))
                || other == p.config
        })
    };
    let reload = |r| -> Result<bool> {
        let Some(ipc::Response::Status { fields }) = call(Status)? else {
            return Ok(false);
        };
        if !same_profile(&fields) {
            return Ok(false);
        }
        live(r)?;
        Ok(true)
    };
    let files = || {
        models::FILES.map(|name| {
            let path = p.models.join(name);
            let size = path
                .metadata()
                .ok()
                .filter(|m| m.is_file())
                .map_or(0, |m| m.len());
            json!({"name":name,"path":path,"size":size,"present":size>0})
        })
    };
    let ready = || files().iter().all(|f| f["present"] == true);
    match args {
        ["polish", ..] | ["history", "polish", ..] => {
            let action = polish_action(args)?;
            if let Some(ipc::Response::Status { fields }) = call(Status)? {
                ensure!(
                    same_profile(&fields),
                    "Koe is running with a different profile"
                );
                return live(Polish { action });
            }
            let c = Config::load(&p.config)?;
            return koe_core::polish::Polisher::new(p, &c.polishing, || {}).execute(&c, action);
        }
        ["status"] | [] => {
            return match call(Status)? {
                Some(r) => {
                    let mut v = json!(r);
                    v.as_object_mut().unwrap().remove("type");
                    Ok(v)
                }
                None => Ok(
                    json!({"running":false,"version":VERSION,"config_path":p.config,"models_ready":ready(),
                        "server":crate::server::Api::default().status(&Config::load(&p.config)?.server)}),
                ),
            }
        }
        ["quit"] => return live(Quit),
        ["pause", mode] => {
            return live(Pause {
                mode: match *mode {
                    "on" => Mode::On,
                    "off" => Mode::Off,
                    "toggle" => Mode::Toggle,
                    _ => bail!("on|off|toggle"),
                },
            })
        }
        ["open"] | ["ui" | "open", "settings"] => return live(OpenUi { tab: Tab::Settings }),
        ["ui" | "open", "dictionary"] => {
            return live(OpenUi {
                tab: Tab::Dictionary,
            })
        }
        ["ui" | "open", "polishing"] => {
            return live(OpenUi {
                tab: Tab::Polishing,
            })
        }
        ["open", "history"] => return live(OpenUi { tab: Tab::History }),
        ["ui" | "trigger", "history"] => return live(OpenUi { tab: Tab::History }),
        ["history", "open"] => return live(OpenUi { tab: Tab::History }),
        ["trigger" | "record", "start"] => return live(RecordStart),
        ["trigger" | "record", "cancel"] => return live(RecordCancel),
        ["trigger" | "record", "toggle"] => return live(RecordToggle),
        ["trigger" | "record", "stop", rest @ ..] => {
            let mut wait = false;
            let mut timeout_ms = 30000;
            let mut it = rest.iter();
            while let Some(flag) = it.next() {
                match *flag {
                    "--wait" => wait = true,
                    "--timeout" => {
                        let secs = it.next().context("timeout")?.parse::<u64>()?;
                        ensure!((1..=86400).contains(&secs), "timeout: 1..86400 seconds");
                        timeout_ms = secs * 1000
                    }
                    _ => bail!("unknown option {flag}"),
                }
            }
            return live(RecordStop { wait, timeout_ms });
        }
        ["models", action @ ("status" | "download")] => {
            if *action == "download" {
                models::ensure_models(&p.models, |_, _, _| {})?
            }
            return Ok(json!({"models":files(),"models_ready":ready(),"models_dir":p.models}));
        }
        ["config", "keys"] => return Ok(json!({"keys":options::keys()})),
        _ => {}
    }
    let mut c = if args == ["config", "reset"] {
        Config::default()
    } else {
        Config::load(&p.config)?
    };
    let save = |c: &Config, apply: bool, trim: bool| -> Result<bool> {
        if apply {
            autostart::set(c.autostart)?
        }
        c.save(&p.config)?;
        if trim {
            History::open(&p.data)?.trim(c.history_limit)?;
        }
        reload(ReloadConfig)
    };
    match args {
        ["config", "show"] => Ok(json!({"config":c})),
        ["config", "get", k] => Ok(json!({"key":k,"value":get(&c,k)?})),
        ["config", "set", k, s] => {
            set(&mut c, k, s)?;
            Ok(
                json!({"key":k,"value":get(&c,k)?,"reloaded":save(&c,*k=="autostart",*k=="history_limit")?}),
            )
        }
        ["config", "reset"] => {
            let apply = Config::load(&p.config).is_ok_and(|old| old.autostart);
            Ok(json!({"config":c,"reloaded":save(&c,apply,true)?}))
        }
        ["vocab", action, terms @ ..] => {
            let mut words = terms_of(&c.context_vocab);
            let input = terms_of(&terms.join(","));
            match *action {
                "list" if terms.is_empty() => return Ok(json!({"terms":words})),
                "clear" if terms.is_empty() => words.clear(),
                "remove" if !input.is_empty() => words.retain(|w| !input.contains(w)),
                "add" if !input.is_empty() => {
                    words.extend(input);
                    words = terms_of(&words.join(","))
                }
                _ => bail!("vocab list|clear|add TERMS...|remove TERMS..."),
            }
            c.context_vocab = words.join(", ");
            Ok(json!({"terms":words,"reloaded":save(&c,false,false)?}))
        }
        ["devices"] => {
            let default = audio::default_device();
            let selected = c.input_device.as_ref().or(default.as_ref());
            let devices = audio::devices()?
                .into_iter()
                .map(|name| json!({"selected":Some(&name)==selected,"default":Some(&name)==default.as_ref(),"name":name}))
                .collect::<Vec<_>>();
            Ok(json!({"devices":devices,"input_device":c.input_device}))
        }
        ["update", action @ ("check" | "apply")] => {
            let release = updater::check(&c.update_repo)?;
            let apply = *action == "apply" && release.is_some();
            if let Some(r) = release.as_ref().filter(|_| apply) {
                ensure!(
                    call(Status)?.is_none(),
                    "Quit Koe before applying the update"
                );
                let mut gui_args = Vec::<std::ffi::OsString>::new();
                if let Some(addr) = &cli.addr {
                    gui_args.extend(["--ipc-addr".into(), addr.into()]);
                }
                for (flag, dir) in [("--config-dir", &cli.config), ("--models-dir", &cli.models)] {
                    if let Some(dir) = dir {
                        gui_args.extend([flag.into(), dir.into()]);
                    }
                }
                r.apply(|_| {}, gui_args)?;
            }
            Ok(
                json!({"version":VERSION,"update_available":release.is_some(),"latest":release.map(|r|r.version),"applied":apply && !cfg!(target_os="macos"),"installer_opened":apply && cfg!(target_os="macos")}),
            )
        }
        ["transcribe", path, flags @ ..] => {
            let (title, save) = inference_options(&mut c, flags, true)?;
            let pcm = decode::decode(path)?;
            ensure!(!pcm.is_empty(), "empty audio");
            let engine =
                Engine::load(&p.models).context("Load models with koe-ctl models download")?;
            let start = Instant::now();
            let (text, words) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                engine.transcript(&c, &title, &pcm)
            }))
            .map_err(|payload| {
                let msg = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("non-string panic payload");
                anyhow::anyhow!("TinyASR inference failed: {msg}")
            })??;
            let elapsed = start.elapsed().as_secs_f64().max(1e-9);
            let seconds = pcm.len() as f64 / 16000.;
            let ms = (elapsed * 1000.) as u64;
            let words = words
                .iter()
                .map(|w| json!({"text":w.text,"start":w.start,"end":w.end}))
                .collect::<Vec<_>>();
            let mut out = json!({"text":text,"words":words,"audio_ms":pcm.len()/16,"infer_ms":ms,"rtf":elapsed/seconds,"speed_x":seconds/elapsed,"lang":c.language,"beam":c.beam});
            if save {
                c.save_audio_recordings = true;
                let mut h = History::open(&p.data)?;
                let id = h.import(&c, &title, &pcm)?;
                h.complete(id, &c.language, Ok(text), ms)?;
                out["history_id"] = json!(id);
                out["reloaded"] = json!(reload(ReloadHistory)?);
            }
            Ok(out)
        }
        ["history", rest @ ..] => {
            let mut h = History::open(&p.data)?;
            match rest {
                ["list", flags @ ..] => list(&h, flags),
                ["clear"] => {
                    h.remove(None)?;
                    Ok(json!({"reloaded":reload(ReloadHistory)?}))
                }
                [action, s, flags @ ..] => {
                    let id = s.parse::<u64>()?;
                    let entry = h
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .context("unknown history id")?;
                    ensure!(*action == "rerun" || flags.is_empty(), "unexpected flags");
                    match *action {
                        "show" => Ok(
                            json!({"entry":entry,"wav_path":entry.audio_file.as_ref().map(|_|h.wav(id))}),
                        ),
                        "delete" => {
                            h.remove(Some(id))?;
                            Ok(json!({"id":id,"reloaded":reload(ReloadHistory)?}))
                        }
                        "rerun" => {
                            inference_options(&mut c, flags, false)?;
                            h.rerun_entry(id, &c, &Engine::load(&p.models)?)?;
                            let reloaded = reload(ReloadHistory)?;
                            let e = h
                                .entries
                                .iter()
                                .find(|e| e.id == id)
                                .context("deleted entry")?;
                            if let Status::Failed(err) = &e.status {
                                bail!("{err}")
                            }
                            Ok(json!({"entry":e,"reloaded":reloaded}))
                        }
                        "copy" | "insert" => {
                            ensure!(!entry.text.is_empty(), "empty transcript");
                            if let Some(ipc::Response::Status { fields }) = call(Request::Status)? {
                                if same_profile(&fields) {
                                    return live(if *action == "copy" {
                                        HistoryCopy { id }
                                    } else {
                                        HistoryInsert { id }
                                    });
                                }
                            }
                            if *action == "copy" {
                                c.paste_mode = PasteMode::CopyOnly
                            } else if c.paste_mode == PasteMode::CopyOnly {
                                c.paste_mode = PasteMode::AutoPasteRestore
                            }
                            paste::paste(&entry.text, &c, None)?;
                            if c.paste_mode == PasteMode::AutoPasteRestore {
                                std::thread::sleep(Duration::from_millis(
                                    c.restore_clipboard_delay_ms.saturating_add(30),
                                ))
                            }
                            Ok(json!({"id":id}))
                        }
                        _ => bail!("unknown history action"),
                    }
                }
                _ => bail!("history list|show|copy|insert|rerun|delete|clear|open"),
            }
        }
        _ => bail!("Invalid command or arguments. See koe-ctl --help"),
    }
}

fn terms_of(s: &str) -> Vec<String> {
    let mut words = vec![];
    for w in s
        .split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !words.iter().any(|v| v == w) {
            words.push(w.to_string())
        }
    }
    words
}
fn inference_options(c: &mut Config, flags: &[&str], file: bool) -> Result<(String, bool)> {
    let mut title = String::new();
    let mut save = false;
    let mut iter = flags.iter().copied();
    while let Some(flag) = iter.next() {
        let mut value = || {
            iter.next()
                .with_context(|| format!("missing value for {flag}"))
        };
        match flag {
            "--lang" => set(c, "language", value()?)?,
            "--beam" => set(c, "beam", value()?)?,
            "--threads" => set(c, "threads", value()?)?,
            "--vocab" => set(c, "context_vocab", value()?)?,
            "--context" if file => {
                title = value()?.into();
                c.context_window_title = true
            }
            "--score" if file => set(c, "context_score", value()?)?,
            "--save" if file => save = true,
            "--timestamps" if file => {}
            _ => bail!("unknown option {flag}"),
        }
    }
    Ok((title, save))
}
fn list(h: &History, flags: &[&str]) -> Result<Value> {
    let mut limit = usize::MAX;
    let mut query = String::new();
    let mut status = None;
    for pair in flags.chunks(2) {
        match pair {
            ["--limit", s] => limit = s.parse()?,
            ["--query", s] => query = s.to_lowercase(),
            ["--status", s @ ("ok" | "empty" | "failed")] => status = Some(*s),
            _ => bail!("--limit N | --query TEXT | --status ok|empty|failed"),
        }
    }
    let entries: Vec<&Entry> = h
        .entries
        .iter()
        .filter(|e| {
            let name = match e.status {
                Status::Ok => "ok",
                Status::Empty => "empty",
                Status::Failed(_) => "failed",
            };
            status.is_none_or(|s| s == name)
                && (e.text.to_lowercase().contains(&query)
                    || e.window_title.to_lowercase().contains(&query))
        })
        .take(limit)
        .collect();
    Ok(json!({"entries":entries}))
}
