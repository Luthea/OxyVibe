//! Listens to what an output plays, only to draw the spectrum. Nothing is kept.
//! The stream is opened only while there is sound: an open one could keep the
//! computer awake.
use oxyvibe_core::spectrum::{Analyzer, Levels, BARS};
use futures::channel::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::{park_timeout, sleep, Thread};
use std::time::{Duration, Instant};
use windows::core::{Result, HSTRING};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

const QUIET: f32 = 1e-4;

#[derive(Default)]
struct Shared {
    /// Output to listen to, as in the registry.
    wanted: Option<String>,
    /// Time between two analyses.
    pace: Duration,
    over: bool,
    /// `None` when there is no sound.
    levels: Option<Levels>,
}

pub struct Capture {
    shared: Arc<Mutex<Shared>>,
    thread: Option<Thread>,
}

fn lock(s: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Capture {
    /// resh receives a sign after each analysis: the picture follows at once.
    pub fn new(fresh: Sender<()>) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let theirs = shared.clone();
        let thread = std::thread::Builder::new().name("spectrum".into()).spawn(move || run(&theirs, fresh));
        Self { shared, thread: thread.ok().map(|t| t.thread().clone()) }
    }

    /// `None` stops listening.
    pub fn listen(&self, guid: Option<&str>, pace: Duration) {
        let mut s = lock(&self.shared);
        s.pace = pace;
        if s.wanted.as_deref() != guid {
            s.wanted = guid.map(str::to_owned);
            s.levels = None;
            if let Some(t) = &self.thread {
                t.unpark();
            }
        }
    }

    pub fn levels(&self) -> Option<Levels> {
        lock(&self.shared).levels
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.listen(None, Duration::ZERO);
        lock(&self.shared).over = true;
        if let Some(t) = &self.thread {
            t.unpark();
        }
    }
}

fn run(shared: &Mutex<Shared>, mut fresh: Sender<()>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    loop {
        if lock(shared).over {
            return;
        }
        let wanted = lock(shared).wanted.clone();
        match wanted {
            None => park_timeout(Duration::from_secs(60)),
            Some(guid) => {
                let same = || lock(shared).wanted.as_deref() == Some(&guid);
                let failed = listen(&guid, shared, &same, &mut fresh).is_err();
                let mut s = lock(shared);
                if s.wanted.as_deref() == Some(&guid) {
                    s.levels = None;
                }
                drop(s);
                // Unplugged, format changed, sound service restarted...
                if failed {
                    sleep(Duration::from_secs(1));
                }
            }
        }
    }
}

/// Returns after a while without sound, or when another output is wanted.
fn listen(guid: &str, shared: &Mutex<Shared>, same: &dyn Fn() -> bool, fresh: &mut Sender<()>) -> Result<()> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDevice(&HSTRING::from(format!("{{0.0.0.00000000}}.{guid}")))?;
        let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None)?;
        while meter.GetPeakValue()? < QUIET {
            if !same() {
                return Ok(());
            }
            park_timeout(Duration::from_millis(250));
        }

        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let (tag, bits, channels, rate) =
            ((*format).wFormatTag, (*format).wBitsPerSample, (*format).nChannels as usize, (*format).nSamplesPerSec);
        // 3 is "float", directly or inside the extended description.
        let float = bits == 32
            && (tag == 3 || tag == 0xFFFE && (*(format as *const WAVEFORMATEXTENSIBLE)).SubFormat.data1 == 3);
        let opened = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None);
        CoTaskMemFree(Some(format as *const _));
        opened?;
        if !float || channels == 0 {
            return Err(AUDCLNT_E_UNSUPPORTED_FORMAT.into());
        }
        let reader: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let result = read(&reader, channels, rate as f32, shared, same, fresh);
        let _ = client.Stop();
        result
    }
}

unsafe fn read(reader: &IAudioCaptureClient, channels: usize, rate: f32, shared: &Mutex<Shared>, same: &dyn Fn() -> bool, fresh: &mut Sender<()>) -> Result<()> {
    let mut analyzer = Analyzer::new(rate);
    let mut heard = Instant::now();
    while same() && heard.elapsed() < Duration::from_secs(3) {
        // The buffer holds 200 ms.
        let pace = lock(shared).pace;
        sleep(pace.clamp(Duration::from_millis(20), Duration::from_millis(100)));
        while reader.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                (0..frames).for_each(|_| analyzer.push(0.0));
            } else {
                let samples = std::slice::from_raw_parts(data as *const f32, frames as usize * channels);
                for frame in samples.chunks_exact(channels) {
                    // Front left and right: enough for a picture.
                    let used = &frame[..channels.min(2)];
                    let v = used.iter().sum::<f32>() / used.len() as f32;
                    if v.abs() > QUIET {
                        heard = Instant::now();
                    }
                    analyzer.push(v);
                }
            }
            reader.ReleaseBuffer(frames)?;
        }
        // Without any player, Windows sends nothing at all.
        let levels = if heard.elapsed() < Duration::from_millis(250) { analyzer.levels() } else { [0.0; BARS] };
        let mut s = lock(shared);
        if s.levels.is_some() || heard.elapsed() < Duration::from_secs(1) {
            s.levels = Some(levels);
        }
        drop(s);
        // Full: the last sign was not even seen yet.
        let _ = fresh.try_send(());
    }
    Ok(())
}
