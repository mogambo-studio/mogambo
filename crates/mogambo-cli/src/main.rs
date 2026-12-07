//! The `mogambo` command line.
//!
//! A thin client of the engine: it builds documents, runs command scripts,
//! and serves the engine to other programs and to agents.

use std::io::{Read, Write};
use std::process::ExitCode;

mod mcp;
mod serve;

const USAGE: &str = "\
Usage:
  mogambo build <document.mog> [--export <file>]... [--output <file>] [--files <dir>]
  mogambo fmt <document.mog> [--check | --write]
  mogambo run <script.json | -> [--output <file>] [--files <dir>]
  mogambo mcp [--files <dir>]
  mogambo serve
  mogambo --version
  mogambo --help

`build` builds a document, checks its expectations and writes a JSON report.
Each --export writes every body to a file whose extension (.step, .stl,
.3mf) chooses the format, in <dir> or the current directory.

`fmt` writes a document in canonical form to standard output; --write
rewrites the file, --check fails if it is not already canonical.

`run` executes a command script and writes a JSON report to standard output,
or to <file> with --output. Use `-` to read the script from standard input.
Files the script exports are written to <dir>, or to the current directory.

`serve` serves the engine to other programs, such as the Python package, one
JSON message per line on standard input and output.

`mcp` serves the engine to AI agents over the Model Context Protocol, on
standard input and output. Files they export are written to <dir>, or to the
current directory.

Exit status: 0 on success; 1 if a command failed, an expectation was not met
or a document is not canonical (any report is still written and says why);
2 if the tool could not run at all.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("mogambo: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("mogambo {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Some("--help" | "-h") => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some("run") => run_script(&args[1..]),
        Some("build") => build_document(&args[1..]),
        Some("fmt") => format_document(&args[1..]),
        Some("serve") => {
            if args.len() > 1 {
                return Err(format!("`serve` takes no arguments\n\n{USAGE}"));
            }
            serve::serve()?;
            Ok(ExitCode::SUCCESS)
        }
        Some("mcp") => {
            let dir = match &args[1..] {
                [] => ".",
                [flag, dir] if flag == "--files" => dir.as_str(),
                _ => return Err(format!("`mcp` takes only `--files <dir>`\n\n{USAGE}")),
            };
            mcp::serve(std::path::Path::new(dir))?;
            Ok(ExitCode::SUCCESS)
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
        None => Err(format!("no command given\n\n{USAGE}")),
    }
}

fn run_script(args: &[String]) -> Result<ExitCode, String> {
    let mut input = None;
    let mut output = None;
    let mut files_dir = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--output" | "-o" => {
                output = Some(rest.next().ok_or("`--output` needs a file name")?);
            }
            "--files" => {
                files_dir = Some(rest.next().ok_or("`--files` needs a directory")?);
            }
            _ if input.is_none() => input = Some(arg),
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    let input = input.ok_or("`run` needs a script file, or `-` for standard input")?;

    let source = if input == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| format!("cannot read standard input: {e}"))?;
        text
    } else {
        std::fs::read_to_string(input).map_err(|e| format!("cannot read `{input}`: {e}"))?
    };

    let report = mogambo_engine::run_script(&source);
    let dir = std::path::Path::new(files_dir.map_or(".", String::as_str));
    for (name, bytes) in &report.files {
        // The engine accepts only bare file names, so this stays in `dir`.
        let path = dir.join(name);
        std::fs::write(&path, bytes)
            .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    }
    let json = report.to_json();
    match output {
        Some(path) => {
            std::fs::write(path, &json).map_err(|e| format!("cannot write `{path}`: {e}"))?;
        }
        None => std::io::stdout()
            .write_all(json.as_bytes())
            .map_err(|e| format!("cannot write to standard output: {e}"))?,
    }
    Ok(if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn read_source(input: &str) -> Result<String, String> {
    if input == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| format!("cannot read standard input: {e}"))?;
        Ok(text)
    } else {
        std::fs::read_to_string(input).map_err(|e| format!("cannot read `{input}`: {e}"))
    }
}

fn build_document(args: &[String]) -> Result<ExitCode, String> {
    let mut input = None;
    let mut output = None;
    let mut files_dir = None;
    let mut exports = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--output" | "-o" => output = Some(rest.next().ok_or("`--output` needs a file name")?),
            "--files" => files_dir = Some(rest.next().ok_or("`--files` needs a directory")?),
            "--export" => exports.push(rest.next().ok_or("`--export` needs a file name")?),
            _ if input.is_none() => input = Some(arg),
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    let input = input.ok_or("`build` needs a document file, or `-` for standard input")?;
    let source = read_source(input)?;
    // Exports name every body; which bodies exist is known only after the
    // build, so build once to find them, then again with the exports.
    let bodies: Vec<String> = mogambo_document::build(&source)
        .document
        .map(|d| d.bodies.keys().cloned().collect())
        .unwrap_or_default();
    let mut after = Vec::new();
    for file in &exports {
        let bodies = bodies.clone();
        let file = (*file).clone();
        after.push(match file.rsplit('.').next() {
            Some("step") => mogambo_engine::Command::ExportStep { bodies, file },
            Some("stl") => mogambo_engine::Command::ExportStl {
                bodies,
                file,
                chord: None,
            },
            Some("3mf") => mogambo_engine::Command::Export3mf {
                bodies,
                file,
                chord: None,
            },
            _ => return Err(format!("`{file}`: export to .step, .stl or .3mf")),
        });
    }
    let report = mogambo_document::build_exporting(&source, &after);
    let dir = std::path::Path::new(files_dir.map_or(".", String::as_str));
    for (name, bytes) in &report.files {
        // The engine accepts only bare file names, so this stays in `dir`.
        let path = dir.join(name);
        std::fs::write(&path, bytes)
            .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    }
    let mut json = report.to_json().to_pretty();
    json.push('\n');
    match output {
        Some(path) => {
            std::fs::write(path, &json).map_err(|e| format!("cannot write `{path}`: {e}"))?
        }
        None => std::io::stdout()
            .write_all(json.as_bytes())
            .map_err(|e| format!("cannot write to standard output: {e}"))?,
    }
    Ok(if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn format_document(args: &[String]) -> Result<ExitCode, String> {
    let (input, mode) = match args {
        [input] => (input, None),
        [input, mode] | [mode, input] if mode == "--check" || mode == "--write" => {
            (input, Some(mode.as_str()))
        }
        _ => {
            return Err(format!(
                "`fmt` takes a document and --check or --write\n\n{USAGE}"
            ));
        }
    };
    let source = read_source(input)?;
    let formatted = mogambo_document::format(&source).map_err(|e| format!("{input}: {e}"))?;
    match mode {
        Some("--check") => Ok(if formatted == source {
            ExitCode::SUCCESS
        } else {
            eprintln!(
                "mogambo: {input} is not in canonical form; run `mogambo fmt --write {input}`"
            );
            ExitCode::from(1)
        }),
        Some(_) => {
            std::fs::write(input, &formatted)
                .map_err(|e| format!("cannot write `{input}`: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
        None => {
            std::io::stdout()
                .write_all(formatted.as_bytes())
                .map_err(|e| format!("cannot write to standard output: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
