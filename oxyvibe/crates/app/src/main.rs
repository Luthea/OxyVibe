//! OxyVibe window: state and actions. Drawing is in `ui.rs`.
#![windows_subsystem = "windows"]
mod capture;
mod controls;
mod host;
mod install;
mod look;
mod mini;
mod prefs;
mod shortcut;
mod stage;
mod system;
mod text;
mod ui;
mod update;
mod wallpaper;

use controls::{has_gain, Control};
use futures::StreamExt;
use gpui::*;
use host::Host;
use oxyvibe_core::dsp::{curve_db, simple_bands};
use oxyvibe_core::link::{self, Link, Status};
use oxyvibe_core::presets::{Action, *};
use oxyvibe_core::registry::{self, Root};
use oxyvibe_core::settings::*;
use oxyvibe_core::spectrum::{Motion, BARS};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use system::{Device, HelperResult};
use text::Text;

pub const RATE: f64 = 48_000.0;
/// Messages leave the screen after this many half-seconds.
const MESSAGE_LIFE: u32 = 12;

/// The audio engine, carried inside the program. Built from `crates/apo`.
const ENGINE: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/oxyvibe_apo.dll"));

fn engine_outdated() -> bool {
    let installed = registry::registered_dll(&Root::machine()).map(std::fs::read);
    matches!(installed, Some(Ok(dll)) if dll != ENGINE)
}

type Areas = Rc<RefCell<HashMap<Control, Bounds<Pixels>>>>;

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// The control follows the mouse.
    Slide,
    /// Rotary knob: starting height and position.
    Turn(Pixels, f64),
    /// Point of the curve.
    Node,
}
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    control: Control,
    grip: Grip,
    from: Point<Pixels>,
}

/// What was asked for while changes were not saved.
#[derive(Clone, Debug, PartialEq)]
enum Next {
    Nothing,
    Preset(String),
    Device(String),
    Quit,
}
#[derive(Clone, Debug, PartialEq)]
enum Naming {
    New(Next),
    Rename(String),
}
#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Unsaved(Next),
    Name(Naming),
    Delete(String),
    /// First launch: start with Windows?
    Startup,
}

/// Panels opened from the title bar.
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Look,
    Prefs,
}

/// What is behind the main window.
#[derive(Clone, Copy, PartialEq)]
enum Wall {
    None,
    Loading,
    Shown,
    Failed(wallpaper::Problem),
}

/// One-line text field; the cursor stays at the end.
#[derive(Default)]
struct Field {
    text: String,
    /// Everything is selected: typing replaces it.
    all: bool,
    /// Letter being composed (dead keys such as ^ and ¨).
    marked: Option<Range<usize>>,
}

struct Oxy {
    t: &'static Text,
    french: bool,
    devices: Vec<Device>,
    selected: Option<String>,
    active: bool,
    /// The installed engine is not the one shipped with this app.
    outdated: bool,
    link: Option<Link>,
    settings: EngineSettings,
    status: Status,
    playing: bool,
    drag: Option<Drag>,
    comparing: bool,
    busy: bool,
    /// Text, is it a problem, age.
    message: Option<(String, bool, u32)>,
    areas: Areas,
    curve_area: Rc<Cell<Bounds<Pixels>>>,
    /// Height of the curve in dB.
    span: f64,

    data: PathBuf,
    library: Library,
    builtins: Vec<Preset>,
    presets: Vec<Preset>,
    memory: Memory,
    band: usize,
    /// Preset whose actions are unfolded.
    menu: Option<String>,
    dialog: Option<Dialog>,
    field: Field,
    focus: FocusHandle,

    panel_area: Rc<Cell<Bounds<Pixels>>>,
    panel: Option<Panel>,
    clear_area: Rc<Cell<Bounds<Pixels>>>,
    hue_area: Rc<Cell<Bounds<Pixels>>>,
    mica_possible: bool,
    wall: Wall,
    /// Energy saving or reduced animations stop it on one picture.
    wall_frozen: bool,
    backdrop: WindowBackgroundAppearance,

    host: Host,
    main: Option<AnyWindowHandle>,
    mini: Option<AnyWindowHandle>,
    mini_closed: Option<Instant>,
    /// Shortcut waiting for its keys.
    waiting: Option<Action>,
    startup: bool,
    update: update::State,
    progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Time left for the small window about updates, in half-seconds.
    card: u32,
    /// New output shown in the last notification.
    offered: Option<String>,
}

impl Oxy {
    fn new(host: Host, cx: &mut Context<Self>) -> Self {
        system::init_com();
        let data = data_dir();
        let memory = Memory::load(&data);
        let french = system::is_french(memory.language);
        let library = Library::new(&data);
        let mut me = Self {
            t: text::of(french),
            french,
            devices: vec![],
            selected: None,
            active: false,
            outdated: engine_outdated(),
            link: None,
            settings: EngineSettings::default(),
            status: Status::default(),
            playing: false,
            drag: None,
            comparing: false,
            busy: false,
            message: None,
            areas: Areas::default(),
            curve_area: Default::default(),
            span: 0.0,
            builtins: builtins(french),
            presets: library.load(),
            memory,
            library,
            data,
            band: 0,
            menu: None,
            dialog: None,
            field: Field::default(),
            focus: cx.focus_handle(),
            panel_area: Default::default(),
            panel: None,
            clear_area: Default::default(),
            hue_area: Default::default(),
            mica_possible: system::has_mica(),
            wall: Wall::None,
            wall_frozen: false,
            backdrop: WindowBackgroundAppearance::Opaque,
            host,
            main: None,
            mini: None,
            mini_closed: None,
            waiting: None,
            startup: system::startup(),
            offered: None,
            update: update::State::Unknown,
            progress: Default::default(),
            card: 0,
        };
        me.refresh_devices();
        me.tell_host();
        if me.startup {
            system::set_startup(true);
        }
        cx.spawn(async move |this, cx| {
            for tick in 0u32.. {
                // Without a window, only new outputs matter.
                let open = this.update(cx, |_, cx| !cx.windows().is_empty()).unwrap_or(true);
                cx.background_executor().timer(Duration::from_millis(if open { 500 } else { 4000 })).await;
                let alive = this.update(cx, |me, cx| {
                    let devices = (!open || tick % 4 == 0) && me.refresh_devices();
                    let changed = devices | me.refresh_status() | me.age_message() | me.age_card(open);
                    if changed {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        me
    }

    // -------------------------------------------------------------- devices

    fn refresh_devices(&mut self) -> bool {
        let devices = system::devices();
        let gone = !devices.iter().any(|d| Some(&d.guid) == self.selected.as_ref());
        let changed = devices != self.devices;
        self.devices = devices;
        if changed {
            self.greet_devices();
        }
        if gone {
            self.select(self.devices.first().map(|d| d.guid.clone()));
            return true;
        }
        let active = self.selected.as_ref().is_some_and(|g| registry::is_active(&Root::machine(), g));
        if active != self.active {
            self.active = active;
            self.open_link();
            return true;
        }
        changed
    }

    fn select(&mut self, guid: Option<String>) {
        self.stop_compare();
        self.active = guid.as_ref().is_some_and(|g| registry::is_active(&Root::machine(), g));
        self.selected = guid;
        self.link = None;
        self.message = None;
        self.drag = None;
        // Shown until the engine's own settings are read, or if it is not active.
        self.settings = EngineSettings { sound: self.saved_sound(), ..Default::default() };
        self.open_link();
        self.unfold();
        self.tell_host();
    }

    /// Settings already on disk win; otherwise what is on screen becomes the setting.
    fn open_link(&mut self) {
        if !self.active || self.link.is_some() {
            return;
        }
        let Some(path) = self.selected.as_ref().and_then(|g| link::file_for(&link::default_dir(), g)) else { return };
        let existing = Link::open(&path).ok();
        let known = existing.is_some();
        self.link = existing.or_else(|| Link::create(&path).ok());
        match &self.link {
            Some(l) if known => self.settings = l.read().map_or_else(Default::default, |r| r.1),
            Some(l) => l.write(&self.settings),
            None => self.say(self.t.failed, true),
        }
        self.unfold();
    }

    fn refresh_status(&mut self) -> bool {
        let st = self.link.as_ref().map(Link::status).unwrap_or_default();
        let playing = st.running > 0 && st.frames != self.status.frames;
        let changed = playing != self.playing || st.rate != self.status.rate;
        self.status = st;
        self.playing = playing;
        changed
    }

    fn push(&self) {
        if let Some(l) = &self.link {
            let mut e = self.settings.clone();
            e.enabled &= !self.comparing;
            l.write(&e);
        }
    }

    fn stop_compare(&mut self) {
        if self.comparing {
            self.comparing = false;
            self.push();
        }
    }

    fn helper(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some(guid) = self.selected.clone().filter(|_| !self.busy) else { return };
        self.busy = true;
        self.message = None;
        cx.notify();
        let job = cx.background_executor().spawn(async move { system::run_helper(&[action.to_owned(), guid]) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |me, cx| {
                me.busy = false;
                me.outdated = engine_outdated();
                match result {
                    HelperResult::Done => {}
                    HelperResult::Refused => me.say(me.t.refused, true),
                    HelperResult::Failed | HelperResult::NoEngine => me.say(me.t.failed, true),
                }
                if action == "deactivate" && result == HelperResult::Done {
                    me.link = None;
                }
                me.refresh_devices();
                cx.notify();
            });
        })
        .detach();
    }

    fn say(&mut self, text: impl Into<String>, problem: bool) {
        self.message = Some((text.into(), problem, 0));
    }
    fn age_card(&mut self, open: bool) -> bool {
        let busy = matches!(self.update, update::State::Installing(_));
        if open && !busy && self.card > 0 {
            self.card -= 1;
            return self.card == 0;
        }
        busy
    }
    fn age_message(&mut self) -> bool {
        let Some((_, _, age)) = &mut self.message else { return false };
        *age += 1;
        let old = *age > MESSAGE_LIFE;
        if old {
            self.message = None;
        }
        old
    }

    // ------------------------------------------------------------- controls

    fn change(&mut self, c: Control, v: f64, cx: &mut Context<Self>) {
        c.set(&mut self.settings, v);
        self.push();
        cx.notify();
    }

    fn drag_to(&mut self, d: Drag, at: Point<Pixels>, cx: &mut Context<Self>) {
        let c = d.control;
        // A plain click on a point selects it without moving it.
        if d.grip == Grip::Node && at == d.from {
            return;
        }
        match d.grip {
            Grip::Turn(y, from) => {
                let f = from + ((y - at.y) / px(220.)) as f64;
                self.change(c, c.from_unit(f), cx);
            }
            Grip::Slide => {
                let Some(b) = self.areas.borrow().get(&c).copied() else { return };
                let f = if c.vertical() {
                    1.0 - (at.y - b.origin.y) / b.size.height
                } else {
                    (at.x - b.origin.x) / b.size.width
                };
                self.change(c, c.from_unit(f as f64), cx);
            }
            Grip::Node => {
                let (freq, db) = self.curve_point(at);
                if let Control::Gain(i) = c {
                    Control::Freq(i).set(&mut self.settings, freq);
                }
                self.change(c, db - self.settings.sound.preamp_db, cx);
            }
        }
    }

    /// Frequency and level under the mouse, on the curve.
    fn curve_point(&self, at: Point<Pixels>) -> (f64, f64) {
        let b = self.curve_area.get();
        let fx = ((at.x - b.origin.x) / b.size.width.max(px(1.))) as f64;
        let fy = ((at.y - b.origin.y) / b.size.height.max(px(1.))) as f64;
        (20.0 * 1000f64.powf(fx.clamp(0.0, 1.0)), (0.5 - fy.clamp(0.0, 1.0)) * self.span)
    }

    /// Steps, so that the scale does not move all the time; never shrinks while dragging.
    fn update_span(&mut self) {
        let s = &self.settings.sound;
        let curve = (0..=80).map(|i| s.preamp_db + curve_db(s, 20.0 * 1000f64.powf(i as f64 / 80.0), RATE));
        let nodes = self.nodes().into_iter().map(|n| n.2);
        let highest = curve.chain(nodes).fold(0.0f64, |m, v| m.max(v.abs()));
        let wanted = [36.0, 54.0, 78.0, 110.0].into_iter().find(|s| highest + 2.0 < s / 2.0).unwrap_or(160.0);
        self.span = if self.drag.is_some() { self.span.max(wanted) } else { wanted };
    }

    /// Points that can be dragged on the curve: control, frequency, level, lit.
    fn nodes(&self) -> Vec<(Control, f64, f64, bool)> {
        let s = &self.settings.sound;
        if self.memory.advanced {
            let level = |b: &Band| s.preamp_db + if has_gain(b.kind) { b.gain_db } else { 0.0 };
            s.bands.iter().enumerate().map(|(i, b)| (Control::Gain(i), b.freq, level(b), b.on)).collect()
        } else if self.memory.controls == ControlStyle::Curve {
            let bands = simple_bands(s.simple_db);
            bands.iter().enumerate().map(|(i, b)| (Control::Simple(i), b.freq, s.preamp_db + b.gain_db, true)).collect()
        } else {
            vec![]
        }
    }

    fn set_advanced(&mut self, on: bool) {
        self.memory.advanced = on;
        self.drag = None;
        self.unfold();
        self.remember();
    }

    /// In advanced mode, bass, mids and treble become normal bands.
    fn unfold(&mut self) {
        if !self.memory.advanced || self.settings.sound.simple_db == [0.0; 3] {
            return;
        }
        self.settings.sound = unfold_simple(&self.settings.sound);
        self.push();
        if self.settings.sound.simple_db != [0.0; 3] {
            self.say(self.t.no_room, true);
        }
    }

    fn add_band(&mut self, freq: f64, gain_db: f64) {
        let bands = &mut self.settings.sound.bands;
        if bands.len() >= MAX_BANDS {
            return self.say(self.t.too_many, true);
        }
        let i = bands.partition_point(|b| b.freq < freq);
        bands.insert(i, Band { freq, gain_db: gain_db.clamp(-BAND_RANGE_DB, BAND_RANGE_DB), ..Default::default() });
        self.band = i;
        self.push();
    }

    fn remove_band(&mut self, i: usize) {
        if i < self.settings.sound.bands.len() {
            self.settings.sound.bands.remove(i);
            self.band = self.band.min(self.settings.sound.bands.len().saturating_sub(1));
            self.drag = None;
            self.push();
        }
    }

    // -------------------------------------------------------------- presets

    fn remember(&mut self) {
        if self.memory.save(&self.data).is_err() {
            self.say(self.t.write_failed, true);
        }
    }

    fn find(&self, id: &str) -> Option<&Preset> {
        self.builtins.iter().chain(&self.presets).find(|p| p.id == id)
    }
    fn current(&self) -> Option<&Preset> {
        self.find(self.memory.active.get(self.selected.as_ref()?)?)
    }
    fn saved_sound(&self) -> Sound {
        self.current().map(|p| p.sound.clone()).unwrap_or_default()
    }
    fn modified(&self) -> bool {
        let saved = self.current().map(|p| &p.sound);
        match saved {
            Some(s) => !same_sound(s, &self.settings.sound),
            None => !same_sound(&Sound::default(), &self.settings.sound),
        }
    }

    /// In the order of the lists.
    fn listed(&self) -> Vec<&Preset> {
        ordered(&self.presets, &self.builtins, &self.memory.favorites)
    }

    fn toggle_favorite(&mut self, id: &str) {
        if !self.memory.favorites.remove(id) {
            self.memory.favorites.insert(id.to_owned());
        }
        self.menu = None;
        self.remember();
    }

    fn set_language(&mut self, language: Language) {
        self.memory.language = language;
        self.remember();
        self.french = system::is_french(language);
        self.t = text::of(self.french);
        self.builtins = builtins(self.french);
        self.message = None;
        self.tell_host();
    }

    fn all_presets(&self) -> Vec<Preset> {
        self.builtins.iter().chain(&self.presets).cloned().collect()
    }

    fn set_current(&mut self, id: &str) {
        if let Some(guid) = self.selected.clone() {
            self.memory.active.insert(guid, id.to_owned());
            self.remember();
        }
    }

    /// Asks first when changes would be lost.
    fn go(&mut self, next: Next, cx: &mut Context<Self>) {
        if self.modified() {
            self.dialog = Some(Dialog::Unsaved(next));
        } else {
            self.go_now(next, cx);
        }
        cx.notify();
    }

    fn go_now(&mut self, next: Next, cx: &mut Context<Self>) {
        self.dialog = None;
        match next {
            Next::Nothing => {}
            Next::Preset(id) => self.apply(&id),
            Next::Device(guid) => self.select(Some(guid)),
            Next::Quit => cx.quit(),
        }
    }

    fn apply(&mut self, id: &str) {
        let Some(sound) = self.find(id).map(|p| p.sound.clone()) else { return };
        self.settings.sound = sound;
        self.band = 0;
        self.drag = None;
        self.set_current(id);
        self.push();
        self.unfold();
    }

    /// The engine keeps the last saved sound, not the abandoned one.
    fn discard(&mut self) {
        self.settings.sound = self.saved_sound();
        self.push();
        self.unfold();
    }

    fn save(&mut self, next: Next, cx: &mut Context<Self>) {
        match self.current().filter(|p| !p.builtin).map(|p| (p.id.clone(), p.name.clone())) {
            Some((id, name)) => match self.library.replace(&id, &name, &self.settings.sound) {
                Ok(()) => {
                    self.presets = self.library.load();
                    self.say(format!("{} : {name}", self.t.saved), false);
                    self.go_now(next, cx);
                }
                Err(_) => {
                    self.dialog = None;
                    self.say(self.t.write_failed, true);
                }
            },
            // Built-in presets are protected: save a new one.
            None => self.ask_name(Naming::New(next)),
        }
        cx.notify();
    }

    fn ask_name(&mut self, naming: Naming) {
        let text = match &naming {
            Naming::Rename(id) => self.find(id).map(|p| p.name.clone()).unwrap_or_default(),
            Naming::New(_) => {
                let base = self.current().map(|p| format!("{} ({})", p.name, self.t.mine));
                free_name(&base.unwrap_or_else(|| self.t.my_sound.into()), &self.all_presets())
            }
        };
        self.field = Field { text, all: true, marked: None };
        self.menu = None;
        self.dialog = Some(Dialog::Name(naming));
    }

    fn confirm_name(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Name(naming)) = self.dialog.clone() else { return };
        let name = self.field.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.dialog = None;
        let done = match &naming {
            Naming::New(_) => self
                .library
                .add(&name, &self.settings.sound, &self.all_presets())
                .map(|p| self.set_current(&p.id)),
            Naming::Rename(id) => {
                let others: Vec<_> = self.all_presets().into_iter().filter(|p| p.id != *id).collect();
                let sound = self.find(id).map(|p| p.sound.clone()).unwrap_or_default();
                self.library.replace(id, &free_name(&name, &others), &sound)
            }
        };
        self.presets = self.library.load();
        match (done, naming) {
            (Err(_), _) => self.say(self.t.write_failed, true),
            (Ok(()), Naming::New(next)) => {
                self.say(format!("{} : {name}", self.t.saved), false);
                self.go_now(next, cx);
            }
            _ => {}
        }
    }

    fn duplicate(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.find(id).cloned() else { return };
        let name = format!("{} ({})", p.name, self.t.copy);
        self.menu = None;
        match self.library.add(&name, &p.sound, &self.all_presets()) {
            Ok(new) => {
                self.presets = self.library.load();
                self.go(Next::Preset(new.id), cx);
            }
            Err(_) => self.say(self.t.write_failed, true),
        }
        cx.notify();
    }

    fn delete(&mut self, id: &str) {
        self.dialog = None;
        self.menu = None;
        if self.library.remove(id).is_err() {
            return self.say(self.t.write_failed, true);
        }
        // Devices using it keep their sound, as an unsaved one.
        self.memory.active.retain(|_, v| v != id);
        self.memory.favorites.remove(id);
        self.remember();
        self.presets = self.library.load();
    }

    /// Same preset on another output, without leaving this one.
    fn use_on(&mut self, id: &str, guid: &str) {
        let Some(sound) = self.find(id).map(|p| p.sound.clone()) else { return };
        self.memory.active.insert(guid.to_owned(), id.to_owned());
        self.remember();
        self.menu = None;
        let link = link::file_for(&link::default_dir(), guid).and_then(|p| Link::open(&p).ok());
        if let Some((l, (_, e))) = link.and_then(|l| l.read().map(|r| (l, r))) {
            l.write(&EngineSettings { sound, ..e });
        }
        let device = self.devices.iter().find(|d| d.guid == guid).map(|d| d.name.clone()).unwrap_or_default();
        self.say(format!("{} : {device}", self.t.applied), false);
    }

    // -------------------------------------------------------------- sharing

    fn import(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        let mut names = vec![];
        let mut last = None;
        let mut problem = None;
        for f in files {
            match import(f) {
                Ok(list) => {
                    for (name, sound) in list {
                        let mut taken = self.all_presets();
                        taken.extend(last.clone());
                        match self.library.add(&name, &sound, &taken) {
                            Ok(p) => {
                                names.push(p.name.clone());
                                last = Some(p);
                                self.presets = self.library.load();
                            }
                            Err(_) => problem = Some(self.t.write_failed),
                        }
                    }
                }
                Err(e) => {
                    problem = Some(match e {
                        ImportError::Unreadable => self.t.unreadable,
                        ImportError::Unknown => self.t.bad_file,
                        ImportError::TooRecent => self.t.too_recent,
                        ImportError::GraphicEq => self.t.graphic_eq,
                        ImportError::TooManyBands => self.t.too_many_bands,
                    })
                }
            }
        }
        if let (1, Some(p)) = (names.len(), &last) {
            // One preset: use it at once, unless something is not saved yet.
            if self.modified() {
                self.dialog = Some(Dialog::Unsaved(Next::Preset(p.id.clone())));
            } else {
                self.apply(&p.id.clone());
            }
        }
        match (problem, names.len()) {
            (Some(p), _) => self.say(p, true),
            (None, 1) => self.say(format!("{} : {}", self.t.imported, names[0]), false),
            (None, n) => self.say(format!("{} : {n}", self.t.imported), false),
        }
        cx.notify();
    }

    fn no_file_window(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let _ = this.update(cx, |me, cx| {
            me.say(me.t.no_window, true);
            cx.notify();
        });
    }

    fn pick_import(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            match answer.await {
                Ok(Ok(Some(paths))) => {
                    let _ = this.update(cx, |me, cx| me.import(&paths, cx));
                }
                Ok(Ok(None)) => {}
                _ => Self::no_file_window(&this, cx),
            }
        })
        .detach();
    }

    fn pick_wallpaper(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            match answer.await {
                Ok(Ok(Some(paths))) => {
                    let _ = this.update(cx, |me, cx| {
                        me.memory.wallpaper = paths.into_iter().next();
                        me.remember();
                        cx.notify();
                    });
                }
                Ok(Ok(None)) => {}
                _ => Self::no_file_window(&this, cx),
            }
        })
        .detach();
    }

    fn pick_export(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let (list, name) = match &id {
            Some(id) => {
                let Some(p) = self.find(id).cloned() else { return };
                (vec![p.clone()], p.name)
            }
            None => (self.presets.clone(), self.t.pack_name.to_owned()),
        };
        self.menu = None;
        cx.notify();
        if list.is_empty() {
            return self.say(self.t.nothing_to_export, true);
        }
        let name: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
        let folder = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Documents");
        let answer = cx.prompt_for_new_path(&folder, Some(&format!("{name}.{EXTENSION}")));
        cx.spawn(async move |this, cx| {
            let mut path = match answer.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                _ => return Self::no_file_window(&this, cx),
            };
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case(EXTENSION)) {
                path.as_mut_os_string().push(format!(".{EXTENSION}"));
            }
            let result = export(&path, list.iter());
            let _ = this.update(cx, |me, cx| {
                match result {
                    Ok(()) => {
                        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        me.say(format!("{} : {file}", me.t.exported), false)
                    }
                    Err(_) => me.say(me.t.write_failed, true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------- keyboard

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if let Some(action) = self.waiting {
            self.choose_shortcut(action, &e.keystroke);
            cx.stop_propagation();
            return cx.notify();
        }
        let key = e.keystroke.key.as_str();
        let naming = matches!(self.dialog, Some(Dialog::Name(_)));
        match key {
            "escape" => {
                self.dialog = None;
                self.menu = None;
                self.panel = None;
            }
            "enter" if naming => self.confirm_name(cx),
            "backspace" if naming => {
                if std::mem::take(&mut self.field.all) {
                    self.field.text.clear();
                } else {
                    self.field.text.pop();
                }
                self.field.marked = None;
            }
            "a" if naming && e.keystroke.modifiers.control => self.field.all = true,
            "s" if self.dialog.is_none() && e.keystroke.modifiers.control && self.modified() => {
                self.save(Next::Nothing, cx)
            }
            "delete" if self.dialog.is_none() && self.memory.advanced => self.remove_band(self.band),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// Letters reach the name field through Windows, so that accents work.
impl EntityInputHandler for Oxy {
    fn text_for_range(&mut self, range: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let all: Vec<u16> = self.field.text.encode_utf16().collect();
        Some(String::from_utf16_lossy(all.get(range.start..range.end.min(all.len()))?))
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.field.text.encode_utf16().count();
        Some(UTF16Selection { range: if self.field.all { 0 } else { end }..end, reversed: false })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let units = |i: usize| self.field.text[..i].encode_utf16().count();
        self.field.marked.as_ref().map(|r| units(r.start)..units(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.field.marked = None;
    }
    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.insert(text, false);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.insert(text, true);
        cx.notify();
    }
    fn bounds_for_range(&mut self, _: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Oxy {
    fn insert(&mut self, text: &str, composing: bool) {
        let f = &mut self.field;
        if std::mem::take(&mut f.all) {
            f.text.clear();
            f.marked = None;
        }
        if let Some(r) = f.marked.take() {
            f.text.truncate(r.start);
        }
        let room = 60usize.saturating_sub(f.text.chars().count());
        let start = f.text.len();
        f.text.extend(text.chars().filter(|c| !c.is_control()).take(room));
        if composing && f.text.len() > start {
            f.marked = Some(start..f.text.len());
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let words: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    match words.first().map(String::as_str) {
        Some("--setup") => std::process::exit(oxyvibe_setup::run(&words[1..], ENGINE)),
        Some("--uninstall") if install::leave_for_removal() => return,
        // The version we replace is about to leave.
        Some("--after-update") => host::close_other(),
        _ => {}
    }
    if let Some(task) = install::task(&words) {
        gpui_platform::application().run(move |cx: &mut App| install::open(task, cx));
        return;
    }
    let hidden = args.iter().any(|a| a == "--tray");
    // Full paths: another OxyVibe may have to read them.
    let files: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.to_string_lossy().starts_with("--"))
        .map(|a| std::path::absolute(a).unwrap_or_else(|_| a.into()))
        .collect();
    if host::hand_over(&files) {
        return;
    }
    let (send, mut events) = futures::channel::mpsc::unbounded();
    let host = Host::start(send);
    gpui_platform::application().run(move |cx: &mut App| {
        cx.set_quit_mode(QuitMode::Explicit);
        let oxy = cx.new(|cx| {
            Oxy::watch_updates(cx);
            Oxy::new(host, cx)
        });
        if !files.is_empty() {
            oxy.update(cx, |me, cx| me.import(&files, cx));
        }
        if !hidden || !oxy.read(cx).memory.tray {
            prefs::open_main(oxy.clone(), cx);
        }
        let last = oxy.clone();
        cx.on_app_quit(move |cx| {
            last.read(cx).host.stop();
            async {}
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Some(e) = events.next().await {
                oxy.update(cx, |me, cx| me.event(e, cx));
            }
        })
        .detach();
    });
}