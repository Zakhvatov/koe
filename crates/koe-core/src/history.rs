use crate::{
    asr::Engine,
    config::{atomic, Config},
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Status {
    Ok,
    Empty,
    Failed(String),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub timestamp_utc: String,
    pub lang: String,
    pub status: Status,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub polished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
    #[serde(default)]
    pub polish_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_model: Option<String>,
    pub audio_ms: u64,
    pub finish_ms: u64,
    pub window_title: String,
    pub audio_file: Option<String>,
}
pub struct History {
    dir: PathBuf,
    pub entries: Vec<Entry>,
}
pub fn read_audio(path: &Path) -> Result<Vec<f32>> {
    let mut r = hound::WavReader::open(path)?;
    ensure!(r.spec().sample_rate == 16000 && r.spec().channels == 1);
    Ok(r.samples::<i16>()
        .map(|v| v.map(|x| x as f32 / 32768.))
        .collect::<Result<_, _>>()?)
}
impl History {
    pub fn reload(&mut self) -> Result<()> {
        *self = Self::open(&self.dir)?;
        Ok(())
    }
    pub fn open(dir: &Path) -> Result<Self> {
        let p = dir.join("history.json");
        let entries = if p.try_exists()? {
            serde_json::from_slice(&fs::read(p)?)?
        } else {
            vec![]
        };
        Ok(Self {
            dir: dir.into(),
            entries,
        })
    }
    pub fn wav(&self, id: u64) -> PathBuf {
        self.dir.join(format!("recordings/{id}.wav"))
    }
    pub fn audio(&self, id: u64) -> Result<Vec<f32>> {
        read_audio(&self.wav(id))
    }
    fn commit(&mut self, next: Vec<Entry>) -> Result<()> {
        atomic(&self.dir.join("history.json"), |f| {
            serde_json::to_writer(f, &next)?;
            Ok(())
        })?;
        let old = std::mem::replace(&mut self.entries, next);
        for item in old {
            if item.audio_file.is_some() && !self.entries.iter().any(|e| e.id == item.id) {
                match fs::remove_file(self.wav(item.id)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
        }
        Ok(())
    }
    pub fn remove(&mut self, id: Option<u64>) -> Result<()> {
        let _lock = self.refresh_locked()?;
        self.commit(
            self.entries
                .iter()
                .filter(|e| id.is_some_and(|i| i != e.id))
                .cloned()
                .collect(),
        )
    }
    pub fn trim(&mut self, n: usize) -> Result<()> {
        let _lock = self.refresh_locked()?;
        if self.entries.len() > n {
            self.commit(self.entries[..n].to_vec())?
        }
        Ok(())
    }
    // The tray and independent CLI processes may finish inference concurrently.
    fn refresh_locked(&mut self) -> Result<fs::File> {
        fs::create_dir_all(&self.dir)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(self.dir.join("history.lock"))?;
        lock.lock()?;
        *self = Self::open(&self.dir)?;
        Ok(lock)
    }
    pub fn stage(&mut self, c: &Config, title: &str, pcm: &[f32]) -> Result<Option<u64>> {
        if pcm.len() < 2400 || !c.save_history {
            return Ok(None);
        }
        self.import(c, title, pcm).map(Some)
    }
    pub fn import(&mut self, c: &Config, title: &str, pcm: &[f32]) -> Result<u64> {
        let _lock = self.refresh_locked()?;
        let now = chrono::Utc::now();
        let id = (now.timestamp_micros() as u64).max(self.entries.first().map_or(0, |e| e.id + 1));
        let mut item = Entry {
            id,
            timestamp_utc: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            lang: c.language.clone(),
            status: Status::Failed("Обработка прервана".into()),
            text: String::new(),
            polished: false,
            raw_text: None,
            polish_ms: 0,
            polish_model: None,
            audio_ms: pcm.len() as u64 / 16,
            finish_ms: 0,
            window_title: if c.context_window_title {
                title.into()
            } else {
                String::new()
            },
            audio_file: None,
        };
        if c.save_audio_recordings {
            atomic(&self.wav(id), |f| {
                let mut writer = hound::WavWriter::new(
                    f,
                    hound::WavSpec {
                        channels: 1,
                        sample_rate: 16000,
                        bits_per_sample: 16,
                        sample_format: hound::SampleFormat::Int,
                    },
                )?;
                for v in pcm {
                    writer.write_sample((v.clamp(-1., 1.) * 32767.) as i16)?
                }
                writer.finalize()?;
                Ok(())
            })?;
            item.audio_file = Some(format!("recordings/{id}.wav"))
        }
        let mut next = self.entries.clone();
        next.insert(0, item);
        next.truncate(c.history_limit);
        self.commit(next)?;
        Ok(id)
    }
    pub fn complete(
        &mut self,
        id: u64,
        lang: &str,
        result: Result<String, String>,
        ms: u64,
    ) -> Result<()> {
        let _lock = self.refresh_locked()?;
        let mut next = self.entries.clone();
        let e = next
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!("Запись удалена"))?;
        e.polished = false;
        e.raw_text = None;
        e.polish_ms = 0;
        e.polish_model = None;
        e.finish_ms = ms;
        e.lang = lang.into();
        e.status = match result {
            Ok(t) => {
                e.text = t;
                if e.text.is_empty() {
                    Status::Empty
                } else {
                    Status::Ok
                }
            }
            Err(err) => Status::Failed(err),
        };
        self.commit(next)
    }
    pub fn save_polish(&mut self, id: u64, out: &crate::polish::Output) -> Result<()> {
        let _lock = self.refresh_locked()?;
        let mut next = self.entries.clone();
        let e = next
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!("Запись удалена"))?;
        ensure!(
            out.ok && e.raw_text.as_ref().unwrap_or(&e.text) == &out.raw,
            "Исходный текст изменился"
        );
        e.polished = true;
        e.raw_text = Some(out.raw.clone());
        e.polish_ms = out.polish_ms;
        e.polish_model = Some(out.model.clone());
        e.text = out.text.clone();
        e.status = Status::Ok;
        self.commit(next)
    }
    pub fn rerun_entry(&mut self, id: u64, c: &Config, engine: &Engine) -> Result<()> {
        let now = Instant::now();
        let title = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .map_or("", |e| &e.window_title);
        let r = self
            .audio(id)
            .and_then(|pcm| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.transcribe(c, title, &pcm)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Ошибка TinyASR")))
            })
            .map_err(|e| e.to_string());
        self.complete(id, &c.language, r, now.elapsed().as_millis() as u64)
    }
}
#[test]
fn legacy_polishing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("history.json"),
        r#"[{"id":1,"timestamp_utc":"","lang":"ru","status":"Ok","text":"да","audio_ms":500,"finish_ms":1,"window_title":""}]"#,
    )?;
    let mut h = History::open(dir.path())?;
    assert!(!h.entries[0].polished && h.entries[0].raw_text.is_none());
    h.save_polish(
        1,
        &crate::polish::Output {
            ok: true,
            raw: "да".into(),
            text: "Да.".into(),
            polish_ms: 10,
            model: "test".into(),
            backend: "CPU",
            error: None,
        },
    )?;
    h.reload()?;
    assert_eq!(h.entries[0].raw_text.as_deref(), Some("да"));
    assert!(h.entries[0].polished && h.entries[0].polish_ms == 10);
    h.complete(1, "ru", Ok("ещё".into()), 4)?;
    assert!(h.entries[0].polish_model.is_none() && !h.entries[0].polished);
    Ok(())
}
#[test]
fn staged_empty_and_privacy() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut history = History::open(dir.path())?;
    let mut c = Config {
        context_window_title: false,
        ..Default::default()
    };
    assert_eq!(history.stage(&c, "hidden", &[0.; 2399])?, None);
    let id = history.stage(&c, "hidden", &[0.; 2400])?.unwrap();
    let interrupted = History::open(dir.path())?;
    assert!(matches!(interrupted.entries[0].status, Status::Failed(_)));
    assert!(interrupted.entries[0].window_title.is_empty());
    assert_eq!(interrupted.audio(id)?.len(), 2400);
    history.complete(id, "ru", Ok(String::new()), 8)?;
    assert_eq!(history.entries[0].status, Status::Empty);
    history.remove(Some(id))?;
    assert!(!history.wav(id).exists());
    c.save_audio_recordings = false;
    let id = history.stage(&c, "hidden", &[0.; 2400])?.unwrap();
    assert!(!history.wav(id).exists());
    c.save_history = false;
    assert!(history.stage(&c, "hidden", &[0.; 2400])?.is_none());
    Ok(())
}
#[test]
fn failed_and_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = History::open(dir.path()).unwrap();
    let c = Config {
        history_limit: 2,
        ..Default::default()
    };
    let mut ids = vec![];
    for _ in 0..3 {
        let id = h.stage(&c, "", &[0.; 3200]).unwrap().unwrap();
        h.complete(id, "ru", Err("failed".into()), 1).unwrap();
        ids.push(id);
        assert_eq!(h.audio(id).unwrap().len(), 3200)
    }
    assert!(!h.wav(ids[0]).exists());
    h.trim(1).unwrap();
    assert!(!h.wav(ids[1]).exists());
    h.remove(None).unwrap();
    assert!(!h.wav(ids[2]).exists());
    assert!(History::open(dir.path()).unwrap().entries.is_empty())
}
