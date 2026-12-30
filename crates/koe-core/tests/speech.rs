use koe_core::{asr::*, config::*, history::*, state::*};
#[test]
fn speech() -> anyhow::Result<()> {
    let dir = Paths::new(None, None)?.models;
    let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/speech.wav");
    koe_core::models::ensure_models(&dir, |_, _, _| {})?;
    let pcm = read_audio(&wav)?;
    let e = Engine::load(&dir)?;
    let mut c = Config {
        language: "en".into(),
        ..Default::default()
    };
    let models = e.models.with_thread_count(4);
    let mut live = Live::new(&models, &c, "")?;
    let mut s = OverlayState::default();
    let mut partial = false;
    let mut commit = false;
    for chunk in pcm.chunks(1600) {
        live.push(chunk, &mut s);
        partial |= !s.partial.is_empty() || !s.tail.is_empty();
        commit |= !s.committed.is_empty()
    }
    let text = live.finish(&mut s);
    println!("{text}");
    assert!(partial && commit && text.contains("brown fox"));
    let tmp = tempfile::tempdir()?;
    let mut h = History::open(tmp.path())?;
    let id = h.stage(&c, "", &pcm)?.unwrap();
    h.complete(id, "en", Err("failed".into()), 0)?;
    h.rerun_entry(id, &c, &e)?;
    assert!(History::open(tmp.path())?.entries[0]
        .text
        .contains("microphone"));
    let noise = 0.02;
    let mut seed = 42u32;
    let noisy: Vec<_> = pcm
        .iter()
        .map(|x| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            x + noise * (seed as i32 as f32 / i32::MAX as f32)
        })
        .collect();
    let baseline = e.transcribe(&c, "", &noisy)?.to_lowercase();
    c.context_vocab = "microphone, speech recognition, lazy dog, brown fox".into();
    c.context_score = 3.;
    let biased = e.transcribe(&c, "", &noisy)?.to_lowercase();
    println!("baseline {baseline} / biased {biased}");
    assert!(!baseline.contains("brown fox") && biased.contains("brown fox"));
    Ok(())
}
