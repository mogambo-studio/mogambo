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
use mogambo_math::LengthUnit;
use serde_json::{Value, json};

/// The protocol version answered when a client asks for one this server
/// does not know.
const PROTOCOL: &str = "2025-06-18";

const INSTRUCTIONS: &str = "\
Mogambo is a CAD kernel. Build parts by sending commands with the `run` \
tool: sketch on a plane, constrain and dimension the sketch, extrude it, \
then join, cut or intersect further extrusions, measure, and export STL or \
STEP. Read the `reference` tool once before the first `run`. Each `run` is \
all or nothing; on failure the reply names the failing command and how to \
fix it, and the document is unchanged.";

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
            let mut text = reply.to_string();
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
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn tools() -> Value {
    json!([
        {
            "name": "run",
            "description": "Runs commands on the document, all or nothing, and returns each command's result and the document afterwards. See the `reference` tool for every command.",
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
        }
    ])
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

impl Server {
    fn handle(&mut self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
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
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "mogambo", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => self.call(&params),
            _ => Err((-32601, format!("no method named {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => error(id, code, &message),
        })
    }

    fn call(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, String::from("tools/call needs a tool name")))?;
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        match name {
            "reference" => Ok(text_result(COMMAND_REFERENCE.to_owned(), false)),
            "document" => Ok(text_result(pretty(&self.engine.snapshot()), false)),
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
                let mut reply = serde_json::to_value(&report).unwrap_or(Value::Null);
                if !failed {
                    let written = self.write_files().map_err(|e| (-32603, e))?;
                    if !written.is_empty() {
                        reply["written"] = json!(written);
                    }
                }
                Ok(text_result(pretty(&reply), failed))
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

fn pretty<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}
