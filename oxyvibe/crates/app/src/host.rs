//! What stays when the window is closed: icon near the clock, global shortcuts,
//! notifications, and messages from a second launch. It runs in its own thread,
//! with an invisible window that receives all of it.
use crate::shortcut::Shortcut;
use futures::channel::mpsc::UnboundedSender;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_ICON: u32 = WM_APP + 1;
const WM_REFRESH: u32 = WM_APP + 2;
const WM_STOP: u32 = WM_APP + 3;
const WM_LEAVE: u32 = WM_APP + 4;
const COPY_ID: usize = 0x4F58_5956;
/// Lengths accepted from another process.
const MAX_ARGS: u32 = 64 * 1024;

/// Where the icon was clicked, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    /// Free part of that screen: left, top, right, bottom.
    pub area: [i32; 4],
    pub scale: f32,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Launched again, maybe with files.
    Open(Vec<PathBuf>),
    Icon(Spot),
    MenuOpen,
    MenuPower,
    MenuQuit,
    Shortcut(usize),
    /// Another program already uses it.
    ShortcutTaken(usize),
    NoticeClicked,
    /// The installer needs our file.
    Leave,
}

#[derive(Default)]
pub struct Wanted {
    pub icon: bool,
    /// Tick of the menu.
    pub power: bool,
    pub shortcuts: Vec<Option<Shortcut>>,
    /// Title and text, shown once.
    pub notice: Option<(String, String)>,
    pub open_label: &'static str,
    pub power_label: &'static str,
    pub quit_label: &'static str,
}

struct State {
    wanted: Arc<Mutex<Wanted>>,
    events: UnboundedSender<Event>,
    shown: bool,
    /// Registered now.
    shortcuts: Vec<Option<Shortcut>>,
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct Host {
    wanted: Arc<Mutex<Wanted>>,
    window: isize,
}

fn lock(w: &Mutex<Wanted>) -> MutexGuard<'_, Wanted> {
    w.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tests on another data folder never talk to the real app.
fn class_name() -> HSTRING {
    match std::env::var("OXYVIBE_DATA") {
        Ok(d) => {
            let sum = d.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
            HSTRING::from(format!("OxyVibeHost-{sum:08x}"))
        }
        Err(_) => HSTRING::from("OxyVibeHost"),
    }
}

/// Gives the files to an OxyVibe already open. False if there is none.
pub fn hand_over(files: &[PathBuf]) -> bool {
    unsafe {
        let Ok(window) = FindWindowW(&class_name(), PCWSTR::null()) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        // It may come to the front in our place.
        let _ = AllowSetForegroundWindow(pid);
        let text = files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>().join("\n");
        let data = COPYDATASTRUCT { dwData: COPY_ID, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
        let mut answer = 0usize;
        let sent = SendMessageTimeoutW(window, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 4000, Some(&mut answer));
        sent.0 != 0 && answer == 1
    }
}

/// Asks an open OxyVibe to leave, and waits a little for it.
pub fn close_other() {
    unsafe {
        for _ in 0..50 {
            let Ok(window) = FindWindowW(&class_name(), PCWSTR::null()) else { return };
            let _ = PostMessageW(Some(window), WM_LEAVE, WPARAM(0), LPARAM(0));
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

impl Host {
    pub fn start(events: UnboundedSender<Event>) -> Self {
        let wanted = Arc::new(Mutex::new(Wanted::default()));
        let theirs = wanted.clone();
        let (tell, window) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("host".into()).spawn(move || unsafe {
            let state = State {
                wanted: theirs,
                events,
                shown: false,
                shortcuts: vec![],
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            };
            STATE.with(|s| s.replace(Some(state)));
            let class = class_name();
            let module = GetModuleHandleW(None).unwrap_or_default();
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            });
            let made = CreateWindowExW(WS_EX_TOOLWINDOW, &class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None);
            let _ = tell.send(made.as_ref().map_or(0, |h| h.0 as isize));
            if made.is_err() {
                return;
            }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        });
        Self { wanted, window: window.recv().unwrap_or(0) }
    }

    pub fn update(&self, change: impl FnOnce(&mut Wanted)) {
        change(&mut lock(&self.wanted));
        unsafe {
            let _ = PostMessageW(Some(HWND(self.window as *mut _)), WM_REFRESH, WPARAM(0), LPARAM(0));
        }
    }

    /// Removes the icon: otherwise Windows shows it until the mouse passes over.
    pub fn stop(&self) {
        unsafe {
            SendMessageTimeoutW(HWND(self.window as *mut _), WM_STOP, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
}

fn send(e: Event) {
    STATE.with(|s| {
        if let Some(s) = &*s.borrow() {
            let _ = s.events.unbounded_send(e);
        }
    });
}

fn copy_text(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    let mut n = 0;
    for c in text.chars() {
        let mut two = [0; 2];
        let units = c.encode_utf16(&mut two);
        if n + units.len() > room {
            break;
        }
        to[n..n + units.len()].copy_from_slice(units);
        n += units.len();
    }
    to[n] = 0;
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

/// Brings icon, shortcuts and notification to what is wanted.
unsafe fn refresh(window: HWND, s: &mut State) {
    let (icon, shortcuts, notice) = {
        let mut w = lock(&s.wanted);
        (w.icon, w.shortcuts.clone(), w.notice.take())
    };
    let mut data = icon_data(window);
    if icon && !s.shown {
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_ICON;
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let module = GetModuleHandleW(None).unwrap_or_default();
        // Number 1: the icon of the program.
        let image = LoadImageW(Some(module.into()), PCWSTR(1 as *const u16), IMAGE_ICON, cx, cy, LR_SHARED);
        data.hIcon = image.map(|h| HICON(h.0)).unwrap_or_default();
        copy_text(&mut data.szTip, "OxyVibe");
        s.shown = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    } else if !icon && s.shown {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        s.shown = false;
    }
    if let (Some((title, text)), true) = (notice, s.shown) {
        let mut data = icon_data(window);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_USER | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        copy_text(&mut data.szInfoTitle, &title);
        copy_text(&mut data.szInfo, &text);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
    if shortcuts != s.shortcuts {
        for i in 0..s.shortcuts.len() {
            let _ = UnregisterHotKey(Some(window), i as i32 + 1);
        }
        for (i, k) in shortcuts.iter().enumerate() {
            let Some(k) = k else { continue };
            let mods = HOT_KEY_MODIFIERS(k.modifiers as u32) | MOD_NOREPEAT;
            if RegisterHotKey(Some(window), i as i32 + 1, mods, k.key as u32).is_err() {
                let _ = s.events.unbounded_send(Event::ShortcutTaken(i));
            }
        }
        s.shortcuts = shortcuts;
    }
}

unsafe fn spot(x: i32, y: i32) -> Spot {
    let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(monitor, &mut info);
    let (mut dpi, mut other) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
    let r = info.rcWork;
    Spot { x, y, area: [r.left, r.top, r.right, r.bottom], scale: dpi as f32 / 96.0 }
}

/// Runs its own message loop: the state must not be borrowed here.
unsafe fn menu(window: HWND, x: i32, y: i32) {
    let Some((power, labels)) = STATE.with(|s| {
        s.borrow().as_ref().map(|s| {
            let w = lock(&s.wanted);
            (w.power, [w.open_label, w.power_label, w.quit_label].map(HSTRING::from))
        })
    }) else {
        return;
    };
    let Ok(m) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(m, MF_STRING, 1, &labels[0]);
    let _ = AppendMenuW(m, if power { MF_STRING | MF_CHECKED } else { MF_STRING }, 2, &labels[1]);
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(m, MF_STRING, 3, &labels[2]);
    let _ = SetMenuDefaultItem(m, 1, 0);
    // Without this, a click elsewhere would not close the menu.
    let _ = SetForegroundWindow(window);
    let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, None, window, None);
    let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(m);
    match chosen.0 {
        1 => send(Event::MenuOpen),
        2 => send(Event::MenuPower),
        3 => send(Event::MenuQuit),
        _ => {}
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let with_state = |f: &mut dyn FnMut(&mut State)| {
        STATE.with(|s| {
            // Busy only if Windows calls back in the middle of a refresh.
            if let Ok(mut s) = s.try_borrow_mut() {
                if let Some(s) = s.as_mut() {
                    f(s);
                }
            }
        })
    };
    match message {
        WM_REFRESH => with_state(&mut |s| refresh(window, s)),
        WM_STOP => with_state(&mut |s| {
            lock(&s.wanted).icon = false;
            refresh(window, s);
        }),
        WM_LEAVE => send(Event::Leave),
        WM_HOTKEY => send(Event::Shortcut((w.0 as usize).wrapping_sub(1))),
        WM_ICON => {
            let (x, y) = ((w.0 & 0xffff) as i16 as i32, (w.0 >> 16 & 0xffff) as i16 as i32);
            match l.0 as u32 & 0xffff {
                NIN_SELECT => send(Event::Icon(spot(x, y))),
                // Keyboard: space or enter.
                n if n == NIN_SELECT + 1 => send(Event::Icon(spot(x, y))),
                WM_CONTEXTMENU => menu(window, x, y),
                NIN_BALLOONUSERCLICK => send(Event::NoticeClicked),
                _ => {}
            }
        }
        WM_COPYDATA => {
            let data = &*(l.0 as *const COPYDATASTRUCT);
            if data.dwData != COPY_ID || data.cbData > MAX_ARGS {
                return LRESULT(0);
            }
            let bytes = if data.cbData == 0 { &[][..] } else { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
            let files = String::from_utf8_lossy(bytes).lines().filter(|f| !f.is_empty()).map(PathBuf::from).collect();
            send(Event::Open(files));
            return LRESULT(1);
        }
        _ => {
            // Explorer was restarted: its icons are gone.
            let mut again = false;
            with_state(&mut |s| {
                if message == s.taskbar_created && s.taskbar_created != 0 {
                    (s.shown, again) = (false, true);
                    refresh(window, s);
                }
            });
            if !again {
                return DefWindowProcW(window, message, w, l);
            }
        }
    }
    LRESULT(0)
}
