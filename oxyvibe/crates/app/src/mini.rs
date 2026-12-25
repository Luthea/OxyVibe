//! Small panel opened from the icon near the clock.
use crate::host::Spot;
use crate::look::Theme;
use crate::ui::{bright, icon, pill};
use crate::*;
use gpui::prelude::*;

const WIDTH: f32 = 330.;
const HEIGHT: f32 = 440.;
const GAP: f32 = 12.;

pub struct Mini {
    oxy: Entity<Oxy>,
    was_active: bool,
    /// Where it was opened: anything else means that it was moved.
    from: Point<Pixels>,
}

pub fn open(oxy: Entity<Oxy>, spot: Spot, cx: &mut App) {
    let [left, top, right, bottom] = spot.area.map(|v| v as f32 / spot.scale);
    let (x, y) = (spot.x as f32 / spot.scale, spot.y as f32 / spot.scale);
    let place = point(
        px((x - WIDTH / 2.).min(right - WIDTH - GAP).max(left + GAP)),
        // The task bar can also be at the top.
        px(if y > (top + bottom) / 2. { bottom - HEIGHT - GAP } else { top + GAP }),
    );
    // Where it was left, if that screen is still there.
    let kept = oxy.read(cx).memory.mini_at.map(|[x, y]| point(px(x), px(y)));
    let place = kept
        .filter(|p| {
            let middle = point(p.x + px(WIDTH / 2.), p.y + px(HEIGHT / 2.));
            cx.displays().iter().any(|d| d.bounds().contains(&middle))
        })
        .unwrap_or(place);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(place, size(px(WIDTH), px(HEIGHT))))),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: true,
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| cx.new(|cx| Mini::new(oxy, window, cx))).detach_and_log_err(cx);
}

impl Mini {
    fn new(oxy: Entity<Oxy>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = window.window_handle();
        oxy.update(cx, |me, _| me.mini = Some(handle));
        cx.observe(&oxy, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |me, window, cx| {
            if window.is_window_active() {
                me.was_active = true;
            } else if me.was_active && !me.oxy.read(cx).memory.mini_pinned {
                me.close(window, cx);
            }
        })
        .detach();
        window.activate_window();
        window.on_next_frame(|_, _| system::round_popups());
        let from = window.bounds().origin;
        Self { oxy, was_active: false, from }
    }

    pub fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.bounds().origin;
        let moved = (at.x - self.from.x).abs() > px(2.) || (at.y - self.from.y).abs() > px(2.);
        self.oxy.update(cx, |me, _| {
            if moved {
                me.memory.mini_at = Some([at.x.into(), at.y.into()]);
                me.remember();
            }
            me.mini = None;
            me.mini_closed = Some(Instant::now());
            me.stop_compare();
        });
        window.remove_window();
    }

    /// Changes that are not saved are asked about in the main window.
    fn go(&self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.oxy.update(cx, |me, cx| {
            me.go(next, cx);
            let asked = me.dialog.is_some();
            if asked {
                me.show_main(cx);
            }
            asked
        });
        if asked {
            self.close(window, cx);
        }
    }
}

impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let oxy = self.oxy.read(cx);
        let (t, th) = (oxy.t, oxy.solid_theme(window).0);
        let (on, pinned) = (oxy.settings.enabled, oxy.memory.mini_pinned);
        let current = oxy.current().map(|p| p.id.clone()).or((!oxy.modified()).then(|| oxy.builtins[0].id.clone()));
        let row = |id: ElementId, chosen: bool, label: String| {
            div()
                .id(id)
                .flex_none()
                .h(px(30.))
                .px_3()
                .rounded(px(th.round * 0.5))
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .cursor_pointer()
                .map(|s| if chosen { s.bg(rgba(th.track)).font_weight(FontWeight::SEMIBOLD) } else { s.hover(|s| s.bg(rgba(th.track))) })
                .child(
                    div()
                        .flex_none()
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgba(if chosen { th.neon[0] } else { th.track }))
                        .when(chosen, |s| s.shadow(th.glow(th.neon[0], 0.9, 8.))),
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
        };
        let heading = |s: &'static str| div().flex_none().px_1().pt_1().text_xs().text_color(rgba(th.dim)).child(s);
        let devices: Vec<_> = oxy.devices.iter().map(|d| (d.guid.clone(), d.name.clone(), Some(&d.guid) == oxy.selected.as_ref())).collect();
        let presets: Vec<_> = oxy.presets.iter().chain(&oxy.builtins).map(|p| (p.id.clone(), p.name.clone(), Some(&p.id) == current.as_ref())).collect();
        let (active, comparing) = (oxy.active, oxy.comparing);
        let status = if oxy.modified() { t.modified } else if !active { t.not_installed } else { "" };

        let device_rows: Vec<_> = devices
            .into_iter()
            .enumerate()
            .map(|(i, (guid, name, chosen))| {
                row(("mini-device", i).into(), chosen, name).on_click(cx.listener(move |me, _, window, cx| {
                    if !chosen {
                        me.go(Next::Device(guid.clone()), window, cx);
                    }
                }))
            })
            .collect();
        let preset_rows: Vec<_> = presets
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, chosen))| {
                row(("mini-preset", i).into(), chosen, name)
                    .on_click(cx.listener(move |me, _, window, cx| me.go(Next::Preset(id.clone()), window, cx)))
            })
            .collect();
        let tool = |id: &'static str, glyph: &'static str, lit: bool| {
            div()
                .id(id)
                .flex_none()
                .size(px(28.))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(rgba(if lit { th.neon[1] } else { th.dim }))
                .hover(|s| s.bg(rgba(th.track)))
                .child(icon(glyph, 12.))
        };
        let release = |me: &mut Self, cx: &mut Context<Self>| {
            me.oxy.update(cx, |me, cx| {
                me.stop_compare();
                cx.notify();
            })
        };
        div()
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .font_family("Segoe UI")
            .text_color(rgba(th.text))
            .bg(linear_gradient(160., linear_color_stop(rgba(th.tint), 0.), linear_color_stop(rgba(th.base), 0.8)))
            .on_mouse_up(MouseButton::Left, cx.listener(move |me, _, _, cx| release(me, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |me, _, _, cx| release(me, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        // Move it by its title.
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .window_control_area(WindowControlArea::Drag)
                            .child(div().flex_none().size(px(9.)).rounded_full().bg(rgba(th.neon[0])).shadow(th.glow(th.neon[0], 0.9, 10.)))
                            .child(div().flex_none().text_sm().font_weight(FontWeight::BOLD).child("OxyVibe"))
                            .child(div().min_w_0().truncate().text_xs().text_color(rgba(th.dim)).child(status)),
                    )
                    .child(
                        tool("mini-pin", if pinned { "\u{E77A}" } else { "\u{E718}" }, pinned)
                            .tooltip(move |_, cx| cx.new(|_| Tip(t.pin, th)).into())
                            .on_click(cx.listener(|me, _, _, cx| {
                                me.oxy.update(cx, |me, cx| {
                                    me.memory.mini_pinned = !me.memory.mini_pinned;
                                    me.remember();
                                    cx.notify();
                                })
                            })),
                    )
                    .when(pinned, |s| {
                        s.child(tool("mini-close", "\u{E711}", false).on_click(cx.listener(|me, _, window, cx| me.close(window, cx))))
                    })
                    .when(active, |s| {
                        s.child(
                            pill("mini-power", if on { t.on } else { t.off }, th)
                                .flex()
                                .flex_row_reverse()
                                .items_center()
                                .gap_2()
                                .child(icon("\u{E7E8}", 12.))
                                .when(on, |s| bright(s, th.neon[0], th))
                                .on_click(cx.listener(|me, _, _, cx| me.oxy.update(cx, |me, cx| me.toggle_power(cx)))),
                        )
                    }),
            )
            .child(heading(t.outputs))
            .children(device_rows)
            .child(heading(t.presets))
            .child(div().id("mini-presets").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(1.)).children(preset_rows))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .pt_1()
                    .when(active, |s| {
                        s.child(pill("mini-compare", if comparing { t.comparing } else { t.compare }, th).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                me.oxy.update(cx, |me, cx| {
                                    me.comparing = true;
                                    me.push();
                                    cx.notify();
                                })
                            }),
                        ))
                    })
                    .child(pill("mini-open", t.open_app, th).on_click(cx.listener(|me, _, window, cx| {
                        me.oxy.update(cx, |me, cx| me.show_main(cx));
                        me.close(window, cx);
                    }))),
            )
    }
}

/// Small text shown under the mouse.
struct Tip(&'static str, Theme);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let th = self.1;
        let text = div().px_2().py_1().rounded_md().border_1().border_color(rgba(th.line)).bg(rgba(th.card));
        text.text_xs().font_family("Segoe UI").text_color(rgba(th.text)).child(self.0)
    }
}