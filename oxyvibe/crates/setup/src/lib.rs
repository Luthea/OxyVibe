//! What needs the administrator, run by the app itself with `--setup`:
//!   install [--desktop] {device}   program, menu, files, engine
//!   activate   {device}
//!   deactivate {device}
//!   uninstall
//! Several devices can be given.
#![cfg(windows)]
pub mod app;
mod engine;

pub type Res<T> = Result<T, String>;
pub fn ctx<T, E: std::fmt::Display>(what: &str, r: Result<T, E>) -> Res<T> {
    r.map_err(|e| format!("{what}: {e}"))
}

/// Tells what went wrong, for the next time.
pub fn log_file() -> std::path::PathBuf {
    oxyvibe_core::link::default_dir().with_file_name("setup.log")
}
pub(crate) fn note(line: &str) {
    use std::io::Write;
    let seconds = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    let file = log_file();
    let _ = file.parent().map(std::fs::create_dir_all);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{seconds} {} {line}", env!("CARGO_PKG_VERSION"));
    }
}

/// The program is in place but not the engine: the app can offer it again.
pub const ENGINE_FAILED: i32 = 3;

/// Returns the exit code.
pub fn run(args: &[String], dll: &[u8]) -> i32 {
    let rest = args.get(1..).unwrap_or_default();
    let result = match args.first().map(String::as_str) {
        Some("activate") if !rest.is_empty() => engine::activate(rest, dll),
        Some("deactivate") if !rest.is_empty() => engine::deactivate(rest),
        Some("install") => {
            let desktop = rest.iter().any(|a| a == "--desktop");
            let devices: Vec<String> = rest.iter().filter(|a| !a.starts_with("--")).cloned().collect();
            let place = app::Place::real();
            let program = ctx("program", std::env::current_exe()).and_then(|exe| app::install(&place, &exe, desktop));
            if program.is_ok() && !devices.is_empty() {
                if let Err(e) = engine::activate(&devices, dll) {
                    note(&format!("install, engine: {e}"));
                    return ENGINE_FAILED;
                }
            }
            program
        }
        Some("uninstall") if rest.is_empty() => {
            // The engine first: if it fails, everything else is still there to try again.
            let done = engine::uninstall().and_then(|_| app::remove(&app::Place::real()));
            // This copy, made for the occasion, is still running.
            if let Ok(me) = std::env::current_exe() {
                if done.is_ok() && me.starts_with(std::env::temp_dir()) {
                    app::delete_later(&me);
                }
            }
            done
        }
        _ => Err("unknown action".into()),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            note(&format!("{}: {e}", args.first().map_or("?", String::as_str)));
            1
        }
    }
}
