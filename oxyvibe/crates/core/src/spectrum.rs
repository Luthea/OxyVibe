//! Turns sound into the bars of the live spectrum.
use std::f32::consts::PI;

/// Bars from 20 Hz to 20 kHz, spread like the frequency axis of the curve.
pub const BARS: usize = 72;
/// Samples looked at for bass, mids and treble, up to 64 kHz. Bass needs a
/// longer look; elsewhere a short one follows the music more closely.
const SIZES: [usize; 3] = [4096, 2048, 1024];
/// Where mids and treble start, in Hz.
const LIMITS: [f32; 2] = [220.0, 1300.0];
/// Level shown at the bottom, and height of the picture, in dB.
const FLOOR_DB: f32 = -66.0;
const HEIGHT_DB: f32 = 58.0;

pub type Levels = [f32; BARS];

struct Look {
    window: Vec<f32>,
    /// Turns a result into the amplitude of a pure tone.
    scale: f32,
    /// Correction in dB, so that music does not jump from one look to the next.
    even: f32,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Look {
    fn new(n: usize, even: f32) -> Self {
        // The weight is near the end, on the newest samples: less delay than
        // the usual symmetrical window.
        let top = n as f32 * 0.82;
        let window: Vec<f32> = (0..n)
            .map(|i| {
                let i = i as f32;
                let x = if i < top { i / top } else { (n as f32 - i) / (n as f32 - top) };
                0.5 - 0.5 * (PI * x).cos()
            })
            .collect();
        let scale = 2.0 / window.iter().sum::<f32>();
        Self { window, scale, even, re: vec![0.0; n], im: vec![0.0; n] }
    }
    fn size(&self, i: usize) -> f32 {
        (self.re[i].powi(2) + self.im[i].powi(2)).sqrt() * self.scale
    }
}

pub struct Analyzer {
    ring: Vec<f32>,
    at: usize,
    looks: [Look; 3],
    /// Look of each bar, then its first and last bin, as fractions.
    bars: Vec<(usize, f32, f32)>,
}

impl Analyzer {
    pub fn new(rate: f32) -> Self {
        // Same duration for studio rates.
        let times = if rate > 128_000.0 { 4 } else if rate > 64_000.0 { 2 } else { 1 };
        let sizes = SIZES.map(|n| n * times);
        let freq = |i: usize| 20.0 * 1000f32.powf(i as f32 / BARS as f32);
        let bars = (0..BARS)
            .map(|i| {
                let look = LIMITS.iter().filter(|l| freq(i) >= **l).count();
                let n = sizes[look] as f32;
                let bin = |f: f32| (f * n / rate).clamp(1.0, n / 2.0 - 2.0);
                (look, bin(freq(i)), bin(freq(i + 1)))
            })
            .collect();
        Self {
            ring: vec![0.0; sizes[0]],
            at: 0,
            looks: std::array::from_fn(|i| Look::new(sizes[i], i as f32 * -1.5)),
            bars,
        }
    }

    pub fn push(&mut self, sample: f32) {
        self.ring[self.at] = if sample.is_finite() { sample } else { 0.0 };
        self.at = (self.at + 1) % self.ring.len();
    }

    /// Height of each bar, from 0 to 1.
    pub fn levels(&mut self) -> Levels {
        let total = self.ring.len();
        for l in &mut self.looks {
            let n = l.window.len();
            for i in 0..n {
                l.re[i] = self.ring[(self.at + total - n + i) % total] * l.window[i];
                l.im[i] = 0.0;
            }
            fft(&mut l.re, &mut l.im);
        }
        std::array::from_fn(|n| {
            let (look, from, to) = self.bars[n];
            let l = &self.looks[look];
            // Bass bars are narrower than one bin: read between two bins.
            let middle = (from + to) / 2.0;
            let (i, part) = (middle as usize, middle.fract());
            let between = l.size(i) * (1.0 - part) + l.size(i + 1) * part;
            let peak = (from.ceil() as usize..=to as usize).map(|i| l.size(i)).fold(between, f32::max);
            // Music has less energy in the treble: tilt, so that it stays visible.
            let octaves = (n as f32 / BARS as f32 - 0.5) * 1000f32.log2();
            let db = 20.0 * peak.max(1e-9).log10() + octaves * 3.0 + l.even;
            ((db - FLOOR_DB) / HEIGHT_DB).clamp(0.0, 1.0)
        })
    }
}

/// In place, radix 2.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (step_im, step_re) = (-2.0 * std::f64::consts::PI / len as f64).sin_cos();
        let (mut wr, mut wi) = (1.0f64, 0.0f64);
        for k in 0..len / 2 {
            let (cr, ci) = (wr as f32, wi as f32);
            for a in (k..n).step_by(len) {
                let b = a + len / 2;
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
            (wr, wi) = (wr * step_re - wi * step_im, wr * step_im + wi * step_re);
        }
        len *= 2;
    }
}

/// What is really drawn: rises fast, falls slowly.
pub struct Motion {
    pub levels: Levels,
    /// Strength of the bass, for the halo.
    pub bass: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self { levels: [0.0; BARS], bass: 0.0 }
    }
}

impl Motion {
    /// `seconds` since the last call. `calm`: slow in both directions, no flash.
    /// Returns false once everything is flat.
    pub fn step(&mut self, target: &Levels, seconds: f32, calm: bool) -> bool {
        let (up, down) = if calm { (0.45, 0.9) } else { (0.012, 0.13) };
        let follow = |now: &mut f32, to: f32| {
            let time = if to > *now { up } else { down };
            *now += (to - *now) * (1.0 - (-seconds.clamp(0.0, 1.0) / time).exp());
            if to == 0.0 && *now < 0.004 {
                *now = 0.0;
            }
        };
        self.levels.iter_mut().zip(target).for_each(|(now, to)| follow(now, *to));
        // Up to about 130 Hz.
        let low = &target[..BARS * 27 / 100];
        let bass = low.iter().sum::<f32>() / low.len() as f32;
        follow(&mut self.bass, ((bass - 0.22) / 0.42).clamp(0.0, 1.0));
        self.bass > 0.0 || self.levels.iter().any(|v| *v > 0.0)
    }
}
