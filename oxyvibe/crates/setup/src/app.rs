//! The program itself: folder, start menu, `.oxyvibe` files, list of
//! installed apps. Everything goes through a `Place`, so tests use a copy.
use crate::engine::{clean_old, move_away};
use crate::{ctx, Res};
use oxyvibe_core::registry::{delete_tree, Key, Root};
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{IShellLinkW, SHChangeNotify, ShellLink, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

pub const EXE: &str = "oxyvibe.exe";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\OxyVibe";
const EXTENSION: &str = r"SOFTWARE\Classes\.oxyvibe";
const KIND: &str = "OxyVibe.Preset";
const APP_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\oxyvibe.exe";
const LINK: &str = "OxyVibe.lnk";

fn folder(var: &str, other: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_else(|| other.into()))
}

pub fn program_dir() -> PathBuf {
    let base = std::env::var_os("ProgramW6432").map_or_else(|| folder("ProgramFiles", r"C:\Program Files"), PathBuf::from);
    base.join("OxyVibe")
}
pub fn installed_exe() -> PathBuf {
    program_dir().join(EXE)
}

pub struct Place {
    pub root: Root,
    pub dir: PathBuf,
    pub menu: PathBuf,
    pub desktop: PathBuf,
}

impl Place {
    pub fn real() -> Self {
        Self {
            root: Root::machine(),
            dir: program_dir(),
            menu: folder("ProgramData", r"C:\ProgramData").join(r"Microsoft\Windows\Start Menu\Programs"),
            desktop: folder("PUBLIC", r"C:\Users\Public").join("Desktop"),
        }
    }
}

fn shortcut(at: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

fn remove_file(f: &Path) -> Res<()> {
    match std::fs::remove_file(f) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", f.display())),
        _ => Ok(()),
    }
}

/// Also used to update: settings and presets are never touched.
pub fn install(p: &Place, from: &Path, desktop: bool) -> Res<()> {
    let exe = p.dir.join(EXE);
    ctx("program folder", std::fs::create_dir_all(&p.dir))?;
    if from != exe {
        // Complete copy first: the program in place is only touched afterwards.
        let fresh = exe.with_extension("new");
        let size = ctx("copying the program", std::fs::copy(from, &fresh))?;
        move_away(&exe);
        ctx("replacing the program", std::fs::rename(&fresh, &exe))?;
        clean_old(&p.dir);
        let k = ctx("list of apps", Key::create(&p.root, UNINSTALL))?;
        ctx("list of apps", k.set_dword("EstimatedSize", (size / 1024) as u32))?;
    }
    let path = exe.to_string_lossy();
    ctx("start menu", shortcut(&p.menu.join(LINK), &exe))?;
    if desktop {
        ctx("desktop", shortcut(&p.desktop.join(LINK), &exe))?;
    }
    let write = || -> std::io::Result<()> {
        let k = Key::create(&p.root, UNINSTALL)?;
        k.set_string("DisplayName", "OxyVibe")?;
        k.set_string("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        k.set_string("Publisher", "OxyVibe")?;
        k.set_string("DisplayIcon", &format!("{path},0"))?;
        k.set_string("InstallLocation", &p.dir.to_string_lossy())?;
        k.set_string("UninstallString", &format!("\"{path}\" --uninstall"))?;
        k.set_dword("NoModify", 1)?;
        k.set_dword("NoRepair", 1)?;
        Key::create(&p.root, EXTENSION)?.set_string("", KIND)?;
        let class = format!(r"SOFTWARE\Classes\{KIND}");
        Key::create(&p.root, &class)?.set_string("", "OxyVibe")?;
        Key::create(&p.root, &format!(r"{class}\DefaultIcon"))?.set_string("", &format!("{path},0"))?;
        Key::create(&p.root, &format!(r"{class}\shell\open\command"))?.set_string("", &format!("\"{path}\" \"%1\""))?;
        Key::create(&p.root, APP_PATH)?.set_string("", &path)
    };
    ctx("registering the program", write())?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

/// Only what we put there: the folder goes away only if it is empty.
pub fn remove(p: &Place) -> Res<()> {
    remove_file(&p.menu.join(LINK))?;
    remove_file(&p.desktop.join(LINK))?;
    let clean = || -> std::io::Result<()> {
        // Another program may have taken these files over.
        let ours = Key::read(&p.root, EXTENSION).and_then(|k| k.strings("")).ok().flatten();
        if ours.is_some_and(|v| v == [KIND]) {
            delete_tree(&p.root, EXTENSION)?;
        }
        delete_tree(&p.root, &format!(r"SOFTWARE\Classes\{KIND}"))?;
        delete_tree(&p.root, APP_PATH)
    };
    ctx("unregistering the program", clean())?;
    move_away(&p.dir.join(EXE));
    clean_old(&p.dir);
    // Still in use: Windows removes it at the next start.
    for f in std::fs::read_dir(&p.dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "old") {
            delete_later(&f.path());
        }
    }
    let _ = std::fs::remove_dir(&p.dir);
    // Last, so that a failure above can be tried again from Windows.
    ctx("list of apps", delete_tree(&p.root, UNINSTALL))?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

/// Needs the administrator.
pub fn delete_later(f: &Path) {
    unsafe {
        let _ = MoveFileExW(&HSTRING::from(f.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    #[test]
    fn installs_updates_and_leaves_nothing() {
        let base = std::env::temp_dir().join(format!("oxyvibe-install-{}", std::process::id()));
        let prefix = format!(r"Software\OxyVibe-tests-install-{}\", std::process::id());
        let p = Place {
            root: Root { hive: HKEY_CURRENT_USER, prefix: prefix.clone() },
            dir: base.join("Program é"),
            menu: base.join("menu"),
            desktop: base.join("desktop"),
        };
        for d in [&p.menu, &p.desktop] {
            std::fs::create_dir_all(d).unwrap();
        }
        let from = base.join("OxyVibe-Installer.exe");
        for version in ["one", "two!"] {
            std::fs::write(&from, version).unwrap();
            install(&p, &from, true).unwrap();
            assert_eq!(std::fs::read_to_string(p.dir.join(EXE)).unwrap(), version);
        }
        assert!(p.menu.join(LINK).exists() && p.desktop.join(LINK).exists());
        let read = |path: &str| Key::read(&p.root, path).unwrap().strings("").unwrap().unwrap().remove(0);
        assert_eq!(read(EXTENSION), KIND);
        let exe = p.dir.join(EXE);
        assert_eq!(read(r"SOFTWARE\Classes\OxyVibe.Preset\shell\open\command"), format!("\"{}\" \"%1\"", exe.display()));

        // A file that is not ours must survive, and so must its folder.
        std::fs::write(p.dir.join("notes.txt"), "mine").unwrap();
        remove(&p).unwrap();
        assert!(!exe.exists() && p.dir.join("notes.txt").exists());
        assert!(!p.menu.join(LINK).exists() && !p.desktop.join(LINK).exists());
        for path in [EXTENSION, UNINSTALL, APP_PATH, r"SOFTWARE\Classes\OxyVibe.Preset"] {
            assert!(Key::read(&p.root, path).is_err(), "{path}");
        }
        // Twice is harmless.
        std::fs::remove_file(p.dir.join("notes.txt")).unwrap();
        remove(&p).unwrap();
        assert!(!p.dir.exists());
        std::fs::remove_dir_all(&base).unwrap();
        delete_tree(&Root { hive: HKEY_CURRENT_USER, prefix: String::new() }, prefix.trim_end_matches('\\')).unwrap();
    }
}
