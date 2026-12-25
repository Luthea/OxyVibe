//! Window that installs, updates or removes OxyVibe. The program is a single
//! file: the installer is the app itself under another name.
use crate::look::*;
use crate::system::{self, Device, HelperResult};
use crate::text;
use crate::ui::{bright, icon, pill};
use gpui::prelude::*;
use gpui::*;
use oxyvibe_core::presets::{data_dir, Language, Memory, Style, EXTENSION};
use oxyvibe_core::registry::{self, Root};
use oxyvibe_setup::app::installed_exe;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Install,
    Remove,
}

/// What this launch is for; `None` is the app itself.
pub fn task(args: &[String]) -> Option<Task> {
    if args.iter().any(|a| a == "--uninstall-ui") {
        return Some(Task::Remove);
    }
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_stem()?.to_string_lossy().to_lowercase();
    (name.contains("install") && exe != installed_exe()).then_some(Task::Install)
}

/// The program cannot delete itself: a copy does it.
pub fn leave_for_removal() -> bool {
    let copy = std::env::temp_dir().join(format!("OxyVibe-uninstall-{}.exe", std::process::id()));
    let made = std::env::current_exe().and_then(|exe| std::fs::copy(exe, &copy));
    made.is_ok() && Command::new(&copy).arg("--uninstall-ui").spawn().is_ok()
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Ready,
    Working,
    Done,
    /// The program is there, the engine is not.
    Partly,
    Refused,
    Failed,
}

pub struct Installer {
    language: Language,
    task: Task,
    update: bool,
    step: Step,
    devices: Vec<(Device, bool)>,
    desktop: bool,
    startup: bool,
    keep: bool,
}

pub fn open(task: Task, cx: &mut App) {
    let height = if task == Task::Install { 560. } else { 330. };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(500.), px(height)), cx))),
        titlebar: Some(TitlebarOptions { title: Some("OxyVibe".into()), appears_transparent: true, ..Default::default() }),
        is_resizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |_, cx| cx.new(|_| Installer::new(task))).detach_and_log_err(cx);
    cx.activate(true);
}

impl Installer {
    fn new(task: Task) -> Self {
        system::init_com();
        let root = Root::machine();
        let devices = system::devices();
        let any = devices.iter().any(|d| registry::is_active(&root, &d.guid));
        // Those already in use, or else the usual output.
        let devices = devices.into_iter().map(|d| (d.clone(), if any { registry::is_active(&root, &d.guid) } else { d.default })).collect();
        let update = installed_exe().exists();
        Self {
            language: Memory::load(&data_dir()).language,
            task,
            update,
            step: Step::Ready,
            devices,
            desktop: !update,
            startup: !update || system::startup(),
            keep: true,
        }
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        if self.step == Step::Working {
            return;
        }
        self.step = Step::Working;
        cx.notify();
        let mut args = vec![];
        if self.task == Task::Install {
            args.push("install".to_owned());
            if self.desktop {
                args.push("--desktop".into());
            }
            args.extend(self.devices.iter().filter(|d| d.1).map(|d| d.0.guid.clone()));
        } else {
            args.push("uninstall".into());
        }
        let job = cx.background_executor().spawn(async move {
            // Its file is about to be replaced or removed.
            crate::host::close_other();
            system::run_helper(&args)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |me, cx| {
                me.step = match result {
                    HelperResult::Done => Step::Done,
                    HelperResult::NoEngine => Step::Partly,
                    HelperResult::Refused => Step::Refused,
                    HelperResult::Failed => Step::Failed,
                };
                if matches!(me.step, Step::Done | Step::Partly) {
                    me.finish();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The user's own settings: done without the administrator.
    fn finish(&self) {
        let data = data_dir();
        if self.task == Task::Install {
            system::set_startup_of(self.startup.then(installed_exe));
            let mut m = Memory::load(&data);
            m.asked_startup = true;
            m.language = self.language;
            let _ = m.save(&data);
        } else {
            system::set_startup_of(None);
            if !self.keep {
                forget(&data);
            }
        }
    }
}

/// Removes our files, and the folders only if nothing else is inside.
fn forget(data: &std::path::Path) {
    let presets = data.join("presets");
    let ours = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
    for f in std::fs::read_dir(&presets).into_iter().flatten().flatten().map(|f| f.path()).filter(ours) {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_file(data.join("app.json"));
    let _ = std::fs::remove_dir(presets);
    let _ = std::fs::remove_dir(data);
}

type Flip = fn(&mut Installer);

impl Render for Installer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = match std::env::var("OXYVIBE_THEME").as_deref() {
            Ok("light") => false,
            Ok("dark") => true,
            _ => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        let th = Theme::new(Style::Club, dark, None);
        let french = system::is_french(self.language);
        let t = text::of(french);
        let install = self.task == Task::Install;
        let finished = matches!(self.step, Step::Done | Step::Partly);
        let tick = |id: ElementId, on: bool, label: String, note: Option<String>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_3()
                .py_1()
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .size(px(18.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgba(if on { th.neon[1] } else { th.dim }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |s| s.bg(rgba(th.neon[1])).text_color(rgba(ink(th.neon[1]))).child(icon("\u{E73E}", 11.))),
                )
                .child(
                    div()
                        .min_w_0()
                        .child(div().text_sm().truncate().child(label))
                        .children(note.map(|n| div().text_xs().text_color(rgba(th.dim)).truncate().child(n))),
                )
        };
        let option = |id: &'static str, on: bool, label: &'static str, flip: Flip, cx: &mut Context<Self>| {
            tick(id.into(), on, label.into(), None).on_click(cx.listener(move |me, _, _, cx| {
                flip(me);
                cx.notify();
            }))
        };
        let title = match (self.task, finished) {
            (Task::Install, false) if self.update => t.setup_update,
            (Task::Install, false) => t.setup_install,
            (Task::Install, true) => t.setup_ready,
            (Task::Remove, false) => t.setup_remove,
            (Task::Remove, true) => t.setup_removed,
        };
        let small = |s: &'static str| div().text_xs().text_color(rgba(th.dim)).child(s);
        let mut content = div().flex_1().min_h_0().flex().flex_col().gap_2();
        if finished {
            content = content.child(div().text_sm().text_color(rgba(th.dim)).child(match (self.task, self.step) {
                (Task::Install, Step::Partly) => t.setup_partly,
                (Task::Install, _) => t.setup_ready_body,
                (Task::Remove, _) => t.setup_removed_body,
            }));
        } else if install {
            let rows: Vec<_> = self
                .devices
                .iter()
                .enumerate()
                .map(|(i, (d, on))| {
                    tick(("setup-device", i).into(), *on, d.name.clone(), Some(d.maker.clone())).on_click(cx.listener(move |me, _, _, cx| {
                        me.devices[i].1 ^= true;
                        cx.notify();
                    }))
                })
                .collect();
            content = content
                .child(small(t.setup_devices))
                .child(div().id("setup-list").flex_none().max_h(px(170.)).overflow_y_scroll().children(rows))
                .child(small(t.setup_options).pt_2())
                .child(option("setup-startup", self.startup, t.startup, |me| me.startup ^= true, cx))
                .when(!self.update, |s| s.child(option("setup-desktop", self.desktop, t.setup_desktop, |me| me.desktop ^= true, cx)))
                .child(div().flex_1())
                .child(small(t.setup_note));
        } else {
            content = content
                .child(div().text_sm().text_color(rgba(th.dim)).child(t.setup_remove_body))
                .child(option("setup-keep", self.keep, t.setup_keep, |me| me.keep ^= true, cx));
        }
        let problem = match self.step {
            Step::Refused => Some(t.refused),
            Step::Failed => Some(if install { t.setup_failed } else { t.setup_remove_failed }),
            _ => None,
        };
        let main = match (self.step, self.task) {
            (Step::Working, _) => t.setup_working,
            (_, Task::Install) if finished => t.setup_launch,
            (_, Task::Remove) if finished => t.setup_close,
            (_, Task::Install) if self.update => t.update,
            (_, Task::Install) => t.setup_go,
            (_, Task::Remove) => t.setup_remove_go,
        };
        let color = if install || finished { th.neon[1] } else { th.alert };
        let other = if finished { t.setup_close } else { t.cancel };
        let working = self.step == Step::Working;
        let languages = div().flex_none().ml_8().p(px(3.)).rounded(px(th.pill)).bg(rgba(th.track)).flex().children(
            [("lang-fr", "Français", Language::French, french), ("lang-en", "English", Language::English, !french)].map(|(id, label, language, on)| {
                div()
                    .id(id)
                    .px_3()
                    .py(px(2.))
                    .rounded(px(th.pill))
                    .text_xs()
                    .cursor_pointer()
                    .map(|s| if on { s.bg(rgba(th.neon[1])).text_color(rgba(ink(th.neon[1]))) } else { s.text_color(rgba(th.dim)) })
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.language = language;
                        cx.notify();
                    }))
                    .child(label)
            }),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Segoe UI")
            .text_color(rgba(th.text))
            .bg(linear_gradient(160., linear_color_stop(rgba(th.tint), 0.), linear_color_stop(rgba(th.base), 0.7)))
            .child(
                div()
                    .flex_none()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .when(self.task == Task::Install && !finished && !working, |s| s.child(languages))
                    .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
                    .child(
                    div()
                        .id("close")
                        .h_full()
                        .w(px(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .window_control_area(WindowControlArea::Close)
                        .occlude()
                        .hover(|s| s.bg(rgba(0xe81123ff)).text_color(rgba(0xffffffff)))
                        .child(icon("\u{E8BB}", 10.)),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px_8()
                    .pb_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().size(px(12.)).rounded_full().bg(rgba(th.neon[0])).shadow(th.glow(th.neon[0], 0.9, 14.)))
                            .child(div().flex_1().text_xl().font_weight(FontWeight::BOLD).child(title))
                            .child(small(concat!("v", env!("CARGO_PKG_VERSION")))),
                    )
                    .child(content)
                    .children(problem.map(|p| div().text_sm().text_color(rgba(th.alert)).child(p)))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .when(!working && !(finished && !install), |s| {
                                s.child(pill("setup-other", other, th).px_4().py_2().text_sm().on_click(cx.listener(|_, _, _, cx| cx.quit())))
                            })
                            .child(
                                bright(pill("setup-main", main, th), color, th)
                                    .px_5()
                                    .py_2()
                                    .text_sm()
                                    .when(working, |s| s.opacity(0.6))
                                    .on_click(cx.listener(move |me, _, _, cx| {
                                        if finished {
                                            if install {
                                                let _ = Command::new(installed_exe()).spawn();
                                            }
                                            cx.quit();
                                        } else {
                                            me.run(cx);
                                        }
                                    })),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not everything: the toolkit has its own `test`.
    use super::forget;

    #[test]
    fn forgetting_only_removes_our_files() {
        let d = std::env::temp_dir().join(format!("oxyvibe-forget-{}", std::process::id()));
        std::fs::create_dir_all(d.join("presets")).unwrap();
        for f in ["app.json", "presets/a.oxyvibe", "presets/photo.png"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        forget(&d);
        assert!(!d.join("app.json").exists() && !d.join("presets/a.oxyvibe").exists());
        assert!(d.join("presets/photo.png").exists());
        std::fs::remove_file(d.join("presets/photo.png")).unwrap();
        forget(&d);
        assert!(!d.exists());
    }
}
