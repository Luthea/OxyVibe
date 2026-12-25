//! Engine: files, registration and devices. The sound stops for a moment.
use crate::{ctx, Res};
use oxyvibe_core::registry::{self, Root};
use oxyvibe_core::link;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{LocalFree, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_NOT_ACTIVE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{SetFileSecurityW, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
use windows::Win32::System::Services::*;

fn install_dir() -> PathBuf {
    crate::app::program_dir().join("engine")
}

/// The Windows Audio service. Stopping it interrupts the sound for a moment.
struct Audio(SC_HANDLE, SC_HANDLE);
impl Audio {
    fn open() -> Res<Self> {
        unsafe {
            let m = ctx("service manager", OpenSCManagerW(None, None, SC_MANAGER_CONNECT))?;
            let rights = SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS;
            OpenServiceW(m, w!("Audiosrv"), rights).map(|s| Self(m, s)).map_err(|e| {
                let _ = CloseServiceHandle(m);
                format!("Windows Audio: {e}")
            })
        }
    }
    fn wait(&self, want: SERVICE_STATUS_CURRENT_STATE) -> Res<()> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut st = SERVICE_STATUS::default();
        while Instant::now() < end {
            ctx("Windows Audio", unsafe { QueryServiceStatus(self.1, &mut st) })?;
            if st.dwCurrentState == want {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("Windows Audio did not answer in time".into())
    }
    fn stop(&self) -> Res<()> {
        let mut st = SERVICE_STATUS::default();
        match unsafe { ControlService(self.1, SERVICE_CONTROL_STOP, &mut st) } {
            Err(e) if e.code() != ERROR_SERVICE_NOT_ACTIVE.to_hresult() => {
                Err(format!("stopping Windows Audio: {e}"))
            }
            _ => self.wait(SERVICE_STOPPED),
        }
    }
    fn start(&self) -> Res<()> {
        match unsafe { StartServiceW(self.1, None) } {
            Err(e) if e.code() != ERROR_SERVICE_ALREADY_RUNNING.to_hresult() => {
                Err(format!("starting Windows Audio: {e}"))
            }
            _ => self.wait(SERVICE_RUNNING),
        }
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.1);
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// Runs `work` while the sound is stopped, and always starts it again.
fn while_stopped(work: impl FnOnce() -> Res<()>) -> Res<()> {
    let audio = Audio::open()?;
    let result = audio.stop().and_then(|_| work());
    let restarted = audio.start();
    result.and(restarted)
}

/// The app (normal user) and Windows Audio (local service) both write here.
fn prepare_data_dir() -> Res<()> {
    let dir = link::default_dir();
    ctx("settings folder", std::fs::create_dir_all(&dir))?;
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let sddl = w!("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;BU)(A;OICI;0x1301bf;;;LS)");
        let parsed =
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &mut sd, None);
        ctx("permissions", parsed)?;
        let applied = SetFileSecurityW(&HSTRING::from(dir.as_os_str()), DACL_SECURITY_INFORMATION, sd).ok();
        LocalFree(Some(HLOCAL(sd.0)));
        ctx("permissions", applied)
    }
}

/// A DLL in use cannot be overwritten, but it can be renamed.
pub fn move_away(dll: &Path) {
    if dll.exists() && std::fs::remove_file(dll).is_err() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = std::fs::rename(dll, dll.with_extension(format!("{stamp}.old")));
    }
}
pub fn clean_old(dir: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "old") {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// `source`: content of the engine DLL. The sound is not cut when nothing changes.
pub fn activate(devices: &[String], source: &[u8]) -> Res<()> {
    let root = Root::machine();
    let dir = install_dir();
    let dll = dir.join("oxyvibe_apo.dll");
    prepare_data_dir()?;
    ctx("installation folder", std::fs::create_dir_all(&dir))?;
    let same = || std::fs::read(&dll).is_ok_and(|d| d == source);
    if same() && devices.iter().all(|d| registry::is_active(&root, d)) {
        return Ok(());
    }
    let new: Vec<_> = devices.iter().filter(|d| !registry::is_active(&root, d)).collect();
    let result = while_stopped(|| {
        if !same() {
            // Complete copy first: the engine in place is only touched afterwards.
            let fresh = dll.with_extension("new");
            ctx("copying the engine", std::fs::write(&fresh, source))?;
            move_away(&dll);
            ctx("replacing the engine", std::fs::rename(&fresh, &dll))?;
        }
        clean_old(&dir);
        ctx("registering the engine", registry::register(&root, &dll.to_string_lossy()))?;
        devices.iter().try_for_each(|d| ctx("activating the device", registry::activate(&root, d)))
    });
    if result.is_err() {
        // Never leave a device half configured, nor the sound stopped.
        for d in new {
            let _ = registry::deactivate(&root, d);
        }
        if let Ok(a) = Audio::open() {
            let _ = a.start();
        }
    }
    result
}

pub fn deactivate(devices: &[String]) -> Res<()> {
    let root = Root::machine();
    while_stopped(|| {
        devices.iter().try_for_each(|d| ctx("removing the device", registry::deactivate(&root, d)))
    })
}

pub fn uninstall() -> Res<()> {
    let root = Root::machine();
    let devices = registry::known_devices(&root);
    while_stopped(|| {
        for d in &devices {
            ctx("removing the device", registry::deactivate(&root, d))?;
        }
        ctx("unregistering the engine", registry::unregister(&root))?;
        let dir = install_dir();
        move_away(&dir.join("oxyvibe_apo.dll"));
        clean_old(&dir);
        // Folders are only removed when empty: nothing else is ever deleted.
        let _ = std::fs::remove_dir(&dir);
        let _ = dir.parent().map(std::fs::remove_dir);
        Ok(())
    })?;
    let data = link::default_dir();
    for f in std::fs::read_dir(&data).into_iter().flatten().flatten() {
        let p = f.path();
        if p.extension().is_some_and(|e| e == "oxv") || p.file_name().is_some_and(|n| n == "engine.log") {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::remove_dir(&data);
    Ok(())
}
