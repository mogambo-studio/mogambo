//! `mogambo mcp`: the engine as a Model Context Protocol server.
//!
//! It speaks JSON-RPC 2.0 over standard input and output, one message per
//! line, and holds one document for the whole session. Agents drive it with
//! the same commands as scripts; each call runs a batch of them all or
//! nothing. Exported files are written to one directory, chosen when the
//! server starts, and never anywhere else.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use mogambo_engine::{COMMAND_REFERENCE, Engine, run_batch};
use mogambo_json::Value;
use mogambo_math::LengthUnit;

/// The protocol version answered when a client asks for one this server
/// does not know.
const PROTOCOL: &str = "2025-06-18";

const INSTRUCTIONS: &str = "\
Mogambo is a CAD kernel. Build parts by sending commands with the `run` \
tool: sketch on a plane, constrain and dimension the sketch, extrude or \
revolve it, then join, cut or intersect further features, measure, and \
export STEP, STL or 3MF. Read the `reference` tool once before the first \
`run`. Each `run` is all or nothing; on failure the reply names the failing \
command and how to fix it, and the document is unchanged. To write a part \
as a readable source that can be kept and rebuilt, use `build_document` \
with the format from `document_format`, and state what you meant to build \
as `expect` lines: every build checks them.";

struct Server {
    engine: Engine,
    files: PathBuf,
    /// What was last written for each file, so unchanged files are not
    /// written again.
    written: BTreeMap<String, Vec<u8>>,
}

/// Serves until standard input closes.
pub fn serve(files: &Path) -> Result<(), String> {
    let mut server = Server {
        engine: Engine::new(),
        files: files.to_path_buf(),
        written: BTreeMap::new(),
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("cannot read standard input: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle(&line) {
            let mut text = reply.to_compact();
            text.push('\n');
            stdout
                .write_all(text.as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|e| format!("cannot write to standard output: {e}"))?;
        }
    }
    Ok(())
}

fn error(id: Value, code: i64, message: &str) -> Value {
    Value::object([
        ("jsonrpc", Value::from("2.0")),
        ("id", id),
        (
            "error",
            Value::object([
                ("code", Value::from(code)),
                ("message", Value::from(message)),
            ]),
        ),
    ])
}

fn tools() -> Value {
    mogambo_json::parse(TOOLS).expect("the tool list is valid JSON")
}

const TOOLS: &str = r#"[
        {
            "name": "run",
            "description": "Runs commands on the document, all or nothing, and returns each command's result, the document afterwards, and a picture of its bodies. See the `reference` tool for every command.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "commands": {
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Commands to run in order, for example {\"op\": \"sketch.create\", \"id\": \"s\", \"plane\": \"xy\"}."
                    }
                },
                "required": ["commands"],
                "additionalProperties": false
            }
        },
        {
            "name": "reference",
            "description": "Returns the reference for every command: fields, units, planes, constraints, features and exports.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "document",
            "description": "Returns the document: its unit, points, sketches and bodies.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "new_document",
            "description": "Discards the document and starts an empty one, in the given unit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "units": {
                        "type": "string",
                        "enum": ["um", "mm", "cm", "m", "in", "ft"],
                        "description": "The unit every length is written in. Defaults to mm."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "build_document",
            "description": "Builds a Mogambo document, the readable source format with parameters, sketches, features and expectations (see the `document_format` tool), checks its expectations and returns the result with a picture of what was built. Optionally exports every body to the files named. Separate from the session's document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {"type": "string", "description": "The document's text."},
                    "export": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "File names to export to, such as part.step, part.stl or part.3mf."
                    }
                },
                "required": ["source"],
                "additionalProperties": false
            }
        },
        {
            "name": "document_format",
            "description": "Returns the specification of the document format, with an example.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }
    ]"#;

/// The document format's specification and an example, for agents.
const DOCUMENT_FORMAT: &str = concat!(
    include_str!("../../../docs/format/document.md"),
    "\n## Example\n\n```\n",
    include_str!("../../../docs/format/examples/bracket.mogprt"),
    "```\n"
);

/// The name the picture of a built document travels under; never written.
const PREVIEW: &str = "mogambo-preview.png";

/// Base64, as MCP carries images (RFC 4648).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (k, &b)| n | (u32::from(b) << (16 - 8 * k)));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A result's text, and a picture of the model after it if there is one.
fn pictured_result(text: String, is_error: bool, picture: Option<&[u8]>) -> Value {
    let mut content = vec![Value::object([
        ("type", Value::from("text")),
        ("text", Value::from(text)),
    ])];
    if let Some(png) = picture {
        content.push(Value::object([
            ("type", Value::from("image")),
            ("data", Value::from(base64(png))),
            ("mimeType", Value::from("image/png")),
        ]));
    }
    Value::object([
        ("content", Value::Array(content)),
        ("isError", Value::from(is_error)),
    ])
}

fn text_result(text: String, is_error: bool) -> Value {
    Value::object([
        (
            "content",
            Value::Array(vec![Value::object([
                ("type", Value::from("text")),
                ("text", Value::from(text)),
            ])]),
        ),
        ("isError", Value::from(is_error)),
    ])
}

impl Server {
    fn handle(&mut self, line: &str) -> Option<Value> {
        let message = match mogambo_json::parse(line) {
            Ok(m) => m,
            Err(e) => return Some(error(Value::Null, -32700, &format!("not JSON: {e}"))),
        };
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        // Notifications have no id and get no reply.
        let id = id?;
        let Some(method) = method else {
            return Some(error(id, -32600, "a request needs a method"));
        };
        let result = match method {
            "initialize" => {
                let version = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL);
                Ok(Value::object([
                    ("protocolVersion", Value::from(version)),
                    (
                        "capabilities",
                        Value::object([(
                            "tools",
                            Value::object([("listChanged", Value::from(false))]),
                        )]),
                    ),
                    (
                        "serverInfo",
                        Value::object([
                            ("name", Value::from("mogambo")),
                            ("version", Value::from(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                    ("instructions", Value::from(INSTRUCTIONS)),
                ]))
            }
            "ping" => Ok(Value::Object(Vec::new())),
            "tools/list" => Ok(Value::object([("tools", tools())])),
            "tools/call" => self.call(&params),
            _ => Err((-32601, format!("no method named {method}"))),
        };
        Some(match result {
            Ok(r) => Value::object([("jsonrpc", Value::from("2.0")), ("id", id), ("result", r)]),
            Err((code, message)) => error(id, code, &message),
        })
    }

    fn call(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, String::from("tools/call needs a tool name")))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or(Value::Object(Vec::new()));
        match name {
            "reference" => Ok(text_result(COMMAND_REFERENCE.to_owned(), false)),
            "document" => Ok(text_result(
                self.engine.snapshot().to_json().to_pretty(),
                false,
            )),
            "document_format" => Ok(text_result(DOCUMENT_FORMAT.to_owned(), false)),
            "build_document" => {
                let Some(source) = args.get("source").and_then(Value::as_str) else {
                    return Ok(text_result(
                        String::from("`source` must be the document's text"),
                        true,
                    ));
                };
                let names: Vec<String> = args
                    .get("export")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                // A document may import files from the directory this
                // server was given, and from nowhere else.
                let folder = mogambo_document::Files::in_folder(&self.files);
                let bodies: Vec<String> =
                    mogambo_document::build_in(source, &folder, &|_| Vec::new())
                        .document
                        .map(|d| d.bodies.keys().cloned().collect())
                        .unwrap_or_default();
                let mut after = Vec::new();
                for file in names {
                    let bodies = bodies.clone();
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
                        _ => {
                            return Ok(text_result(
                                format!("`{file}`: export to .step, .stl or .3mf"),
                                true,
                            ));
                        }
                    });
                }
                // A picture of every body too, for the reply alone.
                let mut report = mogambo_document::build_in(source, &folder, &|bodies| {
                    let mut all = after.clone();
                    if !bodies.is_empty() {
                        all.push(mogambo_engine::Command::ExportPicture {
                            bodies: bodies.to_vec(),
                            file: PREVIEW.to_owned(),
                            size: None,
                        });
                    }
                    all
                });
                let picture = report.files.remove(PREVIEW);
                let mut reply = report.to_json();
                if report.error.is_none() {
                    let mut written = Vec::new();
                    for (name, bytes) in &report.files {
                        let path = self.files.join(name);
                        std::fs::write(&path, bytes).map_err(|e| {
                            (-32603, format!("cannot write `{}`: {e}", path.display()))
                        })?;
                        written.push(path.display().to_string());
                    }
                    if !written.is_empty() {
                        reply.set("written", Value::from(written));
                    }
                }
                Ok(pictured_result(
                    reply.to_pretty(),
                    !report.is_ok(),
                    picture.as_deref(),
                ))
            }
            "new_document" => {
                let units = args.get("units").and_then(Value::as_str).unwrap_or("mm");
                let Some(unit) = LengthUnit::from_symbol(units) else {
                    return Ok(text_result(
                        format!("\"{units}\" is not a unit; use um, mm, cm, m, in or ft"),
                        true,
                    ));
                };
                self.engine = Engine::with_unit(unit);
                Ok(text_result(
                    format!("Started an empty document in {units}."),
                    false,
                ))
            }
            "run" => {
                let Some(commands) = args.get("commands").and_then(Value::as_array) else {
                    return Ok(text_result(
                        String::from("`commands` must be an array of command objects"),
                        true,
                    ));
                };
                let report = run_batch(&mut self.engine, commands);
                let failed = report.error.is_some();
                let mut reply = report.to_json();
                if !failed {
                    let written = self.write_files().map_err(|e| (-32603, e))?;
                    if !written.is_empty() {
                        reply.set("written", Value::from(written));
                    }
                }
                let picture = if failed {
                    None
                } else {
                    self.engine.picture(640, 480)
                };
                Ok(pictured_result(
                    reply.to_pretty(),
                    failed,
                    picture.as_deref(),
                ))
            }
            _ => Err((-32602, format!("no tool named {name}"))),
        }
    }

    /// Writes exported files that are new or changed, and returns their
    /// paths.
    fn write_files(&mut self) -> Result<Vec<String>, String> {
        let mut paths = Vec::new();
        for (name, bytes) in self.engine.files() {
            if self.written.get(name) == Some(bytes) {
                continue;
            }
            // The engine accepts only bare file names, so this stays in
            // the directory.
            let path = self.files.join(name);
            std::fs::write(&path, bytes)
                .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
            self.written.insert(name.clone(), bytes.clone());
            paths.push(path.display().to_string());
        }
        Ok(paths)
    }
}
