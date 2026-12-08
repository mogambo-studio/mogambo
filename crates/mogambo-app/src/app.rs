//! What the application does, apart from the operating system: holds the
//! open document, answers the interface's requests, and serves its files.
//!
//! The interface speaks to this module in JSON. Building goes through the
//! document builder and the engine's commands, exactly as for every other
//! client (record 0016), so nothing here is a private path into the
//! kernel.

use std::path::{Path, PathBuf};
use std::time::Instant;

use mogambo_engine::Command;
use mogambo_json::Value;

/// The interface's files, built into the program.
const FILES: &[(&str, &str, &[u8])] = &[
    (
        "index.html",
        "text/html",
        include_bytes!("../ui/index.html"),
    ),
    ("style.css", "text/css", include_bytes!("../ui/style.css")),
    ("app.js", "text/javascript", include_bytes!("../ui/app.js")),
    (
        "viewport.js",
        "text/javascript",
        include_bytes!("../ui/viewport.js"),
    ),
    (
        "view-format.js",
        "text/javascript",
        include_bytes!("../ui/view-format.js"),
    ),
];

/// The document shown when the application starts with no file.
const WELCOME: &str = include_str!("../../../docs/format/examples/wall-bracket.mog");

/// A new, empty document.
const BLANK: &str = "mogambo 0\nunits mm\nkernel 1\n\n";

/// Something the shell must do after a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Write the snapshot taken and quit.
    Quit,
    /// The title or the edited state changed.
    Retitle,
    /// Run a menu command, for shells whose web view takes the keyboard
    /// shortcuts before the menus see them.
    Menu(String),
}

/// The application's state.
pub struct App {
    path: Option<PathBuf>,
    source: String,
    saved: String,
    /// The latest view file, by generation, so a stale request finds nothing.
    view: Option<(u32, Vec<u8>)>,
    generation: u32,
    snapshot: Option<PathBuf>,
}

impl App {
    /// Opens `path`, or the welcome document if there is none. With
    /// `snapshot`, the interface sends a picture of its first frame, which
    /// is written there before the application quits: a test that the
    /// whole chain works.
    pub fn new(path: Option<PathBuf>, snapshot: Option<PathBuf>) -> Result<Self, String> {
        let source = match &path {
            Some(p) => read(p)?,
            None => WELCOME.to_owned(),
        };
        Ok(Self {
            saved: source.clone(),
            path,
            source,
            view: None,
            generation: 0,
            snapshot,
        })
    }

    /// The window title.
    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map_or_else(
            || String::from("Untitled"),
            |n| n.to_string_lossy().into_owned(),
        );
        format!("{name} — Mogambo")
    }

    /// True if the text differs from what was last opened or saved.
    pub fn is_edited(&self) -> bool {
        self.source != self.saved
    }

    /// Forgets unsaved changes, as when the person chose not to save them.
    pub fn discard(&mut self) {
        self.saved = self.source.clone();
    }

    /// True if the application was started to take a snapshot.
    pub fn is_snapshot(&self) -> bool {
        self.snapshot.is_some()
    }

    /// The document's path, if it has been saved.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// A file of the interface, or a view file, by its path in the
    /// application's URL scheme: its type and bytes.
    pub fn serve(&self, path: &str) -> Option<(&'static str, Vec<u8>)> {
        let path = path.trim_start_matches('/');
        let path = if path.is_empty() { "index.html" } else { path };
        if let Some(rest) = path.strip_prefix("view/") {
            let generation: u32 = rest.strip_suffix(".mview")?.parse().ok()?;
            return match &self.view {
                Some((g, bytes)) if *g == generation => {
                    Some(("application/octet-stream", bytes.clone()))
                }
                _ => None,
            };
        }
        FILES
            .iter()
            .find(|(name, _, _)| *name == path)
            .map(|(_, mime, bytes)| (*mime, bytes.to_vec()))
    }

    /// Answers one request from the interface, a JSON object with an `op`
    /// and an `id` to echo. Returns the reply and anything the shell must
    /// do.
    pub fn handle(&mut self, request: &str) -> (String, Vec<Action>) {
        let mut actions = Vec::new();
        let reply = match mogambo_json::parse(request) {
            Ok(req) => {
                let id = req.get("id").cloned().unwrap_or(Value::Null);
                let op = req.get("op").and_then(Value::as_str).unwrap_or("");
                let mut out = match op {
                    "hello" => self.state(),
                    "edit" => {
                        if let Some(s) = req.get("source").and_then(Value::as_str) {
                            let was = self.is_edited();
                            self.source = s.to_owned();
                            if was != self.is_edited() {
                                actions.push(Action::Retitle);
                            }
                        }
                        Value::object([("edited", Value::from(self.is_edited()))])
                    }
                    "build" => {
                        if let Some(s) = req.get("source").and_then(Value::as_str) {
                            let was = self.is_edited();
                            self.source = s.to_owned();
                            if was != self.is_edited() {
                                actions.push(Action::Retitle);
                            }
                        }
                        self.build()
                    }
                    "menu" => {
                        if let Some(item) = req.get("item").and_then(Value::as_str) {
                            actions.push(Action::Menu(item.to_owned()));
                        }
                        Value::object(Vec::<(&str, Value)>::new())
                    }
                    "snapshot" => {
                        let png = req
                            .get("png")
                            .and_then(Value::as_str)
                            .and_then(|d| d.split_once(','))
                            .and_then(|(_, b64)| base64_decode(b64));
                        match (&self.snapshot, png) {
                            (Some(path), Some(bytes)) => {
                                let ok = std::fs::write(path, bytes).is_ok();
                                actions.push(Action::Quit);
                                Value::object([("written", Value::from(ok))])
                            }
                            _ => Value::object([("written", Value::from(false))]),
                        }
                    }
                    other => Value::object([(
                        "error",
                        Value::from(format!("no request is called \"{other}\"")),
                    )]),
                };
                out.set("id", id);
                out
            }
            Err(e) => Value::object([("error", Value::from(e.to_string()))]),
        };
        (reply.to_compact(), actions)
    }

    /// What the interface needs on start or after a file is opened.
    pub fn state(&self) -> Value {
        Value::object([
            ("event", Value::from("document")),
            ("title", Value::from(self.title())),
            (
                "path",
                self.path
                    .as_ref()
                    .map_or(Value::Null, |p| Value::from(p.display().to_string())),
            ),
            ("source", Value::from(self.source.as_str())),
            ("edited", Value::from(self.is_edited())),
            ("snapshot", Value::from(self.snapshot.is_some())),
        ])
    }

    /// Builds the document and keeps a view of its bodies for the
    /// viewport.
    fn build(&mut self) -> Value {
        let start = Instant::now();
        let report = mogambo_document::build_then(&self.source, &|bodies| {
            if bodies.is_empty() {
                Vec::new()
            } else {
                vec![Command::ExportView {
                    bodies: bodies.to_vec(),
                    file: String::from("model.mview"),
                    chord: None,
                }]
            }
        });
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let view = report.files.get("model.mview").map(|bytes| {
            self.generation += 1;
            self.view = Some((self.generation, bytes.clone()));
            // Relative to the page, so it works under every shell's scheme.
            format!("view/{}.mview", self.generation)
        });
        let mut out = report.to_json();
        out.set("view", view.map_or(Value::Null, Value::from));
        out.set("ms", Value::from(ms));
        out.set("tree", self.tree());
        out
    }

    /// The document's sketches and features in order, for the feature
    /// tree: what each is, its name, the body it makes or changes, and the
    /// line it starts on. Read from the text, so it shows even when the
    /// build fails part way.
    fn tree(&self) -> Value {
        let Ok(doc) = mogambo_document::parse(&self.source) else {
            return Value::Array(Vec::new());
        };
        let items =
            doc.items
                .iter()
                .filter_map(|item| {
                    let (kind, name, body) = match &item.kind {
                        mogambo_document::ItemKind::Sketch(s) => ("sketch", s.id.clone(), None),
                        mogambo_document::ItemKind::Feature(f) => {
                            let body = f.args.iter().find(|a| a.name == "body").and_then(|a| {
                                match &a.value {
                                    mogambo_document::Expr::Name(n) => Some(n.clone()),
                                    _ => None,
                                }
                            });
                            (f.op.as_str(), f.id.clone(), body)
                        }
                        _ => return None,
                    };
                    Some(Value::object([
                        ("kind", Value::from(kind)),
                        ("name", Value::from(name)),
                        ("body", body.map_or(Value::Null, Value::from)),
                        ("line", Value::from(item.pos.line)),
                    ]))
                })
                .collect();
        Value::Array(items)
    }

    /// Replaces the document with a new, empty one.
    pub fn new_document(&mut self) -> Value {
        self.path = None;
        self.source = BLANK.to_owned();
        self.saved = BLANK.to_owned();
        self.state()
    }

    /// Opens the document at `path`.
    pub fn open(&mut self, path: PathBuf) -> Result<Value, String> {
        let source = read(&path)?;
        self.saved = source.clone();
        self.source = source;
        self.path = Some(path);
        Ok(self.state())
    }

    /// Saves the document, to `path` if given and otherwise where it came
    /// from.
    pub fn save(&mut self, path: Option<PathBuf>) -> Result<(), String> {
        let path = path
            .or_else(|| self.path.clone())
            .ok_or("the document has no file yet")?;
        std::fs::write(&path, &self.source).map_err(|e| format!("{}: {e}", path.display()))?;
        self.saved = self.source.clone();
        self.path = Some(path);
        Ok(())
    }

    /// Builds the document and writes every body to `path` as STEP, STL or
    /// 3MF, chosen by its extension.
    pub fn export(&self, path: &Path) -> Result<(), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file = format!("export.{ext}");
        let report = mogambo_document::build_then(&self.source, &|bodies| {
            let bodies = bodies.to_vec();
            let file = file.clone();
            match ext.as_str() {
                "step" | "stp" => vec![Command::ExportStep {
                    bodies,
                    file: String::from("export.step"),
                }],
                "stl" => vec![Command::ExportStl {
                    bodies,
                    file,
                    chord: None,
                }],
                "3mf" => vec![Command::Export3mf {
                    bodies,
                    file,
                    chord: None,
                }],
                _ => Vec::new(),
            }
        });
        if let Some(e) = &report.error {
            return Err(e.message.clone());
        }
        let bytes = report
            .files
            .values()
            .next()
            .ok_or("export to .step, .stl or .3mf, from a document with bodies")?;
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Decodes standard base64, as in a `data:` URL; `None` if malformed.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let bytes: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="))
        .unwrap_or(&bytes);
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut acc = 0u32;
        for &c in chunk {
            acc = (acc << 6) | value(c)?;
        }
        match chunk.len() {
            4 => out.extend_from_slice(&[(acc >> 16) as u8, (acc >> 8) as u8, acc as u8]),
            3 => out.extend_from_slice(&[(acc >> 10) as u8, (acc >> 2) as u8]),
            2 => out.push((acc >> 4) as u8),
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_known_values() {
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode("TQ==").unwrap(), b"M");
        assert!(base64_decode("T$==").is_none());
    }

    #[test]
    fn the_welcome_document_builds_a_view() {
        let mut app = App::new(None, None).unwrap();
        let (reply, _) = app.handle(r#"{"id": 1, "op": "build"}"#);
        let v = mogambo_json::parse(&reply).unwrap();
        assert_eq!(v.get("ok").and_then(Value::as_bool), Some(true), "{reply}");
        let url = v.get("view").and_then(Value::as_str).unwrap();
        let (mime, bytes) = app.serve(url).unwrap();
        assert_eq!(mime, "application/octet-stream");
        assert!(bytes.starts_with(b"MOGVIEW1"));
        assert!(app.serve("/index.html").is_some());
        assert!(app.serve("/view/999.mview").is_none());
    }

    #[test]
    fn editing_marks_the_document_and_saving_clears_it() {
        let dir = std::env::temp_dir().join(format!("mogambo-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("part.mog");
        let mut app = App::new(None, None).unwrap();
        app.handle(r#"{"id": 1, "op": "edit", "source": "mogambo 0\nunits mm\nkernel 1\n"}"#);
        assert!(app.is_edited());
        app.save(Some(file.clone())).unwrap();
        assert!(!app.is_edited());
        assert_eq!(app.title(), "part.mog — Mogambo");
        let mut again = App::new(Some(file), None).unwrap();
        assert!(!again.is_edited());
        again.new_document();
        assert_eq!(again.title(), "Untitled — Mogambo");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
