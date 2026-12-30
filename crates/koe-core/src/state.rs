#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    #[default]
    DownloadingModels,
    Idle,
    Listening,
    Finishing,
    Polishing,
    DoneFlash,
    Error,
}
#[derive(Default, Clone, Debug)]
pub struct OverlayState {
    pub phase: Phase,
    pub retry_entry_id: Option<u64>,
    pub committed: String,
    pub partial: String,
    pub tail: String,
    pub bands: [f32; 5],
    pub elapsed: u64,
    pub badge: String,
    pub download_progress: Option<f32>,
    pub message: String,
}
impl Phase {
    pub fn start(&mut self) -> bool {
        if matches!(self, Self::Idle | Self::DoneFlash | Self::Error) {
            *self = Self::Listening;
            true
        } else {
            false
        }
    }
    pub fn stop(&mut self, ms: u64) -> bool {
        if *self != Self::Listening {
            return false;
        }
        *self = if ms < 150 {
            Self::Idle
        } else {
            Self::Finishing
        };
        *self == Self::Finishing
    }
    pub fn finish(&mut self, ok: bool) {
        *self = if ok { Self::DoneFlash } else { Self::Error }
    }
    pub fn cancel(&mut self) {
        *self = Self::Idle
    }
}
#[test]
fn transitions() {
    let mut p = Phase::Idle;
    assert!(p.start());
    assert!(!p.stop(149));
    assert_eq!(p, Phase::Idle);
    for ok in [true, false] {
        assert!(p.start());
        assert!(!p.start());
        assert!(p.stop(150));
        p.finish(ok);
        assert_eq!(p, if ok { Phase::DoneFlash } else { Phase::Error });
    }
    p.start();
    p.cancel();
    assert_eq!(p, Phase::Idle)
}
