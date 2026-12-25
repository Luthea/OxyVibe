//! What the app asks Windows: output devices, language, administrator helper.
use oxyvibe_core::presets::Language;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_DeviceDesc};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, PROPERTYKEY};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_HWNDPREV,
    SW_HIDE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Registry form: `{xxxxxxxx-....}`
    pub guid: String,
    pub name: String,
    pub maker: String,
    pub default: bool,
}

pub fn init_com() {
    // Already initialised by the UI toolkit on the main thread: harmless.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

fn text(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let v = store.GetValue(key).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}
fn guid_of(d: &IMMDevice) -> Option<String> {
    unsafe {
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s?.rsplit('.').next().map(str::to_owned)
    }
}

/// Active outputs, default one first.
pub fn devices() -> Vec<Device> {
    let list = || -> windows::core::Result<Vec<Device>> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let default = e.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| guid_of(&d));
            let all = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut out = vec![];
            for i in 0..all.GetCount()? {
                let d = all.Item(i)?;
                let Some(guid) = guid_of(&d) else { continue };
                let store = d.OpenPropertyStore(STGM_READ)?;
                out.push(Device {
                    name: text(&store, &PKEY_Device_DeviceDesc).unwrap_or_else(|| "?".into()),
                    maker: text(&store, &PKEY_DeviceInterface_FriendlyName).unwrap_or_default(),
                    default: Some(&guid) == default.as_ref(),
                    guid,
                });
            }
            out.sort_by_key(|d| !d.default);
            Ok(out)
        }
    };
    list().unwrap_or_default()
}

/// The language chosen, or else the one of Windows (or of a developer).
pub fn is_french(chosen: Language) -> bool {
    match (chosen, std::env::var("OXYVIBE_LANG").as_deref()) {
        (Language::French, _) | (Language::Auto, Ok("fr")) => true,
        (Language::English, _) | (Language::Auto, Ok("en")) => false,
        _ => french(),
    }
}

fn french() -> bool {
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x0c }
}

/// How much of our main window the user can see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sight {
    /// Closed, minimised, on another desktop, or fully covered.
    Hidden,
    /// Visible, but another program is in use.
    Behind,
    Front,
}

fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4);
    }
    v != 0
}
fn frame(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, size_of::<RECT>() as u32);
    }
    r
}

/// Call it from the UI thread.
pub fn sight() -> Sight {
    unsafe extern "system" fn find(h: HWND, found: LPARAM) -> windows::core::BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && GetWindowTextLengthW(h) > 0 && !cloaked(h) {
                *(found.0 as *mut HWND) = h;
            }
        }
        true.into()
    }
    let mut ours = HWND::default();
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(find), LPARAM(&mut ours as *mut HWND as isize));
        if ours.is_invalid() {
            return Sight::Hidden;
        }
        // Points of our window not yet hidden by one placed above it.
        let r = frame(ours);
        let mut open: Vec<(i32, i32)> = (0..100)
            .map(|i| (r.left + (r.right - r.left) * (2 * (i % 10) + 1) / 20, r.top + (r.bottom - r.top) * (2 * (i / 10) + 1) / 20))
            .collect();
        let mut above = GetWindow(ours, GW_HWNDPREV).unwrap_or_default();
        while !above.is_invalid() && !open.is_empty() {
            let style = GetWindowLongW(above, GWL_EXSTYLE) as u32;
            // One can see through these, or they are only overlays.
            let clear = style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0;
            if !clear && IsWindowVisible(above).as_bool() && !IsIconic(above).as_bool() && !cloaked(above) {
                let c = frame(above);
                open.retain(|(x, y)| !(c.left..c.right).contains(x) || !(c.top..c.bottom).contains(y));
            }
            above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
        }
        match GetForegroundWindow() == ours {
            _ if open.is_empty() => Sight::Hidden,
            true => Sight::Front,
            false => Sight::Behind,
        }
    }
}

/// On battery, or Windows is saving energy.
pub fn saving_power() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_ok() && (s.ACLineStatus == 0 || s.SystemStatusFlag == 1) }
}

/// Removes Mica: the toolkit can only turn it on.
pub fn clear_mica() {
    unsafe extern "system" fn clear(h: HWND, _: LPARAM) -> windows::core::BOOL {
        // DWMSBT_NONE
        let none = 1i32;
        unsafe {
            let _ = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &none as *const i32 as *const _, 4);
        }
        true.into()
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(clear), LPARAM(0));
    }
}

/// Rounded corners for our windows without a title.
pub fn round_popups() {
    unsafe extern "system" fn round(h: HWND, _: LPARAM) -> windows::core::BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) == 0 {
                // DWMWCP_ROUND
                let wanted = 2i32;
                let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &wanted as *const i32 as *const _, 4);
            }
        }
        true.into()
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(round), LPARAM(0));
    }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
fn run_name() -> PCWSTR {
    if std::env::var_os("OXYVIBE_DATA").is_some() { w!("OxyVibe-test") } else { w!("OxyVibe") }
}

/// Does Windows start OxyVibe with the session?
pub fn startup() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, run_name(), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

/// For this user only, straight into the hidden icons. Also corrects the place
/// of the program after it was moved.
pub fn set_startup(on: bool) -> bool {
    match std::env::current_exe() {
        Ok(exe) => set_startup_of(on.then_some(exe)),
        Err(_) => false,
    }
}

/// `None`: no program is started.
pub fn set_startup_of(exe: Option<std::path::PathBuf>) -> bool {
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    unsafe {
        let Some(exe) = exe else {
            return !startup() || RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, run_name()).is_ok();
        };
        let line: Vec<u16> = format!("\"{}\" --tray\0", exe.display()).encode_utf16().collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, run_name(), REG_SZ.0, Some(line.as_ptr() as *const _), line.len() as u32 * 2).is_ok()
    }
}

/// The translucent Mica background exists since Windows 11.
pub fn has_mica() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut text = [0u16; 16];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    let build = String::from_utf16_lossy(&text);
    read.is_ok() && build.trim_end_matches('\0').parse::<u32>().is_ok_and(|b| b >= 22_621)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HelperResult {
    Done,
    /// The program was installed, not the engine.
    NoEngine,
    /// The user refused the administrator prompt.
    Refused,
    Failed,
}

/// Runs this same program as administrator and waits. Call it off the UI thread.
pub fn run_helper(args: &[String]) -> HelperResult {
    match std::env::current_exe() {
        Ok(exe) => run_helper_with(&exe, args),
        Err(_) => HelperResult::Failed,
    }
}

/// The same with another version of the program.
pub fn run_helper_with(exe: &std::path::Path, args: &[String]) -> HelperResult {
    // Developer pictures: nothing is done.
    match std::env::var("OXYVIBE_FAKE_SETUP").as_deref() {
        Ok("done") => return HelperResult::Done,
        Ok("partly") => return HelperResult::NoEngine,
        Ok(_) => return HelperResult::Failed,
        Err(_) => {}
    }
    let file = HSTRING::from(exe.as_os_str());
    let args = HSTRING::from(format!("--setup {}", args.join(" ")));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { HelperResult::Refused } else { HelperResult::Failed };
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        match code as i32 {
            0 => HelperResult::Done,
            oxyvibe_setup::ENGINE_FAILED => HelperResult::NoEngine,
            _ => HelperResult::Failed,
        }
    }
}
