//! Reading STEP (ISO 10303-21) files into bodies.
//!
//! Solids are read from `MANIFOLD_SOLID_BREP` and `BREP_WITH_VOIDS`
//! entities whose faces lie on planes, cylinders, cones, spheres and tori
//! and whose edges are lines, circles and ellipses: the analytic geometry
//! most machined parts are made of, and everything Mogambo writes. Edges
//! Mogambo wrote as B-splines, where it traced two surfaces' intersection,
//! are read back as the same traced curves. Other B-spline curves and
//! surfaces are refused, by name, until Mogambo has NURBS.
//!
//! Lengths are converted from the file's unit to the document's. Names
//! Mogambo wrote are kept, so a model survives a round trip with its
//! persistent names; other faces, edges and vertices are named by the
//! import and their position in the file.
//!
//! Every body is checked in full before it is returned, as every body
//! Mogambo makes is.
//!
//! # Healing
//!
//! Files from other systems are often loose: a vertex a thousandth off
//! the edges it ends, an edge not quite on its faces. A body here has one
//! resolution and no looser parts (record 0006), so a loose file is
//! repaired to the resolution as it is read, or refused. The surfaces are
//! taken as the truth. A vertex that is off any face it bounds is moved,
//! as little as will do, to where those faces meet; an edge that is off
//! either of its faces is made again as the curve its two faces meet
//! along. Nothing is moved further than the distance the file is healed
//! within, which is the accuracy the file states for itself unless the
//! caller gives another; what would have to move further is refused, by
//! name, with the distance. What is already within the resolution is left
//! exactly as written.

use std::collections::BTreeMap;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar};
use mogambo_topology::{Body, BodyBuilder, BodyKind, EdgeId, NameId, Sense, VertexId};

/// What reading a file had to repair.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Healing {
    /// Vertices moved to where their faces meet.
    pub vertices: usize,
    /// Edges made again where their two faces meet.
    pub edges: usize,
    /// The furthest anything was moved, in the document's unit.
    pub furthest: f64,
    /// Each thing moved, as the file numbers it (`vertex #3`, `edge
    /// #17`), and how far, in the order they were read.
    pub moved: Vec<(String, f64)>,
}

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportError(pub String);

impl core::fmt::Display for ImportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImportError {}

fn fail<T>(why: impl Into<String>) -> Result<T, ImportError> {
    Err(ImportError(why.into()))
}

// ---- Part 21 -------------------------------------------------------------

/// A parameter of an entity instance.
#[derive(Debug, Clone, PartialEq)]
enum Param {
    Ref(u64),
    Str(String),
    Enum(String),
    Num(f64),
    List(Vec<Param>),
    Typed(String, Vec<Param>),
    Unset,
    Derived,
}

/// An instance: one or more `(keyword, parameters)` records; more than one
/// for a complex instance written `( A(...) B(...) )`.
type Instance = Vec<(String, Vec<Param>)>;

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    /// How many lists deep the parameter being read is.
    depth: usize,
}

/// How deep lists may be nested. STEP files nest them three or four
/// deep; a file that nests them without end must not be followed down.
const MAX_NESTING: usize = 64;

/// How many curves that are only another curve's name may be followed to
/// reach a curve: a surface curve names its curve, and a file may name
/// them round in a ring.
const MAX_HOPS: usize = 8;

impl Lexer<'_> {
    fn skip(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"/*") {
                match self.s[self.i + 2..].windows(2).position(|w| w == b"*/") {
                    Some(k) => self.i += k + 4,
                    None => self.i = self.s.len(),
                }
            } else {
                return;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip();
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> Result<(), ImportError> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            fail(format!("expected `{}` at byte {}", c as char, self.i))
        }
    }

    fn word(&mut self) -> String {
        self.skip();
        let start = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric()
                || self.s[self.i] == b'_'
                || self.s[self.i] == b'-')
        {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).to_ascii_uppercase()
    }

    fn param(&mut self) -> Result<Param, ImportError> {
        match self.peek() {
            Some(b'#') => {
                self.i += 1;
                let w = self.word();
                w.parse()
                    .map(Param::Ref)
                    .or_else(|_| fail(format!("bad reference #{w}")))
            }
            Some(b'\'') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    match self.s.get(self.i) {
                        None => return fail("unterminated string"),
                        Some(b'\'') if self.s.get(self.i + 1) == Some(&b'\'') => {
                            out.push(b'\'');
                            self.i += 2;
                        }
                        Some(b'\'') => {
                            self.i += 1;
                            break;
                        }
                        Some(&c) => {
                            out.push(c);
                            self.i += 1;
                        }
                    }
                }
                Ok(Param::Str(String::from_utf8_lossy(&out).into_owned()))
            }
            Some(b'.') => {
                self.i += 1;
                let w = self.word();
                self.eat(b'.')?;
                Ok(Param::Enum(w))
            }
            Some(b'$') => {
                self.i += 1;
                Ok(Param::Unset)
            }
            Some(b'*') => {
                self.i += 1;
                Ok(Param::Derived)
            }
            Some(b'(') => {
                self.i += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b')') {
                    self.i += 1;
                    return Ok(Param::List(items));
                }
                if self.depth >= MAX_NESTING {
                    return fail(format!(
                        "lists nested more than {MAX_NESTING} deep at byte {}",
                        self.i
                    ));
                }
                self.depth += 1;
                loop {
                    items.push(self.param()?);
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b')') => {
                            self.i += 1;
                            self.depth -= 1;
                            return Ok(Param::List(items));
                        }
                        _ => return fail(format!("expected `,` or `)` at byte {}", self.i)),
                    }
                }
            }
            Some(c) if c == b'-' || c == b'+' || c.is_ascii_digit() => {
                let start = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'0'..=b'9' | b'.' | b'E' | b'e' | b'-' | b'+'
                    )
                {
                    self.i += 1;
                }
                let t = String::from_utf8_lossy(&self.s[start..self.i]).into_owned();
                // STEP allows a trailing point, as in `1.`.
                t.trim_end_matches('.')
                    .parse::<f64>()
                    .or_else(|_| t.replace(".E", ".0E").parse::<f64>())
                    .map(Param::Num)
                    .or_else(|_| fail(format!("bad number {t}")))
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let name = self.word();
                let Param::List(args) = self.param()? else {
                    return fail(format!("{name} needs parameters"));
                };
                Ok(Param::Typed(name, args))
            }
            _ => fail(format!("unexpected character at byte {}", self.i)),
        }
    }

    fn record(&mut self) -> Result<(String, Vec<Param>), ImportError> {
        let name = self.word();
        match self.param()? {
            Param::List(args) => Ok((name, args)),
            _ => fail(format!("{name} needs parameters")),
        }
    }
}

/// The instances of a file's data section, by number.
fn instances(text: &str) -> Result<BTreeMap<u64, Instance>, ImportError> {
    let start = text
        .find("DATA;")
        .ok_or_else(|| ImportError(String::from("no DATA section: is this a STEP file?")))?;
    let mut lx = Lexer {
        s: text.as_bytes(),
        i: start + 5,
        depth: 0,
    };
    let mut out = BTreeMap::new();
    loop {
        match lx.peek() {
            Some(b'#') => {
                lx.i += 1;
                let n: u64 = lx.word().parse().or_else(|_| fail("bad instance number"))?;
                lx.eat(b'=')?;
                let inst = if lx.peek() == Some(b'(') {
                    lx.i += 1;
                    let mut parts = Vec::new();
                    while lx.peek() != Some(b')') {
                        parts.push(lx.record()?);
                        if lx.peek().is_none() {
                            return fail("unterminated complex instance");
                        }
                    }
                    lx.i += 1;
                    parts
                } else {
                    vec![lx.record()?]
                };
                lx.eat(b';')?;
                out.insert(n, inst);
            }
            _ => return Ok(out),
        }
    }
}

// ---- Reading entities ----------------------------------------------------

struct Reader {
    data: BTreeMap<u64, Instance>,
    tol: Tolerance,
    /// Model units per file unit of length.
    scale: f64,
    /// Radians per file unit of plane angle.
    radians: f64,
    /// How far a loose vertex or edge may be moved to repair it.
    within: f64,
}

impl Reader {
    fn get(&self, r: &Param) -> Result<(&str, &[Param]), ImportError> {
        let Param::Ref(n) = r else {
            return fail("expected a reference");
        };
        let inst = self
            .data
            .get(n)
            .ok_or_else(|| ImportError(format!("#{n} is missing")))?;
        let (name, args) = &inst[0];
        Ok((name, args))
    }

    /// Every record of an instance: one, or several for a complex one.
    fn records(&self, r: &Param) -> Result<&Instance, ImportError> {
        let Param::Ref(n) = r else {
            return fail("expected a reference");
        };
        self.data
            .get(n)
            .ok_or_else(|| ImportError(format!("#{n} is missing")))
    }

    /// A list of numbers.
    fn numbers(p: &Param) -> Result<Vec<f64>, ImportError> {
        match p {
            Param::List(xs) => xs.iter().map(Self::num).collect(),
            _ => fail("expected a list of numbers"),
        }
    }

    /// `a` if it has at least `n` parameters.
    fn at_least<'p>(a: &'p [Param], n: usize, what: &str) -> Result<&'p [Param], ImportError> {
        if a.len() < n {
            return Err(ImportError(format!("a {what} with too few parameters")));
        }
        Ok(a)
    }

    /// Knots from STEP's distinct values and multiplicities.
    fn knots(mults: &Param, values: &Param) -> Result<Vec<f64>, ImportError> {
        let (m, v) = (Self::numbers(mults)?, Self::numbers(values)?);
        if m.len() != v.len() {
            return fail("knot multiplicities and values differ in number");
        }
        let mut out = Vec::new();
        for (count, value) in m.iter().zip(&v) {
            for _ in 0..(*count as usize) {
                out.push(*value);
            }
        }
        Ok(out)
    }

    /// A B-spline surface, rational or not, from its record or records.
    fn bspline_surface(&self, inst: &Instance) -> Result<Surface, ImportError> {
        let find = |k: &str| inst.iter().find(|(n, _)| n == k).map(|(_, a)| a.as_slice());
        let (p, q, rows, mu, mv, ku, kv) = if let Some(b) = find("B_SPLINE_SURFACE") {
            let k = find("B_SPLINE_SURFACE_WITH_KNOTS")
                .ok_or_else(|| ImportError(String::from("a B-spline surface without knots")))?;
            let (b, k) = (
                Self::at_least(b, 3, "B-spline surface")?,
                Self::at_least(k, 4, "B-spline surface")?,
            );
            (&b[0], &b[1], &b[2], &k[0], &k[1], &k[2], &k[3])
        } else {
            let a = find("B_SPLINE_SURFACE_WITH_KNOTS")
                .ok_or_else(|| ImportError(String::from("not a B-spline surface")))?;
            let a = Self::at_least(a, 12, "B-spline surface")?;
            (&a[1], &a[2], &a[3], &a[8], &a[9], &a[10], &a[11])
        };
        let Param::List(rows) = rows else {
            return fail("a B-spline surface's control points");
        };
        let mut points = Vec::new();
        let mut count_v = 0;
        for row in rows {
            let Param::List(cells) = row else {
                return fail("a B-spline surface's control points");
            };
            count_v = cells.len();
            for c in cells {
                points.push(self.point(c)?);
            }
        }
        let weights = match find("RATIONAL_B_SPLINE_SURFACE") {
            Some(w) => match &w[0] {
                Param::List(rows) => rows
                    .iter()
                    .map(Self::numbers)
                    .collect::<Result<Vec<_>, _>>()?
                    .concat(),
                _ => return fail("a rational surface's weights"),
            },
            None => vec![1.0; points.len()],
        };
        let surface = mogambo_geometry::NurbsSurface::new(
            &self.tol,
            Self::num(p)? as usize,
            Self::num(q)? as usize,
            Self::knots(mu, ku)?,
            Self::knots(mv, kv)?,
            rows.len(),
            count_v,
            points,
            weights,
        )
        .map_err(|e| ImportError(e.to_string()))?;
        Ok(Surface::nurbs(surface))
    }

    /// A B-spline curve, rational or not, from its record or records.
    fn bspline_curve(&self, inst: &Instance) -> Result<Curve, ImportError> {
        let find = |k: &str| inst.iter().find(|(n, _)| n == k).map(|(_, a)| a.as_slice());
        let (p, poles, m, k) = if let Some(b) = find("B_SPLINE_CURVE") {
            let kn = find("B_SPLINE_CURVE_WITH_KNOTS")
                .ok_or_else(|| ImportError(String::from("a B-spline curve without knots")))?;
            let (b, kn) = (
                Self::at_least(b, 2, "B-spline curve")?,
                Self::at_least(kn, 2, "B-spline curve")?,
            );
            (&b[0], &b[1], &kn[0], &kn[1])
        } else {
            let a = find("B_SPLINE_CURVE_WITH_KNOTS")
                .ok_or_else(|| ImportError(String::from("not a B-spline curve")))?;
            let a = Self::at_least(a, 8, "B-spline curve")?;
            (&a[1], &a[2], &a[6], &a[7])
        };
        let points: Vec<Point3> = refs(poles)
            .into_iter()
            .map(|q| self.point(q))
            .collect::<Result<_, _>>()?;
        let weights = match find("RATIONAL_B_SPLINE_CURVE") {
            Some(w) => Self::numbers(&w[0])?,
            None => vec![1.0; points.len()],
        };
        let curve = mogambo_geometry::NurbsCurve::new(
            &self.tol,
            Self::num(p)? as usize,
            Self::knots(m, k)?,
            points,
            weights,
        )
        .map_err(|e| ImportError(e.to_string()))?;
        Ok(Curve::Nurbs(std::sync::Arc::new(curve)))
    }

    fn expect(&self, r: &Param, kinds: &[&str]) -> Result<&[Param], ImportError> {
        let (name, args) = self.get(r)?;
        if kinds.contains(&name) {
            Ok(args)
        } else {
            fail(format!("expected {} but found {name}", kinds.join(" or ")))
        }
    }

    fn num(p: &Param) -> Result<f64, ImportError> {
        match p {
            Param::Num(x) => Ok(*x),
            Param::Typed(_, a) if a.len() == 1 => Self::num(&a[0]),
            _ => fail("expected a number"),
        }
    }

    fn triple(p: &Param) -> Result<[f64; 3], ImportError> {
        let Param::List(xs) = p else {
            return fail("expected coordinates");
        };
        let mut out = [0.0; 3];
        for (k, x) in xs.iter().take(3).enumerate() {
            out[k] = Self::num(x)?;
        }
        Ok(out)
    }

    fn point(&self, r: &Param) -> Result<Point3, ImportError> {
        let a = self.expect(r, &["CARTESIAN_POINT"])?;
        let [x, y, z] = Self::triple(&a[1])?;
        Ok(Point3::new(x * self.scale, y * self.scale, z * self.scale))
    }

    fn direction(&self, r: &Param) -> Result<Vec3, ImportError> {
        let a = self.expect(r, &["DIRECTION"])?;
        let [x, y, z] = Self::triple(&a[1])?;
        Ok(Vec3::new(x, y, z))
    }

    fn frame(&self, r: &Param) -> Result<Frame3, ImportError> {
        let a = self.expect(r, &["AXIS2_PLACEMENT_3D"])?;
        let origin = self.point(&a[1])?;
        let z = match a.get(2) {
            Some(Param::Unset) | None => Vec3::Z,
            Some(p) => self.direction(p)?,
        };
        let x = match a.get(3) {
            Some(Param::Unset) | None => {
                if z.cross(Vec3::X).norm() > 0.1 {
                    Vec3::X
                } else {
                    Vec3::Y
                }
            }
            Some(p) => self.direction(p)?,
        };
        Frame3::new(origin, z, x)
            .ok_or_else(|| ImportError(String::from("a placement's axes are parallel")))
    }

    fn length(&self, p: &Param) -> Result<f64, ImportError> {
        Ok(Self::num(p)? * self.scale)
    }

    fn surface(&self, r: &Param) -> Result<Surface, ImportError> {
        let inst = self.records(r)?;
        if inst.iter().any(|(n, _)| n == "B_SPLINE_SURFACE_WITH_KNOTS") {
            return self.bspline_surface(inst);
        }
        let (name, a) = self.get(r)?;
        let t = &self.tol;
        let made = match name {
            "PLANE" => Surface::plane(t, self.frame(&a[1])?),
            "CYLINDRICAL_SURFACE" => Surface::cylinder(t, self.frame(&a[1])?, self.length(&a[2])?),
            "CONICAL_SURFACE" => Surface::cone(
                t,
                self.frame(&a[1])?,
                self.length(&a[2])?,
                Self::num(&a[3])? * self.radians,
            ),
            "SPHERICAL_SURFACE" => Surface::sphere(t, self.frame(&a[1])?, self.length(&a[2])?),
            "TOROIDAL_SURFACE" => Surface::torus(
                t,
                self.frame(&a[1])?,
                self.length(&a[2])?,
                self.length(&a[3])?,
            ),
            other => {
                return fail(format!(
                    "{other} surfaces are not read yet; Mogambo reads planes, cylinders, cones, spheres, tori and B-spline surfaces"
                ));
            }
        };
        made.map_err(|e| ImportError(e.to_string()))
    }

    /// A curve: analytic, or a B-spline read as NURBS.
    fn curve(&self, r: &Param) -> Result<Curve, ImportError> {
        self.curve_through(r, 0)
    }

    fn curve_through(&self, r: &Param, hops: usize) -> Result<Curve, ImportError> {
        let inst = self.records(r)?;
        if inst.iter().any(|(n, _)| n == "B_SPLINE_CURVE_WITH_KNOTS") {
            return self.bspline_curve(inst);
        }
        let (name, a) = self.get(r)?;
        let t = &self.tol;
        let made = match name {
            "LINE" => {
                let origin = self.point(&a[1])?;
                let v = self.expect(&a[2], &["VECTOR"])?;
                Curve::line(t, origin, self.direction(&v[1])?)
            }
            "CIRCLE" => Curve::circle(t, self.frame(&a[1])?, self.length(&a[2])?),
            "ELLIPSE" => {
                let f = self.frame(&a[1])?;
                let (a1, a2) = (self.length(&a[2])?, self.length(&a[3])?);
                if a1 >= a2 {
                    Curve::ellipse(t, f, a1, a2)
                } else {
                    // Turn the frame a quarter so the major axis is X.
                    let g = Frame3::new(f.origin(), f.z(), f.y())
                        .ok_or_else(|| ImportError(String::from("bad ellipse")))?;
                    Curve::ellipse(t, g, a2, a1)
                }
            }
            "SURFACE_CURVE" | "SEAM_CURVE" => {
                if hops >= MAX_HOPS {
                    return fail(
                        "a curve that names another curve, and so on without reaching one",
                    );
                }
                return self.curve_through(&a[1], hops + 1);
            }
            other => {
                return fail(format!(
                    "{other} edges are not read yet; Mogambo reads lines, circles, ellipses and B-spline curves"
                ));
            }
        };
        made.map_err(|e| ImportError(e.to_string()))
    }
}

fn flag(p: &Param) -> bool {
    matches!(p, Param::Enum(e) if e == "T")
}

fn refs(p: &Param) -> Vec<&Param> {
    match p {
        Param::List(xs) => xs.iter().collect(),
        _ => Vec::new(),
    }
}

/// The file's length unit in millimetres and plane angle unit in radians.
fn units(data: &BTreeMap<u64, Instance>) -> (f64, f64) {
    let mut length = 1.0;
    let mut angle = 1.0;
    for inst in data.values() {
        let has = |k: &str| inst.iter().any(|(n, _)| n == k);
        if has("SI_UNIT") && has("LENGTH_UNIT") {
            if let Some((_, a)) = inst.iter().find(|(n, _)| n == "SI_UNIT") {
                let prefix = match a.first() {
                    Some(Param::Enum(p)) => p.as_str(),
                    _ => "",
                };
                length = match prefix {
                    "MILLI" => 1.0,
                    "CENTI" => 10.0,
                    "DECI" => 100.0,
                    "KILO" => 1e6,
                    "MICRO" => 1e-3,
                    _ => 1000.0,
                };
            }
        } else if has("CONVERSION_BASED_UNIT") && has("LENGTH_UNIT") {
            if let Some((_, a)) = inst.iter().find(|(n, _)| n == "CONVERSION_BASED_UNIT")
                && let Some(Param::Str(s)) = a.first()
            {
                length = match s.to_ascii_uppercase().as_str() {
                    "INCH" => 25.4,
                    "FOOT" => 304.8,
                    _ => length,
                };
            }
        } else if has("CONVERSION_BASED_UNIT") && has("PLANE_ANGLE_UNIT") {
            angle = scalar::PI / 180.0;
        }
    }
    (length, angle)
}

/// The accuracy a file states for its own geometry, in its own unit of
/// length: the first `UNCERTAINTY_MEASURE_WITH_UNIT` in it.
fn stated_accuracy(data: &BTreeMap<u64, Instance>) -> Option<f64> {
    data.values().flatten().find_map(|(name, args)| {
        if name != "UNCERTAINTY_MEASURE_WITH_UNIT" {
            return None;
        }
        match args.first()? {
            Param::Typed(_, inner) => match inner.first()? {
                Param::Num(x) => Some(*x),
                _ => None,
            },
            Param::Num(x) => Some(*x),
            _ => None,
        }
    })
}

/// Reads every solid in `text` into a body. `feature` names what the file
/// does not. A loose file is healed within the accuracy it states for
/// itself: see [`from_step_within`].
pub fn from_step(text: &str, feature: &str, tol: &Tolerance) -> Result<Vec<Body>, ImportError> {
    from_step_within(text, feature, tol, None).map(|read| read.0)
}

/// As [`from_step`], healing what is loose by up to `within`, a distance
/// in the document's unit, in place of the accuracy the file states; and
/// saying what was healed. See the module's documentation.
pub fn from_step_within(
    text: &str,
    feature: &str,
    tol: &Tolerance,
    within: Option<f64>,
) -> Result<(Vec<Body>, Healing), ImportError> {
    let data = instances(text)?;
    let (length_mm, radians) = units(&data);
    let scale = length_mm / tol.unit().millimetres();
    let within = within
        .or_else(|| stated_accuracy(&data).map(|a| a * scale))
        .filter(|w| w.is_finite())
        .unwrap_or(0.0);
    let reader = Reader {
        tol: *tol,
        scale,
        radians,
        within,
        data,
    };
    let solids: Vec<u64> = reader
        .data
        .iter()
        .filter(|(_, inst)| {
            matches!(
                inst[0].0.as_str(),
                "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS"
            )
        })
        .map(|(&n, _)| n)
        .collect();
    if solids.is_empty() {
        return fail("the file holds no solid (MANIFOLD_SOLID_BREP)");
    }
    let many = solids.len() > 1;
    let mut healing = Healing::default();
    let bodies = solids
        .iter()
        .enumerate()
        .map(|(k, &n)| {
            let id = if many {
                format!("{feature}.{}", k + 1)
            } else {
                feature.to_owned()
            };
            solid(&reader, n, &id, &mut healing)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((bodies, healing))
}

/// The faces' surfaces that meet at each edge and at each vertex of a
/// solid's shells, by the edge's and the vertex's number in the file.
type Meeting = BTreeMap<u64, Vec<Surface>>;

fn meetings(r: &Reader, shells: &[Param]) -> Result<(Meeting, Meeting), ImportError> {
    let (mut at_edge, mut at_vertex) = (Meeting::new(), Meeting::new());
    let note = |map: &mut Meeting, n: u64, surface: &Surface| {
        let there = map.entry(n).or_default();
        if !there.contains(surface) {
            there.push(surface.clone());
        }
    };
    for shell in shells {
        let closed = match r.get(shell)? {
            ("ORIENTED_CLOSED_SHELL", a) => {
                Reader::at_least(a, 4, "ORIENTED_CLOSED_SHELL")?[2].clone()
            }
            _ => shell.clone(),
        };
        let s = r.expect(&closed, &["CLOSED_SHELL"])?;
        for face in refs(&s[1]) {
            let f = r.expect(face, &["ADVANCED_FACE"])?;
            let surface = r.surface(&f[2])?;
            for bound in refs(&f[1]) {
                let bd = r.expect(bound, &["FACE_BOUND", "FACE_OUTER_BOUND"])?;
                let (lk, la) = r.get(&bd[1])?;
                if lk != "EDGE_LOOP" {
                    continue;
                }
                for oe in refs(&la[1]) {
                    let o = r.expect(oe, &["ORIENTED_EDGE"])?;
                    let Param::Ref(e) = &o[3] else {
                        continue;
                    };
                    note(&mut at_edge, *e, &surface);
                    let a = r.expect(&o[3], &["EDGE_CURVE"])?;
                    for v in [&a[1], &a[2]] {
                        if let Param::Ref(n) = v {
                            note(&mut at_vertex, *n, &surface);
                        }
                    }
                }
            }
        }
    }
    Ok((at_edge, at_vertex))
}

/// The point nearest `from` that lies on every one of `faces`, to a
/// hundredth of the resolution: stepped towards each face along its
/// normal, all at once, and where the faces leave a direction free, not
/// moved along it.
fn where_faces_meet(from: Point3, faces: &[Surface], res: f64) -> Option<Point3> {
    let mut p = from;
    for _ in 0..60 {
        let rows: Vec<(Vec3, f64)> = faces
            .iter()
            .map(|s| {
                let (u, v) = s.closest_parameters(p);
                let n = s.normal(u, v);
                (n, (p - s.point(u, v)).dot(n))
            })
            .collect();
        if rows.iter().all(|r| r.1.abs() <= 0.01 * res) {
            return Some(p);
        }
        // Least squares on the faces' distances, with a little weight on
        // not moving at all, which settles the directions left free.
        let mut m = [[0.0_f64; 3]; 3];
        let mut rhs = [0.0_f64; 3];
        for (n, d) in &rows {
            let n = n.to_array();
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += n[i] * n[j];
                }
                rhs[i] -= n[i] * d;
            }
        }
        let weight = 1e-12 * (1.0 + m[0][0] + m[1][1] + m[2][2]);
        for (i, row) in m.iter_mut().enumerate() {
            row[i] += weight;
        }
        let row = |i: usize| Vec3::new(m[i][0], m[i][1], m[i][2]);
        let b = Vec3::new(rhs[0], rhs[1], rhs[2]);
        let det = row(0).dot(row(1).cross(row(2)));
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let step = Vec3::new(
            b.dot(row(1).cross(row(2))),
            row(0).dot(b.cross(row(2))),
            row(0).dot(row(1).cross(b)),
        ) * (1.0 / det);
        p = p + step;
    }
    None
}

/// How far `p` is from the surface `s`.
fn off(p: Point3, s: &Surface) -> f64 {
    let (u, v) = s.closest_parameters(p);
    p.distance(s.point(u, v))
}

/// A name from the file if Mogambo wrote it and it is unused, otherwise a
/// generated one.
fn name_for(
    b: &mut BodyBuilder,
    given: &Param,
    used: &mut std::collections::BTreeSet<String>,
    feature: &str,
    role: &str,
) -> Result<NameId, ImportError> {
    if let Param::Str(s) = given
        && !s.is_empty()
        && !used.contains(s)
        && let Ok(id) = b.names().parse(s)
    {
        used.insert(s.clone());
        return Ok(id);
    }
    let text = format!("{feature}:{role}");
    used.insert(text.clone());
    b.names()
        .parse(&text)
        .map_err(|e| ImportError(format!("the name {text}: {e}")))
}

fn solid(r: &Reader, n: u64, feature: &str, healing: &mut Healing) -> Result<Body, ImportError> {
    let (kind, args) = (&r.data[&n][0].0, &r.data[&n][0].1);
    let mut shells = vec![args[1].clone()];
    if kind == "BREP_WITH_VOIDS" {
        shells.extend(refs(&args[2]).into_iter().cloned());
    }
    let meeting = meetings(r, &shells)?;
    let mut b = BodyBuilder::new(BodyKind::Solid, r.tol);
    let mut used = std::collections::BTreeSet::new();
    let mut vertices: BTreeMap<u64, VertexId> = BTreeMap::new();
    // Each edge, and whether it runs against its curve in the file.
    let mut edges: BTreeMap<u64, (EdgeId, bool)> = BTreeMap::new();
    let mut shell_faces = Vec::new();
    let mut counter = 0usize;
    let mut face_number = 0usize;

    for shell in &shells {
        // An oriented shell is a closed shell used as it is, or turned
        // inside out, as a void's is.
        let (closed, turned) = match r.get(shell)? {
            ("ORIENTED_CLOSED_SHELL", a) => {
                let a = Reader::at_least(a, 4, "ORIENTED_CLOSED_SHELL")?;
                (a[2].clone(), !flag(&a[3]))
            }
            _ => (shell.clone(), false),
        };
        let s = r.expect(&closed, &["CLOSED_SHELL"])?;
        let mut faces = Vec::new();
        for face in refs(&s[1]) {
            let f = r.expect(face, &["ADVANCED_FACE"])?;
            let surface = r.surface(&f[2])?;
            let sid = b.add_surface(surface);
            counter += 1;
            // Faces are counted on their own, from 1 in the file's order,
            // so that a document can name one as the face of that number.
            face_number += 1;
            let name = name_for(
                &mut b,
                &f[0],
                &mut used,
                feature,
                &format!("face{face_number}"),
            )?;
            let sense = if flag(&f[3]) != turned {
                Sense::Same
            } else {
                Sense::Reversed
            };
            let fid = b.add_face(sid, sense, name);
            let mut loops = 0usize;
            for bound in refs(&f[1]) {
                let bd = r.expect(bound, &["FACE_BOUND", "FACE_OUTER_BOUND"])?;
                let forward = flag(&bd[2]) != turned;
                let (lk, la) = r.get(&bd[1])?;
                if lk == "VERTEX_LOOP" {
                    continue;
                }
                if lk != "EDGE_LOOP" {
                    return fail(format!("{lk} face bounds are not read yet"));
                }
                let mut uses = Vec::new();
                for oe in refs(&la[1]) {
                    let o = r.expect(oe, &["ORIENTED_EDGE"])?;
                    let Param::Ref(e) = &o[3] else {
                        return fail("an oriented edge without an edge");
                    };
                    let (edge, reversed) = match edges.get(e) {
                        Some(&x) => x,
                        None => {
                            let made = edge_curve(
                                r,
                                &mut b,
                                &o[3],
                                &mut vertices,
                                &mut used,
                                feature,
                                &mut counter,
                                (&meeting, &mut *healing),
                            )?;
                            edges.insert(*e, made);
                            made
                        }
                    };
                    let along = flag(&o[4]) != reversed;
                    uses.push((edge, if along { Sense::Same } else { Sense::Reversed }));
                }
                if !forward {
                    uses.reverse();
                    for u in &mut uses {
                        u.1 = u.1.flipped();
                    }
                }
                b.add_loop(fid, &uses);
                loops += 1;
            }
            // A whole sphere has no boundary, and files give it none, or
            // only its poles. It is given the seam a revolved sphere has: a
            // meridian from pole to pole, used both ways.
            if loops == 0 {
                let surface = r.surface(&f[2])?;
                let Surface::Sphere(sphere) = &surface else {
                    return fail("a face with no boundary that is not a whole sphere");
                };
                let frame = sphere.frame();
                let (c, radius) = (frame.origin(), sphere.radius());
                let (south, north) = (c - frame.z() * radius, c + frame.z() * radius);
                let mut point = |b: &mut BodyBuilder, at: Point3, role: &str| {
                    counter += 1;
                    let name = name_for(
                        b,
                        &Param::Unset,
                        &mut used,
                        feature,
                        &format!("{role}{counter}"),
                    )?;
                    Ok::<_, ImportError>(b.add_vertex(at, name))
                };
                let (vs, vn) = (point(&mut b, south, "pole")?, point(&mut b, north, "pole")?);
                // From the south pole out through +x to the north pole.
                let meridian_frame = Frame3::new(c, -frame.y(), -frame.z())
                    .ok_or_else(|| ImportError(String::from("a sphere's frame")))?;
                let meridian = Curve::circle(&r.tol, meridian_frame, radius)
                    .map_err(|e| ImportError(e.to_string()))?;
                let cid = b.add_curve(meridian);
                counter += 1;
                let name = name_for(
                    &mut b,
                    &Param::Unset,
                    &mut used,
                    feature,
                    &format!("seam{counter}"),
                )?;
                let seam = b.add_edge(cid, [0.0, core::f64::consts::PI], vs, vn, name);
                b.add_loop(fid, &[(seam, Sense::Same), (seam, Sense::Reversed)]);
            }
            faces.push(fid);
        }
        shell_faces.push(b.add_shell(&faces));
    }
    b.add_lump(&shell_faces);
    b.finish().map_err(|problems| {
        let first: Vec<String> = problems.iter().take(3).map(|p| p.to_string()).collect();
        ImportError(format!("the solid does not check: {}", first.join("; ")))
    })
}

#[allow(clippy::too_many_arguments)]
fn edge_curve(
    r: &Reader,
    b: &mut BodyBuilder,
    edge: &Param,
    vertices: &mut BTreeMap<u64, VertexId>,
    used: &mut std::collections::BTreeSet<String>,
    feature: &str,
    counter: &mut usize,
    ((at_edge, at_vertex), healing): (&(Meeting, Meeting), &mut Healing),
) -> Result<(EdgeId, bool), ImportError> {
    let a = r.expect(edge, &["EDGE_CURVE"])?;
    let res = r.tol.resolution();
    let mut moved = Healing::default();
    let mut vertex = |b: &mut BodyBuilder,
                      p: &Param,
                      counter: &mut usize|
     -> Result<(VertexId, Point3), ImportError> {
        let Param::Ref(n) = p else {
            return fail("a vertex reference");
        };
        let v = r.expect(p, &["VERTEX_POINT"])?;
        let mut point = r.point(&v[1])?;
        // A vertex off any face it bounds goes to where they meet.
        let faces = at_vertex.get(n).map_or(&[][..], Vec::as_slice);
        let out = faces.iter().map(|s| off(point, s)).fold(0.0, f64::max);
        if out > res && r.within > res {
            let healed = where_faces_meet(point, faces, res).ok_or_else(|| {
                ImportError(format!(
                    "vertex #{n} is {out} from a face it bounds, and the faces it bounds do not meet near it"
                ))
            })?;
            let far = healed.distance(point);
            if far > r.within {
                return fail(format!(
                    "vertex #{n} is {far} from where its faces meet; the file is healed only within {}",
                    r.within
                ));
            }
            if !vertices.contains_key(n) {
                moved.vertices += 1;
                moved.furthest = moved.furthest.max(far);
                moved.moved.push((format!("vertex #{n}"), far));
            }
            point = healed;
        }
        if let Some(&id) = vertices.get(n) {
            return Ok((id, point));
        }
        *counter += 1;
        let name = name_for(b, &v[0], used, feature, &format!("vertex{counter}"))?;
        let id = b.add_vertex(point, name);
        vertices.insert(*n, id);
        Ok((id, point))
    };
    let (v1, p1) = vertex(b, &a[1], counter)?;
    let (v2, p2) = vertex(b, &a[2], counter)?;
    let mut curve = r.curve(&a[3])?;
    // The file's edge runs v1 to v2; with same_sense false it runs against
    // the curve, and is kept here as v2 to v1 along the curve.
    let mut reversed = !flag(&a[4]);
    // An edge off either of its faces is made again where they meet: the
    // curve of their meeting that lies nearest the one the file gives.
    let Param::Ref(number) = edge else {
        return fail("an edge reference");
    };
    let faces = at_edge.get(number).map_or(&[][..], Vec::as_slice);
    let along: Vec<f64> = {
        let (t1, t2) = (curve.closest_parameter(p1), curve.closest_parameter(p2));
        let span = match curve.period() {
            Some(period) if v1 == v2 => period,
            Some(period) => {
                let forward = (t2 - t1).rem_euclid(period);
                if reversed { forward - period } else { forward }
            }
            None => t2 - t1,
        };
        (0..=4).map(|k| t1 + span * f64::from(k) / 4.0).collect()
    };
    let out = along
        .iter()
        .flat_map(|&t| faces.iter().map(move |s| (t, s)))
        .map(|(t, s)| off(curve.point(t), s))
        .fold(0.0, f64::max);
    if out > res && r.within > res {
        let [first, second] = faces else {
            return fail(format!(
                "edge #{number} is {out} from a face it bounds, and does not lie between two faces"
            ));
        };
        let far_from = |c: &Curve| {
            along
                .iter()
                .map(|&t| {
                    let p = curve.point(t);
                    p.distance(c.point(c.closest_parameter(p)))
                })
                .fold(0.0, f64::max)
        };
        let nearest = mogambo_modeling::surfaces_meet(&r.tol, first, second)
            .unwrap_or_default()
            .into_iter()
            .map(|c| (far_from(&c), c))
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((far, healed)) = nearest else {
            return fail(format!(
                "edge #{number} is {out} from a face it bounds, and where its two faces meet cannot be made again"
            ));
        };
        if far > r.within {
            return fail(format!(
                "edge #{number} is {far} from where its two faces meet; the file is healed only within {}",
                r.within
            ));
        }
        // The curve made again may run the other way.
        let middle = curve.derivatives(along[2]);
        let there = healed.derivatives(healed.closest_parameter(middle.point));
        if middle.first.dot(there.first) < 0.0 {
            reversed = !reversed;
        }
        curve = healed;
        moved.edges += 1;
        moved.furthest = moved.furthest.max(far);
        moved.moved.push((format!("edge #{number}"), far));
    }
    healing.vertices += moved.vertices;
    healing.edges += moved.edges;
    healing.furthest = healing.furthest.max(moved.furthest);
    healing.moved.extend(moved.moved);
    let (start, end, ps, pe) = if reversed {
        (v2, v1, p2, p1)
    } else {
        (v1, v2, p1, p2)
    };
    let t0 = curve.closest_parameter(ps);
    let t1 = match curve.period() {
        Some(period) if start == end => t0 + period,
        Some(period) => {
            let t = curve.closest_parameter(pe);
            let d = (t - t0).rem_euclid(period);
            t0 + if d <= 0.0 { period } else { d }
        }
        None => curve.closest_parameter(pe),
    };
    let cid = b.add_curve(curve);
    *counter += 1;
    let name = name_for(b, &a[0], used, feature, &format!("edge{counter}"))?;
    Ok((b.add_edge(cid, [t0, t1], start, end, name), reversed))
}
