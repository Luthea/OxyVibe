use oxyvibe_core::spectrum::*;

fn tone(freq: f32, level: f32, rate: f32) -> Levels {
    let mut a = Analyzer::new(rate);
    (0..8192).for_each(|i| a.push(level * (2.0 * std::f32::consts::PI * freq * i as f32 / rate).sin()));
    a.levels()
}

#[test]
fn a_tone_lights_its_own_bar() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for freq in [60.0, 250.0, 1000.0, 5000.0, 12_000.0] {
            let l = tone(freq, 0.1, rate);
            let best = (0..BARS).max_by(|a, b| l[*a].total_cmp(&l[*b])).unwrap() as f32;
            let wanted = (freq / 20.0).log10() / 3.0 * BARS as f32;
            // Bass is less precise: bars are narrower than the analysis.
            let margin = if freq < 100.0 { 5.0 } else { 1.6 };
            assert!((best + 0.5 - wanted).abs() < margin, "{freq} Hz at {rate}: bar {best}, wanted {wanted}");
        }
    }
}

#[test]
fn silence_is_flat_and_louder_is_higher() {
    assert_eq!(Analyzer::new(48_000.0).levels(), [0.0; BARS]);
    let top = |level| tone(1000.0, level, 48_000.0).into_iter().fold(0.0, f32::max);
    assert!(top(0.01) > 0.1 && top(0.1) > top(0.01) + 0.2 && top(1.0) <= 1.0);
    let mut a = Analyzer::new(48_000.0);
    (0..5000).for_each(|_| a.push(f32::NAN));
    assert!(a.levels().iter().all(|v| *v == 0.0));
}

#[test]
fn motion_settles_and_calm_never_flashes() {
    let (mut fast, mut calm) = (Motion::default(), Motion::default());
    fast.step(&[1.0; BARS], 0.033, false);
    calm.step(&[1.0; BARS], 0.033, true);
    assert!(fast.levels[10] > 0.5 && fast.bass > 0.5);
    assert!(calm.levels[10] < 0.1 && calm.bass < 0.1);
    let steps = (0..1000).take_while(|_| fast.step(&[0.0; BARS], 0.033, false)).count();
    assert!(steps < 100, "must stop drawing after the music");
}
