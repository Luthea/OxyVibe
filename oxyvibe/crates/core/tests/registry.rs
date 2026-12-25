//! Runs on a private branch of the current user's registry, never on the real devices.
use oxyvibe_core::registry::*;
use oxyvibe_core::{ENGINE_CLSID, ENGINE_MODE_CLSID};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const DEV: &str = "{efe3176f-15b8-4b35-9184-8bacfb953d24}";

fn fx() -> String {
    format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{DEV}\FxProperties")
}
fn effect(n: u32) -> String {
    format!("{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},{n}")
}
fn modes(n: u32) -> String {
    format!("{{d3993a3f-99c2-4402-b5ec-a92a0367664b}},{n}")
}

struct Sandbox(Root);
impl Sandbox {
    fn new(name: &str) -> Self {
        let prefix = format!(r"Software\OxyVibe-tests-{}-{name}\", std::process::id());
        Self(Root { hive: HKEY_CURRENT_USER, prefix })
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let prefix = self.0.prefix.trim_end_matches('\\').to_owned();
        let _ = delete_tree(&Root { hive: HKEY_CURRENT_USER, prefix: String::new() }, &prefix);
    }
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}
fn snapshot(root: &Root) -> Vec<Option<Vec<String>>> {
    let k = Key::read(root, &fx()).unwrap();
    [effect(5), effect(6), effect(7), effect(13), effect(14), effect(15), modes(5), modes(6), modes(7)]
        .iter()
        .map(|n| k.strings(n).unwrap())
        .collect()
}

#[test]
fn realtek_style_device_keeps_vendor_effects_and_is_restored() {
    let s = Sandbox::new("realtek");
    let k = Key::create(&s.0, &fx()).unwrap();
    k.set_list(&effect(13), &list(&["{S}"])).unwrap();
    k.set_list(&effect(14), &list(&["{M}"])).unwrap();
    k.set_list(&effect(15), &list(&["{E1}", "{E2}"])).unwrap();
    for n in [5, 6, 7] {
        k.set_list(&modes(n), &list(&["{default}"])).unwrap();
    }
    let before = snapshot(&s.0);
    assert!(!is_active(&s.0, DEV));
    activate(&s.0, DEV).unwrap();
    activate(&s.0, DEV).unwrap(); // twice must not duplicate
    assert!(is_active(&s.0, DEV));
    assert_eq!(k.strings(&effect(13)).unwrap().unwrap(), list(&["{S}"]));
    assert_eq!(k.strings(&effect(14)).unwrap().unwrap(), list(&["{M}", ENGINE_MODE_CLSID]));
    assert_eq!(k.strings(&effect(15)).unwrap().unwrap(), list(&["{E1}", "{E2}", ENGINE_CLSID]));
    assert_eq!(known_devices(&s.0), list(&[DEV]));
    deactivate(&s.0, DEV).unwrap();
    assert_eq!(snapshot(&s.0), before);
    assert!(known_devices(&s.0).is_empty());
    deactivate(&s.0, DEV).unwrap(); // harmless when absent
}

#[test]
fn older_style_device_is_converted_then_restored() {
    let s = Sandbox::new("older");
    let k = Key::create(&s.0, &fx()).unwrap();
    k.set_string(&effect(5), "{S}").unwrap();
    k.set_string(&effect(6), "{M}").unwrap();
    let before = snapshot(&s.0);
    activate(&s.0, DEV).unwrap();
    assert_eq!(k.strings(&effect(13)).unwrap().unwrap(), list(&["{S}"]));
    assert_eq!(k.strings(&effect(14)).unwrap().unwrap(), list(&["{M}", ENGINE_MODE_CLSID]));
    assert_eq!(k.strings(&effect(15)).unwrap().unwrap(), list(&[ENGINE_CLSID]));
    assert_eq!(k.strings(&modes(7)).unwrap().unwrap().len(), 1);
    activate(&s.0, DEV).unwrap();
    deactivate(&s.0, DEV).unwrap();
    assert_eq!(snapshot(&s.0), before);
}

#[test]
fn driver_update_while_active_is_respected() {
    let s = Sandbox::new("update");
    let k = Key::create(&s.0, &fx()).unwrap();
    k.set_list(&effect(15), &list(&["{OLD}"])).unwrap();
    activate(&s.0, DEV).unwrap();
    k.set_list(&effect(15), &list(&["{NEW}", ENGINE_CLSID])).unwrap();
    deactivate(&s.0, DEV).unwrap();
    assert_eq!(k.strings(&effect(15)).unwrap().unwrap(), list(&["{NEW}"]));
}

#[test]
fn registration_is_complete_and_removable() {
    let s = Sandbox::new("register");
    let dll = r"C:\Program Files\OxyVibe\engine\oxyvibe_apo.dll";
    assert!(registered_dll(&s.0).is_none());
    register(&s.0, dll).unwrap();
    assert_eq!(registered_dll(&s.0).unwrap(), dll);
    unregister(&s.0).unwrap();
    assert!(registered_dll(&s.0).is_none());
}

#[test]
fn bad_device_ids_are_refused() {
    let s = Sandbox::new("bad");
    for id in ["", "{}", "{efe3176f-15b8-4b35-9184-8bacfb953d2/}", "{\u{e9}fe3176f-15b8-4b35-9184-8bacfb953d2}"] {
        assert!(activate(&s.0, id).is_err() && deactivate(&s.0, id).is_err());
    }
    assert!(activate(&s.0, DEV).is_err(), "unknown device");
}
