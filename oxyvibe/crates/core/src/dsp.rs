//! Filters and the real-time processor.
//!
//! `Plan` (coefficients) is computed outside the audio thread; `Processor::process`
//! only does arithmetic: no allocation, no lock, no I/O.
use crate::settings::{Band, EngineSettings, FilterKind, Sound, MAX_BANDS};
use std::f64::consts::PI;

pub const MAX_CHANNELS: usize = 8;
/// User bands + 3 simple controls + bass boost.
pub const MAX_FILTERS: usize = MAX_BANDS + 4;
const FADE_SECONDS: f64 = 0.012;
const CEILING: f64 = 0.985;
/// The limiter sees peaks this long before they are played.
pub const LOOKAHEAD_SECONDS: f64 = 0.0015;
/// Enough for 384 kHz.
const MAX_LOOKAHEAD: usize = 640;
/// Loudest level left to the bass alone, so that it never pushes the voices down.
const BASS_CEILING: f64 = 0.7;
/// Share of the bass boost (relative to the voices) that the bass guard may take
/// back. Beyond that the whole mix is lowered instead: taking more from the bass
/// alone would leave the mids and treble sticking out, which sounds shrill.
const BASS_RELIEF_SHARE: f64 = 0.45;
/// Longer than half a period of the lowest notes, so that gains do not follow
/// the waveform of the bass (that would roughen everything else).
const HOLD_SECONDS: f64 = 0.025;
/// Share of a boost that is taken from the overall level. The limiters handle
/// the rest, only when the music really needs it.
const TRIM_SHARE: f64 = 0.15;
const TRIM_MAX_DB: f64 = 2.5;

/// Shapes behind the three simple controls, shown as normal bands in advanced mode.
pub fn simple_bands(gains: [f64; 3]) -> [Band; 3] {
    let b = |kind, freq, gain_db, q| Band { on: true, kind, freq, gain_db, q };
    [
        // High enough to be heard on laptop speakers, which play nothing below 150 Hz.
        b(FilterKind::LowShelf, 250.0, gains[0], 0.75),
        // Centred on presence: boosting around 1 kHz sounds nasal.
        b(FilterKind::Peak, 1700.0, gains[1], 0.5),
        // "Air" rather than the harsh zone around 3-5 kHz.
        b(FilterKind::HighShelf, 5000.0, gains[2], 0.65),    ]
}

/// Only a filter, on purpose: made-up harmonics were tried and sounded awful on
/// real music (see the test bass_boost_is_clean_and_stereo).
fn bass_boost_band(amount: f64) -> Band {
    Band { on: true, kind: FilterKind::LowShelf, freq: 90.0, gain_db: 12.0 * amount, q: 0.8 }
}

/// Second-order filter coefficients, normalised (a0 = 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b: [f64; 3],
    pub a: [f64; 2],
}

impl Biquad {
    pub const IDENTITY: Self = Self { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

    /// RBJ audio EQ cookbook. `None` when the band changes nothing.
    pub fn new(band: &Band, rate: f64) -> Option<Self> {
        let pass = matches!(band.kind, FilterKind::HighPass | FilterKind::LowPass);
        if !band.on || (!pass && band.gain_db.abs() < 0.005) {
            return None;
        }
        // Stay clear of Nyquist, for devices running at low sample rates.
        let w = 2.0 * PI * band.freq.min(rate * 0.47) / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * band.q);
        let a = 10f64.powf(band.gain_db / 40.0);
        let s = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            FilterKind::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            FilterKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + s),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - s),
                (a + 1.0) + (a - 1.0) * cos + s,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - s,
            ),
            FilterKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + s),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - s),
                (a + 1.0) - (a - 1.0) * cos + s,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - s,
            ),
            FilterKind::HighPass => {
                let k = (1.0 + cos) / 2.0;
                (k, -2.0 * k, k, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            FilterKind::LowPass => {
                let k = (1.0 - cos) / 2.0;
                (k, 2.0 * k, k, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
        };
        Some(Self { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0] })
    }

    /// Gain in dB at a frequency.
    pub fn response_db(&self, freq: f64, rate: f64) -> f64 {
        let (s1, c1) = (2.0 * PI * freq / rate).sin_cos();
        let (s2, c2) = (4.0 * PI * freq / rate).sin_cos();
        let mag = |x0: f64, x1: f64, x2: f64| {
            (x0 + x1 * c1 + x2 * c2).powi(2) + (x1 * s1 + x2 * s2).powi(2)
        };
        let ratio = mag(self.b[0], self.b[1], self.b[2]) / mag(1.0, self.a[0], self.a[1]);
        10.0 * ratio.max(1e-30).log10()
    }
}

/// All bands that shape the sound: simple controls, bass boost, user bands.
pub fn active_bands(sound: &Sound) -> impl Iterator<Item = Band> + '_ {
    simple_bands(sound.simple_db)
        .into_iter()
        .chain([bass_boost_band(sound.bass_boost)])
        .chain(sound.bands.iter().take(MAX_BANDS).copied())
}

/// Total curve in dB, without preamp or protection. Also used to draw it.
pub fn curve_db(sound: &Sound, freq: f64, rate: f64) -> f64 {
    active_bands(sound).filter_map(|b| Biquad::new(&b, rate)).map(|q| q.response_db(freq, rate)).sum()
}

/// Ready-to-run coefficients. `Copy`, so it crosses threads without allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub filters: [Biquad; MAX_FILTERS],
    pub count: usize,
    pub gain: f64,
    /// Left and right gain from the balance.
    pub sides: [f64; 2],
    /// Safety limiter at the output. Always there when something is boosted: a wave
    /// cut off square is painful to hear, whatever the user's choice.
    pub limit: bool,
    /// Lowest gain the bass guard may use (1 = no guard).
    pub bass_floor: f64,
    /// Small fixed reduction that makes room for boosts, in dB (0 or negative).
    pub trim_db: f64,
}

impl Plan {
    pub const BYPASS: Self = Self {
        filters: [Biquad::IDENTITY; MAX_FILTERS],
        count: 0,
        gain: 1.0,
        sides: [1.0; 2],
        limit: false,
        bass_floor: 1.0,
        trim_db: 0.0,
    };

    /// `settings` must already be sanitized.
    pub fn new(settings: &EngineSettings, rate: f64) -> Self {
        if !settings.enabled {
            return Self::BYPASS;
        }
        let mut plan = Self::BYPASS;
        for q in active_bands(&settings.sound).filter_map(|b| Biquad::new(&b, rate)) {
            plan.filters[plan.count] = q;
            plan.count += 1;
        }
        let preamp = settings.sound.preamp_db;
        if settings.protection {
            // The preamp is left out on purpose: it must do what it says.
            plan.trim_db = -(plan.peak_db(15.0, 22_000.0, rate) * TRIM_SHARE).min(TRIM_MAX_DB);
            let lift = plan.peak_db(15.0, 150.0, rate) - plan.peak_db(300.0, 6000.0, rate);
            plan.bass_floor = 10f64.powf(-lift.max(0.0) * BASS_RELIEF_SHARE / 20.0);
        }
        plan.limit = plan.count > 0 || preamp > 0.0;
        plan.gain = 10f64.powf((preamp + plan.trim_db) / 20.0);
        let b = settings.balance;
        plan.sides = [1.0 - b.max(0.0), 1.0 + b.min(0.0)];
        plan
    }

    /// Highest boost of the curve in a range (0 when nothing is boosted).
    fn peak_db(&self, from: f64, to: f64, rate: f64) -> f64 {
        const POINTS: usize = 300;
        let top = (rate * 0.499).min(to);
        (0..=POINTS)
            .map(|i| from * (top / from).powf(i as f64 / POINTS as f64))
            .map(|f| self.filters[..self.count].iter().map(|q| q.response_db(f, rate)).sum::<f64>())
            .fold(0.0, f64::max)
    }
}

/// Keeps the low end under its own ceiling with a low shelf that follows the music.
struct BassGuard {
    detector: Biquad,
    state: [[f64; 2]; MAX_CHANNELS],
    shelf: [[f64; 2]; MAX_CHANNELS],
    tan: f64,
    envelope: f64,
    gain: f64,
    hold: u32,
    hold_len: u32,
    release: f64,
    attack: f64,
    recover: f64,
}
/// One-pole smoothing factor.
fn smooth(seconds: f64, rate: f64) -> f64 {
    1.0 - (-1.0 / (seconds * rate)).exp()
}

impl BassGuard {
    fn new(rate: f64) -> Self {
        let low = Band { kind: FilterKind::LowPass, freq: 140.0, q: 0.6, gain_db: 0.0, on: true };
        Self {
            detector: Biquad::new(&low, rate).unwrap_or(Biquad::IDENTITY),
            state: [[0.0; 2]; MAX_CHANNELS],
            shelf: [[0.0; 2]; MAX_CHANNELS],
            tan: (PI * 130.0 / rate).tan(),
            hold: 0,
            hold_len: (HOLD_SECONDS * rate) as u32,
            envelope: 0.0,
            gain: 1.0,
            release: smooth(0.18, rate),
            attack: smooth(0.004, rate),
            recover: smooth(0.12, rate),
        }
    }

    #[inline(always)]
    fn run(&mut self, frame: &mut [f64], floor: f64) {
        let q = &self.detector;
        let mut top = 0.0f64;
        for (x, z) in frame.iter().zip(&mut self.state) {
            let low = q.b[0] * x + z[0];
            z[0] = q.b[1] * x - q.a[0] * low + z[1];
            z[1] = q.b[2] * x - q.a[1] * low;
            top = top.max(low.abs());
        }
        if top >= self.envelope {
            self.envelope = top;
            self.hold = self.hold_len;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.envelope -= self.envelope * self.release;
        }
        let want = if self.envelope > BASS_CEILING { (BASS_CEILING / self.envelope).max(floor) } else { 1.0 };
        self.gain += (want - self.gain) * if want < self.gain { self.attack } else { self.recover };
        if self.gain > 0.999_999 {
            self.gain = 1.0;
        }
        // State-variable low shelf: stays clean while its gain moves.
        const K: f64 = 1.0 / 0.6;
        let a = self.gain.sqrt();
        let g = self.tan / a.sqrt();
        let a1 = 1.0 / (1.0 + g * (g + K));
        let (a2, a3) = (g * a1, g * g * a1);
        let (m1, m2) = (K * (a - 1.0), self.gain - 1.0);
        for (x, z) in frame.iter_mut().zip(&mut self.shelf) {
            let v3 = *x - z[1];
            let v1 = a1 * z[0] + a2 * v3;
            let v2 = z[1] + a2 * z[0] + a3 * v3;
            z[0] = 2.0 * v1 - z[0];
            z[1] = 2.0 * v2 - z[1];
            *x += m1 * v1 + m2 * v2;
        }
    }
}
/// Look-ahead peak limiter. The gain reaches its target before the peak is
/// played, so the output never exceeds the ceiling and is never cut off square.
/// The delay is constant, even when nothing is limited: switching the equalizer
/// on and off compares the same instant of the music.
struct Limiter {
    look: usize,
    delay: [[f32; MAX_CHANNELS]; MAX_LOOKAHEAD],
    /// Sliding minimum: increasing gains with their time.
    queue: [(u64, f64); MAX_LOOKAHEAD + 1],
    head: usize,
    len: usize,
    /// Moving average of the held gain.
    held: [f64; MAX_LOOKAHEAD],
    sum: f64,
    hold: f64,
    /// Frames left before the gain may rise again.
    wait: u32,
    wait_len: u32,
    /// Slow average of the reduction: the gain returns to it, not to 1, between
    /// two beats. Otherwise the voices would jump up after each one.
    slow: f64,
    slow_down: f64,
    slow_up: f64,
    release: f64,
    pos: usize,
    time: u64,
}

impl Limiter {
    fn new(rate: f64) -> Self {
        let look = lookahead(rate);
        Self {
            look,
            delay: [[0.0; MAX_CHANNELS]; MAX_LOOKAHEAD],
            queue: [(0, 1.0); MAX_LOOKAHEAD + 1],
            head: 0,
            len: 0,
            held: [1.0; MAX_LOOKAHEAD],
            sum: look as f64,
            hold: 1.0,
            wait: 0,
            wait_len: (HOLD_SECONDS * rate) as u32,
            slow: 1.0,
            slow_down: smooth(0.25, rate),
            slow_up: smooth(0.6, rate),
            release: smooth(0.14, rate),
            pos: 0,
            time: 0,
        }
    }

    /// Rounding errors must not build up over hours of listening.
    fn begin_block(&mut self) {
        self.sum = self.held[..self.look].iter().sum();
    }

    #[inline(always)]
    fn run(&mut self, frame: &mut [f64], active: bool) {
        const CAP: usize = MAX_LOOKAHEAD + 1;
        let top = frame.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let need = if active && top > CEILING { CEILING / top } else { 1.0 };
        // Smallest gain needed over the window, including the frame played now.
        while self.len > 0 && self.queue[(self.head + self.len - 1) % CAP].1 >= need {
            self.len -= 1;
        }
        self.queue[(self.head + self.len) % CAP] = (self.time, need);
        self.len += 1;
        if self.queue[self.head].0 + (self.look as u64) < self.time {
            self.head = (self.head + 1) % CAP;
            self.len -= 1;
        }
        let lowest = self.queue[self.head].1;
        self.hold = self.hold.min(lowest);
        // Peaks of nearly the same height keep the gain still.
        if lowest <= self.hold * 1.02 && lowest < 1.0 {
            self.wait = self.wait_len;
        } else if self.wait > 0 {
            self.wait -= 1;
        } else {
            let target = lowest.min(self.slow.max(self.hold));
            self.hold += (target - self.hold) * self.release;
        }
        self.slow += (self.hold - self.slow) * if self.hold < self.slow { self.slow_down } else { self.slow_up };
        // Always let it climb back in the end.
        self.slow += (1.0 - self.slow) * self.slow_up;
        if self.hold > 0.999_999 {
            self.hold = 1.0;
        }
        self.sum += self.hold - self.held[self.pos];
        self.held[self.pos] = self.hold;
        let gain = if self.hold == 1.0 && self.sum > self.look as f64 - 1e-6 { 1.0 } else { self.sum / self.look as f64 };
        for (x, d) in frame.iter_mut().zip(&mut self.delay[self.pos]) {
            let now = *x as f32;
            *x = *d as f64 * gain;
            if active {
                // Rounding only: the gain above already does the work.
                *x = x.clamp(-CEILING, CEILING);
            }
            *d = now;
        }
        self.pos = (self.pos + 1) % self.look;
        self.time += 1;
    }
}

/// Constant delay of the engine, in frames.
pub fn lookahead(rate: f64) -> usize {
    ((rate * LOOKAHEAD_SECONDS) as usize).clamp(8, MAX_LOOKAHEAD)
}

type State = [[[f64; 2]; MAX_CHANNELS]; MAX_FILTERS];

struct Chain {
    plan: Plan,
    state: State,
}

impl Chain {
    #[inline(always)]
    fn run(&mut self, ch: usize, stereo: bool, x: f64) -> f64 {
        let mut x = x * self.plan.gain;
        for (q, st) in self.plan.filters[..self.plan.count].iter().zip(&mut self.state) {
            let z = &mut st[ch];
            let y = q.b[0] * x + z[0];
            z[0] = q.b[1] * x - q.a[0] * y + z[1];
            z[1] = q.b[2] * x - q.a[1] * y;
            x = y;
        }
        if stereo {
            x * self.plan.sides[ch]
        } else {
            x
        }
    }

    /// Denormal numbers are very slow on the CPU: flush them once per block.
    fn flush(&mut self) {
        for z in self.state[..self.plan.count].iter_mut().flatten().flatten() {
            if z.abs() < 1e-25 {
                *z = 0.0;
            }
        }
    }
}

/// Runs in the audio thread. A new plan is cross-faded in, so that moving a
/// control never clicks.
pub struct Processor {
    channels: usize,
    current: Chain,
    next: Chain,
    fade_len: u32,
    fade_left: u32,
    pending: Option<Plan>,
    bass: BassGuard,
    limiter: Limiter,
}

impl Processor {
    pub fn new(channels: usize, rate: f64, plan: Plan) -> Self {
        let chain = |plan| Chain { plan, state: [[[0.0; 2]; MAX_CHANNELS]; MAX_FILTERS] };
        Self {
            channels: channels.clamp(1, MAX_CHANNELS),
            current: chain(plan),
            next: chain(plan),
            fade_len: (rate * FADE_SECONDS).max(1.0) as u32,
            fade_left: 0,
            pending: None,
            bass: BassGuard::new(rate),
            limiter: Limiter::new(rate),
        }
    }

    /// The latest plan wins; it starts when the running fade is over.
    pub fn set_plan(&mut self, plan: Plan) {
        self.pending = Some(plan);
    }

    fn start_pending(&mut self) {
        let Some(plan) = self.pending.take() else { return };
        if plan == self.current.plan {
            return;
        }
        // Same filter layout (a knob being moved): keep the memory of the filters.
        if plan.count == self.current.plan.count {
            self.next.state = self.current.state;
        } else {
            self.next.state = [[[0.0; 2]; MAX_CHANNELS]; MAX_FILTERS];
        }
        self.next.plan = plan;
        self.fade_left = self.fade_len;
    }

    /// Interleaved samples. Input and output may be the same buffer.
    /// Returns the output peak.
    ///
    /// # Safety
    /// `src` (unless null, meaning silence) and `dst` must hold `frames * channels` samples.
    pub unsafe fn process(&mut self, src: *const f32, dst: *mut f32, frames: usize) -> f32 {
        let n = self.channels;
        let stereo = n == 2;
        let mut peak = 0.0f64;
        self.limiter.begin_block();
        for f in 0..frames {
            if self.fade_left == 0 && self.pending.is_some() {
                self.start_pending();
            }
            let mut out = [0.0f64; MAX_CHANNELS];
            let mix = self.fade_left as f64 / self.fade_len as f64;
            for (c, o) in out[..n].iter_mut().enumerate() {
                let x = if src.is_null() { 0.0 } else { src.add(f * n + c).read() as f64 };
                let x = if x.is_finite() { x } else { 0.0 };
                *o = self.current.run(c, stereo, x);
                if self.fade_left > 0 {
                    *o = *o * mix + self.next.run(c, stereo, x) * (1.0 - mix);
                }
            }
            if self.fade_left > 0 {
                self.fade_left -= 1;
                if self.fade_left == 0 {
                    std::mem::swap(&mut self.current, &mut self.next);
                }
            }
            // During a fade, follow the plan we are going to.
            let plan = if self.fade_left > 0 { &self.next.plan } else { &self.current.plan };
            self.bass.run(&mut out[..n], plan.bass_floor);
            self.limiter.run(&mut out[..n], plan.limit);
            for (c, y) in out[..n].iter().enumerate() {
                peak = peak.max(y.abs());
                dst.add(f * n + c).write(*y as f32);
            }
        }
        self.current.flush();
        for z in self.bass.state.iter_mut().chain(&mut self.bass.shelf).flatten() {
            if z.abs() < 1e-25 {
                *z = 0.0;
            }
        }
        peak as f32
    }
}
