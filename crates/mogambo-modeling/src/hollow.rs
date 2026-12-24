//! Hollowing a body as it stands, whatever features made it.
//!
//! A shell made from a feature's profile knows only that feature. This one
//! works from the body's faces: behind each face that is kept, a slab as
//! thick as the wall is taken from a copy of the body, and what is left of
//! the copy is the hollow, which is then cut from the body. Faces left
//! open get no slab, so the hollow reaches them.
//!
//! A slab is its face's outline swept back by the wall's thickness. Where
//! the face meets a neighbour at a convex edge wider than a right angle,
//! the outline is carried on under the neighbour as far as the wall is
//! thick there; at a step, a concave edge of three right angles, by the
//! wall's thickness, so that the walls of the step meet in a mitre.
//!
//! A round hole or boss, a whole cylinder square to the flat faces it
//! meets, gets a tube for its slab: outside a hole's wall, inside a boss's.
//! A round along an edge gets the part of such a tube that lies behind it,
//! and a ball's corner between three rounds the part of a ball's shell
//! that the planes of its edges cut out.
//!
//! A cone between two circles gets the band between it and a cone like it
//! a wall's thickness inside.
//!
//! So far for bodies whose faces are flat, such cylinders and cones, or
//! balls' corners, with concave edges only at square steps.

use core::fmt;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Vec3};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, CoedgeId, FaceId, Sense};

use crate::{BooleanError, BooleanOp, boolean, extrude, revolve};

/// Why a body could not be hollowed.
#[derive(Debug, Clone, PartialEq)]
pub enum HollowError {
    /// The thickness is not a positive, finite length.
    BadThickness(f64),
    /// A face or edge of a kind not hollowed yet, by name.
    Unsupported(String),
    /// The walls would meet: nothing is left inside to hollow.
    TooThick,
    /// A slab could not be made.
    Tool(String),
    /// A boolean failed.
    Boolean(BooleanError),
}

impl fmt::Display for HollowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadThickness(t) => write!(f, "a wall cannot be {t} thick"),
            Self::Unsupported(what) => write!(
                f,
                "{what}: bodies are hollowed so far when their faces are flat, round holes and bosses, cones, or rounds along edges with their corners, and their inside corners are square steps"
            ),
            Self::TooThick => f.write_str("the walls would meet: there is nothing left to hollow"),
            Self::Tool(why) => write!(f, "a wall could not be made: {why}"),
            Self::Boolean(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for HollowError {}

/// One edge of a face's outline, moved out of the face by what its slab
/// goes on past it: a straight edge, as the line `out · q = at`, or an arc,
/// as its circle. Both keep where the edge started before it was moved.
enum Side {
    Line {
        start: [f64; 2],
        out: [f64; 2],
        at: f64,
    },
    Arc {
        start: [f64; 2],
        centre: [f64; 2],
        /// The arc's own radius, and the radius moved out.
        radius: [f64; 2],
        anticlockwise: bool,
    },
}

impl Side {
    fn start(&self) -> [f64; 2] {
        match self {
            Self::Line { start, .. } | Self::Arc { start, .. } => *start,
        }
    }

    /// Where the point `p` of the edge goes when the edge is moved out.
    fn moved(&self, p: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Line { out, at, .. } => {
                let d = at - (out[0] * p[0] + out[1] * p[1]);
                [p[0] + out[0] * d, p[1] + out[1] * d]
            }
            Self::Arc { centre, radius, .. } => {
                let k = radius[1] / radius[0];
                [
                    centre[0] + (p[0] - centre[0]) * k,
                    centre[1] + (p[1] - centre[1]) * k,
                ]
            }
        }
    }

    /// Where this side and `next`, both moved out, cross: the crossing
    /// nearest `near`, if they cross.
    fn crossing(&self, next: &Side, near: [f64; 2]) -> Option<[f64; 2]> {
        let line_circle = |out: [f64; 2], at: f64, c: [f64; 2], r: f64| {
            let d = out[0] * c[0] + out[1] * c[1] - at;
            let h2 = r * r - d * d;
            (h2 >= 0.0).then(|| {
                let (foot, h) = ([c[0] - out[0] * d, c[1] - out[1] * d], h2.sqrt());
                vec![
                    [foot[0] - out[1] * h, foot[1] + out[0] * h],
                    [foot[0] + out[1] * h, foot[1] - out[0] * h],
                ]
            })
        };
        let found = match (self, next) {
            (
                Self::Line {
                    out: o1, at: c1, ..
                },
                Self::Line {
                    out: o2, at: c2, ..
                },
            ) => {
                let det = o1[0] * o2[1] - o2[0] * o1[1];
                (det.abs() > 1e-9).then(|| {
                    vec![[
                        (c1 * o2[1] - c2 * o1[1]) / det,
                        (o1[0] * c2 - o2[0] * c1) / det,
                    ]]
                })
            }
            (Self::Line { out, at, .. }, Self::Arc { centre, radius, .. })
            | (Self::Arc { centre, radius, .. }, Self::Line { out, at, .. }) => {
                line_circle(*out, *at, *centre, radius[1])
            }
            (
                Self::Arc {
                    centre: a,
                    radius: ra,
                    ..
                },
                Self::Arc {
                    centre: b,
                    radius: rb,
                    ..
                },
            ) => {
                // The line through the two circles' crossings, then as a
                // line and a circle.
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let d = (dx * dx + dy * dy).sqrt();
                if d < 1e-12 {
                    None
                } else {
                    let out = [dx / d, dy / d];
                    let along = (d * d + ra[1] * ra[1] - rb[1] * rb[1]) / (2.0 * d);
                    line_circle(out, out[0] * a[0] + out[1] * a[1] + along, *a, ra[1])
                }
            }
        }?;
        let far = |q: &[f64; 2]| {
            let (dx, dy) = (q[0] - near[0], q[1] - near[1]);
            dx * dx + dy * dy
        };
        found.into_iter().min_by(|p, q| far(p).total_cmp(&far(q)))
    }
}

/// What hollowing needs to know of a body.
struct Work<'a> {
    body: &'a Body,
    thickness: f64,
    proud: f64,
}

impl Work<'_> {
    fn name(&self, f: FaceId) -> String {
        self.body.names().text(self.body.face(f).name()).to_owned()
    }

    /// The outward normal of face `f` at `at`.
    fn outward(&self, f: FaceId, at: Point3) -> Vec3 {
        let face = self.body.face(f);
        let surface = self.body.surface(face.surface());
        let (u, v) = surface.closest_parameters(at);
        let n = surface.normal(u, v);
        if face.sense() == Sense::Same { n } else { -n }
    }

    /// The face across the edge of coedge `c`.
    fn across(&self, c: CoedgeId, f: FaceId) -> Result<FaceId, HollowError> {
        let edge = self.body.edge(self.body.coedge(c).edge());
        edge.coedges()
            .iter()
            .copied()
            .find(|&o| o != c)
            .map(|o| self.body.loop_(self.body.coedge(o).owner()).face())
            .ok_or_else(|| HollowError::Unsupported(format!("an edge of {} is open", self.name(f))))
    }

    /// At the middle of coedge `c` of face `f`: the point, the way into the
    /// face across the edge, and how far a slab behind `f` goes on past
    /// the edge, which depends on how the neighbour meets it.
    fn past(&self, c: CoedgeId, f: FaceId) -> Result<(Point3, Vec3, f64), HollowError> {
        let coedge = self.body.coedge(c);
        let edge = self.body.edge(coedge.edge());
        let [t0, t1] = edge.interval();
        let d = self.body.curve(edge.curve()).derivatives(0.5 * (t0 + t1));
        let along = if coedge.sense() == Sense::Same {
            d.first
        } else {
            -d.first
        };
        let along = along.normalized().ok_or_else(|| {
            HollowError::Unsupported(format!("an edge of {} has no length", self.name(f)))
        })?;
        let n = self.outward(f, d.point);
        // Loops keep their face on the left, seen from outside.
        let into = n.cross(along);
        let neighbour = self.across(c, f)?;
        let m = self.outward(neighbour, d.point);
        let into_other = m.cross(-along);
        let cos = into.dot(into_other);
        let grow = if cos < -1.0 + 1e-9 {
            // The faces run on smoothly, as a round does into the flats
            // beside it. The slab goes on a little way under the
            // neighbour, where everything is within the wall of the
            // neighbour too: so no slab ends along an edge of the body,
            // where a cut would only graze it. Less than the round's
            // radius exceeds the wall, so that the slabs of the two flats
            // a round joins stay clear of one another.
            let round = [f, neighbour]
                .into_iter()
                .filter_map(|g| match self.body.surface(self.body.face(g).surface()) {
                    Surface::Cylinder(c) => Some(c.radius()),
                    Surface::Sphere(b) => Some(b.radius()),
                    _ => None,
                })
                .fold(f64::INFINITY, f64::min);
            if round - self.thickness <= self.proud {
                return Err(HollowError::Unsupported(format!(
                    "the round at {} is no larger than the wall is thick",
                    self.name(neighbour)
                )));
            }
            0.5 * self.thickness.min(round - self.thickness)
        } else if into_other.dot(n) < 0.0 {
            // Convex. Past a right angle the neighbour's wall lies under
            // this face, as far as the wall is thick.
            let sin = (1.0 - cos * cos).max(0.0).sqrt();
            if cos < -1e-9 && sin > 1e-9 {
                self.thickness * (-cos / sin) + self.proud
            } else {
                self.proud
            }
        } else if cos.abs() <= 1e-9 {
            self.thickness
        } else {
            return Err(HollowError::Unsupported(format!(
                "the inside corner between {} and {} is not square",
                self.name(f),
                self.name(neighbour)
            )));
        };
        Ok((d.point, into, grow))
    }
}

/// Hollows `body`, leaving walls `thickness` thick behind every face but
/// those in `open`, which are removed. The inside of the wall behind a
/// face is named as `feature`'s instance of that face:
/// `feature[1]{box:cap.end}`.
pub fn hollow(
    feature: &str,
    body: &Body,
    thickness: f64,
    open: &[FaceId],
) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    if !thickness.is_finite() || thickness <= tol.resolution() {
        return Err(HollowError::BadThickness(thickness));
    }
    let work = Work {
        body,
        thickness,
        proud: 1000.0 * tol.resolution(),
    };
    let mut inside = body.clone();
    // Cylinders already given their tube, by a point on the axis, its
    // direction and the radius: one cylinder may be several faces.
    let mut tubes: Vec<(Point3, Vec3, f64)> = Vec::new();
    let mut cones: Vec<(Point3, Vec3, f64)> = Vec::new();
    // Whole holes and bosses first, then flat faces, then rounds, then
    // balls. A round's slab ends where the flats beside it have already
    // cut, and a ball's where its rounds have, so no cut grazes an edge of
    // the body; a hole's tube goes before the flat slab that shares its
    // outer wall at a step.
    let rank = |f: FaceId| match body.surface(body.face(f).surface()) {
        Surface::Plane(_) => 1,
        Surface::Cylinder(_) => {
            let part = body.face(f).loops().iter().any(|&l| {
                body.loop_(l).coedges().iter().any(|&c| {
                    let edge = body.edge(body.coedge(c).edge());
                    matches!(body.curve(edge.curve()), Curve::Line(_))
                        && work.across(c, f).is_ok_and(|g| {
                            !matches!(body.surface(body.face(g).surface()), Surface::Cylinder(_))
                        })
                })
            });
            if part { 2 } else { 0 }
        }
        _ => 3,
    };
    let mut order: Vec<(usize, FaceId)> = body.face_ids().enumerate().collect();
    order.sort_by_key(|&(k, f)| (rank(f), k));
    for (k, f) in order {
        if open.contains(&f) {
            continue;
        }
        let id = format!("{feature}.{}", k + 1);
        let slab = match body.surface(body.face(f).surface()) {
            Surface::Plane(_) => Some(flat_slab(&work, &id, feature, f)?),
            Surface::Cylinder(c) => {
                let (origin, axis, radius) = (c.frame().origin(), c.frame().z(), c.radius());
                let seen = tubes.iter().any(|&(o, a, r)| {
                    (r - radius).abs() <= tol.resolution()
                        && a.cross(axis).norm() <= 1e-9
                        && (o - origin).cross(axis).norm() <= tol.resolution()
                });
                if seen {
                    None
                } else {
                    tubes.push((origin, axis, radius));
                    Some(tube(&work, &id, feature, f, origin, axis, radius)?)
                }
            }
            Surface::Cone(c) => {
                let (origin, axis) = (c.frame().origin(), c.frame().z());
                let seen = cones.iter().any(|&(o, a, h)| {
                    (h - c.half_angle()).abs() <= 1e-9
                        && a.cross(axis).norm() <= 1e-9
                        && (o - origin).norm() <= tol.resolution()
                });
                if seen {
                    None
                } else {
                    cones.push((origin, axis, c.half_angle()));
                    Some(cone_slab(&work, &id, feature, f, origin, axis)?)
                }
            }
            Surface::Sphere(ball) => Some(ball_slab(
                &work,
                &id,
                feature,
                f,
                ball.frame().origin(),
                ball.radius(),
            )?),
            _ => {
                return Err(HollowError::Unsupported(format!(
                    "{} is not flat, a cylinder, a cone or a ball's corner",
                    work.name(f)
                )));
            }
        };
        if let Some(slab) = slab {
            inside = boolean(&inside, &slab, BooleanOp::Subtract)
                .map_err(HollowError::Boolean)?
                .ok_or(HollowError::TooThick)?;
        }
    }
    boolean(body, &inside, BooleanOp::Subtract)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// The slab behind flat face `f`: its outline, grown past its edges as
/// [`Work::past`] says, swept back by the wall's thickness.
fn flat_slab(work: &Work<'_>, id: &str, feature: &str, f: FaceId) -> Result<Body, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let face = body.face(f);
    let name = work.name(f);
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let first_coedge = *body
        .loop_(face.loops()[0])
        .coedges()
        .first()
        .ok_or_else(|| HollowError::Unsupported(format!("{name} has no outline")))?;
    let first = body.vertex(body.coedge_start(first_coedge)).point();
    let n = work.outward(f, first);
    // The sketch lies a little outside the face, looking in. Its x axis
    // runs along the first edge, or any way across the face if that edge
    // is a whole circle.
    let (_, into, _) = work.past(first_coedge, f)?;
    let frame = Frame3::new(first + n * work.proud, n, into.cross(n))
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let flat = |p: Point3| {
        let [x, y, _] = frame.to_local(p);
        [x, y]
    };
    let flat_dir = |v: Vec3| [v.dot(frame.x()), v.dot(frame.y())];
    let mut sketch = Sketch::new(tol);
    for (l, &loop_id) in face.loops().iter().enumerate() {
        let coedges = body.loop_(loop_id).coedges();
        let curve_of = |c: CoedgeId| body.curve(body.edge(body.coedge(c).edge()).curve());
        // A loop that is one whole circle, in one arc or several.
        let whole = match curve_of(coedges[0]) {
            Curve::Circle(first) => coedges
                .iter()
                .all(|&c| {
                    matches!(curve_of(c), Curve::Circle(k)
                        if k.frame().origin().distance(first.frame().origin()) <= tol.resolution()
                            && (k.radius() - first.radius()).abs() <= tol.resolution())
                })
                .then_some(first),
            _ => None,
        };
        if let Some(circle) = whole {
            // The slab's circle is larger or smaller by what its one edge
            // asks.
            let centre = circle.frame().origin();
            let (at, into, grow) = work.past(coedges[0], f)?;
            let outwards = (at - centre).dot(-into) > 0.0;
            let radius = circle.radius() + if outwards { grow } else { -grow };
            if radius > tol.resolution() {
                let c = flat(centre);
                sketch
                    .add_point(&format!("o{l}"), c[0], c[1])
                    .map_err(fail)?;
                sketch
                    .add_circle(&format!("c{l}"), &format!("o{l}"), radius)
                    .map_err(fail)?;
            }
            continue;
        }
        let mut sides = Vec::new();
        for &c in coedges {
            let (at, into, grow) = work.past(c, f)?;
            let start = flat(body.vertex(body.coedge_start(c)).point());
            let out = flat_dir(-into);
            match curve_of(c) {
                Curve::Line(_) => sides.push(Side::Line {
                    start,
                    out,
                    at: out[0] * start[0] + out[1] * start[1] + grow,
                }),
                Curve::Circle(k) => {
                    let centre = flat(k.frame().origin());
                    let (middle, end) = (flat(at), flat(body.vertex(body.coedge_end(c)).point()));
                    let turn = (middle[0] - start[0]) * (end[1] - middle[1])
                        - (middle[1] - start[1]) * (end[0] - middle[0]);
                    let outwards =
                        out[0] * (middle[0] - centre[0]) + out[1] * (middle[1] - centre[1]) > 0.0;
                    let moved = k.radius() + if outwards { grow } else { -grow };
                    if moved <= tol.resolution() {
                        return Err(HollowError::Unsupported(format!(
                            "an arc in the outline of {name} is no larger than the wall is thick"
                        )));
                    }
                    sides.push(Side::Arc {
                        start,
                        centre,
                        radius: [k.radius(), moved],
                        anticlockwise: turn > 0.0,
                    });
                }
                _ => {
                    return Err(HollowError::Unsupported(format!(
                        "an edge of {name} is neither straight nor an arc"
                    )));
                }
            }
        }
        // Each side, moved out, runs from where it crosses the side before
        // to where it crosses the side after. Where two do not cross, each
        // ends where its own end went, and a short line joins them.
        let count = sides.len();
        let mut joints: Vec<Vec<[f64; 2]>> = Vec::with_capacity(count);
        for i in 0..count {
            let (before, after) = (&sides[(i + count - 1) % count], &sides[i]);
            let corner = after.start();
            let (p, q) = (before.moved(corner), after.moved(corner));
            let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
            let apart = (dx * dx + dy * dy).sqrt();
            joints.push(match before.crossing(after, corner) {
                Some(x) => vec![x],
                None if apart <= tol.resolution() => vec![p],
                None => vec![p, q],
            });
        }
        let mut n = 0;
        let mut point = |sketch: &mut Sketch, p: [f64; 2]| -> Result<String, HollowError> {
            n += 1;
            let id = format!("p{l}_{n}");
            sketch.add_point(&id, p[0], p[1]).map_err(fail)?;
            Ok(id)
        };
        // The points of each joint, then the sides and joins between them.
        let mut names: Vec<Vec<String>> = Vec::with_capacity(count);
        for joint in &joints {
            let mut ids = Vec::new();
            for &p in joint {
                ids.push(point(&mut sketch, p)?);
            }
            names.push(ids);
        }
        for i in 0..count {
            let here = &names[i];
            if let [a, b] = &here[..] {
                sketch.add_line(&format!("j{l}_{i}"), a, b).map_err(fail)?;
            }
            let from = here.last().expect("a joint has a point");
            let to = &names[(i + 1) % count][0];
            match &sides[i] {
                Side::Line { .. } => {
                    sketch
                        .add_line(&format!("l{l}_{i}"), from, to)
                        .map_err(fail)?;
                }
                Side::Arc {
                    centre,
                    anticlockwise,
                    ..
                } => {
                    let o = point(&mut sketch, *centre)?;
                    let (from, to) = if *anticlockwise {
                        (from, to)
                    } else {
                        (to, from)
                    };
                    sketch
                        .add_arc(&format!("a{l}_{i}"), &o, from, to)
                        .map_err(fail)?;
                }
            }
        }
    }
    let mut slab = extrude(id, id, &sketch, frame, -(work.thickness + work.proud))
        .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The slab's far side becomes the wall's inside: it is named as this
    // shell's face of the face it lies behind.
    if let Some(far) = slab.face_named(&format!("{id}:cap.end")) {
        slab.rename_face(far, &format!("{feature}[1]{{{name}}}"))
            .map_err(|e| HollowError::Tool(e.to_string()))?;
    }
    Ok(slab)
}

/// The slab behind the whole cylinder that face `f` is part of: a tube as
/// thick as the wall, outside a hole's wall or inside a boss's, running on
/// past each end as [`Work::past`] says.
fn tube(
    work: &Work<'_>,
    id: &str,
    feature: &str,
    f: FaceId,
    origin: Point3,
    axis: Vec3,
    radius: f64,
) -> Result<Body, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let name = work.name(f);
    let on_this = |g: FaceId| {
        matches!(body.surface(body.face(g).surface()), Surface::Cylinder(c)
            if (c.radius() - radius).abs() <= tol.resolution()
                && c.frame().z().cross(axis).norm() <= 1e-9
                && (c.frame().origin() - origin).cross(axis).norm() <= tol.resolution())
    };
    // Every face of this cylinder, found across its seams; its two ends,
    // the circles where it meets other faces: how far along the axis and
    // how far the tube goes on past each; and, for a part cylinder such as
    // a round, the straight edges where it gives way to other faces.
    let mut faces = vec![f];
    let mut ends: Vec<(f64, f64)> = Vec::new();
    let mut edges: Vec<Vec3> = Vec::new();
    let mut within: Option<Vec3> = None;
    let radial_of = |p: Point3| (p - origin) - axis * (p - origin).dot(axis);
    let mut next = 0;
    while next < faces.len() {
        let g = faces[next];
        next += 1;
        for &loop_id in body.face(g).loops() {
            for &c in body.loop_(loop_id).coedges() {
                let other = work.across(c, g)?;
                let curve = body.curve(body.edge(body.coedge(c).edge()).curve());
                match curve {
                    Curve::Line(_) if on_this(other) => {
                        if !faces.contains(&other) {
                            faces.push(other);
                        }
                    }
                    Curve::Line(l) if l.direction().cross(axis).norm() <= 1e-9 => {
                        edges.push(radial_of(body.vertex(body.coedge_start(c)).point()));
                    }
                    Curve::Circle(k)
                        if k.frame().z().cross(axis).norm() <= 1e-9 && !on_this(other) =>
                    {
                        let (at, into, grow) = work.past(c, g)?;
                        within.get_or_insert(radial_of(at));
                        let height = (k.frame().origin() - origin).dot(axis);
                        // Past the end is away from the face.
                        let sign = if into.dot(axis) > 0.0 { -1.0 } else { 1.0 };
                        ends.push((height, sign * grow));
                    }
                    Curve::Circle(_) if on_this(other) => {}
                    _ => {
                        return Err(HollowError::Unsupported(format!(
                            "{name} is not a whole cylinder square to the faces it meets"
                        )));
                    }
                }
            }
        }
    }
    let low = ends
        .iter()
        .copied()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .ok_or_else(|| HollowError::Unsupported(format!("{name} has no ends")))?;
    let high = ends
        .iter()
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("as low");
    if high.0 - low.0 <= tol.resolution() || low.1 > 0.0 || high.1 < 0.0 {
        return Err(HollowError::Unsupported(format!(
            "{name} is not a whole cylinder between two ends"
        )));
    }
    // A boss's wall faces away from its axis; a hole's, towards it.
    let at = body
        .vertex(body.coedge_start(body.loop_(body.face(f).loops()[0]).coedges()[0]))
        .point();
    let radial = (at - origin) - axis * (at - origin).dot(axis);
    let boss = work.outward(f, at).dot(radial) > 0.0;
    let (inner, outer) = if boss {
        ((radius - work.thickness).max(0.0), radius + work.proud)
    } else {
        ((radius - work.proud).max(0.0), radius + work.thickness)
    };
    let (bottom, top) = (low.0 + low.1, high.0 + high.1);
    // A plane through the axis: radius along its x, the axis along its y.
    // A part cylinder is turned only from one of its straight edges to the
    // other, through the face: the turn is counted about the axis from the
    // edge it starts at.
    let turned = |from: Vec3, to: Vec3| {
        let a = mogambo_math::scalar::atan2(from.cross(to).dot(axis), from.dot(to));
        if a < 0.0 {
            a + 2.0 * mogambo_math::scalar::PI
        } else {
            a
        }
    };
    let (radial, angle) = match edges[..] {
        [] => (radial, 360.0),
        [a, b] => {
            let inside =
                within.ok_or_else(|| HollowError::Unsupported(format!("{name} has no ends")))?;
            let (from, to) = if turned(a, inside) < turned(a, b) {
                (a, b)
            } else {
                (b, a)
            };
            (from, turned(from, to) * 180.0 / mogambo_math::scalar::PI)
        }
        _ => {
            return Err(HollowError::Unsupported(format!(
                "{name} is a cylinder in more than one piece"
            )));
        }
    };
    if angle < 360.0 && inner <= tol.resolution() {
        return Err(HollowError::Unsupported(format!(
            "{name} is a round no larger than the wall is thick"
        )));
    }
    let across = radial
        .normalized()
        .ok_or_else(|| HollowError::Tool(format!("{name} has no radius")))?;
    let frame = Frame3::new(origin, across.cross(axis), across)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut section = Sketch::new(tol);
    let corners = [[inner, bottom], [outer, bottom], [outer, top], [inner, top]];
    for (i, p) in corners.iter().enumerate() {
        section
            .add_point(&format!("q{i}"), p[0], p[1])
            .map_err(fail)?;
    }
    for (i, side) in ["bottom", "wall", "top", "core"].into_iter().enumerate() {
        section
            .add_line(side, &format!("q{i}"), &format!("q{}", (i + 1) % 4))
            .map_err(fail)?;
    }
    let mut tube = revolve(id, id, &section, frame, [0.0, 0.0], [0.0, 1.0], angle)
        .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The side of the tube away from the face is the wall's inside.
    let far = if boss { "core" } else { "wall" };
    for g in tube.face_ids().collect::<Vec<_>>() {
        let text = tube.names().text(tube.face(g).name()).to_owned();
        if text.contains(&format!("{id}:{far}"))
            && matches!(tube.surface(tube.face(g).surface()), Surface::Cylinder(_))
        {
            tube.rename_face(g, &format!("{feature}[1]{{{name}}}"))
                .map_err(|e| HollowError::Tool(e.to_string()))?;
        }
    }
    Ok(tube)
}

/// The slab behind a ball's corner, face `f` of the sphere about `centre`:
/// what lies between the three planes of its edges, which pass through the
/// centre, and outside a ball smaller by the wall's thickness. The planes
/// make a pyramid with its point at the centre; its tip is inside the
/// smaller ball, so it is made without it, as a loft between two triangles.
fn ball_slab(
    work: &Work<'_>,
    id: &str,
    feature: &str,
    f: FaceId,
    centre: Point3,
    radius: f64,
) -> Result<Body, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let name = work.name(f);
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let unsupported = || {
        HollowError::Unsupported(format!(
            "{name} is not a ball's corner between three rounds, larger than the wall is thick"
        ))
    };
    let face = body.face(f);
    let corners: Vec<Point3> = match face.loops() {
        [only] => body
            .loop_(*only)
            .coedges()
            .iter()
            .map(|&c| body.vertex(body.coedge_start(c)).point())
            .collect(),
        _ => return Err(unsupported()),
    };
    let inner = radius - work.thickness;
    let outward = work.outward(f, corners.first().copied().ok_or_else(unsupported)?);
    let convex = corners
        .first()
        .is_some_and(|&p| outward.dot(p - centre) > 0.0);
    if corners.len() != 3 || !convex || inner <= tol.resolution() {
        return Err(unsupported());
    }
    let rays: Vec<Vec3> = corners
        .iter()
        .map(|&p| (p - centre).normalized())
        .collect::<Option<_>>()
        .ok_or_else(unsupported)?;
    // The plane through the rays' ends faces the corner from this far.
    let facing = (rays[1] - rays[0])
        .cross(rays[2] - rays[0])
        .normalized()
        .ok_or_else(unsupported)?;
    let facing = if facing.dot(rays[0]) < 0.0 {
        -facing
    } else {
        facing
    };
    let reach = facing.dot(rays[0]);
    if reach < 0.2 {
        return Err(unsupported());
    }
    let triangle = |scale: f64| -> Result<(Sketch, Frame3), HollowError> {
        let frame = Frame3::new(centre + facing * (scale * reach), facing, rays[1] - rays[0])
            .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
        let mut sk = Sketch::new(tol);
        for (k, point) in ["a", "b", "c"].into_iter().enumerate() {
            let [x, y, _] = frame.to_local(centre + rays[k] * scale);
            sk.add_point(point, x, y).map_err(fail)?;
        }
        for (n, p, q) in [("ab", "a", "b"), ("bc", "b", "c"), ("ca", "c", "a")] {
            sk.add_line(n, p, q).map_err(fail)?;
        }
        Ok((sk, frame))
    };
    // The near triangle is inside the smaller ball; the far one clears the
    // corner's own sphere, with room.
    let (small, small_frame) = triangle(0.5 * inner)?;
    let (large, large_frame) = triangle((radius + work.thickness) / reach)?;
    let pyramid = crate::loft(
        id,
        ("near", &small, small_frame),
        ("far", &large, large_frame),
    )
    .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The smaller ball, turned about an axis whose poles and seam lie
    // outside the pyramid.
    let axis = rays[0] - rays[1];
    let towards = rays[0] + rays[1] + rays[2];
    let frame = Frame3::new(centre, axis.cross(-towards), axis)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let mut semi = Sketch::new(tol);
    semi.add_point("o", 0.0, 0.0).map_err(fail)?;
    semi.add_point("n", inner, 0.0).map_err(fail)?;
    semi.add_point("s", -inner, 0.0).map_err(fail)?;
    semi.add_arc("round", "o", "n", "s").map_err(fail)?;
    semi.add_line("axis", "s", "n").map_err(fail)?;
    let mut ball = revolve(id, "ball", &semi, frame, [0.0, 0.0], [1.0, 0.0], 360.0)
        .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The smaller ball's face is the wall's inside.
    for g in ball.face_ids().collect::<Vec<_>>() {
        if matches!(ball.surface(ball.face(g).surface()), Surface::Sphere(_)) {
            ball.rename_face(g, &format!("{feature}[1]{{{name}}}"))
                .map_err(|e| HollowError::Tool(e.to_string()))?;
        }
    }
    boolean(&pyramid, &ball, BooleanOp::Subtract)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// The slab behind the whole cone that face `f` is part of, between its two
/// end circles: the band between the cone and one like it a wall's
/// thickness inside the body, running on past each end as [`Work::past`]
/// says. Its section is drawn in a plane through the axis and turned.
fn cone_slab(
    work: &Work<'_>,
    id: &str,
    feature: &str,
    f: FaceId,
    origin: Point3,
    axis: Vec3,
) -> Result<Body, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let name = work.name(f);
    let unsupported = || {
        HollowError::Unsupported(format!(
            "{name} is not a whole cone between two circles about its axis"
        ))
    };
    let on_this = |g: FaceId| {
        matches!(body.surface(body.face(g).surface()), Surface::Cone(c)
            if c.frame().z().cross(axis).norm() <= 1e-9
                && (c.frame().origin() - origin).norm() <= tol.resolution())
    };
    let radial_of = |p: Point3| (p - origin) - axis * (p - origin).dot(axis);
    // Its faces, found across its seams, and its ends: for each circle,
    // its height and radius, and how far the slab goes on past it.
    let mut faces = vec![f];
    let mut ends: Vec<(f64, f64, f64)> = Vec::new();
    let mut at_face: Option<(Point3, Vec3)> = None;
    let mut next = 0;
    while next < faces.len() {
        let g = faces[next];
        next += 1;
        for &loop_id in body.face(g).loops() {
            for &c in body.loop_(loop_id).coedges() {
                let other = work.across(c, g)?;
                match body.curve(body.edge(body.coedge(c).edge()).curve()) {
                    Curve::Line(_) if on_this(other) => {
                        if !faces.contains(&other) {
                            faces.push(other);
                        }
                    }
                    Curve::Circle(k)
                        if k.frame().z().cross(axis).norm() <= 1e-9 && !on_this(other) =>
                    {
                        let (at, _, grow) = work.past(c, g)?;
                        at_face.get_or_insert((at, work.outward(g, at)));
                        ends.push(((k.frame().origin() - origin).dot(axis), k.radius(), grow));
                    }
                    Curve::Circle(_) if on_this(other) => {}
                    _ => return Err(unsupported()),
                }
            }
        }
    }
    let low = ends
        .iter()
        .copied()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .ok_or_else(unsupported)?;
    let high = ends
        .iter()
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("as low");
    let (at, normal) = at_face.ok_or_else(unsupported)?;
    let across = radial_of(at).normalized().ok_or_else(unsupported)?;
    // In the plane through the axis: radius, then height. The cone's line
    // from its lower circle to its upper, and the way out of the body.
    let run = [high.1 - low.1, high.0 - low.0];
    let length = (run[0] * run[0] + run[1] * run[1]).sqrt();
    if length <= tol.resolution() || high.0 - low.0 <= tol.resolution() {
        return Err(unsupported());
    }
    let along = [run[0] / length, run[1] / length];
    let out = [normal.dot(across), normal.dot(axis)];
    let (from, to) = (
        [low.1 - along[0] * low.2, low.0 - along[1] * low.2],
        [high.1 + along[0] * high.2, high.0 + along[1] * high.2],
    );
    let shifted = |p: [f64; 2], by: f64| [p[0] + out[0] * by, p[1] + out[1] * by];
    let mut section = vec![
        shifted(from, work.proud),
        shifted(to, work.proud),
        shifted(to, -work.thickness),
        shifted(from, -work.thickness),
    ];
    // What would cross the axis is cut off at it.
    if section.iter().any(|p| p[0] < 0.0) {
        let mut kept = Vec::new();
        for i in 0..section.len() {
            let (p, q) = (section[i], section[(i + 1) % section.len()]);
            if p[0] >= 0.0 {
                kept.push(p);
            }
            if (p[0] < 0.0) != (q[0] < 0.0) {
                let t = p[0] / (p[0] - q[0]);
                kept.push([0.0, p[1] + (q[1] - p[1]) * t]);
            }
        }
        section = kept;
    }
    let frame = Frame3::new(origin, across.cross(axis), across)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut sketch = Sketch::new(tol);
    for (i, p) in section.iter().enumerate() {
        sketch
            .add_point(&format!("q{i}"), p[0], p[1])
            .map_err(fail)?;
    }
    let count = section.len();
    for i in 0..count {
        sketch
            .add_line(
                &format!("s{i}"),
                &format!("q{i}"),
                &format!("q{}", (i + 1) % count),
            )
            .map_err(fail)?;
    }
    let mut slab = revolve(id, id, &sketch, frame, [0.0, 0.0], [0.0, 1.0], 360.0)
        .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The cone a wall's thickness inside is the wall's inside: of the
    // slab's cones, the one that does not pass through the cone's own end.
    let probe = origin
        + across * (low.1 - out[0] * work.thickness)
        + axis * (low.0 - out[1] * work.thickness);
    for g in slab.face_ids().collect::<Vec<_>>() {
        let surface = slab.surface(slab.face(g).surface());
        if matches!(surface, Surface::Cone(_)) {
            let (u, v) = surface.closest_parameters(probe);
            if surface.point(u, v).distance(probe) <= 100.0 * tol.resolution() {
                slab.rename_face(g, &format!("{feature}[1]{{{name}}}"))
                    .map_err(|e| HollowError::Tool(e.to_string()))?;
            }
        }
    }
    Ok(slab)
}
