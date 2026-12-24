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
const WELCOME: &str = include_str!("../../../docs/format/examples/wall-bracket.mogprt");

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
    /// Send this body to the assistant's service with the person's key,
    /// and bring the reply to [`App::assistant_reply`] (record 0018).
    AssistantRequest(String),
    /// Ask the person for the assistant's key, and keep it.
    AssistantKey,
}

/// True where the shell can keep a key and call the assistant's service.
const ASSISTANT: bool = cfg!(any(target_os = "macos", target_os = "linux", windows));

/// The application's state.
pub struct App {
    path: Option<PathBuf>,
    source: String,
    saved: String,
    /// The latest view file, by generation, so a stale request finds nothing.
    view: Option<(u32, Vec<u8>)>,
    generation: u32,
    snapshot: Option<PathBuf>,
    /// A sketch or feature to choose once the model is built.
    select: Option<String>,
    /// View commands to run once the model shows, for snapshots.
    views: Vec<String>,
    /// The conversation with the assistant, and whether a turn is under
    /// way.
    chat: crate::assistant::Chat,
    chatting: bool,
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
            select: None,
            views: Vec::new(),
            chat: crate::assistant::Chat::new(crate::assistant::DEFAULT_MODEL),
            chatting: false,
        })
    }

    /// Where the document may import files from: the folder it is kept in,
    /// and nowhere until it has been saved.
    fn folder(&self) -> mogambo_document::Files {
        match self.path.as_deref().and_then(std::path::Path::parent) {
            Some(p) if !p.as_os_str().is_empty() => mogambo_document::Files::in_folder(p),
            Some(_) => mogambo_document::Files::in_folder("."),
            None => mogambo_document::Files::none(),
        }
    }

    /// Chooses a sketch or feature once the model is built, as if the
    /// person had: for snapshots of the sketcher.
    pub fn selecting(mut self, select: Option<String>) -> Self {
        self.select = select;
        self
    }

    /// Runs view commands once the model shows, as if the person had
    /// pressed the buttons: for snapshots of views and sections.
    pub fn viewing(mut self, views: Vec<String>) -> Self {
        self.views = views;
        self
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
                    "movePoint" => {
                        let field =
                            |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
                        let num = |k: &str| req.get(k).and_then(Value::as_f64);
                        match (num("x"), num("y")) {
                            (Some(x), Some(y)) => {
                                match self.move_point(&field("sketch"), &field("point"), x, y) {
                                    Ok(()) => {
                                        actions.push(Action::Retitle);
                                        Value::object([(
                                            "source",
                                            Value::from(self.source.as_str()),
                                        )])
                                    }
                                    Err(e) => Value::object([("error", Value::from(e))]),
                                }
                            }
                            _ => Value::object([("error", Value::from("`x` and `y` are numbers"))]),
                        }
                    }
                    "sketchNew" | "sketchDraw" | "sketchConstrain" | "sketchDelete"
                    | "sketchTrim" | "sketchExtend" | "sketchOffset" => match self
                        .sketch_edit(op, &req)
                    {
                        Ok(edit) => {
                            actions.push(Action::Retitle);
                            let mut v =
                                Value::object([("source", Value::from(self.source.as_str()))]);
                            match edit {
                                SketchEdit::NewSketch(name) => v.set("sketch", Value::from(name)),
                                SketchEdit::Drew(points) => v.set(
                                    "points",
                                    Value::Array(points.into_iter().map(Value::from).collect()),
                                ),
                                SketchEdit::Made(curves) => v.set(
                                    "curves",
                                    Value::Array(curves.into_iter().map(Value::from).collect()),
                                ),
                                SketchEdit::Changed => {}
                            }
                            v
                        }
                        Err(e) => Value::object([("error", Value::from(e))]),
                    },
                    "assistantSay" => {
                        let text = req.get("text").and_then(Value::as_str).unwrap_or("").trim();
                        if !ASSISTANT {
                            Value::object([(
                                "error",
                                Value::from("The assistant is not available on this system yet."),
                            )])
                        } else if self.chatting {
                            Value::object([(
                                "error",
                                Value::from("The assistant is still working."),
                            )])
                        } else if text.is_empty() {
                            Value::object([("error", Value::from("Write what you want first."))])
                        } else {
                            self.chatting = true;
                            let body = self.chat.say(text, &self.source);
                            actions.push(Action::AssistantRequest(body));
                            Value::object([("working", Value::from(true))])
                        }
                    }
                    "assistantKey" => {
                        if ASSISTANT {
                            actions.push(Action::AssistantKey);
                        }
                        Value::object(Vec::<(&str, Value)>::new())
                    }
                    "assistantNew" => {
                        if !self.chatting {
                            self.chat =
                                crate::assistant::Chat::new(crate::assistant::DEFAULT_MODEL);
                        }
                        Value::object(Vec::<(&str, Value)>::new())
                    }
                    "featureAdd" => {
                        let text = |k: &str| req.get(k).and_then(Value::as_str);
                        let request = crate::features::Request {
                            kind: text("kind").unwrap_or(""),
                            sketch: text("sketch"),
                            face: text("face").zip(text("body")),
                            value: req.get("value").and_then(Value::as_f64).unwrap_or(0.0),
                        };
                        match crate::features::add(&self.source, &request) {
                            Ok((source, name)) => {
                                self.source = source;
                                actions.push(Action::Retitle);
                                Value::object([
                                    ("source", Value::from(self.source.as_str())),
                                    ("feature", Value::from(name)),
                                ])
                            }
                            Err(e) => Value::object([("error", Value::from(e))]),
                        }
                    }
                    "log" => {
                        if let Some(m) = req.get("message").and_then(Value::as_str) {
                            eprintln!("page: {m}");
                        }
                        Value::object(Vec::<(&str, Value)>::new())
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
                                // What the status line said, for a test
                                // to read: a measurement, say.
                                if let Some(status) = req.get("status").and_then(Value::as_str) {
                                    println!("{status}");
                                }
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

    /// Takes the service's reply to an assistant request: its status and
    /// body, or why none came. Builds what the assistant asks for, in the
    /// document. Returns the event to show the page, and a request to send
    /// if the turn goes on.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn assistant_reply(&mut self, reply: Result<(u16, &str), &str>) -> (Value, Vec<Action>) {
        use crate::assistant::{Built, Next};
        let folder = self.folder();
        let Self { chat, source, .. } = self;
        let mut changed = false;
        let next = chat.hear(reply, &mut |text| {
            *source = text.to_owned();
            changed = true;
            // Built with a picture of every body, for the assistant to see.
            let mut report = mogambo_document::build_in(text, &folder, &|bodies| {
                if bodies.is_empty() {
                    return Vec::new();
                }
                vec![mogambo_engine::Command::ExportPicture {
                    bodies: bodies.to_vec(),
                    file: String::from("preview.png"),
                    size: None,
                }]
            });
            let picture = report.files.remove("preview.png");
            Built {
                failed: !report.is_ok(),
                report: report.to_json().to_compact(),
                picture,
            }
        });
        let mut event = Value::object([("event", Value::from("assistant"))]);
        if changed {
            event.set("source", Value::from(self.source.as_str()));
        }
        let mut actions = Vec::new();
        if changed {
            actions.push(Action::Retitle);
        }
        match next {
            Next::Request(body) => {
                event.set("working", Value::from(true));
                actions.push(Action::AssistantRequest(body));
            }
            Next::Say(text) => {
                self.chatting = false;
                event.set("say", Value::from(text));
            }
            Next::Failed(why) => {
                self.chatting = false;
                event.set("error", Value::from(why));
            }
        }
        (event, actions)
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
            (
                "views",
                Value::Array(self.views.iter().map(|v| Value::from(v.as_str())).collect()),
            ),
            (
                "select",
                self.select.as_deref().map_or(Value::Null, Value::from),
            ),
        ])
    }

    /// Builds the document and keeps a view of its bodies for the
    /// viewport.
    fn build(&mut self) -> Value {
        let start = Instant::now();
        let report = mogambo_document::build_in(&self.source, &self.folder(), &|bodies| {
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
                        mogambo_document::ItemKind::Sketch(s) => {
                            return Some(Value::object([
                                ("kind", Value::from("sketch")),
                                ("name", Value::from(s.id.as_str())),
                                ("body", Value::Null),
                                ("line", Value::from(item.pos.line)),
                                ("curves", sketch_curves(s)),
                                ("movable", movable_points(s)),
                            ]));
                        }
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
        let report = mogambo_document::build_in(&self.source, &self.folder(), &|bodies| {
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

/// What a sketcher edit did, beyond changing the source.
enum SketchEdit {
    Changed,
    NewSketch(String),
    Drew(Vec<String>),
    /// New curves, such as an offset's.
    Made(Vec<String>),
}

impl App {
    /// Applies one of the sketcher's edits to the source.
    fn sketch_edit(&mut self, op: &str, req: &Value) -> Result<SketchEdit, String> {
        use crate::sketching::{At, Shape};
        let text = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let names = |k: &str| -> Vec<String> {
            req.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let place = |v: Option<&Value>| -> Result<At, String> {
            match v {
                Some(Value::String(p)) => Ok(At::Point(p.clone())),
                Some(v) => match v
                    .as_array()
                    .map(|a| a.iter().map(Value::as_f64).collect::<Vec<_>>())
                {
                    Some(xy) if xy.len() == 2 => match (xy[0], xy[1]) {
                        (Some(x), Some(y)) => Ok(At::New(x, y)),
                        _ => Err(String::from("a place is a point's name or [x, y]")),
                    },
                    _ => Err(String::from("a place is a point's name or [x, y]")),
                },
                None => Err(String::from("a place is missing")),
            }
        };
        let at = |k: usize| {
            place(
                req.get("at")
                    .and_then(Value::as_array)
                    .and_then(|a| a.get(k)),
            )
        };
        let sketch = text("sketch");
        let (source, made) = match op {
            "sketchNew" => {
                let (s, n) = crate::sketching::new_sketch(&self.source, &text("plane"))?;
                (s, Some(n))
            }
            "sketchDraw" => {
                let shape = match text("kind").as_str() {
                    "line" => Shape::Line(at(0)?, at(1)?),
                    "rectangle" => Shape::Rectangle(at(0)?, at(1)?),
                    "circle" => Shape::Circle(
                        at(0)?,
                        req.get("radius")
                            .and_then(Value::as_f64)
                            .ok_or("a circle needs a radius")?,
                    ),
                    "arc" => Shape::Arc(at(0)?, at(1)?, at(2)?),
                    "slot" => Shape::Slot(
                        at(0)?,
                        at(1)?,
                        req.get("radius")
                            .and_then(Value::as_f64)
                            .ok_or("a slot needs a width")?,
                    ),
                    "spline" => {
                        let places = req
                            .get("at")
                            .and_then(Value::as_array)
                            .ok_or("a spline needs its places")?;
                        Shape::Spline(
                            places
                                .iter()
                                .map(|v| place(Some(v)))
                                .collect::<Result<_, _>>()?,
                            req.get("closed").and_then(Value::as_bool).unwrap_or(false),
                        )
                    }
                    other => return Err(format!("no drawing tool is called \"{other}\"")),
                };
                let (source, points) = crate::sketching::draw(&self.source, &sketch, &shape)?;
                self.source = source;
                return Ok(SketchEdit::Drew(points));
            }
            "sketchTrim" | "sketchExtend" => {
                let xy = req
                    .get("at")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>())
                    .filter(|a| a.len() == 2)
                    .ok_or("a trim needs the place clicked, as [x, y]")?;
                (
                    if op == "sketchExtend" {
                        crate::trimming::extend(
                            &self.folder(),
                            &self.source,
                            &sketch,
                            &text("curve"),
                            [xy[0], xy[1]],
                        )?
                    } else {
                        crate::trimming::trim(
                            &self.folder(),
                            &self.source,
                            &sketch,
                            &text("curve"),
                            [xy[0], xy[1]],
                        )?
                    },
                    None,
                )
            }
            "sketchOffset" => {
                let distance = req
                    .get("distance")
                    .and_then(Value::as_f64)
                    .ok_or("an offset needs a distance")?;
                let (source, curves) = crate::trimming::offset(
                    &self.folder(),
                    &self.source,
                    &sketch,
                    &names("ids"),
                    distance,
                )?;
                self.source = source;
                return Ok(SketchEdit::Made(curves));
            }
            "sketchConstrain" => (
                crate::sketching::constrain(
                    &self.source,
                    &sketch,
                    &text("kind"),
                    &names("refs"),
                    req.get("value").and_then(Value::as_f64),
                )?,
                None,
            ),
            _ => (
                crate::sketching::delete(&self.source, &sketch, &names("ids"))?,
                None,
            ),
        };
        self.source = source;
        Ok(made.map_or(SketchEdit::Changed, SketchEdit::NewSketch))
    }

    /// Moves a sketch point by rewriting its statement's coordinates.
    /// Only points written with plain numbers move; one placed by an
    /// expression keeps the meaning its author gave it.
    fn move_point(&mut self, sketch: &str, point: &str, x: f64, y: f64) -> Result<(), String> {
        let doc = mogambo_document::parse(&self.source).map_err(|e| e.message)?;
        let s = doc
            .items
            .iter()
            .find_map(|i| match &i.kind {
                mogambo_document::ItemKind::Sketch(s) if s.id == sketch => Some(s),
                _ => None,
            })
            .ok_or_else(|| format!("no sketch is called {sketch}"))?;
        let line = s
            .lines
            .iter()
            .find(|l| matches!(&l.stmt, mogambo_document::SketchStmt::Point { id, .. } if id == point))
            .ok_or_else(|| format!("no point {point} in {sketch}"))?;
        if !movable_points(s)
            .as_array()
            .is_some_and(|m| m.iter().any(|v| v.as_str() == Some(point)))
        {
            return Err(format!("{point} is placed by an expression"));
        }
        let round = |v: f64| {
            let r = (v * 100.0).round() / 100.0;
            let t = format!("{r}");
            if t == "-0" { String::from("0") } else { t }
        };
        let mut lines: Vec<String> = self.source.split('\n').map(str::to_owned).collect();
        let text = lines
            .get_mut(line.pos.line - 1)
            .ok_or("the point's line is missing")?;
        let start = text
            .find(" at (")
            .ok_or("the point's statement has no coordinates")?;
        let end = text[start..]
            .find(')')
            .ok_or("the point's statement has no coordinates")?
            + start;
        text.replace_range(start..=end, &format!(" at ({}, {})", round(x), round(y)));
        self.source = lines.join("\n");
        Ok(())
    }
}

/// A sketch's lines, circles and arcs, by the points they use.
fn sketch_curves(s: &mogambo_document::Sketch) -> Value {
    use mogambo_document::SketchStmt;
    Value::Array(
        s.lines
            .iter()
            .filter_map(|l| match &l.stmt {
                SketchStmt::Line { id, from, to } => Some(Value::object([
                    ("kind", Value::from("line")),
                    ("id", Value::from(id.as_str())),
                    ("points", Value::from(vec![from.as_str(), to.as_str()])),
                ])),
                SketchStmt::Circle { id, centre, .. } => Some(Value::object([
                    ("kind", Value::from("circle")),
                    ("id", Value::from(id.as_str())),
                    ("points", Value::from(vec![centre.as_str()])),
                ])),
                SketchStmt::Ellipse { id, centre, .. } => Some(Value::object([
                    ("kind", Value::from("ellipse")),
                    ("id", Value::from(id.as_str())),
                    ("points", Value::from(vec![centre.as_str()])),
                ])),
                SketchStmt::Spline { id, through, .. } => Some(Value::object([
                    ("kind", Value::from("spline")),
                    ("id", Value::from(id.as_str())),
                    (
                        "points",
                        Value::from(through.iter().map(String::as_str).collect::<Vec<_>>()),
                    ),
                ])),
                SketchStmt::Arc {
                    id,
                    centre,
                    from,
                    to,
                } => Some(Value::object([
                    ("kind", Value::from("arc")),
                    ("id", Value::from(id.as_str())),
                    (
                        "points",
                        Value::from(vec![centre.as_str(), from.as_str(), to.as_str()]),
                    ),
                ])),
                _ => None,
            })
            .collect(),
    )
}

/// The points of a sketch written with plain numbers, which can be dragged.
fn movable_points(s: &mogambo_document::Sketch) -> Value {
    use mogambo_document::{Expr, SketchStmt};
    let plain = |e: &Expr| match e {
        Expr::Number { unit, .. } => unit.is_none(),
        Expr::Neg(inner) => matches!(&**inner, Expr::Number { unit: None, .. }),
        _ => false,
    };
    Value::Array(
        s.lines
            .iter()
            .filter_map(|l| match &l.stmt {
                SketchStmt::Point { id, at } if plain(&at[0]) && plain(&at[1]) => {
                    Some(Value::from(id.as_str()))
                }
                _ => None,
            })
            .collect(),
    )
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
    fn dragging_a_point_rewrites_only_plain_coordinates() {
        let mut app = App::new(None, None).unwrap();
        let doc = "mogambo 0\nunits mm\nkernel 1\n\nparam w = 10 mm\n\nsketch s on xy {\n  point a at (0, 0)  # corner\n  point b at (w, 0)\n}\n";
        app.handle(
            &Value::object([
                ("id", Value::from(1)),
                ("op", Value::from("edit")),
                ("source", Value::from(doc)),
            ])
            .to_compact(),
        );
        let (reply, _) = app.handle(
            r#"{"id": 2, "op": "movePoint", "sketch": "s", "point": "a", "x": 1.234, "y": -5}"#,
        );
        assert!(reply.contains("point a at (1.23, -5)  # corner"), "{reply}");
        let (reply, _) = app
            .handle(r#"{"id": 3, "op": "movePoint", "sketch": "s", "point": "b", "x": 1, "y": 1}"#);
        assert!(reply.contains("placed by an expression"), "{reply}");
    }

    #[test]
    fn editing_marks_the_document_and_saving_clears_it() {
        let dir = std::env::temp_dir().join(format!("mogambo-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("part.mogprt");
        let mut app = App::new(None, None).unwrap();
        app.handle(r#"{"id": 1, "op": "edit", "source": "mogambo 0\nunits mm\nkernel 1\n"}"#);
        assert!(app.is_edited());
        app.save(Some(file.clone())).unwrap();
        assert!(!app.is_edited());
        assert_eq!(app.title(), "part.mogprt — Mogambo");
        let mut again = App::new(Some(file), None).unwrap();
        assert!(!again.is_edited());
        again.new_document();
        assert_eq!(again.title(), "Untitled — Mogambo");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
