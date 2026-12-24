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
//! So far for bodies whose faces are all flat, with concave edges only at
//! such steps.

use core::fmt;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Vec3};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, FaceId, Sense};

use crate::{BooleanError, BooleanOp, boolean, extrude};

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
                "{what}: bodies are hollowed so far when all their faces are flat and their inside corners are square steps"
            ),
            Self::TooThick => f.write_str("the walls would meet: there is nothing left to hollow"),
            Self::Tool(why) => write!(f, "a wall could not be made: {why}"),
            Self::Boolean(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for HollowError {}

/// One edge of a face's outline: where it starts, in the face's plane, the
/// way out of the face across it, and how far the slab goes on past it.
struct Side {
    start: [f64; 2],
    out: [f64; 2],
    grow: f64,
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
    let proud = 1000.0 * tol.resolution();
    let name = |f: FaceId| body.names().text(body.face(f).name()).to_owned();
    let outward = |f: FaceId, at: Point3| -> Result<Vec3, HollowError> {
        let face = body.face(f);
        let surface = body.surface(face.surface());
        if !matches!(surface, Surface::Plane(_)) {
            return Err(HollowError::Unsupported(format!("{} is not flat", name(f))));
        }
        let (u, v) = surface.closest_parameters(at);
        let n = surface.normal(u, v);
        Ok(if face.sense() == Sense::Same { n } else { -n })
    };
    let mut inside = body.clone();
    for (k, f) in body.face_ids().enumerate() {
        if open.contains(&f) {
            continue;
        }
        let face = body.face(f);
        let first = body
            .loop_(face.loops()[0])
            .coedges()
            .first()
            .map(|&c| body.vertex(body.coedge_start(c)).point())
            .ok_or_else(|| HollowError::Unsupported(format!("{} has no outline", name(f))))?;
        let n = outward(f, first)?;
        // The slab's sketch lies a little outside the face, looking in.
        let x_hint = body
            .loop_(face.loops()[0])
            .coedges()
            .first()
            .map(|&c| body.vertex(body.coedge_end(c)).point() - first)
            .unwrap_or(Vec3::ZERO);
        let frame = Frame3::new(first + n * proud, n, x_hint)
            .ok_or_else(|| HollowError::Tool(format!("{} has no direction", name(f))))?;
        let flat = |p: Point3| {
            let [x, y, _] = frame.to_local(p);
            [x, y]
        };
        let flat_dir = |v: Vec3| [v.dot(frame.x()), v.dot(frame.y())];
        let mut sketch = Sketch::new(tol);
        let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
        for (l, &loop_id) in face.loops().iter().enumerate() {
            let mut sides = Vec::new();
            for &c in body.loop_(loop_id).coedges() {
                let coedge = body.coedge(c);
                let edge = body.edge(coedge.edge());
                if !matches!(body.curve(edge.curve()), Curve::Line(_)) {
                    return Err(HollowError::Unsupported(format!(
                        "an edge of {} is not straight",
                        name(f)
                    )));
                }
                let start = body.vertex(body.coedge_start(c)).point();
                let end = body.vertex(body.coedge_end(c)).point();
                let along = (end - start).normalized().ok_or_else(|| {
                    HollowError::Unsupported(format!("an edge of {} has no length", name(f)))
                })?;
                // Loops keep their face on the left, seen from outside.
                let into = n.cross(along);
                let other = edge
                    .coedges()
                    .iter()
                    .copied()
                    .find(|&o| o != c)
                    .ok_or_else(|| {
                        HollowError::Unsupported(format!("an edge of {} is open", name(f)))
                    })?;
                let neighbour = body.loop_(body.coedge(other).owner()).face();
                let m = outward(neighbour, start)?;
                let into_other = m.cross(-along);
                let cos = into.dot(into_other);
                let convex = into_other.dot(n) < 0.0;
                let grow = if convex {
                    // Past a right angle the neighbour's wall lies under
                    // this face's plane, as far as the wall is thick.
                    let sin = (1.0 - cos * cos).max(0.0).sqrt();
                    if cos < -1e-9 && sin > 1e-9 {
                        thickness * (-cos / sin) + proud
                    } else {
                        proud
                    }
                } else if cos.abs() <= 1e-9 {
                    thickness
                } else {
                    return Err(HollowError::Unsupported(format!(
                        "the inside corner between {} and {} is not square",
                        name(f),
                        name(neighbour)
                    )));
                };
                sides.push(Side {
                    start: flat(start),
                    out: flat_dir(-into),
                    grow,
                });
            }
            // Each corner of the grown outline is where the lines of the
            // sides before and after it, moved out, cross.
            let count = sides.len();
            let mut corners: Vec<[f64; 2]> = Vec::new();
            for i in 0..count {
                let (before, after) = (&sides[(i + count - 1) % count], &sides[i]);
                // A line through p with normal o: o · q = o · p + grow.
                let (a1, b1) = (before.out[0], before.out[1]);
                let (a2, b2) = (after.out[0], after.out[1]);
                let c1 = a1 * before.start[0] + b1 * before.start[1] + before.grow;
                let c2 = a2 * after.start[0] + b2 * after.start[1] + after.grow;
                let det = a1 * b2 - a2 * b1;
                if det.abs() > 1e-9 {
                    corners.push([(c1 * b2 - c2 * b1) / det, (a1 * c2 - a2 * c1) / det]);
                } else {
                    // The sides run on in one line: a step if they grow
                    // by different amounts.
                    let p = after.start;
                    corners.push([p[0] + a1 * before.grow, p[1] + b1 * before.grow]);
                    if (before.grow - after.grow).abs() > tol.resolution() {
                        corners.push([p[0] + a2 * after.grow, p[1] + b2 * after.grow]);
                    }
                }
            }
            let count = corners.len();
            for (i, p) in corners.iter().enumerate() {
                sketch
                    .add_point(&format!("p{l}_{i}"), p[0], p[1])
                    .map_err(fail)?;
            }
            for i in 0..count {
                sketch
                    .add_line(
                        &format!("l{l}_{i}"),
                        &format!("p{l}_{i}"),
                        &format!("p{l}_{}", (i + 1) % count),
                    )
                    .map_err(fail)?;
            }
        }
        let id = format!("{feature}.{}", k + 1);
        let mut slab = extrude(&id, &id, &sketch, frame, -(thickness + proud))
            .map_err(|e| HollowError::Tool(format!("behind {}: {e}", name(f))))?;
        // The slab's far side becomes the wall's inside: it is named as
        // this shell's face of the face it lies behind.
        if let Some(far) = slab.face_named(&format!("{id}:cap.end")) {
            slab.rename_face(far, &format!("{feature}[1]{{{}}}", name(f)))
                .map_err(|e| HollowError::Tool(e.to_string()))?;
        }
        inside = boolean(&inside, &slab, BooleanOp::Subtract)
            .map_err(HollowError::Boolean)?
            .ok_or(HollowError::TooThick)?;
    }
    boolean(body, &inside, BooleanOp::Subtract)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}
