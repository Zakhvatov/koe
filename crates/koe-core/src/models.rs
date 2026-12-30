use crate::config::atomic;
use anyhow::{ensure, Result};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};
pub const FILES: [&str; 3] = ["en-ru-uk.tzf", "silero_vad.onnx", "tinypar.tpar"];
pub fn ensure_models(dir: &Path, mut progress: impl FnMut(&str, u64, Option<u64>)) -> Result<()> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(300))
        .build();
    for name in FILES {
        let p = dir.join(name);
        if p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            continue;
        }
        progress(name, 0, None);
        let response = agent
            .get(&format!(
                "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/{name}.gz"
            ))
            .call()?;
        let total = response
            .header("Content-Length")
            .and_then(|s| s.parse().ok());
        unpack(&p, response.into_reader(), |n| progress(name, n, total))?;
    }
    Ok(())
}
fn unpack(path: &Path, reader: impl Read, mut cb: impl FnMut(u64)) -> Result<()> {
    atomic(path, |out| {
        struct Count<R>(R, u64);
        impl<R: Read> Read for Count<R> {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.read(b)?;
                self.1 += n as u64;
                Ok(n)
            }
        }
        let mut gz = flate2::read::GzDecoder::new(Count(reader, 0));
        let mut buf = [0; 65536];
        let mut len = 0;
        loop {
            let n = gz.read(&mut buf)?;
            if n == 0 {
                break;
            }
            len += n;
            ensure!(len <= 256 * 1024 * 1024);
            out.write_all(&buf[..n])?;
            cb(gz.get_ref().1)
        }
        ensure!(len > 0);
        Ok(())
    })
}
#[test]
fn atomic_gzip() {
    use flate2::{write::GzEncoder, Compression};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model");
    let mut gz = GzEncoder::new(vec![], Compression::default());
    gz.write_all(b"test").unwrap();
    let data = gz.finish().unwrap();
    unpack(&path, &data[..], |_| assert!(!path.exists())).unwrap();
    assert!(unpack(&path, &data[..data.len() - 1], |_| {}).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"test");
    assert_eq!(dir.path().read_dir().unwrap().count(), 1)
}
