//! Drives `mogambo mcp` as an agent would: over standard input and output.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Session {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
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
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], json!(id));
        reply
    }

    /// Calls a tool and returns its text and whether it reported an error.
    fn call(&mut self, tool: &str, arguments: Value) -> (String, bool) {
        let reply = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let result = &reply["result"];
        (
            result["content"][0]["text"].as_str().unwrap().to_owned(),
            result["isError"].as_bool().unwrap(),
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
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "mogambo");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    s.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let list = s.request("tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["run", "reference", "document", "new_document"]);

    let (reference, failed) = s.call("reference", json!({}));
    assert!(!failed);
    assert!(reference.contains("feature.extrude"));

    // The golden bracket's commands, sent as one batch.
    let script: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/bracket.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let (text, failed) = s.call("run", json!({"commands": script["commands"]}));
    assert!(!failed, "{text}");
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["document"]["bodies"]["base"]["faces"], 12);
    assert!(files.join("bracket.step").exists());
    assert_eq!(report["written"].as_array().unwrap().len(), 3);

    // A failing batch changes nothing and says why.
    let (text, failed) = s.call(
        "run",
        json!({"commands": [
            {"op": "sketch.dimension", "sketch": "base_holes", "constraint": "bore", "value": 7},
            {"op": "measure.mass", "body": "nothing"}
        ]}),
    );
    assert!(failed);
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["error"]["command"], 1);
    assert_eq!(report["error"]["code"], "unknown_entity");
    let (doc, _) = s.call("document", json!({}));
    let doc: Value = serde_json::from_str(&doc).unwrap();
    assert_eq!(doc["bodies"]["base"]["faces"], 12);

    let (_, failed) = s.call("new_document", json!({"units": "in"}));
    assert!(!failed);
    let (doc, _) = s.call("document", json!({}));
    assert!(doc.contains("\"in\""));

    let unknown = s.request("nope", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
}
