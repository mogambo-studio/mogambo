//! Building a document: evaluating its parameters, turning its sketches and
//! features into engine commands, and checking its expectations.

use std::collections::BTreeMap;

use mogambo_engine::{
    AxisSpec, BlendSpec, Command, CommandError, ConstraintKind, ConstraintSpec, DocumentSnapshot,
    EdgeQuery, Engine, EntitySpec, Extent, HoleSpec, NamedAxis, NamedPlane, Operation, Outcome,
    PatternLayout, PlaneSpec, TransformSpec,
};
use mogambo_json::Value;
use mogambo_math::{LengthUnit, scalar};

use crate::files::Files;
use crate::syntax::{
    Document, Expect, Expr, Feature, ItemKind, Plane, Pos, Sketch, SketchStmt, parse,
};

/// Why a document did not build.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildError {
    /// Where in the document.
    pub pos: Pos,
    /// Stable machine-readable category: the engine's error codes, plus
    /// `syntax` and `invalid_document`.
    pub code: String,
    /// What went wrong.
    pub message: String,
    /// What would fix it, when known.
    pub hint: Option<String>,
    /// Identifiers concerned.
    pub involved: Vec<String>,
}

/// One expectation and how the result measured up.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpectationResult {
    /// Where it is in the document.
    pub pos: Pos,
    /// Its identifier, if it has one.
    pub id: Option<String>,
    /// What was measured.
    pub measure: String,
    /// On which body.
    pub body: String,
    /// The value expected, in document units.
    pub expected: f64,
    /// The value measured, or `None` if it could not be measured.
    pub actual: Option<f64>,
    /// The largest difference allowed.
    pub allowed: f64,
    /// How far out the measure itself may be, which counts against the
    /// expectation: nothing unless a sum over a freeform face did not
    /// settle.
    pub uncertain: f64,
    /// True if met.
    pub met: bool,
}

/// The result of building a document.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildReport {
    /// The failure that stopped the build, if any.
    pub error: Option<BuildError>,
    /// Every expectation, in document order, if the build got that far.
    pub expectations: Vec<ExpectationResult>,
    /// The model as built.
    pub document: Option<DocumentSnapshot>,
    /// Files exported, by name.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The imports whose files had to be repaired to be read, and what
    /// was moved in each: a part read this way is not quite the file.
    pub healed: Vec<HealedImport>,
}

/// An import whose file was loose and was healed.
#[derive(Debug, Clone, PartialEq)]
pub struct HealedImport {
    /// Where the `import` is written.
    pub pos: Pos,
    /// Its name.
    pub name: String,
    /// What was moved.
    pub healed: mogambo_engine::Healed,
}

impl BuildReport {
    /// True if the document built and every expectation was met.
    pub fn is_ok(&self) -> bool {
        self.error.is_none() && self.expectations.iter().all(|e| e.met)
    }

    /// The report as JSON.
    pub fn to_json(&self) -> Value {
        let pos = |p: Pos| {
            Value::object([
                ("line", Value::from(p.line)),
                ("column", Value::from(p.column)),
            ])
        };
        let mut pairs: Vec<(&str, Value)> = vec![("ok", self.is_ok().into())];
        if let Some(e) = &self.error {
            let mut err = vec![
                ("at", pos(e.pos)),
                ("code", Value::from(e.code.as_str())),
                ("message", Value::from(e.message.as_str())),
            ];
            if let Some(h) = &e.hint {
                err.push(("hint", Value::from(h.as_str())));
            }
            if !e.involved.is_empty() {
                err.push(("involved", Value::from(e.involved.clone())));
            }
            pairs.push(("error", Value::object(err)));
        }
        if !self.healed.is_empty() {
            pairs.push((
                "healed",
                Value::Array(
                    self.healed
                        .iter()
                        .map(|h| {
                            let mut v = h.healed.to_json();
                            v.set("import", Value::from(h.name.as_str()));
                            v.set("at", pos(h.pos));
                            v
                        })
                        .collect(),
                ),
            ));
        }
        pairs.push((
            "expectations",
            Value::Array(
                self.expectations
                    .iter()
                    .map(|x| {
                        let mut p = vec![("at", pos(x.pos))];
                        if let Some(id) = &x.id {
                            p.push(("id", Value::from(id.as_str())));
                        }
                        p.push(("measure", Value::from(x.measure.as_str())));
                        p.push(("body", Value::from(x.body.as_str())));
                        p.push(("expected", Value::from(x.expected)));
                        p.push(("actual", x.actual.map_or(Value::Null, Value::from)));
                        p.push(("allowed", Value::from(x.allowed)));
                        if x.uncertain > 0.0 {
                            p.push(("uncertain", Value::from(x.uncertain)));
                        }
                        p.push(("met", Value::from(x.met)));
                        Value::object(p)
                    })
                    .collect(),
            ),
        ));
        if let Some(d) = &self.document {
            pairs.push(("document", d.to_json()));
        }
        Value::object(pairs)
    }
}

/// Builds a document from its text.
pub fn build(source: &str) -> BuildReport {
    build_exporting(source, &[])
}

/// Builds a document, then runs extra commands on the result, such as
/// exports.
pub fn build_exporting(source: &str, after: &[Command]) -> BuildReport {
    build_then(source, &|_| after.to_vec())
}

/// Builds a document, then runs the commands `after` makes from the
/// identifiers of the bodies built, such as an export of every body. They
/// run only if the build succeeds.
pub fn build_then(source: &str, after: &dyn Fn(&[String]) -> Vec<Command>) -> BuildReport {
    build_in(source, &Files::none(), after)
}

/// Builds a document that may import files, which are read through
/// `files` and so only from the folder it allows; then runs `after` as
/// [`build_then`] does.
pub fn build_in(
    source: &str,
    files: &Files,
    after: &dyn Fn(&[String]) -> Vec<Command>,
) -> BuildReport {
    let mut report = BuildReport {
        error: None,
        expectations: Vec::new(),
        document: None,
        files: BTreeMap::new(),
        healed: Vec::new(),
    };
    let doc = match parse(source) {
        Ok(d) => d,
        Err(e) => {
            report.error = Some(BuildError {
                pos: e.pos,
                code: String::from("syntax"),
                message: e.message,
                hint: None,
                involved: Vec::new(),
            });
            return report;
        }
    };
    let mut b = match Builder::new(&doc, files.clone()) {
        Ok(b) => b,
        Err(e) => {
            report.error = Some(e);
            return report;
        }
    };
    let result = b.run(&doc, after);
    report.document = Some(b.engine.snapshot());
    report.files = b.engine.files().clone();
    report.healed = core::mem::take(&mut b.healed);
    match result {
        Ok(expectations) => report.expectations = expectations,
        Err(e) => report.error = Some(e),
    }
    report
}

/// A dimension: powers of length and of angle. Pure numbers written
/// without a unit are "bare" and take their meaning from their context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dim {
    Bare,
    Known { length: i8, angle: i8 },
}

const NONE: Dim = Dim::Known {
    length: 0,
    angle: 0,
};
const LENGTH: Dim = Dim::Known {
    length: 1,
    angle: 0,
};
const ANGLE: Dim = Dim::Known {
    length: 0,
    angle: 1,
};

fn dim_name(d: Dim) -> String {
    match d {
        Dim::Bare => String::from("a plain number"),
        Dim::Known {
            length: 0,
            angle: 0,
        } => String::from("a plain number"),
        Dim::Known {
            length: 1,
            angle: 0,
        } => String::from("a length"),
        Dim::Known {
            length: 2,
            angle: 0,
        } => String::from("an area"),
        Dim::Known {
            length: 3,
            angle: 0,
        } => String::from("a volume"),
        Dim::Known {
            length: 0,
            angle: 1,
        } => String::from("an angle"),
        Dim::Known { length, angle } => format!("length^{length} angle^{angle}"),
    }
}

/// A value: a number in document units (lengths) or degrees (angles).
#[derive(Debug, Clone, Copy)]
struct Q {
    v: f64,
    dim: Dim,
}

struct Builder {
    engine: Engine,
    /// The sketch each sketch feature swept, for naming its side faces.
    swept: BTreeMap<String, String>,
    /// The feature each mirror, and each pattern of a feature, repeats.
    repeats: BTreeMap<String, String>,
    /// How many places each pattern of a feature has, where it says.
    places: BTreeMap<String, u32>,
    /// One document unit in millimetres.
    unit_mm: f64,
    /// Reference planes, by name.
    planes: BTreeMap<String, PlaneSpec>,
    params: BTreeMap<String, Q>,
    /// Where imported files are read from.
    files: Files,
    /// The imports whose files were healed, as they are read.
    healed: Vec<HealedImport>,
}

fn err(pos: Pos, code: &str, message: impl Into<String>) -> BuildError {
    BuildError {
        pos,
        code: code.to_owned(),
        message: message.into(),
        hint: None,
        involved: Vec::new(),
    }
}

/// A direction in model space: a named axis, or a call with three numbers.
fn direction(this: &Builder, e: &Expr, p: Pos, call: &str) -> R<Option<[f64; 3]>> {
    Ok(match e {
        Expr::Name(n) if n == "x" => Some([1.0, 0.0, 0.0]),
        Expr::Name(n) if n == "y" => Some([0.0, 1.0, 0.0]),
        Expr::Name(n) if n == "z" => Some([0.0, 0.0, 1.0]),
        Expr::Call { name, args } if name == call && args.len() == 3 => Some([
            this.as_dim(&args[0], p, NONE)?,
            this.as_dim(&args[1], p, NONE)?,
            this.as_dim(&args[2], p, NONE)?,
        ]),
        _ => None,
    })
}

/// A plane in model space, as a point on it and its normal: an origin
/// plane, or `plane(x, y, z, nx, ny, nz)`.
fn plane_of(this: &Builder, e: &Expr, p: Pos) -> R<Option<([f64; 3], [f64; 3])>> {
    Ok(match e {
        Expr::Name(n) if n == "xy" => Some(([0.0; 3], [0.0, 0.0, 1.0])),
        Expr::Name(n) if n == "yz" => Some(([0.0; 3], [1.0, 0.0, 0.0])),
        Expr::Name(n) if n == "zx" => Some(([0.0; 3], [0.0, 1.0, 0.0])),
        Expr::Call { name, args: a } if name == "plane" && a.len() == 6 => Some((
            [
                this.length(&a[0], p)?,
                this.length(&a[1], p)?,
                this.length(&a[2], p)?,
            ],
            [
                this.as_dim(&a[3], p, NONE)?,
                this.as_dim(&a[4], p, NONE)?,
                this.as_dim(&a[5], p, NONE)?,
            ],
        )),
        _ => None,
    })
}

/// An axis in model space: a named one through the origin, or
/// `axis(x, y, z, dx, dy, dz)`: a point on it and its direction.
fn axis_line(this: &Builder, e: &Expr, p: Pos) -> R<Option<([f64; 3], [f64; 3])>> {
    Ok(match e {
        Expr::Call { name, args: a } if name == "axis" && a.len() == 6 => Some((
            [
                this.length(&a[0], p)?,
                this.length(&a[1], p)?,
                this.length(&a[2], p)?,
            ],
            [
                this.as_dim(&a[3], p, NONE)?,
                this.as_dim(&a[4], p, NONE)?,
                this.as_dim(&a[5], p, NONE)?,
            ],
        )),
        _ => direction(this, e, p, "")?.map(|d| ([0.0; 3], d)),
    })
}

fn invalid(pos: Pos, message: impl Into<String>) -> BuildError {
    err(pos, "invalid_document", message)
}

type R<T> = Result<T, BuildError>;

impl Builder {
    fn new(doc: &Document, files: Files) -> R<Self> {
        let at = Pos { line: 1, column: 1 };
        if doc.version != 0 {
            return Err(err(
                at,
                "unsupported_version",
                format!(
                    "format version {} is not supported; this engine reads version 0",
                    doc.version
                ),
            ));
        }
        if doc.kernel != 1 {
            return Err(err(
                at,
                "unsupported_version",
                format!(
                    "kernel version {} is not supported; this engine has kernel 1",
                    doc.kernel
                ),
            ));
        }
        let unit = LengthUnit::from_symbol(&doc.units).ok_or_else(|| {
            let mut e = invalid(at, format!("\"{}\" is not a length unit", doc.units));
            e.hint = Some(String::from("use one of um, mm, cm, m, in, ft"));
            e
        })?;
        Ok(Self {
            files,
            healed: Vec::new(),
            engine: Engine::with_unit(unit),
            swept: BTreeMap::new(),
            repeats: BTreeMap::new(),
            places: BTreeMap::new(),
            unit_mm: unit.millimetres(),
            planes: BTreeMap::new(),
            params: BTreeMap::new(),
        })
    }

    fn run(
        &mut self,
        doc: &Document,
        after: &dyn Fn(&[String]) -> Vec<Command>,
    ) -> R<Vec<ExpectationResult>> {
        let mut expects = Vec::new();
        for item in &doc.items {
            match &item.kind {
                ItemKind::Import { name, file, within } => {
                    let text = self
                        .files
                        .read(file)
                        .map_err(|why| err(item.pos, "file", why))?;
                    let command = Command::ImportStep {
                        id: name.clone(),
                        text,
                        within: within
                            .as_ref()
                            .map(|w| self.length(w, item.pos))
                            .transpose()?,
                    };
                    if let Outcome::Imported {
                        healed: Some(healed),
                        ..
                    } = self.exec(&command, item.pos)?
                    {
                        self.healed.push(HealedImport {
                            pos: item.pos,
                            name: name.clone(),
                            healed,
                        });
                    }
                }
                ItemKind::Plane { name, base, offset } => {
                    if matches!(name.as_str(), "xy" | "yz" | "zx") || self.planes.contains_key(name)
                    {
                        return Err(invalid(
                            item.pos,
                            format!("plane `{name}` is defined already"),
                        ));
                    }
                    let base = self.plane_spec(base, item.pos)?;
                    let spec = match offset {
                        Some(d) => PlaneSpec::Offset {
                            base: Box::new(base),
                            distance: self.length(d, item.pos)?,
                        },
                        None => base,
                    };
                    // Checked now, so a mistake is reported on its own line.
                    self.engine
                        .check_plane(&spec)
                        .map_err(|e: CommandError| BuildError {
                            pos: item.pos,
                            code: e.code.as_str().to_owned(),
                            message: e.message,
                            hint: e.hint,
                            involved: e.involved,
                        })?;
                    self.planes.insert(name.clone(), spec);
                }
                ItemKind::Param { name, value } => {
                    if self.params.contains_key(name) {
                        return Err(invalid(
                            item.pos,
                            format!("parameter `{name}` is defined twice"),
                        ));
                    }
                    let q = self.eval(value, item.pos)?;
                    self.params.insert(name.clone(), q);
                }
                ItemKind::Sketch(s) => self.sketch(s, item.pos)?,
                ItemKind::Feature(f) => self.feature(f, item.pos)?,
                ItemKind::Expect(e) => expects.push((e.clone(), item.pos)),
            }
        }
        let mut results = Vec::new();
        for (e, pos) in &expects {
            results.push(self.check(e, *pos)?);
        }
        let bodies: Vec<String> = self.engine.snapshot().bodies.into_keys().collect();
        for c in after(&bodies) {
            self.exec(&c, Pos::default())?;
        }
        Ok(results)
    }

    fn exec(&mut self, c: &Command, pos: Pos) -> R<Outcome> {
        self.engine
            .execute(c)
            .map_err(|e: CommandError| BuildError {
                pos,
                code: e.code.as_str().to_owned(),
                message: e.message,
                hint: e.hint,
                involved: e.involved,
            })
    }

    // Expressions.

    fn eval(&self, e: &Expr, pos: Pos) -> R<Q> {
        match e {
            Expr::Number { text, unit } => {
                let digits: String = text.chars().filter(|&c| c != '_').collect();
                let v: f64 = digits
                    .parse()
                    .map_err(|_| invalid(pos, format!("`{text}` is not a number")))?;
                if !v.is_finite() {
                    return Err(invalid(pos, format!("`{text}` is too large")));
                }
                match unit {
                    None => Ok(Q { v, dim: Dim::Bare }),
                    Some(u) => {
                        let (factor, dim) = self.unit(u);
                        Ok(Q { v: v * factor, dim })
                    }
                }
            }
            Expr::Name(n) => self.params.get(n).copied().ok_or_else(|| {
                let mut e = invalid(pos, format!("no parameter is named `{n}`"));
                e.hint = Some(String::from("define it with `param` before it is used"));
                e
            }),
            Expr::Paren(x) => self.eval(x, pos),
            Expr::Neg(x) => {
                let q = self.eval(x, pos)?;
                Ok(Q {
                    v: -q.v,
                    dim: q.dim,
                })
            }
            Expr::Binary { op, left, right } => {
                let (a, b) = (self.eval(left, pos)?, self.eval(right, pos)?);
                let v = match op {
                    '+' => a.v + b.v,
                    '-' => a.v - b.v,
                    '*' => a.v * b.v,
                    _ => {
                        if b.v == 0.0 {
                            return Err(invalid(pos, "division by zero"));
                        }
                        a.v / b.v
                    }
                };
                let dim = match op {
                    '+' | '-' => match (a.dim, b.dim) {
                        (Dim::Bare, d) | (d, Dim::Bare) => d,
                        (x, y) if x == y => x,
                        (x, y) => {
                            return Err(invalid(
                                pos,
                                format!("cannot add {} and {}", dim_name(x), dim_name(y)),
                            ));
                        }
                    },
                    _ => {
                        let sign = if *op == '*' { 1 } else { -1 };
                        match (a.dim, b.dim) {
                            (Dim::Bare, Dim::Bare) => Dim::Bare,
                            (x, y) => {
                                let (
                                    Dim::Known {
                                        length: la,
                                        angle: aa,
                                    },
                                    Dim::Known {
                                        length: lb,
                                        angle: ab,
                                    },
                                ) = (known(x), known(y))
                                else {
                                    unreachable!("`known` gives a known dimension")
                                };
                                Dim::Known {
                                    length: la + sign * lb,
                                    angle: aa + sign * ab,
                                }
                            }
                        }
                    }
                };
                if !v.is_finite() {
                    return Err(invalid(pos, "the value is too large"));
                }
                Ok(Q { v, dim })
            }
            Expr::Call { name, args } => self.call(name, args, pos),
        }
    }

    /// The factor to document units and the dimension of a unit.
    fn unit(&self, u: &str) -> (f64, Dim) {
        let length = |s: &str| LengthUnit::from_symbol(s).map(|l| l.millimetres() / self.unit_mm);
        if u == "deg" {
            return (1.0, ANGLE);
        }
        if u == "rad" {
            return (180.0 / scalar::PI, ANGLE);
        }
        if let Some(f) = length(u) {
            return (f, LENGTH);
        }
        let (base, power) = u.split_at(u.len() - 1);
        let p: i8 = power.parse().unwrap_or(1);
        let f = length(base).unwrap_or(1.0);
        let mut factor = 1.0;
        for _ in 0..p {
            factor *= f;
        }
        (
            factor,
            Dim::Known {
                length: p,
                angle: 0,
            },
        )
    }

    fn call(&self, name: &str, args: &[Expr], pos: Pos) -> R<Q> {
        let values: Vec<Q> = args.iter().map(|a| self.eval(a, pos)).collect::<R<_>>()?;
        let arity = |n: usize| {
            if values.len() == n {
                Ok(())
            } else {
                Err(invalid(
                    pos,
                    format!("`{name}` takes {n} argument(s), not {}", values.len()),
                ))
            }
        };
        match name {
            "sqrt" => {
                arity(1)?;
                let q = values[0];
                if q.v < 0.0 {
                    return Err(invalid(pos, "square root of a negative value"));
                }
                let dim = match q.dim {
                    Dim::Bare => Dim::Bare,
                    Dim::Known { length, angle } if length % 2 == 0 && angle % 2 == 0 => {
                        Dim::Known {
                            length: length / 2,
                            angle: angle / 2,
                        }
                    }
                    d => return Err(invalid(pos, format!("no square root of {}", dim_name(d)))),
                };
                Ok(Q {
                    v: scalar::sqrt(q.v),
                    dim,
                })
            }
            "abs" => {
                arity(1)?;
                Ok(Q {
                    v: values[0].v.abs(),
                    dim: values[0].dim,
                })
            }
            "min" | "max" => {
                if values.is_empty() {
                    return Err(invalid(
                        pos,
                        format!("`{name}` needs at least one argument"),
                    ));
                }
                let mut dim = Dim::Bare;
                for q in &values {
                    dim = match (dim, q.dim) {
                        (Dim::Bare, d) | (d, Dim::Bare) => d,
                        (x, y) if x == y => x,
                        (x, y) => {
                            return Err(invalid(
                                pos,
                                format!("`{name}` of {} and {}", dim_name(x), dim_name(y)),
                            ));
                        }
                    };
                }
                let pick = values
                    .iter()
                    .map(|q| q.v)
                    .reduce(|a, b| if (name == "min") == (b < a) { b } else { a });
                Ok(Q {
                    v: pick.expect("not empty"),
                    dim,
                })
            }
            "sin" | "cos" => {
                arity(1)?;
                let q = values[0];
                if !matches!(q.dim, Dim::Bare) && q.dim != ANGLE {
                    return Err(invalid(
                        pos,
                        format!("`{name}` takes an angle, not {}", dim_name(q.dim)),
                    ));
                }
                let (s, c) = scalar::sin_cos_deg(q.v);
                Ok(Q {
                    v: if name == "sin" { s } else { c },
                    dim: NONE,
                })
            }
            _ => Err(invalid(
                pos,
                format!("no function is called `{name}`; use sqrt, abs, min, max, sin or cos"),
            )),
        }
    }

    fn length(&self, e: &Expr, pos: Pos) -> R<f64> {
        self.as_dim(e, pos, LENGTH)
    }

    fn angle(&self, e: &Expr, pos: Pos) -> R<f64> {
        self.as_dim(e, pos, ANGLE)
    }

    fn as_dim(&self, e: &Expr, pos: Pos, want: Dim) -> R<f64> {
        let q = self.eval(e, pos)?;
        if q.dim == want || q.dim == Dim::Bare {
            Ok(q.v)
        } else {
            Err(invalid(
                pos,
                format!(
                    "expected {}, but this is {}",
                    dim_name(want),
                    dim_name(q.dim)
                ),
            ))
        }
    }

    // Sketches.

    fn sketch(&mut self, s: &Sketch, pos: Pos) -> R<()> {
        let plane = self.plane_spec(&s.plane, pos)?;
        self.sketch_on(s, plane, pos)
    }

    /// The plane a document names.
    fn plane_spec(&self, plane: &Plane, pos: Pos) -> R<PlaneSpec> {
        Ok(match plane {
            Plane::Named(n) => match n.as_str() {
                "xy" => PlaneSpec::Named(NamedPlane::Xy),
                "yz" => PlaneSpec::Named(NamedPlane::Yz),
                "zx" => PlaneSpec::Named(NamedPlane::Zx),
                _ => self.planes.get(n).cloned().ok_or_else(|| {
                    invalid(
                        pos,
                        format!(
                            "`{n}` is not a plane; use xy, yz, zx, a plane defined above, plane(...) or a flat face"
                        ),
                    )
                })?,
            },
            Plane::Face(e) => PlaneSpec::Face(self.face_ref(e, pos)?),
            Plane::Frame { origin, normal, x } => {
                let three = |b: &Self, v: &[Expr; 3], length: bool| -> R<[f64; 3]> {
                    let mut out = [0.0; 3];
                    for (o, e) in out.iter_mut().zip(v) {
                        *o = if length {
                            b.length(e, pos)?
                        } else {
                            b.as_dim(e, pos, NONE)?
                        };
                    }
                    Ok(out)
                };
                PlaneSpec::Frame {
                    origin: three(self, origin, true)?,
                    normal: three(self, normal, false)?,
                    x_axis: three(self, x, false)?,
                }
            }
        })
    }

    fn sketch_on(&mut self, s: &Sketch, plane: PlaneSpec, pos: Pos) -> R<()> {
        self.exec(
            &Command::SketchCreate {
                id: s.id.clone(),
                plane,
            },
            pos,
        )?;
        let mut entities = Vec::new();
        let mut constraints = Vec::new();
        let mut driven = Vec::new();
        for l in &s.lines {
            let p = l.pos;
            match &l.stmt {
                SketchStmt::Driven { id, kind, refs } => driven.push((id, kind, refs, p)),
                SketchStmt::Point { id, at } => entities.push(EntitySpec::Point {
                    id: id.clone(),
                    at: [self.length(&at[0], p)?, self.length(&at[1], p)?],
                }),
                SketchStmt::Line { id, from, to } => entities.push(EntitySpec::Line {
                    id: id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                }),
                SketchStmt::Circle {
                    id,
                    centre,
                    diameter,
                    size,
                } => {
                    let v = self.length(size, p)?;
                    entities.push(EntitySpec::Circle {
                        id: id.clone(),
                        center: centre.clone(),
                        radius: if *diameter { v / 2.0 } else { v },
                    });
                }
                SketchStmt::Ellipse {
                    id,
                    centre,
                    radii,
                    angle,
                } => entities.push(EntitySpec::Ellipse {
                    id: id.clone(),
                    center: centre.clone(),
                    major: self.length(&radii[0], p)?,
                    minor: self.length(&radii[1], p)?,
                    angle: angle
                        .as_ref()
                        .map(|a| self.angle(a, p))
                        .transpose()?
                        .unwrap_or(0.0),
                }),
                SketchStmt::Spline {
                    id,
                    through,
                    closed,
                    start,
                    end,
                } => entities.push(EntitySpec::Spline {
                    id: id.clone(),
                    through: through.clone(),
                    closed: *closed,
                    start: start.as_ref().map(|a| self.angle(a, p)).transpose()?,
                    end: end.as_ref().map(|a| self.angle(a, p)).transpose()?,
                }),
                SketchStmt::Arc {
                    id,
                    centre,
                    from,
                    to,
                } => entities.push(EntitySpec::Arc {
                    id: id.clone(),
                    center: centre.clone(),
                    from: from.clone(),
                    to: to.clone(),
                }),
                SketchStmt::Constraint {
                    id,
                    kind,
                    refs,
                    at,
                    about,
                    value,
                } => constraints.push(ConstraintSpec {
                    id: id.clone(),
                    kind: self.constraint(kind, refs, at, about, value, p)?,
                }),
            }
        }
        self.exec(
            &Command::SketchAdd {
                sketch: s.id.clone(),
                entities,
                constraints,
            },
            pos,
        )?;
        // Driven dimensions: measured from the sketch as solved, and known
        // by name from here on, as parameters are.
        if !driven.is_empty() {
            let snapshot = self.engine.snapshot();
            let solved = snapshot
                .sketches
                .get(&s.id)
                .ok_or_else(|| invalid(pos, "the sketch was not solved"))?;
            let ends = |line: &str| -> Option<([f64; 2], [f64; 2])> {
                s.lines.iter().find_map(|l| match &l.stmt {
                    SketchStmt::Line { id, from, to } if id == line => {
                        Some((*solved.points.get(from)?, *solved.points.get(to)?))
                    }
                    _ => None,
                })
            };
            for (id, kind, refs, p) in driven {
                if self.params.contains_key(id) {
                    return Err(invalid(p, format!("`{id}` is defined already")));
                }
                let point = |name: &String| solved.points.get(name).copied();
                let refs: Vec<&String> = refs.iter().collect();
                let measured = match (kind.as_str(), &refs[..]) {
                    ("distance", [a, b]) => point(a).zip(point(b)).map(|(a, b)| {
                        (
                            scalar::sqrt(
                                (b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1]),
                            ),
                            LENGTH,
                        )
                    }),
                    ("radius", [c]) => solved.radii.get(*c).map(|&r| (r, LENGTH)),
                    ("diameter", [c]) => solved.radii.get(*c).map(|&r| (2.0 * r, LENGTH)),
                    ("point_line_distance", [a, l]) => {
                        point(a).zip(ends(l)).map(|(a, (p0, p1))| {
                            let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
                            let cross = dx * (a[1] - p0[1]) - dy * (a[0] - p0[0]);
                            (cross.abs() / scalar::sqrt(dx * dx + dy * dy), LENGTH)
                        })
                    }
                    ("angle", [l1, l2]) => ends(l1).zip(ends(l2)).map(|((a0, a1), (b0, b1))| {
                        let (ux, uy) = (a1[0] - a0[0], a1[1] - a0[1]);
                        let (vx, vy) = (b1[0] - b0[0], b1[1] - b0[1]);
                        let angle = scalar::atan2(ux * vy - uy * vx, ux * vx + uy * vy);
                        (angle.abs() * 180.0 / scalar::PI, ANGLE)
                    }),
                    _ => {
                        return Err(invalid(
                            p,
                            "a driven dimension is distance <point> <point>, radius <circle>, diameter <circle>, angle <line> <line> or point_line_distance <point> <line>",
                        ));
                    }
                };
                let (v, dim) = measured.ok_or_else(|| {
                    invalid(
                        p,
                        format!("`{id}` measures something the sketch does not have"),
                    )
                })?;
                self.params.insert(id.clone(), Q { v, dim });
            }
        }
        Ok(())
    }

    fn constraint(
        &self,
        kind: &str,
        refs: &[String],
        at: &Option<[Expr; 2]>,
        about: &Option<String>,
        value: &Option<Expr>,
        pos: Pos,
    ) -> R<ConstraintKind> {
        let want = |n: usize, valued: bool| -> R<()> {
            if refs.len() != n {
                return Err(invalid(
                    pos,
                    format!("`{kind}` takes {n} name(s), not {}", refs.len()),
                ));
            }
            if valued != value.is_some() {
                return Err(invalid(
                    pos,
                    if valued {
                        format!("`{kind}` needs a value: `{kind} ... = value`")
                    } else {
                        format!("`{kind}` takes no value")
                    },
                ));
            }
            Ok(())
        };
        let r = |i: usize| refs[i].clone();
        let len = |b: &Self| b.length(value.as_ref().expect("checked"), pos);
        Ok(match kind {
            "fixed" => {
                want(1, false)?;
                let at = at
                    .as_ref()
                    .ok_or_else(|| invalid(pos, "`fixed` needs `at (x, y)`"))?;
                ConstraintKind::Fixed {
                    point: r(0),
                    at: [self.length(&at[0], pos)?, self.length(&at[1], pos)?],
                }
            }
            "coincident" => {
                want(2, false)?;
                ConstraintKind::Coincident { a: r(0), b: r(1) }
            }
            "horizontal" => {
                want(1, false)?;
                ConstraintKind::Horizontal { line: r(0) }
            }
            "vertical" => {
                want(1, false)?;
                ConstraintKind::Vertical { line: r(0) }
            }
            "parallel" => {
                want(2, false)?;
                ConstraintKind::Parallel { a: r(0), b: r(1) }
            }
            "perpendicular" => {
                want(2, false)?;
                ConstraintKind::Perpendicular { a: r(0), b: r(1) }
            }
            "equal_length" => {
                want(2, false)?;
                ConstraintKind::EqualLength { a: r(0), b: r(1) }
            }
            "equal_radius" => {
                want(2, false)?;
                ConstraintKind::EqualRadius { a: r(0), b: r(1) }
            }
            "point_on_line" => {
                want(2, false)?;
                ConstraintKind::PointOnLine {
                    point: r(0),
                    line: r(1),
                }
            }
            "point_on_circle" => {
                want(2, false)?;
                ConstraintKind::PointOnCircle {
                    point: r(0),
                    curve: r(1),
                }
            }
            "midpoint" => {
                want(2, false)?;
                ConstraintKind::Midpoint {
                    point: r(0),
                    line: r(1),
                }
            }
            "symmetric" => {
                want(2, false)?;
                let about = about
                    .clone()
                    .ok_or_else(|| invalid(pos, "`symmetric` needs `about line`"))?;
                ConstraintKind::Symmetric {
                    a: r(0),
                    b: r(1),
                    about,
                }
            }
            "tangent" => {
                want(2, false)?;
                ConstraintKind::Tangent {
                    line: r(0),
                    curve: r(1),
                }
            }
            "distance" => {
                want(2, true)?;
                ConstraintKind::Distance {
                    a: r(0),
                    b: r(1),
                    value: len(self)?,
                }
            }
            "point_line_distance" => {
                want(2, true)?;
                ConstraintKind::PointLineDistance {
                    point: r(0),
                    line: r(1),
                    value: len(self)?,
                }
            }
            "radius" => {
                want(1, true)?;
                ConstraintKind::Radius {
                    curve: r(0),
                    value: len(self)?,
                }
            }
            "diameter" => {
                want(1, true)?;
                ConstraintKind::Diameter {
                    curve: r(0),
                    value: len(self)?,
                }
            }
            "angle" => {
                want(2, true)?;
                ConstraintKind::Angle {
                    a: r(0),
                    b: r(1),
                    degrees: self.angle(value.as_ref().expect("checked"), pos)?,
                }
            }
            _ => {
                return Err(invalid(
                    pos,
                    format!("`{kind}` is not a constraint or a sketch entity"),
                ));
            }
        })
    }

    // Features.

    fn feature(&mut self, f: &Feature, pos: Pos) -> R<()> {
        let mut args: BTreeMap<&str, (&Expr, Pos)> = BTreeMap::new();
        for a in &f.args {
            if args.insert(a.name.as_str(), (&a.value, a.pos)).is_some() {
                return Err(invalid(
                    a.pos,
                    format!("argument `{}` is given twice", a.name),
                ));
            }
        }
        let allowed: &[&str] = match f.op.as_str() {
            "extrude" => &[
                "sketch",
                "distance",
                "extent",
                "up_to",
                "draft",
                "operation",
                "body",
            ],
            "pattern" => &[
                "feature", "body", "count", "along", "spacing", "around", "angle", "at", "from",
            ],
            "mirror" => &["feature", "across"],
            "shell" => &["feature", "body", "thickness", "open"],
            "combine" => &["body", "with", "operation", "keep"],
            "move" => &["body", "along", "distance", "around", "angle"],
            "copy" => &["body"],
            "split" => &["body", "at"],
            "push" => &["face", "distance"],
            "delete" => &["face"],
            "hole" => &[
                "sketch",
                "body",
                "diameter",
                "size",
                "fit",
                "depth",
                "counterbore_diameter",
                "counterbore_depth",
                "countersink_diameter",
                "countersink_angle",
            ],
            "sweep" => &["sketch", "path", "operation", "body"],
            "loft" => &["sketch", "through", "to", "guides", "operation", "body"],
            "fillet" => &["body", "edges", "radius"],
            "chamfer" => &["body", "edges", "distance"],
            _ => &["sketch", "axis", "angle", "operation", "body"],
        };
        for a in &f.args {
            if !allowed.contains(&a.name.as_str()) {
                return Err(invalid(
                    a.pos,
                    format!(
                        "`{}` has no argument `{}`; it takes {}",
                        f.op,
                        a.name,
                        allowed.join(", ")
                    ),
                ));
            }
        }
        let word = |name: &str| -> R<Option<(String, Pos)>> {
            match args.get(name) {
                None => Ok(None),
                Some((Expr::Name(n), p)) => Ok(Some((n.clone(), *p))),
                Some((_, p)) => Err(invalid(*p, format!("`{name}` must be a name"))),
            }
        };
        if f.op == "delete" {
            let (face, fp) = args
                .get("face")
                .copied()
                .ok_or_else(|| invalid(pos, "`delete` needs `face = ...`"))?;
            let command = Command::FaceDelete {
                id: f.id.clone(),
                face: self.face_ref(face, fp)?,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "push" {
            let (face, fp) = args
                .get("face")
                .copied()
                .ok_or_else(|| invalid(pos, "`push` needs `face = ...`"))?;
            let (d, dp) = args
                .get("distance")
                .copied()
                .ok_or_else(|| invalid(pos, "`push` needs `distance = ...`"))?;
            let command = Command::FacePush {
                id: f.id.clone(),
                face: self.face_ref(face, fp)?,
                distance: self.length(d, dp)?,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "split" {
            let (body, _) =
                word("body")?.ok_or_else(|| invalid(pos, "`split` needs `body = ...`"))?;
            let (at, ap) = args
                .get("at")
                .copied()
                .ok_or_else(|| invalid(pos, "`split` needs `at = ...`"))?;
            let (origin, normal) = plane_of(self, at, ap)?
                .ok_or_else(|| invalid(ap, "`at` is xy, yz, zx or plane(x, y, z, nx, ny, nz)"))?;
            let command = Command::BodySplit {
                id: f.id.clone(),
                body,
                origin,
                normal,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "copy" {
            let (body, _) =
                word("body")?.ok_or_else(|| invalid(pos, "`copy` needs `body = ...`"))?;
            let command = Command::BodyCopy {
                id: f.id.clone(),
                body,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "move" {
            let (body, _) =
                word("body")?.ok_or_else(|| invalid(pos, "`move` needs `body = ...`"))?;
            let transform = match (args.get("along"), args.get("around")) {
                (Some(&(e, p)), None) => {
                    let d = direction(self, e, p, "vector")?
                        .ok_or_else(|| invalid(p, "`along` is x, y, z or vector(dx, dy, dz)"))?;
                    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    if n == 0.0 || !n.is_finite() {
                        return Err(invalid(p, "`along` has no direction"));
                    }
                    let (l, lp) = args.get("distance").copied().ok_or_else(|| {
                        invalid(pos, "a move `along` a direction needs `distance = ...`")
                    })?;
                    let l = self.length(l, lp)?;
                    TransformSpec::Translate {
                        by: [d[0] / n * l, d[1] / n * l, d[2] / n * l],
                    }
                }
                (None, Some(&(e, p))) => {
                    let (about, axis) = axis_line(self, e, p)?.ok_or_else(|| {
                        invalid(p, "`around` is x, y, z or axis(x, y, z, dx, dy, dz)")
                    })?;
                    let (a, ap) = args.get("angle").copied().ok_or_else(|| {
                        invalid(pos, "a move `around` an axis needs `angle = ...`")
                    })?;
                    TransformSpec::Rotate {
                        axis,
                        angle_deg: self.angle(a, ap)?,
                        about,
                    }
                }
                _ => {
                    return Err(invalid(
                        pos,
                        "a move goes `along` a direction or `around` an axis, one of the two",
                    ));
                }
            };
            let command = Command::BodyMove {
                id: f.id.clone(),
                body,
                transform,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "combine" {
            let (body, _) =
                word("body")?.ok_or_else(|| invalid(pos, "`combine` needs `body = ...`"))?;
            let (with, _) =
                word("with")?.ok_or_else(|| invalid(pos, "`combine` needs `with = ...`"))?;
            let operation = match word("operation")? {
                Some((w, p)) => match w.as_str() {
                    "join" => Operation::Join,
                    "cut" => Operation::Cut,
                    "intersect" => Operation::Intersect,
                    _ => return Err(invalid(p, "`operation` is join, cut or intersect")),
                },
                None => {
                    return Err(invalid(
                        pos,
                        "`combine` needs `operation = ...`: join, cut or intersect",
                    ));
                }
            };
            let keep = match word("keep")? {
                None => false,
                Some((w, p)) => match w.as_str() {
                    "yes" => true,
                    "no" => false,
                    _ => return Err(invalid(p, "`keep` is yes or no")),
                },
            };
            let command = Command::BodyCombine {
                id: f.id.clone(),
                body,
                with,
                operation,
                keep,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "pattern" {
            let command = self.pattern(f, pos, &args)?;
            self.exec(&command, pos)?;
            if let Some((Expr::Name(source), _)) = args.get("feature") {
                self.repeats.insert(f.id.clone(), source.clone());
                if let Command::FeaturePattern { count, .. }
                | Command::FeaturePatternAlong { count, .. } = &command
                {
                    self.places.insert(f.id.clone(), *count);
                }
            }
            return Ok(());
        }
        if f.op == "hole" {
            let name = |key: &str| -> R<Option<String>> {
                match args.get(key) {
                    None => Ok(None),
                    Some((Expr::Name(n), _)) => Ok(Some(n.clone())),
                    Some((_, p)) => Err(invalid(*p, format!("`{key}` must be a name"))),
                }
            };
            let sketch =
                name("sketch")?.ok_or_else(|| invalid(pos, "`hole` needs `sketch = ...`"))?;
            let body = name("body")?.ok_or_else(|| invalid(pos, "`hole` needs `body = ...`"))?;
            let length = |key: &str| -> R<Option<f64>> {
                args.get(key).map(|(e, p)| self.length(e, *p)).transpose()
            };
            // A diameter, or a metric size: clearance or tapped.
            let diameter = match (length("diameter")?, name("size")?) {
                (Some(d), None) => d,
                (None, Some(size)) => {
                    let (_, tap, clear) = mogambo_engine::METRIC_HOLES
                        .iter()
                        .find(|(n, _, _)| *n == size)
                        .ok_or_else(|| invalid(pos, format!("no metric size is called {size}")))?;
                    let millimetres = match name("fit")?.as_deref() {
                        None | Some("clearance") => *clear,
                        Some("tapped") => *tap,
                        Some(_) => return Err(invalid(pos, "`fit` is clearance or tapped")),
                    };
                    // The table is in millimetres; the document may not be.
                    millimetres / self.unit_mm
                }
                _ => {
                    return Err(invalid(
                        pos,
                        "a hole takes `diameter` or `size`, one of them",
                    ));
                }
            };
            let both = |a: &str, b: &str, angle: bool| -> R<Option<(f64, f64)>> {
                match (length(a)?, args.get(b)) {
                    (None, None) => Ok(None),
                    (Some(x), Some((e, p))) => {
                        let y = if angle {
                            self.angle(e, *p)?
                        } else {
                            self.length(e, *p)?
                        };
                        Ok(Some((x, y)))
                    }
                    _ => Err(invalid(pos, format!("give `{a}` and `{b}` together"))),
                }
            };
            let command = Command::FeatureHole {
                id: f.id.clone(),
                sketch,
                spec: HoleSpec {
                    diameter,
                    depth: length("depth")?,
                    counterbore: both("counterbore_diameter", "counterbore_depth", false)?,
                    countersink: both("countersink_diameter", "countersink_angle", true)?,
                },
                body,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "shell" && args.contains_key("body") {
            if let Some((_, p)) = args.get("feature") {
                return Err(invalid(*p, "a shell takes `feature` or `body`, not both"));
            }
            let (body, _) = word("body")?.expect("checked above");
            let (t, tp) = args
                .get("thickness")
                .copied()
                .ok_or_else(|| invalid(pos, "`shell` needs `thickness = ...`"))?;
            // None, one face, or all(<face>, <face>, ...).
            let open = match args.get("open") {
                None => Vec::new(),
                Some((Expr::Name(n), _)) if n == "none" => Vec::new(),
                Some((Expr::Call { name, args: a }, p)) if name == "all" => {
                    a.iter().map(|e| self.face_ref(e, *p)).collect::<R<_>>()?
                }
                Some((e, p)) => vec![self.face_ref(e, *p)?],
            };
            let command = Command::BodyShell {
                id: f.id.clone(),
                body,
                thickness: self.length(t, tp)?,
                open,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "shell" {
            let feature = match args.get("feature") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`feature` must be a name")),
                None => return Err(invalid(pos, "`shell` needs `feature = ...`")),
            };
            let (t, tp) = args
                .get("thickness")
                .copied()
                .ok_or_else(|| invalid(pos, "`shell` needs `thickness = ...`"))?;
            let open = match args.get("open") {
                None => String::from("end"),
                // end, start or none for an extrusion; for a revolution, the
                // profile curve whose face goes, or none.
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => {
                    return Err(invalid(
                        *p,
                        "`open` is end, start or none, or a revolved profile's curve",
                    ));
                }
            };
            let command = Command::FeatureShell {
                id: f.id.clone(),
                feature,
                thickness: self.length(t, tp)?,
                open,
            };
            self.exec(&command, pos)?;
            return Ok(());
        }
        if f.op == "mirror" {
            let feature = match args.get("feature") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`feature` must be a name")),
                None => return Err(invalid(pos, "`mirror` needs `feature = ...`")),
            };
            let (across, ap) = args
                .get("across")
                .copied()
                .ok_or_else(|| invalid(pos, "`mirror` needs `across = ...`"))?;
            let (origin, normal) = plane_of(self, across, ap)?.ok_or_else(|| {
                invalid(ap, "`across` is xy, yz, zx or plane(x, y, z, nx, ny, nz)")
            })?;
            let command = Command::FeatureMirror {
                id: f.id.clone(),
                feature: feature.clone(),
                origin,
                normal,
            };
            self.exec(&command, pos)?;
            self.repeats.insert(f.id.clone(), feature);
            return Ok(());
        }
        if f.op == "fillet" || f.op == "chamfer" {
            let command = self.blend(f, pos, &args)?;
            self.exec(&command, pos)?;
            return Ok(());
        }
        let required = |name: &str| -> R<(&Expr, Pos)> {
            args.get(name)
                .copied()
                .ok_or_else(|| invalid(pos, format!("`{}` needs `{name} = ...`", f.op)))
        };
        let (sketch, _) = word("sketch")?
            .ok_or_else(|| invalid(pos, format!("`{}` needs `sketch = ...`", f.op)))?;
        let operation = match word("operation")? {
            None => Operation::New,
            Some((w, p)) => match w.as_str() {
                "new" => Operation::New,
                "join" => Operation::Join,
                "cut" => Operation::Cut,
                "intersect" => Operation::Intersect,
                _ => return Err(invalid(p, "`operation` is new, join, cut or intersect")),
            },
        };
        let body = word("body")?.map(|(b, _)| b);
        let command = if f.op == "sweep" {
            let path = match args.get("path") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`path` must be a sketch's name")),
                None => return Err(invalid(pos, "`sweep` needs `path = ...`")),
            };
            Command::FeatureSweep {
                id: f.id.clone(),
                sketch,
                path,
                operation,
                body,
            }
        } else if f.op == "loft" {
            let to = match args.get("to") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`to` must be a sketch's name")),
                None => return Err(invalid(pos, "`loft` needs `to = ...`")),
            };
            // One sketch's name, or several as all(a, b, ...).
            let sketches = |key: &str| -> R<Vec<String>> {
                match args.get(key) {
                    None => Ok(Vec::new()),
                    Some((Expr::Name(n), _)) => Ok(vec![n.clone()]),
                    Some((Expr::Call { name, args }, p)) if name == "all" && !args.is_empty() => {
                        args.iter()
                            .map(|a| match a {
                                Expr::Name(n) => Ok(n.clone()),
                                _ => Err(invalid(*p, format!("`{key}` lists sketches' names"))),
                            })
                            .collect()
                    }
                    Some((_, p)) => Err(invalid(
                        *p,
                        format!("`{key}` is a sketch's name, or all(<sketch>, ...) for several"),
                    )),
                }
            };
            let through = sketches("through")?;
            let guides = sketches("guides")?;
            Command::FeatureLoft {
                id: f.id.clone(),
                sketch,
                to,
                through,
                guides,
                operation,
                body,
            }
        } else if f.op == "extrude" {
            let extent = match (args.get("extent"), args.get("up_to")) {
                (None, None) => Extent::Blind,
                (Some((Expr::Name(n), _)), None) if n == "mid_plane" => Extent::MidPlane,
                (Some((Expr::Name(n), _)), None) if n == "through_all" => Extent::ThroughAll,
                (None, Some((face, p))) => Extent::UpTo(self.face_ref(face, *p)?),
                (Some((_, p)), None) => {
                    return Err(invalid(*p, "`extent` is mid_plane or through_all"));
                }
                (Some((_, p)), Some(_)) => {
                    return Err(invalid(*p, "give `extent` or `up_to`, not both"));
                }
            };
            // Through all and up to a face need only a direction.
            let distance = match args.get("distance") {
                Some((d, p)) => self.length(d, *p)?,
                None if matches!(extent, Extent::ThroughAll | Extent::UpTo(_)) => 1.0,
                None => return Err(invalid(pos, "`extrude` needs `distance = ...`")),
            };
            let draft = match args.get("draft") {
                Some((a, p)) => self.angle(a, *p)?,
                None => 0.0,
            };
            Command::FeatureExtrude {
                id: f.id.clone(),
                sketch,
                distance,
                extent,
                draft,
                operation,
                body,
            }
        } else {
            let (axis, p) = required("axis")?;
            let axis = match axis {
                Expr::Name(n) if n == "x" => AxisSpec::Named(NamedAxis::X),
                Expr::Name(n) if n == "y" => AxisSpec::Named(NamedAxis::Y),
                Expr::Call { name, args: a } if name == "line" && a.len() == 4 => AxisSpec::Line {
                    origin: [self.length(&a[0], p)?, self.length(&a[1], p)?],
                    direction: [self.as_dim(&a[2], p, NONE)?, self.as_dim(&a[3], p, NONE)?],
                },
                _ => return Err(invalid(p, "`axis` is x, y, or line(x, y, dx, dy)")),
            };
            let angle = match args.get("angle") {
                Some((e, p)) => self.angle(e, *p)?,
                None => 360.0,
            };
            Command::FeatureRevolve {
                id: f.id.clone(),
                sketch,
                axis,
                angle,
                operation,
                body,
            }
        };
        self.exec(&command, pos)?;
        if let Command::FeatureExtrude { id, sketch, .. }
        | Command::FeatureRevolve { id, sketch, .. } = &command
        {
            self.swept.insert(id.clone(), sketch.clone());
        }
        Ok(())
    }

    /// A fillet's or chamfer's command from its arguments.
    fn blend(&self, f: &Feature, pos: Pos, args: &BTreeMap<&str, (&Expr, Pos)>) -> R<Command> {
        let body = match args.get("body") {
            Some((Expr::Name(n), _)) => n.clone(),
            Some((_, p)) => return Err(invalid(*p, "`body` must be a name")),
            None => return Err(invalid(pos, format!("`{}` needs `body = ...`", f.op))),
        };
        let (edges, ep) = args
            .get("edges")
            .copied()
            .ok_or_else(|| invalid(pos, format!("`{}` needs `edges = ...`", f.op)))?;
        let mut queries = Vec::new();
        self.edge_query(edges, ep, &mut queries)?;
        let size_name = if f.op == "fillet" {
            "radius"
        } else {
            "distance"
        };
        let (size, sp) = args
            .get(size_name)
            .copied()
            .ok_or_else(|| invalid(pos, format!("`{}` needs `{size_name} = ...`", f.op)))?;
        let size = self.length(size, sp)?;
        Ok(Command::FeatureBlend {
            id: f.id.clone(),
            body,
            edges: queries,
            blend: if f.op == "fillet" {
                BlendSpec::Fillet(size)
            } else {
                BlendSpec::Chamfer(size)
            },
        })
    }

    /// Edge queries: `edge(face, face)`, `edges(face)` or
    /// `all(query, ...)`.
    fn edge_query(&self, e: &Expr, p: Pos, out: &mut Vec<EdgeQuery>) -> R<()> {
        let shape =
            "an edge selection is edge(<face>, <face>), edges(<face>) or all(<selection>, ...)";
        let Expr::Call { name, args } = e else {
            return Err(invalid(p, shape));
        };
        match (name.as_str(), args.len()) {
            ("edge", 2) => out.push(EdgeQuery::Between(
                self.face_ref(&args[0], p)?,
                self.face_ref(&args[1], p)?,
            )),
            ("edges", 1) => out.push(EdgeQuery::Of(self.face_ref(&args[0], p)?)),
            ("all", n) if n > 0 => {
                for a in args {
                    self.edge_query(a, p, out)?;
                }
            }
            _ => return Err(invalid(p, shape)),
        }
        Ok(())
    }

    /// A face by where it came from: `end(f)` and `start(f)` are the caps
    /// of feature `f`, `side(f, c)` the face it swept from sketch curve `c`.
    fn face_ref(&self, e: &Expr, p: Pos) -> R<String> {
        let shape = "a face is end(<feature>), start(<feature>), side(<feature>, <sketch curve>), merged(<face>, <face>, ...), of(<copy>, <face>), of(<pattern>, <place>, <face>), rest(<split>), face(<import>, <number>), at(<body>, <x>, <y>, <z>) or near(<body>, <x>, <y>, <z>, <kind>, <radius>)";
        let Expr::Call { name, args } = e else {
            return Err(invalid(p, shape));
        };
        // A face that features merged into one, by the faces it was.
        if name == "merged" && args.len() >= 2 {
            let parts: Vec<String> = args.iter().map(|a| self.face_ref(a, p)).collect::<R<_>>()?;
            return Ok(format!("merge({})", parts.join("; ")));
        }
        // A face by a point that lies on it: found now, on the body as it
        // stands, and held from here on by the name it has.
        if name == "at" && args.len() == 4 {
            let Expr::Name(body) = &args[0] else {
                return Err(invalid(p, shape));
            };
            let at = [
                self.length(&args[1], p)?,
                self.length(&args[2], p)?,
                self.length(&args[3], p)?,
            ];
            return self.engine.face_at(body, at).map_err(|e| BuildError {
                pos: p,
                code: e.code.as_str().to_owned(),
                message: e.message,
                hint: e.hint,
                involved: e.involved,
            });
        }
        // A face by its kind, and its size if given, and a point it is
        // the nearest such face to: found now, as `at` is.
        if name == "near" && (args.len() == 5 || args.len() == 6) {
            let (Expr::Name(body), Expr::Name(kind)) = (&args[0], &args[4]) else {
                return Err(invalid(p, shape));
            };
            let at = [
                self.length(&args[1], p)?,
                self.length(&args[2], p)?,
                self.length(&args[3], p)?,
            ];
            let size = args.get(5).map(|e| self.length(e, p)).transpose()?;
            return self
                .engine
                .face_near(body, at, kind, size)
                .map_err(|e| BuildError {
                    pos: p,
                    code: e.code.as_str().to_owned(),
                    message: e.message,
                    hint: e.hint,
                    involved: e.involved,
                });
        }
        // A copy's face, by the original's it is a copy of.
        if name == "of" && args.len() == 2 {
            let Expr::Name(copy) = &args[0] else {
                return Err(invalid(p, shape));
            };
            let face = self.face_ref(&args[1], p)?;
            // A mirror's faces are those of the feature it repeats, made
            // by the mirror.
            if let Some(source) = self.repeats.get(copy) {
                return self.repeated(copy, source, &face, p);
            }
            return Ok(format!("{copy}[1]{{{face}}}"));
        }
        // A face of one place of a pattern of a body: the place counted
        // from 1, the original's.
        if name == "of" && args.len() == 3 {
            let Expr::Name(pattern) = &args[0] else {
                return Err(invalid(p, shape));
            };
            let place = self.as_dim(&args[1], p, NONE)?;
            if place.fract() != 0.0 || !(1.0..=1000.0).contains(&place) {
                return Err(invalid(p, "a pattern's places are counted from 1"));
            }
            let face = self.face_ref(&args[2], p)?;
            // The first place is the original, whose faces keep their names.
            if place == 1.0 {
                return Ok(face);
            }
            // A pattern of a feature makes each further place as a feature
            // of its own, numbered from 1.
            if let Some(source) = self.repeats.get(pattern) {
                if let Some(&count) = self.places.get(pattern)
                    && place > f64::from(count)
                {
                    return Err(invalid(
                        p,
                        format!("`{pattern}` has {count} places, and no place {place}"),
                    ));
                }
                return self.repeated(&format!("{pattern}.{}", place - 1.0), source, &face, p);
            }
            return Ok(format!("{pattern}[{place}]{{{face}}}"));
        }
        let feature = match args.first() {
            Some(Expr::Name(n)) => n.clone(),
            _ => return Err(invalid(p, shape)),
        };
        match (name.as_str(), args.len()) {
            ("end", 1) => Ok(format!("{feature}:cap.end")),
            ("start", 1) => Ok(format!("{feature}:cap.start")),
            // A face of an imported solid, by its place in the file.
            ("face", 2) => {
                let n = self.as_dim(&args[1], p, NONE)?;
                if n.fract() != 0.0 || n < 1.0 {
                    return Err(invalid(p, "an imported solid's faces are counted from 1"));
                }
                Ok(format!("{feature}:face{n}"))
            }
            // Where a split cut the body that stayed; `start` is where it
            // cut the body it made.
            ("rest", 1) => Ok(format!("{feature}.rest:cap.start")),
            ("side", 2) => {
                let Expr::Name(curve) = &args[1] else {
                    return Err(invalid(p, shape));
                };
                let sketch = self.swept.get(&feature).ok_or_else(|| {
                    invalid(
                        p,
                        format!("`{feature}` is not an extrusion or revolution before this point"),
                    )
                })?;
                Ok(format!("{feature}:side({sketch}:{curve})"))
            }
            _ => Err(invalid(p, shape)),
        }
    }

    /// The face that the copy `copy` of the feature `source` made where
    /// `source` made `face`.
    fn repeated(&self, copy: &str, source: &str, face: &str, p: Pos) -> R<String> {
        match face
            .strip_prefix(source)
            .and_then(|rest| rest.strip_prefix(':'))
        {
            Some(rest) => Ok(format!("{copy}:{rest}")),
            None => Err(invalid(
                p,
                format!("that is not a face `{source}` made, which is the feature repeated here"),
            )),
        }
    }

    /// A pattern's command from its arguments.
    fn pattern(&self, f: &Feature, pos: Pos, args: &BTreeMap<&str, (&Expr, Pos)>) -> R<Command> {
        // A feature is repeated, or a whole body.
        let whole = match (args.get("feature"), args.get("body")) {
            (Some(_), Some((_, p))) => {
                return Err(invalid(
                    *p,
                    "a pattern repeats a `feature` or a `body`, not both",
                ));
            }
            (None, Some((Expr::Name(n), _))) => Some(n.clone()),
            (None, Some((_, p))) => return Err(invalid(*p, "`body` must be a name")),
            _ => None,
        };
        let feature = match (&whole, args.get("feature")) {
            (Some(body), _) => body.clone(),
            (None, Some((Expr::Name(n), _))) => n.clone(),
            (None, Some((_, p))) => return Err(invalid(*p, "`feature` must be a name")),
            (None, None) => {
                return Err(invalid(
                    pos,
                    "`pattern` needs `feature = ...` or `body = ...`",
                ));
            }
        };
        if let (Some(_), Some((_, p))) = (&whole, args.get("at")) {
            return Err(invalid(
                *p,
                "a body is patterned `along` or `around`, not `at` a sketch",
            ));
        }
        // Along a path drawn in a sketch: `along` names the sketch.
        let path = match args.get("along") {
            Some((Expr::Name(n), _)) if !matches!(n.as_str(), "x" | "y" | "z") => Some(n.clone()),
            _ => None,
        };
        if let Some(path) = path {
            if whole.is_some() {
                return Err(invalid(
                    pos,
                    "a body is patterned along a direction, not along a path",
                ));
            }
            let from = match args.get("from") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`from` must be a point's name")),
                None => {
                    return Err(invalid(
                        pos,
                        "a pattern along a path needs `from = ...`, the end of the path where the original stands",
                    ));
                }
            };
            let (count_expr, count_pos) = args
                .get("count")
                .copied()
                .ok_or_else(|| invalid(pos, "`pattern` needs `count = ...`"))?;
            let count = self.as_dim(count_expr, count_pos, NONE)?;
            if count.fract() != 0.0 || !(2.0..=1000.0).contains(&count) {
                return Err(invalid(
                    count_pos,
                    "`count` is a whole number from 2 to 1000",
                ));
            }
            let spacing = match args.get("spacing") {
                Some(&(e, p)) => Some(self.length(e, p)?),
                None => None,
            };
            return Ok(Command::FeaturePatternAlong {
                id: f.id.clone(),
                feature,
                path,
                from,
                count: count as u32,
                spacing,
            });
        }
        // At the points of a sketch, from the one where the original is.
        if let Some((at, ap)) = args.get("at") {
            let Expr::Name(sketch) = at else {
                return Err(invalid(*ap, "`at` must be a sketch's name"));
            };
            let from = match args.get("from") {
                Some((Expr::Name(n), _)) => n.clone(),
                Some((_, p)) => return Err(invalid(*p, "`from` must be a point's name")),
                None => {
                    return Err(invalid(
                        pos,
                        "a pattern `at` a sketch needs `from = ...`, the point where the original stands",
                    ));
                }
            };
            for other in ["count", "along", "spacing", "around", "angle"] {
                if let Some((_, p)) = args.get(other) {
                    return Err(invalid(
                        *p,
                        format!("`{other}` does not go with a pattern `at` a sketch"),
                    ));
                }
            }
            return Ok(Command::FeaturePatternAt {
                id: f.id.clone(),
                feature,
                sketch: sketch.clone(),
                from,
            });
        }
        let (count_expr, count_pos) = args
            .get("count")
            .copied()
            .ok_or_else(|| invalid(pos, "`pattern` needs `count = ...`"))?;
        let count = self.as_dim(count_expr, count_pos, NONE)?;
        if count.fract() != 0.0 || !(2.0..=1000.0).contains(&count) {
            return Err(invalid(
                count_pos,
                "`count` is a whole number from 2 to 1000",
            ));
        }
        let layout = match (args.get("along"), args.get("around")) {
            (Some(&(e, p)), None) => {
                let direction = direction(self, e, p, "vector")?
                    .ok_or_else(|| invalid(p, "`along` is x, y, z or vector(dx, dy, dz)"))?;
                let (s, sp) = args.get("spacing").copied().ok_or_else(|| {
                    invalid(pos, "a pattern `along` a direction needs `spacing = ...`")
                })?;
                if args.contains_key("angle") {
                    return Err(invalid(
                        pos,
                        "`angle` belongs to a pattern `around` an axis",
                    ));
                }
                PatternLayout::Linear {
                    direction,
                    spacing: self.length(s, sp)?,
                }
            }
            (None, Some(&(e, p))) => {
                let (origin, axis) = match e {
                    Expr::Call { name, args: a } if name == "axis" && a.len() == 6 => (
                        [
                            self.length(&a[0], p)?,
                            self.length(&a[1], p)?,
                            self.length(&a[2], p)?,
                        ],
                        [
                            self.as_dim(&a[3], p, NONE)?,
                            self.as_dim(&a[4], p, NONE)?,
                            self.as_dim(&a[5], p, NONE)?,
                        ],
                    ),
                    _ => (
                        [0.0; 3],
                        direction(self, e, p, "")?.ok_or_else(|| {
                            invalid(p, "`around` is x, y, z or axis(x, y, z, dx, dy, dz)")
                        })?,
                    ),
                };
                if args.contains_key("spacing") {
                    return Err(invalid(
                        pos,
                        "`spacing` belongs to a pattern `along` a direction",
                    ));
                }
                let angle = match args.get("angle") {
                    Some(&(e, p)) => self.angle(e, p)?,
                    None => 360.0,
                };
                PatternLayout::Circular {
                    origin,
                    axis,
                    angle,
                }
            }
            _ => {
                return Err(invalid(
                    pos,
                    "a pattern goes `along` a direction or `around` an axis, one of the two",
                ));
            }
        };
        Ok(if whole.is_some() {
            Command::BodyPattern {
                id: f.id.clone(),
                body: feature,
                count: count as u32,
                layout,
            }
        } else {
            Command::FeaturePattern {
                id: f.id.clone(),
                feature,
                count: count as u32,
                layout,
            }
        })
    }

    // Expectations.

    fn check(&mut self, e: &Expect, pos: Pos) -> R<ExpectationResult> {
        let (want_dim, relative_default) = match e.measure.as_str() {
            "volume" => (
                Dim::Known {
                    length: 3,
                    angle: 0,
                },
                1e-9,
            ),
            "area" => (
                Dim::Known {
                    length: 2,
                    angle: 0,
                },
                1e-9,
            ),
            "faces" => (NONE, 0.0),
            // Clear means zero, which a relative allowance cannot give
            // room: a cubic resolution is allowed instead, below.
            "interference" => (
                Dim::Known {
                    length: 3,
                    angle: 0,
                },
                0.0,
            ),
            other => {
                return Err(invalid(
                    pos,
                    format!("cannot expect `{other}`; use volume, area, faces or interference"),
                ));
            }
        };
        if (e.measure == "interference") != e.other.is_some() {
            return Err(invalid(
                pos,
                "interference takes two bodies, interference(a, b); the other measures take one",
            ));
        }
        let expected = self.as_dim(&e.value, pos, want_dim)?;
        let allowed = match &e.within {
            None => relative_default * expected.abs(),
            Some(t) if t.percent => {
                self.as_dim(&t.amount, pos, NONE)?.abs() / 100.0 * expected.abs()
            }
            Some(t) => self.as_dim(&t.amount, pos, want_dim)?.abs(),
        };
        let allowed = if e.measure == "interference" && e.within.is_none() {
            1e-6
        } else {
            allowed
        };
        let mut uncertain = 0.0;
        let actual = match e.measure.as_str() {
            "interference" => match self.engine.execute(&Command::MeasureInterference {
                a: e.body.clone(),
                b: e.other.clone().unwrap_or_default(),
            }) {
                Ok(Outcome::Interference { volume }) => Some(volume),
                _ => None,
            },
            "faces" => self
                .engine
                .snapshot()
                .bodies
                .get(&e.body)
                .map(|b| b.faces as f64),
            _ => match self.engine.execute(&Command::MeasureMass {
                body: e.body.clone(),
            }) {
                Ok(Outcome::Mass {
                    volume,
                    area,
                    volume_error,
                    area_error,
                    ..
                }) => {
                    if e.measure == "volume" {
                        uncertain = volume_error;
                        Some(volume)
                    } else {
                        uncertain = area_error;
                        Some(area)
                    }
                }
                _ => None,
            },
        };
        // A measure that may itself be out by more than is allowed proves
        // nothing: what it may be out by counts against the expectation.
        let met = actual.is_some_and(|a| (a - expected).abs() + uncertain <= allowed);
        Ok(ExpectationResult {
            pos,
            id: e.id.clone(),
            measure: e.measure.clone(),
            body: e.body.clone(),
            expected,
            actual,
            allowed,
            uncertain,
            met,
        })
    }
}

fn known(d: Dim) -> Dim {
    match d {
        Dim::Bare => NONE,
        k => k,
    }
}
