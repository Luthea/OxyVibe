//! Small registry layer and the rules for adding or removing the engine on a
//! device. Every function takes a `Root`, so tests run on a private copy.
use crate::{ENGINE_CLSID, ENGINE_MODE_CLSID};
use std::io;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::*;

#[derive(Clone)]
pub struct Root {
    pub hive: HKEY,
    /// Prepended to every path; empty for the real registry.
    pub prefix: String,
}

impl Root {
    pub fn machine() -> Self {
        Self { hive: HKEY_LOCAL_MACHINE, prefix: String::new() }
    }
    fn path(&self, p: &str) -> HSTRING {
        format!("{}{p}", self.prefix).into()
    }
}

fn check(e: WIN32_ERROR) -> io::Result<()> {
    if e == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(e.0 as i32))
    }
}

pub struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn open(root: &Root, path: &str, rights: REG_SAM_FLAGS) -> io::Result<Self> {
        let mut k = HKEY::default();
        check(unsafe { RegOpenKeyExW(root.hive, &root.path(path), None, rights | KEY_WOW64_64KEY, &mut k) })?;
        Ok(Self(k))
    }
    pub fn read(root: &Root, path: &str) -> io::Result<Self> {
        Self::open(root, path, KEY_READ)
    }
    /// Administrators may only *set values* on audio devices: ask for no more.
    pub fn edit(root: &Root, path: &str) -> io::Result<Self> {
        Self::open(root, path, KEY_READ | KEY_SET_VALUE)
    }
    pub fn create(root: &Root, path: &str) -> io::Result<Self> {
        let mut k = HKEY::default();
        check(unsafe {
            RegCreateKeyExW(
                root.hive,
                &root.path(path),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE | KEY_WOW64_64KEY,
                None,
                &mut k,
                None,
            )
        })?;
        Ok(Self(k))
    }

    fn raw(&self, name: &str) -> io::Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
        let name = HSTRING::from(name);
        let (mut kind, mut len) = (REG_VALUE_TYPE::default(), 0u32);
        let e = unsafe { RegQueryValueExW(self.0, &name, None, Some(&mut kind), None, Some(&mut len)) };
        if e == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(e)?;
        let mut data = vec![0u8; len as usize];
        check(unsafe {
            RegQueryValueExW(self.0, &name, None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut len))
        })?;
        data.truncate(len as usize);
        Ok(Some((kind, data)))
    }

    /// Reads REG_SZ or REG_MULTI_SZ as a list.
    pub fn strings(&self, name: &str) -> io::Result<Option<Vec<String>>> {
        let Some((kind, data)) = self.raw(name)? else { return Ok(None) };
        if ![REG_SZ, REG_EXPAND_SZ, REG_MULTI_SZ].contains(&kind) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name}: unexpected type")));
        }
        let wide: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Ok(Some(wide.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()))
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> io::Result<()> {
        check(unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, kind, Some(data)) })
    }
    pub fn set_string(&self, name: &str, value: &str) -> io::Result<()> {
        self.set(name, REG_SZ, &wide(value))
    }
    pub fn set_dword(&self, name: &str, value: u32) -> io::Result<()> {
        self.set(name, REG_DWORD, &value.to_le_bytes())
    }
    pub fn set_list(&self, name: &str, items: &[String]) -> io::Result<()> {
        let mut data: Vec<u8> = items.iter().flat_map(|s| wide(s)).collect();
        data.extend([0, 0]);
        self.set(name, REG_MULTI_SZ, &data)
    }
    pub fn delete_value(&self, name: &str) -> io::Result<()> {
        match unsafe { RegDeleteValueW(self.0, &HSTRING::from(name)) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            e => check(e),
        }
    }
    pub fn children(&self) -> Vec<String> {
        let mut out = vec![];
        loop {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let name = Some(windows::core::PWSTR(buf.as_mut_ptr()));
            let e = unsafe { RegEnumKeyExW(self.0, out.len() as u32, name, &mut len, None, None, None, None) };
            if e != ERROR_SUCCESS {
                return out;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
    }
}

/// Zero-terminated UTF-16, as bytes.
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

pub fn delete_tree(root: &Root, path: &str) -> io::Result<()> {
    match unsafe { RegDeleteTreeW(root.hive, &root.path(path)) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        e => check(e),
    }
}

// ---------------------------------------------------------------- engine rules

const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
const OWN: &str = r"SOFTWARE\OxyVibe\Devices";
const APOS: &str = r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects";
const CLASSES: &str = r"SOFTWARE\Classes\CLSID";
const DEFAULT_MODE: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";

fn effect(n: u32) -> String {
    format!("{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},{n}")
}
fn modes(n: u32) -> String {
    format!("{{d3993a3f-99c2-4402-b5ec-a92a0367664b}},{n}")
}
fn fx_path(guid: &str) -> String {
    format!(r"{RENDER}\{guid}\FxProperties")
}
fn is_ours(clsid: &str) -> bool {
    clsid.eq_ignore_ascii_case(ENGINE_CLSID) || clsid.eq_ignore_ascii_case(ENGINE_MODE_CLSID)
}
fn valid_guid(guid: &str) -> io::Result<()> {
    let b = guid.as_bytes();
    let ok = b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && b[1..37].iter().all(|b| b.is_ascii_hexdigit() || *b == b'-');
    ok.then_some(()).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid device id"))
}

/// (composite list, older single value, processing modes, our class)
const SLOTS: [(u32, u32, u32, Option<&str>); 3] =
    [(13, 5, 5, None), (14, 6, 6, Some(ENGINE_MODE_CLSID)), (15, 7, 7, Some(ENGINE_CLSID))];

pub fn is_active(root: &Root, guid: &str) -> bool {
    let Ok(k) = Key::read(root, &fx_path(guid)) else { return false };
    [14, 15].iter().any(|n| {
        k.strings(&effect(*n)).ok().flatten().is_some_and(|l| l.iter().any(|c| is_ours(c)))
    })
}

/// Adds the engine after the manufacturer's own effects.
pub fn activate(root: &Root, guid: &str) -> io::Result<()> {
    valid_guid(guid)?;
    let k = Key::edit(root, &fx_path(guid))?;
    let mut created = vec![];
    let mut writes = vec![];
    let mut has_composite = false;
    for (composite, ..) in SLOTS {
        has_composite |= k.strings(&effect(composite))?.is_some();
    }
    for (composite, single, mode, ours) in SLOTS {
        let current = k.strings(&effect(composite))?;
        let missing = current.is_none();
        // Once one composite list exists, Windows ignores the single values:
        // carry the manufacturer's effects over.
        let mut list = match current {
            Some(l) => l,
            None if has_composite => vec![],
            None => k.strings(&effect(single))?.unwrap_or_default(),
        };
        list.retain(|c| !is_ours(c));
        list.extend(ours.map(str::to_owned));
        if list.is_empty() {
            continue;
        }
        if missing {
            created.push(effect(composite));
        }
        writes.push((effect(composite), list));
        if k.strings(&modes(mode))?.is_none() {
            created.push(modes(mode));
            writes.push((modes(mode), vec![DEFAULT_MODE.to_owned()]));
        }
    }
    // Remember what did not exist before touching anything, and keep the first
    // record if the engine is activated twice.
    let own = Key::create(root, &format!(r"{OWN}\{guid}"))?;
    if own.strings("Created")?.is_none() {
        own.set_list("Created", &created)?;
    }
    for (name, list) in &writes {
        if let Err(e) = k.set_list(name, list) {
            let _ = deactivate(root, guid);
            return Err(e);
        }
    }
    Ok(())
}

/// Removes only what we added: driver updates made meanwhile are kept.
pub fn deactivate(root: &Root, guid: &str) -> io::Result<()> {
    valid_guid(guid)?;
    let own = format!(r"{OWN}\{guid}");
    let created = Key::read(root, &own)
        .ok()
        .and_then(|k| k.strings("Created").ok().flatten())
        .unwrap_or_default();
    match Key::edit(root, &fx_path(guid)) {
        Ok(k) => {
            for (composite, _, mode, _) in SLOTS {
                let name = effect(composite);
                if created.contains(&name) {
                    k.delete_value(&name)?;
                } else if let Some(list) = k.strings(&name)? {
                    let kept: Vec<_> = list.iter().filter(|c| !is_ours(c)).cloned().collect();
                    if kept.len() != list.len() {
                        k.set_list(&name, &kept)?;
                    }
                }
                if created.contains(&modes(mode)) {
                    k.delete_value(&modes(mode))?;
                }
            }
        }
        // The device was removed from Windows: nothing left to clean there.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    delete_tree(root, &own)
}

/// Devices we ever activated, plus any that still carries the engine.
pub fn known_devices(root: &Root) -> Vec<String> {
    let mut all = Key::read(root, OWN).map(|k| k.children()).unwrap_or_default();
    for d in Key::read(root, RENDER).map(|k| k.children()).unwrap_or_default() {
        if is_active(root, &d) && !all.iter().any(|a| a.eq_ignore_ascii_case(&d)) {
            all.push(d);
        }
    }
    all
}

pub fn register(root: &Root, dll: &str) -> io::Result<()> {
    for clsid in [ENGINE_CLSID, ENGINE_MODE_CLSID] {
        Key::create(root, &format!(r"{CLASSES}\{clsid}"))?.set_string("", "OxyVibe engine")?;
        let k = Key::create(root, &format!(r"{CLASSES}\{clsid}\InprocServer32"))?;
        k.set_string("", dll)?;
        k.set_string("ThreadingModel", "Both")?;
        let k = Key::create(root, &format!(r"{APOS}\{clsid}"))?;
        k.set_string("FriendlyName", "OxyVibe")?;
        k.set_string("Copyright", "GPL-3.0")?;
        k.set_string("APOInterface0", "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}")?;
        for (name, v) in [
            ("MajorVersion", 1),
            ("MinorVersion", 0),
            ("Flags", 15),
            ("MinInputConnections", 1),
            ("MaxInputConnections", 1),
            ("MinOutputConnections", 1),
            ("MaxOutputConnections", 1),
            ("MaxInstances", u32::MAX),
            ("NumAPOInterfaces", 1),
        ] {
            k.set_dword(name, v)?;
        }
    }
    Ok(())
}

pub fn unregister(root: &Root) -> io::Result<()> {
    for clsid in [ENGINE_CLSID, ENGINE_MODE_CLSID] {
        delete_tree(root, &format!(r"{APOS}\{clsid}"))?;
        delete_tree(root, &format!(r"{CLASSES}\{clsid}"))?;
    }
    delete_tree(root, r"SOFTWARE\OxyVibe")
}

/// Path of the installed engine, if registered.
pub fn registered_dll(root: &Root) -> Option<String> {
    let k = Key::read(root, &format!(r"{CLASSES}\{ENGINE_CLSID}\InprocServer32")).ok()?;
    k.strings("").ok().flatten()?.into_iter().next()
}
