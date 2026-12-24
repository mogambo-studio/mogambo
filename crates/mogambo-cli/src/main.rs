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
  mogambo build <document.mogprt> [--export <file>]... [--output <file>] [--files <dir>]
  mogambo fmt <document.mogprt> [--check | --write]
  mogambo import <file.step> [--export <file>]... [--files <dir>]
  mogambo run <script.json | -> [--output <file>] [--files <dir>]
  mogambo mcp [--files <dir>]
  mogambo serve
  mogambo --version
  mogambo --help

`build` builds a document, checks its expectations and writes a JSON report.
Each --export writes every body to a file whose extension (.step, .stl,
.3mf, or .png for a picture) chooses the format, in <dir> or the current
directory.

`fmt` writes a document in canonical form to standard output; --write
rewrites the file, --check fails if it is not already canonical.

`import` reads the solids of a STEP file, checks them, and reports each
one's faces, volume and area as JSON. Each --export writes them again, to
.step, .stl or .3mf, or draws them to .png.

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
        Some("import") => import_step(&args[1..]),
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
    // A document may import files from its own folder, and from nowhere
    // else; read from standard input, it has no folder.
    let folder = if input == "-" {
        mogambo_document::Files::none()
    } else {
        let parent = std::path::Path::new(&input).parent();
        mogambo_document::Files::in_folder(match parent {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => std::path::PathBuf::from("."),
        })
    };
    let source = read_source(input)?;
    // Exports name every body; which bodies exist is known only after the
    // build, so build once to find them, then again with the exports.
    let bodies: Vec<String> = mogambo_document::build_in(&source, &folder, &|_| Vec::new())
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
            Some("png") => mogambo_engine::Command::ExportPicture {
                bodies,
                file,
                size: None,
            },
            _ => return Err(format!("`{file}`: export to .step, .stl, .3mf or .png")),
        });
    }
    let report = mogambo_document::build_in(&source, &folder, &|_| after.clone());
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

fn import_step(args: &[String]) -> Result<ExitCode, String> {
    use mogambo_engine::{Command, Engine, Outcome};
    let mut input = None;
    let mut exports = Vec::new();
    let mut files_dir: Option<&String> = None;
    let mut within = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--within" => {
                let given = rest.next().ok_or("`--within` needs a distance")?;
                within = Some(
                    given
                        .parse::<f64>()
                        .map_err(|_| format!("`--within {given}`: not a distance"))?,
                );
            }
            "--export" => exports.push(rest.next().ok_or("`--export` needs a file name")?.clone()),
            "--files" => files_dir = Some(rest.next().ok_or("`--files` needs a directory")?),
            _ if input.is_none() => input = Some(arg),
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    let input = input.ok_or("`import` needs a STEP file")?;
    let text = std::fs::read(input).map_err(|e| format!("cannot read `{input}`: {e}"))?;
    let text = String::from_utf8_lossy(&text).into_owned();
    let stem: String = std::path::Path::new(input)
        .file_stem()
        .map(|s| {
            s.to_string_lossy()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect()
        })
        .filter(|s: &String| !s.is_empty())
        .unwrap_or_else(|| String::from("part"));
    let mut engine = Engine::new();
    let fail = |e: mogambo_engine::CommandError| {
        let json = mogambo_json::Value::object([
            ("ok", mogambo_json::Value::from(false)),
            ("error", e.to_json()),
        ]);
        println!("{}", json.to_pretty());
        Ok(ExitCode::from(1))
    };
    let imported = engine.execute(&Command::ImportStep {
        id: stem,
        text,
        within,
    });
    let (bodies, healed) = match imported {
        Ok(Outcome::Imported { bodies, healed }) => (bodies, healed),
        Ok(_) => unreachable!("an import reports its bodies"),
        Err(e) => return fail(e),
    };
    let mut report = Vec::new();
    for (body, faces) in &bodies {
        let mass = engine.execute(&Command::MeasureMass { body: body.clone() });
        let mut entry = vec![
            ("body", mogambo_json::Value::from(body.as_str())),
            ("faces", mogambo_json::Value::from(*faces)),
        ];
        if let Ok(Outcome::Mass { volume, area, .. }) = mass {
            entry.push(("volume", mogambo_json::Value::from(volume)));
            entry.push(("area", mogambo_json::Value::from(area)));
        }
        report.push(mogambo_json::Value::object(entry));
    }
    let names: Vec<String> = bodies.iter().map(|(b, _)| b.clone()).collect();
    let dir = std::path::Path::new(files_dir.map_or(".", String::as_str));
    for file in &exports {
        let command = match file.rsplit('.').next() {
            Some("step") => Command::ExportStep {
                bodies: names.clone(),
                file: file.clone(),
            },
            Some("stl") => Command::ExportStl {
                bodies: names.clone(),
                file: file.clone(),
                chord: None,
            },
            Some("3mf") => Command::Export3mf {
                bodies: names.clone(),
                file: file.clone(),
                chord: None,
            },
            Some("png") => Command::ExportPicture {
                bodies: names.clone(),
                file: file.clone(),
                size: None,
            },
            _ => return Err(format!("`{file}`: export to .step, .stl, .3mf or .png")),
        };
        if let Err(e) = engine.execute(&command) {
            return fail(e);
        }
    }
    for (name, bytes) in engine.files() {
        let path = dir.join(name);
        std::fs::write(&path, bytes)
            .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    }
    let mut json = mogambo_json::Value::object([
        ("ok", mogambo_json::Value::from(true)),
        ("bodies", mogambo_json::Value::Array(report)),
    ]);
    // A loose file was changed to read it: what moved, and how far.
    if let Some(healed) = healed {
        json.set("healed", healed.to_json());
    }
    println!("{}", json.to_pretty());
    Ok(ExitCode::SUCCESS)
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
