//! Updates: asks GitHub for the last release, and installs it in one click.
//! This is the only thing for which OxyVibe uses the internet.
use crate::look::*;
use crate::ui::{bright, icon, pill};
use crate::*;
use gpui::prelude::*;
use oxyvibe_setup::app::installed_exe;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// "owner/name" on GitHub; empty while the project is not published.
const REPO: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/repository.txt"));
const FILE: &str = "OxyVibe-Installer.exe";
const MAX_FILE: usize = 150 * 1024 * 1024;
/// Half-seconds during which the small window stays.
const CARD_LIFE: u32 = 50;

pub fn repository() -> Option<&'static str> {
    if std::env::var_os("OXYVIBE_FAKE_UPDATE").is_some() {
        return Some("test/test");
    }
    Some(REPO.trim()).filter(|r| !r.is_empty())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    url: String,
    /// SHA-256 given by GitHub, in lower case.
    digest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Unknown,
    Checking,
    UpToDate,
    Available(Release),
    Installing(Release),
    /// GitHub could not be reached.
    Offline,
}

/// Numbers of "v1.2.3"; anything after them (like "-beta") is ignored.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+']).next()?;
    let mut out = [0; 3];
    for (i, part) in v.split('.').enumerate() {
        *out.get_mut(i)? = part.parse().ok()?;
    }
    Some(out)
}

/// `Ok(None)` when there is nothing newer.
fn read_release(json: &[u8], repo: &str, now: &str) -> Result<Option<Release>, &'static str> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|_| "unreadable answer")?;
    let text = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let tag = text(&v, "tag_name");
    let (Some(new), Some(old)) = (numbers(&tag), numbers(now)) else { return Err("unknown version") };
    if new <= old {
        return Ok(None);
    }
    let files = v["assets"].as_array().cloned().unwrap_or_default();
    let file = files.iter().find(|a| text(a, "name") == FILE).ok_or("no installer in this release")?;
    let url = text(file, "browser_download_url");
    // Never from anywhere else than the project itself.
    if !url.to_lowercase().starts_with(&format!("https://github.com/{repo}/releases/download/").to_lowercase()) {
        return Err("unexpected address");
    }
    let digest = text(file, "digest").to_lowercase();
    let digest = digest.strip_prefix("sha256:").filter(|d| d.len() == 64).ok_or("no fingerprint")?.to_owned();
    let version = new.map(|n| n.to_string()).join(".");
    let notes: String = text(&v, "body").chars().filter(|c| *c != '\r').take(400).collect();
    Ok(Some(Release { version, notes, url, digest }))
}

fn sha256(data: &[u8]) -> Option<String> {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out).ok().ok()? };
    Some(out.iter().map(|b| format!("{b:02x}")).collect())
}

struct Web(*mut core::ffi::c_void);
impl Drop for Web {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Encrypted, certificate checked by Windows, proxy of the system.
fn get(url: &str, limit: usize, progress: &AtomicU32) -> Option<Vec<u8>> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let handle = |h: *mut core::ffi::c_void| (!h.is_null()).then_some(Web(h));
    unsafe {
        let agent = HSTRING::from(if cfg!(test) { "update-check".to_owned() } else { format!("OxyVibe/{VERSION}") });
        let none = PCWSTR::null();
        let session = handle(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000).ok()?;
        let server = handle(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let path = HSTRING::from(format!("/{path}"));
        let request = handle(WinHttpOpenRequest(server.0, windows::core::w!("GET"), &path, none, none, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let number = |what: u32| {
            let (mut v, mut size) = (0u32, 4u32);
            let read = WinHttpQueryHeaders(
                request.0,
                what | WINHTTP_QUERY_FLAG_NUMBER,
                none,
                Some(&mut v as *mut u32 as *mut _),
                &mut size,
                std::ptr::null_mut(),
            );
            read.is_ok().then_some(v)
        };
        if number(WINHTTP_QUERY_STATUS_CODE)? != 200 {
            return None;
        }
        let total = number(WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as usize;
        let mut out = vec![];
        let mut part = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, part.as_mut_ptr() as *mut _, part.len() as u32, &mut n).ok()?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&part[..n as usize]);
            if out.len() > limit {
                return None;
            }
            if let Some(percent) = (out.len() * 100).checked_div(total) {
                progress.store(percent.min(100) as u32, Ordering::Relaxed);
            }
        }
        (total == 0 || total == out.len()).then_some(out)
    }
}

fn look_for_release(repo: &str) -> State {
    // Developer pictures, without the internet.
    if let Ok(v) = std::env::var("OXYVIBE_FAKE_UPDATE") {
        let notes = "Nouveaux préréglages et corrections.".to_owned();
        return State::Available(Release { version: v, notes, url: String::new(), digest: String::new() });
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let Some(answer) = get(&url, 4 * 1024 * 1024, &AtomicU32::new(0)) else { return State::Offline };
    match read_release(&answer, repo, VERSION) {
        Ok(Some(r)) => State::Available(r),
        Ok(None) => State::UpToDate,
        Err(_) => State::Offline,
    }
}

/// The complete installer, only if it is exactly the published one.
fn download(r: &Release, progress: &AtomicU32) -> Option<PathBuf> {
    let data = get(&r.url, MAX_FILE, progress)?;
    if sha256(&data)? != r.digest {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("OxyVibe-update-{}", r.version));
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(FILE);
    std::fs::write(&file, data).ok()?;
    Some(file)
}

impl Oxy {
    /// At launch, then once a day.
    pub fn watch_updates(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            loop {
                let alive = this.update(cx, |me, cx| {
                    if me.memory.updates {
                        me.check_updates(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(24 * 3600)).await;
            }
        })
        .detach();
    }

    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = repository() else { return };
        if matches!(self.update, State::Checking | State::Installing(_)) {
            return;
        }
        self.update = State::Checking;
        let job = cx.background_executor().spawn(async move { look_for_release(repo) });
        cx.spawn(async move |this, cx| {
            let found = job.await;
            let _ = this.update(cx, |me, cx| {
                if let State::Available(r) = &found {
                    me.card = CARD_LIFE;
                    // Without a window, a notification instead.
                    if cx.windows().is_empty() {
                        me.notice(me.t.update_found, format!("OxyVibe {}. {}", r.version, me.t.update_click));
                    }
                }
                me.update = found;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        let State::Available(r) = self.update.clone() else { return };
        self.update = State::Installing(r.clone());
        self.progress.store(0, Ordering::Relaxed);
        self.card = CARD_LIFE;
        let progress: Arc<AtomicU32> = self.progress.clone();
        // The engine is refreshed too, on the outputs that use it.
        let root = Root::machine();
        let mut args = vec!["install".to_owned()];
        args.extend(registry::known_devices(&root).into_iter().filter(|d| registry::is_active(&root, d)));
        let here = std::env::current_exe().is_ok_and(|e| e == installed_exe());
        let wanted = r.clone();
        let job = cx.background_executor().spawn(async move {
            let file = download(&wanted, &progress)?;
            if !here {
                // Never installed: let the user choose, as the first time.
                let opened = std::process::Command::new(&file).spawn().is_ok();
                return Some((opened, HelperResult::Done));
            }
            Some((false, system::run_helper_with(&file, &args)))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |me, cx| {
                match result {
                    Some((true, _)) => cx.quit(),
                    Some((_, HelperResult::Done | HelperResult::NoEngine)) => {
                        // It waits for us to leave.
                        let _ = std::process::Command::new(installed_exe()).arg("--after-update").spawn();
                        cx.quit();
                    }
                    Some((_, HelperResult::Refused)) => me.say(me.t.refused, true),
                    _ => me.say(me.t.update_failed, true),
                }
                me.update = State::Available(r);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Small window at the bottom right, for a moment.
    pub fn update_card(&self, th: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (r, busy) = match &self.update {
            State::Available(r) if self.card > 0 => (r, false),
            State::Installing(r) => (r, true),
            _ => None?,
        };
        let t = self.t;
        let percent = self.progress.load(Ordering::Relaxed);
        let notes = r.notes.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim_start_matches(['#', '-', '*', ' ']).to_owned();
        Some(
            div()
                .absolute()
                .right(px(20.))
                .bottom(px(20.))
                .w(px(330.))
                .p_4()
                .occlude()
                .rounded(px(th.round))
                .bg(rgba(th.card))
                .border_1()
                .border_color(rgba(th.neon[1]))
                .shadow(vec![halo(0x000000ff, 0.45, 30.)])
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon("\u{E896}", 14.).text_color(rgba(th.neon[1])))
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} : {}", t.update_found, r.version))),
                )
                .when(!notes.is_empty(), |s| s.child(div().text_xs().text_color(rgba(th.dim)).child(notes)))
                .child(if busy {
                    div().text_xs().text_color(rgba(th.neon[2])).child(match percent {
                        100 => t.working.to_owned(),
                        p => format!("{} {p} %", t.update_loading),
                    })
                } else {
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_1()
                        .child(pill("update-later", t.update_later, th).on_click(cx.listener(|me, _, _, cx| {
                            me.card = 0;
                            cx.notify();
                        })))
                        .child(
                            bright(pill("update-now", t.setup_go, th), th.neon[1], th)
                                .on_click(cx.listener(|me, _, _, cx| me.install_update(cx))),
                        )
                }),
        )
    }

    /// Lines of the settings panel.
    pub fn update_settings(&self, th: Theme, cx: &mut Context<Self>) -> Option<Div> {
        repository()?;
        let t = self.t;
        let flip: ui::Click = Box::new(|me, _, _| {
            me.memory.updates = !me.memory.updates;
            me.remember();
        });
        let status = match &self.update {
            State::Unknown => String::new(),
            State::Checking => t.update_checking.into(),
            State::UpToDate => t.update_none.into(),
            State::Available(r) | State::Installing(r) => format!("{} : {}", t.update_found, r.version),
            State::Offline => t.update_offline.into(),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.switch("updates", t.updates, self.memory.updates, flip, th, cx))
                .child(
                    div()
                        .pl(px(42.))
                        .flex()
                        .gap_3()
                        .text_xs()
                        .child(div().text_color(rgba(th.dim)).child(format!("OxyVibe {VERSION}")))
                        .child(
                            div()
                                .id("update-check")
                                .cursor_pointer()
                                .text_color(rgba(th.neon[1]))
                                .child(if status.is_empty() { t.update_check.to_owned() } else { status })
                                .on_click(cx.listener(|me, _, _, cx| {
                                    if matches!(me.update, State::Available(_)) {
                                        me.panel = None;
                                        me.card = CARD_LIFE;
                                        cx.notify();
                                    } else {
                                        me.check_updates(cx);
                                    }
                                })),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{get, numbers, read_release, sha256, AtomicU32};

    const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn answer(tag: &str, url: &str, digest: &str) -> Vec<u8> {
        format!(
            r#"{{"tag_name":"{tag}","body":"Notes","assets":[{{"name":"other.zip"}},{{"name":"OxyVibe-Installer.exe","browser_download_url":"{url}","digest":"{digest}"}}]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn versions() {
        assert!(numbers("v1.10.0") > numbers("1.9.9"));
        assert!(numbers("v1.0") > numbers("0.9.0"));
        assert_eq!(numbers("v1.2.3-beta"), Some([1, 2, 3]));
        assert_eq!(numbers("nightly"), None);
        assert_eq!(numbers("1.2.3.4"), None);
    }

    #[test]
    fn only_trusted_releases() {
        let good = "https://github.com/me/OxyVibe/releases/download/v1.0.0/OxyVibe-Installer.exe";
        let digest = format!("sha256:{DIGEST}");
        let read = |a: Vec<u8>| read_release(&a, "me/OxyVibe", "0.9.0");
        let r = read(answer("v1.0.0", good, &digest)).unwrap().unwrap();
        assert_eq!((r.version.as_str(), r.digest.as_str()), ("1.0.0", DIGEST));
        // Same or older: nothing to do.
        assert_eq!(read(answer("v0.9.0", good, &digest)), Ok(None));
        // From elsewhere, without fingerprint, or damaged: refused.
        for url in ["https://evil.example/OxyVibe-Installer.exe", "https://github.com/other/OxyVibe/releases/download/v1/x", "http://github.com/me/OxyVibe/releases/download/v1/x"] {
            assert!(read(answer("v1.0.0", url, &digest)).is_err(), "{url}");
        }
        assert!(read(answer("v1.0.0", good, "")).is_err());
        assert!(read(b"<html>".to_vec()).is_err());
    }

    /// Real download, compared with the fingerprint GitHub gives:
    /// `cargo test -p oxyvibe reaches_github -- --ignored`
    #[test]
    #[ignore = "uses the internet"]
    fn reaches_github() {
        let none = AtomicU32::new(0);
        let answer = get("https://api.github.com/repos/cli/cli/releases/latest", 4 << 20, &none).expect("answer");
        let v: serde_json::Value = serde_json::from_slice(&answer).unwrap();
        let small = v["assets"].as_array().unwrap().iter().min_by_key(|a| a["size"].as_u64()).unwrap();
        let data = get(small["browser_download_url"].as_str().unwrap(), 1 << 20, &none).expect("file");
        assert_eq!(data.len() as u64, small["size"].as_u64().unwrap());
        assert_eq!(format!("sha256:{}", sha256(&data).unwrap()), small["digest"].as_str().unwrap());
        // Too big, missing, or not encrypted: nothing.
        assert!(get("https://api.github.com/repos/cli/cli/releases/latest", 100, &none).is_none());
        assert!(get("https://api.github.com/repos/cli/cli/no-such-page", 4 << 20, &none).is_none());
        assert!(get("http://api.github.com/", 4 << 20, &none).is_none());
    }

    #[test]
    fn fingerprint() {
        assert_eq!(sha256(b"abc").as_deref(), Some(DIGEST));
    }
}
