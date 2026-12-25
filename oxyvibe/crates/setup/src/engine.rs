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

struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

impl Service {
    fn open(manager: &Service, name: &str, rights: u32) -> Res<Self> {
        ctx(name, unsafe { OpenServiceW(manager.0, &HSTRING::from(name), rights) }).map(Self)
    }
    fn wait(&self, want: SERVICE_STATUS_CURRENT_STATE) -> Res<()> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut st = SERVICE_STATUS::default();
        while Instant::now() < end {
            ctx("service state", unsafe { QueryServiceStatus(self.0, &mut st) })?;
            if st.dwCurrentState == want {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("no answer in time".into())
    }
    fn stop(&self) -> Res<()> {
        let mut st = SERVICE_STATUS::default();
        match unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut st) } {
            Err(e) if e.code() != ERROR_SERVICE_NOT_ACTIVE.to_hresult() => Err(e.to_string()),
            _ => self.wait(SERVICE_STOPPED),
        }
    }
    fn start(&self) -> Res<()> {
        match unsafe { StartServiceW(self.0, None) } {
            Err(e) if e.code() != ERROR_SERVICE_ALREADY_RUNNING.to_hresult() => Err(e.to_string()),
            _ => self.wait(SERVICE_RUNNING),
        }
    }
    /// Running services that need this one, in the order in which to stop them.
    fn users(&self) -> Res<Vec<String>> {
        let (mut bytes, mut count) = (0, 0);
        unsafe {
            // Fails on purpose when there are some: it only tells the size.
            let _ = EnumDependentServicesW(self.0, SERVICE_ACTIVE, None, 0, &mut bytes, &mut count);
            if bytes == 0 {
                return Ok(vec![]);
            }
            let room = bytes as usize / size_of::<ENUM_SERVICE_STATUSW>() + 1;
            let mut list = vec![ENUM_SERVICE_STATUSW::default(); room];
            let size = (room * size_of::<ENUM_SERVICE_STATUSW>()) as u32;
            ctx("services using the sound", EnumDependentServicesW(self.0, SERVICE_ACTIVE, Some(list.as_mut_ptr()), size, &mut bytes, &mut count))?;
            Ok(list[..count as usize].iter().filter_map(|s| s.lpServiceName.to_string().ok()).collect())
        }
    }
}

const AUDIO: &str = "Audiosrv";

fn manager() -> Res<Service> {
    ctx("service manager", unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }).map(Service)
}

/// Stops Windows Audio, and before it the services that use it: those of sound
/// card makers do. `stopped` receives them, to start them again.
fn stop_audio(manager: &Service, stopped: &mut Vec<String>) -> Res<()> {
    let audio = Service::open(manager, AUDIO, SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_ENUMERATE_DEPENDENTS)?;
    let mut last = Ok(());
    // One of them may come back in between.
    for _ in 0..3 {
        for name in audio.users()? {
            let user = Service::open(manager, &name, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
            if !stopped.contains(&name) {
                stopped.push(name.clone());
            }
            ctx(&format!("stopping {name}"), user.stop())?;
        }
        last = ctx("stopping Windows Audio", audio.stop());
        if last.is_ok() {
            break;
        }
    }
    last
}

fn start_audio(manager: &Service, stopped: &[String]) -> Res<()> {
    let start = |name: &str| Service::open(manager, name, SERVICE_START | SERVICE_QUERY_STATUS).and_then(|s| s.start());
    ctx("starting Windows Audio", start(AUDIO))?;
    for name in stopped.iter().rev() {
        // The sound works without them: noted, but not a failure.
        if let Err(e) = start(name) {
            crate::note(&format!("starting {name}: {e}"));
        }
    }
    Ok(())
}

/// Runs `work` while the sound is stopped, and always starts it again.
fn while_stopped(work: impl FnOnce() -> Res<()>) -> Res<()> {
    let manager = manager()?;
    let mut stopped = vec![];
    let result = stop_audio(&manager, &mut stopped).and_then(|_| work());
    let restarted = start_audio(&manager, &stopped);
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
        if let Ok(m) = manager() {
            let _ = start_audio(&m, &[]);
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
    let _ = std::fs::remove_file(crate::log_file());
    let _ = data.parent().map(std::fs::remove_dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only: nothing is stopped.
    #[test]
    fn finds_the_services_that_use_the_sound() {
        let m = manager().unwrap();
        let read = SERVICE_QUERY_STATUS | SERVICE_ENUMERATE_DEPENDENTS;
        // Windows Audio itself always depends on this one.
        let users = Service::open(&m, "AudioEndpointBuilder", read).unwrap().users().unwrap();
        assert!(users.iter().any(|u| u.eq_ignore_ascii_case(AUDIO)), "{users:?}");
        let audio = Service::open(&m, AUDIO, read).unwrap().users().unwrap();
        println!("using the sound: {audio:?}");
        assert!(!audio.iter().any(|u| u.eq_ignore_ascii_case(AUDIO)));
    }
}