//! The Mogambo desktop application (record 0016).
//!
//! `mogambo-app [FILE.mog]` opens a document, or the welcome model if none
//! is given. `--snapshot FILE.png` renders the first frame to a file and
//! quits: a check that window, web view, engine and viewport work
//! together.

// Elsewhere the shell does not exist yet, so most of the application
// goes unused there.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod app;
#[cfg(target_os = "macos")]
mod macos;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut file = None;
    let mut snapshot = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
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
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    run(app, snapshot.is_some())
}

#[cfg(target_os = "macos")]
fn run(app: app::App, snapshot: bool) -> ExitCode {
    if snapshot {
        // A snapshot that never arrives must not hang a test run.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(60));
            eprintln!("no snapshot after 60 s");
            std::process::exit(2);
        });
    }
    macos::run(app);
    ExitCode::SUCCESS
}

#[cfg(not(target_os = "macos"))]
fn run(_: app::App, _: bool) -> ExitCode {
    eprintln!("the Mogambo application runs on macOS so far; Windows and Linux shells come next");
    ExitCode::FAILURE
}
