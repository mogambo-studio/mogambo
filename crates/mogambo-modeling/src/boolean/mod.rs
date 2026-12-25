//! Union, subtraction and intersection of solids.
//!
//! See `docs/decisions/0013-boolean-operations.md`. In outline: every edge
//! of each solid is intersected with every face of the other, giving the
//! vertices of the result; every face of one is intersected with every face
//! of the other, giving its new edges; edges are split at the vertices,
//! faces are split along the new edges into fragments, each fragment is
//! classified against the other solid, and the fragments the operation
//! keeps are assembled into a body and checked.

mod domain;
mod geom;
mod march;
mod poly;

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Point3, Tolerance, Vec3, scalar};
use mogambo_topology::{Body, BodyBuilder, BodyKind, NameError, Problem, Sense};

use domain::{Containment, Domain, Seg2, Use};
use geom::{CurveSurface, SurfaceSurface};

/// Which boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanOp {
    /// Everything in either solid.
    Union,
    /// Everything in the first solid and not in the second.
    Subtract,
    /// Everything in both solids.
    Intersect,
}

/// Why a boolean failed.
#[derive(Debug, Clone, PartialEq)]
pub enum BooleanError {
    /// Both operands must be solids.
    NotSolid,
    /// The operands use different tolerances.
    ToleranceMismatch,
    /// Two faces meet in a way not handled yet. Carries both faces' names
    /// and what was not handled.
    Unsupported {
        /// One entity.
        a: String,
        /// The other.
        b: String,
        /// What is not handled.
        what: &'static str,
    },
    /// The result would touch itself along an edge or at a point.
    NonManifold(String),
    /// The result would have a hollow inside it, which is not built yet.
    Voids,
    /// A name could not be made.
    Name(NameError),
    /// The assembled result failed the validity check. This is a fault in
    /// the boolean, reported rather than hidden.
    Invalid(Vec<Problem>),
    /// A step could not finish; carries what it was doing.
    Internal(String),
}

impl fmt::Display for BooleanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSolid => f.write_str("both bodies must be solids"),
            Self::ToleranceMismatch => f.write_str("the bodies use different tolerances"),
            Self::Unsupported { a, b, what } => {
                write!(f, "{a} and {b} meet in a way not handled yet: {what}")
            }
            Self::NonManifold(at) => write!(
                f,
                "the result would touch itself at {at}; non-manifold solids are not supported"
            ),
            Self::Voids => {
                f.write_str("the result would have a hollow inside it, which is not supported yet")
            }
            Self::Name(e) => write!(f, "{e}"),
            Self::Invalid(problems) => {
                f.write_str("the result is not a valid solid:")?;
                for p in problems {
                    write!(f, " {p};")?;
                }
                Ok(())
            }
            Self::Internal(what) => write!(f, "the boolean could not {what}"),
        }
    }
}

impl std::error::Error for BooleanError {}

impl From<NameError> for BooleanError {
    fn from(e: NameError) -> Self {
        Self::Name(e)
    }
}

/// Where a point lies relative to a face of a solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFace {
    /// Within the face, clear of its edges.
    Inside,
    /// On one of the face's edges, to within the resolution.
    Edge,
    /// On the face's surface carried on, but beyond its edges.
    Outside,
}

/// The curves two surfaces meet along, where they have a form the
/// booleans know: lines, circles, ellipses and traced curves. `None` if
/// the two are one surface, or meet in a way not handled yet.
pub fn surfaces_meet(tol: &Tolerance, a: &Surface, b: &Surface) -> Option<Vec<Curve>> {
    match geom::surface_surface(tol, a, b) {
        geom::SurfaceSurface::Curves(curves) => Some(curves),
        _ => None,
    }
}

/// The uses of a face's edges, loop by loop, as the booleans draw them.
fn uses_of(body: &Body, face: mogambo_topology::FaceId) -> Vec<Vec<Use<'_>>> {
    body.face(face)
        .loops()
        .iter()
        .map(|&l| {
            body.loop_(l)
                .coedges()
                .iter()
                .map(|&c| {
                    let coedge = body.coedge(c);
                    let edge = body.edge(coedge.edge());
                    let [t0, t1] = edge.interval();
                    Use {
                        curve: body.curve(edge.curve()),
                        t0,
                        t1,
                        start: body.vertex(body.coedge_start(c)).point(),
                        end: body.vertex(body.coedge_end(c)).point(),
                        sense: coedge.sense(),
                    }
                })
                .collect()
        })
        .collect()
}

/// One edge of a face as it runs in the face's own parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeInFace {
    /// The use of the edge. `None` for the stretch a loop is drawn along
    /// where it passes through a pole, which is no edge: there the surface
    /// comes to a point, and every `u` is the same place.
    pub coedge: Option<mogambo_topology::CoedgeId>,
    /// Parameters of the edge's curve, in the order the loop runs.
    pub t: Vec<f64>,
    /// The surface's `(u, v)` at each of them. On a surface that closes on
    /// itself they are unwrapped: they run on without a jump along the
    /// whole loop, so an edge used twice, as a seam is, is drawn twice, a
    /// period apart.
    pub uv: Vec<[f64; 2]>,
}

/// A face drawn in its surface's own parameters: every edge of every loop
/// as a curve in `(u, v)`, the region to the left of the outer loop and to
/// the right of the holes. This is the one drawing the booleans, point
/// queries and, later, meshing and sewing work from (records 0013, 0020).
#[derive(Debug, Clone)]
pub struct FaceOutline {
    domain: Domain,
    loops: Vec<Vec<EdgeInFace>>,
}

impl FaceOutline {
    /// The loops, the outer one first as the face has them, each edge in
    /// the order the loop runs.
    pub fn loops(&self) -> &[Vec<EdgeInFace>] {
        &self.loops
    }

    /// The signed area of each loop in the drawing with the surface
    /// unrolled, positive for a loop that runs anticlockwise. It says
    /// which way a loop runs and which loop holds which; it is not a
    /// measure. On a plane or a cylinder bounded by lines and circles it
    /// is the true area, but any other edge is taken along the chords
    /// between its drawn points, and on other surfaces unrolling
    /// stretches. Areas are measured by the mass properties.
    pub fn unrolled_areas(&self) -> Vec<f64> {
        (0..self.domain.loops.len())
            .map(|i| self.domain.area(i))
            .collect()
    }

    /// The `(u, v)` of the point of an edge at its curve's parameter `t`,
    /// exactly, and continuous with the drawing: the point is dropped
    /// onto the surface and unwrapped to lie by the drawn point nearest
    /// in `t`.
    pub fn at(&self, body: &Body, edge: &EdgeInFace, t: f64) -> Option<[f64; 2]> {
        let coedge = body.coedge(edge.coedge?);
        let curve = body.curve(body.edge(coedge.edge()).curve());
        let nearest = (0..edge.t.len())
            .min_by(|&a, &b| (edge.t[a] - t).abs().total_cmp(&(edge.t[b] - t).abs()))?;
        let [su, sv] = self.domain.scales();
        let near = [edge.uv[nearest][0] * su, edge.uv[nearest][1] * sv];
        let drawn = self.domain.image(curve.point(t), near);
        Some([drawn[0] / su, drawn[1] / sv])
    }

    /// Where `p`, a point on the face's surface, lies relative to the
    /// face. A point within ten resolutions of an edge is on it.
    pub fn place(&self, body: &Body, p: Point3) -> OnFace {
        match self
            .domain
            .contains(p, 10.0 * body.tolerance().resolution())
        {
            Containment::Inside => OnFace::Inside,
            Containment::Boundary => OnFace::Edge,
            Containment::Outside => OnFace::Outside,
        }
    }
}

/// Draws `face` in its surface's own parameters. Refused for a face whose
/// boundary cannot be drawn: one through more than two poles.
pub fn face_outline(
    body: &Body,
    face: mogambo_topology::FaceId,
) -> Result<FaceOutline, BooleanError> {
    let f = body.face(face);
    let surface = body.surface(f.surface());
    let uses = uses_of(body, face);
    let outer = if f.sense() == Sense::Same { 1.0 } else { -1.0 };
    let res = body.tolerance().resolution();
    let domain =
        Domain::new(surface, &uses, res, outer).ok_or_else(|| BooleanError::Unsupported {
            a: body.names().text(f.name()).to_owned(),
            b: String::from("its own boundary"),
            what: "a face bounded by curves not handled yet",
        })?;
    let [su, sv] = domain.scales();
    let unscaled = |p: [f64; 2]| [p[0] / su, p[1] / sv];
    let mut loops = Vec::with_capacity(uses.len());
    for (k, l) in f.loops().iter().enumerate() {
        let coedges = body.loop_(*l).coedges();
        // A loop through a pole is drawn from the pole on.
        let first = (0..uses[k].len())
            .find(|&i| !matches!(surface, Surface::Plane(_)) && domain.is_pole(uses[k][i].start))
            .unwrap_or(0);
        let mut next = 0;
        let mut edges = Vec::with_capacity(domain.loops[k].len());
        for seg in &domain.loops[k] {
            if let Seg2::Pole { a, b } = seg {
                edges.push(EdgeInFace {
                    coedge: None,
                    t: Vec::new(),
                    uv: vec![unscaled(*a), unscaled(*b)],
                });
                continue;
            }
            let i = (first + next) % coedges.len();
            next += 1;
            let u = &uses[k][i];
            let (ta, tb) = match u.sense {
                Sense::Same => (u.t0, u.t1),
                Sense::Reversed => (u.t1, u.t0),
            };
            let (t, uv) = match seg {
                Seg2::Line { a, b } => (vec![ta, tb], vec![unscaled(*a), unscaled(*b)]),
                Seg2::Arc { c, r, start, sweep } => {
                    let steps =
                        ((sweep.abs() / (mogambo_geometry::TAU / 64.0)).ceil() as usize).max(2);
                    (0..=steps)
                        .map(|j| {
                            let share = j as f64 / steps as f64;
                            let (sin, cos) = scalar::sin_cos(start + sweep * share);
                            (
                                ta + (tb - ta) * share,
                                unscaled([c[0] + r * cos, c[1] + r * sin]),
                            )
                        })
                        .unzip()
                }
                Seg2::Curve { ts, pts, .. } => {
                    (ts.clone(), pts.iter().map(|p| unscaled(*p)).collect())
                }
                Seg2::Pole { .. } => unreachable!("handled above"),
            };
            edges.push(EdgeInFace {
                coedge: Some(coedges[i]),
                t,
                uv,
            });
        }
        loops.push(edges);
    }
    Ok(FaceOutline { domain, loops })
}

/// Where `p` lies relative to face `face` of `body`, exactly: `p` is
/// dropped onto the face's surface, and the point it lands on is placed
/// against the face's own edges, drawn in the surface's parameters as the
/// booleans draw them. Returns how far `p` was from the surface as well. A
/// point within ten resolutions of an edge is on it (record 0006).
pub fn point_on_face(
    body: &Body,
    face: mogambo_topology::FaceId,
    p: Point3,
) -> Result<(f64, OnFace), BooleanError> {
    let res = body.tolerance().resolution();
    let f = body.face(face);
    let surface = body.surface(f.surface());
    let name = || body.names().text(f.name()).to_owned();
    let loops = uses_of(body, face);
    let outer = if f.sense() == Sense::Same { 1.0 } else { -1.0 };
    let domain =
        Domain::new(surface, &loops, res, outer).ok_or_else(|| BooleanError::Unsupported {
            a: name(),
            b: String::from("its own boundary"),
            what: "a face bounded by curves not handled yet",
        })?;
    let (u, v) = surface.closest_parameters(p);
    let landed = surface.point(u, v);
    let place = match domain.contains(landed, 10.0 * res) {
        Containment::Inside => OnFace::Inside,
        Containment::Boundary => OnFace::Edge,
        Containment::Outside => OnFace::Outside,
    };
    Ok((landed.distance(p), place))
}

/// Combines two solids. `Ok(None)` means the result is empty.
pub fn boolean(a: &Body, b: &Body, op: BooleanOp) -> Result<Option<Body>, BooleanError> {
    if a.kind() != BodyKind::Solid || b.kind() != BodyKind::Solid {
        return Err(BooleanError::NotSolid);
    }
    if a.tolerance() != b.tolerance() {
        return Err(BooleanError::ToleranceMismatch);
    }
    let mut w = Work::new(*a.tolerance());
    w.import(a, Solid::A)?;
    w.import(b, Solid::B)?;
    w.domains = (0..w.faces.len())
        .map(|f| w.domain_of(f, false, &w.faces[f].loops))
        .collect::<Result<_, _>>()?;
    w.boxes();
    w.edge_face()?;
    w.split_contained();
    w.face_face()?;
    w.split_edges();
    w.merge_overlaps();
    w.imprint_contained();
    let fragments = w.fragments()?;
    let kept = w.select(&fragments, op)?;
    if kept.is_empty() {
        return Ok(None);
    }
    w.assemble(&fragments, &kept).map(Some)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Solid {
    A,
    B,
    /// An edge made where the solids meet.
    New,
}

#[derive(Debug, Clone)]
struct WEdge {
    curve: Curve,
    t0: f64,
    t1: f64,
    v0: usize,
    v1: usize,
    name: String,
    solid: Solid,
    /// Where other edges or faces cross it, before splitting.
    splits: Vec<(f64, usize)>,
    /// The faces it was made between, for new edges.
    between: Option<(usize, usize)>,
}

impl WEdge {
    fn speed(&self) -> f64 {
        speed(&self.curve)
    }

    fn length(&self) -> f64 {
        (self.t1 - self.t0).abs() * self.speed()
    }
}

#[derive(Debug, Clone)]
struct WFace {
    surface: Surface,
    sense: Sense,
    name: String,
    solid: Solid,
    loops: Vec<Vec<(usize, Sense)>>,
    /// New edges lying inside the face, used in both directions.
    extra: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Inside,
    Outside,
    /// On a face of the other solid: `same` if both face the same way.
    On {
        same: bool,
        face: usize,
    },
}

struct Fragment {
    face: usize,
    loops: Vec<Vec<(usize, Sense)>>,
    class: Class,
}

struct Kept {
    fragment: usize,
    reversed: bool,
}

#[derive(Debug, Clone, Copy)]
struct BBox {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl BBox {
    fn empty() -> Self {
        Self {
            lo: [f64::INFINITY; 3],
            hi: [f64::NEG_INFINITY; 3],
        }
    }

    fn add(&mut self, p: Point3, margin: f64) {
        for (k, c) in p.to_array().into_iter().enumerate() {
            self.lo[k] = self.lo[k].min(c - margin);
            self.hi[k] = self.hi[k].max(c + margin);
        }
    }

    fn overlaps(&self, o: &Self) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] && o.lo[k] <= self.hi[k])
    }
}

struct Work {
    tol: Tolerance,
    verts: Vec<Point3>,
    /// The names vertices had in their solids, for those used by only one
    /// face, such as a sphere's poles.
    vert_names: BTreeMap<usize, String>,
    edges: Vec<WEdge>,
    faces: Vec<WFace>,
    domains: Vec<Domain>,
    face_boxes: Vec<BBox>,
    edge_boxes: Vec<BBox>,
    /// Vertices known to lie on each face, beyond its own boundary.
    on_face: Vec<BTreeSet<usize>>,
    /// Edges that lie in a face's surface: (edge, face).
    contained: Vec<(usize, usize)>,
    /// What each original edge was split into, in order from `v0`.
    pieces: BTreeMap<usize, Vec<usize>>,
    /// Edges merged into others: edge → (kept edge, runs the other way).
    merged: BTreeMap<usize, (usize, bool)>,
}

impl Work {
    fn new(tol: Tolerance) -> Self {
        Self {
            tol,
            verts: Vec::new(),
            vert_names: BTreeMap::new(),
            edges: Vec::new(),
            faces: Vec::new(),
            domains: Vec::new(),
            face_boxes: Vec::new(),
            edge_boxes: Vec::new(),
            on_face: Vec::new(),
            contained: Vec::new(),
            pieces: BTreeMap::new(),
            merged: BTreeMap::new(),
        }
    }

    fn res(&self) -> f64 {
        self.tol.resolution()
    }

    /// The vertex at `p`, made if no vertex is within the resolution.
    fn vertex(&mut self, p: Point3) -> usize {
        let r = self.res();
        if let Some(i) = self.verts.iter().position(|&q| q.distance(p) <= r) {
            return i;
        }
        self.verts.push(p);
        self.verts.len() - 1
    }

    fn import(&mut self, body: &Body, solid: Solid) -> Result<(), BooleanError> {
        let names = body.names();
        let mut vmap = BTreeMap::new();
        for v in body.vertex_ids() {
            let i = self.vertex(body.vertex(v).point());
            self.vert_names
                .entry(i)
                .or_insert_with(|| names.text(body.vertex(v).name()).to_owned());
            vmap.insert(v, i);
        }
        let mut emap = BTreeMap::new();
        for e in body.edge_ids() {
            let edge = body.edge(e);
            let [t0, t1] = edge.interval();
            emap.insert(e, self.edges.len());
            self.edges.push(WEdge {
                curve: body.curve(edge.curve()).clone(),
                t0,
                t1,
                v0: vmap[&edge.start()],
                v1: vmap[&edge.end()],
                name: names.text(edge.name()).to_owned(),
                solid,
                splits: Vec::new(),
                between: None,
            });
        }
        for f in body.face_ids() {
            let face = body.face(f);
            let surface = body.surface(face.surface()).clone();
            let name = names.text(face.name()).to_owned();
            let loops = face
                .loops()
                .iter()
                .map(|&l| {
                    body.loop_(l)
                        .coedges()
                        .iter()
                        .map(|&c| (emap[&body.coedge(c).edge()], body.coedge(c).sense()))
                        .collect()
                })
                .collect();
            self.faces.push(WFace {
                surface,
                sense: face.sense(),
                name,
                solid,
                loops,
                extra: Vec::new(),
            });
            self.on_face.push(BTreeSet::new());
        }
        Ok(())
    }

    fn uses<'a>(&'a self, l: &[(usize, Sense)]) -> Vec<Use<'a>> {
        l.iter()
            .map(|&(e, sense)| {
                let edge = &self.edges[e];
                let (start, end) = match sense {
                    Sense::Same => (edge.v0, edge.v1),
                    Sense::Reversed => (edge.v1, edge.v0),
                };
                Use {
                    curve: &edge.curve,
                    t0: edge.t0,
                    t1: edge.t1,
                    start: self.verts[start],
                    end: self.verts[end],
                    sense,
                }
            })
            .collect()
    }

    /// The region of face `f` bounded by `loops`, facing the other way if
    /// `flip`.
    fn domain_of(
        &self,
        f: usize,
        flip: bool,
        loops: &[Vec<(usize, Sense)>],
    ) -> Result<Domain, BooleanError> {
        let uses: Vec<Vec<Use<'_>>> = loops.iter().map(|l| self.uses(l)).collect();
        let outer = if (self.faces[f].sense == Sense::Same) != flip {
            1.0
        } else {
            -1.0
        };
        Domain::new(&self.faces[f].surface, &uses, self.res(), outer).ok_or_else(|| {
            BooleanError::Unsupported {
                a: self.faces[f].name.clone(),
                b: String::from("its own boundary"),
                what: "a piece of the face whose boundary cannot be drawn; a cut within the model's resolution of a point the face comes to is the usual cause",
            }
        })
    }

    /// How far a ray from `p` must look to leave both solids.
    fn reach(&self, p: Point3) -> f64 {
        let mut b = BBox::empty();
        for fb in &self.face_boxes {
            b.add(Point3::from_array(fb.lo), 0.0);
            b.add(Point3::from_array(fb.hi), 0.0);
        }
        b.add(p, 0.0);
        let d = Vec3::new(b.hi[0] - b.lo[0], b.hi[1] - b.lo[1], b.hi[2] - b.lo[2]);
        2.0 * d.norm() + 1.0
    }

    fn contains(&self, f: usize, p: Point3) -> Containment {
        self.domains[f].contains(p, 10.0 * self.res())
    }

    fn boxes(&mut self) {
        let margin = 10.0 * self.res();
        self.edge_boxes = self
            .edges
            .iter()
            .map(|e| {
                let mut b = BBox::empty();
                let (n, extra) = match &e.curve {
                    Curve::Line(_) => (1, 0.0),
                    Curve::Circle(c) => (16, 0.02 * c.radius()),
                    Curve::Ellipse(el) => (16, 0.02 * el.major_radius()),
                    Curve::Nurbs(n) => {
                        // With positive weights a NURBS curve lies within
                        // the hull of its control points.
                        for &p in n.points() {
                            b.add(p, margin);
                        }
                        (0, 0.0)
                    }
                    Curve::Intersection(i) => {
                        // A cubic lies within the box of its control points.
                        for piece in i.bezier_pieces(e.t0.min(e.t1), e.t0.max(e.t1)) {
                            for p in piece {
                                b.add(p, margin);
                            }
                        }
                        (0, 0.0)
                    }
                };
                for k in 0..=n {
                    let t = e.t0 + (e.t1 - e.t0) * k as f64 / n as f64;
                    b.add(e.curve.point(t), margin + extra);
                }
                b
            })
            .collect();
        self.face_boxes = self
            .faces
            .iter()
            .map(|f| {
                let mut b = BBox::empty();
                for &(e, _) in f.loops.iter().flatten() {
                    let eb = &self.edge_boxes[e];
                    b.add(Point3::from_array(eb.lo), 0.0);
                    b.add(Point3::from_array(eb.hi), 0.0);
                }
                // Planes, cylinders and cones lie within the box of their
                // edges; spheres and tori can bulge beyond it, so they
                // take the box of the whole surface.
                let bulge = match &f.surface {
                    Surface::Sphere(s) => Some((s.frame().origin(), s.radius())),
                    Surface::Torus(t) => {
                        Some((t.frame().origin(), t.major_radius() + t.minor_radius()))
                    }
                    _ => None,
                };
                if let Some((c, r)) = bulge {
                    b.add(c, r + margin);
                }
                // So can freeform surfaces, as a barrel lofted through a
                // wider middle does; each lies within its control points.
                if let Surface::Nurbs(n) = &f.surface {
                    for &q in n.points() {
                        b.add(q, margin);
                    }
                }
                b
            })
            .collect();
    }

    /// The box in which faces `fa` and `fb` could meet, with room to
    /// spare so that a traced curve runs past both faces' boundaries.
    fn trace_region(&self, fa: usize, fb: usize) -> march::Region {
        let (a, b) = (&self.face_boxes[fa], &self.face_boxes[fb]);
        let mut lo = [0.0; 3];
        let mut hi = [0.0; 3];
        for k in 0..3 {
            lo[k] = a.lo[k].max(b.lo[k]);
            hi[k] = a.hi[k].min(b.hi[k]);
        }
        let d: f64 = (0..3)
            .map(|k| {
                let e = (hi[k] - lo[k]).max(0.0);
                e * e
            })
            .sum();
        let pad = 0.02 * scalar::sqrt(d) + 100.0 * self.res();
        for k in 0..3 {
            lo[k] -= pad;
            hi[k] += pad;
        }
        march::Region { lo, hi }
    }

    fn unsupported(&self, a: &str, b: &str, what: &'static str) -> BooleanError {
        BooleanError::Unsupported {
            a: a.to_owned(),
            b: b.to_owned(),
            what,
        }
    }

    /// Step 1: where each edge of one solid crosses each face of the other.
    fn edge_face(&mut self) -> Result<(), BooleanError> {
        let res = self.res();
        for e in 0..self.edges.len() {
            for f in 0..self.faces.len() {
                if self.edges[e].solid == self.faces[f].solid
                    || !self.edge_boxes[e].overlaps(&self.face_boxes[f])
                {
                    continue;
                }
                let edge = self.edges[e].clone();
                match geom::curve_surface(
                    &self.tol,
                    &edge.curve,
                    (edge.t0, edge.t1),
                    &self.faces[f].surface,
                ) {
                    CurveSurface::Contained => self.contained.push((e, f)),
                    CurveSurface::Points(ts) => {
                        let slack = 10.0 * res / edge.speed();
                        for t in ts {
                            let t = match edge.curve.period() {
                                Some(p) => edge.t0 + (t - edge.t0).rem_euclid(p),
                                None => t,
                            };
                            let t = match edge.curve.period() {
                                // Just before the start of a closed edge.
                                Some(p) if t > edge.t1 && t - edge.t1 > slack => t - p,
                                _ => t,
                            };
                            if t < edge.t0 - slack || t > edge.t1 + slack {
                                continue;
                            }
                            let p = edge.curve.point(t);
                            if self.contains(f, p) == Containment::Outside {
                                continue;
                            }
                            let v = self.vertex(p);
                            self.on_face[f].insert(v);
                            if v != edge.v0 && v != edge.v1 {
                                self.edges[e].splits.push((t, v));
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Edges lying in a face of the other solid pass through the vertices
    /// already found on that face, such as where its seam crosses the
    /// other solid; they are split there so the face's loops can join them.
    fn split_contained(&mut self) {
        let res = self.res();
        for (e, f) in self.contained.clone() {
            let on = self.vertices_on(f);
            let edge = self.edges[e].clone();
            let slack = 10.0 * res / edge.speed();
            for v in on {
                if v == edge.v0 || v == edge.v1 || edge.splits.iter().any(|&(_, x)| x == v) {
                    continue;
                }
                let p = self.verts[v];
                let t = edge.curve.closest_parameter(p);
                if edge.curve.point(t).distance(p) > 10.0 * res {
                    continue;
                }
                let t = match edge.curve.period() {
                    Some(period) => edge.t0 + (t - edge.t0).rem_euclid(period),
                    None => t,
                };
                if t > edge.t0 + slack && t < edge.t1 - slack {
                    self.edges[e].splits.push((t, v));
                }
            }
        }
    }

    /// Every vertex known to lie on face `f`.
    fn vertices_on(&self, f: usize) -> BTreeSet<usize> {
        let mut set = self.on_face[f].clone();
        for &(e, _) in self.faces[f].loops.iter().flatten() {
            let edge = &self.edges[e];
            set.insert(edge.v0);
            set.insert(edge.v1);
            set.extend(edge.splits.iter().map(|&(_, v)| v));
        }
        set
    }

    /// Step 2: the new edges where faces of the two solids cross.
    fn face_face(&mut self) -> Result<(), BooleanError> {
        let res = self.res();
        let (a_faces, b_faces): (Vec<usize>, Vec<usize>) =
            (0..self.faces.len()).partition(|&f| self.faces[f].solid == Solid::A);
        for &fa in &a_faces {
            for &fb in &b_faces {
                if !self.face_boxes[fa].overlaps(&self.face_boxes[fb]) {
                    continue;
                }
                let curves = match geom::surface_surface(
                    &self.tol,
                    &self.faces[fa].surface,
                    &self.faces[fb].surface,
                ) {
                    SurfaceSurface::Unsupported => {
                        // No closed form: trace the intersection where the
                        // two faces could meet.
                        match march::intersect(
                            &self.tol,
                            &self.faces[fa].surface,
                            &self.faces[fb].surface,
                            self.trace_region(fa, fb),
                        ) {
                            Some(c) => c,
                            None => {
                                return Err(self.unsupported(
                                    &self.faces[fa].name,
                                    &self.faces[fb].name,
                                    "surfaces that meet tangentially",
                                ));
                            }
                        }
                    }
                    SurfaceSurface::Coincident => continue,
                    SurfaceSurface::Curves(c) => c,
                };
                // A circle or an ellipse no wider than what counts as
                // touching is no curve: the surfaces touch at a point
                // there, as a plane does that passes a cone's tip by less
                // than can be told. Kept, it would bound a piece of face
                // too small to have an inside.
                let curves: Vec<Curve> = curves
                    .into_iter()
                    .filter(|c| match c {
                        Curve::Circle(k) => k.radius() > 10.0 * res,
                        Curve::Ellipse(e) => e.major_radius() > 10.0 * res,
                        _ => true,
                    })
                    .collect();
                // Equal cylinders whose axes cross touch where their two
                // ellipses cross each other. Where both faces reach such a
                // point it is a vertex: each ellipse is cut there, and four
                // edges leave it, square to one another in the plane the
                // two walls share at that point.
                let mut crossings = Vec::new();
                if let [Curve::Ellipse(e), Curve::Ellipse(_)] = &curves[..]
                    && matches!(
                        (&self.faces[fa].surface, &self.faces[fb].surface),
                        (Surface::Cylinder(_), Surface::Cylinder(_))
                    )
                {
                    let f = e.frame();
                    for side in [1.0, -1.0] {
                        let touch = f.origin() + f.y() * (side * e.minor_radius());
                        if self.contains(fa, touch) != Containment::Outside
                            && self.contains(fb, touch) != Containment::Outside
                        {
                            crossings.push(self.vertex(touch));
                        }
                    }
                }
                let mut candidates = self.vertices_on(fa);
                candidates.extend(self.vertices_on(fb));
                candidates.extend(crossings);
                // Ends of new edges already on either face: where two face
                // pairs meet along one curve, as tangent and transverse
                // faces of a tool can, the second finds the first's vertex
                // and the two edges merge.
                for &f in &[fa, fb] {
                    for &e in &self.faces[f].extra {
                        candidates.insert(self.edges[e].v0);
                        candidates.insert(self.edges[e].v1);
                    }
                }
                for curve in curves {
                    let mut on: Vec<(f64, usize)> = candidates
                        .iter()
                        .filter_map(|&v| {
                            let p = self.verts[v];
                            let t = curve.closest_parameter(p);
                            (curve.point(t).distance(p) <= 10.0 * res).then_some((t, v))
                        })
                        .collect();
                    on.sort_by(|x, y| x.0.total_cmp(&y.0));
                    let period = curve.period();
                    let closed = period.is_some();
                    let spans: Vec<(f64, usize, f64, usize)> = if let Some(period) = period {
                        if on.is_empty() {
                            // A whole closed curve with no vertex on it yet.
                            let mid = curve.point(period / 2.0);
                            if self.contains(fa, mid) == Containment::Inside
                                && self.contains(fb, mid) == Containment::Inside
                            {
                                let v = self.vertex(curve.point(0.0));
                                vec![(0.0, v, period, v)]
                            } else {
                                Vec::new()
                            }
                        } else {
                            (0..on.len())
                                .map(|k| {
                                    let (t0, v0) = on[k];
                                    let (t1, v1) = if k + 1 < on.len() {
                                        on[k + 1]
                                    } else {
                                        (on[0].0 + period, on[0].1)
                                    };
                                    (t0, v0, t1, v1)
                                })
                                .collect()
                        }
                    } else {
                        on.windows(2)
                            .map(|w| (w[0].0, w[0].1, w[1].0, w[1].1))
                            .collect()
                    };
                    for (t0, v0, t1, v1) in spans {
                        if (t1 - t0) * speed(&curve) <= res || (v0 == v1 && !closed) {
                            continue;
                        }
                        let mid = curve.point((t0 + t1) / 2.0);
                        if self.contains(fa, mid) != Containment::Inside
                            || self.contains(fb, mid) != Containment::Inside
                        {
                            continue;
                        }
                        // The same edge, found from another pair of faces
                        // meeting along it, is used again rather than made
                        // twice.
                        let same = (0..self.edges.len()).find(|&x| {
                            let o = &self.edges[x];
                            o.solid == Solid::New
                                && ((o.v0, o.v1) == (v0, v1) || (o.v0, o.v1) == (v1, v0))
                                && o.curve.point((o.t0 + o.t1) / 2.0).distance(mid) <= 10.0 * res
                        });
                        if let Some(x) = same {
                            for f in [fa, fb] {
                                if !self.faces[f].extra.contains(&x) {
                                    self.faces[f].extra.push(x);
                                }
                            }
                            continue;
                        }
                        let e = self.edges.len();
                        self.edges.push(WEdge {
                            curve: curve.clone(),
                            t0,
                            t1,
                            v0,
                            v1,
                            name: String::new(),
                            solid: Solid::New,
                            splits: Vec::new(),
                            between: Some((fa, fb)),
                        });
                        self.faces[fa].extra.push(e);
                        self.faces[fb].extra.push(e);
                    }
                }
            }
        }
        Ok(())
    }

    /// Step 3: split every edge at the vertices found on it.
    fn split_edges(&mut self) {
        for e in 0..self.edges.len() {
            let mut splits = core::mem::take(&mut self.edges[e].splits);
            if splits.is_empty() {
                continue;
            }
            splits.sort_by(|x, y| x.0.total_cmp(&y.0));
            splits.dedup_by_key(|s| s.1);
            let original = self.edges[e].clone();
            let mut chain = vec![e];
            let mut points: Vec<(f64, usize)> = vec![(original.t0, original.v0)];
            points.extend(splits);
            points.push((original.t1, original.v1));
            points.dedup_by_key(|s| s.1);
            // A closed edge split at its start would leave a repeated end.
            if points.len() < 2 {
                continue;
            }
            for (k, w) in points.windows(2).enumerate() {
                let piece = WEdge {
                    t0: w[0].0,
                    t1: w[1].0,
                    v0: w[0].1,
                    v1: w[1].1,
                    splits: Vec::new(),
                    ..original.clone()
                };
                if k == 0 {
                    self.edges[e] = piece;
                } else {
                    chain.push(self.edges.len());
                    self.edges.push(piece);
                }
            }
            for face in &mut self.faces {
                for l in &mut face.loops {
                    let mut out = Vec::with_capacity(l.len() + chain.len());
                    for &(x, sense) in l.iter() {
                        if x != e {
                            out.push((x, sense));
                        } else if sense == Sense::Same {
                            out.extend(chain.iter().map(|&c| (c, Sense::Same)));
                        } else {
                            out.extend(chain.iter().rev().map(|&c| (c, Sense::Reversed)));
                        }
                    }
                    *l = out;
                }
            }
            self.pieces.insert(e, chain);
        }
    }

    /// Edges of the two solids that coincide become one edge.
    fn merge_overlaps(&mut self) {
        let res = self.res();
        let mut by_ends: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (i, e) in self.edges.iter().enumerate() {
            by_ends
                .entry((e.v0.min(e.v1), e.v0.max(e.v1)))
                .or_default()
                .push(i);
        }
        for group in by_ends.values() {
            for (k, &i) in group.iter().enumerate() {
                if self.merged.contains_key(&i) {
                    continue;
                }
                for &j in &group[k + 1..] {
                    if self.merged.contains_key(&j) || self.edges[i].solid == self.edges[j].solid {
                        continue;
                    }
                    let (ei, ej) = (&self.edges[i], &self.edges[j]);
                    let mi = ei.curve.point((ei.t0 + ei.t1) / 2.0);
                    let mj = ej.curve.point((ej.t0 + ej.t1) / 2.0);
                    if mi.distance(mj) > 10.0 * res {
                        continue;
                    }
                    let flip = if ei.v0 != ei.v1 {
                        ei.v0 != ej.v0
                    } else {
                        let ti = ei.curve.derivatives(ei.t0).first;
                        let tj = ej.curve.derivatives(ej.t0).first;
                        ti.dot(tj) < 0.0
                    };
                    self.merged.insert(j, (i, flip));
                }
            }
        }
        if self.merged.is_empty() {
            return;
        }
        let merged = self.merged.clone();
        let map = |(x, s): (usize, Sense)| match merged.get(&x) {
            Some(&(y, true)) => (y, s.flipped()),
            Some(&(y, false)) => (y, s),
            None => (x, s),
        };
        for face in &mut self.faces {
            for l in &mut face.loops {
                for u in l.iter_mut() {
                    *u = map(*u);
                }
            }
            for x in &mut face.extra {
                *x = map((*x, Sense::Same)).0;
            }
        }
    }

    /// Edges of one solid lying inside a face of the other become new
    /// boundaries on that face.
    fn imprint_contained(&mut self) {
        for (e, f) in self.contained.clone() {
            let chain = self.pieces.get(&e).cloned().unwrap_or_else(|| vec![e]);
            for piece in chain {
                let piece = self.merged.get(&piece).map_or(piece, |&(y, _)| y);
                let on_boundary = self.faces[f]
                    .loops
                    .iter()
                    .flatten()
                    .any(|&(x, _)| x == piece);
                if on_boundary || self.faces[f].extra.contains(&piece) {
                    continue;
                }
                let edge = &self.edges[piece];
                let mid = edge.curve.point((edge.t0 + edge.t1) / 2.0);
                if self.contains(f, mid) == Containment::Inside {
                    self.faces[f].extra.push(piece);
                }
            }
        }
    }

    fn end_vertex(&self, (e, s): (usize, Sense)) -> usize {
        match s {
            Sense::Same => self.edges[e].v1,
            Sense::Reversed => self.edges[e].v0,
        }
    }

    fn start_vertex(&self, (e, s): (usize, Sense)) -> usize {
        match s {
            Sense::Same => self.edges[e].v0,
            Sense::Reversed => self.edges[e].v1,
        }
    }

    /// The outward normal of face `f` at a point on it.
    fn normal(&self, f: usize, p: Point3) -> Vec3 {
        let face = &self.faces[f];
        let (u, v) = face.surface.closest_parameters(p);
        let n = face.surface.normal(u, v);
        if face.sense == Sense::Same { n } else { -n }
    }

    /// The direction a half-edge leaves its start, a little way along it.
    fn leaving(&self, (e, s): (usize, Sense)) -> Vec3 {
        let edge = &self.edges[e];
        let step = (edge.t1 - edge.t0) * 1e-4;
        let (t, dt) = match s {
            Sense::Same => (edge.t0, step),
            Sense::Reversed => (edge.t1, -step),
        };
        edge.curve.point(t + dt) - edge.curve.point(t)
    }

    /// Step 4: cut each face into fragments along its new edges.
    fn fragments(&mut self) -> Result<Vec<Fragment>, BooleanError> {
        let mut out = Vec::new();
        for f in 0..self.faces.len() {
            let mut halves: Vec<(usize, Sense)> =
                self.faces[f].loops.iter().flatten().copied().collect();
            for &e in &self.faces[f].extra {
                halves.push((e, Sense::Same));
                halves.push((e, Sense::Reversed));
            }
            let loops = self.trace(f, false, &halves)?;
            for fl in self.group(f, false, loops)? {
                let class = self.classify(f, &fl)?;
                out.push(Fragment {
                    face: f,
                    loops: fl,
                    class,
                });
            }
        }
        Ok(out)
    }

    /// Links half-edges on face `f` into loops that each keep the region
    /// on their left, seen from outside (from inside if `flip`): at every
    /// vertex the walk takes the next edge clockwise from the way it came.
    fn trace(
        &self,
        f: usize,
        flip: bool,
        halves: &[(usize, Sense)],
    ) -> Result<Vec<Vec<(usize, Sense)>>, BooleanError> {
        let fail =
            |what: &str| BooleanError::Internal(format!("{what} on face {}", self.faces[f].name));
        // Two directions across the face at a vertex. A face with no
        // normal there, as a surface may have where it comes to a point,
        // has none, and its boundary cannot be traced.
        let basis = |v: usize| -> Result<(Vec3, Vec3), BooleanError> {
            let n = self.normal(f, self.verts[v]);
            let n = if flip { -n } else { n };
            let x = any_perpendicular(n)
                .ok_or_else(|| fail("find which way the face lies at a vertex"))?;
            Ok((x, n.cross(x)))
        };
        let mut outgoing: BTreeMap<usize, Vec<(f64, usize)>> = BTreeMap::new();
        for (i, &h) in halves.iter().enumerate() {
            let v = self.start_vertex(h);
            let (x, y) = basis(v)?;
            let d = self.leaving(h);
            outgoing
                .entry(v)
                .or_default()
                .push((scalar::atan2(d.dot(y), d.dot(x)), i));
        }
        for list in outgoing.values_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        }
        let mut used = vec![false; halves.len()];
        let mut loops = Vec::new();
        for start in 0..halves.len() {
            if used[start] {
                continue;
            }
            let mut lp = Vec::new();
            let mut h = start;
            loop {
                if used[h] {
                    return Err(fail("trace a boundary"));
                }
                used[h] = true;
                lp.push(halves[h]);
                let v = self.end_vertex(halves[h]);
                let (x, y) = basis(v)?;
                let back = self.leaving((halves[h].0, halves[h].1.flipped()));
                let back_angle = scalar::atan2(back.dot(y), back.dot(x));
                let list = outgoing.get(&v).ok_or_else(|| fail("close a loop"))?;
                let twin = (halves[h].0, halves[h].1.flipped());
                let candidates: Vec<&(f64, usize)> = list
                    .iter()
                    .filter(|&&(_, i)| halves[i] != twin || list.len() == 1)
                    .collect();
                h = candidates
                    .iter()
                    .filter(|&&&(a, _)| a < back_angle)
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .or_else(|| candidates.iter().max_by(|a, b| a.0.total_cmp(&b.0)))
                    .map(|&&(_, i)| i)
                    .ok_or_else(|| fail("close a loop"))?;
                if h == start {
                    break;
                }
            }
            loops.push(lp);
        }
        Ok(loops)
    }

    /// Groups loops into faces: outer loops enclose positive area seen from
    /// outside, holes negative, and each hole belongs to the smallest outer
    /// loop around it.
    fn group(
        &self,
        f: usize,
        flip: bool,
        loops: Vec<Vec<(usize, Sense)>>,
    ) -> Result<Vec<Loops>, BooleanError> {
        let d = self.domain_of(f, flip, &loops)?;
        let same = (self.faces[f].sense == Sense::Same) != flip;
        let sign = if same { 1.0 } else { -1.0 };
        let areas: Vec<f64> = (0..loops.len()).map(|i| d.area(i) * sign).collect();
        let outers: Vec<usize> = (0..loops.len()).filter(|&i| areas[i] > 0.0).collect();
        let mut groups: BTreeMap<usize, Vec<usize>> =
            outers.iter().map(|&o| (o, vec![o])).collect();
        for i in (0..loops.len()).filter(|&i| areas[i] <= 0.0) {
            // A loop running along the hole's own edges the other way is
            // the region on the hole's far side, never around it.
            let shares = |o: usize| {
                loops[i]
                    .iter()
                    .any(|&(e, _)| loops[o].iter().any(|&(x, _)| x == e))
            };
            let owner = outers
                .iter()
                .copied()
                .filter(|&o| !shares(o) && d.loop_inside(i, o))
                .min_by(|&a, &b| areas[a].total_cmp(&areas[b]))
                .ok_or_else(|| {
                    BooleanError::Internal(format!("place a hole in face {}", self.faces[f].name))
                })?;
            groups.get_mut(&owner).expect("an outer loop").push(i);
        }
        Ok(groups
            .into_values()
            .map(|members| members.iter().map(|&i| loops[i].clone()).collect())
            .collect())
    }

    /// Step 5: where a fragment lies relative to the other solid.
    fn classify(&self, f: usize, loops: &[Vec<(usize, Sense)>]) -> Result<Class, BooleanError> {
        let other = match self.faces[f].solid {
            Solid::A => Solid::B,
            _ => Solid::A,
        };
        let res = self.res();
        let others: Vec<usize> = (0..self.faces.len())
            .filter(|&g| self.faces[g].solid == other)
            .collect();
        // A fragment lies on a face of the other solid if a point of it
        // does and its whole boundary does too. A point may happen to lie
        // on a face the fragment only passes close to or touches, as
        // under a cylinder that just clears a flat side; that point says
        // nothing about inside or outside either, so another is taken.
        let mut q = None;
        for candidate in self.interior_points(f, loops)? {
            let mut close = false;
            for &g in &others {
                let on_surface =
                    geom::surface_distance(candidate, &self.faces[g].surface) <= 10.0 * res;
                if on_surface && self.contains(g, candidate) != Containment::Outside {
                    // Faces that lie on one another face the same way or
                    // opposite ways. A point close to a face that crosses
                    // this one, as near any edge between them, is not on
                    // it.
                    let facing = self.normal(f, candidate).dot(self.normal(g, candidate));
                    if facing.abs() > 0.5 {
                        if self.lies_on(loops, g) {
                            return Ok(Class::On {
                                same: facing > 0.0,
                                face: g,
                            });
                        }
                        close = true;
                    }
                }
            }
            if !close {
                q = Some(candidate);
                break;
            }
        }
        let q = q.ok_or_else(|| {
            BooleanError::Internal(format!(
                "find a point of a piece of face {} clear of the other body's faces",
                self.faces[f].name
            ))
        })?;
        for d in RAYS {
            let d = Vec3::new(d[0], d[1], d[2]).normalized().expect("non-zero");
            let mut count = 0;
            let mut clean = true;
            for &g in &others {
                let hits = geom::ray_surface(q, d, &self.faces[g].surface, self.reach(q), res);
                for (t, cos) in hits {
                    if t <= 10.0 * res {
                        continue;
                    }
                    if cos.abs() < 1e-6 {
                        clean = false;
                        break;
                    }
                    match self.domains[g].contains(q + d * t, 100.0 * res) {
                        Containment::Inside => count += 1,
                        Containment::Boundary => {
                            clean = false;
                            break;
                        }
                        Containment::Outside => {}
                    }
                }
                if !clean {
                    break;
                }
            }
            if clean {
                return Ok(if count % 2 == 1 {
                    Class::Inside
                } else {
                    Class::Outside
                });
            }
        }
        Err(BooleanError::Internal(format!(
            "classify a piece of face {}",
            self.faces[f].name
        )))
    }

    /// Points well inside a fragment, the best first: a little way in from
    /// its outer edges, the longest first, from the middle of each and
    /// then from a quarter and three quarters of the way along.
    fn interior_points(
        &self,
        f: usize,
        loops: &[Vec<(usize, Sense)>],
    ) -> Result<Vec<Point3>, BooleanError> {
        let d = self.domain_of(f, false, loops)?;
        let mut outer = loops[0].clone();
        if outer.is_empty() {
            return Err(BooleanError::Internal(String::from(
                "find an empty loop's middle",
            )));
        }
        outer.sort_by(|a, b| {
            self.edges[b.0]
                .length()
                .total_cmp(&self.edges[a.0].length())
        });
        let mut found = Vec::new();
        let mut degenerate = false;
        for share in [0.5, 0.25, 0.75] {
            for &(e, s) in outer.iter().take(4) {
                let edge = &self.edges[e];
                let der = edge
                    .curve
                    .derivatives(edge.t0 + (edge.t1 - edge.t0) * share);
                let tangent = if s == Sense::Same {
                    der.first
                } else {
                    -der.first
                };
                let m = der.point;
                let n = self.normal(f, m);
                let Some(inward) = n.cross(tangent).normalized() else {
                    degenerate = true;
                    continue;
                };
                // Well inside: clear of the fragment's whole boundary by
                // a quarter of the step taken in from the edge. A point
                // merely not on the boundary may lie a hair from the far
                // side of a thin fragment, and so a hair from whatever
                // cut it there, and be taken to lie on that. The step is
                // halved until the point is clear, or the clearance
                // asked would be under the resolution.
                let mut delta = 0.05 * edge.length();
                while delta / 4.0 >= self.res() {
                    let surface = &self.faces[f].surface;
                    let (u, v) = surface.closest_parameters(m + inward * delta);
                    let q = surface.point(u, v);
                    if d.contains(q, delta / 4.0) == Containment::Inside {
                        found.push(q);
                        break;
                    }
                    delta /= 2.0;
                }
            }
        }
        if found.is_empty() {
            return Err(BooleanError::Internal(if degenerate {
                String::from("find the inside of a degenerate edge")
            } else {
                format!(
                    "find a point inside a piece of face {}: the piece is thinner than the model can tell apart, as where a cut passes within its resolution of an edge or of a point the face comes to",
                    self.faces[f].name
                )
            }));
        }
        Ok(found)
    }

    /// True if a fragment's whole boundary lies on the surface of face
    /// `g`, sampled along each of its edges.
    fn lies_on(&self, loops: &[Vec<(usize, Sense)>], g: usize) -> bool {
        let res = self.res();
        loops.iter().flatten().all(|&(e, _)| {
            let edge = &self.edges[e];
            (0..=4).all(|k| {
                let t = edge.t0 + (edge.t1 - edge.t0) * f64::from(k) / 4.0;
                geom::surface_distance(edge.curve.point(t), &self.faces[g].surface) <= 10.0 * res
            })
        })
    }

    /// Step 6a: the fragments the operation keeps.
    fn select(&self, fragments: &[Fragment], op: BooleanOp) -> Result<Vec<Kept>, BooleanError> {
        let mut kept = Vec::new();
        for (i, fr) in fragments.iter().enumerate() {
            let from_a = self.faces[fr.face].solid == Solid::A;
            let keep = match (op, from_a, fr.class) {
                (BooleanOp::Union, _, Class::Outside) => Some(false),
                (BooleanOp::Union, true, Class::On { same: true, .. }) => Some(false),
                (BooleanOp::Subtract, true, Class::Outside) => Some(false),
                (BooleanOp::Subtract, true, Class::On { same: false, .. }) => Some(false),
                (BooleanOp::Subtract, false, Class::Inside) => Some(true),
                (BooleanOp::Intersect, _, Class::Inside) => Some(false),
                (BooleanOp::Intersect, true, Class::On { same: true, .. }) => Some(false),
                _ => None,
            };
            if let Some(reversed) = keep {
                kept.push(Kept {
                    fragment: i,
                    reversed,
                });
            }
        }
        Ok(kept)
    }

    /// Step 6b: sew the kept fragments into a body. Fragments on the same
    /// surface that meet along an edge become one face, and edges that
    /// continue one another through a vertex become one edge.
    fn assemble(&mut self, fragments: &[Fragment], kept: &[Kept]) -> Result<Body, BooleanError> {
        let mut faces: Vec<RFace> = kept
            .iter()
            .enumerate()
            .map(|(k, kp)| {
                let fr = &fragments[kp.fragment];
                let loops = if kp.reversed {
                    fr.loops
                        .iter()
                        .map(|l| l.iter().rev().map(|&(e, s)| (e, s.flipped())).collect())
                        .collect()
                } else {
                    fr.loops.clone()
                };
                RFace {
                    face: fr.face,
                    reversed: kp.reversed,
                    loops,
                    members: vec![k],
                }
            })
            .collect();
        self.check_closed(&faces, &self.edges)?;
        self.reseam(&mut faces);
        self.check_closed(&faces, &self.edges)?;
        let mut faces = self.merge_faces(faces)?;
        let mut edges = self.edges.clone();
        // A pole must stay a vertex: meshing and integration rely on it.
        let mut poles = BTreeSet::new();
        for rf in &faces {
            let surface = &self.faces[rf.face].surface;
            for &(e, _) in rf.loops.iter().flatten() {
                for v in [edges[e].v0, edges[e].v1] {
                    let (u, w) = surface.closest_parameters(self.verts[v]);
                    if surface.derivatives(u, w).du.norm() <= self.res() {
                        poles.insert(v);
                    }
                }
            }
        }
        merge_edges(&mut faces, &mut edges, &poles, self.res());
        self.check_closed(&faces, &edges)?;
        let users = users(&faces);

        // Names: faces first, then edges and vertices from the faces.
        let mut b = BodyBuilder::new(BodyKind::Solid, self.tol);
        let face_names = self.face_names(&mut b, fragments, kept, &faces, &edges)?;
        let mut edge_names = BTreeMap::new();
        for (&e, u) in &users {
            let (fa, fb) = (face_names[u[0].0], face_names[u[1].0]);
            let name = if fa == fb {
                // The same face on both sides: a seam, which has its own
                // name, or an edge left where two faces only touched
                // along a line, which has none and is no edge of a
                // solid.
                if edges[e].name.is_empty() {
                    return Err(BooleanError::Internal(format!(
                        "name an edge with face {} on both sides of it; faces that only touch along a line, as two round walls that just meet do, are the usual cause",
                        b.names().text(fa)
                    )));
                }
                parse(&mut b, &edges[e].name)?
            } else {
                b.names().edge(fa, fb)?
            };
            edge_names.insert(e, name);
        }
        // The faces round a vertex make a ring, each joined to the next
        // along an edge. Where they make more than one ring the result
        // touches itself at that point. Two pieces may: the halves of a
        // rod that a hole of its own width has cut through meet at two
        // points, and are two sound solids that share those vertices, a
        // place having one vertex however many pieces reach it. A single
        // piece that touches itself at a point is refused, as one that
        // touches itself along an edge is.
        let mut node: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for &e in users.keys() {
            for end in 0..2 {
                let n = node.len();
                node.insert((e, end), n);
            }
        }
        let mut rings = UnionFind::new(node.len());
        for rf in &faces {
            for l in &rf.loops {
                for (i, &(e, s)) in l.iter().enumerate() {
                    let (next, next_sense) = l[(i + 1) % l.len()];
                    let arrives = usize::from(s == Sense::Same);
                    let leaves = usize::from(next_sense != Sense::Same);
                    rings.join(node[&(e, arrives)], node[&(next, leaves)]);
                }
            }
        }
        let mut pieces = UnionFind::new(faces.len());
        for u in users.values() {
            pieces.join(u[0].0, u[1].0);
        }
        // For each vertex, the piece each of its rings belongs to.
        let mut rings_at: BTreeMap<usize, BTreeMap<usize, usize>> = BTreeMap::new();
        let mut vertex_faces: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (&e, u) in &users {
            for (end, v) in [edges[e].v0, edges[e].v1].into_iter().enumerate() {
                rings_at
                    .entry(v)
                    .or_default()
                    .insert(rings.root(node[&(e, end)]), pieces.root(u[0].0));
                vertex_faces
                    .entry(v)
                    .or_default()
                    .extend(u.iter().map(|x| x.0));
            }
        }
        for (&v, of) in &rings_at {
            let mut seen = BTreeSet::new();
            if of.values().any(|&piece| !seen.insert(piece)) {
                let p = self.verts[v];
                return Err(BooleanError::NonManifold(format!(
                    "the point ({}, {}, {})",
                    p.x, p.y, p.z
                )));
            }
        }
        let mut vertex_names = BTreeMap::new();
        for (&v, fs) in &vertex_faces {
            let names: Vec<_> = fs.iter().map(|&k| face_names[k]).collect();
            let name = match (&names[..], self.vert_names.get(&v)) {
                ([_], Some(text)) => parse(&mut b, text)?,
                _ => b.names().vertex(&names)?,
            };
            vertex_names.insert(v, name);
        }
        let edge_names = unique(&mut b, edge_names)?;
        let vertex_names = unique(&mut b, vertex_names)?;

        // Where bodies are a hair apart, points of theirs within the
        // resolution are one vertex, and an edge is let end at a vertex
        // up to ten resolutions off its curve, since a traced edge and the
        // point it is meant to reach are found apart. The body made has
        // to have every edge end within one resolution of its vertex. So
        // a vertex that some edge misses by more is moved, if there is a
        // place for it: the middle of the box round its edges' ends, when
        // every end and every face round it is then within the
        // resolution. Otherwise it stays, and the body is refused as not
        // valid, as before.
        let res = self.res();
        let mut ends: BTreeMap<usize, Vec<Point3>> = BTreeMap::new();
        for &e in users.keys() {
            let edge = &edges[e];
            ends.entry(edge.v0)
                .or_default()
                .push(edge.curve.point(edge.t0));
            ends.entry(edge.v1)
                .or_default()
                .push(edge.curve.point(edge.t1));
        }
        for (&v, points) in &ends {
            let here = self.verts[v];
            if points.iter().all(|q| q.distance(here) <= res) {
                continue;
            }
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for q in points {
                for (k, x) in [q.x, q.y, q.z].into_iter().enumerate() {
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
            let middle = Point3::new(
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            );
            let on_faces = vertex_faces.get(&v).is_none_or(|fs| {
                fs.iter().all(|&k| {
                    geom::surface_distance(middle, &self.faces[faces[k].face].surface) <= res
                })
            });
            if on_faces && points.iter().all(|q| q.distance(middle) <= res) {
                self.verts[v] = middle;
            }
        }
        let mut vids = BTreeMap::new();
        for (&v, &name) in &vertex_names {
            vids.insert(v, b.add_vertex(self.verts[v], name));
        }
        let mut eids = BTreeMap::new();
        for (&e, &name) in &edge_names {
            let edge = &edges[e];
            let c = b.add_curve(edge.curve.clone());
            eids.insert(
                e,
                b.add_edge(c, [edge.t0, edge.t1], vids[&edge.v0], vids[&edge.v1], name),
            );
        }
        let mut fids = Vec::with_capacity(faces.len());
        for (k, rf) in faces.iter().enumerate() {
            let face = &self.faces[rf.face];
            let s = b.add_surface(face.surface.clone());
            let sense = if rf.reversed {
                face.sense.flipped()
            } else {
                face.sense
            };
            let id = b.add_face(s, sense, face_names[k]);
            for l in &rf.loops {
                let uses: Vec<_> = l.iter().map(|&(e, s)| (eids[&e], s)).collect();
                b.add_loop(id, &uses);
            }
            fids.push(id);
        }
        // Shells: faces connected through shared edges.
        let mut sets = UnionFind::new(faces.len());
        for u in users.values() {
            sets.join(u[0].0, u[1].0);
        }
        let shells = sets.groups();
        // A shell enclosing positive volume bounds a solid; one enclosing
        // negative volume bounds a void, which belongs to the solid around
        // it. Each void goes to the one outer shell whose box holds it;
        // where several could, the boolean refuses rather than guess.
        let mut sorted: Vec<(Vec<usize>, f64, BBox)> = Vec::with_capacity(shells.len());
        if shells.len() > 1 {
            // Each shell as a solid of its own, to measure.
            let mut probe = b.clone();
            for members in &shells {
                let fs: Vec<_> = members.iter().map(|&k| fids[k]).collect();
                let shell = probe.add_shell(&fs);
                probe.add_lump(&[shell]);
            }
            let probe = probe.finish().map_err(BooleanError::Invalid)?;
            for members in &shells {
                let fs: Vec<_> = members.iter().map(|&k| fids[k]).collect();
                let volume = shell_volume(&probe, &fs);
                let mut bb = BBox::empty();
                for &k in members {
                    for &(e, _) in faces[k].loops.iter().flatten() {
                        let edge = &edges[e];
                        for m in 0..=8 {
                            let t = edge.t0 + (edge.t1 - edge.t0) * f64::from(m) / 8.0;
                            bb.add(edge.curve.point(t), 0.0);
                        }
                    }
                }
                sorted.push((members.clone(), volume, bb));
            }
        } else {
            for members in &shells {
                sorted.push((members.clone(), 1.0, BBox::empty()));
            }
        }
        let outers: Vec<usize> = (0..sorted.len()).filter(|&i| sorted[i].1 > 0.0).collect();
        let mut voids_of: Vec<Vec<usize>> = vec![Vec::new(); sorted.len()];
        for v in (0..sorted.len()).filter(|&i| sorted[i].1 <= 0.0) {
            let holds = |o: usize| {
                let (a, b) = (&sorted[o].2, &sorted[v].2);
                (0..3).all(|k| a.lo[k] <= b.lo[k] && b.hi[k] <= a.hi[k])
            };
            let around: Vec<usize> = outers.iter().copied().filter(|&o| holds(o)).collect();
            match around[..] {
                [o] => voids_of[o].push(v),
                _ => return Err(BooleanError::Voids),
            }
        }
        for &o in &outers {
            let shell_of = |i: usize, b: &mut BodyBuilder| {
                let fs: Vec<_> = sorted[i].0.iter().map(|&k| fids[k]).collect();
                b.add_shell(&fs)
            };
            let mut lump = vec![shell_of(o, &mut b)];
            for &v in &voids_of[o] {
                lump.push(shell_of(v, &mut b));
            }
            b.add_lump(&lump);
        }
        b.finish().map_err(BooleanError::Invalid)
    }

    /// Every edge must be used twice, once each way.
    fn check_closed(&self, faces: &[RFace], edges: &[WEdge]) -> Result<(), BooleanError> {
        for (&e, u) in &users(faces) {
            if !(u.len() == 2 && u[0].1 != u[1].1) {
                let at = edge_label(&edges[e], &self.faces);
                return Err(if u.len() > 2 {
                    BooleanError::NonManifold(at)
                } else {
                    BooleanError::Internal(format!("close the result along {at}"))
                });
            }
        }
        Ok(())
    }

    /// The outward normal of a result face at `p`.
    fn outward(&self, rf: &RFace, p: Point3) -> Vec3 {
        let n = self.normal(rf.face, p);
        if rf.reversed { -n } else { n }
    }

    /// Whether edge `e` runs along a seam of face `f`: the face's own
    /// boundary uses it both ways.
    fn is_seam(&self, e: usize, f: usize) -> bool {
        let uses = || self.faces[f].loops.iter().flatten().filter(|u| u.0 == e);
        uses().any(|u| u.1 == Sense::Same) && uses().any(|u| u.1 == Sense::Reversed)
    }

    /// The edges of a result face that it uses both ways: its seams.
    fn seams(f: &RFace) -> BTreeSet<usize> {
        let halves: Vec<(usize, Sense)> = f.loops.iter().flatten().copied().collect();
        halves
            .iter()
            .filter(|(x, s)| {
                *s == Sense::Same && halves.iter().any(|(y, t)| y == x && *t == Sense::Reversed)
            })
            .map(|h| h.0)
            .collect()
    }

    /// The vertices at which the seams of a result face end.
    fn seam_ends(&self, f: &RFace) -> BTreeSet<usize> {
        Self::seams(f)
            .into_iter()
            .flat_map(|e| [self.edges[e].v0, self.edges[e].v1])
            .collect()
    }

    /// Gives two bands of one cylinder or cone that meet round a circle,
    /// their seams at different places, one seam: the second band's is
    /// drawn again as the first's carried on across it, and the band is
    /// put on the first's surface, so that the two are then joined as one
    /// face. Where a seam falls is an accident of how a surface was
    /// written down, and the faces of a solid should not depend on it.
    /// A band that is not plain, a strip between two circles, is left
    /// alone and stays a face of its own.
    fn reseam(&mut self, faces: &mut [RFace]) {
        let mut tried = BTreeSet::new();
        loop {
            let mut found = None;
            for (&e, u) in &users(faces) {
                let (k1, k2) = (u[0].0, u[1].0);
                if k1 == k2 {
                    continue;
                }
                let (a, b) = (&faces[k1], &faces[k2]);
                if a.face == b.face
                    || !matches!(
                        self.faces[a.face].surface,
                        Surface::Cylinder(_) | Surface::Cone(_)
                    )
                {
                    continue;
                }
                let edge = &self.edges[e];
                let mid = edge.curve.point((edge.t0 + edge.t1) / 2.0);
                if geom::surface_surface(
                    &self.tol,
                    &self.faces[a.face].surface,
                    &self.faces[b.face].surface,
                ) != SurfaceSurface::Coincident
                    || self.outward(a, mid).dot(self.outward(b, mid)) <= 0.0
                {
                    continue;
                }
                let (ends_a, ends_b) = (self.seam_ends(a), self.seam_ends(b));
                if ends_a.is_empty() || ends_b.is_empty() || !ends_a.is_disjoint(&ends_b) {
                    continue;
                }
                // The band whose seam ends on this edge keeps it.
                for v in [edge.v0, edge.v1] {
                    for (keep, turn, ends) in [(k1, k2, &ends_a), (k2, k1, &ends_b)] {
                        if found.is_none() && ends.contains(&v) && !tried.contains(&(keep, turn)) {
                            found = Some((keep, turn, v));
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            let Some((keep, turn, at)) = found else {
                return;
            };
            tried.insert((keep, turn));
            self.reseam_band(faces, keep, turn, at);
        }
    }

    /// Draws the seam of band `turn` again as the seam of band `keep`,
    /// which ends at vertex `at` on the circle between them, carried on
    /// across it. Returns whether it did.
    fn reseam_band(&mut self, faces: &mut [RFace], keep: usize, turn: usize, at: usize) -> bool {
        let res = self.res();
        let [outline] = &faces[turn].loops[..] else {
            return false;
        };
        let outline = outline.clone();
        let own = Self::seams(&faces[turn]);
        let kept: BTreeSet<usize> = faces[keep].loops.iter().flatten().map(|h| h.0).collect();
        // The seam that is kept, a straight line through `at`.
        let Some(&seam) = Self::seams(&faces[keep])
            .iter()
            .find(|&&e| self.edges[e].v0 == at || self.edges[e].v1 == at)
        else {
            return false;
        };
        let line = self.edges[seam].curve.clone();
        if !matches!(line, Curve::Line(_)) {
            return false;
        }
        let t_at = if self.edges[seam].v0 == at {
            self.edges[seam].t0
        } else {
            self.edges[seam].t1
        };
        // The band is a strip between two circles: what is not its seam
        // lies on the circle it shares with the other band, or on one far
        // circle.
        let far: Vec<usize> = outline
            .iter()
            .map(|h| h.0)
            .filter(|e| !own.contains(e) && !kept.contains(e))
            .collect();
        let Some(Curve::Circle(circle)) = far.first().map(|&e| self.edges[e].curve.clone()) else {
            return false;
        };
        let (centre, axis) = (circle.frame().origin(), circle.frame().z());
        let round = |e: usize| match &self.edges[e].curve {
            Curve::Circle(k) => Some((k.frame().origin(), k.radius())),
            _ => None,
        };
        if outline
            .iter()
            .any(|h| !own.contains(&h.0) && round(h.0).is_none())
            || far.iter().any(|&e| {
                round(e).is_none_or(|(o, r)| {
                    o.distance(centre) > res || (r - circle.radius()).abs() > res
                })
            })
        {
            return false;
        }
        // Where the kept seam, carried on, meets the far circle.
        let height = |t: f64| (line.point(t) - centre).dot(axis);
        let (h0, h1) = (height(t_at), height(t_at + 1.0));
        if (h1 - h0).abs() <= 1e-12 || h0.abs() <= res {
            return false;
        }
        let t_far = t_at - h0 / (h1 - h0);
        let p = line.point(t_far);
        if ((p - centre).norm() - circle.radius()).abs() > res {
            return false;
        }
        // The far edge it falls on, divided there unless it falls on a
        // vertex.
        let mut on = None;
        for &e in &far {
            let edge = &self.edges[e];
            let mut t = edge.curve.closest_parameter(p);
            if let Some(period) = edge.curve.period() {
                t = scalar::raised_to(t, edge.t0 - 1e-12, period);
                if t > edge.t1 + 1e-12 {
                    t -= period;
                }
            }
            if t >= edge.t0 - 1e-12 && edge.curve.point(t).distance(p) <= res {
                on = Some((e, t));
                break;
            }
        }
        let Some((e, t)) = on else {
            return false;
        };
        let v = self.vertex(p);
        if v != self.edges[e].v0 && v != self.edges[e].v1 {
            let whole = self.edges[e].clone();
            let second = self.edges.len();
            self.edges[e] = WEdge {
                t1: t,
                v1: v,
                ..whole.clone()
            };
            self.edges.push(WEdge {
                t0: t,
                v0: v,
                ..whole
            });
            let divide = |l: &mut Loop| {
                *l = l
                    .iter()
                    .flat_map(|&(x, s)| match (x == e, s) {
                        (false, _) => vec![(x, s)],
                        (true, Sense::Same) => vec![(e, s), (second, s)],
                        (true, Sense::Reversed) => vec![(second, s), (e, s)],
                    })
                    .collect();
            };
            faces.iter_mut().flat_map(|f| &mut f.loops).for_each(divide);
            self.faces
                .iter_mut()
                .flat_map(|f| &mut f.loops)
                .for_each(divide);
        }
        // The band's outline again: round the far circle from the new
        // seam, along the seam, round the shared circle, and back.
        let outline = faces[turn].loops[0].clone();
        let chain = |shared: bool, from: usize| -> Option<Loop> {
            let start = outline.iter().position(|h| own.contains(&h.0))?;
            let mut halves: Loop = (0..outline.len())
                .map(|i| outline[(start + i) % outline.len()])
                .filter(|h| !own.contains(&h.0) && kept.contains(&h.0) == shared)
                .collect();
            let first = halves.iter().position(|&h| self.start_vertex(h) == from)?;
            halves.rotate_left(first);
            let joined = halves
                .windows(2)
                .all(|w| self.end_vertex(w[0]) == self.start_vertex(w[1]));
            (joined && self.end_vertex(*halves.last()?) == from).then_some(halves)
        };
        let (Some(far_side), Some(near_side)) = (chain(false, v), chain(true, at)) else {
            return false;
        };
        let forward = t_at < t_far;
        let carried = self.edges.len();
        let model = self.edges[seam].clone();
        self.edges.push(WEdge {
            t0: t_at.min(t_far),
            t1: t_at.max(t_far),
            v0: if forward { at } else { v },
            v1: if forward { v } else { at },
            splits: Vec::new(),
            ..model
        });
        let (out, back) = if forward {
            (Sense::Same, Sense::Reversed)
        } else {
            (Sense::Reversed, Sense::Same)
        };
        let mut again = far_side;
        again.push((carried, back));
        again.extend(near_side);
        again.push((carried, out));
        let (face, reversed) = (faces[keep].face, faces[keep].reversed);
        faces[turn].loops = vec![again];
        faces[turn].face = face;
        faces[turn].reversed = reversed;
        true
    }

    /// Joins faces that lie on one surface, facing the same way, across
    /// the edges between them.
    fn merge_faces(&self, faces: Vec<RFace>) -> Result<Vec<RFace>, BooleanError> {
        let mut sets = UnionFind::new(faces.len());
        let mut removed = BTreeSet::new();
        for (&e, u) in &users(&faces) {
            let (k1, k2) = (u[0].0, u[1].0);
            if k1 == k2 {
                continue;
            }
            let (a, b) = (&faces[k1], &faces[k2]);
            let edge = &self.edges[e];
            let mid = edge.curve.point((edge.t0 + edge.t1) / 2.0);
            let same_surface = a.face == b.face
                || geom::surface_surface(
                    &self.tol,
                    &self.faces[a.face].surface,
                    &self.faces[b.face].surface,
                ) == SurfaceSurface::Coincident;
            if same_surface && self.outward(a, mid).dot(self.outward(b, mid)) > 0.0 {
                // Two bands of one closed surface, each with its own seam,
                // are one face only if the seams run on into each other.
                // Where they fall at different places round the surface
                // the bands stay two faces, meeting at the edge between
                // them: joined, their seams would be slits that end
                // nowhere. Where a seam falls is an accident of how a
                // surface was written down, and the solid is the same
                // either way.
                let (ends_a, ends_b) = (self.seam_ends(a), self.seam_ends(b));
                if a.face != b.face
                    && !ends_a.is_empty()
                    && !ends_b.is_empty()
                    && ends_a.is_disjoint(&ends_b)
                {
                    continue;
                }
                // A ring closes on itself both ways round, and a face of
                // it needs an edge each way to be drawn flat: two halves
                // of a ring that meet along whole circles stay two faces,
                // or the face they made would close the second way with
                // nothing to open it.
                let whole_circle =
                    self.start_vertex((e, Sense::Same)) == self.end_vertex((e, Sense::Same));
                if a.face != b.face
                    && whole_circle
                    && matches!(self.faces[a.face].surface, Surface::Torus(_))
                {
                    continue;
                }
                sets.join(k1, k2);
                // A seam stays: it is what lets a loop around a closed
                // surface close in the surface's parameters.
                if !(a.face == b.face && self.is_seam(e, a.face)) {
                    removed.insert(e);
                }
            }
        }
        if sets.groups().iter().all(|g| g.len() == 1) {
            return Ok(faces);
        }
        let mut out = Vec::new();
        for group in sets.groups() {
            if group.len() == 1 {
                out.push(faces[group[0]].clone());
                continue;
            }
            let halves: Vec<(usize, Sense)> = group
                .iter()
                .flat_map(|&k| faces[k].loops.iter().flatten().copied())
                .filter(|(e, _)| !removed.contains(e))
                .collect();
            // The faces joined lie on surfaces that are one surface to
            // within the resolution, but not to the last digit: two flat
            // sides a hair apart, say. The face they become keeps the
            // surface its whole boundary lies on, so that it is exact and
            // not merely within the resolution; and where the boundary
            // lies on none of them, or on several, the surface of the
            // largest, by the length of the edges it brings.
            let off = |k: usize| {
                let surface = &self.faces[faces[k].face].surface;
                halves
                    .iter()
                    .flat_map(|&(e, _)| {
                        let edge = &self.edges[e];
                        (0..=2).map(move |m| {
                            edge.curve
                                .point(edge.t0 + (edge.t1 - edge.t0) * f64::from(m) / 2.0)
                        })
                    })
                    .map(|p| geom::surface_distance(p, surface))
                    .fold(0.0, f64::max)
            };
            let brings = |k: usize| {
                faces[k]
                    .loops
                    .iter()
                    .flatten()
                    .map(|&(e, _)| self.edges[e].length())
                    .sum::<f64>()
            };
            let exact = 1e-3 * self.res();
            let best = group
                .iter()
                .copied()
                .min_by(|&x, &y| {
                    // On it, or not; then the larger; then the first.
                    let (ox, oy) = (off(x), off(y));
                    (ox > exact)
                        .cmp(&(oy > exact))
                        .then(if ox > exact && oy > exact {
                            ox.total_cmp(&oy)
                        } else {
                            core::cmp::Ordering::Equal
                        })
                        .then(brings(y).total_cmp(&brings(x)))
                })
                .unwrap_or(group[0]);
            let rep = &faces[best];
            let members: Vec<usize> = group
                .iter()
                .flat_map(|&k| faces[k].members.iter().copied())
                .collect();
            let loops = self.trace(rep.face, rep.reversed, &halves)?;
            for g in self.group(rep.face, rep.reversed, loops)? {
                out.push(RFace {
                    face: rep.face,
                    reversed: rep.reversed,
                    loops: g,
                    members: members.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Names of the result faces, unique.
    fn face_names(
        &self,
        b: &mut BodyBuilder,
        fragments: &[Fragment],
        kept: &[Kept],
        faces: &[RFace],
        edges: &[WEdge],
    ) -> Result<Vec<mogambo_topology::NameId>, BooleanError> {
        // Where each result face came from: the faces it is made of, and
        // any coincident face of the other solid it stands for too.
        let origins: Vec<BTreeSet<usize>> = faces
            .iter()
            .map(|rf| {
                let mut set = BTreeSet::new();
                for &k in &rf.members {
                    let fr = &fragments[kept[k].fragment];
                    set.insert(fr.face);
                    if let Class::On { same: true, face } = fr.class {
                        set.insert(face);
                    }
                }
                set
            })
            .collect();
        let mut pieces: BTreeMap<usize, usize> = BTreeMap::new();
        for o in &origins {
            for &f in o {
                *pieces.entry(f).or_default() += 1;
            }
        }
        let mut names = BTreeMap::new();
        for (i, rf) in faces.iter().enumerate() {
            let mut ids = Vec::new();
            for &f in &origins[i] {
                ids.push(parse(b, &self.faces[f].name)?);
            }
            ids.sort_unstable();
            ids.dedup();
            let name = if ids.len() > 1 {
                b.names().merger(&ids)?
            } else if pieces[origins[i].first().expect("a face has an origin")] == 1 {
                ids[0]
            } else {
                // A piece of a face that was divided: named by the faces of
                // the other solid that bound it.
                let parent = *origins[i].first().expect("a face has an origin");
                let mut by = BTreeSet::new();
                for &(e, _) in rf.loops.iter().flatten() {
                    if let Some((x, y)) = edges[e].between {
                        by.insert(if x == parent { y } else { x });
                    } else if edges[e].solid != self.faces[parent].solid {
                        for (g, f) in self.faces.iter().enumerate() {
                            if f.solid != self.faces[parent].solid
                                && f.loops.iter().flatten().any(|&(x, _)| x == e)
                            {
                                by.insert(g);
                            }
                        }
                    }
                }
                let mut by_ids = Vec::new();
                for g in by {
                    by_ids.push(parse(b, &self.faces[g].name)?);
                }
                if by_ids.is_empty() {
                    ids[0]
                } else {
                    b.names().fragment(ids[0], &by_ids)?
                }
            };
            names.insert(i, name);
        }
        Ok(unique(b, names)?.into_values().collect())
    }
}

/// A loop: half-edges in order.
type Loop = Vec<(usize, Sense)>;

/// The loops of one face, the outer one first.
type Loops = Vec<Loop>;

/// A face of the result: kept fragments joined on one surface.
#[derive(Debug, Clone)]
struct RFace {
    /// The working face whose surface it lies on.
    face: usize,
    /// True if it faces the other way from that face.
    reversed: bool,
    loops: Vec<Vec<(usize, Sense)>>,
    /// Indices into the kept fragments.
    members: Vec<usize>,
}

/// Each edge used by the faces, with the faces using it and how.
fn users(faces: &[RFace]) -> BTreeMap<usize, Vec<(usize, Sense)>> {
    let mut users: BTreeMap<usize, Vec<(usize, Sense)>> = BTreeMap::new();
    for (k, rf) in faces.iter().enumerate() {
        for &(e, s) in rf.loops.iter().flatten() {
            users.entry(e).or_default().push((k, s));
        }
    }
    users
}

fn parse(b: &mut BodyBuilder, text: &str) -> Result<mogambo_topology::NameId, BooleanError> {
    b.names()
        .parse(text)
        .map_err(|_| BooleanError::Internal(format!("read the name {text}")))
}

fn edge_label(edge: &WEdge, faces: &[WFace]) -> String {
    if !edge.name.is_empty() {
        return edge.name.clone();
    }
    match edge.between {
        Some((a, b)) => format!("the edge between {} and {}", faces[a].name, faces[b].name),
        None => String::from("a new edge"),
    }
}

/// True if two curves are the same point set.
fn same_curve(a: &Curve, b: &Curve, res: f64) -> bool {
    match (a, b) {
        (Curve::Line(l), Curve::Line(m)) => {
            l.direction().cross(m.direction()).norm() <= 1e-9
                && (m.origin() - l.origin()).cross(l.direction()).norm() <= 10.0 * res
        }
        (Curve::Circle(c), Curve::Circle(d)) => {
            c.frame().origin().distance(d.frame().origin()) <= 10.0 * res
                && (c.radius() - d.radius()).abs() <= 10.0 * res
                && c.frame().z().cross(d.frame().z()).norm() <= 1e-9
        }
        (Curve::Intersection(i), Curve::Intersection(j)) => i == j,
        (Curve::Ellipse(e), Curve::Ellipse(g)) => {
            e.frame().origin().distance(g.frame().origin()) <= 10.0 * res
                && (e.major_radius() - g.major_radius()).abs() <= 10.0 * res
                && (e.minor_radius() - g.minor_radius()).abs() <= 10.0 * res
                && e.frame().z().cross(g.frame().z()).norm() <= 1e-9
                && e.frame().x().cross(g.frame().x()).norm() <= 1e-9
        }
        _ => false,
    }
}

/// Joins pairs of edges that meet at a vertex used by nothing else, lie on
/// one curve and have the same faces on either side.
fn merge_edges(faces: &mut [RFace], edges: &mut Vec<WEdge>, keep: &BTreeSet<usize>, res: f64) {
    loop {
        let users = users(faces);
        let mut valence: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &e in users.keys() {
            valence.entry(edges[e].v0).or_default().push(e);
            valence.entry(edges[e].v1).or_default().push(e);
        }
        let side_faces = |e: usize| -> BTreeSet<usize> { users[&e].iter().map(|u| u.0).collect() };
        let found = valence.iter().find_map(|(&v, list)| {
            if keep.contains(&v) {
                return None;
            }
            let [e1, e2] = list[..] else {
                return None;
            };
            let (a, b) = (&edges[e1], &edges[e2]);
            let open = a.v0 != a.v1 && b.v0 != b.v1;
            (e1 != e2
                && open
                && side_faces(e1) == side_faces(e2)
                && same_curve(&a.curve, &b.curve, res))
            .then_some((v, e1, e2))
        });
        let Some((v, e1, e2)) = found else {
            return;
        };
        let (a, b) = (edges[e1].clone(), edges[e2].clone());
        let far = if b.v0 == v { b.v1 } else { b.v0 };
        let span = b.t1 - b.t0;
        let joined = if a.v1 == v {
            WEdge {
                t1: a.t1 + span,
                v1: far,
                ..a.clone()
            }
        } else {
            WEdge {
                t0: a.t0 - span,
                v0: far,
                ..a.clone()
            }
        };
        let n = edges.len();
        edges.push(joined);
        // Only `e1` and `e2` meet at `v`, so every pass through it uses one
        // straight after the other. A seam is passed twice, once each way,
        // so each pair is replaced on its own, by the joined edge in the
        // sense `e1` had there.
        let pair = |x: usize, y: usize| (x == e1 && y == e2) || (x == e2 && y == e1);
        for rf in faces.iter_mut() {
            for l in &mut rf.loops {
                let len = l.len();
                if !l.iter().any(|u| u.0 == e1) {
                    continue;
                }
                // Start where no pair is cut in two.
                let r = (0..len)
                    .find(|&r| !pair(l[(r + len - 1) % len].0, l[r].0))
                    .unwrap_or(0);
                let rotated: Vec<(usize, Sense)> = (0..len).map(|k| l[(r + k) % len]).collect();
                let mut out = Vec::with_capacity(len);
                let mut k = 0;
                while k < len {
                    let (x, s) = rotated[k];
                    if k + 1 < len && pair(x, rotated[k + 1].0) {
                        let s1 = if x == e1 { s } else { rotated[k + 1].1 };
                        out.push((n, s1));
                        k += 2;
                    } else {
                        out.push((x, s));
                        k += 1;
                    }
                }
                *l = out;
            }
        }
    }
}

/// Disjoint sets over `0..n`, joined to the smallest member.
struct UnionFind(Vec<usize>);

impl UnionFind {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (x, y) = (self.root(a), self.root(b));
        if x != y {
            self.0[x.max(y)] = x.min(y);
        }
    }

    /// The sets, each in increasing order, ordered by their smallest member.
    fn groups(&mut self) -> Vec<Vec<usize>> {
        let mut map: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..self.0.len() {
            let r = self.root(i);
            map.entry(r).or_default().push(i);
        }
        map.into_values().collect()
    }
}

/// Makes names unique by giving ordinals to entities that share one, in key
/// order.
fn unique<K: Ord + Copy>(
    b: &mut BodyBuilder,
    names: BTreeMap<K, mogambo_topology::NameId>,
) -> Result<BTreeMap<K, mogambo_topology::NameId>, BooleanError> {
    let mut count: BTreeMap<mogambo_topology::NameId, u32> = BTreeMap::new();
    for &n in names.values() {
        *count.entry(n).or_default() += 1;
    }
    let mut seen: BTreeMap<mogambo_topology::NameId, u32> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (k, n) in names {
        if count[&n] > 1 {
            let i = seen.entry(n).or_default();
            *i += 1;
            out.insert(k, b.names().ordinal(n, *i)?);
        } else {
            out.insert(k, n);
        }
    }
    Ok(out)
}

/// The signed volume enclosed by a closed set of faces.
fn shell_volume(body: &Body, faces: &[mogambo_topology::FaceId]) -> f64 {
    let mut total = 0.0;
    for &f in faces {
        total += crate::mass::face_volume(body, f);
    }
    total
}

fn speed(c: &Curve) -> f64 {
    match c {
        Curve::Circle(k) => k.radius(),
        Curve::Ellipse(e) => e.major_radius(),
        // Parameterised by length.
        Curve::Line(_) | Curve::Intersection(_) => 1.0,
        // The control polygon's length over the parameter's range.
        Curve::Nurbs(n) => {
            let (lo, hi) = n.domain();
            let len: f64 = n.points().windows(2).map(|w| w[0].distance(w[1])).sum();
            (len / (hi - lo)).max(1e-9)
        }
    }
}

/// A unit vector square to `n`, or none if `n` has no direction.
fn any_perpendicular(n: Vec3) -> Option<Vec3> {
    let helper = if n.x.abs() < 0.6 { Vec3::X } else { Vec3::Y };
    n.cross(helper).normalized()
}

/// Ray directions for classification, tried in order. They are fixed so
/// results are deterministic, and irregular so that they rarely graze
/// edges of modelled parts, which favour round directions.
const RAYS: [[f64; 3]; 8] = [
    [0.573_204_2, 0.612_407_1, 0.544_021_9],
    [-0.618_033_9, 0.381_966_0, 0.688_190_9],
    [0.267_949_2, -0.732_050_8, 0.627_413_3],
    [0.414_213_6, 0.236_067_9, -0.879_385_2],
    [-0.341_640_8, -0.577_350_3, -0.741_421_4],
    [0.902_113_0, -0.302_775_6, 0.307_692_3],
    [-0.137_036_9, 0.957_427_1, -0.254_101_7],
    [0.712_345_6, 0.316_227_8, -0.632_455_5],
];
