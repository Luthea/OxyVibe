//! Global keyboard shortcuts: which key was pressed, and how to name it.
use gpui::Keystroke;
pub use oxyvibe_core::presets::Shortcut;
use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, VkKeyScanW, MAPVK_VK_TO_CHAR};

const ALT: u8 = 1;
const CTRL: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;

/// Name given by the toolkit, Windows code, French, English.
const NAMED: [(&str, u16, &str, &str); 13] = [
    ("space", 0x20, "Espace", "Space"),
    ("pageup", 0x21, "Page préc.", "Page up"),
    ("pagedown", 0x22, "Page suiv.", "Page down"),
    ("end", 0x23, "Fin", "End"),
    ("home", 0x24, "Début", "Home"),
    ("left", 0x25, "←", "←"),
    ("up", 0x26, "↑", "↑"),
    ("right", 0x27, "→", "→"),
    ("down", 0x28, "↓", "↓"),
    ("insert", 0x2D, "Inser", "Insert"),
    ("delete", 0x2E, "Suppr", "Delete"),
    ("enter", 0x0D, "Entrée", "Enter"),
    ("tab", 0x09, "Tab", "Tab"),
];

fn function_key(name: &str) -> Option<u16> {
    let n: u16 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(0x6F + n)
}

/// `None` if it cannot be a global shortcut: it would stop normal typing.
pub fn from_keystroke(k: &Keystroke) -> Option<Shortcut> {
    let m = &k.modifiers;
    let named = NAMED.iter().find(|n| n.0 == k.key).map(|n| n.1);
    let typed = || {
        let mut c = k.key.chars();
        let (Some(c), None) = (c.next(), c.next()) else { return None };
        let mut unit = [0; 2];
        // Code of the key on the keyboard in use.
        let code = unsafe { VkKeyScanW(*c.encode_utf16(&mut unit).first()?) };
        (code != -1).then_some(code as u16 & 0xff)
    };
    let function = function_key(&k.key);
    let key = named.or(function).or_else(typed)?;
    let strong = m.control || m.alt || m.platform;
    let modifiers = [(m.alt, ALT), (m.control, CTRL), (m.shift, SHIFT), (m.platform, WIN)]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |all, (_, bit)| all | bit);
    (strong || function.is_some()).then_some(Shortcut { modifiers, key })
}

pub fn label(s: Shortcut, french: bool) -> String {
    let key = match s.key {
        k if (0x70..=0x87).contains(&k) => format!("F{}", k - 0x6F),
        k if (0x30..=0x39).contains(&k) || (0x41..=0x5A).contains(&k) => ((k as u8) as char).to_string(),
        k => match NAMED.iter().find(|n| n.1 == k) {
            Some(n) => (if french { n.2 } else { n.3 }).to_owned(),
            None => {
                let c = unsafe { MapVirtualKeyW(k as u32, MAPVK_VK_TO_CHAR) } & 0xffff;
                char::from_u32(c).filter(|c| !c.is_control()).map_or_else(|| format!("#{k}"), |c| c.to_string())
            }
        },
    };
    let shift = if french { "Maj" } else { "Shift" };
    let mut parts: Vec<&str> = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, shift), (WIN, "Win")]
        .iter()
        .filter(|(bit, _)| s.modifiers & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    parts.push(&key);
    parts.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn press(key: &str, modifiers: Modifiers) -> Option<Shortcut> {
        from_keystroke(&Keystroke { key: key.into(), modifiers, ..Default::default() })
    }

    #[test]
    fn only_harmless_shortcuts() {
        let ctrl_alt = Modifiers { control: true, alt: true, ..Default::default() };
        let shift = Modifiers { shift: true, ..Default::default() };
        let s = press("e", ctrl_alt).unwrap();
        assert_eq!((s.modifiers, s.key), (ALT | CTRL, 0x45));
        assert_eq!(label(s, true), "Ctrl + Alt + E");
        assert_eq!(label(press("f9", Default::default()).unwrap(), true), "F9");
        assert_eq!(label(press("right", ctrl_alt).unwrap(), false), "Ctrl + Alt + →");
        // These would block normal typing, or are not finished yet.
        assert_eq!(press("e", Default::default()), None);
        assert_eq!(press("e", shift), None);
        assert_eq!(press("space", Default::default()), None);
        assert_eq!(press("control", ctrl_alt), None);
    }
}
