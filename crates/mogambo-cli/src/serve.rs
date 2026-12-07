//! `mogambo serve`: the engine for other programs, one JSON message per line.
//!
//! This is how the Python package drives the engine: it starts this
//! process and exchanges requests and replies over standard input and
//! output. Each request is an object with an `id` and a `method`; each
//! reply carries the same `id` and either the result's fields or an
//! `error`. The process holds one document until its input closes.
//!
//! | Method | Request fields | Reply fields |
//! |---|---|---|
//! | `run` | `commands` | `report`: results, error, document |
//! | `document` | | `document` |
//! | `files` | | `files`: name to base64 contents |
//! | `new` | `units` (optional) | |
//! | `script` | `script`: script text | `report`, `files` |
//! | `reference` | | `reference`: Markdown |

use std::io::{BufRead, Write};

use mogambo_engine::{COMMAND_REFERENCE, Engine, run_batch, run_script};
use mogambo_json::Value;
use mogambo_math::LengthUnit;

/// Serves until standard input closes.
pub fn serve() -> Result<(), String> {
    let mut engine = Engine::new();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("cannot read standard input: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle(&mut engine, &line);
        let mut text = reply.to_compact();
        text.push('\n');
        stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush())
            .map_err(|e| format!("cannot write to standard output: {e}"))?;
    }
    Ok(())
}

fn handle(engine: &mut Engine, line: &str) -> Value {
    let request = match mogambo_json::parse(line) {
        Ok(r) => r,
        Err(e) => return reply(Value::Null, Err(format!("not JSON: {e}"))),
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return reply(id, Err(String::from("a request needs a `method`")));
    };
    let result = match method {
        "run" => match request.get("commands").and_then(Value::as_array) {
            Some(commands) => {
                let report = run_batch(engine, commands);
                Ok(vec![("report", report.to_json())])
            }
            None => Err(String::from("`run` needs `commands`, an array")),
        },
        "document" => Ok(vec![("document", engine.snapshot().to_json())]),
        "files" => Ok(vec![("files", files(engine.files()))]),
        "new" => {
            let units = request.get("units").and_then(Value::as_str).unwrap_or("mm");
            match LengthUnit::from_symbol(units) {
                Some(u) => {
                    *engine = Engine::with_unit(u);
                    Ok(Vec::new())
                }
                None => Err(format!(
                    "\"{units}\" is not a unit; use um, mm, cm, m, in or ft"
                )),
            }
        }
        "script" => match request.get("script").and_then(Value::as_str) {
            Some(text) => {
                let report = run_script(text);
                Ok(vec![
                    ("report", report.to_json_value()),
                    ("files", files(&report.files)),
                ])
            }
            None => Err(String::from("`script` needs `script`, the script's text")),
        },
        "reference" => Ok(vec![("reference", Value::from(COMMAND_REFERENCE))]),
        _ => Err(format!("no method is called \"{method}\"")),
    };
    reply(id, result)
}

fn reply(id: Value, result: Result<Vec<(&'static str, Value)>, String>) -> Value {
    let mut pairs = vec![("id", id)];
    match result {
        Ok(fields) => pairs.extend(fields),
        Err(message) => pairs.push(("error", Value::from(message))),
    }
    Value::object(pairs)
}

fn files(files: &std::collections::BTreeMap<String, Vec<u8>>) -> Value {
    Value::Object(
        files
            .iter()
            .map(|(name, bytes)| (name.clone(), Value::from(base64(bytes))))
            .collect(),
    )
}

/// Standard base64 (RFC 4648), with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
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

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_rfc_4648() {
        for (input, output) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), output);
        }
    }
}
