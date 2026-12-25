//! Picture, GIF or video behind the interface.
//!
//! It has its own layer in the window, under the one of the interface: a video
//! goes from the graphics card's decoder to the screen without redrawing
//! anything else. One thread reads the file, and sleeps when nobody looks.
use futures::channel::mpsc::Sender;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{s, w, Interface, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_numerics::Matrix3x2;

/// Longest side kept: more would not be seen, and costs a lot.
const STILL: u32 = 2560;
const MOVING: u32 = 1920;
/// 30 pictures a second at most, with some tolerance.
const PACE: Duration = Duration::from_millis(31);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    Missing,
    /// Unknown kind, damaged, or no decoder in this Windows.
    Unreadable,
}

pub enum Event {
    /// The first picture is ready.
    Ready(Pictures),
    Failed(Problem),
    /// The graphics card was reset: start again.
    Lost,
}

/// Swap chain of one file, and its size.
pub struct Pictures {
    chain: IDXGISwapChain1,
    size: (u32, u32),
    /// Not a still picture.
    moving: bool,
}
// Safety: DXGI and Direct3D 11 objects may be used from any thread; the
// immediate context is protected in `Screen::new`.
unsafe impl Send for Pictures {}

type Res<T> = Result<T, Stop>;
#[derive(Debug)]
enum Stop {
    /// Nobody wants it any more.
    Asked,
    Problem(Problem),
    Lost,
}
impl From<windows::core::Error> for Stop {
    fn from(e: windows::core::Error) -> Self {
        let lost = [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG].contains(&e.code());
        if lost { Self::Lost } else { Self::Problem(Problem::Unreadable) }
    }
}
impl From<image::ImageError> for Stop {
    fn from(_: image::ImageError) -> Self {
        Self::Problem(Problem::Unreadable)
    }
}

// --------------------------------------------------------------- the layer

/// Graphics device and layer of one window. Used by the interface thread.
pub struct Wallpaper {
    device: Device,
    composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    reader: Option<Reader>,
    shown: Option<Pictures>,
    placed: Option<(f32, f32)>,
}

impl Wallpaper {
    pub fn new(window: HWND) -> windows::core::Result<Self> {
        unsafe {
            let device = Device::new()?;
            let composition: IDCompositionDevice = DCompositionCreateDevice(&device.d3d.cast::<IDXGIDevice>()?)?;
            // Not the topmost layer, which belongs to the interface: see
            // vendor/gpui_renderer_d3d11.
            let target = composition.CreateTargetForHwnd(window, false)?;
            let visual = composition.CreateVisual()?;
            target.SetRoot(&visual)?;
            composition.Commit()?;
            Ok(Self { device, composition, _target: target, visual, reader: None, shown: None, placed: None })
        }
    }

    /// Reads another file. The one on screen stays until the new one is ready.
    pub fn open(&mut self, file: PathBuf, tell: Sender<Event>) {
        self.reader = Some(Reader::start(self.device.clone(), file, tell));
    }

    pub fn show(&mut self, p: Pictures) -> windows::core::Result<()> {
        unsafe { self.visual.SetContent(&p.chain)? };
        self.shown = Some(p);
        self.placed = None;
        Ok(())
    }

    /// Fills the window, in its real pixels, and keeps the proportions.
    pub fn fit(&mut self, width: f32, height: f32) {
        let Some(p) = &self.shown else { return };
        if self.placed == Some((width, height)) || width < 1.0 || height < 1.0 {
            return;
        }
        self.placed = Some((width, height));
        let (scale, x, y) = cover((p.size.0 as f32, p.size.1 as f32), (width, height));
        let place = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: x, M32: y };
        unsafe {
            let _ = self.visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR);
            let _ = self.visual.SetTransform2(&place);
            let _ = self.composition.Commit();
        }
    }

    pub fn moving(&self) -> bool {
        self.shown.as_ref().is_some_and(|p| p.moving)
    }

    pub fn play(&self, on: bool) {
        if let Some(r) = &self.reader {
            r.order.set(|o| o.play = on);
        }
    }
}

/// Scale and corner of a picture that covers the whole window.
fn cover(picture: (f32, f32), window: (f32, f32)) -> (f32, f32, f32) {
    let scale = (window.0 / picture.0).max(window.1 / picture.1);
    (scale, (window.0 - picture.0 * scale) / 2.0, (window.1 - picture.1 * scale) / 2.0)
}

#[derive(Clone)]
struct Device {
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    /// This graphics card can decode videos.
    video: bool,
}
// Safety: see `Pictures`.
unsafe impl Send for Device {}

impl Device {
    fn new() -> windows::core::Result<Self> {
        let make = |flags| unsafe {
            let (mut d3d, mut context) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | flags;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, Some(&mut context))?;
            d3d.zip(context).ok_or_else(windows::core::Error::empty)
        };
        let ((d3d, context), video) = match make(D3D11_CREATE_DEVICE_VIDEO_SUPPORT) {
            Ok(v) => (v, true),
            Err(_) => (make(D3D11_CREATE_DEVICE_FLAG(0))?, false),
        };
        unsafe {
            let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        Ok(Self { d3d, context, video })
    }

    fn pictures(&self, size: (u32, u32), format: DXGI_FORMAT) -> windows::core::Result<Pictures> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        unsafe {
            let factory: IDXGIFactory2 = self.d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            Ok(Pictures { chain: factory.CreateSwapChainForComposition(&self.d3d, &desc, None)?, size, moving: false })
        }
    }
}

// -------------------------------------------------------------- the reader

#[derive(Clone, Copy)]
struct Wishes {
    play: bool,
    stop: bool,
}

struct Order {
    wishes: Mutex<Wishes>,
    changed: Condvar,
}

impl Order {
    fn set(&self, f: impl Fn(&mut Wishes)) {
        f(&mut self.wishes.lock().unwrap_or_else(|e| e.into_inner()));
        self.changed.notify_all();
    }

    /// Sleeps until then, and for as long as it is paused. Returns the time
    /// spent paused.
    fn wait(&self, until: Instant) -> Res<Duration> {
        let mut w = self.wishes.lock().unwrap_or_else(|e| e.into_inner());
        let mut paused = Duration::ZERO;
        loop {
            if w.stop {
                return Err(Stop::Asked);
            }
            if !w.play {
                let since = Instant::now();
                w = self.changed.wait(w).unwrap_or_else(|e| e.into_inner());
                paused += since.elapsed();
                continue;
            }
            let left = (until + paused).saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(paused);
            }
            w = self.changed.wait_timeout(w, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

struct Reader {
    order: Arc<Order>,
}

impl Reader {
    fn start(device: Device, file: PathBuf, tell: Sender<Event>) -> Self {
        let order = Arc::new(Order { wishes: Mutex::new(Wishes { play: true, stop: false }), changed: Condvar::new() });
        let mut show = Show { device, order: order.clone(), tell, chain: None, moving: false, clock: Instant::now(), last: None };
        std::thread::spawn(move || {
            let end = match show.read(&file) {
                Ok(()) | Err(Stop::Asked) => return,
                Err(Stop::Lost) => Event::Lost,
                Err(Stop::Problem(p)) => Event::Failed(p),
            };
            let _ = show.tell.try_send(end);
        });
        Self { order }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.order.set(|o| o.stop = true);
    }
}

/// What the reading thread works with.
struct Show {
    device: Device,
    order: Arc<Order>,
    tell: Sender<Event>,
    chain: Option<IDXGISwapChain1>,
    moving: bool,
    /// When the picture of time zero was, or should have been, shown.
    clock: Instant,
    /// Time of the last picture shown.
    last: Option<Duration>,
}

enum Kind {
    Still(DynamicImage),
    Gif,
    WebP,
    Video,
}

impl Show {
    fn read(&mut self, file: &Path) -> Res<()> {
        if !file.is_file() {
            return Err(Stop::Problem(Problem::Missing));
        }
        let kind = kind(file)?;
        self.moving = !matches!(kind, Kind::Still(_));
        match kind {
            Kind::Still(i) => self.picture(Duration::ZERO, &shrink(i.into_rgba8(), STILL)),
            Kind::Gif => self.moving(|| Ok(image::codecs::gif::GifDecoder::new(open(file)?)?.into_frames())),
            Kind::WebP => self.moving(|| Ok(image::codecs::webp::WebPDecoder::new(open(file)?)?.into_frames())),
            Kind::Video => self.video(file),
        }
    }

    /// Waits for the time of a picture. False if it should be skipped.
    fn due(&mut self, at: Duration) -> Res<bool> {
        if self.last.is_some_and(|l| at < l + PACE) {
            return Ok(false);
        }
        // The first one shows even during a pause.
        if self.chain.is_none() {
            self.clock = Instant::now().checked_sub(at).unwrap_or(self.clock);
            self.last = Some(at);
            return Ok(true);
        }
        self.clock += self.order.wait(self.clock + at)?;
        // Late: go on from here rather than run after the lost time.
        let now = Instant::now();
        if now > self.clock + at + Duration::from_millis(150) {
            self.clock = now.checked_sub(at).unwrap_or(now);
        }
        self.last = Some(at);
        Ok(true)
    }

    /// Back to the beginning, `length` after the previous start.
    fn again(&mut self, length: Duration) {
        self.clock += length;
        self.last = None;
    }

    fn draw(&mut self, size: (u32, u32), format: DXGI_FORMAT, fill: impl FnOnce(&ID3D11DeviceContext, &ID3D11Texture2D)) -> Res<()> {
        let first = self.chain.is_none();
        if first {
            self.chain = Some(self.device.pictures(size, format)?.chain);
        }
        let Some(chain) = &self.chain else { return Ok(()) };
        unsafe {
            fill(&self.device.context, &chain.GetBuffer::<ID3D11Texture2D>(0)?);
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        if first {
            let p = Pictures { chain: chain.clone(), size, moving: self.moving };
            let _ = self.tell.try_send(Event::Ready(p));
        }
        Ok(())
    }

    fn picture(&mut self, at: Duration, i: &RgbaImage) -> Res<()> {
        if !self.due(at)? {
            return Ok(());
        }
        let size = i.dimensions();
        self.draw(size, DXGI_FORMAT_R8G8B8A8_UNORM, |context, to| unsafe {
            context.UpdateSubresource(to, 0, None, i.as_ptr() as *const c_void, size.0 * 4, 0);
        })
    }

    /// Pictures are read one by one: a long GIF does not fill the memory.
    fn moving(&mut self, frames: impl Fn() -> Res<image::Frames<'static>>) -> Res<()> {
        loop {
            let (mut at, mut count) = (Duration::ZERO, 0);
            for frame in frames()? {
                let frame = frame?;
                let (n, d) = frame.delay().numer_denom_ms();
                let delay = Duration::from_millis((n / d.max(1)) as u64);
                self.picture(at, &shrink(frame.into_buffer(), MOVING))?;
                // Same habit as browsers: too short means "not set".
                at += if delay < Duration::from_millis(20) { Duration::from_millis(100) } else { delay };
                count += 1;
            }
            match count {
                0 => return Err(Stop::Problem(Problem::Unreadable)),
                1 => return Ok(()),
                _ => self.again(at),
            }
        }
    }

    fn video(&mut self, file: &Path) -> Res<()> {
        let media = Media::get().filter(|_| self.device.video).ok_or(Stop::Problem(Problem::Unreadable))?;
        const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (manager, token) = media.manager()?;
            manager.ResetDevice(&self.device.d3d, token)?;
            let options = media.attributes()?;
            options.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let reader = media.reader(file, &options)?;
            // Without its sound.
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let real = reader.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let size = even(within(((real >> 32) as u32, real as u32), MOVING));
            let wanted = media.kind()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_ARGB32)?;
            wanted.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
            reader.SetCurrentMediaType(VIDEO, None, &wanted)?;

            let mut end = Duration::ZERO;
            loop {
                let (mut flags, mut time, mut sample) = (0, 0i64, None);
                reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err(Stop::Problem(Problem::Unreadable));
                }
                if let Some(sample) = sample {
                    // In tenths of a microsecond.
                    let units = |t: i64| Duration::from_nanos(t.max(0) as u64 * 100);
                    let at = units(time);
                    end = at + units(sample.GetSampleDuration().unwrap_or(333_333));
                    if self.due(at)? {
                        let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
                        let mut texture: Option<ID3D11Texture2D> = None;
                        buffer.GetResource(&ID3D11Texture2D::IID, &mut texture as *mut _ as *mut *mut c_void)?;
                        let (texture, index) = (texture.ok_or(Stop::Problem(Problem::Unreadable))?, buffer.GetSubresourceIndex()?);
                        self.draw(size, DXGI_FORMAT_B8G8R8A8_UNORM, |context, to| {
                            context.CopySubresourceRegion(to, 0, 0, 0, 0, &texture, index, None);
                        })?;
                    }
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    if end.is_zero() {
                        return Err(Stop::Problem(Problem::Unreadable));
                    }
                    self.again(std::mem::take(&mut end));
                    reader.SetCurrentPosition(&GUID::zeroed(), &0i64.into())?;
                }
            }
        }
    }
}

fn open(file: &Path) -> Res<std::io::BufReader<std::fs::File>> {
    std::fs::File::open(file).map(std::io::BufReader::new).map_err(|_| Stop::Problem(Problem::Unreadable))
}

/// By its content: the extension may be wrong.
fn kind(file: &Path) -> Res<Kind> {
    let reader = ImageReader::new(open(file)?).with_guessed_format().map_err(|_| Stop::Problem(Problem::Unreadable))?;
    Ok(match reader.format() {
        None => Kind::Video,
        Some(ImageFormat::Gif) => Kind::Gif,
        Some(ImageFormat::WebP) if image::codecs::webp::WebPDecoder::new(open(file)?)?.has_animation() => Kind::WebP,
        Some(_) => {
            let mut decoder = reader.into_decoder()?;
            // Photos of phones are often stored on their side.
            let turn = decoder.orientation()?;
            let mut i = DynamicImage::from_decoder(decoder)?;
            i.apply_orientation(turn);
            Kind::Still(i)
        }
    })
}

/// Same proportions, longest side at most `max`.
fn within((w, h): (u32, u32), max: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max {
        return (w.max(1), h.max(1));
    }
    let side = |v: u32| ((v as u64 * max as u64 + long as u64 / 2) / long as u64).max(1) as u32;
    (side(w), side(h))
}
fn even((w, h): (u32, u32)) -> (u32, u32) {
    ((w & !1).max(2), (h & !1).max(2))
}

fn shrink(i: RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = within(i.dimensions(), max);
    let mut i = if (w, h) == i.dimensions() { i } else { image::imageops::thumbnail(&i, w, h) };
    // Transparent parts become black.
    for p in i.pixels_mut().filter(|p| p.0[3] < 255) {
        let a = p.0[3] as u16;
        p.0 = [(p.0[0] as u16 * a / 255) as u8, (p.0[1] as u16 * a / 255) as u8, (p.0[2] as u16 * a / 255) as u8, 255];
    }
    i
}

// ------------------------------------------------------- Media Foundation

/// Looked for while running: the "N" editions of Windows come without it, and
/// OxyVibe must start there too.
struct Media {
    attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    kind: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT,
    reader: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT,
}

impl Media {
    fn get() -> Option<&'static Self> {
        static MEDIA: OnceLock<Option<Media>> = OnceLock::new();
        MEDIA.get_or_init(|| unsafe { Self::load() }).as_ref()
    }

    unsafe fn load() -> Option<Self> {
        unsafe {
            let library = |name: PCWSTR| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
            let (base, read) = (library(w!("mfplat.dll"))?, library(w!("mfreadwrite.dll"))?);
            let find = |lib: HMODULE, name: PCSTR| GetProcAddress(lib, name);
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(base, s!("MFStartup"))?);
            let media = Self {
                attributes: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(base, s!("MFCreateAttributes"))?),
                kind: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(base, s!("MFCreateMediaType"))?),
                manager: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(base, s!("MFCreateDXGIDeviceManager"))?),
                reader: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(read, s!("MFCreateSourceReaderFromURL"))?),
            };
            start(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok().then_some(media)
        }
    }

    fn made<T: Interface>(call: impl FnOnce(*mut *mut c_void) -> HRESULT) -> windows::core::Result<T> {
        let mut p = std::ptr::null_mut();
        unsafe { call(&mut p).ok().map(|_| T::from_raw(p)) }
    }
    fn attributes(&self) -> windows::core::Result<IMFAttributes> {
        Self::made(|p| unsafe { (self.attributes)(p, 3) })
    }
    fn kind(&self) -> windows::core::Result<IMFMediaType> {
        Self::made(|p| unsafe { (self.kind)(p) })
    }
    fn manager(&self) -> windows::core::Result<(IMFDXGIDeviceManager, u32)> {
        let mut token = 0;
        let m = Self::made(|p| unsafe { (self.manager)(&mut token, p) })?;
        Ok((m, token))
    }
    fn reader(&self, file: &Path, options: &IMFAttributes) -> windows::core::Result<IMFSourceReader> {
        let name = HSTRING::from(file.as_os_str());
        Self::made(|p| unsafe { (self.reader)(PCWSTR(name.as_ptr()), options.as_raw(), p) })
    }
}

#[cfg(test)]
mod tests {
    // Not everything: the toolkit has its own `test`.
    use super::{cover, even, kind, shrink, within, Event, Kind, Order, Problem, Stop, Wallpaper, Wishes};
    use image::{Rgba, RgbaImage};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    #[test]
    fn covers_the_window_without_deforming() {
        // Wide picture, tall window: the sides go out equally.
        let (scale, x, y) = cover((200.0, 100.0), (100.0, 100.0));
        assert_eq!((scale, x, y), (1.0, -50.0, 0.0));
        let (scale, x, y) = cover((100.0, 100.0), (400.0, 200.0));
        assert_eq!((scale, x, y), (4.0, 0.0, -100.0));
        assert_eq!(even(within((4096, 2254), 1920)), (1920, 1056));
        assert_eq!(within((800, 600), 1920), (800, 600));
        assert_eq!(within((100_000, 1), 1920), (1920, 1));
    }

    #[test]
    fn transparent_parts_become_black() {
        let i = shrink(RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 0])), 2);
        assert_eq!((i.dimensions(), i.get_pixel(0, 0).0), ((2, 2), [0, 0, 0, 255]));
    }

    #[test]
    fn the_content_decides_the_kind() {
        let dir = std::env::temp_dir().join(format!("oxyvibe-wall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let picture = dir.join("picture.mp4");
        RgbaImage::new(3, 2).save_with_format(&picture, image::ImageFormat::Png).unwrap();
        assert!(matches!(kind(&picture), Ok(Kind::Still(i)) if i.width() == 3));
        let cut = dir.join("cut.png");
        std::fs::write(&cut, &std::fs::read(&picture).unwrap()[..20]).unwrap();
        assert!(matches!(kind(&cut), Err(Stop::Problem(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// In a real window that nobody sees. `OXYVIBE_TEST_VIDEO` adds a video.
    #[test]
    fn one_wallpaper_after_another() {
        use futures::StreamExt;
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
        let dir = std::env::temp_dir().join(format!("oxyvibe-walls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (still, moving, bad) = (dir.join("a.png"), dir.join("b.gif"), dir.join("c.mp4"));
        RgbaImage::from_pixel(64, 40, Rgba([9, 80, 200, 255])).save(&still).unwrap();
        let mut gif = image::codecs::gif::GifEncoder::new(std::fs::File::create(&moving).unwrap());
        for v in [0, 120, 240] {
            gif.encode_frame(image::Frame::new(RgbaImage::from_pixel(32, 32, Rgba([v, v, v, 255])))).unwrap();
        }
        drop(gif);
        std::fs::write(&bad, "not a video").unwrap();
        let mut files = vec![(still.clone(), Ok(false)), (moving, Ok(true)), (bad, Err(Problem::Unreadable)), (dir.join("gone.png"), Err(Problem::Missing))];
        files.extend(std::env::var_os("OXYVIBE_TEST_VIDEO").map(|v| (v.into(), Ok(true))));
        files.push((still, Ok(false)));
        unsafe {
            let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, w!("Static"), w!("test"), WS_POPUP, 0, 0, 300, 200, None, None, None, None).unwrap();
            // Twice: the layer must be free again once it is dropped.
            for paused in [false, true] {
                let mut wall = Wallpaper::new(window).unwrap();
                for (file, wanted) in &files {
                    let (tell, mut events) = futures::channel::mpsc::channel(4);
                    wall.open(file.clone(), tell);
                    wall.play(!paused);
                    let got = match futures::executor::block_on(events.next()) {
                        Some(Event::Ready(p)) => {
                            wall.show(p).unwrap();
                            wall.fit(300.0, 200.0);
                            Ok(wall.moving())
                        }
                        Some(Event::Failed(p)) => Err(p),
                        _ => panic!("no answer for {}", file.display()),
                    };
                    assert_eq!(got, *wanted, "{}", file.display());
                }
            }
            DestroyWindow(window).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pause_does_not_count_and_a_stop_is_immediate() {
        let order = Arc::new(Order { wishes: Mutex::new(Wishes { play: false, stop: false }), changed: Condvar::new() });
        let other = order.clone();
        let t = std::thread::spawn(move || {
            let paused = other.wait(Instant::now()).unwrap();
            (paused, matches!(other.wait(Instant::now() + Duration::from_secs(60)), Err(Stop::Asked)))
        });
        std::thread::sleep(Duration::from_millis(120));
        order.set(|o| o.play = true);
        std::thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        order.set(|o| o.stop = true);
        let (paused, stopped) = t.join().unwrap();
        assert!(stopped && paused >= Duration::from_millis(80) && asked.elapsed() < Duration::from_secs(5));
    }
}
