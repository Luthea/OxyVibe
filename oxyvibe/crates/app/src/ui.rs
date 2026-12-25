//! Drawing of the window.
use crate::controls::*;
use crate::look::*;
use crate::*;
use gpui::prelude::*;
use oxyvibe_core::presets::Style;

/// Present on Windows 10 and 11.
pub const ICONS: &str = "Segoe MDL2 Assets";
const WHITE: u32 = 0xffffffff;

pub type Click = Box<dyn Fn(&mut Oxy, &mut Window, &mut Context<Oxy>)>;

pub fn icon(glyph: &'static str, size: f32) -> Div {
    div().font_family(ICONS).text_size(px(size)).child(glyph)
}

/// In front of a preset: a dot, or a star for a favourite.
pub fn mark(color: u32, lit: bool, favorite: bool, th: Theme) -> Div {
    if favorite {
        // As wide as the dot, so that the names stay aligned.
        return icon("\u{E735}", 11.).w(px(7.)).flex().justify_center().text_color(rgba(if lit { th.neon[0] } else { th.neon[1] }));
    }
    div().flex_none().size(px(7.)).rounded_full().bg(rgba(color)).when(lit, |s| s.shadow(th.glow(color, 0.9, 8.)))
}

pub fn pill(id: impl Into<ElementId>, label: impl IntoElement, th: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_3()
        .py_1p5()
        .rounded(px(th.pill))
        .border_1()
        .border_color(rgba(th.line))
        .bg(rgba(th.panel))
        .text_xs()
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(th.track)))
        .child(label)
}
pub fn bright(b: Stateful<Div>, color: u32, th: Theme) -> Stateful<Div> {
    b.bg(rgba(color)).text_color(rgba(ink(color))).font_weight(FontWeight::SEMIBOLD).shadow(th.glow(color, 0.5, 14.)).hover(|s| s.opacity(0.9))
}

/// Bars or wave, on the same frequency axis as the curve.
pub fn paint_spectrum(kind: SpectrumKind, levels: &[f32; BARS], b: Bounds<Pixels>, th: Theme, window: &mut Window) {
    let step = b.size.width / BARS as f32;
    let floor = b.origin.y + b.size.height;
    let top = |i: usize| floor - b.size.height * 0.94 * levels[i];
    let x = |i: usize| b.origin.x + step * (i as f32 + 0.5);
    match kind {
        SpectrumKind::Bars => {
            for i in (0..BARS).filter(|i| levels[*i] > 0.0) {
                let color = Hsla::from(rgba(th.at(20.0 * 1000f64.powf(i as f64 / BARS as f64)))).opacity(0.42);
                let bar = Bounds::from_corners(point(x(i) - step * 0.36, top(i)), point(x(i) + step * 0.36, floor));
                window.paint_quad(fill(bar, color).corner_radii(Corners { top_left: px(2.), top_right: px(2.), ..Default::default() }));
            }
        }
        SpectrumKind::Wave => {
            let color = |a: f32| {
                linear_gradient(
                    90.,
                    linear_color_stop(Hsla::from(rgba(th.neon[0])).opacity(a), 0.),
                    linear_color_stop(Hsla::from(rgba(th.neon[2])).opacity(a), 1.),
                )
            };
            // Rounded: each point only pulls the line towards it.
            let trace = |p: &mut PathBuilder| {
                for i in 1..BARS - 1 {
                    let middle = point((x(i) + x(i + 1)) / 2., (top(i) + top(i + 1)) / 2.);
                    p.curve_to(middle, point(x(i), top(i)));
                }
                p.line_to(point(b.origin.x + b.size.width, top(BARS - 1)));
            };
            let start = point(b.origin.x, top(0));
            let mut body = PathBuilder::fill();
            body.move_to(point(b.origin.x, floor));
            body.line_to(start);
            trace(&mut body);
            body.line_to(point(b.origin.x + b.size.width, floor));
            body.close();
            let mut edge = PathBuilder::stroke(px(2.));
            edge.move_to(start);
            trace(&mut edge);
            for (path, alpha) in [(body, 0.28), (edge, 0.6)] {
                if let Ok(p) = path.build() {
                    window.paint_path(p, color(alpha));
                }
            }
        }
        SpectrumKind::Halo | SpectrumKind::Off => {}
    }
}

impl Oxy {
    /// A row of choices, one of them lit.
    pub fn choices(&self, id: &'static str, items: Vec<(&'static str, bool, Click)>, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<_> = items
            .into_iter()
            .enumerate()
            .map(|(i, (label, on, click))| {
                div()
                    .id((id, i))
                    .px_2p5()
                    .py_1()
                    .rounded(px(th.pill))
                    .text_xs()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .map(|s| {
                        if on {
                            s.bg(rgba(th.neon[1])).text_color(rgba(ink(th.neon[1]))).font_weight(FontWeight::SEMIBOLD)
                        } else {
                            s.text_color(rgba(th.dim)).hover(|s| s.text_color(rgba(th.text)))
                        }
                    })
                    .on_click(cx.listener(move |me, _, window, cx| {
                        click(me, window, cx);
                        cx.notify();
                    }))
                    .child(label)
            })
            .collect();
        div().flex().flex_none().p(px(3.)).gap(px(2.)).rounded(px(th.pill + 2.)).bg(rgba(th.track)).children(items)
    }

    // ------------------------------------------------------------ controls

    /// Mouse wheel, double-click and drag, shared by sliders and knobs.
    fn grab(&self, el: Div, c: Control, turn: bool, cx: &mut Context<Self>) -> Div {
        let areas = self.areas.clone();
        el.relative()
            .child(canvas(move |b, _, _| { areas.borrow_mut().insert(c, b); }, |_, _, _, _| {}).absolute().size_full())
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |me, e: &MouseDownEvent, _, cx| {
                    if let Control::Gain(i) = c {
                        me.band = i;
                    }
                    me.drag = None;
                    if e.click_count >= 2 {
                        if let Some(v) = c.neutral() {
                            me.change(c, v, cx);
                        }
                    } else {
                        let grip = if turn { Grip::Turn(e.position.y, c.to_unit(c.get(&me.settings))) } else { Grip::Slide };
                        let d = Drag { control: c, grip, from: e.position };
                        me.drag = Some(d);
                        me.drag_to(d, e.position, cx);
                    }
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(move |me, e: &ScrollEvent, _, cx| {
                let up = e.delta.pixel_delta(px(20.)).y;
                if up != px(0.) {
                    let v = c.nudge(c.get(&me.settings), if up > px(0.) { 1.0 } else { -1.0 });
                    me.change(c, v, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn holding(&self, c: Control) -> bool {
        self.drag.is_some_and(|d| d.control == c)
    }

    fn slider(&self, c: Control, color: u32, big: bool, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let f = c.to_unit(c.get(&self.settings)) as f32;
        let zero = c.origin() as f32;
        let (from, len) = (f.min(zero), (f - zero).abs());
        let hot = self.holding(c);
        // Thickness of the track, size of the handle.
        let (w, k) = if big { (8., 30.) } else { (6., 18.) };
        let track = div().absolute().rounded_full().bg(rgba(th.track));
        let fill = div().absolute().rounded_full().bg(rgba(color)).shadow(th.glow(color, 0.55, 14.));
        let (kw, kh) = match (th.fader, c.vertical()) {
            (false, _) => (k, k),
            (true, true) => (k * 1.25, k * 0.65),
            (true, false) => (k * 0.65, k * 1.25),
        };
        let mark = div().rounded_full().bg(rgba(color));
        let mark = if c.vertical() { mark.w_full().h(px(2.)).mx(px(2.)) } else { mark.h_full().w(px(2.)).my(px(2.)) };
        let knob = div()
            .absolute()
            .w(px(kw))
            .h(px(kh))
            .flex()
            .items_center()
            .justify_center()
            .when(th.fader, |s| s.rounded(px(3.)).child(mark))
            .when(!th.fader, |s| s.rounded_full())
            .bg(rgba(if th.fader { 0xdcd6caff } else { WHITE }))
            .map(|s| if th.fader { s.border_1().border_color(rgba(0x00000066)) } else { s.border_2().border_color(rgba(color)) })
            .shadow(th.glow(color, if hot { 0.95 } else { 0.6 }, if hot { 26. } else { 12. }));
        let half = relative(0.5);
        let (track, fill, knob, area) = if c.vertical() {
            (
                track.top_0().bottom_0().left(half).ml(px(-w / 2.)).w(px(w)),
                fill.left(half).ml(px(-w / 2.)).w(px(w)).bottom(relative(from)).h(relative(len)),
                knob.left(half).ml(px(-kw / 2.)).bottom(relative(f)).mb(px(-kh / 2.)),
                div().h_full().w(if big { px(64.) } else { px(30.) }),
            )
        } else {
            (
                track.left_0().right_0().top(half).mt(px(-w / 2.)).h(px(w)),
                fill.top(half).mt(px(-w / 2.)).h(px(w)).left(relative(from)).w(relative(len)),
                knob.top(half).mt(px(-kh / 2.)).left(relative(f)).ml(px(-kw / 2.)),
                div().h(px(26.)).w_full(),
            )
        };
        self.grab(area, c, false, cx).child(track).child(fill).child(knob)
    }

    fn knob(&self, c: Control, color: u32, size_: f32, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let f = c.to_unit(c.get(&self.settings));
        let zero = c.origin();
        let hot = self.holding(c);
        let dial = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let center = b.center();
                let r = b.size.width.min(b.size.height) * 0.5 - px(3.);
                // From 7 o'clock to 5 o'clock.
                let at = |f: f64, r: Pixels| {
                    let a = (135.0 + 270.0 * f).to_radians();
                    point(center.x + r * a.cos() as f32, center.y + r * a.sin() as f32)
                };
                let mut arc = |from: f64, to: f64, width: f32, color: Hsla| {
                    if to - from < 1e-4 {
                        return;
                    }
                    let mut p = PathBuilder::stroke(px(width));
                    p.move_to(at(from, r));
                    (1..=40).for_each(|i| p.line_to(at(from + (to - from) * i as f64 / 40.0, r)));
                    if let Ok(p) = p.build() {
                        window.paint_path(p, color);
                    }
                };
                let c = Hsla::from(rgba(color));
                let width = if size_ > 60. { 6. } else { 4. };
                arc(0.0, 1.0, width, rgba(th.track).into());
                arc(f.min(zero), f.max(zero), width * 2.4, c.opacity(0.25));
                arc(f.min(zero), f.max(zero), width, c);
                let mut hand = PathBuilder::stroke(px(width * 0.6));
                hand.move_to(at(f, r * 0.35));
                hand.line_to(at(f, r * 0.68));
                if let Ok(p) = hand.build() {
                    window.paint_path(p, rgba(th.text));
                }
            },
        )
        .size_full();
        let face = div()
            .absolute()
            .inset(px(size_ * 0.14))
            .rounded_full()
            .bg(rgba(th.track))
            .when(hot, |s| s.shadow(th.glow(color, 0.7, 20.)));
        self.grab(div().size(px(size_)).flex_none(), c, true, cx).child(face).child(div().absolute().size_full().child(dial))
    }

    /// Sliders or knobs, side by side: three in simple mode, one per band otherwise.
    fn cells(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let knobs = self.memory.controls == ControlStyle::Knobs;
        let row = div().flex_1().min_h_0().flex();
        if !self.memory.advanced {
            let cells: Vec<_> = (0..3)
                .map(|i| {
                    let c = Control::Simple(i);
                    let color = th.neon[i];
                    let value = div().text_lg().font_weight(FontWeight::BOLD).text_color(rgba(color)).child(c.label(&self.settings, self.french));
                    let title = div().flex().items_baseline().gap_2().child(div().text_sm().child(self.t.simple[i])).child(value);
                    let body = div().flex_1().min_h_0().flex().items_center().justify_center();
                    let body = if knobs {
                        body.child(self.knob(c, color, 118., th, cx))
                    } else {
                        body.pt_5().pb_4().child(self.slider(c, color, true, th, cx))
                    };
                    div().flex_1().h_full().flex().flex_col().items_center().child(title).child(body)
                })
                .collect();
            return row.children(cells);
        }
        let bands = &self.settings.sound.bands;
        if bands.is_empty() {
            return row.items_center().justify_center().text_sm().text_color(rgba(th.dim)).child(self.t.no_band);
        }
        let size_ = if bands.len() > 14 { 34. } else if bands.len() > 10 { 44. } else { 56. };
        let cells: Vec<_> = bands
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let c = Control::Gain(i);
                let color = th.at(b.freq);
                let chosen = i == self.band;
                let short = short_freq(b.freq, self.french);
                // The unit only fits while the columns are wide enough.
                let freq = match short.strip_suffix('k') {
                    _ if bands.len() > 12 => short,
                    Some(k) => format!("{k} kHz"),
                    None => format!("{short} Hz"),
                };
                let value = c.label(&self.settings, self.french).replace(" dB", "");
                let body = div().flex_1().min_h_0().py_3().flex().items_center().justify_center();
                let body = if !has_gain(b.kind) {
                    body.child(div().text_xs().text_color(rgba(th.dim)).child(if b.kind == FilterKind::HighPass { "◢" } else { "◣" }))
                } else if knobs {
                    body.child(self.knob(c, color, size_, th, cx))
                } else {
                    body.child(self.slider(c, color, false, th, cx))
                };
                div()
                    .id(("band", i))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .py_1()
                    .rounded(px(th.round * 0.5))
                    .flex()
                    .flex_col()
                    .items_center()
                    .when(chosen, |s| s.bg(rgba(th.track)))
                    .when(!b.on, |s| s.opacity(0.4))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |me, _, _, cx| {
                        me.band = i;
                        cx.notify();
                    }))
                    .text_size(px(11.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgba(color)).child(value))
                    .child(body)
                    .child(div().text_color(rgba(if chosen { th.text } else { th.dim })).child(freq))
            })
            .collect();
        row.gap(px(2.)).children(cells)
    }

    /// Details of the chosen band.
    fn band_editor(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let i = self.band;
        let bar = div().flex_none().h(px(74.)).pt_2().border_t_1().border_color(rgba(th.line)).flex().flex_col().justify_between();
        let add = pill("add", self.t.add_band, th).on_click(cx.listener(|me, _, _, cx| {
            // In the widest gap, so that it does not hide another band.
            let mut f: Vec<f64> = me.settings.sound.bands.iter().map(|b| b.freq).collect();
            f.extend([30.0, 16_000.0]);
            f.sort_by(f64::total_cmp);
            let gap = f.windows(2).max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0]))).map_or(1000.0, |w| (w[0] * w[1]).sqrt());
            me.add_band(gap, 0.0);
            cx.notify();
        }));
        let Some(b) = self.settings.sound.bands.get(i).copied() else {
            return bar.child(div().flex().child(div().flex_1()).child(add));
        };
        let color = th.at(b.freq);
        let kinds = FilterKind::ALL
            .into_iter()
            .enumerate()
            .map(|(n, kind)| {
                let click: Click = Box::new(move |me, _, _| {
                    if let Some(b) = me.settings.sound.bands.get_mut(i) {
                        b.kind = kind;
                    }
                    me.push();
                });
                (self.t.kinds[n], kind == b.kind, click)
            })
            .collect();
        let power = pill("band-on", if b.on { self.t.on } else { self.t.off }, th)
            .when(b.on, |s| bright(s, color, th))
            .on_click(cx.listener(move |me, _, _, cx| {
                if let Some(b) = me.settings.sound.bands.get_mut(i) {
                    b.on = !b.on;
                }
                me.push();
                cx.notify();
            }));
        let remove = pill("band-remove", self.t.remove_band, th).on_click(cx.listener(move |me, _, _, cx| {
            me.remove_band(i);
            cx.notify();
        }));
        let detail = |me: &Self, c: Control, name: &'static str, cx: &mut Context<Self>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .text_xs()
                .child(div().flex_none().text_color(rgba(th.dim)).child(name))
                .child(div().flex_1().min_w_0().child(me.slider(c, color, false, th, cx)))
                .child(div().flex_none().w(px(58.)).font_weight(FontWeight::SEMIBOLD).child(c.label(&me.settings, me.french)))
        };
        bar.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(power)
                .child(self.choices("kind", kinds, th, cx))
                .child(div().flex_1())
                .child(remove)
                .child(add),
        )
        .child(
            div()
                .flex()
                .gap_4()
                .child(detail(self, Control::Freq(i), self.t.freq, cx))
                .when(has_gain(b.kind), |s| s.child(detail(self, Control::Level(i), self.t.gain, cx)))
                .child(detail(self, Control::Width(i), self.t.width, cx)),
        )
    }

    // --------------------------------------------------------------- curve

    fn curve(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let sound = self.settings.sound.clone();
        let lit = self.settings.enabled && !self.comparing;
        let span = self.span;
        let area = self.curve_area.clone();
        let picture = canvas(
            move |b, window, _| place(&area, b, window),
            move |b, _, window, _| {
                let (w, h) = (b.size.width, b.size.height);
                let x = |f: f64| b.origin.x + w * ((f / 20.0).log10() / 3.0) as f32;
                let y = |db: f64| b.origin.y + h * (0.5 - (db / span).clamp(-0.5, 0.5) as f32);
                let line = |o: Point<Pixels>, s: Size<Pixels>, c: Hsla| fill(Bounds::new(o, s), c);
                let grid = Hsla::from(rgba(th.line));
                for f in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
                    window.paint_quad(line(point(x(f), b.origin.y), size(px(1.), h), grid.opacity(0.6)));
                }
                for db in [-24.0, -12.0, 0.0, 12.0, 24.0] {
                    if db < span / 2.0 && db > -span / 2.0 {
                        let c = if db == 0.0 { grid } else { grid.opacity(0.6) };
                        window.paint_quad(line(point(b.origin.x, y(db)), size(w, px(1.)), c));
                    }
                }
                let n = 240;
                let points: Vec<_> = (0..=n)
                    .map(|i| {
                        let f = 20.0 * 1000f64.powf(i as f64 / n as f64);
                        point(x(f), y(if lit { sound.preamp_db + curve_db(&sound, f, RATE) } else { 0.0 }))
                    })
                    .collect();
                let gradient = |a: f32| {
                    linear_gradient(
                        90.,
                        linear_color_stop(Hsla::from(rgba(th.neon[0])).opacity(a), 0.),
                        linear_color_stop(Hsla::from(rgba(th.neon[2])).opacity(a), 1.),
                    )
                };
                let mut area = PathBuilder::fill();
                area.move_to(point(b.origin.x, y(0.0)));
                points.iter().for_each(|p| area.line_to(*p));
                area.line_to(point(b.origin.x + w, y(0.0)));
                area.close();
                if let Ok(p) = area.build() {
                    window.paint_path(p, gradient(0.22));
                }
                for (width, alpha) in [(9., 0.16), (2.5, 1.)] {
                    let mut stroke = PathBuilder::stroke(px(width));
                    stroke.move_to(points[0]);
                    points[1..].iter().for_each(|p| stroke.line_to(*p));
                    if let Ok(p) = stroke.build() {
                        window.paint_path(p, gradient(if lit { alpha } else { alpha * 0.35 }));
                    }
                }
            },
        )
        .absolute()
        .size_full();

        let advanced = self.memory.advanced;
        let nodes: Vec<_> = self
            .nodes()
            .into_iter()
            .map(|(c, freq, db, on)| {
                let (fx, fy) = (((freq / 20.0).log10() / 3.0) as f32, (0.5 - (db / span).clamp(-0.5, 0.5)) as f32);
                let index = if let Control::Gain(i) = c { Some(i) } else { None };
                let chosen = index == Some(self.band) || self.holding(c);
                let color = th.at(freq);
                let r = if chosen || !advanced { 18. } else { 13. };
                div()
                    .absolute()
                    .left(relative(fx))
                    .top(relative(fy))
                    .ml(px(-r / 2.))
                    .mt(px(-r / 2.))
                    .size(px(r))
                    .rounded_full()
                    .border_2()
                    .border_color(rgba(color))
                    .bg(rgba(if chosen { WHITE } else { th.card }))
                    .shadow(th.glow(color, if chosen { 0.9 } else { 0.4 }, if chosen { 18. } else { 8. }))
                    .when(!on, |s| s.opacity(0.4))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |me, e: &MouseDownEvent, _, cx| {
                            me.band = index.unwrap_or(me.band);
                            me.drag = None;
                            if e.click_count >= 2 {
                                me.change(c, 0.0, cx);
                            } else {
                                me.drag = Some(Drag { control: c, grip: Grip::Node, from: e.position });
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .when_some(index, |s, i| {
                        s.on_mouse_down(MouseButton::Right, cx.listener(move |me, _, _, cx| {
                            me.remove_band(i);
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .on_scroll(cx.listener(move |me, e: &ScrollEvent, _, cx| {
                            let up = e.delta.pixel_delta(px(20.)).y;
                            if up != px(0.) {
                                me.band = i;
                                let c = Control::Width(i);
                                let v = c.nudge(c.get(&me.settings), if up > px(0.) { 1.0 } else { -1.0 });
                                me.change(c, v, cx);
                            }
                        }))
                    })
            })
            .collect();
        div()
            .relative()
            .size_full()
            .child(picture)
            .when(advanced, |s| {
                s.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|me, e: &MouseDownEvent, _, cx| {
                        if e.click_count == 2 {
                            let (freq, db) = me.curve_point(e.position);
                            me.add_band(freq, db - me.settings.sound.preamp_db);
                            cx.notify();
                        }
                    }),
                )
            })
            .children(nodes)
    }

    // -------------------------------------------------------------- frame

    fn title_bar(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tool = |id: &'static str, glyph: &'static str, lit: bool| {
            div()
                .id(id)
                .h(px(30.))
                .w(px(36.))
                .flex_none()
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .occlude()
                .text_color(rgba(if lit { th.neon[1] } else { th.dim }))
                .hover(|s| s.bg(rgba(th.track)))
                .child(icon(glyph, 15.))
        };
        let burger = tool("sidebar", "\u{E700}", false).ml_2().on_click(cx.listener(|me, _, _, cx| {
            me.memory.sidebar_hidden = !me.memory.sidebar_hidden;
            me.remember();
            cx.notify();
        }));
        let brush = tool("look", "\u{E790}", self.panel == Some(Panel::Look)).on_click(cx.listener(|me, _, _, cx| {
            me.panel = Some(Panel::Look);
            cx.notify();
        }));
        let gear = tool("prefs", "\u{E713}", self.panel == Some(Panel::Prefs)).mr_2().on_click(cx.listener(|me, _, _, cx| {
            me.panel = Some(Panel::Prefs);
            cx.notify();
        }));
        div()
            .h(px(40.))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .child(burger)
            // The stage puts the name, the drag zone and the buttons here.
            .child(div().flex_1())
            .child(brush)
            .child(gear)
            .child(div().flex_none().w(px(stage::BUTTONS)))
    }

    fn preset_rows(&self, th: Theme, cx: &mut Context<Self>) -> Vec<Div> {
        let neutral = (!self.modified()).then(|| self.builtins[0].id.clone());
        let current = self.current().map(|p| p.id.clone()).or(neutral);
        let action = |id: String, label: String, click: Click, cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(id))
                .pl_8()
                .py_1()
                .rounded_md()
                .text_xs()
                .text_color(rgba(th.dim))
                .truncate()
                .cursor_pointer()
                .hover(|s| s.text_color(rgba(th.text)).bg(rgba(th.track)))
                .on_click(cx.listener(move |me, _, window, cx| {
                    click(me, window, cx);
                    cx.notify();
                }))
                .child(label)
        };
        self.listed()
            .into_iter()
            .map(|p| {
                let favorite = self.memory.favorites.contains(&p.id);
                let chosen = Some(&p.id) == current.as_ref();
                let open = self.menu.as_ref() == Some(&p.id);
                let (pick, toggle) = (p.id.clone(), p.id.clone());
                let row = div()
                    .id(SharedString::from(format!("preset-{}", p.id)))
                    .pl_3()
                    .pr_1()
                    .h(px(30.))
                    .rounded(px(th.round * 0.5))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .text_sm()
                    .map(|s| if chosen { s.bg(rgba(th.track)).font_weight(FontWeight::SEMIBOLD) } else { s.hover(|s| s.bg(rgba(th.panel))) })
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.menu = None;
                        me.go(Next::Preset(pick.clone()), cx);
                    }))
                    .child(mark(if chosen { th.neon[0] } else if p.builtin { th.track } else { th.neon[2] }, chosen, favorite, th))
                    .child(div().flex_1().min_w_0().truncate().child(p.name.clone()))
                    .child(
                        div()
                            .id(SharedString::from(format!("more-{}", p.id)))
                            .flex_none()
                            .size(px(24.))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgba(th.dim))
                            .hover(|s| s.bg(rgba(th.track)).text_color(rgba(th.text)))
                            .on_click(cx.listener(move |me, _, _, cx| {
                                me.menu = if me.menu.as_ref() == Some(&toggle) { None } else { Some(toggle.clone()) };
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .child(icon("\u{E712}", 12.)),
                    );
                let mut actions = vec![];
                if open {
                    let t = self.t;
                    let id = p.id.clone();
                    let star = id.clone();
                    let label = if favorite { t.unfavorite } else { t.favorite };
                    actions.push(action("a-star".into(), label.into(), Box::new(move |me, _, _| me.toggle_favorite(&star)), cx));
                    if !p.builtin {
                        let id = id.clone();
                        actions.push(action("a-rename".into(), t.rename.into(), Box::new(move |me, _, _| me.ask_name(Naming::Rename(id.clone()))), cx));
                    }
                    let copy = id.clone();
                    actions.push(action("a-copy".into(), t.duplicate.into(), Box::new(move |me, _, cx| me.duplicate(&copy, cx)), cx));
                    let out = id.clone();
                    actions.push(action("a-export".into(), t.export.into(), Box::new(move |me, _, cx| me.pick_export(Some(out.clone()), cx)), cx));
                    for (n, d) in self.devices.iter().enumerate().filter(|(_, d)| Some(&d.guid) != self.selected.as_ref()) {
                        let (id, guid) = (id.clone(), d.guid.clone());
                        actions.push(action(format!("a-use-{n}"), format!("{} {}", t.use_on, d.name), Box::new(move |me, _, _| me.use_on(&id, &guid)), cx));
                    }
                    if !p.builtin {
                        actions.push(action("a-delete".into(), t.delete.into(), Box::new(move |me, _, _| me.dialog = Some(Dialog::Delete(id.clone()))), cx));
                    }
                }
                div().flex_none().child(row).children(actions)
            })
            .collect()
    }

    fn sidebar(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<_> = self
            .devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let chosen = Some(&d.guid) == self.selected.as_ref();
                let guid = d.guid.clone();
                div()
                    .id(("device", i))
                    .flex_none()
                    .p_3()
                    .rounded(px(th.round * 0.75))
                    .border_1()
                    .border_color(rgba(if chosen { th.neon[1] } else { 0 }))
                    .when(chosen, |s| s.bg(rgba(th.panel)).shadow(th.glow(th.neon[1], 0.25, 16.)))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(th.track)))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        if me.selected.as_ref() != Some(&guid) && !me.busy {
                            me.go(Next::Device(guid.clone()), cx);
                        }
                    }))
                    .flex()
                    .gap_3()
                    .child(icon("\u{E7F6}", 18.).text_color(rgba(th.neon[1])))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(d.name.clone()))
                            .child(div().text_xs().text_color(rgba(th.dim)).truncate().child(d.maker.clone()))
                            .when(d.default, |s| s.child(div().text_xs().text_color(rgba(th.neon[2])).child(self.t.default))),
                    )
            })
            .collect();
        let heading = |s: &'static str| div().flex_none().px_1().text_xs().text_color(rgba(th.dim)).child(s);
        let link = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_1()
                .text_xs()
                .text_color(rgba(th.dim))
                .cursor_pointer()
                .hover(|s| s.text_color(rgba(th.text)))
                .child(label)
        };
        div()
            .w(px(244.))
            .flex_none()
            .h_full()
            .px_4()
            .pb_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading(self.t.outputs))
            .children(items)
            .when(self.devices.is_empty(), |s| s.child(div().text_sm().child(self.t.no_device)))
            .child(heading(self.t.presets).mt_2())
            .child(
                div()
                    .id("presets")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .children(self.preset_rows(th, cx)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(link("import", self.t.import).on_click(cx.listener(|me, _, _, cx| me.pick_import(cx))))
                    .child(link("export-all", self.t.export_all).on_click(cx.listener(|me, _, _, cx| me.pick_export(None, cx)))),
            )
            .when(self.active && !self.busy, |s| {
                s.child(link("remove", self.t.remove).on_click(cx.listener(|me, _, _, cx| me.helper("deactivate", cx))))
            })
    }

    fn header(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.settings.enabled;
        let state = match (self.active, self.playing) {
            (false, _) => self.t.not_installed.to_owned(),
            (true, false) => self.t.ready.to_owned(),
            (true, true) => format!("{}  ·  {} kHz", self.t.playing, localized((self.status.rate as f32 / 1000.0).to_string(), self.french)),
        };
        let name = self.devices.iter().find(|d| Some(&d.guid) == self.selected.as_ref());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(name.map_or_else(|| self.t.no_device.into(), |d| SharedString::from(d.name.clone()))),
                    )
                    .child(div().text_xs().text_color(rgba(if self.playing { th.neon[2] } else { th.dim })).child(state)),
            )
            .when(self.active, |s| {
                s.child(
                    pill("compare", if self.comparing { self.t.comparing } else { self.t.compare }, th).px_4().py_2().text_sm().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|me, _, _, cx| {
                            me.comparing = true;
                            me.push();
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    pill("power", if on { self.t.on } else { self.t.off }, th)
                        .px_4()
                        .py_2()
                        .text_sm()
                        .flex()
                        .flex_row_reverse()
                        .items_center()
                        .gap_2()
                        .child(icon("\u{E7E8}", 14.))
                        .when(on, |s| bright(s, th.neon[0], th))
                        .on_click(cx.listener(|me, _, _, cx| {
                            me.toggle_power(cx);
                        })),
                )
            })
    }

    /// Preset in use, save buttons, and how the equalizer is shown.
    fn toolbar(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let modified = self.modified();
        let name = self.current().map_or_else(|| if modified { t.unsaved.into() } else { self.builtins[0].name.clone() }, |p| p.name.clone());
        let mode = |label, on: bool| -> (&'static str, bool, Click) {
            (label, self.memory.advanced == on, Box::new(move |me, _, _| me.set_advanced(on)))
        };
        let style = |label, s: ControlStyle| -> (&'static str, bool, Click) {
            (label, self.memory.controls == s, Box::new(move |me, _, _| {
                me.memory.controls = s;
                me.remember();
            }))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(div().min_w_0().truncate().text_sm().font_weight(FontWeight::SEMIBOLD).child(name))
                    .when(modified && self.current().is_some(), |s| {
                        s.child(div().flex_none().text_xs().text_color(rgba(th.neon[0])).child(t.modified))
                    }),
            )
            .when(modified, |s| {
                s.child(bright(pill("save", t.save, th), th.neon[1], th).on_click(cx.listener(|me, _, _, cx| me.save(Next::Nothing, cx))))
            })
            .when(modified && self.current().is_some_and(|p| !p.builtin), |s| {
                s.child(pill("save-as", t.save_as, th).on_click(cx.listener(|me, _, _, cx| {
                    me.ask_name(Naming::New(Next::Nothing));
                    cx.notify();
                })))
            })
            .child(self.choices("mode", vec![mode(t.mode_simple, false), mode(t.mode_advanced, true)], th, cx))
            .child(self.choices(
                "style",
                vec![style(t.sliders, ControlStyle::Sliders), style(t.knobs, ControlStyle::Knobs), style(t.curve, ControlStyle::Curve)],
                th,
                cx,
            ))
    }

    fn banner(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let (title, body, action) = if self.active {
            (t.update_title, t.update_body, t.update)
        } else {
            (t.activate_title, t.activate_body, t.activate)
        };
        div()
            .flex_none()
            .px_4()
            .py_3()
            .rounded(px(th.round * 0.75))
            .border_1()
            .border_color(rgba(th.neon[1]))
            .bg(rgba(th.panel))
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().text_color(rgba(th.dim)).child(body)),
            )
            .child(
                bright(pill("activate", if self.busy { t.working } else { action }, th), th.neon[1], th)
                    .px_5()
                    .py_2()
                    .text_sm()
                    .on_click(cx.listener(|me, _, _, cx| me.helper("activate", cx))),
            )
    }

    fn small_control(&self, c: Control, name: &'static str, color: u32, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .px_4()
            .py_2()
            .rounded(px(th.round * 0.75))
            .bg(rgba(th.panel))
            .border_1()
            .border_color(rgba(th.line))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(rgba(th.dim)).child(name))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(c.label(&self.settings, self.french))),
            )
            .child(div().px_2().pt_1().child(self.slider(c, color, false, th, cx)))
    }

    fn footer(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let guarded = self.settings.protection;
        let nodes = self.memory.advanced;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .text_xs()
            .child(
                div()
                    .id("guard")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|me, _, _, cx| {
                        me.settings.protection = !me.settings.protection;
                        me.push();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(34.))
                            .h(px(18.))
                            .p(px(2.))
                            .rounded_full()
                            .flex()
                            .bg(rgba(if guarded { th.neon[2] } else { th.track }))
                            .when(guarded, |s| s.justify_end())
                            .child(div().size(px(14.)).rounded_full().bg(rgba(WHITE))),
                    )
                    .child(t.protection)
                    .child(
                        div()
                            .text_color(rgba(if guarded { th.dim } else { th.alert }))
                            .child(if guarded { t.protection_on } else { t.protection_off }),
                    ),
            )
            .child(match &self.message {
                Some((text, problem, _)) => div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(if *problem { th.alert } else { th.neon[2] }))
                    .child(text.clone()),
                None => div().text_color(rgba(th.dim)).child(if nodes { t.hint_nodes } else { t.hint }),
            }.flex_1().min_w_0().text_center().truncate())
            .child(pill("reset", t.reset, th).on_click(cx.listener(|me, _, _, cx| {
                me.settings.sound = Sound::default();
                me.settings.balance = 0.0;
                me.band = 0;
                me.push();
                cx.notify();
            })))
    }

    // ---------------------------------------------------------- appearance

    /// On or off, with its name.
    pub fn switch(&self, id: &'static str, label: &'static str, on: bool, click: Click, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .text_xs()
            .cursor_pointer()
            .on_click(cx.listener(move |me, _, window, cx| {
                click(me, window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex_none()
                    .w(px(34.))
                    .h(px(18.))
                    .p(px(2.))
                    .rounded_full()
                    .flex()
                    .bg(rgba(if on { th.neon[2] } else { th.track }))
                    .when(on, |s| s.justify_end())
                    .child(div().size(px(14.)).rounded_full().bg(rgba(WHITE))),
            )
            .child(label)
    }

    fn look_panel(&self, th: Theme, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, m) = (self.t, &self.memory);
        fn set(f: impl Fn(&mut Memory) + 'static) -> Click {
            Box::new(move |me, _, _| {
                f(&mut me.memory);
                me.remember();
            })
        }
        let styles = [(t.style_club, Style::Club), (t.style_sober, Style::Sober), (t.style_studio, Style::Studio)]
            .map(|(l, v)| (l, m.style == v, set(move |m| m.style = v)));
        let colors = [(t.colors_auto, ColorMode::Auto), (t.colors_light, ColorMode::Light), (t.colors_dark, ColorMode::Dark)]
            .map(|(l, v)| (l, m.colors == v, set(move |m| m.colors = v)));
        let spectrum = [
            (t.spectrum_bars, SpectrumKind::Bars),
            (t.spectrum_wave, SpectrumKind::Wave),
            (t.spectrum_off, SpectrumKind::Off),
        ]
        .map(|(l, v)| (l, m.spectrum == v, set(move |m| m.spectrum = v)));

        let hue = m.hue.unwrap_or(default_hue(m.style)).rem_euclid(360.0);
        let area = self.hue_area.clone();
        let strip = canvas(
            move |b, _, _| area.set(b),
            move |b, _, window, _| {
                let n = 60;
                let w = b.size.width / n as f32;
                for i in 0..n {
                    let o = point(b.origin.x + w * i as f32, b.origin.y);
                    let c = from_hue((i as f32 + 0.5) * 360.0 / n as f32, dark);
                    // One extra pixel, so that no gap shows between two colours.
                    window.paint_quad(fill(Bounds::new(o, size(w + px(if i + 1 < n { 1. } else { 0. }), b.size.height)), rgba(c)));
                }
            },
        )
        .absolute()
        .size_full();
        let strip = div()
            .relative()
            .h(px(20.))
            .cursor_pointer()
            .child(strip)
            .child(
                div()
                    .absolute()
                    .top(px(-3.))
                    .left(relative(hue / 360.0))
                    .ml(px(-5.))
                    .w(px(10.))
                    .h(px(26.))
                    .rounded_md()
                    .border_2()
                    .border_color(rgba(th.text))
                    .bg(rgba(from_hue(hue, dark))),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(|me, e: &MouseDownEvent, _, cx| me.pick_hue(e.position, cx)))
            .on_mouse_move(cx.listener(|me, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    me.pick_hue(e.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|me, _, _, _| me.remember()));
        let glow = self.switch("halo", t.halo, m.halo, set(|m| m.halo = !m.halo), th, cx);
        let calm = self.switch("calm", t.calm, m.calm, set(|m| m.calm = !m.calm), th, cx);
        let blur = self.switch("blur", t.blur, m.blur, set(|m| m.blur = !m.blur), th, cx);
        // A wallpaper takes the place of these.
        let clear = m.style == Style::Sober && self.mica_possible && self.wall != Wall::Shown;
        let live = clear && m.backdrop == Backdrop::Live;
        let backdrop = [
            (t.backdrop_wallpaper, Backdrop::Wallpaper),
            (t.backdrop_live, Backdrop::Live),
            (t.backdrop_solid, Backdrop::Solid),
        ]
        .map(|(l, v)| (l, m.backdrop == v, set(move |m| m.backdrop = v)));
        let name = |s: &'static str| div().text_xs().text_color(rgba(th.dim)).child(s);
        let row = |s: &'static str, body: AnyElement| div().flex().flex_col().items_start().gap_1p5().child(name(s)).child(body);
        div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child(t.look))
                    .child(row(t.style, self.choices("styles", styles.into(), th, cx).into_any_element()))
                    .child(row(t.colors, self.choices("colors", colors.into(), th, cx).into_any_element()))
                    .when(clear, |s| {
                        s.child(row(t.backdrop, self.choices("backdrop", backdrop.into(), th, cx).into_any_element()))
                    })
                    .when(live, |s| s.child(self.clearness(th, cx)).child(blur))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().flex().child(name(t.accent).flex_1()).when(m.hue.is_some(), |s| {
                                s.child(
                                    div()
                                        .id("accent-reset")
                                        .text_xs()
                                        .cursor_pointer()
                                        .text_color(rgba(th.dim))
                                        .hover(|s| s.text_color(rgba(th.text)))
                                        .child(t.accent_reset)
                                        .on_click(cx.listener(|me, _, _, cx| {
                                            me.memory.hue = None;
                                            me.remember();
                                            cx.notify();
                                        })),
                                )
                            }))
                            .child(strip),
                    )
                    .child(row(t.spectrum, self.choices("spectrum", spectrum.into(), th, cx).into_any_element()))
                    .child(glow)
                    .child(calm)
    }

    /// Panel of the title bar, and what closes it.
    fn panel_layer(&self, panel: Panel, room: Pixels, th: Theme, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match panel {
            Panel::Look => self.look_panel(th, dark, cx).into_any_element(),
            Panel::Prefs => self.prefs_panel(th, cx).into_any_element(),
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|me, _, _, cx| {
                me.panel = None;
                me.waiting = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("panel")
                    .absolute()
                    .top(px(44.))
                    .right(px(20.))
                    .w(px(350.))
                    .max_h(room - px(56.))
                    .overflow_y_scroll()
                    .occlude()
                    .p_5()
                    .rounded(px(th.round))
                    .bg(rgba(th.card))
                    .border_1()
                    .border_color(rgba(th.line))
                    .shadow(vec![halo(0x000000ff, 0.45, 40.)])
                    .child(content),
            )
    }

    /// Transparency in use: the one of the wallpaper, or of the live backdrop.
    fn clear_level(&self) -> f32 {
        if self.wall == Wall::Shown { self.memory.wall_clearness } else { self.memory.clearness }
    }
    fn set_clear_level(&mut self, v: f32) {
        if self.wall == Wall::Shown {
            self.memory.wall_clearness = v;
        } else {
            self.memory.clearness = v;
        }
    }

    /// How much of the background shows.
    pub fn clearness(&self, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, f) = (self.t, self.clear_level().clamp(0.0, 100.0) / 100.0);
        let wall = self.wall == Wall::Shown;
        let (name, usual) = if wall { (t.wall_clearness, WALL_CLEARNESS) } else { (t.clearness, CLEARNESS) };
        let area = self.clear_area.clone();
        let line = div().absolute().left_0().top(px(10.)).h(px(6.)).rounded_full();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_xs()
                    .child(div().flex_1().text_color(rgba(th.dim)).child(name))
                    .when(self.clear_level() != usual, |s| {
                        s.child(
                            div()
                                .id("clearness-reset")
                                .pr_3()
                                .cursor_pointer()
                                .text_color(rgba(th.dim))
                                .hover(|s| s.text_color(rgba(th.text)))
                                .child(t.clearness_reset)
                                .on_click(cx.listener(move |me, _, _, cx| {
                                    me.set_clear_level(usual);
                                    me.remember();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{:.0} %", f * 100.0))),
            )
            .child(
                div()
                    .relative()
                    .mx_2()
                    .h(px(26.))
                    .cursor_pointer()
                    .child(canvas(move |b, _, _| area.set(b), |_, _, _, _| {}).absolute().size_full())
                    .child(line.right_0().bg(rgba(th.track)))
                    .child(div().absolute().left_0().top(px(10.)).h(px(6.)).rounded_full().w(relative(f)).bg(rgba(th.neon[1])))
                    .child(
                        div()
                            .absolute()
                            .top(px(4.))
                            .left(relative(f))
                            .ml(px(-9.))
                            .size(px(18.))
                            .rounded_full()
                            .bg(rgba(WHITE))
                            .border_2()
                            .border_color(rgba(th.neon[1])),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(|me, e: &MouseDownEvent, _, cx| me.pick_clearness(e.position, cx)))
                    .on_mouse_move(cx.listener(|me, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            me.pick_clearness(e.position, cx);
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|me, _, _, _| me.remember())),
            )
    }

    fn pick_clearness(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.clear_area.get();
        let f = (at.x - b.origin.x) / b.size.width.max(px(1.));
        self.set_clear_level((f.clamp(0.0, 1.0) * 100.0).round());
        cx.notify();
    }

    fn pick_hue(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.hue_area.get();
        let f = (at.x - b.origin.x) / b.size.width.max(px(1.));
        self.memory.hue = Some((f.clamp(0.0, 0.999) * 360.0).round());
        cx.notify();
    }

    // ------------------------------------------------------------- dialogs
    fn dialog_layer(&self, dialog: &Dialog, th: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let cancel = pill("d-cancel", t.cancel, th).on_click(cx.listener(|me, _, _, cx| {
            me.dialog = None;
            cx.notify();
        }));
        let buttons = div().flex().justify_end().gap_2().pt_4().child(cancel);
        let body = |s: String| div().pt_2().text_sm().text_color(rgba(th.dim)).child(s);
        let (title, content, buttons) = match dialog {
            Dialog::Unsaved(next) => {
                let (a, b) = (next.clone(), next.clone());
                let drop = pill("d-discard", t.discard, th).on_click(cx.listener(move |me, _, _, cx| {
                    me.discard();
                    me.go_now(a.clone(), cx);
                    cx.notify();
                }));
                let save = bright(pill("d-save", t.save, th), th.neon[1], th)
                    .on_click(cx.listener(move |me, _, _, cx| me.save(b.clone(), cx)));
                (t.unsaved_title, body(t.unsaved_body.into()), buttons.child(drop).child(save))
            }
            Dialog::Startup => {
                let answer = |id: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
                    pill(id, label, th).on_click(cx.listener(move |me, _, _, cx| {
                        me.dialog = None;
                        if on {
                            me.set_startup(true);
                        }
                        cx.notify();
                    }))
                };
                let (no, yes) = (answer("d-no", t.no, false, cx), bright(answer("d-yes", t.yes, true, cx), th.neon[1], th));
                (t.startup_title, body(t.startup_body.into()), div().flex().justify_end().gap_2().pt_4().child(no).child(yes))
            }
            Dialog::Delete(id) => {
                let name = self.find(id).map(|p| p.name.clone()).unwrap_or_default();
                let id = id.clone();
                let delete = bright(pill("d-delete", t.delete, th), th.alert, th).on_click(cx.listener(move |me, _, _, cx| {
                    me.delete(&id);
                    cx.notify();
                }));
                (t.delete_title, body(format!("« {name} ». {}", t.delete_body)), buttons.child(delete))
            }
            Dialog::Name(_) => {
                let ok = bright(pill("d-ok", t.save, th), th.neon[1], th)
                    .when(self.field.text.trim().is_empty(), |s| s.opacity(0.4))
                    .on_click(cx.listener(|me, _, _, cx| {
                        me.confirm_name(cx);
                        cx.notify();
                    }));
                let (view, focus) = (cx.entity(), self.focus.clone());
                let input = canvas(|_, _, _| (), move |b, _, window, cx| {
                    window.handle_input(&focus, ElementInputHandler::new(b, view), cx);
                });
                let text = div().when(self.field.all, |s| s.bg(rgba(th.neon[1])).text_color(rgba(WHITE)).rounded_sm()).child(self.field.text.clone());
                let field = div()
                    .mt_3()
                    .px_3()
                    .h(px(36.))
                    .rounded(px(th.round * 0.5))
                    .border_1()
                    .border_color(rgba(th.neon[1]))
                    .bg(rgba(th.panel))
                    .relative()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_sm()
                    .child(input.absolute().size_full())
                    .child(text)
                    .child(div().ml(px(1.)).w(px(1.5)).h(px(18.)).bg(rgba(th.text)));
                (t.name_title, field, buttons.child(ok))
            }
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(420.))
                    .p_5()
                    .rounded(px(th.round))
                    .bg(rgba(th.card))
                    .border_1()
                    .border_color(rgba(th.line))
                    .shadow(th.glow(th.neon[1], 0.45, 40.))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child(title))
                    .child(content)
                    .child(buttons),
            )
    }
}

fn windows_dark(window: &Window) -> bool {
    matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// Remembers where something is. The spectrum, drawn before, follows in the
/// next picture.
fn place(area: &Cell<Bounds<Pixels>>, b: Bounds<Pixels>, window: &mut Window) {
    if area.replace(b) != b {
        window.on_next_frame(|window, _| window.refresh());
        gpui_platform_windows::request_frame();
    }
}

impl Oxy {
    fn wanted_backdrop(&self, dark: bool, window: &Window) -> WindowBackgroundAppearance {
        match self.memory.backdrop {
            _ if self.wall == Wall::Shown => WindowBackgroundAppearance::Transparent,
            _ if self.memory.style != Style::Sober || !self.mica_possible => WindowBackgroundAppearance::Opaque,
            Backdrop::Live if self.memory.blur => WindowBackgroundAppearance::Blurred,
            Backdrop::Live => WindowBackgroundAppearance::Transparent,
            // Mica follows Windows: only when both are light, or both dark.
            Backdrop::Wallpaper if dark == windows_dark(window) => WindowBackgroundAppearance::MicaBackdrop,
            _ => WindowBackgroundAppearance::Opaque,
        }
    }

    /// Colours in use, and whether they are dark.
    pub fn solid_theme(&self, window: &Window) -> (Theme, bool) {
        let dark = match (self.memory.colors, std::env::var("OXYVIBE_THEME").as_deref()) {
            (ColorMode::Light, _) | (ColorMode::Auto, Ok("light")) => false,
            (ColorMode::Dark, _) | (ColorMode::Auto, Ok("dark")) => true,
            _ => windows_dark(window),
        };
        (Theme::new(self.memory.style, dark, self.memory.hue), dark)
    }

    /// The same, with the transparency of the main window.
    pub fn theme(&self, window: &Window) -> (Theme, bool) {
        let (mut th, mut dark) = self.solid_theme(window);
        if self.wall == Wall::Shown && self.memory.colors == ColorMode::Auto {
            // Light text on a dark veil can be read over any picture.
            (th, dark) = (Theme::new(self.memory.style, true, self.memory.hue), true);
        }
        let clear = |c: u32, alpha: u32| c & 0xffffff00 | alpha;
        match self.wanted_backdrop(dark, window) {
            WindowBackgroundAppearance::MicaBackdrop => (th.base, th.tint) = (clear(th.base, 0xa8), clear(th.tint, 0x90)),
            WindowBackgroundAppearance::Blurred | WindowBackgroundAppearance::Transparent => {
                let c = self.clear_level().clamp(0.0, 100.0) / 100.0;
                // Dark text needs a lighter picture.
                let c = if self.wall == Wall::Shown && !dark { c * 0.55 } else { c };
                let alpha = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
                // Panels take over when the rest gets very clear: text stays readable.
                if c > CLEARNESS / 100.0 {
                    th.panel = clear(th.base, alpha((c - CLEARNESS / 100.0) * 0.62));
                }
                (th.base, th.tint) = (clear(th.base, alpha(1.0 - c)), clear(th.tint, alpha(1.0 - c * 1.25)));
                if self.wall == Wall::Shown {
                    // Pictures have bright and dark parts: small texts stand out more.
                    th.dim = mix(th.dim, th.text, 0.6);
                }
            }
            _ => {}
        }
        (th, dark)
    }
}

impl Render for Oxy {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (th, dark) = self.theme(window);
        let backdrop = self.wanted_backdrop(dark, window);
        if backdrop != self.backdrop {
            if self.backdrop == WindowBackgroundAppearance::MicaBackdrop {
                system::clear_mica();
            }
            if backdrop == WindowBackgroundAppearance::MicaBackdrop {
                // Mica does not show while another transparency is on.
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
            self.backdrop = backdrop;
            window.set_background_appearance(backdrop);
        }
        let t = self.t;
        self.update_span();
        let advanced = self.memory.advanced;
        let only_curve = self.memory.controls == ControlStyle::Curve;
        let hidden = if advanced { 0 } else { self.settings.sound.bands.iter().filter(|b| b.on && (!has_gain(b.kind) || b.gain_db != 0.0)).count() };
        let release = |me: &mut Self, at: Point<Pixels>, cx: &mut Context<Self>| {
            // A quick release may come before the last move.
            if let Some(d) = me.drag.take() {
                me.drag_to(d, at, cx);
            }
            me.stop_compare();
            cx.notify();
        };
        let curve = div().overflow_hidden().py_1().map(|s| if only_curve { s.flex_1().min_h_0() } else { s.h(px(112.)).flex_none() });
        let panel_area = self.panel_area.clone();
        let panel = div()
            .relative()
            // Its background is drawn below, with the spectrum.
            .child(canvas(move |b, window, _| place(&panel_area, b, window), |_, _, _, _| {}).absolute().inset_0())
            .flex_1()
            .min_h_0()
            .rounded(px(th.round))
            .border_1()
            .border_color(rgba(th.line))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(curve.child(self.curve(th, cx)))
            .when(!only_curve, |s| s.child(self.cells(th, cx)))
            .when(hidden > 0, |s| {
                let words = if hidden == 1 { t.one_band } else { t.more_bands };
                s.child(
                    div().flex_none().flex().justify_center().child(
                        pill("show-bands", format!("{hidden} {words}  ·  {}", t.show_bands), th).on_click(cx.listener(|me, _, _, cx| {
                            me.set_advanced(true);
                            cx.notify();
                        })),
                    ),
                )
            })
            .when(advanced, |s| s.child(self.band_editor(th, cx)));

        div()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Segoe UI")
            .text_color(rgba(th.text))
            .on_key_down(cx.listener(|me, e: &KeyDownEvent, _, cx| me.key(e, cx)))
            .on_drop(cx.listener(|me, files: &ExternalPaths, _, cx| me.import(files.paths(), cx)))
            .on_mouse_move(cx.listener(|me, e: &MouseMoveEvent, _, cx| match (me.drag, e.pressed_button) {
                (Some(d), Some(MouseButton::Left)) => me.drag_to(d, e.position, cx),
                (Some(_), _) => {
                    me.drag = None;
                    cx.notify();
                }
                _ => {}
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |me, e: &MouseUpEvent, _, cx| release(me, e.position, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |me, e: &MouseUpEvent, _, cx| release(me, e.position, cx)))
            .child(self.title_bar(th, cx))
            .child(
                div().flex_1().min_h_0().flex().when(!self.memory.sidebar_hidden, |s| s.child(self.sidebar(th, cx))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(self.memory.sidebar_hidden, |s| s.pl_5())
                        .pr_5()
                        .pb_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.header(th, cx))
                        .when((!self.active || self.outdated) && self.selected.is_some(), |s| s.child(self.banner(th, cx)))
                        .child(self.toolbar(th, cx))
                        .child(panel)
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .gap_3()
                                .child(self.small_control(Control::Preamp, t.preamp, th.neon[1], th, cx))
                                .child(self.small_control(Control::Boost, t.boost, th.neon[0], th, cx))
                                .child(self.small_control(Control::Balance, t.balance, th.neon[2], th, cx)),
                        )
                        .child(self.footer(th, cx)),
                ),
            )
            .children(self.update_card(th, cx))
            .when_some(self.panel, |s, p| s.child(self.panel_layer(p, window.viewport_size().height, th, dark, cx)))
            .when_some(self.dialog.clone(), |s, d| s.child(self.dialog_layer(&d, th, cx)))
    }
}
