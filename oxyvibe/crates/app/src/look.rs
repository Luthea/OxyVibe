//! Styles, colours and glow.
use gpui::*;
use oxyvibe_core::presets::Style;

#[derive(Clone, Copy)]
pub struct Theme {
    pub base: u32,
    /// Top of the background gradient.
    pub tint: u32,
    pub panel: u32,
    /// Opaque, for windows above the rest.
    pub card: u32,
    pub line: u32,
    pub text: u32,
    pub dim: u32,
    pub track: u32,
    /// Problems and deletion, whatever the accent.
    pub alert: u32,
    /// Bass, mids, treble.
    pub neon: [u32; 3],
    /// Strength of the glow; 0 for none.
    pub glow: f32,
    /// Corners of panels, and of buttons.
    pub round: f32,
    pub pill: f32,
    /// Mixing desk handles instead of round ones.
    pub fader: bool,
}

const CLUB_NIGHT: Theme = Theme {
    base: 0x0b0716ff,
    tint: 0x2a0b45ff,
    panel: 0xffffff0d,
    card: 0x1c1030ff,
    line: 0xffffff1c,
    text: 0xf6f1ffff,
    dim: 0xb3a6cfff,
    track: 0xffffff17,
    alert: 0xff5470ff,
    neon: [0xff2e9aff, 0x9b5cffff, 0x21d9f5ff],
    glow: 1.0,
    round: 16.0,
    pill: 999.0,
    fader: false,
};
const CLUB_DAY: Theme = Theme {
    base: 0xfaf6ffff,
    tint: 0xead9ffff,
    panel: 0xffffffc8,
    card: 0xffffffff,
    line: 0x3a126326,
    text: 0x1f0f38ff,
    dim: 0x655680ff,
    track: 0x3a12631f,
    alert: 0xc8143cff,
    neon: [0xe0127fff, 0x7a35ecff, 0x0092b5ff],
    ..CLUB_NIGHT
};
const SOBER_NIGHT: Theme = Theme {
    base: 0x111214ff,
    tint: 0x181a1dff,
    panel: 0xffffff0a,
    card: 0x1d1f23ff,
    line: 0xffffff16,
    text: 0xf2f3f5ff,
    dim: 0xa2a6adff,
    track: 0xffffff18,
    glow: 0.45,
    round: 12.0,
    pill: 8.0,
    ..CLUB_NIGHT
};
const SOBER_DAY: Theme = Theme {
    base: 0xf3f4f6ff,
    tint: 0xfbfbfcff,
    panel: 0xffffffd8,
    card: 0xffffffff,
    line: 0x1018201f,
    text: 0x16181cff,
    dim: 0x5a606aff,
    track: 0x1018201a,
    alert: 0xc8143cff,
    ..SOBER_NIGHT
};
const STUDIO_NIGHT: Theme = Theme {
    base: 0x1a1917ff,
    tint: 0x2d2b28ff,
    panel: 0x00000038,
    card: 0x2a2826ff,
    line: 0xffffff1a,
    text: 0xece6daff,
    dim: 0xada493ff,
    track: 0x0000007a,
    glow: 0.0,
    round: 6.0,
    pill: 4.0,
    fader: true,
    ..CLUB_NIGHT
};
const STUDIO_DAY: Theme = Theme {
    base: 0xd8d4caff,
    tint: 0xe9e5dcff,
    panel: 0xffffff70,
    card: 0xf1ede4ff,
    line: 0x2a241a33,
    text: 0x2a251cff,
    dim: 0x625947ff,
    track: 0x2a241a2e,
    alert: 0xb01030ff,
    ..STUDIO_NIGHT
};

/// Accent of each style when none was chosen, in degrees.
pub fn default_hue(style: Style) -> f32 {
    match style {
        Style::Club => 263.0,
        Style::Sober => 188.0,
        Style::Studio => 34.0,
    }
}

pub fn from_hue(degrees: f32, dark: bool) -> u32 {
    let h = degrees.rem_euclid(360.0) / 360.0;
    // Yellow and green look much brighter than blue at the same level.
    let light = (45.0..=200.0).contains(&degrees.rem_euclid(360.0));
    let l = match (dark, light) {
        (true, false) => 0.62,
        (true, true) => 0.54,
        (false, false) => 0.46,
        (false, true) => 0.34,
    };
    Rgba::from(hsla(h, 0.9, l, 1.0)).into()
}

impl Theme {
    pub fn new(style: Style, dark: bool, hue: Option<f32>) -> Self {
        let mut th = match (style, dark) {
            (Style::Club, true) => CLUB_NIGHT,
            (Style::Club, false) => CLUB_DAY,
            (Style::Sober, true) => SOBER_NIGHT,
            (Style::Sober, false) => SOBER_DAY,
            (Style::Studio, true) => STUDIO_NIGHT,
            (Style::Studio, false) => STUDIO_DAY,
        };
        let h = hue.unwrap_or(default_hue(style));
        match (style, hue) {
            // Its own three colours, chosen by hand.
            (Style::Club, None) => {}
            (Style::Club, _) => th.neon = [h + 38.0, h, h - 38.0].map(|h| from_hue(h, dark)),
            _ => th.neon = [from_hue(h, dark); 3],
        }
        th
    }

    /// Colour of a frequency, from bass to treble.
    pub fn at(&self, freq: f64) -> u32 {
        let t = ((freq / 20.0).log10() / 3.0).clamp(0.0, 1.0) as f32 * 2.0;
        if t < 1.0 { mix(self.neon[0], self.neon[1], t) } else { mix(self.neon[1], self.neon[2], t - 1.0) }
    }

    pub fn glow(&self, color: u32, alpha: f32, radius: f32) -> Vec<BoxShadow> {
        if self.glow == 0.0 { vec![] } else { vec![halo(color, alpha * self.glow, radius)] }
    }
}

pub fn halo(color: u32, alpha: f32, radius: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), Hsla::from(rgba(color)).opacity(alpha)).blur_radius(px(radius))
}

/// Readable text over a colour.
pub fn ink(color: u32) -> u32 {
    let [r, g, b, _] = color.to_be_bytes().map(|c| (c as f32 / 255.0).powf(2.2));
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.36 { 0x14101cff } else { 0xffffffff }
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (a, b) = (a.to_be_bytes(), b.to_be_bytes());
    u32::from_be_bytes(std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8))
}
