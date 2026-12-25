//! Added for OxyVibe. The original asks every window to redraw at each vsync,
//! for ever, which keeps the processor and the compositor awake. Here the loop
//! runs at full speed only after an input, runs once when a frame is asked for,
//! and otherwise looks five times a second.
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const BUSY: Duration = Duration::from_millis(700);
const IDLE: Duration = Duration::from_millis(200);

struct Pace {
    wanted: bool,
    busy_until: Option<Instant>,
}

static PACE: Mutex<Pace> = Mutex::new(Pace { wanted: false, busy_until: None });
static WAKE: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Pace> {
    PACE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draw what changed at the next vsync.
pub fn request_frame() {
    lock().wanted = true;
    WAKE.notify_all();
}

/// Mouse, keyboard, size, activation: answer without delay for a moment.
pub(crate) fn note_message(message: u32) {
    let input = matches!(message, 0x05 | 0x06 | 0x18 | 0x1A | 0x47 | 0xA0..=0xAD | 0x100..=0x10F | 0x200..=0x20E | 0x238..=0x257 | 0x2A0..=0x2A3 | 0x2E0 | 0x31A);
    if input {
        let mut p = lock();
        let now = Instant::now();
        let was_idle = p.busy_until.is_none_or(|t| t <= now);
        p.busy_until = Some(now + BUSY);
        drop(p);
        if was_idle {
            WAKE.notify_all();
        }
    }
}

pub(crate) fn wait_for_work() {
    let mut p = lock();
    if p.busy_until.is_some_and(|t| t > Instant::now()) {
        p.wanted = false;
        return;
    }
    if !p.wanted {
        p = WAKE.wait_timeout(p, IDLE).unwrap_or_else(|e| e.into_inner()).0;
    }
    p.wanted = false;
}