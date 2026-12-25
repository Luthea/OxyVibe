//! What the user can set, and the limits every value is forced into.
use serde::{Deserialize, Serialize};

pub const MAX_BANDS: usize = 20;
pub const SIMPLE_RANGE_DB: f64 = 12.0;
pub const BAND_RANGE_DB: f64 = 24.0;
pub const PREAMP_RANGE_DB: f64 = 24.0;
pub const FREQ_RANGE: (f64, f64) = (20.0, 20_000.0);
pub const Q_RANGE: (f64, f64) = (0.1, 20.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterKind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
    HighPass,
    LowPass,
}

impl FilterKind {
    pub const ALL: [Self; 5] =
        [Self::Peak, Self::LowShelf, Self::HighShelf, Self::HighPass, Self::LowPass];

    pub fn from_index(i: u32) -> Option<Self> {
        Self::ALL.get(i as usize).copied()
    }
    pub fn index(self) -> u32 {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0) as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Band {
    pub on: bool,
    pub kind: FilterKind,
    pub freq: f64,
    pub gain_db: f64,
    pub q: f64,
}

impl Default for Band {
    fn default() -> Self {
        Self { on: true, kind: FilterKind::Peak, freq: 1000.0, gain_db: 0.0, q: 1.0 }
    }
}

/// The sound itself: this is what a preset contains.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub preamp_db: f64,
    /// Bass, mids, treble.
    pub simple_db: [f64; 3],
    pub bands: Vec<Band>,
    /// 0 to 1.
    pub bass_boost: f64,
}

impl Default for Sound {
    fn default() -> Self {
        Self { preamp_db: 0.0, simple_db: [0.0; 3], bands: default_bands(), bass_boost: 0.0 }
    }
}

/// The ten starting bands, one octave apart.
pub fn default_bands() -> Vec<Band> {
    [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0]
        .map(|freq| Band { freq, q: 1.41, ..Band::default() })
        .to_vec()
}

/// Everything the engine needs for one output device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineSettings {
    pub enabled: bool,
    pub protection: bool,
    /// -1 (left only) to 1 (right only). Belongs to the device, not to presets.
    pub balance: f64,
    pub sound: Sound,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self { enabled: true, protection: true, balance: 0.0, sound: Sound::default() }
    }
}

fn limit(v: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        fallback
    }
}

impl Sound {
    pub fn sanitized(mut self) -> Self {
        self.preamp_db = limit(self.preamp_db, -PREAMP_RANGE_DB, PREAMP_RANGE_DB, 0.0);
        self.bass_boost = limit(self.bass_boost, 0.0, 1.0, 0.0);
        for g in &mut self.simple_db {
            *g = limit(*g, -SIMPLE_RANGE_DB, SIMPLE_RANGE_DB, 0.0);
        }
        self.bands.truncate(MAX_BANDS);
        for b in &mut self.bands {
            b.freq = limit(b.freq, FREQ_RANGE.0, FREQ_RANGE.1, 1000.0);
            b.gain_db = limit(b.gain_db, -BAND_RANGE_DB, BAND_RANGE_DB, 0.0);
            b.q = limit(b.q, Q_RANGE.0, Q_RANGE.1, 1.0);
        }
        self
    }
}

impl EngineSettings {
    /// Settings may come from a file any user can edit: never trust them.
    pub fn sanitized(mut self) -> Self {
        self.balance = limit(self.balance, -1.0, 1.0, 0.0);
        self.sound = self.sound.sanitized();
        self
    }
}
