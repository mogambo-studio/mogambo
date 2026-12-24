//! Drives `mogambo mcp` as an agent would: over standard input and output.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use mogambo_json::{Value, parse};

/// Reads a value from JSON text written in the test.
fn j(text: &str) -> Value {
    parse(text).unwrap()
}

/// The value at a path of object keys.
fn at<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| {
        v.get(k)
            .unwrap_or_else(|| panic!("no `{k}` in {}", v.to_compact()))
    })
}

struct Session {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: i64,
}

impl Session {
    fn start(files: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mogambo"))
            .arg("mcp")
            .arg("--files")
            .arg(files)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            out,
            next: 1,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", message.to_compact()).unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&Value::object([
            ("jsonrpc", Value::from("2.0")),
            ("id", Value::from(id)),
            ("method", Value::from(method)),
            ("params", params),
        ]));
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        let reply = parse(&line).unwrap();
        assert_eq!(reply.get("id"), Some(&Value::from(id)));
        reply
    }

    /// Calls a tool and returns its text and whether it reported an error.
    fn call(&mut self, tool: &str, arguments: Value) -> (String, bool) {
        let reply = self.request(
            "tools/call",
            Value::object([("name", Value::from(tool)), ("arguments", arguments)]),
        );
        let result = at(&reply, &["result"]);
        let content = &result.get("content").unwrap().as_array().unwrap()[0];
        (
            at(content, &["text"]).as_str().unwrap().to_owned(),
            at(result, &["isError"]).as_bool().unwrap(),
        )
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

#[test]
fn an_agent_builds_and_exports_a_bracket() {
    let files = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mcp-files");
    std::fs::create_dir_all(&files).unwrap();
    let _ = std::fs::remove_file(files.join("bracket.step"));
    let mut s = Session::start(&files);

    let init = s.request(
        "initialize",
        j(r#"{"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}"#),
    );
    assert_eq!(
        at(&init, &["result", "serverInfo", "name"]).as_str(),
        Some("mogambo")
    );
    assert!(
        at(&init, &["result", "capabilities", "tools"])
            .as_object()
            .is_some()
    );
    s.send(&j(
        r#"{"jsonrpc": "2.0", "method": "notifications/initialized"}"#,
    ));

    let list = s.request("tools/list", j("{}"));
    let names: Vec<&str> = at(&list, &["result", "tools"])
        .as_array()
        .unwrap()
        .iter()
        .map(|t| at(t, &["name"]).as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "run",
            "reference",
            "document",
            "new_document",
            "build_document",
            "document_format"
        ]
    );

    // A document, built with its expectations checked and exported.
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format/examples/bracket.mogprt"),
    )
    .unwrap();
    let (text, failed) = s.call(
        "build_document",
        Value::object([
            ("source", Value::from(source.as_str())),
            ("export", Value::from(vec!["bracket-doc.step"])),
        ]),
    );
    assert!(!failed, "{text}");
    assert!(files.join("bracket-doc.step").exists());
    // The reply shows what was built: a PNG picture after the text, which
    // is not left among the files.
    let reply = s.request(
        "tools/call",
        Value::object([
            ("name", Value::from("build_document")),
            (
                "arguments",
                Value::object([("source", Value::from(source.as_str()))]),
            ),
        ]),
    );
    let content = at(&reply, &["result", "content"]).as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(at(&content[1], &["type"]).as_str(), Some("image"));
    assert_eq!(at(&content[1], &["mimeType"]).as_str(), Some("image/png"));
    // "iVBORw0KGgo" is the PNG signature in base64.
    assert!(
        at(&content[1], &["data"])
            .as_str()
            .unwrap()
            .starts_with("iVBORw0KGgo")
    );
    assert!(!files.join("mogambo-preview.png").exists());
    let (format, _) = s.call("document_format", j("{}"));
    assert!(format.contains("expect volume"));

    let (reference, failed) = s.call("reference", j("{}"));
    assert!(!failed);
    assert!(reference.contains("feature.extrude"));

    // The golden bracket's commands, sent as one batch.
    let script = parse(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/bracket.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let commands = at(&script, &["commands"]).clone();
    let (text, failed) = s.call("run", Value::object([("commands", commands)]));
    assert!(!failed, "{text}");
    let report = parse(&text).unwrap();
    assert_eq!(
        at(&report, &["document", "bodies", "base", "faces"]).as_i64(),
        Some(12)
    );
    assert!(files.join("bracket.step").exists());
    assert_eq!(at(&report, &["written"]).as_array().unwrap().len(), 3);

    // A failing batch changes nothing and says why.
    let (text, failed) = s.call(
        "run",
        j(r#"{"commands": [
            {"op": "sketch.dimension", "sketch": "base_holes", "constraint": "bore", "value": 7},
            {"op": "measure.mass", "body": "nothing"}
        ]}"#),
    );
    assert!(failed);
    let report = parse(&text).unwrap();
    assert_eq!(at(&report, &["error", "command"]).as_i64(), Some(1));
    assert_eq!(
        at(&report, &["error", "code"]).as_str(),
        Some("unknown_entity")
    );
    let (doc, _) = s.call("document", j("{}"));
    let doc = parse(&doc).unwrap();
    assert_eq!(at(&doc, &["bodies", "base", "faces"]).as_i64(), Some(12));

    let (_, failed) = s.call("new_document", j(r#"{"units": "in"}"#));
    assert!(!failed);
    let (doc, _) = s.call("document", j("{}"));
    assert!(doc.contains("\"in\""));

    let unknown = s.request("nope", j("{}"));
    assert_eq!(at(&unknown, &["error", "code"]).as_i64(), Some(-32601));
}
