//! Everything around the audio thread: which device we are on, live settings,
//! and who processes when two instances of the engine sit on the same device.
use oxyvibe_core::dsp::{Plan, Processor};
use oxyvibe_core::link::{self, Link, Status};
use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

const POLL: Duration = Duration::from_millis(15);
/// With no settings file, only look for it from time to time.
const RETRY_EVERY: u32 = 40;
const LOG_LIMIT: u64 = 256 * 1024;

/// Never called from the audio thread.
pub fn log(msg: &str) {
    use std::io::Write;
    let path = link::default_dir().join("engine.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "{t} {msg}");
    }
}

/// Where Windows inserts this instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// After everything is mixed: covers all sound of the device.
    Endpoint,
    /// Per processing mode: only used on devices that skip `Endpoint`.
    Mode,
}

/// Shared by all instances on one output device.
#[derive(Default)]
struct Device {
    endpoint_instances: AtomicU32,
    running: AtomicU32,
    frames: AtomicU64,
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic would kill the Windows audio process: ignore poisoning.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn device(id: &str) -> Arc<Device> {
    static DEVICES: OnceLock<Mutex<HashMap<String, Arc<Device>>>> = OnceLock::new();
    guard(DEVICES.get_or_init(Default::default)).entry(id.to_owned()).or_default().clone()
}

/// Hands the newest plan to the audio thread without locks (triple buffer).
struct Mailbox {
    cells: [UnsafeCell<Plan>; 3],
    middle: AtomicU8,
}
const FRESH: u8 = 4;
unsafe impl Sync for Mailbox {}

impl Mailbox {
    fn new() -> Self {
        Self { cells: [Plan::BYPASS; 3].map(UnsafeCell::new), middle: AtomicU8::new(1) }
    }
    /// Writer side: `back` starts at 0 and belongs to the worker.
    fn put(&self, back: &mut u8, plan: Plan) {
        unsafe { *self.cells[*back as usize].get() = plan };
        *back = self.middle.swap(*back | FRESH, AcqRel) & 3;
    }
    /// Reader side: `front` starts at 2 and belongs to the audio thread.
    fn take(&self, front: &mut u8) -> Option<Plan> {
        if self.middle.load(Relaxed) & FRESH == 0 {
            return None;
        }
        *front = self.middle.swap(*front, AcqRel) & 3;
        Some(unsafe { *self.cells[*front as usize].get() })
    }
}

struct Common {
    device: Arc<Device>,
    mailbox: Mailbox,
    stop: AtomicBool,
}

/// One locked (playing) instance.
pub struct Session {
    common: Arc<Common>,
    processor: Processor,
    front: u8,
    position: Position,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start(endpoint: Option<&str>, position: Position, channels: usize, rate: f64) -> Box<Self> {
        let id = endpoint.unwrap_or_default().to_ascii_lowercase();
        let device = device(&id);
        if position == Position::Endpoint {
            device.endpoint_instances.fetch_add(1, AcqRel);
        }
        device.running.fetch_add(1, AcqRel);
        let common = Arc::new(Common { device, mailbox: Mailbox::new(), stop: AtomicBool::new(false) });
        let path = link::file_for(&link::default_dir(), &id);
        let mut live = Live { path, link: None, seen: None, tick: 0, position, rate, channels };
        // Start directly with the right sound rather than fading into it.
        let first = live.poll(&common).unwrap_or(Plan::BYPASS);
        let shared = common.clone();
        let worker = std::thread::Builder::new()
            .name("oxyvibe-settings".into())
            .spawn(move || {
                let mut back = 0;
                while !shared.stop.load(Acquire) {
                    if let Some(plan) = live.poll(&shared) {
                        shared.mailbox.put(&mut back, plan);
                    }
                    std::thread::park_timeout(POLL);
                }
                live.report(&shared, shared.device.running.load(Acquire).saturating_sub(1));
            })
            .ok();
        log(&format!("start {id} {position:?} {channels} ch {rate} Hz, {} filters", first.count));
        Box::new(Self {
            common,
            processor: Processor::new(channels, rate, first),
            front: 2,
            position,
            worker,
        })
    }

    /// Audio thread. See `Processor::process` for the pointer rules.
    ///
    /// # Safety
    /// Same as `Processor::process`.
    pub unsafe fn process(&mut self, src: *const f32, dst: *mut f32, frames: usize) -> f32 {
        if let Some(plan) = self.common.mailbox.take(&mut self.front) {
            self.processor.set_plan(plan);
        }
        self.common.device.frames.fetch_add(frames as u64, Relaxed);
        self.processor.process(src, dst, frames)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.common.stop.store(true, Release);
        if let Some(w) = self.worker.take() {
            w.thread().unpark();
            let _ = w.join();
        }
        if self.position == Position::Endpoint {
            self.common.device.endpoint_instances.fetch_sub(1, AcqRel);
        }
        self.common.device.running.fetch_sub(1, AcqRel);
        log(&format!("stop {:?}", self.position));
    }
}

/// Follows the settings file, in the worker thread.
struct Live {
    path: Option<std::path::PathBuf>,
    link: Option<Link>,
    seen: Option<(u32, bool)>,
    tick: u32,
    position: Position,
    rate: f64,
    channels: usize,
}

impl Live {
    /// Returns a plan when something changed.
    fn poll(&mut self, common: &Common) -> Option<Plan> {
        if self.link.is_none() && self.tick % RETRY_EVERY == 0 {
            self.link = self.path.as_ref().and_then(|p| Link::open(p).ok());
        }
        self.tick = self.tick.wrapping_add(1);
        self.report(common, common.device.running.load(Acquire));
        let link = self.link.as_ref()?;
        // Never apply the equalizer twice on the same sound.
        let standby =
            self.position == Position::Mode && common.device.endpoint_instances.load(Acquire) > 0;
        if self.seen == Some((link.revision(), standby)) {
            return None;
        }
        let (revision, settings) = link.read()?;
        self.seen = Some((revision, standby));
        Some(if standby { Plan::BYPASS } else { Plan::new(&settings, self.rate) })
    }

    fn report(&self, common: &Common, running: u32) {
        if let Some(l) = &self.link {
            l.set_status(Status {
                frames: common.device.frames.load(Relaxed),
                rate: self.rate as u32,
                channels: self.channels as u32,
                running,
            });
        }
    }
}