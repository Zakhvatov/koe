use crate::{config::Config, state::OverlayState};
use anyhow::{Error, Result};
use std::{path::Path, sync::Arc, time::Instant};
use tinyasr::{Event, Models, Options, Session, Transcription, Word};
pub trait Polisher: Send + Sync {
    fn polish(&self, text: String) -> String;
}
pub struct NoopPolisher;
impl Polisher for NoopPolisher {
    fn polish(&self, text: String) -> String {
        text
    }
}
pub struct Engine {
    pub models: Arc<Models>,
    pub model_load_ms: u64,
    pub simd: String,
}
impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        let start = Instant::now();
        let mut models = Models::load_file(dir.join("en-ru-uk.tzf"), dir.join("silero_vad.onnx"))
            .map_err(Error::msg)?;
        models
            .set_para_file(Some(&dir.join("tinypar.tpar")))
            .map_err(Error::msg)?;
        #[cfg(target_arch = "x86_64")]
        let simd = tinyasr::x86_dispatch();
        #[cfg(not(target_arch = "x86_64"))]
        let simd = if cfg!(target_arch = "aarch64") {
            "NEON"
        } else {
            std::env::consts::ARCH
        }
        .to_string();
        Ok(Self {
            models: Arc::new(models),
            model_load_ms: start.elapsed().as_millis() as u64,
            simd,
        })
    }
    pub fn transcribe(&self, c: &Config, title: &str, pcm: &[f32]) -> Result<String> {
        Ok(self.transcript(c, title, pcm)?.0)
    }
    pub fn transcript(&self, c: &Config, title: &str, pcm: &[f32]) -> Result<(String, Vec<Word>)> {
        let m = self.models.with_thread_count(c.threads());
        let mut t = Transcription::new(&m, &c.language, c.beam)
            .map_err(|_| Error::msg("Декодер недоступен"))?;
        t.set_context(&context(c, title), c.context_score);
        t.push(pcm);
        t.finish();
        let words: Vec<_> = t.flatten().collect();
        Ok((text(words.iter()), words))
    }
}
pub fn clean(title: &str) -> &str {
    for suffix in [
        " - Google Chrome",
        " — Mozilla Firefox",
        " - Microsoft Edge",
        " - Chromium",
        " - Opera",
        " — Яндекс Браузер",
    ] {
        if let Some(s) = title.strip_suffix(suffix) {
            return s.trim();
        }
    }
    title.trim()
}
pub fn badge(title: &str) -> String {
    let s = clean(title);
    if s.is_empty() {
        return String::new();
    }
    let label = if s.contains("Visual Studio Code") {
        "VS Code"
    } else if s.contains("GitLab") {
        "GitLab"
    } else {
        s
    };
    format!("ctx: {}", label.chars().take(20).collect::<String>())
}
fn context<'a>(c: &'a Config, title: &'a str) -> Vec<(&'a str, f32)> {
    c.context_vocab
        .split([',', '\n'])
        .chain(c.context_window_title.then_some(clean(title)))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| (s, 1.))
        .collect()
}
fn text(words: impl IntoIterator<Item = impl std::borrow::Borrow<Word>>) -> String {
    let mut t = String::new();
    for w in words {
        let w = w.borrow();
        if !w.join
            && !t.is_empty()
            && !t.ends_with(char::is_whitespace)
            && !w.text.starts_with(char::is_whitespace)
        {
            t.push(' ')
        }
        t.push_str(&w.text)
    }
    t
}
#[test]
fn context_terms() {
    let mut c = Config {
        context_vocab: "Koe, GitLab\n MCP ".into(),
        ..Default::default()
    };
    assert_eq!(
        context(&c, "Issue - Google Chrome"),
        vec![("Koe", 1.), ("GitLab", 1.), ("MCP", 1.), ("Issue", 1.)]
    );
    c.context_window_title = false;
    assert_eq!(context(&c, "ignore").len(), 3);
    assert_eq!(badge("Repo - Visual Studio Code"), "ctx: VS Code");
}
pub struct Live<'a> {
    session: Session<'a>,
}
impl<'a> Live<'a> {
    pub fn new(m: &'a Models, c: &Config, title: &str) -> Result<Self> {
        let mut session = Session::new(
            m,
            &c.language,
            Options {
                beam: c.beam,
                ..Default::default()
            },
        )
        .map_err(|_| Error::msg("Ошибка запуска TinyASR"))?;
        session.set_context(&context(c, title), c.context_score);
        Ok(Self { session })
    }
    pub fn push(&mut self, pcm: &[f32], s: &mut OverlayState) {
        apply(self.session.push(pcm), s)
    }
    pub fn finish(mut self, s: &mut OverlayState) -> String {
        apply(self.session.finish(), s);
        NoopPolisher.polish(s.committed.trim().to_owned())
    }
}
fn apply(events: Vec<Event>, s: &mut OverlayState) {
    for ev in events {
        match ev {
            Event::Commit(ws) => {
                if !s.committed.is_empty() && ws.first().is_some_and(|w| !w.join) {
                    s.committed.push(' ')
                }
                s.committed += &text(ws);
                s.partial.clear();
                s.tail.clear()
            }
            Event::Replace(ws) => s.committed = text(ws),
            Event::Partial { open, tail } => {
                s.partial = text(open);
                s.tail = text(tail)
            }
            _ => {}
        }
    }
}
