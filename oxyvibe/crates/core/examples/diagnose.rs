//! Developer tool: current settings of each device, and what loud bass does to
//! the rest of the sound. Reads only.
use oxyvibe_core::{dsp::*, link::{self, Link}, settings::*};
use std::f64::consts::PI;
const RATE: f64 = 48_000.0;

/// Amplitude of one frequency over whole seconds.
fn tone(v: &[f64], f: f64) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (i, x) in v.iter().enumerate() {
        let (a, b) = (2.0 * PI * f * i as f64 / RATE).sin_cos();
        s += x * a;
        c += x * b;
    }
    2.0 * (s * s + c * c).sqrt() / v.len() as f64
}

fn main() {
    for f in std::fs::read_dir(link::default_dir()).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "oxv") {
            let l = Link::open(&f.path()).unwrap();
            println!("{:?}\n{:?}", l.read().map(|r| r.1), l.status());
        }
    }
    let db = |x: f64| 20.0 * x.max(1e-9).log10();
    println!("bass 50 Hz (0.6) + voice 2 kHz (0.15)");
    for (simple_db, preamp_db, boost) in [
        ([0.0, 0.0, 0.0], 0.0, 0.0), ([6.0, 0.0, 0.0], 0.0, 0.0), ([12.0, 0.0, 0.0], 0.0, 0.0),
        ([12.0, 0.0, 0.0], 0.0, 1.0), ([12.0, 0.0, 0.0], 12.0, 0.0), ([12.0, 12.0, 12.0], 0.0, 0.0),
    ] {
        let e = EngineSettings { sound: Sound { simple_db, preamp_db, bass_boost: boost, ..Default::default() }, ..Default::default() };
        let mut buf: Vec<f32> = (0..RATE as usize * 3).flat_map(|i| {
            let t = i as f64 / RATE;
            [(0.6 * (2.0 * PI * 50.0 * t).sin() + 0.15 * (2.0 * PI * 2000.0 * t).sin()) as f32; 2]
        }).collect();
        let n = buf.len() / 2;
        let mut p = Processor::new(2, RATE, Plan::new(&e, RATE));
        unsafe { p.process(buf.as_ptr(), buf.as_mut_ptr(), n) };
        let v: Vec<f64> = buf.chunks(2).skip(RATE as usize * 2).map(|c| c[0] as f64).collect();
        let voice = tone(&v, 2000.0);
        let sides = (1..=8).flat_map(|k| [2000.0 - 50.0 * k as f64, 2000.0 + 50.0 * k as f64]).map(|f| tone(&v, f).powi(2)).sum::<f64>().sqrt();
        let harmonics = (2..=30).map(|k| tone(&v, 50.0 * k as f64).powi(2)).sum::<f64>().sqrt();
        println!("{simple_db:?} pre {preamp_db} boost {boost}: bass {:+.1} dB, voice {:+.1} dB, roughness {:.2} %, bass harmonics {:.2} %",
            db(tone(&v, 50.0) / 0.6), db(voice / 0.15), 100.0 * sides / voice, 100.0 * harmonics / tone(&v, 50.0));
    }
}