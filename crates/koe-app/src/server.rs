use crate::engine::Job;
use anyhow::{ensure, Context, Result};
use koe_core::{
    asr::Engine,
    config::{Config, ServerConfig},
    decode,
    history::History,
};
use memchr::memmem;
use serde_json::{json, Value};
use std::{
    io::Read,
    path::PathBuf,
    sync::{mpsc::Sender, Arc, OnceLock, RwLock},
    thread,
    time::Instant,
};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Method, Request, Response, Server};

const LIMIT: usize = 50 << 20;
#[cfg(test)]
mod tests;
const JSON: &str = "application/json";
pub fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/v1")
}

#[derive(Default)]
pub struct Api {
    context: Arc<State>,
    listener: Option<Listener>,
    pub error: Option<String>,
}
#[derive(Default)]
struct State {
    data: PathBuf,
    jobs: Option<Sender<Job>>,
    engine: OnceLock<Arc<Engine>>,
    config: RwLock<Config>,
}
struct Listener {
    server: Arc<Server>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.server.unblock();
    }
}
impl Api {
    pub fn new(data: PathBuf, jobs: Option<Sender<Job>>) -> Self {
        Self {
            context: Arc::new(State {
                data,
                jobs,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    pub fn ready(&self, engine: Arc<Engine>) {
        let _ = self.context.engine.set(engine);
    }
    pub fn configure(&mut self, c: &Config) {
        let old_port = self.context.config.read().unwrap().server.port;
        *self.context.config.write().unwrap() = c.clone();
        if !c.server.enabled || c.server.port != old_port {
            self.listener = None;
        }
        self.error = None;
        if c.server.enabled && self.listener.is_none() {
            match listen(c.server.port, self.context.clone()) {
                Ok(l) => self.listener = Some(l),
                Err(e) => self.error = Some(format!("Порт {} · {e}", c.server.port)),
            }
        }
    }
    pub fn status(&self, s: &ServerConfig) -> Value {
        json!({"enabled":s.enabled,"listening":self.listener.is_some(),"url":url(s.port),
            "error":self.error,"auth_required":!s.api_key.is_empty()})
    }
}

// Stop accepting immediately on reconfiguration, even while inference is running.
fn listen(port: u16, state: Arc<State>) -> Result<Listener> {
    let server = Arc::new(Server::http(("127.0.0.1", port)).map_err(anyhow::Error::from_boxed)?);
    // Keep the socket alive only while waiting, never during upload or inference.
    let http = Arc::downgrade(&server);
    thread::Builder::new()
        .name("koe-http".into())
        .stack_size(12 << 20)
        .spawn(move || loop {
            let Some(listener) = http.upgrade() else {
                break;
            };
            let Ok(mut req) = listener.recv() else { break };
            drop(listener);
            if http.strong_count() == 0 {
                break;
            }
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(&mut req, &state)));
            let reply = match result {
                Ok(Ok(reply)) => reply,
                Ok(Err(e)) => error(400, &format!("{e:#}")),
                Err(p) => {
                    let msg = p
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| p.downcast_ref::<&str>().copied())
                        .unwrap_or("non-string panic payload");
                    error(500, &format!("TinyASR inference failed: {msg}"))
                }
            };
            respond(req, reply);
        })?;
    Ok(Listener { server })
}

type Reply = (u16, &'static str, String);
fn error(code: u16, message: &str) -> Reply {
    let kind = if code >= 500 {
        "server_error"
    } else {
        "invalid_request_error"
    };
    (
        code,
        JSON,
        json!({"error":{"message":message,"type":kind}}).to_string(),
    )
}
fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}
fn local(origin: &str) -> bool {
    let Some(host) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let (host, port) = host.split_once(':').unwrap_or((host, "80"));
    matches!(host, "localhost" | "127.0.0.1") && port.parse::<u16>().is_ok()
}
fn respond(req: Request, (code, mime, body): Reply) {
    let mut res = Response::from_data(body.into_bytes()).with_status_code(code);
    let mut add = |k: &str, v: &str| res.add_header(Header::from_bytes(k, v).unwrap());
    add("Content-Type", mime);
    add("Cache-Control", "no-store");
    if let Some(origin) = header(&req, "Origin").filter(|s| local(s)) {
        add("Access-Control-Allow-Origin", origin);
        add(
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type",
        );
        add("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
        add("Vary", "Origin");
    }
    let _ = req.respond(res);
}
fn handle(req: &mut Request, state: &State) -> Result<Reply> {
    let mut c = state.config.read().unwrap().clone();
    if header(req, "Origin").is_some_and(|s| !local(s))
        || header(req, "Host").is_some_and(|s| !local(&format!("http://{s}")))
    {
        return Ok(error(403, "Local requests only"));
    }
    if req.method() == &Method::Options {
        return Ok((204, JSON, String::new()));
    }
    let key = &c.server.api_key;
    if !key.is_empty()
        && !header(req, "Authorization")
            .and_then(|h| h.strip_prefix("Bearer "))
            .is_some_and(|s| bool::from(s.as_bytes().ct_eq(key.as_bytes())))
    {
        return Ok(error(401, "Invalid API key"));
    }
    let engine = state.engine.get();
    match (req.method(), req.url().split('?').next().unwrap()) {
        (&Method::Get, "/healthz") => {
            let health = json!({
                "service":"koe", "status":"ok", "version":env!("CARGO_PKG_VERSION"),
                "ready":engine.is_some(), "langs":["en","ru","uk"]
            });
            return Ok((200, JSON, health.to_string()));
        }
        (&Method::Get, "/v1/models") => {
            let data =
                ["koe", "tinyasr"].map(|id| json!({"id":id,"object":"model","owned_by":"koe"}));
            return Ok((200, JSON, json!({"object":"list","data":data}).to_string()));
        }
        (&Method::Post, "/v1/audio/transcriptions") => (),
        _ => return Ok(error(404, "Unknown endpoint")),
    }
    if req.body_length().is_some_and(|n| n > LIMIT) {
        return Ok(error(413, "Request exceeds 50 MiB"));
    }
    let boundary = boundary(header(req, "Content-Type").unwrap_or(""))?;
    let mut body = Vec::new();
    req.as_reader()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut body)?;
    if body.len() > LIMIT {
        return Ok(error(413, "Request exceeds 50 MiB"));
    }
    let form = parse(&body, &boundary)?;
    let Some(engine) = engine else {
        return Ok(error(503, "Model unavailable"));
    };
    if !form.language.is_empty() {
        let lang = form
            .language
            .split(['-', '_'])
            .next()
            .unwrap()
            .to_ascii_lowercase();
        ensure!(
            matches!(lang.as_str(), "ru" | "en" | "uk"),
            "Unsupported language"
        );
        c.language = lang;
    }
    if !form.prompt.is_empty() {
        c.context_vocab.push('\n');
        c.context_vocab.push_str(form.prompt);
    }
    let pcm = decode::upload(form.file, form.filename)?;
    let start = Instant::now();
    let (text, words) = match engine.transcript(&c, "", &pcm) {
        Ok(v) => v,
        Err(e) => return Ok(error(500, &format!("{e:#}"))),
    };
    if c.server.save_to_history && c.save_history {
        let ms = start.elapsed().as_millis() as u64;
        c.save_audio_recordings = true;
        c.context_window_title = true;
        let title = if form.model.is_empty() {
            "API".into()
        } else {
            format!("API · {}", form.model)
        };
        let save = || -> Result<()> {
            let mut h = History::open(&state.data)?;
            let id = h.import(&c, &title, &pcm)?;
            h.complete(id, &c.language, Ok(text.clone()), ms)
        };
        if let Err(e) = save() {
            return Ok(error(500, &format!("History: {e:#}")));
        }
        if let Some(tx) = &state.jobs {
            let _ = tx.send(Job::Reload);
        }
    }
    Ok(match form.format {
        "text" => (200, "text/plain; charset=utf-8", text),
        "verbose_json" => {
            let words = words
                .iter()
                .map(|w| json!({"word":w.text,"start":w.start,"end":w.end}))
                .collect::<Vec<_>>();
            let result = json!({
                "task":"transcribe","language":c.language,"duration":pcm.len() as f64/16000.,
                "text":text,"words":words
            });
            (200, JSON, result.to_string())
        }
        "srt" | "vtt" => {
            let vtt = form.format == "vtt";
            let mut out = if vtt {
                "WEBVTT\n\n".into()
            } else {
                String::new()
            };
            for (i, w) in words.iter().enumerate() {
                out.push_str(&format!(
                    "{}\n{} --> {}\n{}\n\n",
                    i + 1,
                    stamp(w.start, vtt),
                    stamp(w.end, vtt),
                    w.text.trim()
                ));
            }
            (
                200,
                if vtt {
                    "text/vtt; charset=utf-8"
                } else {
                    "application/x-subrip; charset=utf-8"
                },
                out,
            )
        }
        _ => (200, JSON, json!({"text":text}).to_string()),
    })
}
fn stamp(seconds: f32, vtt: bool) -> String {
    let ms = (seconds * 1000.).round() as u64;
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        if vtt { '.' } else { ',' },
        ms % 1000
    )
}
#[derive(Default)]
struct Form<'a> {
    file: &'a [u8],
    filename: &'a str,
    model: &'a str,
    language: &'a str,
    prompt: &'a str,
    format: &'a str,
}
fn param<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    s.split(';')
        .skip(1)
        .filter_map(|s| s.trim().split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().trim_matches('"'))
}
fn boundary(content: &str) -> Result<String> {
    ensure!(
        content
            .split(';')
            .next()
            .unwrap()
            .trim()
            .eq_ignore_ascii_case("multipart/form-data"),
        "Expected multipart/form-data"
    );
    let b = param(content, "boundary")
        .filter(|b| (1..=70).contains(&b.len()))
        .context("Invalid multipart boundary")?;
    Ok(format!("--{b}"))
}
fn parse<'a>(body: &'a [u8], boundary: &str) -> Result<Form<'a>> {
    let mut rest = body
        .strip_prefix(boundary.as_bytes())
        .context("Missing multipart boundary")?;
    let marker = format!("\r\n{boundary}");
    let find = memmem::Finder::new(marker.as_bytes());
    let mut form = Form::default();
    while !rest.starts_with(b"--") {
        rest = rest
            .strip_prefix(b"\r\n")
            .context("Invalid multipart delimiter")?;
        let n = memmem::find(rest, b"\r\n\r\n")
            .filter(|n| *n <= 16384)
            .context("Invalid part headers")?;
        let disposition = std::str::from_utf8(&rest[..n])?
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("Content-Disposition"))
            .context("Missing Content-Disposition")?
            .1;
        rest = &rest[n + 4..];
        let end = find
            .find_iter(rest)
            .find(|i| {
                let suffix = &rest[i + marker.len()..];
                suffix.starts_with(b"--") || suffix.starts_with(b"\r\n")
            })
            .context("Incomplete multipart body")?;
        let value = &rest[..end];
        rest = &rest[end + marker.len()..];
        let field = || -> Result<&str> {
            ensure!(value.len() <= 8192, "Field too long");
            Ok(std::str::from_utf8(value)?.trim())
        };
        match param(disposition, "name") {
            Some("file") => {
                form.file = value;
                form.filename = param(disposition, "filename").unwrap_or("");
            }
            Some("model") => form.model = field()?,
            Some("language") => form.language = field()?,
            Some("prompt") => form.prompt = field()?,
            Some("response_format") => form.format = field()?,
            _ => (),
        }
    }
    ensure!(!form.file.is_empty(), "Missing file");
    ensure!(
        matches!(
            form.format,
            "" | "json" | "verbose_json" | "srt" | "vtt" | "text"
        ),
        "Invalid response_format"
    );
    Ok(form)
}
