use crate::audio::Resampler;
use anyhow::{bail, ensure, Context, Result};
use std::{io::Read, path::Path, process::Command};

pub fn decode(path: &str) -> Result<Vec<f32>> {
    let mut bytes = Vec::new();
    if path == "-" {
        std::io::stdin().read_to_end(&mut bytes)?;
        return wav(&bytes);
    }
    let path = Path::new(path).canonicalize().context("audio path")?;
    let mut f = std::fs::File::open(&path)?;
    f.by_ref().take(12).read_to_end(&mut bytes)?;
    if bytes.starts_with(b"RIFF") && bytes.get(8..) == Some(b"WAVE") {
        f.read_to_end(&mut bytes)?;
        return wav(&bytes);
    }
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(path)
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "wav",
            "-acodec",
            "pcm_s16le",
            "pipe:1",
        ])
        .output()
        .context("Install ffmpeg on PATH or supply PCM/float WAV")?;
    ensure!(
        out.status.success(),
        "ffmpeg: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    wav(&out.stdout)
}

fn wav(bytes: &[u8]) -> Result<Vec<f32>> {
    ensure!(
        bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE"),
        "Expected WAV"
    );
    let mut rest = &bytes[12..];
    let mut fmt = None;
    let mut data = None;
    while rest.len() >= 8 {
        let tag = &rest[..4];
        let n = u32::from_le_bytes(rest[4..8].try_into()?) as usize;
        rest = &rest[8..];
        // ffmpeg writes unknown chunk sizes when streaming to stdout.
        if tag == b"data" && n == u32::MAX as usize {
            data = Some(rest);
            break;
        }
        let chunk = rest.get(..n).context("Truncated WAV chunk")?;
        match tag {
            b"fmt " => fmt = Some(chunk),
            b"data" => data = Some(chunk),
            _ => {}
        }
        rest = rest.get(n + (n % 2)..).unwrap_or_default();
    }
    let fmt = fmt.filter(|s| s.len() >= 16).context("WAV fmt")?;
    let short = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]) as usize;
    let channels = short(2);
    let rate = u32::from_le_bytes(fmt[4..8].try_into()?);
    let width = short(14).div_ceil(8);
    let kind = if short(0) == 65534 && fmt.len() >= 40 {
        short(24)
    } else {
        short(0)
    };
    ensure!(
        channels > 0
            && rate > 0
            && rate <= u32::MAX - 16000
            && width > 0
            && short(12) == channels * width,
        "Invalid WAV format"
    );
    let data = data.context("WAV data")?;
    ensure!(
        !data.is_empty() && data.len() % short(12) == 0,
        "Invalid WAV frames"
    );
    let samples = data
        .chunks_exact(width)
        .map(|s| -> Result<f32> {
            let v = match (kind, width) {
                (1, 1) => (s[0] as f32 - 128.) / 128.,
                (1, 2..=8) => {
                    let mut b = [0; 8];
                    b[8 - width..].copy_from_slice(s);
                    i64::from_le_bytes(b) as f32 / 9223372036854775808.
                }
                (3, 4) => f32::from_le_bytes(s.try_into()?),
                (3, 8) => f64::from_le_bytes(s.try_into()?) as f32,
                _ => bail!("Expected PCM or IEEE float WAV"),
            };
            Ok(if v.is_finite() { v.clamp(-1., 1.) } else { 0. })
        })
        .collect::<Result<Vec<_>>>()?;
    if rate == 16000 && channels == 1 {
        return Ok(samples);
    }
    Ok(Resampler::new(rate, channels).push(&samples))
}
#[test]
fn float_stereo() -> Result<()> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(
        &mut buf,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for _ in 0..960 {
        w.write_sample(0.5f32)?
    }
    w.finalize()?;
    let pcm = wav(buf.get_ref())?;
    assert_eq!(pcm.len(), 160);
    assert!((pcm[159] - 0.5).abs() < 0.001);
    Ok(())
}
