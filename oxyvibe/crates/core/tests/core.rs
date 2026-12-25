use oxyvibe_core::dsp::*;
use oxyvibe_core::link::{self, Link, Status};
use oxyvibe_core::settings::*;

const RATE: f64 = 48_000.0;

fn sine(freq: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let s = (amp * (2.0 * std::f64::consts::PI * freq * i as f64 / RATE).sin()) as f32;
            [s, s]
        })
        .collect()
}
fn run(p: &mut Processor, src: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0; src.len()];
    // 10 ms blocks, as Windows does.
    for (i, o) in src.chunks(960).zip(out.chunks_mut(960)) {
        unsafe { p.process(i.as_ptr(), o.as_mut_ptr(), i.len() / 2) };
    }
    out
}
/// Drops the constant delay of the engine, to compare with the source.
fn aligned<'a>(out: &'a [f32], src: &'a [f32]) -> (&'a [f32], &'a [f32]) {
    let d = lookahead(RATE) * 2;
    (&out[d..], &src[..src.len() - d])
}
fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}
fn unprotected(sound: Sound) -> EngineSettings {
    EngineSettings { protection: false, sound, ..Default::default() }
}
/// Gain really measured on a sine wave, once the filters have settled.
fn measured_db(e: &EngineSettings, freq: f64) -> f64 {
    let src = sine(freq, 0.01, 48_000);
    let out = run(&mut Processor::new(2, RATE, Plan::new(e, RATE)), &src);
    20.0 * (rms(&out[48_000..]) / rms(&src[48_000..])).log10()
}

#[test]
fn neutral_settings_do_not_touch_the_sound() {
    let src = sine(440.0, 0.8, 4800);
    let plan = Plan::new(&EngineSettings::default(), RATE);
    let out = run(&mut Processor::new(2, RATE, plan), &src);
    let (o, i) = aligned(&out, &src);
    assert_eq!(o, i);
}

#[test]
fn disabled_is_bit_exact_even_with_extreme_settings() {
    let sound = Sound { preamp_db: 24.0, simple_db: [12.0; 3], bass_boost: 1.0, ..Default::default() };
    let e = EngineSettings { enabled: false, balance: 1.0, sound, ..Default::default() };
    let src = sine(440.0, 0.8, 4800);
    let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src);
    let (o, i) = aligned(&out, &src);
    assert_eq!(o, i);
}

#[test]
fn measured_gain_matches_the_drawn_curve() {
    for kind in FilterKind::ALL {
        for gain_db in [-24.0, -6.0, 9.0, 24.0] {
            let sound = Sound {
                bands: vec![Band { kind, freq: 1000.0, gain_db, q: 0.9, on: true }],
                simple_db: [4.0, -3.0, 5.0],
                bass_boost: 0.5,
                ..Default::default()
            };
            for f in [40.0, 100.0, 700.0, 1000.0, 3000.0, 12_000.0] {
                let want = curve_db(&sound, f, RATE);
                let got = measured_db(&unprotected(sound.clone()), f);
                // Very deep cuts are limited by the measurement itself.
                assert!((want - got).abs() < 0.15 || want < -60.0, "{kind:?} {gain_db} dB at {f}: {want} vs {got}");
            }
        }
    }
}

#[test]
fn simple_controls_act_where_expected() {
    let at = |simple_db, f| curve_db(&Sound { simple_db, ..Default::default() }, f, RATE);
    assert!((at([12.0, 0.0, 0.0], 40.0) - 12.0).abs() < 1.0);
    assert!(at([12.0, 0.0, 0.0], 3000.0).abs() < 0.5);
    assert!((at([0.0, 12.0, 0.0], 1700.0) - 12.0).abs() < 0.1);
    assert!((at([0.0, 0.0, 12.0], 17_000.0) - 12.0).abs() < 1.5);
    assert!(at([0.0, 0.0, 12.0], 1000.0).abs() < 0.6);
    let boost = Sound { bass_boost: 1.0, ..Default::default() };
    assert!(curve_db(&boost, 30.0, RATE) > 7.5 && curve_db(&boost, 250.0, RATE) < 1.5);
}

#[test]
fn protection_never_clips() {
    let sound = Sound { preamp_db: 12.0, simple_db: [12.0; 3], bass_boost: 1.0, ..Default::default() };
    let e = EngineSettings { sound, ..Default::default() };
    let plan = Plan::new(&e, RATE);
    assert!(plan.trim_db >= -2.5, "the level must not collapse: {}", plan.trim_db);
    let mut p = Processor::new(2, RATE, plan);
    for f in [30.0, 60.0, 1000.0, 10_000.0] {
        assert!(run(&mut p, &sine(f, 1.0, 24_000)).iter().all(|x| x.abs() <= 1.0), "{f} Hz");
    }
    // Square wave: the worst realistic case.
    let sq: Vec<f32> = (0..96_000).map(|i| if (i / 2 / 400) % 2 == 0 { 1.0 } else { -1.0 }).collect();
    assert!(run(&mut p, &sq).iter().all(|x| x.abs() <= 1.0));
}

#[test]
fn balance_only_lowers_the_other_side() {
    let e = EngineSettings { balance: 0.5, ..Default::default() };
    let src = sine(440.0, 0.5, 4800);
    let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src);
    let (out, src) = aligned(&out, &src);
    for (o, i) in out.chunks(2).zip(src.chunks(2)) {
        assert!((o[0] - i[0] * 0.5).abs() < 1e-6 && (o[1] - i[1]).abs() < 1e-6);
    }
}

#[test]
fn moving_a_control_does_not_click() {
    let plan = |g: f64| {
        Plan::new(&unprotected(Sound { simple_db: [g, 0.0, 0.0], ..Default::default() }), RATE)
    };
    let src = sine(100.0, 0.1, 48_000);
    let mut p = Processor::new(2, RATE, plan(0.0));
    let mut out = vec![0.0f32; src.len()];
    for (k, (i, o)) in src.chunks(960).zip(out.chunks_mut(960)).enumerate() {
        p.set_plan(plan(if k % 6 < 3 { 12.0 } else { 0.0 }));
        unsafe { p.process(i.as_ptr(), o.as_mut_ptr(), 480) };
    }
    // Largest step between samples: a clean 100 Hz sine at +12 dB gives about 0.0052.
    let step = out.chunks(2).map(|c| c[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.008, "step {step}");
}

#[test]
fn bad_input_is_harmless() {
    let sound = Sound {
        preamp_db: f64::NAN,
        simple_db: [f64::INFINITY, -1e9, 1e9],
        bass_boost: 50.0,
        bands: vec![Band { freq: -5.0, gain_db: 1e9, q: 0.0, ..Default::default() }; 100],
    };
    let e = EngineSettings { balance: f64::NAN, sound, ..Default::default() }.sanitized();
    assert_eq!(e.sound.bands.len(), MAX_BANDS);
    for rate in [8_000.0, 44_100.0, 192_000.0] {
        let mut p = Processor::new(2, rate, Plan::new(&e, rate));
        let mut src = sine(300.0, 1.0, 9600);
        src[100] = f32::NAN;
        src[101] = f32::INFINITY;
        assert!(run(&mut p, &src).iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{rate}");
    }
}

#[test]
fn works_in_place_with_eight_channels_and_silence() {
    let e = unprotected(Sound { simple_db: [6.0, 0.0, 0.0], ..Default::default() });
    let mut p = Processor::new(8, RATE, Plan::new(&e, RATE));
    let mut buf = vec![0.25f32; 8 * 480];
    let ptr = buf.as_mut_ptr();
    let peak = unsafe { p.process(ptr, ptr, 480) };
    assert!(peak > 0.25 && buf.iter().all(|x| x.is_finite()));
    let mut last = 1.0;
    for _ in 0..200 {
        last = unsafe { p.process(std::ptr::null(), ptr, 480) };
    }
    assert!(last < 1e-6, "tail must die out: {last}");
}

#[test]
fn realtime_cost_is_small() {
    let bands = (0..20).map(|i| Band { freq: 40.0 * 1.35f64.powi(i), gain_db: 3.0, ..Default::default() }).collect();
    let sound = Sound { bands, simple_db: [3.0; 3], bass_boost: 0.5, ..Default::default() };
    let mut p = Processor::new(2, RATE, Plan::new(&EngineSettings { sound, ..Default::default() }, RATE));
    let src = sine(440.0, 0.5, 480_000);
    let t = std::time::Instant::now();
    run(&mut p, &src);
    let load = t.elapsed().as_secs_f64() / 10.0 * 100.0;
    println!("24 filters, stereo 48 kHz: {load:.2} % of one core");
    if !cfg!(debug_assertions) {
        assert!(load < 5.0, "{load} %");
    }
}

#[test]
fn link_round_trip_and_live_updates() {
    let dir = std::env::temp_dir().join(format!("oxv-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = link::file_for(&dir, "{EFE3176F-15b8-4b35-9184-8bacfb953d24}").unwrap();
    assert!(link::file_for(&dir, r"..\..\evil").is_none());
    assert!(Link::open(&path).is_err());

    let app = Link::create(&path).unwrap();
    let engine = Link::open(&path).unwrap();
    assert_eq!(engine.read().unwrap().1, EngineSettings::default());
    let mut e = EngineSettings { balance: -0.25, ..Default::default() };
    e.sound.simple_db = [1.0, 2.0, 3.0];
    e.sound.bands[3].kind = FilterKind::HighPass;
    let before = engine.revision();
    app.write(&e);
    assert_ne!(engine.revision(), before);
    assert_eq!(engine.read().unwrap().1, e);
    let st = Status { frames: 42, rate: 48_000, channels: 2, running: 1 };
    engine.set_status(st);
    assert_eq!(app.status(), st);

    // Concurrent writes: a reader must never see half of one setting and half of another.
    let writer = std::thread::spawn(move || {
        for i in 0..20_000 {
            let v = (i % 12) as f64;
            let mut e = EngineSettings { balance: v / 12.0, ..Default::default() };
            e.sound.simple_db = [v; 3];
            e.sound.preamp_db = v;
            app.write(&e);
        }
    });
    let mut reads = 0;
    while !writer.is_finished() {
        if let Some((_, s)) = engine.read() {
            if s.sound.preamp_db != 0.0 || s.balance >= 0.0 {
                assert!(s.sound.simple_db == [1.0, 2.0, 3.0] || s.sound.simple_db == [s.sound.preamp_db; 3]);
            }
            reads += 1;
        }
    }
    writer.join().unwrap();
    assert!(reads > 0);

    // The settings survive closing everything, as after a reboot.
    drop(engine);
    assert!(Link::open(&path).unwrap().read().is_some());
    std::fs::write(&path, b"garbage").unwrap();
    assert!(Link::open(&path).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn presets_survive_json_and_missing_fields() {
    let s = Sound { bass_boost: 0.3, ..Default::default() };
    let back: Sound = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back, s);
    let old: Sound = serde_json::from_str(r#"{"preamp_db": -2.0}"#).unwrap();
    assert_eq!(old.preamp_db, -2.0);
    assert_eq!(old.bands.len(), 10);
}

/// Loud modern mix: kick, bass line, chords, voice-like mids, hi-hats. Peaks at 0.9.
fn music() -> Vec<f32> {
    let (mut noise, mut seed) = (0.0f64, 1u32);
    let mut v: Vec<f64> = (0..(RATE as usize * 8))
        .map(|i| {
            let t = i as f64 / RATE;
            let tone = |f: f64| (2.0 * std::f64::consts::PI * f * t).sin();
            let beat = t % 0.5;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
            let bright = white - noise;
            noise = white;
            let kick = (2.0 * std::f64::consts::PI * (50.0 * beat + 6.0 * (1.0 - (-beat * 30.0).exp()))).sin() * (-beat * 9.0).exp();
            let bass = tone([55.0, 65.4, 49.0, 73.4][(t / 2.0) as usize % 4]) + 0.4 * tone(110.0);
            let chords: f64 = [220.0, 277.2, 329.6, 440.0].iter().map(|f| tone(*f) + 0.3 * tone(f * 3.0)).sum();
            let voice = (tone(620.0) + 0.7 * tone(1240.0) + 0.5 * tone(2480.0) + 0.25 * tone(3720.0)) * (0.6 + 0.4 * tone(3.0));
            0.9 * kick + 0.35 * bass + 0.09 * chords + 0.16 * voice + 0.10 * bright * (-(t % 0.25) * 30.0).exp()
        })
        .collect();
    let top = v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    v.iter_mut().for_each(|x| *x *= 0.9 / top);
    v.iter().flat_map(|x| [*x as f32; 2]).collect()
}
/// Loudness as the ear weighs it (ITU-R BS.1770 shape), in relative dB.
fn loudness(v: &[f32]) -> f64 {
    let weigh = EngineSettings {
        protection: false,
        sound: Sound {
            bands: vec![
                Band { kind: FilterKind::HighShelf, freq: 1500.0, gain_db: 4.0, q: 0.7, on: true },
                Band { kind: FilterKind::HighPass, freq: 60.0, gain_db: 0.0, q: 0.5, on: true },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    // Quiet copy: the measuring filters must not reach the safety limiter.
    let v: Vec<f32> = v.iter().map(|x| x * 0.1).collect();
    let out = run(&mut Processor::new(2, RATE, Plan::new(&weigh, RATE)), &v);
    20.0 * rms(&out[96_000..]).log10()
}
/// Level of one zone only.
fn zone(v: &[f32], low: f64, high: f64) -> f64 {
    let b = |kind, freq| Band { kind, freq, gain_db: 0.0, q: 0.7, on: true };
    let bands = vec![b(FilterKind::HighPass, low), b(FilterKind::HighPass, low), b(FilterKind::LowPass, high), b(FilterKind::LowPass, high)];
    let e = unprotected(Sound { bands, ..Default::default() });
    let v: Vec<f32> = v.iter().map(|x| x * 0.1).collect();
    let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &v);
    20.0 * rms(&out[96_000..]).log10()
}

#[test]
fn boosting_never_makes_music_quieter() {
    let src = music();
    let (base, b0, m0, t0) = (loudness(&src), zone(&src, 30.0, 100.0), zone(&src, 500.0, 3000.0), zone(&src, 8000.0, 18_000.0));
    // For reference: lowering everything by the highest boost, as the first version did.
    for simple_db in [[3.0, 0.0, 0.0], [12.0, 0.0, 0.0], [0.0, 12.0, 0.0], [0.0, 0.0, 12.0]] {
        let e = unprotected(Sound { simple_db, preamp_db: -simple_db.iter().sum::<f64>(), ..Default::default() });
        let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src);
        println!("first version {simple_db:?}: loudness {:+.1} dB", loudness(&out) - base);
    }
    let play = |simple_db, bass_boost, preamp_db| {
        let e = EngineSettings { sound: Sound { simple_db, bass_boost, preamp_db, ..Default::default() }, ..Default::default() };
        let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src);
        assert!(out.iter().all(|x| x.abs() <= 0.9851), "clipping");
        let r = (loudness(&out) - base, zone(&out, 30.0, 100.0) - b0, zone(&out, 500.0, 3000.0) - m0, zone(&out, 8000.0, 18_000.0) - t0);
        println!("{simple_db:?} boost {bass_boost} preamp {preamp_db:+}: loudness {:+.1} | bass {:+.1} | mids {:+.1} | treble {:+.1} dB", r.0, r.1, r.2, r.3);
        r
    };
    for (simple, boost) in [
        ([3.0, 0.0, 0.0], 0.0),
        ([12.0, 0.0, 0.0], 0.0),
        ([0.0, 0.0, 0.0], 1.0),
        ([12.0, 0.0, 0.0], 1.0),
        ([0.0, 6.0, 0.0], 0.0),
        ([0.0, 12.0, 0.0], 0.0),
        ([0.0, 0.0, 6.0], 0.0),
        ([0.0, 0.0, 12.0], 0.0),
        ([8.0, 0.0, 6.0], 0.3),
    ] {
        let r = play(simple, boost, 0.0);
        assert!(r.0 > -2.0, "quieter by {} dB", r.0);
    }
    let bass = play([12.0, 0.0, 0.0], 0.0, 0.0);
    assert!(bass.1 - bass.2 > 5.0, "the bass must stand out");
    let (up, down) = (play([0.0; 3], 0.0, 6.0), play([0.0; 3], 0.0, -6.0));
    assert!(up.0 > 3.0, "the preamp must be heard");
    assert!((down.0 + 6.0).abs() < 0.1);
}

#[test]
fn limiter_never_overshoots_on_hard_hits() {
    let e = EngineSettings { sound: Sound { preamp_db: 24.0, ..Default::default() }, ..Default::default() };
    for rate in [44_100.0, 48_000.0, 192_000.0] {
        let mut p = Processor::new(2, rate, Plan::new(&e, rate));
        let src: Vec<f32> = (0..200_000).map(|i| if i % 7001 < 3 { 1.0 } else { 0.02 * ((i / 2) as f32 * 0.1).sin() }).collect();
        assert!(run(&mut p, &src).iter().all(|x| x.abs() <= 0.9851), "{rate}");
    }
}
/// Loud bass must not roughen, nor push forward, what plays above it.
#[test]
fn loud_bass_leaves_the_rest_clean() {
    use std::f64::consts::PI;
    let tone = |v: &[f64], f: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, x) in v.iter().enumerate() {
            let (a, b) = (2.0 * PI * f * i as f64 / RATE).sin_cos();
            s += x * a;
            c += x * b;
        }
        2.0 * (s * s + c * c).sqrt() / v.len() as f64
    };
    let src: Vec<f32> = (0..RATE as usize * 3)
        .flat_map(|i| {
            let t = i as f64 / RATE;
            [(0.6 * (2.0 * PI * 50.0 * t).sin() + 0.15 * (2.0 * PI * 2000.0 * t).sin()) as f32; 2]
        })
        .collect();
    // (bass, voice, everything that was not in the music)
    let measure = |out: &[f32]| {
        let v: Vec<f64> = out.chunks(2).skip(RATE as usize * 2).map(|c| c[0].clamp(-1.0, 1.0) as f64).collect();
        let (b, m) = (tone(&v, 50.0), tone(&v, 2000.0));
        let added = (2..=100).filter(|k| *k != 40).map(|k| tone(&v, 50.0 * k as f64).powi(2)).sum::<f64>().sqrt();
        (20.0 * (b / 0.6).log10(), 20.0 * (m / 0.15).log10(), 100.0 * added / m)
    };
    for (simple_db, preamp_db, bass_boost) in [
        ([6.0, 0.0, 0.0], 0.0, 0.0), ([12.0, 0.0, 0.0], 0.0, 0.0), ([12.0, 0.0, 0.0], 0.0, 1.0),
        ([12.0, 0.0, 0.0], 12.0, 0.0), ([12.0, 12.0, 12.0], 0.0, 0.0), ([6.5, 2.9, 5.4], 12.0, 1.0),
    ] {
        let sound = Sound { simple_db, preamp_db, bass_boost, ..Default::default() };
        let asked = curve_db(&sound, 50.0, RATE) - curve_db(&sound, 2000.0, RATE);
        let raw = Plan { limit: false, ..Plan::new(&unprotected(sound.clone()), RATE) };
        let r = measure(&run(&mut Processor::new(2, RATE, raw), &src));
        println!("{simple_db:?} pre {preamp_db} boost {bass_boost}\n   cut off square: bass {:+.1} voice {:+.1} dB, added {:.1} %", r.0, r.1, r.2);
        for protection in [true, false] {
            let e = EngineSettings { protection, sound: sound.clone(), ..Default::default() };
            let r = measure(&run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src));
            println!("   protection {protection}: bass {:+.1} voice {:+.1} dB, added {:.2} %", r.0, r.1, r.2);
            assert!(r.2 < 1.0, "rough: {} %", r.2);
            assert!(r.0 - r.1 > asked * 0.35 - 0.5, "voices stick out: {} for {asked}", r.0 - r.1);
        }
    }
}
/// Every control must be heard (except the bass boost on tiny speakers), on headphones and on small laptop speakers
/// (modelled as a steep cut below 180 Hz).
#[test]
fn every_control_is_clearly_heard() {
    let src = music();
    // Level of bass / mids / treble as they come out of the device.
    let hear = |v: &[f32], small: bool| {
        let low = if small { (150.0, 380.0) } else { (30.0, 150.0) };
        [zone(v, low.0, low.1), zone(v, 900.0, 3500.0), zone(v, 6000.0, 16_000.0)]
    };
    let mut weak = vec![];
    for small in [false, true] {
        let base = hear(&src, small);
        for (name, simple_db, bass_boost, target) in [
            ("bass +6", [6.0, 0.0, 0.0], 0.0, 0), ("bass +12", [12.0, 0.0, 0.0], 0.0, 0), ("bass -12", [-12.0, 0.0, 0.0], 0.0, 0),
            ("mids +6", [0.0, 6.0, 0.0], 0.0, 1), ("mids +12", [0.0, 12.0, 0.0], 0.0, 1), ("mids -12", [0.0, -12.0, 0.0], 0.0, 1),
            ("treble +6", [0.0, 0.0, 6.0], 0.0, 2), ("treble +12", [0.0, 0.0, 12.0], 0.0, 2), ("treble -12", [0.0, 0.0, -12.0], 0.0, 2),
            ("boost 50", [0.0; 3], 0.5, 0), ("boost 100", [0.0; 3], 1.0, 0),
        ] {
            let e = EngineSettings { sound: Sound { simple_db, bass_boost, ..Default::default() }, ..Default::default() };
            let out = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &src);
            let now = hear(&out, small);
            let d: Vec<f64> = (0..3).map(|i| now[i] - base[i]).collect();
            let others = (0..3).filter(|i| *i != target).map(|i| d[i]).sum::<f64>() / 2.0;
            let contrast = (d[target] - others).abs();
            println!("small {small} {name}: bass {:+.1} mids {:+.1} treble {:+.1} | stands out by {contrast:.1} dB", d[0], d[1], d[2]);
            let want = if name.contains("12") { 6.0 } else if name == "boost 100" { 5.0 } else { 2.5 };
            // Deep bass cannot come out of tiny speakers: the boost is for the others.
            if contrast < want && !(small && name.starts_with("boost")) {
                weak.push(format!("small {small} {name}: {contrast:.1} < {want}"));
            }
        }
    }
    assert!(weak.is_empty(), "{weak:#?}");
}
/// The bass boost must be a pure tone control on real music: nothing added,
/// stereo untouched, and a small setting must make a small change.
#[test]
fn bass_boost_is_clean_and_stereo() {
    let mono = music();
    // Different sound on each side: the right one is late and quieter.
    let src: Vec<f32> = (0..mono.len() / 2)
        .flat_map(|i| [mono[i * 2], if i > 9000 { mono[(i - 9000) * 2] * 0.6 } else { 0.0 }])
        .collect();
    let mut bad = vec![];
    for bass_boost in [0.05, 0.3, 0.6, 1.0] {
        let sound = Sound { bass_boost, ..Default::default() };
        // What an ideal filter gives, without any guard.
        let ideal = {
            let quiet: Vec<f32> = src.iter().map(|x| x * 0.05).collect();
            let e = unprotected(Sound { bands: active_bands(&sound).collect(), ..Default::default() });
            run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &quiet)
        };
        // Part of `out` that the ideal sound does not explain, in dB.
        let foreign = |out: &[f32]| {
            let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| *x as f64 * *y as f64).sum::<f64>();
            let (o, i) = (&out[96_000..], &ideal[96_000..]);
            let k = dot(o, i) / dot(i, i);
            let rest: f64 = o.iter().zip(i).map(|(x, y)| (*x as f64 - k * *y as f64).powi(2)).sum();
            10.0 * (rest / dot(o, o)).max(1e-16).log10()
        };
        let e = EngineSettings { sound: sound.clone(), ..Default::default() };
        let play = |level: f32| {
            let v: Vec<f32> = src.iter().map(|x| x * level).collect();
            run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &v)
        };
        let (soft, loud) = (foreign(&play(0.05)), foreign(&play(1.0)));
        // Sound on the left only must stay on the left only.
        let left: Vec<f32> = src.chunks(2).flat_map(|c| [c[0] * 0.05, 0.0]).collect();
        let leak = run(&mut Processor::new(2, RATE, Plan::new(&e, RATE)), &left).chunks(2).fold(0.0f32, |m, c| m.max(c[1].abs()));
        println!("boost {:.0} %: foreign sound {soft:.0} dB at low level, {loud:.0} dB on loud music, leak {leak}", bass_boost * 100.0);
        if soft > -80.0 || leak > 0.0 || (bass_boost < 0.1 && loud > -35.0) || loud > -15.0 {
            bad.push(format!("{bass_boost}: {soft:.0} / {loud:.0} / {leak}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}