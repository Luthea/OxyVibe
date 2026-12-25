//! Time between a sound and its picture, computed like the app does it.
//! Arguments: ms between analyses, ms between pictures (0: drawn at once).
use oxyvibe_core::spectrum::*;

fn main() {
    let args: Vec<f32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (pace, picture) = (args[0], args[1]);
    let rate = 48_000.0;
    for (name, freq) in [("bass 60 Hz", 60.0f32), ("mids 1 kHz", 1000.0), ("treble 8 kHz", 8000.0)] {
        let bar = ((freq / 20.0).log10() / 3.0 * BARS as f32) as usize;
        let (mut rise, mut fall, mut runs) = (0.0, 0.0, 0);
        // The sound can start at any moment between two pictures.
        for shift in 0..12 {
            let mut a = Analyzer::new(rate);
            let mut m = Motion::default();
            let (mut target, mut seen) = ([0.0; BARS], vec![]);
            let (mut next_a, mut next_p, mut last) = (0.0, picture * 0.5, 0.0);
            let start = 300.0 + shift as f32 * pace / 12.0;
            let stop = start + 400.0;
            for i in 0..(1400.0 * rate / 1000.0) as usize {
                let t = i as f32 * 1000.0 / rate;
                let on = t >= start && t < stop;
                a.push(if on { 0.3 * (std::f32::consts::TAU * freq * i as f32 / rate).sin() } else { 0.0 });
                let mut draw = false;
                if t >= next_a {
                    next_a += pace;
                    target = a.levels();
                    draw = picture == 0.0;
                }
                if picture > 0.0 && t >= next_p {
                    next_p += picture;
                    draw = true;
                }
                if draw {
                    m.step(&target, (t - last) / 1000.0, false);
                    last = t;
                    seen.push((t, m.levels[bar]));
                }
            }
            let top = seen.iter().fold(0.0f32, |x, s| x.max(s.1));
            rise += seen.iter().find(|s| s.0 > start && s.1 > top * 0.7).unwrap().0 - start;
            fall += seen.iter().find(|s| s.0 > stop && s.1 < top * 0.5).unwrap().0 - stop;
            runs += 1;
        }
        println!("{name:<13} rises after {:>4.0} ms, falls after {:>4.0} ms", rise / runs as f32, fall / runs as f32);
    }
}
