//! The syntax tree of a document, and the parser that builds it.
//!
//! The tree keeps everything needed to write the document back: comments
//! before and after each statement, and numbers exactly as written. The
//! grammar is specified in `docs/format/document.md`.

use core::fmt;

/// Where something is in the source, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    /// Line.
    pub line: usize,
    /// Column, in characters.
    pub column: usize,
}

/// Why source text is not a valid document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    /// Where.
    pub pos: Pos,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.pos.line, self.pos.column, self.message
        )
    }
}

impl std::error::Error for SyntaxError {}

/// A whole document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Comments before the header.
    pub leading: Vec<String>,
    /// The format version: 0.
    pub version: u32,
    /// The length unit's symbol, such as `mm`.
    pub units: String,
    /// The kernel behaviour version: 1.
    pub kernel: u32,
    /// The statements, in order.
    pub items: Vec<Item>,
    /// Comments after the last statement.
    pub trailing: Vec<String>,
}

impl Document {
    /// The same document with every source position set to zero, for
    /// comparing documents by meaning rather than by layout.
    pub fn without_positions(mut self) -> Self {
        for item in &mut self.items {
            item.pos = Pos::default();
            match &mut item.kind {
                ItemKind::Sketch(s) => s.lines.iter_mut().for_each(|l| l.pos = Pos::default()),
                ItemKind::Feature(f) => f.args.iter_mut().for_each(|a| a.pos = Pos::default()),
                _ => {}
            }
        }
        self
    }
}

/// A statement with its comments.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Comment lines just before it, without the `#`.
    pub comments: Vec<String>,
    /// A comment at the end of its first line.
    pub note: Option<String>,
    /// Where it starts.
    pub pos: Pos,
    /// What it is.
    pub kind: ItemKind,
}

/// The kinds of top-level statement.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemKind {
    /// `param name = expr`
    Param {
        /// Its identifier.
        name: String,
        /// Its value.
        value: Expr,
    },
    /// `import <name> from "<file>"`: the solids of a file in the
    /// document's folder, as bodies.
    Import {
        /// The identifier of the import, and of the body it makes.
        name: String,
        /// The file's name, a path inside the document's folder.
        file: String,
        /// How far a loose vertex or edge of the file may be moved to
        /// repair it; without one, as far as the file says it is accurate.
        within: Option<Expr>,
    },
    /// `plane <name> = <plane>` or `plane <name> = offset(<plane>, <length>)`:
    /// a reference plane, for sketches to lie on.
    Plane {
        /// Its name.
        name: String,
        /// The plane it is, or is offset from.
        base: Plane,
        /// How far along the base's normal, if offset.
        offset: Option<Expr>,
    },
    /// `sketch id on plane { ... }`
    Sketch(Box<Sketch>),
    /// `extrude id { ... }` and other features.
    Feature(Box<Feature>),
    /// `expect [id:] measure(body) = value [within tolerance]`
    Expect(Expect),
}

/// A sketch.
#[derive(Debug, Clone, PartialEq)]
pub struct Sketch {
    /// Its identifier.
    pub id: String,
    /// The plane it lies on.
    pub plane: Plane,
    /// Its entities and constraints, in order.
    pub lines: Vec<Line>,
    /// Comments before the closing brace.
    pub trailing: Vec<String>,
}

/// A sketch plane.
#[derive(Debug, Clone, PartialEq)]
pub enum Plane {
    /// `xy`, `yz` or `zx`.
    Named(String),
    /// A flat face of a body: `end(<feature>)`, `start(<feature>)` or
    /// `side(<feature>, <curve>)`.
    Face(Expr),
    /// `plane(origin: (x, y, z), normal: (x, y, z), x: (x, y, z))`
    Frame {
        /// A point on the plane.
        origin: Box<[Expr; 3]>,
        /// Its normal.
        normal: Box<[Expr; 3]>,
        /// The sketch's X direction.
        x: Box<[Expr; 3]>,
    },
}

/// A line inside a block, with its comments.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Comment lines just before it.
    pub comments: Vec<String>,
    /// A comment at its end.
    pub note: Option<String>,
    /// Where it starts.
    pub pos: Pos,
    /// What it says.
    pub stmt: SketchStmt,
}

/// One statement in a sketch.
#[derive(Debug, Clone, PartialEq)]
pub enum SketchStmt {
    /// `point id at (x, y)`
    Point {
        /// Identifier.
        id: String,
        /// Coordinates.
        at: [Expr; 2],
    },
    /// `line id from a to b`
    Line {
        /// Identifier.
        id: String,
        /// Start point.
        from: String,
        /// End point.
        to: String,
    },
    /// `ellipse id centre c radii (a, b)` (and `angle t`)
    Ellipse {
        /// Identifier.
        id: String,
        /// Centre point.
        centre: String,
        /// The larger radius and the smaller.
        radii: [Expr; 2],
        /// The angle of the larger radius from the sketch's X axis.
        angle: Option<Expr>,
    },
    /// `spline id through a b c` (and `closed`)
    Spline {
        /// Identifier.
        id: String,
        /// The points it passes through, in order.
        through: Vec<String>,
        /// True if it runs on from its last point to its first.
        closed: bool,
        /// The direction it leaves its first point in.
        start: Option<Expr>,
        /// The direction it arrives at its last point in.
        end: Option<Expr>,
    },
    /// `circle id centre c radius r` (or `diameter d`)
    Circle {
        /// Identifier.
        id: String,
        /// Centre point.
        centre: String,
        /// True if `size` is a diameter.
        diameter: bool,
        /// Radius or diameter.
        size: Expr,
    },
    /// `arc id centre c from a to b`
    Arc {
        /// Identifier.
        id: String,
        /// Centre point.
        centre: String,
        /// Start point.
        from: String,
        /// End point.
        to: String,
    },
    /// `driven <name>: <kind> <refs>`: a dimension that is measured from
    /// the solved sketch rather than set, and can be used by name after it.
    Driven {
        /// The name its value takes.
        id: String,
        /// What is measured: `distance`, `radius`, `diameter`, `angle` or
        /// `point_line_distance`.
        kind: String,
        /// The entities measured.
        refs: Vec<String>,
    },
    /// `[id:] kind refs... [at (x, y)] [about l] [= value]`
    Constraint {
        /// Identifier, if given.
        id: Option<String>,
        /// The kind, such as `distance`.
        kind: String,
        /// The entities it constrains.
        refs: Vec<String>,
        /// For `fixed`: where.
        at: Option<[Expr; 2]>,
        /// For `symmetric`: the mirror line.
        about: Option<String>,
        /// For dimensions: the value.
        value: Option<Expr>,
    },
}

/// A feature: an operation with named arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    /// The operation, such as `extrude`.
    pub op: String,
    /// Its identifier.
    pub id: String,
    /// Its arguments, in the order written.
    pub args: Vec<Arg>,
    /// Comments before the closing brace.
    pub trailing: Vec<String>,
}

/// A named argument.
#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    /// Comment lines just before it.
    pub comments: Vec<String>,
    /// A comment at its end.
    pub note: Option<String>,
    /// Where it starts.
    pub pos: Pos,
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: Expr,
}

/// An expectation about the result.
#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    /// Identifier, if given.
    pub id: Option<String>,
    /// What is measured: `volume`, `area`, `faces` or `interference`.
    pub measure: String,
    /// The body measured.
    pub body: String,
    /// A second body, for measures of two such as `interference`.
    pub other: Option<String>,
    /// The expected value.
    pub value: Expr,
    /// The tolerance, if any.
    pub within: Option<Tolerance>,
}

/// How close an expectation must be.
#[derive(Debug, Clone, PartialEq)]
pub struct Tolerance {
    /// The amount.
    pub amount: Expr,
    /// True if `amount` is a percentage of the expected value.
    pub percent: bool,
}

/// An expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A number exactly as written, with its unit if any.
    Number {
        /// The digits as written.
        text: String,
        /// The unit, such as `mm` or `deg`.
        unit: Option<String>,
    },
    /// A name: a parameter, or a word such as `cut`.
    Name(String),
    /// `-e`
    Neg(Box<Expr>),
    /// `a op b`
    Binary {
        /// `+`, `-`, `*` or `/`.
        op: char,
        /// Left operand.
        left: Box<Expr>,
        /// Right operand.
        right: Box<Expr>,
    },
    /// `f(a, b)`
    Call {
        /// The function.
        name: String,
        /// Its arguments.
        args: Vec<Expr>,
    },
    /// `(e)`, kept so the source is written back as it was.
    Paren(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Number(String),
    /// Text between double quotes: a file's name.
    Text(String),
    Punct(char),
    Comment(String),
    Newline,
    End,
}

struct Lexer<'a> {
    chars: Vec<char>,
    i: usize,
    line: usize,
    col: usize,
    _src: &'a str,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            i: 0,
            line: 1,
            col: 1,
            _src: src,
        }
    }

    fn bump(&mut self) -> Option<char> {
        let c = *self.chars.get(self.i)?;
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }

    fn tokens(mut self) -> core::result::Result<Vec<(Tok, Pos)>, SyntaxError> {
        let mut out = Vec::new();
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\r')) {
                self.bump();
            }
            let pos = Pos {
                line: self.line,
                column: self.col,
            };
            let Some(c) = self.peek() else {
                out.push((Tok::End, pos));
                return Ok(out);
            };
            let tok = match c {
                '\n' => {
                    self.bump();
                    Tok::Newline
                }
                '"' => {
                    let (line, col) = (self.line, self.col);
                    self.bump();
                    let mut text = String::new();
                    loop {
                        match self.peek() {
                            Some('"') => {
                                self.bump();
                                break;
                            }
                            Some(c) if c != '\n' => {
                                text.push(c);
                                self.bump();
                            }
                            _ => {
                                return Err(SyntaxError {
                                    pos: Pos { line, column: col },
                                    message: String::from(
                                        "this text has no closing `\"` on its line",
                                    ),
                                });
                            }
                        }
                    }
                    Tok::Text(text)
                }
                '#' => {
                    self.bump();
                    let mut text = String::new();
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        text.push(c);
                        self.bump();
                    }
                    Tok::Comment(text.trim().to_owned())
                }
                c if c.is_ascii_alphabetic() || c == '_' => {
                    let mut s = String::new();
                    while let Some(c) = self.peek() {
                        // Dots join words in names such as `cap.end`.
                        if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
                            s.push(c);
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    Tok::Ident(s)
                }
                c if c.is_ascii_digit()
                    || (c == '.'
                        && self.chars.get(self.i + 1).is_some_and(char::is_ascii_digit)) =>
                {
                    let mut s = String::new();
                    while let Some(c) = self.peek() {
                        let exponent_sign =
                            matches!(c, '+' | '-') && matches!(s.chars().last(), Some('e' | 'E'));
                        if c.is_ascii_digit()
                            || c == '.'
                            || c == '_'
                            || c == 'e'
                            || c == 'E'
                            || exponent_sign
                        {
                            // `e` belongs to the number only before a digit
                            // or a sign, so `2e` stays `2` then `e`.
                            if matches!(c, 'e' | 'E') {
                                let next = self.chars.get(self.i + 1).copied();
                                if !next.is_some_and(|n| n.is_ascii_digit() || n == '+' || n == '-')
                                {
                                    break;
                                }
                            }
                            s.push(c);
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    Tok::Number(s)
                }
                '(' | ')' | '{' | '}' | ',' | '=' | ':' | '+' | '-' | '*' | '/' | '%' => {
                    self.bump();
                    Tok::Punct(c)
                }
                other => {
                    return Err(SyntaxError {
                        pos,
                        message: format!("unexpected character `{other}`"),
                    });
                }
            };
            out.push((tok, pos));
        }
    }
}

/// The units a number may carry.
pub const UNITS: [&str; 16] = [
    "um", "mm", "cm", "m", "in", "ft", "deg", "rad", "mm2", "cm2", "m2", "in2", "mm3", "cm3", "m3",
    "in3",
];

struct Parser {
    toks: Vec<(Tok, Pos)>,
    i: usize,
}

type Result<T> = core::result::Result<T, SyntaxError>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.i].0
    }

    fn pos(&self) -> Pos {
        self.toks[self.i].1
    }

    fn next(&mut self) -> Tok {
        let t = self.toks[self.i].0.clone();
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
        t
    }

    fn error<T>(&self, message: impl Into<String>) -> Result<T> {
        Err(SyntaxError {
            pos: self.pos(),
            message: message.into(),
        })
    }

    fn describe(t: &Tok) -> String {
        match t {
            Tok::Ident(s) => format!("`{s}`"),
            Tok::Number(s) => format!("the number `{s}`"),
            Tok::Text(s) => format!("the text \"{s}\""),
            Tok::Punct(c) => format!("`{c}`"),
            Tok::Comment(_) => String::from("a comment"),
            Tok::Newline => String::from("the end of the line"),
            Tok::End => String::from("the end of the file"),
        }
    }

    fn ident(&mut self, what: &str) -> Result<String> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.next();
                Ok(s)
            }
            t => self.error(format!("expected {what}, found {}", Self::describe(&t))),
        }
    }

    fn keyword(&mut self, word: &str) -> Result<()> {
        match self.peek() {
            Tok::Ident(s) if s == word => {
                self.next();
                Ok(())
            }
            t => {
                let t = t.clone();
                self.error(format!("expected `{word}`, found {}", Self::describe(&t)))
            }
        }
    }

    fn punct(&mut self, c: char) -> Result<()> {
        if *self.peek() == Tok::Punct(c) {
            self.next();
            Ok(())
        } else {
            let t = self.peek().clone();
            self.error(format!("expected `{c}`, found {}", Self::describe(&t)))
        }
    }

    /// Ends a statement: an optional comment, then a newline.
    fn end_line(&mut self) -> Result<Option<String>> {
        let note = if let Tok::Comment(c) = self.peek().clone() {
            self.next();
            Some(c)
        } else {
            None
        };
        match self.peek() {
            Tok::Newline => {
                self.next();
                Ok(note)
            }
            Tok::End => Ok(note),
            t => {
                let t = t.clone();
                self.error(format!(
                    "expected the end of the line, found {}",
                    Self::describe(&t)
                ))
            }
        }
    }

    /// Comment lines and blank lines before the next statement.
    fn comments(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            match self.peek().clone() {
                Tok::Newline => {
                    self.next();
                }
                Tok::Comment(c) => {
                    self.next();
                    out.push(c);
                }
                _ => return out,
            }
        }
    }

    fn number_u32(&mut self, what: &str) -> Result<u32> {
        match self.peek().clone() {
            Tok::Number(s) => match s.parse() {
                Ok(n) => {
                    self.next();
                    Ok(n)
                }
                Err(_) => self.error(format!("{what} must be a whole number")),
            },
            t => self.error(format!("expected {what}, found {}", Self::describe(&t))),
        }
    }

    fn document(&mut self) -> Result<Document> {
        let leading = self.comments();
        self.keyword("mogambo")?;
        let version = self.number_u32("the format version")?;
        self.end_line()?;
        self.comments();
        self.keyword("units")?;
        let units = self.ident("a length unit")?;
        self.end_line()?;
        self.comments();
        self.keyword("kernel")?;
        let kernel = self.number_u32("the kernel version")?;
        self.end_line()?;
        let mut items = Vec::new();
        loop {
            let comments = self.comments();
            if *self.peek() == Tok::End {
                return Ok(Document {
                    leading,
                    version,
                    units,
                    kernel,
                    items,
                    trailing: comments,
                });
            }
            let pos = self.pos();
            let word = self.ident("a statement: param, sketch, a feature, or expect")?;
            let (kind, note) = match word.as_str() {
                "param" => {
                    let name = self.ident("the parameter's name")?;
                    self.punct('=')?;
                    let value = self.expr()?;
                    (ItemKind::Param { name, value }, self.end_line()?)
                }
                "import" => {
                    let name = self.ident("a name for what is imported")?;
                    self.keyword("from")?;
                    let file = match self.peek().clone() {
                        Tok::Text(t) => {
                            self.next();
                            t
                        }
                        other => {
                            return self.error(format!(
                                "expected a file's name in quotes, found {}",
                                Self::describe(&other)
                            ));
                        }
                    };
                    let within = if matches!(self.peek(), Tok::Ident(s) if s == "within") {
                        self.next();
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    (ItemKind::Import { name, file, within }, self.end_line()?)
                }
                "plane" => {
                    let name = self.ident("the plane's name")?;
                    self.punct('=')?;
                    let (base, offset) = if *self.peek() == Tok::Ident(String::from("offset")) {
                        self.next();
                        self.punct('(')?;
                        let base = self.plane()?;
                        self.punct(',')?;
                        let d = self.expr()?;
                        self.punct(')')?;
                        (base, Some(d))
                    } else {
                        (self.plane()?, None)
                    };
                    (ItemKind::Plane { name, base, offset }, self.end_line()?)
                }
                "sketch" => {
                    let (s, note) = self.sketch()?;
                    (ItemKind::Sketch(Box::new(s)), note)
                }
                "expect" => {
                    let e = self.expect()?;
                    (ItemKind::Expect(e), self.end_line()?)
                }
                "extrude" | "revolve" | "sweep" | "loft" | "shell" | "pattern" | "mirror"
                | "fillet" | "chamfer" | "hole" | "combine" | "move" | "copy" | "split"
                | "push" | "delete" => {
                    let (f, note) = self.feature(word)?;
                    (ItemKind::Feature(Box::new(f)), note)
                }
                other => {
                    return Err(SyntaxError {
                        pos,
                        message: format!(
                            "`{other}` is not a statement; expected param, plane, sketch, extrude, revolve, sweep, loft, shell, pattern, mirror, fillet, chamfer, hole or expect"
                        ),
                    });
                }
            };
            items.push(Item {
                comments,
                note,
                pos,
                kind,
            });
        }
    }

    fn sketch(&mut self) -> Result<(Sketch, Option<String>)> {
        let id = self.ident("the sketch's name")?;
        self.keyword("on")?;
        let plane = self.plane()?;
        self.punct('{')?;
        let note = self.end_line()?;
        self.sketch_body(id, plane, note)
    }

    /// A plane: a coordinate or reference plane's name, `plane(...)`, or a
    /// flat face.
    fn plane(&mut self) -> Result<Plane> {
        let plane = if *self.peek() == Tok::Ident(String::from("plane")) {
            self.next();
            self.punct('(')?;
            self.keyword("origin")?;
            self.punct(':')?;
            let origin = self.tuple3()?;
            self.punct(',')?;
            self.keyword("normal")?;
            self.punct(':')?;
            let normal = self.tuple3()?;
            self.punct(',')?;
            self.keyword("x")?;
            self.punct(':')?;
            let x = self.tuple3()?;
            self.punct(')')?;
            Plane::Frame {
                origin: Box::new(origin),
                normal: Box::new(normal),
                x: Box::new(x),
            }
        } else if matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "end" | "start" | "side" | "merged" | "of" | "rest" | "face" | "at"))
        {
            Plane::Face(self.expr()?)
        } else {
            Plane::Named(
                self.ident("a plane: xy, yz, zx, a reference plane, plane(...) or a flat face")?,
            )
        };
        Ok(plane)
    }

    fn sketch_body(
        &mut self,
        id: String,
        plane: Plane,
        note: Option<String>,
    ) -> Result<(Sketch, Option<String>)> {
        let mut lines = Vec::new();
        loop {
            let comments = self.comments();
            if *self.peek() == Tok::Punct('}') {
                self.next();
                let close = self.end_line()?;
                return Ok((
                    Sketch {
                        id,
                        plane,
                        lines,
                        trailing: comments,
                    },
                    note.or(close),
                ));
            }
            let pos = self.pos();
            let stmt = self.sketch_stmt()?;
            let note = self.end_line()?;
            lines.push(Line {
                comments,
                note,
                pos,
                stmt,
            });
        }
    }

    fn sketch_stmt(&mut self) -> Result<SketchStmt> {
        let first = self.ident("a sketch entity or constraint")?;
        match first.as_str() {
            "point" => {
                let id = self.ident("the point's name")?;
                self.keyword("at")?;
                Ok(SketchStmt::Point {
                    id,
                    at: self.tuple2()?,
                })
            }
            "line" => {
                let id = self.ident("the line's name")?;
                self.keyword("from")?;
                let from = self.ident("a point")?;
                self.keyword("to")?;
                let to = self.ident("a point")?;
                Ok(SketchStmt::Line { id, from, to })
            }
            "circle" => {
                let id = self.ident("the circle's name")?;
                self.keyword("centre")?;
                let centre = self.ident("a point")?;
                let which = self.ident("`radius` or `diameter`")?;
                let diameter = match which.as_str() {
                    "radius" => false,
                    "diameter" => true,
                    _ => return self.error("expected `radius` or `diameter`"),
                };
                Ok(SketchStmt::Circle {
                    id,
                    centre,
                    diameter,
                    size: self.expr()?,
                })
            }
            "ellipse" => {
                let id = self.ident("the ellipse's name")?;
                self.keyword("centre")?;
                let centre = self.ident("a point")?;
                self.keyword("radii")?;
                let radii = self.tuple2()?;
                let angle = if matches!(self.peek(), Tok::Ident(s) if s == "angle") {
                    self.next();
                    Some(self.expr()?)
                } else {
                    None
                };
                Ok(SketchStmt::Ellipse {
                    id,
                    centre,
                    radii,
                    angle,
                })
            }
            "spline" => {
                let id = self.ident("the spline's name")?;
                self.keyword("through")?;
                let mut through = vec![self.ident("a point")?];
                let (mut closed, mut start, mut end) = (false, None, None);
                // Points, then what is said of the whole curve.
                let mut said = false;
                while let Tok::Ident(s) = self.peek().clone() {
                    match s.as_str() {
                        "closed" => {
                            self.next();
                            closed = true;
                        }
                        "start" => {
                            self.next();
                            start = Some(self.expr()?);
                        }
                        "end" => {
                            self.next();
                            end = Some(self.expr()?);
                        }
                        _ if said => break,
                        _ => {
                            self.next();
                            through.push(s);
                            continue;
                        }
                    }
                    said = true;
                }
                Ok(SketchStmt::Spline {
                    id,
                    through,
                    closed,
                    start,
                    end,
                })
            }
            "arc" => {
                let id = self.ident("the arc's name")?;
                self.keyword("centre")?;
                let centre = self.ident("a point")?;
                self.keyword("from")?;
                let from = self.ident("a point")?;
                self.keyword("to")?;
                let to = self.ident("a point")?;
                Ok(SketchStmt::Arc {
                    id,
                    centre,
                    from,
                    to,
                })
            }
            "driven" => {
                let id = self.ident("the driven dimension's name")?;
                self.punct(':')?;
                let kind = self.ident("what to measure")?;
                let mut refs = Vec::new();
                while let Tok::Ident(s) = self.peek().clone() {
                    self.next();
                    refs.push(s);
                }
                Ok(SketchStmt::Driven { id, kind, refs })
            }
            _ => {
                // A constraint, named if the first word is followed by `:`.
                let (id, kind) = if *self.peek() == Tok::Punct(':') {
                    self.next();
                    (Some(first), self.ident("a constraint")?)
                } else {
                    (None, first)
                };
                let mut refs = Vec::new();
                while let Tok::Ident(s) = self.peek().clone() {
                    if s == "at" || s == "about" {
                        break;
                    }
                    self.next();
                    refs.push(s);
                }
                let at = if *self.peek() == Tok::Ident(String::from("at")) {
                    self.next();
                    Some(self.tuple2()?)
                } else {
                    None
                };
                let about = if *self.peek() == Tok::Ident(String::from("about")) {
                    self.next();
                    Some(self.ident("the mirror line")?)
                } else {
                    None
                };
                let value = if *self.peek() == Tok::Punct('=') {
                    self.next();
                    Some(self.expr()?)
                } else {
                    None
                };
                Ok(SketchStmt::Constraint {
                    id,
                    kind,
                    refs,
                    at,
                    about,
                    value,
                })
            }
        }
    }

    fn feature(&mut self, op: String) -> Result<(Feature, Option<String>)> {
        let id = self.ident("the feature's name")?;
        self.punct('{')?;
        let note = self.end_line()?;
        let mut args = Vec::new();
        loop {
            let comments = self.comments();
            if *self.peek() == Tok::Punct('}') {
                self.next();
                let close = self.end_line()?;
                return Ok((
                    Feature {
                        op,
                        id,
                        args,
                        trailing: comments,
                    },
                    note.or(close),
                ));
            }
            let pos = self.pos();
            let name = self.ident("an argument name")?;
            self.punct('=')?;
            let value = self.expr()?;
            let note = self.end_line()?;
            args.push(Arg {
                comments,
                note,
                pos,
                name,
                value,
            });
        }
    }

    fn expect(&mut self) -> Result<Expect> {
        let first = self.ident("a measure: volume, area or faces")?;
        let (id, measure) = if *self.peek() == Tok::Punct(':') {
            self.next();
            (Some(first), self.ident("a measure: volume, area or faces")?)
        } else {
            (None, first)
        };
        self.punct('(')?;
        let body = self.ident("a body")?;
        // A second body, for measures of two: interference(a, b).
        let other = if *self.peek() == Tok::Punct(',') {
            self.next();
            Some(self.ident("a second body")?)
        } else {
            None
        };
        self.punct(')')?;
        self.punct('=')?;
        let value = self.expr()?;
        let within = if *self.peek() == Tok::Ident(String::from("within")) {
            self.next();
            let amount = self.expr()?;
            let percent = *self.peek() == Tok::Punct('%');
            if percent {
                self.next();
            }
            Some(Tolerance { amount, percent })
        } else {
            None
        };
        Ok(Expect {
            id,
            measure,
            body,
            other,
            value,
            within,
        })
    }

    fn tuple2(&mut self) -> Result<[Expr; 2]> {
        self.punct('(')?;
        let a = self.expr()?;
        self.punct(',')?;
        let b = self.expr()?;
        self.punct(')')?;
        Ok([a, b])
    }

    fn tuple3(&mut self) -> Result<[Expr; 3]> {
        self.punct('(')?;
        let a = self.expr()?;
        self.punct(',')?;
        let b = self.expr()?;
        self.punct(',')?;
        let c = self.expr()?;
        self.punct(')')?;
        Ok([a, b, c])
    }

    fn expr(&mut self) -> Result<Expr> {
        self.expr_depth(0)
    }

    fn expr_depth(&mut self, depth: usize) -> Result<Expr> {
        if depth > 64 {
            return self.error("expression nested too deeply");
        }
        let mut left = self.term(depth)?;
        while let Tok::Punct(op @ ('+' | '-')) = self.peek().clone() {
            self.next();
            let right = self.term(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn term(&mut self, depth: usize) -> Result<Expr> {
        let mut left = self.unary(depth)?;
        while let Tok::Punct(op @ ('*' | '/')) = self.peek().clone() {
            self.next();
            let right = self.unary(depth)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn unary(&mut self, depth: usize) -> Result<Expr> {
        if *self.peek() == Tok::Punct('-') {
            self.next();
            return Ok(Expr::Neg(Box::new(self.unary(depth + 1)?)));
        }
        self.atom(depth)
    }

    fn atom(&mut self, depth: usize) -> Result<Expr> {
        match self.peek().clone() {
            Tok::Number(text) => {
                self.next();
                let unit = match self.peek() {
                    Tok::Ident(u) if UNITS.contains(&u.as_str()) => {
                        let u = u.clone();
                        self.next();
                        Some(u)
                    }
                    _ => None,
                };
                Ok(Expr::Number { text, unit })
            }
            Tok::Ident(name) => {
                self.next();
                if *self.peek() == Tok::Punct('(') {
                    self.next();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::Punct(')') {
                        loop {
                            args.push(self.expr_depth(depth + 1)?);
                            if *self.peek() == Tok::Punct(',') {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    self.punct(')')?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Name(name))
                }
            }
            Tok::Punct('(') => {
                self.next();
                let e = self.expr_depth(depth + 1)?;
                self.punct(')')?;
                Ok(Expr::Paren(Box::new(e)))
            }
            t => self.error(format!("expected a value, found {}", Self::describe(&t))),
        }
    }
}

/// Reads a document.
pub fn parse(source: &str) -> core::result::Result<Document, SyntaxError> {
    let toks = Lexer::new(source).tokens()?;
    Parser { toks, i: 0 }.document()
}
