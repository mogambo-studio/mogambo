//! The Mogambo desktop application (record 0016).
//!
//! `mogambo-app [FILE.mogprt]` opens a document, or the welcome model if none
//! is given. `--snapshot FILE.png` renders the first frame to a file and
//! quits: a check that window, web view, engine and viewport work
//! together.
//! Before it does, `--select NAME` chooses a sketch or feature and each
//! `--view COMMAND` presses a view button (`top`, `section`) or, as
//! `measure:X,Y:X,Y`, measures between points of the canvas, or, as
//! `sketch:TOOL:X,Y:X,Y`, clicks places of the chosen sketch with one of
//! the sketcher's tools; the status line is printed.

// A window, not a console, on Windows; debug builds keep the console for
// messages.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Where no shell exists, most of the application goes unused.
#![cfg_attr(
    not(any(target_os = "macos", target_os = "linux", windows)),
    allow(dead_code)
)]

mod app;
// Used where a shell can keep a key and call the service.
#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", windows)),
    allow(dead_code)
)]
mod assistant;
mod features;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod sketching;
mod trimming;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut file = None;
    let mut snapshot = None;
    let mut select = None;
    let mut views = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // Tries the system's keeper for the key and its sending against
            // a stand-in for the service on this machine, and quits.
            "--assistant-self-test" => {
                return match args.next() {
                    Some(url) => self_test(&url),
                    None => {
                        eprintln!("`--assistant-self-test` needs an address");
                        ExitCode::FAILURE
                    }
                };
            }
            "--select" => select = args.next(),
            // A view command to run once the model shows, such as `top` or
            // `section`; may be given several times.
            "--view" => views.extend(args.next()),
            "--snapshot" => match args.next() {
                Some(p) => snapshot = Some(PathBuf::from(p)),
                None => {
                    eprintln!("`--snapshot` needs a file name");
                    return ExitCode::FAILURE;
                }
            },
            // Launch Services may pass a process serial number.
            a if a.starts_with("-psn_") => {}
            a if file.is_none() => file = Some(PathBuf::from(a)),
            a => {
                eprintln!("unexpected argument `{a}`");
                return ExitCode::FAILURE;
            }
        }
    }
    let app = match app::App::new(file, snapshot.clone()) {
        Ok(a) => a.selecting(select).viewing(views),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    run(app, snapshot.is_some())
}

#[cfg(any(windows, target_os = "linux"))]
fn self_test(url: &str) -> ExitCode {
    #[cfg(windows)]
    let system = &windows::assistant::SYSTEM;
    #[cfg(target_os = "linux")]
    let system = &linux::assistant::SYSTEM;
    match assistant::self_test(system, url) {
        Ok(()) => {
            println!("the assistant's key was kept, sent, and forgotten");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("the assistant's self-test failed: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn self_test(_: &str) -> ExitCode {
    eprintln!("the assistant's self-test runs on Windows and Linux");
    ExitCode::FAILURE
}

/// A snapshot that never arrives must not hang a test run.
fn watchdog(snapshot: bool) {
    if snapshot {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(90));
            eprintln!("no snapshot after 90 s");
            std::process::exit(2);
        });
    }
}

#[cfg(target_os = "macos")]
fn run(app: app::App, snapshot: bool) -> ExitCode {
    watchdog(snapshot);
    macos::run(app);
    ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
fn run(app: app::App, snapshot: bool) -> ExitCode {
    watchdog(snapshot);
    match linux::run(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run(app: app::App, snapshot: bool) -> ExitCode {
    watchdog(snapshot);
    match windows::run(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn run(_: app::App, _: bool) -> ExitCode {
    let _ = watchdog;
    eprintln!("the Mogambo application runs on macOS, Linux and Windows");
    ExitCode::FAILURE
}
