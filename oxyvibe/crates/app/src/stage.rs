//! Root of the window: background, live spectrum, then the interface above.
//! The spectrum changes 30 times a second; the interface is kept as it is
//! meanwhile, which costs much less than drawing all of it again.
use crate::look::*;
use crate::*;
use crate::system::Sight;
use crate::wallpaper::{Event, Wallpaper};
use gpui::prelude::*;
use windows::Win32::Foundation::HWND;

/// Width of the three window buttons.
pub const BUTTONS: f32 = 138.;

pub struct Stage {
    oxy: Entity<Oxy>,
    light: Entity<Light>,
}

impl Stage {
    pub fn new(oxy: Entity<Oxy>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        oxy.update(cx, |me, cx| me.attach(window, cx));
        let hwnd = match raw_window_handle::HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            Ok(raw_window_handle::RawWindowHandle::Win32(h)) => Some(HWND(h.hwnd.get() as *mut _)),
            _ => None,
        };
        let light = cx.new(|cx| Light::new(oxy.clone(), hwnd, cx));
        Self { oxy, light }
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = self.oxy.read(cx).theme(window).0;
        // Windows asks where these zones are. The toolkit forgets the ones of a
        // kept interface, so they are drawn here, each time.
        let button = |id: &'static str, icon: &'static str, area: WindowControlArea| {
            let danger = area == WindowControlArea::Close;
            div()
                .id(id)
                .h_full()
                .w(px(BUTTONS / 3.))
                .flex()
                .items_center()
                .justify_center()
                .font_family(ui::ICONS)
                .text_size(px(10.))
                .window_control_area(area)
                .occlude()
                .hover(move |s| if danger { s.bg(rgba(0xe81123ff)).text_color(rgba(0xffffffff)) } else { s.bg(rgba(th.track)) })
                .child(icon)
        };
        let max = if window.is_maximized() { "\u{E923}" } else { "\u{E922}" };
        let bar = || div().absolute().top_0().h(px(40.)).flex().items_center().text_color(rgba(th.text));
        let drag = bar()
            .left(px(46.))
            .right(px(BUTTONS + 84.))
            .px_2()
            .gap_2()
            .window_control_area(WindowControlArea::Drag)
            .child(div().size(px(9.)).rounded_full().bg(rgba(th.neon[0])).shadow(th.glow(th.neon[0], 0.9, 10.)))
            .child(div().font_family("Segoe UI").text_sm().font_weight(FontWeight::BOLD).child("OxyVibe"));
        let whole = StyleRefinement::default().absolute().inset_0().size_full();
        div()
            .relative()
            .size_full()
            .bg(linear_gradient(160., linear_color_stop(rgba(th.tint), 0.), linear_color_stop(rgba(th.base), 0.6)))
            .child(self.light.clone())
            .child(AnyView::from(self.oxy.clone()).cached(whole))
            .child(drag)
            .child(
                bar()
                    .right_0()
                    .child(button("min", "\u{E921}", WindowControlArea::Min))
                    .child(button("max", max, WindowControlArea::Max))
                    .child(button("close", "\u{E8BB}", WindowControlArea::Close)),
            )
    }
}

/// Everything that moves with the music, and the panel it lights.
struct Light {
    oxy: Entity<Oxy>,
    capture: capture::Capture,
    motion: Motion,
    moving: bool,
    demo: bool,
    sight: Sight,
    saving: bool,
    checked: Option<Instant>,
    hwnd: Option<HWND>,
    wall: Option<Wallpaper>,
    /// The file `wall` was asked to show.
    file: Option<PathBuf>,
    /// Counts the files asked for, to ignore answers about older ones.
    turn: u32,
}

impl Light {
    fn new(oxy: Entity<Oxy>, hwnd: Option<HWND>, cx: &mut Context<Self>) -> Self {
        let (tell, mut fresh) = futures::channel::mpsc::channel(1);
        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                let seconds = last.elapsed().as_secs_f32();
                last = Instant::now();
                let Ok(wait) = this.update(cx, |me, cx| me.animate(seconds, cx)) else { break };
                let timer = cx.background_executor().timer(wait);
                futures::future::select(std::pin::pin!(timer), fresh.next()).await;
            }
        })
        .detach();
        let demo = std::env::var_os("OXYVIBE_DEMO").is_some();
        // Nothing is behind this new window yet.
        oxy.update(cx, |me, _| me.wall = Wall::None);
        Self {
            oxy,
            capture: capture::Capture::new(tell),
            motion: Motion::default(),
            moving: false,
            demo,
            sight: Sight::Front,
            saving: false,
            checked: None,
            hwnd,
            wall: None,
            file: None,
            turn: 0,
        }
    }

    /// Follows the setting, and rests when nobody looks.
    fn follow_wallpaper(&mut self, cx: &mut Context<Self>) {
        let oxy = self.oxy.read(cx);
        let play = self.sight != Sight::Hidden && !self.saving && !oxy.memory.calm;
        if self.file != oxy.memory.wallpaper {
            self.file = oxy.memory.wallpaper.clone();
            self.turn += 1;
            let state = match self.file.clone() {
                None => {
                    // The interface becomes opaque first.
                    let turn = self.turn;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(300)).await;
                        let _ = this.update(cx, |me, _| {
                            if me.turn == turn {
                                me.wall = None;
                            }
                        });
                    })
                    .detach();
                    Wall::None
                }
                Some(file) => self.open_wallpaper(file, cx),
            };
            self.set_wall(state, cx);
        }
        if let Some(w) = &self.wall {
            w.play(play);
        }
        let frozen = (self.saving || self.oxy.read(cx).memory.calm) && self.wall.as_ref().is_some_and(Wallpaper::moving);
        if frozen != self.oxy.read(cx).wall_frozen {
            self.oxy.update(cx, |me, cx| {
                me.wall_frozen = frozen;
                cx.notify();
            });
            gpui_platform_windows::request_frame();
        }
    }

    fn open_wallpaper(&mut self, file: PathBuf, cx: &mut Context<Self>) -> Wall {
        if self.wall.is_none() {
            self.wall = self.hwnd.and_then(|h| Wallpaper::new(h).ok());
        }
        let shown = self.oxy.read(cx).wall == Wall::Shown;
        let Some(w) = &mut self.wall else { return Wall::Failed(wallpaper::Problem::Unreadable) };
        let (tell, mut events) = futures::channel::mpsc::channel(4);
        w.open(file, tell);
        let turn = self.turn;
        cx.spawn(async move |this, cx| {
            while let Some(e) = events.next().await {
                let _ = this.update(cx, |me, cx| {
                    if me.turn == turn {
                        me.wallpaper_event(e, cx);
                    }
                });
            }
        })
        .detach();
        if shown { Wall::Shown } else { Wall::Loading }
    }

    fn wallpaper_event(&mut self, e: Event, cx: &mut Context<Self>) {
        let state = match e {
            Event::Ready(p) => match self.wall.as_mut().map(|w| w.show(p)) {
                Some(Ok(())) => Wall::Shown,
                _ => Wall::Failed(wallpaper::Problem::Unreadable),
            },
            Event::Failed(p) => Wall::Failed(p),
            Event::Lost => {
                // Everything is made again at the next turn.
                (self.wall, self.file) = (None, None);
                Wall::None
            }
        };
        self.set_wall(state, cx);
    }

    fn set_wall(&mut self, state: Wall, cx: &mut Context<Self>) {
        self.oxy.update(cx, |me, cx| {
            me.wall = state;
            cx.notify();
        });
        cx.notify();
        gpui_platform_windows::request_frame();
    }

    /// One picture. Returns the time until the next one: long when there is
    /// nothing to draw, or nobody to see it.
    fn animate(&mut self, seconds: f32, cx: &mut Context<Self>) -> Duration {
        if self.checked.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
            self.checked = Some(Instant::now());
            self.sight = system::sight();
            self.saving = match self.oxy.read(cx).memory.saver {
                Saver::Auto => system::saving_power(),
                Saver::Always => true,
                Saver::Never => false,
            };
        }
        self.follow_wallpaper(cx);
        let oxy = self.oxy.read(cx);
        let calm = oxy.memory.calm;
        let pace = Duration::from_millis(match (self.sight, self.saving) {
            (Sight::Front, false) => 30,
            (Sight::Front, true) | (Sight::Behind, false) => 50,
            _ => 400,
        });
        let pace = if calm { pace.max(Duration::from_millis(60)) } else { pace };
        let seen = self.sight == Sight::Front || self.sight == Sight::Behind && !self.saving;
        let on = seen && (oxy.memory.spectrum != SpectrumKind::Off || oxy.memory.halo);
        self.capture.listen(oxy.selected.as_deref().filter(|_| on), pace);
        let heard = self.capture.levels().filter(|_| on);
        let mut target = heard.unwrap_or([0.0; BARS]);
        // Developer pictures, without playing anything.
        if on && self.demo {
            target = std::array::from_fn(|i| (0.75 - i as f32 * 0.006 + 0.16 * (i as f32 * 1.7).sin()).max(0.0));
        }
        let was = self.moving;
        self.moving = if on { self.motion.step(&target, seconds, calm) } else { false };
        if !on {
            self.motion = Motion::default();
        }
        if self.moving || was {
            cx.notify();
            // The library sleeps otherwise.
            gpui_platform_windows::request_frame();
        }
        if heard.is_some() && !self.demo {
            // The next analysis wakes us up.
            pace * 4
        } else if self.moving {
            pace
        } else { Duration::from_millis(if on { 150 } else { 400 }) }
    }
}

impl Render for Light {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(w) = &mut self.wall {
            let (size, scale) = (window.viewport_size(), window.scale_factor());
            w.fit(f32::from(size.width) * scale, f32::from(size.height) * scale);
        }
        let oxy = self.oxy.read(cx);
        let (th, _) = oxy.theme(window);
        let (panel, curve) = (oxy.panel_area.get(), oxy.curve_area.get());
        let kind = oxy.memory.spectrum;
        let halo_on = oxy.memory.halo;
        let force = self.motion.bass * if oxy.memory.calm { 0.4 } else { 1.0 };
        let (moving, levels) = (self.moving, self.motion.levels);
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(panel.origin.x)
                    .top(panel.origin.y)
                    .w(panel.size.width)
                    .h(panel.size.height)
                    .rounded(px(th.round))
                    // Under the halo, almost opaque: a hint of light, but readable.
                    .bg(rgba(if halo_on { th.card & 0xffffff00 | 0xd6 } else { th.panel }))
                    .when(halo_on && moving, |s| {
                        s.shadow(vec![
                            halo(th.neon[0], force * 0.75, 130.).spread_radius(px(force * 26.)),
                            halo(th.neon[0], force, 46.),
                            halo(th.neon[1], force, 12.),
                        ])
                    }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        if moving {
                            ui::paint_spectrum(kind, &levels, curve, th, window);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
