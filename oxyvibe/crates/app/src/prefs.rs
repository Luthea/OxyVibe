//! Windows integration: settings panel, icon, shortcuts, closing and opening.
use crate::host::{Event, Spot};
use crate::look::*;
use crate::ui::pill;
use crate::*;
use gpui::prelude::*;
use oxyvibe_core::presets::Action;

impl Oxy {
    // -------------------------------------------------------------- windows

    /// Brings the main window to the front, or opens it.
    pub fn show_main(&mut self, cx: &mut Context<Self>) {
        if let Some(h) = self.main {
            if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
                return;
            }
        }
        let oxy = cx.entity();
        cx.defer(move |cx| open_main(oxy, cx));
    }

    /// The main window was just made.
    pub fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.main = Some(window.window_handle());
        self.backdrop = WindowBackgroundAppearance::Opaque;
        self.panel = None;
        self.focus.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        if !self.memory.asked_startup && self.dialog.is_none() {
            self.memory.asked_startup = true;
            self.remember();
            if !system::startup() {
                self.dialog = Some(Dialog::Startup);
            }
        }
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| this.update(cx, |me, cx| me.closing(cx)).unwrap_or(true));
    }

    /// True if the window may close now.
    fn closing(&mut self, cx: &mut Context<Self>) -> bool {
        self.stop_compare();
        if self.memory.tray {
            // Nothing is lost: changes stay here until the app is left.
            self.drag = None;
            self.dialog = None;
            self.waiting = None;
            if !std::mem::replace(&mut self.memory.told_tray, true) {
                self.remember();
                self.notice(self.t.still_here, self.t.still_here_body.into());
            }
            return true;
        }
        self.quit(cx);
        false
    }

    /// Asks first when changes would be lost.
    pub fn quit(&mut self, cx: &mut Context<Self>) {
        self.stop_compare();
        self.go(Next::Quit, cx);
        if self.dialog.is_some() {
            self.show_main(cx);
        }
    }

    // ----------------------------------------------------------------- host

    pub fn tell_host(&self) {
        let (t, m) = (self.t, &self.memory);
        self.host.update(|w| {
            w.icon = m.tray;
            w.power = self.settings.enabled;
            w.shortcuts = Action::ALL.iter().map(|a| m.shortcuts.get(a).copied()).collect();
            (w.open_label, w.power_label, w.quit_label) = (t.open_app, t.menu_power, t.menu_quit);
        });
    }

    pub fn notice(&self, title: &str, text: String) {
        self.host.update(|w| w.notice = Some((title.to_owned(), text)));
    }

    pub fn toggle_power(&mut self, cx: &mut Context<Self>) {
        self.settings.enabled = !self.settings.enabled;
        self.push();
        self.tell_host();
        cx.notify();
    }

    pub fn event(&mut self, e: Event, cx: &mut Context<Self>) {
        match e {
            Event::Open(files) => {
                self.show_main(cx);
                if !files.is_empty() {
                    self.import(&files, cx);
                }
            }
            Event::Icon(spot) if self.memory.mini => self.toggle_mini(spot, cx),
            Event::Icon(_) | Event::MenuOpen => self.show_main(cx),
            Event::MenuPower => self.toggle_power(cx),
            Event::MenuQuit => self.quit(cx),
            // What is heard is already on disk: nothing is lost.
            Event::Leave => cx.quit(),
            Event::NoticeClicked => {
                self.show_main(cx);
                if matches!(self.update, update::State::Available(_)) {
                    self.card = 50;
                }
                if let Some(guid) = self.offered.take() {
                    if self.devices.iter().any(|d| d.guid == guid) && self.selected.as_ref() != Some(&guid) {
                        self.go(Next::Device(guid), cx);
                    }
                }
            }
            Event::ShortcutTaken(i) => {
                if let Some(a) = Action::ALL.get(i) {
                    self.memory.shortcuts.remove(a);
                    self.remember();
                    self.tell_host();
                    self.say(self.t.shortcut_taken, true);
                }
            }
            Event::Shortcut(i) => match Action::ALL.get(i) {
                Some(Action::Power) => self.toggle_power(cx),
                Some(Action::Compare) => {
                    self.comparing = !self.comparing;
                    self.push();
                }
                Some(Action::Next) => self.cycle(1),
                Some(Action::Previous) => self.cycle(-1),
                Some(Action::Open) => self.show_main(cx),
                None => {}
            },
        }
        cx.notify();
    }

    fn toggle_mini(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if let Some(h) = self.mini.take() {
            // Later: it needs this very state to remember its place.
            if cx.windows().contains(&h) {
                cx.defer(move |cx| {
                    let _ = h.update(cx, |view, window, cx| {
                        if let Ok(mini) = view.downcast::<mini::Mini>() {
                            mini.update(cx, |me, cx| me.close(window, cx));
                        }
                    });
                });
                return;
            }
        }
        // This very click has just closed it, by taking the focus away.
        if self.mini_closed.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
            return;
        }
        let oxy = cx.entity();
        cx.defer(move |cx| mini::open(oxy, spot, cx));
    }

    /// Next or previous preset, in the order of the list.
    fn cycle(&mut self, step: isize) {
        if self.modified() {
            return self.notice(self.t.save_first, self.t.save_first_body.into());
        }
        let ids: Vec<String> = self.listed().into_iter().map(|p| p.id.clone()).collect();
        let current = self.current().map_or(&self.builtins[0].id, |p| &p.id);
        let at = ids.iter().position(|i| i == current).unwrap_or(0) as isize;
        let next = (at + step).rem_euclid(ids.len() as isize) as usize;
        self.apply(&ids[next].clone());
    }

    /// Notices outputs never seen before.
    pub fn greet_devices(&mut self) {
        let first_time = self.memory.known.is_empty();
        let new: Vec<_> = self.devices.iter().filter(|d| !self.memory.known.contains(&d.guid)).cloned().collect();
        if new.is_empty() {
            return;
        }
        self.memory.known.extend(new.iter().map(|d| d.guid.clone()));
        self.remember();
        if let (false, Some(d)) = (first_time, new.iter().find(|d| !registry::is_active(&Root::machine(), &d.guid))) {
            self.offered = Some(d.guid.clone());
            self.notice(self.t.new_device, format!("{} {}", self.t.new_device_body, d.name));
        }
    }

    // ------------------------------------------------------------ shortcuts

    /// A key was pressed while a shortcut is being chosen.
    pub fn choose_shortcut(&mut self, action: Action, k: &Keystroke) {
        if k.key == "escape" {
            self.waiting = None;
        } else if let Some(s) = shortcut::from_keystroke(k) {
            self.waiting = None;
            if self.memory.shortcuts.iter().any(|(a, o)| *a != action && *o == s) {
                return self.say(self.t.shortcut_twice, true);
            }
            self.memory.shortcuts.insert(action, s);
            self.remember();
            self.tell_host();
        }
    }

    pub fn prefs_panel(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, m) = (self.t, &self.memory);
        let note = |s: &'static str| div().pl(px(42.)).text_xs().text_color(rgba(th.dim)).child(s);
        let tray: ui::Click = Box::new(|me, _, _| {
            me.memory.tray = !me.memory.tray;
            me.remember();
            me.tell_host();
        });
        let mini: ui::Click = Box::new(|me, _, _| {
            me.memory.mini = !me.memory.mini;
            me.remember();
        });
        let startup: ui::Click = Box::new(|me, _, _| me.set_startup(!me.startup));
        let rows: Vec<_> = Action::ALL
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let chosen = m.shortcuts.get(&a).copied();
                let waiting = self.waiting == Some(a);
                let label = match chosen {
                    _ if waiting => t.shortcut_wait.to_owned(),
                    Some(s) => shortcut::label(s, self.french),
                    None => t.shortcut_none.to_owned(),
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(div().flex_1().child(t.actions[i]))
                    .when(chosen.is_some() && !waiting, |s| {
                        s.child(
                            div()
                                .id(("shortcut-clear", i))
                                .px_2()
                                .cursor_pointer()
                                .text_color(rgba(th.dim))
                                .hover(|s| s.text_color(rgba(th.text)))
                                .child(ui::icon("\u{E711}", 10.))
                                .on_click(cx.listener(move |me, _, _, cx| {
                                    me.memory.shortcuts.remove(&a);
                                    me.remember();
                                    me.tell_host();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        pill(("shortcut", i), label, th)
                            .when(waiting, |s| s.border_color(rgba(th.neon[1])))
                            .when(chosen.is_none() && !waiting, |s| s.text_color(rgba(th.dim)))
                            .on_click(cx.listener(move |me, _, _, cx| {
                                me.waiting = if me.waiting == Some(a) { None } else { Some(a) };
                                cx.notify();
                            })),
                    )
            })
            .collect();
        let saver = [(t.saver_auto, Saver::Auto), (t.saver_always, Saver::Always), (t.saver_never, Saver::Never)].map(|(l, v)| {
            let click: ui::Click = Box::new(move |me, _, _| {
                me.memory.saver = v;
                me.remember();
            });
            (l, m.saver == v, click)
        });
        let languages = [(t.language_auto, Language::Auto), ("Français", Language::French), ("English", Language::English)].map(|(l, v)| {
            let click: ui::Click = Box::new(move |me, _, _| me.set_language(v));
            (l, m.language == v, click)
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(t.prefs))
            .child(self.wallpaper_block(th, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .items_start()
                    .child(div().text_xs().text_color(rgba(th.dim)).child(t.language))
                    .child(self.choices("languages", languages.into(), th, cx)),
            )            .child(div().flex().flex_col().gap_1().child(self.switch("tray", t.tray, m.tray, tray, th, cx)).when(m.tray, |s| s.child(note(t.tray_note))))
            .when(m.tray, |s| {
                let moved = m.mini && m.mini_at.is_some();
                s.child(
                    div().flex().flex_col().gap_1().child(self.switch("mini", t.mini, m.mini, mini, th, cx)).when(moved, |s| {
                        s.child(
                            div()
                                .id("mini-home")
                                .pl(px(42.))
                                .text_xs()
                                .cursor_pointer()
                                .text_color(rgba(th.neon[1]))
                                .child(t.mini_home)
                                .on_click(cx.listener(|me, _, _, cx| {
                                    me.memory.mini_at = None;
                                    me.remember();
                                    cx.notify();
                                })),
                        )
                    }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.switch("startup", t.startup, self.startup, startup, th, cx))
                    .child(note(t.startup_note)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .items_start()
                    .child(div().text_xs().text_color(rgba(th.dim)).child(t.saver))
                    .child(self.choices("saver", saver.into(), th, cx))
                    .child(div().text_xs().text_color(rgba(th.dim)).child(t.saver_note)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(rgba(th.dim)).child(t.shortcuts))
                    .children(rows)
                    .child(div().text_xs().text_color(rgba(th.dim)).child(t.shortcut_help)),
            )
            .children(self.update_settings(th, cx))
    }

    fn wallpaper_block(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let file = self.memory.wallpaper.as_ref();
        let name = file.map(|f| f.file_name().unwrap_or(f.as_os_str()).to_string_lossy().into_owned());
        let note = match self.wall {
            Wall::Failed(wallpaper::Problem::Missing) => (t.wall_missing, th.alert),
            Wall::Failed(wallpaper::Problem::Unreadable) => (t.wall_bad, th.alert),
            Wall::Loading => (t.wall_loading, th.dim),
            Wall::Shown if self.wall_frozen && self.memory.calm => (t.wall_calm, th.neon[2]),
            Wall::Shown if self.wall_frozen => (t.wall_saving, th.neon[2]),
            _ => (t.wall_help, th.dim),
        };
        let pick = pill("wall-pick", if file.is_some() { t.wall_change } else { t.wall_pick }, th);
        let small = |s: &'static str| div().text_xs().text_color(rgba(th.dim)).child(s);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(small(t.wall))
            .children(name.map(|n| div().text_sm().truncate().child(n)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(pick.on_click(cx.listener(|me, _, _, cx| me.pick_wallpaper(cx))))
                    .when(file.is_some(), |s| {
                        s.child(pill("wall-none", t.wall_none, th).on_click(cx.listener(|me, _, _, cx| {
                            me.memory.wallpaper = None;
                            me.remember();
                            cx.notify();
                        })))
                    }),
            )
            .child(div().text_xs().text_color(rgba(note.1)).child(note.0))
            .when(self.wall == Wall::Shown, |s| s.child(self.clearness(th, cx)))
    }

    pub fn set_startup(&mut self, on: bool) {
        if system::set_startup(on) {
            self.startup = on;
        } else {
            self.say(self.t.write_failed, true);
        }
    }
}

pub fn open_main(oxy: Entity<Oxy>, cx: &mut App) {
    // Room for the task bar on small screens.
    let tall = cx.primary_display().map_or(px(720.), |d| (d.bounds().size.height - px(56.)).clamp(px(660.), px(720.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1080.), tall), cx))),
        titlebar: Some(TitlebarOptions { title: Some("OxyVibe".into()), appears_transparent: true, ..Default::default() }),
        window_min_size: Some(size(px(980.), px(660.))),
        // The spectrum already chooses its own pace.
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| cx.new(|cx| stage::Stage::new(oxy, window, cx))).detach_and_log_err(cx);
    cx.activate(true);
}
