//! Live link between the app and the engine: one small memory-mapped file per
//! output device. The app writes the settings, the engine writes its status.
//! The file stays on disk, so the engine keeps the last settings after a reboot
//! and when the app is closed.
use crate::settings::{Band, EngineSettings, FilterKind, Sound, MAX_BANDS};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering::*};

const MAGIC: u32 = 0x4256_584F; // "OXVB"
const VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawBand {
    on: u32,
    kind: u32,
    freq: f64,
    gain_db: f64,
    q: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawSettings {
    enabled: u32,
    protection: u32,
    count: u32,
    _pad: u32,
    balance: f64,
    preamp_db: f64,
    bass_boost: f64,
    simple_db: [f64; 3],
    bands: [RawBand; MAX_BANDS],
}

#[repr(C)]
struct Shared {
    magic: AtomicU32,
    version: AtomicU32,
    /// Odd while the app is writing.
    seq: AtomicU32,
    _pad: AtomicU32,
    settings: std::cell::UnsafeCell<RawSettings>,
    // Written by the engine:
    frames: AtomicU64,
    rate: AtomicU32,
    channels: AtomicU32,
    /// Number of streams being processed.
    running: AtomicU32,
    _pad2: AtomicU32,
}

pub const FILE_SIZE: u64 = std::mem::size_of::<Shared>() as u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub frames: u64,
    pub rate: u32,
    pub channels: u32,
    pub running: u32,
}

/// `C:\ProgramData\OxyVibe\engine`
pub fn default_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    PathBuf::from(base).join("OxyVibe").join("engine")
}

/// Accepts only a plain GUID, so that a device name can never leave the folder.
pub fn file_for(dir: &Path, endpoint: &str) -> Option<PathBuf> {
    let id = endpoint.trim_matches(['{', '}']).to_ascii_lowercase();
    let ok = id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    ok.then(|| dir.join(format!("{id}.oxv")))
}

pub struct Link {
    map: *mut Shared,
    _file: std::fs::File,
}

// The mapping lives as long as the Link, and shared fields are atomics or
// protected by the sequence counter.
unsafe impl Send for Link {}
unsafe impl Sync for Link {}

impl Link {
    /// Opens an existing file, as the engine does.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        if file.metadata()?.len() < FILE_SIZE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "file too short"));
        }
        let link = Self::map(file)?;
        let s = link.shared();
        if s.magic.load(Acquire) != MAGIC || s.version.load(Acquire) != VERSION {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown format"));
        }
        Ok(link)
    }

    /// Opens the file, creating it with neutral settings if needed.
    pub fn create(path: &Path) -> io::Result<Self> {
        if let Ok(link) = Self::open(path) {
            return Ok(link);
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.set_len(FILE_SIZE)?;
        let link = Self::map(file)?;
        let s = link.shared();
        s.seq.store(0, Release);
        s.running.store(0, Release);
        link.write(&EngineSettings::default());
        s.version.store(VERSION, Release);
        s.magic.store(MAGIC, Release);
        Ok(link)
    }

    fn map(file: std::fs::File) -> io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Memory::*;
        unsafe {
            let h = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READWRITE, 0, FILE_SIZE as u32, None)
                .map_err(io::Error::from)?;
            let view = MapViewOfFile(h, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, FILE_SIZE as usize);
            let _ = CloseHandle(h);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { map: view.Value as *mut Shared, _file: file })
        }
    }

    fn shared(&self) -> &Shared {
        unsafe { &*self.map }
    }

    /// Changes each time settings are written; cheap to poll.
    pub fn revision(&self) -> u32 {
        self.shared().seq.load(Acquire)
    }

    /// Only the app writes settings, from one thread.
    pub fn write(&self, settings: &EngineSettings) {
        let e = settings.clone().sanitized();
        let empty = RawBand { on: 0, kind: 0, freq: 1000.0, gain_db: 0.0, q: 1.0 };
        let mut raw = RawSettings {
            enabled: e.enabled as u32,
            protection: e.protection as u32,
            count: e.sound.bands.len() as u32,
            _pad: 0,
            balance: e.balance,
            preamp_db: e.sound.preamp_db,
            bass_boost: e.sound.bass_boost,
            simple_db: e.sound.simple_db,
            bands: [empty; MAX_BANDS],
        };
        for (r, b) in raw.bands.iter_mut().zip(&e.sound.bands) {
            *r = RawBand { on: b.on as u32, kind: b.kind.index(), freq: b.freq, gain_db: b.gain_db, q: b.q };
        }
        let s = self.shared();
        // `| 1` also repairs a file left mid-write by a crash.
        let odd = s.seq.load(Relaxed) | 1;
        s.seq.store(odd, Relaxed);
        fence(Release);
        unsafe { s.settings.get().write_volatile(raw) };
        s.seq.store(odd.wrapping_add(1), Release);
    }

    /// `None` if the app is writing right now: try again a little later.
    pub fn read(&self) -> Option<(u32, EngineSettings)> {
        let s = self.shared();
        let before = s.seq.load(Acquire);
        if before & 1 == 1 {
            return None;
        }
        let raw = unsafe { s.settings.get().read_volatile() };
        fence(Acquire);
        if s.seq.load(Relaxed) != before {
            return None;
        }
        let bands = raw.bands[..(raw.count as usize).min(MAX_BANDS)]
            .iter()
            .map(|b| Band {
                on: b.on != 0,
                kind: FilterKind::from_index(b.kind).unwrap_or_default(),
                freq: b.freq,
                gain_db: b.gain_db,
                q: b.q,
            })
            .collect();
        let settings = EngineSettings {
            enabled: raw.enabled != 0,
            protection: raw.protection != 0,
            balance: raw.balance,
            sound: Sound {
                preamp_db: raw.preamp_db,
                simple_db: raw.simple_db,
                bands,
                bass_boost: raw.bass_boost,
            },
        };
        Some((before, settings.sanitized()))
    }

    pub fn status(&self) -> Status {
        let s = self.shared();
        Status {
            frames: s.frames.load(Relaxed),
            rate: s.rate.load(Relaxed),
            channels: s.channels.load(Relaxed),
            running: s.running.load(Relaxed),
        }
    }

    /// Written by the engine only, outside its audio thread.
    pub fn set_status(&self, st: Status) {
        let s = self.shared();
        s.frames.store(st.frames, Relaxed);
        s.rate.store(st.rate, Relaxed);
        s.channels.store(st.channels, Relaxed);
        s.running.store(st.running, Relaxed);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        use windows::Win32::System::Memory::*;
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.map as *mut _ });
        }
    }
}
