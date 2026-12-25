use oxyvibe_core::dsp::curve_db;
use oxyvibe_core::presets::*;
use oxyvibe_core::settings::*;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("oxv-presets-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn odd_sound() -> Sound {
    let mut s = Sound { preamp_db: -3.7, simple_db: [1.1, -2.3, 0.0], bass_boost: 0.33, ..Default::default() };
    s.bands[3].gain_db = 1.0 / 3.0;
    s.bands[4] = Band { on: false, kind: FilterKind::LowPass, freq: 12_345.6, gain_db: 0.0, q: 0.7 };
    s
}

#[test]
fn library_saves_renames_and_removes() {
    let t = Temp::new("library");
    let lib = Library::new(&t.0);
    assert!(lib.load().is_empty());
    let a = lib.add("  Soirée d'été : 100 % !\n", &odd_sound(), &[]).unwrap();
    assert_eq!(a.name, "Soirée d'été : 100 % !");
    let b = lib.add(&a.name, &Sound::default(), &lib.load()).unwrap();
    assert_eq!(b.name, "Soirée d'été : 100 % ! (2)");
    assert_ne!(a.id, b.id);
    // Same letters once simplified: still two files.
    let c = lib.add("Soirée d'été ? 100 % ?", &Sound::default(), &lib.load()).unwrap();
    assert_ne!(a.id, c.id);
    lib.add("con", &Sound::default(), &[]).unwrap();
    lib.add("🎧", &Sound::default(), &[]).unwrap();
    assert_eq!(lib.load().len(), 5);

    // A fresh library reads the same thing back.
    let again = Library::new(&t.0).load();
    let back = again.iter().find(|p| p.id == a.id).unwrap();
    assert!(same_sound(&back.sound, &odd_sound()));
    assert_eq!(back.sound.bands.len(), 10);

    lib.replace(&a.id, "Nouveau nom", &Sound::default()).unwrap();
    let back = lib.load().into_iter().find(|p| p.id == a.id).unwrap();
    assert_eq!((back.name.as_str(), &back.sound), ("Nouveau nom", &Sound::default()));
    lib.remove(&a.id).unwrap();
    assert_eq!(lib.load().len(), 4);

    // Damaged file: skipped, kept on disk, others still load.
    let bad = t.0.join("presets").join("p-bad.oxyvibe");
    std::fs::write(&bad, "{ oops").unwrap();
    assert_eq!(lib.load().len(), 4);
    assert!(bad.exists());
}

#[test]
fn ids_never_leave_the_folder() {
    let t = Temp::new("ids");
    let lib = Library::new(&t.0);
    let outside = t.0.join("app.oxyvibe");
    std::fs::write(&outside, "keep").unwrap();
    for id in ["../app", "..\\app", "", "builtin-rock", "C:app", "a.b"] {
        assert!(lib.remove(id).is_err() && lib.replace(id, "x", &Sound::default()).is_err(), "{id}");
    }
    assert!(outside.exists());
}

#[test]
fn sharing_one_or_many() {
    let t = Temp::new("share");
    let list = builtins(true);
    let one = t.0.join("un.oxyvibe");
    export(&one, list[2..3].iter()).unwrap();
    let got = import(&one).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "Électro");
    assert!(same_sound(&got[0].1, &list[2].sound));
    assert!(std::fs::metadata(&one).unwrap().len() < 4000);
    let all = t.0.join("tous.oxyvibe");
    export(&all, list.iter()).unwrap();
    assert_eq!(import(&all).unwrap().len(), list.len());
}

#[test]
fn hostile_or_wrong_files_are_refused() {
    let t = Temp::new("hostile");
    let f = t.0.join("x.oxyvibe");
    let check = |text: &str| {
        std::fs::write(&f, text).unwrap();
        import(&f)
    };
    for bad in ["", "hello", "{}", "[]", r#"{"format":"other","version":1,"presets":[]}"#, "\u{0}\u{1}"] {
        assert_eq!(check(bad), Err(ImportError::Unknown), "{bad}");
    }
    let newer = r#"{"format":"oxyvibe-presets","version":99,"presets":[{"name":"a","sound":{}}]}"#;
    assert_eq!(check(newer), Err(ImportError::TooRecent));
    // Extreme values are brought back into the limits.
    let wild = r#"{"format":"oxyvibe-presets","version":1,"presets":[{"name":"a\u0007b","sound":
        {"preamp_db":900,"bass_boost":-4,"bands":[{"freq":-1,"gain_db":1e30,"q":0}]}}]}"#;
    let (name, s) = check(wild).unwrap().remove(0);
    assert_eq!(name, "ab");
    assert_eq!((s.preamp_db, s.bass_boost), (PREAMP_RANGE_DB, 0.0));
    assert_eq!((s.bands[0].freq, s.bands[0].gain_db), (FREQ_RANGE.0, BAND_RANGE_DB));
    assert_eq!(import(&t.0.join("missing.oxyvibe")), Err(ImportError::Unreadable));
}

const AUTOEQ: &str = "\u{feff}Preamp: -6.2 dB\r
Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70\r
Filter 2: ON PK Fc 182 Hz Gain -3.1 dB Q 0.53\r
Filter 3: ON HSC Fc 10000 Hz Gain -2.5 dB Q 0.70\r
Filter 4: OFF PK Fc 3000 Hz Gain 4.0 dB Q 2.00\r
Filter 5: ON PK Fc 1000 Hz Gain 2 dB BW Oct 1\r
Filter 6: ON None\r
";

#[test]
fn autoeq_files_are_understood() {
    let t = Temp::new("autoeq");
    let f = t.0.join("Sony WH-1000XM4 ParametricEQ.txt");
    std::fs::write(&f, AUTOEQ).unwrap();
    let (name, s) = import(&f).unwrap().remove(0);
    assert_eq!(name, "Sony WH-1000XM4");
    assert_eq!(s.preamp_db, -6.2);
    assert_eq!(s.bands.len(), 5);
    assert_eq!(s.bands[0], Band { on: true, kind: FilterKind::LowShelf, freq: 105.0, gain_db: 5.5, q: 0.7 });
    assert_eq!(s.bands[2].kind, FilterKind::HighShelf);
    assert!(!s.bands[3].on);
    assert!((s.bands[4].q - 1.414).abs() < 0.001);
    assert_eq!(parse_equalizer_text("GraphicEQ: 20 -1.2; 21 -1.1"), Err(ImportError::GraphicEq));
    assert_eq!(parse_equalizer_text("Filter 1: ON XYZ Fc 100 Hz Gain 1 dB"), Err(ImportError::Unknown));
    let many: String = (0..21).map(|i| format!("Filter {i}: ON PK Fc 100 Hz Gain 1 dB Q 1\n")).collect();
    assert_eq!(parse_equalizer_text(&many), Err(ImportError::TooManyBands));
}

#[test]
fn advanced_mode_keeps_the_same_sound() {
    let mut full = Sound { simple_db: [6.0, -4.0, 0.0], ..Default::default() };
    full.bands = vec![Band { gain_db: 1.0, ..Default::default() }; 17];
    full.bands.extend([Band::default(); 3]);
    for s in [odd_sound(), Sound { simple_db: [12.0, 5.0, -8.0], ..Default::default() }, full] {
        let u = unfold_simple(&s);
        assert_eq!(u.simple_db, [0.0; 3]);
        assert!(u.bands.len() <= MAX_BANDS);
        assert!(same_sound(&s, &u) && same_sound(&u, &s));
        for f in [30.0, 200.0, 1700.0, 9000.0] {
            assert!((curve_db(&s, f, 48_000.0) - curve_db(&u, f, 48_000.0)).abs() < 1e-9);
        }
    }
    // Twenty useful bands: no room, so nothing is lost.
    let crowded = Sound {
        simple_db: [3.0, 0.0, 0.0],
        bands: vec![Band { gain_db: 1.0, ..Default::default() }; MAX_BANDS],
        ..Default::default()
    };
    assert_eq!(unfold_simple(&crowded), crowded);
    let mut other = odd_sound();
    other.bands[3].gain_db += 0.1;
    assert!(!same_sound(&other, &odd_sound()));
    assert!(!same_sound(&Sound { bass_boost: 0.1, ..Default::default() }, &Sound::default()));
}

#[test]
fn builtins_are_reasonable() {
    for french in [true, false] {
        let list = builtins(french);
        assert!((10..=12).contains(&list.len()));
        assert!(same_sound(&list[0].sound, &Sound::default()));
        for (i, p) in list.iter().enumerate() {
            assert!(p.builtin && p.id.starts_with("builtin-"));
            assert_eq!(p.sound.clone().sanitized(), p.sound);
            assert!(list[..i].iter().all(|o| o.name != p.name && !same_sound(&o.sound, &p.sound)));
            let peak = (0..200).map(|k| curve_db(&p.sound, 25.0 * 1.034f64.powi(k), 48_000.0)).fold(0.0, f64::max);
            assert!(peak < 10.0, "{}: {peak}", p.name);
        }
    }
}

#[test]
fn memory_survives() {
    let t = Temp::new("memory");
    assert_eq!(Memory::load(&t.0), Memory::default());
    let mut m = Memory { advanced: true, controls: ControlStyle::Knobs, ..Default::default() };
    m.active.insert("{guid}".into(), "p-x".into());
    m.save(&t.0).unwrap();
    m.save(&t.0).unwrap();
    assert_eq!(Memory::load(&t.0), m);
    std::fs::write(t.0.join("app.json"), "garbage").unwrap();
    assert_eq!(Memory::load(&t.0), Memory::default());
}

#[test]
fn old_halo_setting_becomes_a_switch() {
    let dir = std::env::temp_dir().join(format!("oxyvibe-halo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.json"), r#"{"spectrum":"halo","advanced":true}"#).unwrap();
    let m = Memory::load(&dir);
    assert!(m.halo && m.advanced && m.spectrum == SpectrumKind::Wave);
    // Settings of older versions keep the new defaults, and shortcuts survive.
    assert!(m.tray && m.mini && m.blur && m.clearness == CLEARNESS && m.shortcuts.is_empty());
    let mut m = m;
    m.shortcuts.insert(Action::Next, Shortcut { modifiers: 3, key: 0x45 });
    m.save(&dir).unwrap();
    assert_eq!(Memory::load(&dir), m);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn favorites_come_first_and_the_rest_keeps_its_order() {
    let own: Vec<_> = ["a", "b", "c"].map(|n| Preset { id: format!("p-{n}"), name: n.into(), sound: Sound::default(), builtin: false }).into();
    let builtins = builtins(true);
    let favorites = ["p-c", "builtin-rock", "gone"].map(String::from).into();
    let ids: Vec<_> = ordered(&own, &builtins, &favorites).iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids[..5], ["p-c", "builtin-rock", "p-a", "p-b", "builtin-neutral"]);
    assert_eq!(ids.len(), own.len() + builtins.len());
}

#[test]
fn settings_of_older_versions_are_read() {
    let dir = std::env::temp_dir().join(format!("oxyvibe-old-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.json"), r#"{"advanced":true,"clearness":100.0}"#).unwrap();
    let mut m = Memory::load(&dir);
    assert!(m.advanced && m.favorites.is_empty() && m.language == Language::Auto && m.wallpaper.is_none());
    m.wallpaper = Some(r"C:\Images\été.mp4".into());
    m.language = Language::English;
    m.save(&dir).unwrap();
    assert_eq!(Memory::load(&dir), m);
    std::fs::remove_dir_all(&dir).unwrap();
}
