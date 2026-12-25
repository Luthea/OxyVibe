//! Preset library: one small readable file per preset, built-in presets,
//! sharing, and import of headphone corrections (AutoEq / Equalizer APO text).
use crate::dsp::{active_bands, simple_bands, Biquad};
use crate::settings::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "oxyvibe";
const FORMAT: &str = "oxyvibe-presets";
const VERSION: u32 = 1;
/// A preset file is about 1 KB. Shared files are not trusted.
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_NAME: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Built-in: `builtin-...`. Otherwise the file name, which never changes.
    pub id: String,
    pub name: String,
    pub sound: Sound,
    pub builtin: bool,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    sound: Sound,
}
/// Same format for one preset and for a group.
#[derive(Serialize, Deserialize)]
struct Bundle {
    format: String,
    version: u32,
    presets: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    Unreadable,
    /// Not a preset, or damaged.
    Unknown,
    /// Made by a newer OxyVibe.
    TooRecent,
    /// AutoEq's "GraphicEQ" files: the "ParametricEQ" one is needed.
    GraphicEq,
    TooManyBands,
}

fn clean_name(name: &str) -> String {
    let s: String = name.chars().filter(|c| !c.is_control()).collect();
    s.trim().chars().take(MAX_NAME).collect::<String>().trim_end().to_owned()
}

fn encode<'a>(presets: impl Iterator<Item = (&'a str, &'a Sound)>) -> io::Result<Vec<u8>> {
    let presets = presets.map(|(n, s)| Entry { name: n.to_owned(), sound: s.clone() }).collect();
    let bundle = Bundle { format: FORMAT.into(), version: VERSION, presets };
    serde_json::to_vec_pretty(&bundle).map_err(io::Error::from)
}

/// The old file stays intact until the new one is complete.
fn write_whole(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, data)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

pub fn export<'a>(path: &Path, presets: impl Iterator<Item = &'a Preset>) -> io::Result<()> {
    write_whole(path, &encode(presets.map(|p| (p.name.as_str(), &p.sound)))?)
}

/// Reads a shared file of any supported kind.
pub fn import(path: &Path) -> Result<Vec<(String, Sound)>, ImportError> {
    let size = std::fs::metadata(path).map_err(|_| ImportError::Unreadable)?.len();
    if size > MAX_FILE {
        return Err(ImportError::Unknown);
    }
    let data = std::fs::read(path).map_err(|_| ImportError::Unreadable)?;
    let text = String::from_utf8_lossy(&data);
    let text = text.trim_start_matches('\u{feff}');
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if text.trim_start().starts_with('{') {
        return decode(text, &stem);
    }
    // "Sony WH-1000XM4 ParametricEQ.txt" is about the "Sony WH-1000XM4".
    let name = clean_name(stem.trim_end_matches("ParametricEQ").trim_end_matches("FixedBandEQ"));
    let sound = parse_equalizer_text(text)?;
    Ok(vec![(if name.is_empty() { "AutoEq".into() } else { name }, sound)])
}

fn decode(text: &str, fallback: &str) -> Result<Vec<(String, Sound)>, ImportError> {
    let b: Bundle = serde_json::from_str(text).map_err(|_| ImportError::Unknown)?;
    if b.format != FORMAT || b.presets.is_empty() {
        return Err(ImportError::Unknown);
    }
    if b.version > VERSION {
        return Err(ImportError::TooRecent);
    }
    Ok(b.presets
        .into_iter()
        .map(|e| {
            let name = clean_name(&e.name);
            (if name.is_empty() { clean_name(fallback) } else { name }, e.sound.sanitized())
        })
        .collect())
}

/// `Preamp: -6.2 dB` and `Filter 1: ON PK Fc 105 Hz Gain -2.3 dB Q 0.70` lines.
pub fn parse_equalizer_text(text: &str) -> Result<Sound, ImportError> {
    let mut sound = Sound { bands: vec![], ..Default::default() };
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        let Some((head, rest)) = line.split_once(':') else { continue };
        let head = head.trim().to_ascii_lowercase();
        let words: Vec<&str> = rest.split_whitespace().collect();
        let after = |key: &str| {
            let i = words.iter().position(|w| w.eq_ignore_ascii_case(key))?;
            words.get(i + 1)?.parse::<f64>().ok().filter(|v| v.is_finite())
        };
        if head == "graphiceq" {
            return Err(ImportError::GraphicEq);
        } else if head == "preamp" {
            let v = words.first().and_then(|w| w.parse::<f64>().ok()).ok_or(ImportError::Unknown)?;
            sound.preamp_db += v;
            found = true;
        } else if head.starts_with("filter") {
            let on = match words.first().map(|w| w.to_ascii_uppercase()).as_deref() {
                Some("ON") => true,
                Some("OFF") => false,
                _ => continue,
            };
            let kind = match words.get(1).map(|w| w.to_ascii_uppercase()).as_deref() {
                Some("PK" | "PEQ" | "MODAL") => FilterKind::Peak,
                Some("LS" | "LSC" | "LSQ") => FilterKind::LowShelf,
                Some("HS" | "HSC" | "HSQ") => FilterKind::HighShelf,
                Some("HP" | "HPQ") => FilterKind::HighPass,
                Some("LP" | "LPQ") => FilterKind::LowPass,
                // Unused slots in exported files.
                Some("NONE") | None => continue,
                // Never drop a filter silently: the correction would be wrong.
                _ if !on => continue,
                _ => return Err(ImportError::Unknown),
            };
            let freq = after("Fc").ok_or(ImportError::Unknown)?;
            let octaves = after("Oct").map(|o| 1.0 / (2.0 * (std::f64::consts::LN_2 / 2.0 * o).sinh()));
            let q = after("Q").or(octaves).unwrap_or(std::f64::consts::FRAC_1_SQRT_2);
            sound.bands.push(Band { on, kind, freq, gain_db: after("Gain").unwrap_or(0.0), q });
            found = true;
        }
    }
    if !found {
        return Err(ImportError::Unknown);
    }
    if sound.bands.len() > MAX_BANDS {
        return Err(ImportError::TooManyBands);
    }
    Ok(sound.sanitized())
}

/// True when both give the same result, whatever way they are written down:
/// a simple control and the equivalent band are the same sound.
pub fn same_sound(a: &Sound, b: &Sound) -> bool {
    let list = |s: &Sound| {
        let mut v: Vec<[f64; 4]> = active_bands(&Sound { bass_boost: 0.0, ..s.clone() })
            .filter(|b| Biquad::new(b, 48_000.0).is_some())
            .map(|b| {
                let pass = matches!(b.kind, FilterKind::HighPass | FilterKind::LowPass);
                [b.kind.index() as f64, b.freq, b.q, if pass { 0.0 } else { b.gain_db }]
            })
            .collect();
        v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
    let (x, y) = (list(a), list(b));
    near(a.preamp_db, b.preamp_db)
        && near(a.bass_boost, b.bass_boost)
        && x.len() == y.len()
        && x.iter().flatten().zip(y.iter().flatten()).all(|(p, q)| near(*p, *q))
}

/// Turns the three simple controls into normal bands (advanced mode).
/// The sound does not change. Without enough room, nothing is converted.
pub fn unfold_simple(sound: &Sound) -> Sound {
    let new: Vec<Band> = simple_bands(sound.simple_db).into_iter().filter(|b| b.gain_db != 0.0).collect();
    let mut s = sound.clone();
    while s.bands.len() + new.len() > MAX_BANDS {
        let idle = |b: &Band| {
            !matches!(b.kind, FilterKind::HighPass | FilterKind::LowPass) && b.gain_db == 0.0
        };
        let Some(i) = s.bands.iter().rposition(idle) else { return sound.clone() };
        s.bands.remove(i);
    }
    s.bands.extend(new);
    s.bands.sort_by(|a, b| a.freq.total_cmp(&b.freq));
    s.simple_db = [0.0; 3];
    s
}

/// (id, French, English, sound)
pub fn builtins(french: bool) -> Vec<Preset> {
    let ten = |g: [f64; 10]| {
        let mut s = Sound::default();
        s.bands.iter_mut().zip(g).for_each(|(b, g)| b.gain_db = g);
        s
    };
    let pass = |mut s: Sound, freq: f64| {
        s.bands.insert(0, Band { kind: FilterKind::HighPass, freq, q: 0.71, ..Default::default() });
        s
    };
    //                         31   62   125   250   500    1k   2k   4k   8k   16k
    let list = [
        ("neutral", "Neutre", "Neutral", ten([0.0; 10])),
        ("bass", "Basses profondes", "Deep bass", ten([5.0, 5.5, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])),
        ("electro", "Électro", "Electro", ten([4.5, 5.0, 2.5, 0.0, -1.5, -1.0, 0.5, 2.0, 3.5, 4.0])),
        ("hiphop", "Hip-hop", "Hip-hop", ten([4.0, 5.0, 3.0, 1.0, -1.0, -0.5, 1.0, 1.5, 2.0, 2.0])),
        ("rock", "Rock", "Rock", ten([3.0, 3.5, 2.0, 0.0, -1.5, -0.5, 1.5, 3.0, 3.0, 2.5])),
        ("pop", "Pop", "Pop", ten([1.0, 2.0, 1.5, 0.0, 0.5, 1.5, 2.0, 2.0, 2.0, 2.0])),
        ("acoustic", "Acoustique", "Acoustic", ten([0.0, 1.5, 2.0, 1.0, 0.0, 0.5, 1.5, 2.0, 1.5, 2.0])),
        ("classical", "Classique", "Classical", ten([1.0, 1.5, 1.0, 0.0, 0.0, -0.5, -0.5, 1.0, 2.0, 2.5])),
        ("voice", "Voix et podcasts", "Voice and podcasts", pass(ten([0.0, 0.0, -2.0, -1.5, 0.0, 1.5, 3.5, 3.0, 0.5, -1.0]), 80.0)),
        ("movie", "Films", "Movies", ten([4.0, 3.5, 1.5, 0.0, -0.5, 1.0, 2.5, 2.0, 1.5, 1.0])),
        ("steps", "Jeux : bruits de pas", "Games: footsteps", ten([-5.0, -4.0, -1.5, 1.0, 0.5, 0.5, 3.0, 5.0, 3.0, 0.0])),
    ];
    list.into_iter()
        .map(|(id, fr, en, sound)| Preset {
            id: format!("builtin-{id}"),
            name: (if french { fr } else { en }).to_owned(),
            sound,
            builtin: true,
        })
        .collect()
}

/// `%APPDATA%\OxyVibe`
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("OXYVIBE_DATA").map(PathBuf::from);
    base.unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("OxyVibe"))
}

/// The user's own presets, shared by all devices.
pub struct Library {
    dir: PathBuf,
}

impl Library {
    pub fn new(data: &Path) -> Self {
        Self { dir: data.join("presets") }
    }

    /// Damaged files are skipped, never deleted.
    pub fn load(&self) -> Vec<Preset> {
        let mut out: Vec<Preset> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)))
            .filter_map(|p| {
                let id = p.file_stem()?.to_str()?.to_owned();
                let (name, sound) = import(&p).ok()?.into_iter().next()?;
                Some(Preset { id, name, sound, builtin: false })
            })
            .collect();
        out.sort_by_key(|p| p.name.to_lowercase());
        out
    }

    fn path(&self, id: &str) -> io::Result<PathBuf> {
        let plain = !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || c == '-');
        if !plain || id.starts_with("builtin-") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(self.dir.join(format!("{id}.{EXTENSION}")))
    }

    /// Adds a preset and returns it, with a name nobody else has.
    pub fn add(&self, name: &str, sound: &Sound, taken: &[Preset]) -> io::Result<Preset> {
        let name = free_name(name, taken);
        let slug: String = name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .take(40)
            .collect();
        // The prefix also avoids names reserved by Windows (con, nul...).
        let slug = format!("p-{}", slug.trim_matches('-'));
        std::fs::create_dir_all(&self.dir)?;
        let id = (1..)
            .map(|n| if n == 1 { slug.clone() } else { format!("{slug}-{n}") })
            .find(|id| self.path(id).is_ok_and(|p| !p.exists()))
            .unwrap_or(slug);
        self.replace(&id, &name, sound)?;
        Ok(Preset { id, name, sound: sound.clone(), builtin: false })
    }

    /// Saves over an existing preset (new sound, new name, or both).
    pub fn replace(&self, id: &str, name: &str, sound: &Sound) -> io::Result<()> {
        write_whole(&self.path(id)?, &encode(std::iter::once((name, sound)))?)
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        std::fs::remove_file(self.path(id)?)
    }
}

/// "Rock", then "Rock (2)"...
pub fn free_name(name: &str, taken: &[Preset]) -> String {
    let name = clean_name(name);
    let used = |n: &str| taken.iter().any(|p| p.name.to_lowercase() == n.to_lowercase());
    if !used(&name) {
        return name;
    }
    let base: String = name.chars().take(MAX_NAME - 6).collect();
    (2..).map(|n| format!("{} ({n})", base.trim_end())).find(|n| !used(n)).unwrap_or(name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlStyle {
    #[default]
    Sliders,
    Knobs,
    Curve,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// Nightclub.
    #[default]
    Club,
    Sober,
    Studio,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// Same as Windows.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectrumKind {
    #[default]
    Bars,
    Wave,
    /// Older versions only: now a separate switch.
    Halo,
    Off,
}

/// What shows through the window, in the styles that allow it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backdrop {
    /// Mica: the wallpaper set in Windows. Cheapest.
    #[default]
    Wallpaper,
    /// Whatever is really behind, animated wallpapers included.
    Live,
    Solid,
}

/// When to spend less on animation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Saver {
    /// On battery, or when Windows saves energy.
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// Same as Windows.
    #[default]
    Auto,
    French,
    English,
}

/// What a global shortcut can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Power,
    Compare,
    Next,
    Previous,
    Open,
}

impl Action {
    pub const ALL: [Self; 5] = [Self::Power, Self::Compare, Self::Next, Self::Previous, Self::Open];
}

/// Codes of Windows: Alt 1, Ctrl 2, Shift 4, Windows 8, and the virtual key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub modifiers: u8,
    pub key: u16,
}

/// Transparency of the live backdrop, in percent, when nothing was chosen.
pub const CLEARNESS: f32 = 28.0;

/// The same for the picture or video behind the window.
pub const WALL_CLEARNESS: f32 = 65.0;

/// Every list shows them this way: favourites, then the user's own, then the rest.
pub fn ordered<'a>(own: &'a [Preset], builtins: &'a [Preset], favorites: &BTreeSet<String>) -> Vec<&'a Preset> {
    let mut all: Vec<_> = own.iter().chain(builtins).collect();
    all.sort_by_key(|p| !favorites.contains(&p.id));
    all
}

/// What the app remembers between two launches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// Active preset of each device, kept while it is unplugged.
    pub active: BTreeMap<String, String>,
    /// Presets kept at the top of the list.
    pub favorites: BTreeSet<String>,
    pub language: Language,
    /// Picture or video behind the window. The file stays where it is.
    pub wallpaper: Option<PathBuf>,
    pub wall_clearness: f32,
    pub advanced: bool,
    pub controls: ControlStyle,
    pub style: Style,
    pub colors: ColorMode,
    /// Accent chosen by the user, in degrees; the style's own otherwise.
    pub hue: Option<f32>,
    pub spectrum: SpectrumKind,
    /// Glow around the panel that follows the bass, with any spectrum.
    pub halo: bool,
    pub backdrop: Backdrop,
    /// Reduced animations, without flashes.
    pub calm: bool,
    pub sidebar_hidden: bool,
    /// Live backdrop: 0 is solid, 100 leaves only the controls.
    pub clearness: f32,
    pub blur: bool,
    /// Stays near the clock when the window is closed.
    pub tray: bool,
    /// The icon opens the small panel, not the window.
    pub mini: bool,
    /// Where the small panel was moved, in logical pixels.
    pub mini_at: Option<[f32; 2]>,
    /// It stays open, above the other windows.
    pub mini_pinned: bool,
    pub saver: Saver,
    /// Ask GitHub for new versions.
    pub updates: bool,
    /// None by default: they could get in the way of other programs.
    pub shortcuts: BTreeMap<Action, Shortcut>,
    pub asked_startup: bool,
    pub told_tray: bool,
    /// Outputs already seen, to notice the new ones.
    pub known: BTreeSet<String>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            active: BTreeMap::new(),
            favorites: BTreeSet::new(),
            language: Language::default(),
            wallpaper: None,
            wall_clearness: WALL_CLEARNESS,
            advanced: false,
            controls: ControlStyle::default(),
            style: Style::default(),
            colors: ColorMode::default(),
            hue: None,
            spectrum: SpectrumKind::default(),
            halo: false,
            backdrop: Backdrop::default(),
            calm: false,
            sidebar_hidden: false,
            clearness: CLEARNESS,
            blur: true,
            tray: true,
            mini: true,
            mini_at: None,
            mini_pinned: false,
            saver: Saver::default(),
            updates: true,
            shortcuts: BTreeMap::new(),
            asked_startup: false,
            told_tray: false,
            known: BTreeSet::new(),
        }
    }
}

impl Memory {
    pub fn load(data: &Path) -> Self {
        let text = std::fs::read(data.join("app.json")).unwrap_or_default();
        let mut m: Self = serde_json::from_slice(&text).unwrap_or_default();
        if m.spectrum == SpectrumKind::Halo {
            (m.spectrum, m.halo) = (SpectrumKind::Wave, true);
        }
        m
    }
    pub fn save(&self, data: &Path) -> io::Result<()> {
        std::fs::create_dir_all(data)?;
        write_whole(&data.join("app.json"), &serde_json::to_vec_pretty(self)?)
    }
}
