use anyhow::{bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct LowPass {
    b: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl LowPass {
    fn new(rate: f32, q: f32) -> Self {
        let w = std::f32::consts::TAU * (6800. / rate).min(0.45);
        let alpha = w.sin() / (2. * q);
        let a = 1. + alpha;
        Self {
            b: (1. - w.cos()) / (2. * a),
            a1: -2. * w.cos() / a,
            a2: (1. - alpha) / a,
            z1: 0.,
            z2: 0.,
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = x * self.b + self.z1;
        self.z1 = 2. * self.b * x - self.a1 * y + self.z2;
        self.z2 = self.b * x - self.a2 * y;
        y
    }
}
pub struct Resampler {
    channels: usize,
    rate: u32,
    phase: u32,
    prev: f32,
    filters: [LowPass; 2],
    pub bands: [f32; 5],
}
impl Resampler {
    pub fn new(rate: u32, channels: usize) -> Self {
        assert!(rate > 0 && channels > 0);
        Self {
            rate,
            channels,
            phase: 0,
            prev: 0.,
            filters: [
                LowPass::new(rate as f32, 0.5411961),
                LowPass::new(rate as f32, 1.306563),
            ],
            bands: [0.; 5],
        }
    }
    pub fn push<T: SizedSample>(&mut self, input: &[T]) -> Vec<f32>
    where
        f32: FromSample<T>,
    {
        let mut out =
            Vec::with_capacity(input.len() / self.channels * 16000 / self.rate as usize + 2);
        for frame in input.chunks_exact(self.channels) {
            let mut y = frame
                .iter()
                .map(|x| {
                    let v: f32 = x.to_sample();
                    if v.is_finite() {
                        v.clamp(-1., 1.)
                    } else {
                        0.
                    }
                })
                .sum::<f32>()
                / self.channels as f32;
            for f in &mut self.filters {
                y = f.run(y)
            }
            self.phase += 16000;
            while self.phase >= self.rate {
                self.phase -= self.rate;
                out.push((y + (self.prev - y) * (self.phase as f32 / 16000.)).clamp(-1., 1.))
            }
            self.prev = y
        }
        for (i, b) in self.bands.iter_mut().enumerate() {
            let chunk = &out[i * out.len() / 5..(i + 1) * out.len() / 5];
            let level =
                (chunk.iter().map(|v| v * v).sum::<f32>() / chunk.len().max(1) as f32).sqrt() * 9.;
            *b = (*b * 0.72 + level.min(1.) * 0.28).clamp(0., 1.)
        }
        out
    }
}
pub fn default_device() -> Option<String> {
    cpal::default_host().default_input_device()?.name().ok()
}
pub fn devices() -> Result<Vec<String>> {
    Ok(cpal::default_host()
        .input_devices()?
        .filter_map(|d| d.name().ok())
        .collect())
}
pub type Chunk = (Vec<f32>, [f32; 5]);
pub fn capture(
    name: Option<&str>,
    send: impl Fn(Result<Chunk>) + Send + Sync + 'static,
) -> Result<Stream> {
    let host = cpal::default_host();
    let device = match name {
        Some(n) => host
            .input_devices()?
            .find(|d| d.name().ok().as_deref() == Some(n)),
        None => host.default_input_device(),
    }
    .context("Микрофон не найден")?;
    let format = device.default_input_config()?;
    let cfg = format.config();
    let send = Arc::new(send);
    let err = send.clone();
    let mut r = Resampler::new(cfg.sample_rate.0, cfg.channels as usize);
    macro_rules! input {
        ($ty:ty) => {
            device.build_input_stream(
                &cfg,
                move |data: &[$ty], _| {
                    let v = r.push(data);
                    send(Ok((v, r.bands)))
                },
                move |e| err(Err(e.into())),
                None,
            )?
        };
    }
    let stream = match format.sample_format() {
        SampleFormat::F32 => input!(f32),
        SampleFormat::I16 => input!(i16),
        SampleFormat::U16 => input!(u16),
        SampleFormat::I32 => input!(i32),
        SampleFormat::F64 => input!(f64),
        _ => bail!("Формат микрофона не поддерживается"),
    };
    stream.play()?;
    Ok(stream)
}
pub struct Playback {
    _stream: Stream,
    pub done: Arc<AtomicBool>,
}
impl Playback {
    pub fn start(pcm: Vec<f32>) -> Result<Self> {
        let d = cpal::default_host()
            .default_output_device()
            .context("Нет устройства вывода")?;
        let fmt = d.default_output_config()?;
        let cfg = fmt.config();
        let done = Arc::new(AtomicBool::new(false));
        let stream = match fmt.sample_format() {
            SampleFormat::F32 => output::<f32>,
            SampleFormat::I16 => output::<i16>,
            SampleFormat::U16 => output::<u16>,
            SampleFormat::I32 => output::<i32>,
            _ => bail!("Формат вывода не поддерживается"),
        }(&d, &cfg, pcm, done.clone())?;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            done,
        })
    }
}
fn output<T: SizedSample + FromSample<f32>>(
    dev: &Device,
    cfg: &StreamConfig,
    pcm: Vec<f32>,
    done: Arc<AtomicBool>,
) -> Result<Stream> {
    let channels = cfg.channels as usize;
    let rate = cfg.sample_rate.0 as usize;
    let mut pos = 0usize;
    let err = done.clone();
    Ok(dev.build_output_stream(
        cfg,
        move |buf: &mut [T], _| {
            for frame in buf.chunks_mut(channels) {
                let idx = pos * 16000 / rate;
                frame.fill(T::from_sample(pcm.get(idx).copied().unwrap_or_default()));
                pos += 1;
                if idx > pcm.len() + 3200 {
                    done.store(true, Ordering::Relaxed)
                }
            }
        },
        move |_| err.store(true, Ordering::Relaxed),
        None,
    )?)
}
#[test]
fn stereo_butterworth() {
    for hz in [1000., 14000.] {
        let mut r = Resampler::new(48000, 2);
        let input: Vec<_> = (0..48000)
            .flat_map(|i| [(i as f32 * std::f32::consts::TAU * hz / 48000.).sin(), 0.])
            .collect();
        let y: Vec<_> = input.chunks(514).flat_map(|b| r.push(b)).collect();
        assert_eq!(y.len(), 16000);
        let peak = y[100..].iter().copied().fold(0., f32::max);
        if hz < 2000. {
            assert!((peak - 0.5).abs() < 0.02)
        } else {
            assert!(peak < 0.03)
        }
        assert!(r.push(&[f32::NAN; 32]).iter().all(|v| v.is_finite()))
    }
}
