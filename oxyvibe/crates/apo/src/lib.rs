//! OxyVibe engine: the module Windows loads in its audio process.
//! This file is only the COM shell; see `engine.rs` for the behaviour.
#![allow(non_snake_case)]
mod engine;

use engine::{log, Position, Session};
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::{AcqRel, Relaxed}};

use oxyvibe_core::{ENGINE_CLSID_U128, ENGINE_MODE_CLSID_U128};
use windows::core::{implement, Error, IUnknown, IUnknown_Vtbl, Interface, Ref, Result, BOOL, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER,
    PROPERTYKEY, S_FALSE, S_OK,
};
use windows::Win32::Media::Audio::Apo::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree, IClassFactory, IClassFactory_Impl};

const FORMAT_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const PKEY_AUDIO_ENDPOINT_GUID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 4 };

/// Registry identifier of the output device this instance belongs to.
unsafe fn endpoint_of(size: u32, data: *const u8) -> Option<String> {
    if data.is_null() || (size as usize) < size_of::<APOInitSystemEffects>() {
        return None;
    }
    let init = &*(data as *const APOInitSystemEffects);
    let take = |text: PWSTR| {
        let s = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        s.filter(|s| !s.is_empty())
    };
    let from_properties = || {
        let value = init.pAPOEndpointProperties.as_ref()?.GetValue(&PKEY_AUDIO_ENDPOINT_GUID).ok()?;
        take(PropVariantToStringAlloc(&value).ok()?)
    };
    // Documented fallback: the endpoint is the last device of the collection,
    // with an id such as "{0.0.0.00000000}.{guid}".
    let from_collection = || {
        let devices = init.pDeviceCollection.as_ref()?;
        let last = devices.GetCount().ok()?.checked_sub(1)?;
        let id = take(devices.Item(last).ok()?.GetId().ok()?)?;
        id.rsplit('.').next().map(str::to_owned)
    };
    from_properties().or_else(from_collection)
}
fn uncompressed(t: &IAudioMediaType) -> Result<UNCOMPRESSEDAUDIOFORMAT> {
    let mut f = UNCOMPRESSEDAUDIOFORMAT::default();
    unsafe { t.GetUncompressedAudioFormat(&mut f)? };
    Ok(f)
}

fn is_float32(f: &UNCOMPRESSEDAUDIOFORMAT) -> bool {
    f.guidFormatType == FORMAT_IEEE_FLOAT && f.dwBytesPerSampleContainer == 4 && (1..=8).contains(&f.dwSamplesPerFrame)
}

fn negotiate(
    opposite: Option<&IAudioMediaType>,
    requested: Option<&IAudioMediaType>,
) -> Result<IAudioMediaType> {
    let req = requested.ok_or(Error::from(E_POINTER))?;
    let f = uncompressed(req)?;
    let mut ok = is_float32(&f);
    if let Some(o) = opposite {
        let g = uncompressed(o)?;
        ok &= is_float32(&g)
            && g.dwSamplesPerFrame == f.dwSamplesPerFrame
            && g.fFramesPerSecond == f.fFramesPerSecond;
    }
    if ok {
        Ok(req.clone())
    } else {
        Err(APOERR_FORMAT_NOT_SUPPORTED.into())
    }
}

/// Hand-written COM object: `audiodg.exe` creates APOs through COM aggregation,
/// which `#[implement]` does not support. The first field is the private
/// (non-delegating) IUnknown; the others delegate IUnknown to `outer`.
#[repr(C)]
struct Engine {
    unk: *const IUnknown_Vtbl,
    apo: *const IAudioProcessingObject_Vtbl,
    rt: *const IAudioProcessingObjectRT_Vtbl,
    cfg: *const IAudioProcessingObjectConfiguration_Vtbl,
    fx: *const IAudioSystemEffects_Vtbl,
    /// Controlling IUnknown, not reference-counted (COM aggregation rule).
    outer: *mut c_void,
    refs: AtomicU32,
    /// Channel count while locked, 0 otherwise.
    channels: AtomicU32,
    position: Position,
    /// Set by Initialize, before any other thread knows the object.
    endpoint: UnsafeCell<Option<String>>,
    /// Windows never processes while locking or unlocking, so no lock is needed.
    session: UnsafeCell<Option<Box<Session>>>,
}

const APO: usize = 1;
const RT: usize = 2;
const CFG: usize = 3;
const FX: usize = 4;

static UNK_VTBL: IUnknown_Vtbl =
    IUnknown_Vtbl { QueryInterface: own_qi, AddRef: own_add_ref, Release: own_release };

const fn delegating<const N: usize>() -> IUnknown_Vtbl {
    IUnknown_Vtbl { QueryInterface: outer_qi::<N>, AddRef: outer_add_ref::<N>, Release: outer_release::<N> }
}

static APO_VTBL: IAudioProcessingObject_Vtbl = IAudioProcessingObject_Vtbl {
    base__: delegating::<APO>(),
    Reset: apo_reset,
    GetLatency: apo_latency,
    GetRegistrationProperties: apo_properties,
    Initialize: apo_initialize,
    IsInputFormatSupported: apo_input_format,
    IsOutputFormatSupported: apo_output_format,
    GetInputChannelCount: apo_channel_count,
};
static RT_VTBL: IAudioProcessingObjectRT_Vtbl = IAudioProcessingObjectRT_Vtbl {
    base__: delegating::<RT>(),
    APOProcess: rt_process,
    CalcInputFrames: rt_same_frames,
    CalcOutputFrames: rt_same_frames,
};
static CFG_VTBL: IAudioProcessingObjectConfiguration_Vtbl = IAudioProcessingObjectConfiguration_Vtbl {
    base__: delegating::<CFG>(),
    LockForProcess: cfg_lock,
    UnlockForProcess: cfg_unlock,
};
static FX_VTBL: IAudioSystemEffects_Vtbl = IAudioSystemEffects_Vtbl { base__: delegating::<FX>() };

/// Creates the object with one reference and returns its private IUnknown.
fn create(outer: *mut c_void, position: Position) -> *mut c_void {
    let p = Box::into_raw(Box::new(Engine {
        unk: &UNK_VTBL,
        apo: &APO_VTBL,
        rt: &RT_VTBL,
        cfg: &CFG_VTBL,
        fx: &FX_VTBL,
        outer,
        refs: AtomicU32::new(1),
        channels: AtomicU32::new(0),
        position,
        endpoint: UnsafeCell::new(None),
        session: UnsafeCell::new(None),
    }));
    if outer.is_null() {
        unsafe { (*p).outer = p as *mut c_void };
    }
    p as *mut c_void
}

/// Interface number `n` is the n-th pointer-sized field of the object.
unsafe fn object<'a>(this: *mut c_void, n: usize) -> &'a Engine {
    &*((this as *mut *mut c_void).sub(n) as *const Engine)
}
unsafe fn vtbl<'a>(unknown: *mut c_void) -> &'a IUnknown_Vtbl {
    &**(unknown as *const *const IUnknown_Vtbl)
}

unsafe extern "system" fn own_qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    let n = match *iid {
        i if i == IUnknown::IID => 0,
        i if i == IAudioProcessingObject::IID => APO,
        i if i == IAudioProcessingObjectRT::IID => RT,
        i if i == IAudioProcessingObjectConfiguration::IID => CFG,
        i if i == IAudioSystemEffects::IID => FX,
        _ => return E_NOINTERFACE,
    };
    let p = (this as *mut *mut c_void).add(n) as *mut c_void;
    (vtbl(p).AddRef)(p);
    *out = p;
    S_OK
}
unsafe extern "system" fn own_add_ref(this: *mut c_void) -> u32 {
    object(this, 0).refs.fetch_add(1, Relaxed) + 1
}
unsafe extern "system" fn own_release(this: *mut c_void) -> u32 {
    let left = object(this, 0).refs.fetch_sub(1, AcqRel) - 1;
    if left == 0 {
        drop(Box::from_raw(this as *mut Engine));
    }
    left
}
unsafe extern "system" fn outer_qi<const N: usize>(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    let o = object(this, N).outer;
    (vtbl(o).QueryInterface)(o, iid, out)
}
unsafe extern "system" fn outer_add_ref<const N: usize>(this: *mut c_void) -> u32 {
    let o = object(this, N).outer;
    (vtbl(o).AddRef)(o)
}
unsafe extern "system" fn outer_release<const N: usize>(this: *mut c_void) -> u32 {
    let o = object(this, N).outer;
    (vtbl(o).Release)(o)
}

fn code(r: Result<()>) -> HRESULT {
    match r {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}

unsafe extern "system" fn apo_reset(_this: *mut c_void) -> HRESULT {
    S_OK
}
unsafe extern "system" fn apo_latency(_this: *mut c_void, out: *mut i64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // In units of 100 ns.
    *out = (oxyvibe_core::dsp::LOOKAHEAD_SECONDS * 1e7) as i64;
    S_OK
}
unsafe extern "system" fn apo_properties(this: *mut c_void, out: *mut *mut APO_REG_PROPERTIES) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    let mut p = APO_REG_PROPERTIES {
        clsid: clsid(object(this, APO).position),
        Flags: APO_FLAG(APO_FLAG_INPLACE.0 | APO_FLAG_DEFAULT.0),
        u32MajorVersion: 1,
        u32MinInputConnections: 1,
        u32MaxInputConnections: 1,
        u32MinOutputConnections: 1,
        u32MaxOutputConnections: 1,
        u32MaxInstances: u32::MAX,
        u32NumAPOInterfaces: 1,
        iidAPOInterfaceList: [IAudioProcessingObject::IID],
        ..Default::default()
    };
    for (d, s) in p.szFriendlyName.iter_mut().zip("OxyVibe".encode_utf16()) {
        *d = s;
    }
    let mem = CoTaskMemAlloc(size_of::<APO_REG_PROPERTIES>()) as *mut APO_REG_PROPERTIES;
    if mem.is_null() {
        return E_OUTOFMEMORY;
    }
    mem.write(p);
    *out = mem;
    S_OK
}
unsafe extern "system" fn apo_initialize(this: *mut c_void, size: u32, data: *const u8) -> HRESULT {
    let id = endpoint_of(size, data);
    if id.is_none() {
        log(&format!("device not identified ({size} bytes): sound left untouched"));
    }
    *object(this, APO).endpoint.get() = id;
    S_OK
}
unsafe fn format_reply(opposite: *mut c_void, requested: *mut c_void, out: *mut *mut c_void) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    let opposite = IAudioMediaType::from_raw_borrowed(&opposite);
    let requested = IAudioMediaType::from_raw_borrowed(&requested);
    match negotiate(opposite, requested) {
        Ok(t) => {
            *out = t.into_raw();
            S_OK
        }
        Err(e) => e.code(),
    }
}
unsafe extern "system" fn apo_input_format(_this: *mut c_void, opposite: *mut c_void, requested: *mut c_void, out: *mut *mut c_void) -> HRESULT {
    format_reply(opposite, requested, out)
}
unsafe extern "system" fn apo_output_format(_this: *mut c_void, opposite: *mut c_void, requested: *mut c_void, out: *mut *mut c_void) -> HRESULT {
    format_reply(opposite, requested, out)
}
unsafe extern "system" fn apo_channel_count(this: *mut c_void, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    *out = object(this, APO).channels.load(Relaxed);
    S_OK
}

unsafe extern "system" fn cfg_lock(
    this: *mut c_void,
    nin: u32,
    ins: *const *const APO_CONNECTION_DESCRIPTOR,
    nout: u32,
    outs: *const *const APO_CONNECTION_DESCRIPTOR,
) -> HRESULT {
    let me = object(this, CFG);
    code((|| {
        if nin != 1 || nout != 1 {
            return Err(APOERR_NUM_CONNECTIONS_INVALID.into());
        }
        if ins.is_null() || outs.is_null() || (*ins).is_null() || (*outs).is_null() {
            return Err(E_POINTER.into());
        }
        let i = uncompressed((**ins).pFormat.as_ref().ok_or(Error::from(E_POINTER))?)?;
        let o = uncompressed((**outs).pFormat.as_ref().ok_or(Error::from(E_POINTER))?)?;
        if !is_float32(&i) || !is_float32(&o) || i.dwSamplesPerFrame != o.dwSamplesPerFrame {
            log("format refused");
            return Err(APOERR_INVALID_CONNECTION_FORMAT.into());
        }
        *me.session.get() = Some(Session::start(
            (*me.endpoint.get()).as_deref(),
            me.position,
            i.dwSamplesPerFrame as usize,
            i.fFramesPerSecond as f64,
        ));
        me.channels.store(i.dwSamplesPerFrame, Relaxed);
        Ok(())
    })())
}
unsafe extern "system" fn cfg_unlock(this: *mut c_void) -> HRESULT {
    let me = object(this, CFG);
    me.channels.store(0, Relaxed);
    *me.session.get() = None;
    S_OK
}

/// Real-time: no allocation, no lock, no I/O, no panic.
unsafe extern "system" fn rt_process(
    this: *mut c_void,
    nin: u32,
    ins: *const *const APO_CONNECTION_PROPERTY,
    nout: u32,
    outs: *mut *mut APO_CONNECTION_PROPERTY,
) {
    if nin == 0 || nout == 0 {
        return;
    }
    let me = object(this, RT);
    // Copied by value: input and output may be the same connection.
    let i = **ins;
    let o = *outs;
    (*o).u32ValidFrameCount = i.u32ValidFrameCount;
    (*o).u32BufferFlags = i.u32BufferFlags;
    let silent = i.u32BufferFlags == BUFFER_SILENT;
    if !silent && i.u32BufferFlags != BUFFER_VALID {
        return;
    }
    let Some(session) = &mut *me.session.get() else { return };
    let src = if silent { std::ptr::null() } else { i.pBuffer as *const f32 };
    let peak = session.process(src, (*o).pBuffer as *mut f32, i.u32ValidFrameCount as usize);
    // The filters may still ring after the music stops: let them finish.
    if silent && peak > 1e-7 {
        (*o).u32BufferFlags = BUFFER_VALID;
    }
}
unsafe extern "system" fn rt_same_frames(_this: *mut c_void, n: u32) -> u32 {
    n
}
fn clsid(position: Position) -> GUID {
    GUID::from_u128(match position {
        Position::Endpoint => ENGINE_CLSID_U128,
        Position::Mode => ENGINE_MODE_CLSID_U128,
    })
}

#[implement(IClassFactory)]
struct Factory(Position);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        // COM rule: an aggregated object must first be asked for IUnknown.
        if outer.is_some() && unsafe { *iid } != IUnknown::IID {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let hr = unsafe {
            let p = create(outer.as_ref().map_or(std::ptr::null_mut(), |o| o.as_raw()), self.0);
            let hr = own_qi(p, iid, out);
            own_release(p);
            hr
        };
        hr.ok()
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// COM entry point: pointers come from the COM runtime.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    let Some(position) = [Position::Endpoint, Position::Mode].into_iter().find(|p| self::clsid(*p) == *clsid) else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let f: IClassFactory = Factory(position).into();
    f.query(iid, out)
}

/// The host process keeps the DLL until it exits.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
