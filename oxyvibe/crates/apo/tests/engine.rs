//! Loads the real DLL like audiodg.exe does (COM aggregation, real device
//! objects), but in this process and with a private settings folder.
#![allow(non_snake_case)]
use oxyvibe_core::dsp::curve_db;
use oxyvibe_core::link::{self, Link};
use oxyvibe_core::settings::*;
use oxyvibe_core::{ENGINE_CLSID_U128, ENGINE_MODE_CLSID_U128};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Media::Audio::Apo::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const FRAMES: usize = 480;

#[implement(IAudioMediaType)]
struct Fmt(UNCOMPRESSEDAUDIOFORMAT);
impl IAudioMediaType_Impl for Fmt_Impl {
    fn IsCompressedFormat(&self) -> Result<BOOL> {
        Ok(false.into())
    }
    fn IsEqual(&self, _t: Ref<IAudioMediaType>) -> Result<u32> {
        Ok(0)
    }
    fn GetAudioFormat(&self) -> *mut WAVEFORMATEX {
        std::ptr::null_mut()
    }
    fn GetUncompressedAudioFormat(&self, p: *mut UNCOMPRESSEDAUDIOFORMAT) -> Result<()> {
        unsafe { p.write(self.0) };
        Ok(())
    }
}
fn fmt(kind: GUID, bytes: u32, ch: u32) -> IAudioMediaType {
    Fmt(UNCOMPRESSEDAUDIOFORMAT {
        guidFormatType: kind,
        dwSamplesPerFrame: ch,
        dwBytesPerSampleContainer: bytes,
        dwValidBitsPerSample: bytes * 8,
        fFramesPerSecond: 48000.0,
        dwChannelMask: 3,
    })
    .into()
}

/// Controlling object, playing the role of audiodg.exe.
#[repr(C)]
struct Outer {
    vtbl: *const IUnknown_Vtbl,
    refs: AtomicU32,
    inner: *mut c_void,
}
static OUTER_VTBL: IUnknown_Vtbl = IUnknown_Vtbl { QueryInterface: o_qi, AddRef: o_add, Release: o_release };
unsafe extern "system" fn o_qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if *iid == IUnknown::IID {
        o_add(this);
        *out = this;
        return HRESULT(0);
    }
    let inner = (*(this as *const Outer)).inner;
    ((**(inner as *const *const IUnknown_Vtbl)).QueryInterface)(inner, iid, out)
}
unsafe extern "system" fn o_add(this: *mut c_void) -> u32 {
    (*(this as *const Outer)).refs.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn o_release(this: *mut c_void) -> u32 {
    (*(this as *const Outer)).refs.fetch_sub(1, SeqCst) - 1
}

struct Instance {
    apo: ManuallyDrop<IAudioProcessingObject>,
    outer: Box<Outer>,
}
impl Instance {
    unsafe fn new(factory: &IClassFactory) -> Self {
        let mut outer = Box::new(Outer { vtbl: &OUTER_VTBL, refs: AtomicU32::new(1), inner: std::ptr::null_mut() });
        let po = &mut *outer as *mut Outer as *mut c_void;
        let mut inner = std::ptr::null_mut();
        let create = Interface::vtable(factory).CreateInstance;
        assert!(create(factory.as_raw(), po, &IAudioProcessingObject::IID, &mut inner).is_err());
        create(factory.as_raw(), po, &IUnknown::IID, &mut inner).unwrap();
        outer.inner = inner;
        let unknown = ManuallyDrop::new(IUnknown::from_raw(po));
        Self { apo: ManuallyDrop::new(unknown.cast().unwrap()), outer }
    }
    unsafe fn lock(&self) {
        let desc = APO_CONNECTION_DESCRIPTOR {
            u32MaxFrameCount: FRAMES as u32,
            pFormat: ManuallyDrop::new(Some(fmt(FLOAT, 4, 2))),
            ..Default::default()
        };
        self.apo.cast::<IAudioProcessingObjectConfiguration>().unwrap().LockForProcess(&[&desc], &[&desc]).unwrap();
    }
    unsafe fn unlock(&self) {
        self.apo.cast::<IAudioProcessingObjectConfiguration>().unwrap().UnlockForProcess().unwrap();
    }
    /// Processes one second of a sine in place, returns the gain at the end in dB.
    unsafe fn gain_db(&self, freq: f64) -> f64 {
        let rt: IAudioProcessingObjectRT = self.apo.cast().unwrap();
        let mut last = 0.0;
        for block in 0..100 {
            let mut buf: Vec<f32> = (0..FRAMES)
                .flat_map(|i| {
                    let t = (block * FRAMES + i) as f64 / 48_000.0;
                    [(0.05 * (2.0 * std::f64::consts::PI * freq * t).sin()) as f32; 2]
                })
                .collect();
            let energy = |b: &[f32]| b.iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
            let before = energy(&buf);
            let mut p = APO_CONNECTION_PROPERTY {
                pBuffer: buf.as_mut_ptr() as usize,
                u32ValidFrameCount: FRAMES as u32,
                u32BufferFlags: BUFFER_VALID,
                u32Signature: 0,
            };
            let pi: *const APO_CONNECTION_PROPERTY = &p;
            let mut po: *mut APO_CONNECTION_PROPERTY = &mut p;
            rt.APOProcess(1, &pi, 1, &mut po);
            assert_eq!(p.u32BufferFlags, BUFFER_VALID);
            last = 10.0 * (energy(&buf) / before).log10();
        }
        last
    }
    unsafe fn silence_dies_out(&self) {
        let rt: IAudioProcessingObjectRT = self.apo.cast().unwrap();
        let mut buf = vec![0.7f32; FRAMES * 2];
        let mut flags = BUFFER_VALID;
        for _ in 0..200 {
            let mut p = APO_CONNECTION_PROPERTY {
                pBuffer: buf.as_mut_ptr() as usize,
                u32ValidFrameCount: FRAMES as u32,
                u32BufferFlags: BUFFER_SILENT,
                u32Signature: 0,
            };
            let pi: *const APO_CONNECTION_PROPERTY = &p;
            let mut po: *mut APO_CONNECTION_PROPERTY = &mut p;
            rt.APOProcess(1, &pi, 1, &mut po);
            flags = p.u32BufferFlags;
        }
        assert_eq!(flags, BUFFER_SILENT);
    }
    unsafe fn destroy(mut self) {
        ManuallyDrop::drop(&mut self.apo);
        assert_eq!(self.outer.refs.load(SeqCst), 1);
        let inner = self.outer.inner;
        assert_eq!(((**(inner as *const *const IUnknown_Vtbl)).Release)(inner), 0);
    }
}

type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

#[test]
fn engine_follows_live_settings_like_in_windows() {
    let root = std::env::temp_dir().join(format!("oxv-apo-{}", std::process::id()));
    std::fs::create_dir_all(root.join("OxyVibe").join("engine")).unwrap();
    std::env::set_var("ProgramData", &root);
    let wait = || std::thread::sleep(Duration::from_millis(120));
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
        // The DLL sits next to the test programs' folder.
        let exe = std::env::current_exe().unwrap();
        let dll = exe.ancestors().map(|d| d.join("oxyvibe_apo.dll")).find(|p| p.exists()).expect("build the dll first");
        let lib = LoadLibraryW(&HSTRING::from(dll.as_os_str())).unwrap();
        let get: GetClass = std::mem::transmute(GetProcAddress(lib, s!("DllGetClassObject")).unwrap());
        let factory = |clsid: u128| {
            let mut raw = std::ptr::null_mut();
            get(&GUID::from_u128(clsid), &IClassFactory::IID, &mut raw).unwrap();
            IClassFactory::from_raw(raw)
        };
        let mut none = std::ptr::null_mut();
        assert!(get(&GUID::from_u128(1), &IClassFactory::IID, &mut none).is_err());

        // Real device objects, so that identification is really tested.
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
        let id = device.GetId().unwrap().to_string().unwrap();
        let guid = id.rsplit('.').next().unwrap().to_owned();
        let path = link::file_for(&link::default_dir(), &guid).unwrap();
        assert!(path.starts_with(&root));
        let collection = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).unwrap();
        let init = |properties: bool| APOInitSystemEffects {
            APOInit: APOInitBaseStruct { cbSize: 56, clsid: GUID::from_u128(ENGINE_CLSID_U128) },
            pAPOEndpointProperties: ManuallyDrop::new(properties.then(|| device.OpenPropertyStore(STGM_READ).unwrap())),
            pDeviceCollection: ManuallyDrop::new((!properties).then(|| collection.clone())),
            ..Default::default()
        };
        let initialize = |i: &Instance, data: &APOInitSystemEffects| {
            let bytes = std::slice::from_raw_parts(data as *const _ as *const u8, 56);
            i.apo.Initialize(bytes).unwrap();
        };

        let main = Instance::new(&factory(ENGINE_CLSID_U128));
        initialize(&main, &init(true));
        let f = fmt(FLOAT, 4, 2);
        assert!(main.apo.IsInputFormatSupported(&f, &f).is_ok());
        assert!(main.apo.IsInputFormatSupported(&f, &fmt(PCM, 2, 2)).is_err());

        // No settings file: the sound must pass untouched.
        main.lock();
        assert!(main.gain_db(100.0).abs() < 1e-6);
        main.unlock();

        let app = Link::create(&path).unwrap();
        main.lock();
        assert!(main.gain_db(100.0).abs() < 1e-6);
        let mut e = EngineSettings { protection: false, ..Default::default() };
        e.sound.simple_db = [9.0, 0.0, 0.0];
        app.write(&e);
        wait();
        let want = curve_db(&e.sound, 100.0, 48_000.0);
        let got = main.gain_db(100.0);
        assert!((got - want).abs() < 0.1, "live change: {got} vs {want}");
        let st = app.status();
        assert!(st.running == 1 && st.rate == 48_000 && st.channels == 2 && st.frames > 0, "{st:?}");
        main.silence_dies_out();

        // Second instance on the same device: it must stand by, not apply twice.
        let mode = Instance::new(&factory(ENGINE_MODE_CLSID_U128));
        initialize(&mode, &init(false));
        mode.lock();
        assert!(mode.gain_db(100.0).abs() < 1e-6, "applied twice");
        // The main one stops: the second takes over (checked only when the test
        // PC has one active output, since identification uses the last device).
        main.unlock();
        wait();
        if collection.GetCount().unwrap() == 1 {
            let got = mode.gain_db(100.0);
            assert!((got - want).abs() < 0.1, "takeover: {got} vs {want}");
        }

        e.enabled = false;
        app.write(&e);
        wait();
        assert!(mode.gain_db(100.0).abs() < 1e-6, "off means off");
        mode.unlock();
        assert_eq!(app.status().running, 0);
        main.destroy();
        mode.destroy();
        drop(app);
        println!("{}", std::fs::read_to_string(link::default_dir().join("engine.log")).unwrap());
    }
    let _ = std::fs::remove_dir_all(&root);
}