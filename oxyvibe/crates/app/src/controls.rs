//! Everything that can be turned or dragged: range, value, wording.
use oxyvibe_core::settings::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Simple(usize),
    /// The four below belong to a band of the advanced mode.
    Gain(usize),
    /// Same value as Gain, on the horizontal slider of the details.
    Level(usize),
    Freq(usize),
    Width(usize),
    Preamp,
    Boost,
    Balance,
}

pub fn has_gain(kind: FilterKind) -> bool {
    !matches!(kind, FilterKind::HighPass | FilterKind::LowPass)
}

impl Control {
    pub fn range(self) -> (f64, f64) {
        match self {
            Self::Simple(_) => (-SIMPLE_RANGE_DB, SIMPLE_RANGE_DB),
            Self::Gain(_) | Self::Level(_) => (-BAND_RANGE_DB, BAND_RANGE_DB),
            Self::Freq(_) => FREQ_RANGE,
            Self::Width(_) => Q_RANGE,
            // Headphone corrections often need less than -12 dB.
            Self::Preamp => (-PREAMP_RANGE_DB, 12.0),
            Self::Boost => (0.0, 1.0),
            Self::Balance => (-1.0, 1.0),
        }
    }
    fn logarithmic(self) -> bool {
        matches!(self, Self::Freq(_) | Self::Width(_))
    }
    pub fn vertical(self) -> bool {
        matches!(self, Self::Simple(_) | Self::Gain(_))
    }
    /// Value of a double-click. Frequencies have none.
    pub fn neutral(self) -> Option<f64> {
        match self {
            Self::Freq(_) => None,
            Self::Width(_) => Some(1.0),
            _ => Some(0.0),
        }
    }

    pub fn get(self, e: &EngineSettings) -> f64 {
        let band = |i: usize| e.sound.bands.get(i).copied().unwrap_or_default();
        match self {
            Self::Simple(i) => e.sound.simple_db[i],
            Self::Gain(i) | Self::Level(i) => band(i).gain_db,
            Self::Freq(i) => band(i).freq,
            Self::Width(i) => band(i).q,
            Self::Preamp => e.sound.preamp_db,
            Self::Boost => e.sound.bass_boost,
            Self::Balance => e.balance,
        }
    }

    pub fn set(self, e: &mut EngineSettings, v: f64) {
        let (lo, hi) = self.range();
        let mut v = v.clamp(lo, hi);
        // Easy to come back exactly to zero, yet narrower than one notch of the wheel.
        if !self.logarithmic() && v.abs() < ((hi - lo) * 0.012).min(0.4) {
            v = 0.0;
        }
        match self {
            Self::Simple(i) => e.sound.simple_db[i] = v,
            Self::Preamp => e.sound.preamp_db = v,
            Self::Boost => e.sound.bass_boost = v,
            Self::Balance => e.balance = v,
            Self::Gain(i) | Self::Level(i) | Self::Freq(i) | Self::Width(i) => {
                let Some(b) = e.sound.bands.get_mut(i) else { return };
                match self {
                    Self::Gain(_) | Self::Level(_) if has_gain(b.kind) => b.gain_db = v,
                    Self::Gain(_) | Self::Level(_) => {}
                    Self::Freq(_) => b.freq = v,
                    _ => b.q = v,
                }
            }
        }
    }

    /// Position of a value: 0 at the bottom or left, 1 at the top or right.
    pub fn to_unit(self, v: f64) -> f64 {
        let (lo, hi) = self.range();
        let v = v.clamp(lo, hi);
        if self.logarithmic() { (v / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo) }
    }
    pub fn from_unit(self, f: f64) -> f64 {
        let (lo, hi) = self.range();
        let f = f.clamp(0.0, 1.0);
        if self.logarithmic() { lo * (hi / lo).powf(f) } else { lo + (hi - lo) * f }
    }
    /// Where the coloured part of the control starts.
    pub fn origin(self) -> f64 {
        if self.logarithmic() { 0.0 } else { self.to_unit(0.0) }
    }

    /// One notch of the mouse wheel.
    pub fn nudge(self, v: f64, dir: f64) -> f64 {
        let step = match self {
            Self::Freq(_) => return v * 1.02f64.powf(dir),
            Self::Width(_) => return v * 1.08f64.powf(dir),
            Self::Simple(_) | Self::Gain(_) | Self::Level(_) | Self::Preamp => 0.5,
            Self::Boost | Self::Balance => 0.05,
        };
        // Zero must never be jumped over, nor stuck to.
        (v / step).round() * step + dir * step
    }

    pub fn label(self, e: &EngineSettings, french: bool) -> String {
        let v = self.get(e);
        let s = match self {
            Self::Gain(i) if e.sound.bands.get(i).is_some_and(|b| !has_gain(b.kind)) => return "—".into(),
            Self::Simple(_) | Self::Gain(_) | Self::Level(_) | Self::Preamp => decibels(v),
            Self::Freq(_) if v < 1000.0 => format!("{v:.0} Hz"),
            Self::Freq(_) => format!("{:.2} kHz", v / 1000.0),
            Self::Width(_) => format!("{v:.2}"),
            Self::Boost => format!("{:.0} %", v * 100.0),
            Self::Balance if v == 0.0 => (if french { "Centre" } else { "Center" }).to_owned(),
            Self::Balance => {
                let side = match (v > 0.0, french) {
                    (true, true) => "D",
                    (true, false) => "R",
                    (false, true) => "G",
                    (false, false) => "L",
                };
                format!("{side} {:.0} %", v.abs() * 100.0)
            }
        };
        localized(s, french)
    }
}

fn decibels(v: f64) -> String {
    if v.abs() < 0.05 { "0 dB".into() } else { format!("{v:+.1} dB") }
}
pub fn localized(s: String, french: bool) -> String {
    let s = s.replace('-', "−");
    if french { s.replace('.', ",") } else { s }
}
/// "31", "250", "4k", "12,5k": fits under a narrow control.
pub fn short_freq(f: f64, french: bool) -> String {
    let s = if f < 1000.0 {
        format!("{f:.0}")
    } else {
        let k = format!("{:.1}", f / 1000.0);
        format!("{}k", k.strip_suffix(".0").unwrap_or(&k))
    };
    localized(s, french)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_values_match() {
        let e = EngineSettings::default();
        for c in [Control::Simple(0), Control::Gain(2), Control::Level(2), Control::Freq(2), Control::Width(2), Control::Preamp, Control::Boost, Control::Balance] {
            for f in [0.0, 0.2, 0.5, 0.9, 1.0] {
                assert!((c.to_unit(c.from_unit(f)) - f).abs() < 1e-9, "{c:?}");
            }
            // The wheel can leave zero and come back to it.
            let mut e = e.clone();
            let next = c.nudge(c.get(&e), 1.0);
            c.set(&mut e, next);
            let up = c.get(&e);
            c.set(&mut e, c.nudge(up, -1.0));
            assert!(up > c.get(&e), "{c:?}");
        }
    }

    #[test]
    fn wording() {
        let mut e = EngineSettings::default();
        e.sound.preamp_db = -6.25;
        assert_eq!(Control::Preamp.label(&e, true), "−6,2 dB");
        assert_eq!(Control::Freq(0).label(&e, true), "31 Hz");
        assert_eq!(short_freq(12_500.0, true), "12,5k");
        assert_eq!(short_freq(4000.0, false), "4k");
        e.sound.bands[0].kind = FilterKind::HighPass;
        assert_eq!(Control::Gain(0).label(&e, true), "—");
        // Missing band: no crash.
        assert_eq!(Control::Gain(99).get(&e), 0.0);
        Control::Gain(99).set(&mut e, 3.0);
    }
}
