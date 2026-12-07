//! The validity check run on every body before it may exist.
//!
//! See `docs/decisions/0009-boundary-representation.md` for the list of
//! checks and why each exists.

use core::fmt;
use std::collections::BTreeSet;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::Point3;

use crate::brep::{Body, BodyKind, CoedgeId, EdgeId, FaceId, LumpId, Sense, ShellId, VertexId};
use crate::name::NameId;

/// Samples taken along a curved edge by the geometric checks.
const SAMPLES: usize = 16;

/// One way in which a body is not valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The kind of problem.
    pub code: ProblemCode,
    /// What is wrong and where, naming entities by their names.
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

/// Kinds of invalidity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProblemCode {
    /// An entity refers to something that does not exist, or ownership is
    /// not one-to-one.
    BadReference,
    /// An entity is not allowed in a body of this kind.
    WrongKind,
    /// A face has no loop, a loop no coedge, a shell no face or a lump no
    /// shell.
    Empty,
    /// A coedge does not end where the next coedge in its loop begins.
    OpenLoop,
    /// An edge is used by the wrong number of coedges for the body's kind.
    EdgeUse,
    /// The two coedges of an edge run the same way, so the faces on either
    /// side disagree about orientation.
    InconsistentOrientation,
    /// An edge or vertex is used by nothing.
    Unused,
    /// A shell's faces are not all connected, or one edge joins two shells.
    ShellConnectivity,
    /// A closed shell fails the Euler–Poincaré formula.
    Euler,
    /// Two entities of the same kind share a name.
    DuplicateName,
    /// An edge's parameter interval is empty, reversed, not finite, or longer
    /// than its curve's period.
    BadInterval,
    /// An edge's curve does not start or end at its vertex.
    VertexOffCurve,
    /// A vertex does not lie on the surface of a face around it.
    VertexOffSurface,
    /// An edge does not lie on the surface of a face it bounds.
    EdgeOffSurface,
    /// An edge is not longer than the resolution.
    ShortEdge,
    /// Two distinct vertices are within the resolution of each other.
    CoincidentVertices,
    /// A planar face's loops run the wrong way round.
    LoopOrientation,
}

#[derive(Default)]
struct Problems(Vec<Problem>);

impl Problems {
    fn add(&mut self, code: ProblemCode, message: String) {
        self.0.push(Problem { code, message });
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(crate) fn finish(mut body: Body) -> Result<Body, Vec<Problem>> {
    let mut p = Problems::default();
    references(&body, &mut p);
    if p.is_empty() {
        link(&mut body);
        topology(&body, &mut p);
    }
    if p.is_empty() {
        geometry(&body, &mut p);
    }
    if p.is_empty() { Ok(body) } else { Err(p.0) }
}

fn name(body: &Body, id: NameId) -> &str {
    body.names.text(id)
}

fn face_name(body: &Body, f: FaceId) -> &str {
    name(body, body.faces[f.index()].name)
}

fn edge_name(body: &Body, e: EdgeId) -> &str {
    name(body, body.edges[e.index()].name)
}

fn vertex_name(body: &Body, v: VertexId) -> &str {
    name(body, body.vertices[v.index()].name)
}

/// Every index in range, every name in the table, ownership one-to-one, and
/// only the entities the body's kind allows.
fn references(b: &Body, p: &mut Problems) {
    use ProblemCode::{BadReference, Empty, WrongKind};
    let names_ok = |id: NameId| b.names.contains(id);
    for (i, v) in b.vertices.iter().enumerate() {
        if !names_ok(v.name) {
            p.add(
                BadReference,
                format!("vertex {i} has a name from another table"),
            );
        }
    }
    for (i, e) in b.edges.iter().enumerate() {
        if e.curve.index() >= b.curves.len() {
            p.add(BadReference, format!("edge {i} refers to a missing curve"));
        }
        if e.start.index() >= b.vertices.len() || e.end.index() >= b.vertices.len() {
            p.add(BadReference, format!("edge {i} refers to a missing vertex"));
        }
        if !names_ok(e.name) {
            p.add(
                BadReference,
                format!("edge {i} has a name from another table"),
            );
        }
    }
    for (i, f) in b.faces.iter().enumerate() {
        if f.surface.index() >= b.surfaces.len() {
            p.add(
                BadReference,
                format!("face {i} refers to a missing surface"),
            );
        }
        if !names_ok(f.name) {
            p.add(
                BadReference,
                format!("face {i} has a name from another table"),
            );
        }
    }
    for (i, c) in b.coedges.iter().enumerate() {
        if c.edge.index() >= b.edges.len() {
            p.add(BadReference, format!("coedge {i} refers to a missing edge"));
        }
    }
    for (i, l) in b.loops.iter().enumerate() {
        if l.face.index() >= b.faces.len() {
            p.add(BadReference, format!("loop {i} refers to a missing face"));
        }
    }

    let mut face_owner = vec![0usize; b.faces.len()];
    for (i, s) in b.shells.iter().enumerate() {
        if s.faces.is_empty() {
            p.add(Empty, format!("shell {i} has no faces"));
        }
        for f in &s.faces {
            match face_owner.get_mut(f.index()) {
                Some(count) => *count += 1,
                None => p.add(BadReference, format!("shell {i} refers to a missing face")),
            }
        }
    }
    let mut shell_owner = vec![0usize; b.shells.len()];
    for (i, l) in b.lumps.iter().enumerate() {
        if l.shells.is_empty() {
            p.add(Empty, format!("lump {i} has no shells"));
        }
        for s in &l.shells {
            match shell_owner.get_mut(s.index()) {
                Some(count) => *count += 1,
                None => p.add(BadReference, format!("lump {i} refers to a missing shell")),
            }
        }
    }

    match b.kind {
        BodyKind::Wire => {
            if !b.faces.is_empty() || !b.shells.is_empty() || !b.lumps.is_empty() {
                p.add(
                    WrongKind,
                    "a wire body has no faces, shells or lumps".into(),
                );
            }
        }
        BodyKind::Sheet | BodyKind::Solid => {
            if b.faces.is_empty() {
                p.add(
                    Empty,
                    "a sheet or solid body needs at least one face".into(),
                );
            }
            for (i, &count) in face_owner.iter().enumerate() {
                if count != 1 {
                    p.add(
                        BadReference,
                        format!("face {i} belongs to {count} shells instead of one"),
                    );
                }
            }
            if b.kind == BodyKind::Sheet && !b.lumps.is_empty() {
                p.add(WrongKind, "a sheet body has no lumps".into());
            }
            if b.kind == BodyKind::Solid {
                for (i, &count) in shell_owner.iter().enumerate() {
                    if count != 1 {
                        p.add(
                            BadReference,
                            format!("shell {i} belongs to {count} lumps instead of one"),
                        );
                    }
                }
            }
        }
    }
}

/// Fills in the back-references. Only called once every index is in range.
fn link(b: &mut Body) {
    for (i, l) in b.loops.iter().enumerate() {
        b.faces[l.face.index()]
            .loops
            .push(crate::brep::LoopId(i as u32));
    }
    for (i, c) in b.coedges.iter().enumerate() {
        b.edges[c.edge.index()].coedges.push(CoedgeId(i as u32));
    }
    for (i, s) in b.shells.iter().enumerate() {
        for f in &s.faces {
            b.faces[f.index()].shell = Some(ShellId(i as u32));
        }
    }
    for (i, l) in b.lumps.iter().enumerate() {
        for s in &l.shells {
            b.shells[s.index()].lump = Some(LumpId(i as u32));
        }
    }
}

fn topology(b: &Body, p: &mut Problems) {
    use ProblemCode::*;

    for f in b.face_ids() {
        if b.face(f).loops.is_empty() {
            p.add(Empty, format!("face {} has no loop", face_name(b, f)));
        }
    }
    for l in b.loop_ids() {
        let lp = b.loop_(l);
        if lp.coedges.is_empty() {
            p.add(
                Empty,
                format!("a loop of face {} has no coedges", face_name(b, lp.face)),
            );
            continue;
        }
        for (i, &c) in lp.coedges.iter().enumerate() {
            let next = lp.coedges[(i + 1) % lp.coedges.len()];
            if b.coedge_end(c) != b.coedge_start(next) {
                p.add(
                    OpenLoop,
                    format!(
                        "in face {}, edge {} ends at {} but the next edge {} starts at {}",
                        face_name(b, lp.face),
                        edge_name(b, b.coedge(c).edge),
                        vertex_name(b, b.coedge_end(c)),
                        edge_name(b, b.coedge(next).edge),
                        vertex_name(b, b.coedge_start(next)),
                    ),
                );
            }
        }
    }

    for e in b.edge_ids() {
        let uses = &b.edge(e).coedges;
        let allowed = match b.kind {
            BodyKind::Wire => 0..=0,
            BodyKind::Sheet => 1..=2,
            BodyKind::Solid => 2..=2,
        };
        if uses.is_empty() && b.kind != BodyKind::Wire {
            p.add(Unused, format!("edge {} bounds no face", edge_name(b, e)));
        } else if !allowed.contains(&uses.len()) {
            p.add(
                EdgeUse,
                format!(
                    "edge {} is used {} times; a {:?} body allows {:?}",
                    edge_name(b, e),
                    uses.len(),
                    b.kind,
                    allowed
                ),
            );
        } else if uses.len() == 2 && b.coedge(uses[0]).sense == b.coedge(uses[1]).sense {
            p.add(
                InconsistentOrientation,
                format!(
                    "both faces at edge {} use it in the same direction",
                    edge_name(b, e)
                ),
            );
        }
    }

    let mut used = vec![false; b.vertices.len()];
    for e in &b.edges {
        used[e.start.index()] = true;
        used[e.end.index()] = true;
    }
    for v in b.vertex_ids() {
        if !used[v.index()] {
            p.add(
                Unused,
                format!("vertex {} is on no edge", vertex_name(b, v)),
            );
        }
    }

    for s in b.shell_ids() {
        shell(b, s, p);
    }

    duplicates(b, p, "faces", b.faces.iter().map(|f| f.name));
    duplicates(b, p, "edges", b.edges.iter().map(|e| e.name));
    duplicates(b, p, "vertices", b.vertices.iter().map(|v| v.name));
}

fn face_of(b: &Body, c: CoedgeId) -> FaceId {
    b.loop_(b.coedge(c).lp).face
}

/// Connectivity, closure and the Euler–Poincaré formula for one shell.
fn shell(b: &Body, s: ShellId, p: &mut Problems) {
    let faces = &b.shell(s).faces;
    let members: BTreeSet<FaceId> = faces.iter().copied().collect();
    let mut edges = BTreeSet::new();
    let mut vertices = BTreeSet::new();
    let mut loops = 0usize;
    let mut closed = true;
    for &f in faces {
        for &l in &b.face(f).loops {
            loops += 1;
            for &c in &b.loop_(l).coedges {
                let e = b.coedge(c).edge;
                edges.insert(e);
                vertices.insert(b.edge(e).start);
                vertices.insert(b.edge(e).end);
            }
        }
    }
    for &e in &edges {
        let uses = &b.edge(e).coedges;
        if uses.len() != 2 {
            closed = false;
        }
        for &c in uses {
            if !members.contains(&face_of(b, c)) {
                p.add(
                    ProblemCode::ShellConnectivity,
                    format!(
                        "edge {} joins face {} to a face in another shell",
                        edge_name(b, e),
                        face_name(b, face_of(b, c))
                    ),
                );
                return;
            }
        }
    }

    // Every face reachable from the first through shared edges.
    let mut reached = BTreeSet::new();
    let mut stack = vec![faces[0]];
    while let Some(f) = stack.pop() {
        if !reached.insert(f) {
            continue;
        }
        for &l in &b.face(f).loops {
            for &c in &b.loop_(l).coedges {
                for &other in &b.edge(b.coedge(c).edge).coedges {
                    stack.push(face_of(b, other));
                }
            }
        }
    }
    if reached.len() != members.len() {
        let missing = members
            .difference(&reached)
            .next()
            .copied()
            .unwrap_or(faces[0]);
        p.add(
            ProblemCode::ShellConnectivity,
            format!(
                "face {} is not connected to face {} in the same shell",
                face_name(b, missing),
                face_name(b, faces[0])
            ),
        );
    }

    if closed {
        let chi =
            vertices.len() as i64 - edges.len() as i64 + 2 * faces.len() as i64 - loops as i64;
        if chi > 2 || chi % 2 != 0 {
            p.add(
                ProblemCode::Euler,
                format!(
                    "the shell containing face {} has V - E + 2F - L = {chi}, which is not 2(1 - g) for any genus g >= 0",
                    face_name(b, faces[0])
                ),
            );
        }
    }
}

fn duplicates(b: &Body, p: &mut Problems, what: &str, names: impl Iterator<Item = NameId>) {
    let mut seen = BTreeSet::new();
    let mut reported = BTreeSet::new();
    for n in names {
        if !seen.insert(n) && reported.insert(n) {
            p.add(
                ProblemCode::DuplicateName,
                format!("two {what} are both named {}", name(b, n)),
            );
        }
    }
}

fn distance_to_surface(s: &Surface, point: Point3) -> f64 {
    let (u, v) = s.closest_parameters(point);
    point.distance(s.point(u, v))
}

/// Points along an edge, from its start to its end, including both.
fn edge_points(b: &Body, e: EdgeId) -> Vec<Point3> {
    let edge = b.edge(e);
    let curve = b.curve(edge.curve);
    let [t0, t1] = edge.interval;
    let n = match curve {
        Curve::Line(_) => 1,
        _ => SAMPLES,
    };
    (0..=n)
        .map(|i| curve.point(t0 + (t1 - t0) * (i as f64 / n as f64)))
        .collect()
}

fn geometry(b: &Body, p: &mut Problems) {
    use ProblemCode::*;
    let tol = &b.tolerance;

    for e in b.edge_ids() {
        let edge = b.edge(e);
        let curve = b.curve(edge.curve);
        let [t0, t1] = edge.interval;
        let span_ok = t0.is_finite()
            && t1.is_finite()
            && t0 < t1
            && curve
                .period()
                .is_none_or(|period| t1 - t0 <= period * (1.0 + 1e-12));
        if !span_ok {
            p.add(
                BadInterval,
                format!("edge {} has interval [{t0}, {t1}]", edge_name(b, e)),
            );
            continue;
        }
        for (t, v, end) in [(t0, edge.start, "start"), (t1, edge.end, "end")] {
            let on_curve = curve.point(t);
            let at = b.vertex(v).point;
            if !tol.points_coincide(on_curve, at) {
                p.add(
                    VertexOffCurve,
                    format!(
                        "edge {} {end}s {} from its vertex {}",
                        edge_name(b, e),
                        on_curve.distance(at),
                        vertex_name(b, v)
                    ),
                );
            }
        }
        let points = edge_points(b, e);
        let length: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        if tol.is_zero_length(length) {
            p.add(
                ShortEdge,
                format!("edge {} is only {length} long", edge_name(b, e)),
            );
        }
    }
    if !p.is_empty() {
        return;
    }

    for f in b.face_ids() {
        let face = b.face(f);
        let surface = b.surface(face.surface);
        let mut seen = BTreeSet::new();
        for &l in &face.loops {
            for &c in &b.loop_(l).coedges {
                let e = b.coedge(c).edge;
                if !seen.insert(e) {
                    continue;
                }
                for v in [b.edge(e).start, b.edge(e).end] {
                    let d = distance_to_surface(surface, b.vertex(v).point);
                    if d > tol.resolution() {
                        p.add(
                            VertexOffSurface,
                            format!(
                                "vertex {} is {d} from the surface of face {}",
                                vertex_name(b, v),
                                face_name(b, f)
                            ),
                        );
                    }
                }
                let worst = edge_points(b, e)
                    .into_iter()
                    .map(|q| distance_to_surface(surface, q))
                    .fold(0.0, f64::max);
                if worst > tol.resolution() {
                    p.add(
                        EdgeOffSurface,
                        format!(
                            "edge {} strays {worst} from the surface of face {}",
                            edge_name(b, e),
                            face_name(b, f)
                        ),
                    );
                }
            }
        }
    }

    separation(b, p);

    if p.is_empty() {
        for f in b.face_ids() {
            planar_orientation(b, f, p);
        }
    }
}

/// Distinct vertices must be farther apart than the resolution. Sorting by
/// x and sweeping keeps this close to linear.
fn separation(b: &Body, p: &mut Problems) {
    let tol = &b.tolerance;
    let mut order: Vec<VertexId> = b.vertex_ids().collect();
    order.sort_by(|&a, &c| {
        b.vertex(a)
            .point
            .x
            .total_cmp(&b.vertex(c).point.x)
            .then(a.cmp(&c))
    });
    for (i, &a) in order.iter().enumerate() {
        let pa = b.vertex(a).point;
        for &c in &order[i + 1..] {
            let pc = b.vertex(c).point;
            if pc.x - pa.x > tol.resolution() {
                break;
            }
            if tol.points_coincide(pa, pc) {
                p.add(
                    ProblemCode::CoincidentVertices,
                    format!(
                        "vertices {} and {} are only {} apart",
                        vertex_name(b, a),
                        vertex_name(b, c),
                        pa.distance(pc)
                    ),
                );
            }
        }
    }
}

/// On a plane, the face lies to the left of its loops seen from its normal,
/// so the signed areas of its loops, measured that way, add up to a positive
/// number.
fn planar_orientation(b: &Body, f: FaceId, p: &mut Problems) {
    let face = b.face(f);
    let Surface::Plane(plane) = b.surface(face.surface) else {
        return;
    };
    let frame = plane.frame();
    let mut area = 0.0;
    for &l in &face.loops {
        let mut ring = Vec::new();
        for &c in &b.loop_(l).coedges {
            let coedge = b.coedge(c);
            let mut points = edge_points(b, coedge.edge);
            if coedge.sense == Sense::Reversed {
                points.reverse();
            }
            points.pop();
            ring.extend(points.into_iter().map(|q| {
                let [x, y, _] = frame.to_local(q);
                (x, y)
            }));
        }
        for i in 0..ring.len() {
            let (x0, y0) = ring[i];
            let (x1, y1) = ring[(i + 1) % ring.len()];
            area += 0.5 * (x0 * y1 - x1 * y0);
        }
    }
    if face.sense == Sense::Reversed {
        area = -area;
    }
    if area <= 0.0 {
        p.add(
            ProblemCode::LoopOrientation,
            format!(
                "the loops of planar face {} run clockwise seen from its normal",
                face_name(b, f)
            ),
        );
    }
}
