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
//! A hole or boss of several pieces about one axis, cylinders and cones
//! joined at circles as in a countersunk hole or a chamfered rod, gets one
//! slab for the run of them: the band between the run and the run moved a
//! wall's thickness into the body, its corners mitred whatever their
//! angles.
//!
//! So far for bodies whose faces are flat, such cylinders and cones, or
//! balls' corners. Concave edges between flat faces, or between a flat
//! face and a round one, must be square steps.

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
    /// What was asked cannot be done to this body at all, said in full.
    Impossible(String),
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
            Self::Impossible(why) => f.write_str(why),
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

/// Two faces at the middle of the edge between them: the point, the
/// first face's outward normal there, the ways into it and into its
/// neighbour across the edge, the neighbour's outward normal, and the
/// neighbour.
struct Meeting {
    point: Point3,
    n: Vec3,
    into: Vec3,
    into_other: Vec3,
    m: Vec3,
    neighbour: FaceId,
}

/// What lies beyond an end of a piece of a run, if not another piece: how
/// far a slab goes on past it, and whether it is an inside corner.
type Beyond = Option<(f64, bool)>;

/// What hollowing needs to know of a body.
struct Work<'a> {
    body: &'a Body,
    thickness: f64,
    proud: f64,
    /// Set when a face is being pushed rather than a body hollowed:
    /// whether out (true) or in, and how far out of the face the outline
    /// wanted lies. The outline is then where the faces round the face,
    /// carried on, meet a plane that far out, with a little room where a
    /// cut would lie along a face.
    push: Option<(bool, f64)>,
    /// Whether any edge of such an outline was moved by a leaning face.
    leaned: core::cell::Cell<bool>,
    /// The two heights out of the face that a push sweeps between.
    reach: (f64, f64),
    /// The round walls beside a pushed face that what is swept is to be
    /// kept to: see [`Trim`].
    rounds: core::cell::RefCell<Vec<Trim>>,
}

/// A round wall lying along a pushed face, as a groove across a face or
/// the side of a bar with a flat on it. It has no plane to be carried on
/// in, so it is carried on as what it is: the swept solid is made wide
/// enough to pass it, and then kept to its own side of the whole
/// cylinder.
#[derive(Clone, Copy)]
struct Trim {
    /// Where on the axis the wall starts, the axis, and how far along it
    /// the wall runs.
    origin: Point3,
    axis: Vec3,
    length: f64,
    /// Square to the axis: from it towards the face's edge.
    toward: Vec3,
    radius: f64,
    /// Whether the face lies within the cylinder, as a flat on a bar
    /// does, or outside it, as beside a groove.
    within: bool,
    /// For a face outside the cylinder, how far past the axis, away from
    /// the edge, what is swept is cleared of the cylinder.
    past: f64,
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

    /// At the middle of coedge `c` of face `f`: the point, the face's
    /// outward normal there, the ways into the face and into its neighbour
    /// across the edge, the neighbour's outward normal, and the neighbour.
    fn meeting(&self, c: CoedgeId, f: FaceId) -> Result<Meeting, HollowError> {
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
        Ok(Meeting {
            point: d.point,
            n,
            into,
            into_other,
            m,
            neighbour,
        })
    }

    /// Whether the edge of coedge `c` is an inside corner of the body: one
    /// where the body fills more than half the space about the edge, as
    /// where a boss stands on a face or a blind hole meets its floor.
    fn inside_corner(&self, c: CoedgeId, f: FaceId) -> Result<bool, HollowError> {
        let Meeting {
            n,
            into,
            into_other,
            ..
        } = self.meeting(c, f)?;
        let smooth = into.dot(into_other) < -1.0 + 1e-9;
        Ok(!smooth && into_other.dot(n) >= 0.0)
    }

    /// A round wall that lies along pushed face `f`: a cylinder whose axis
    /// runs along the straight edge of coedge `c`. How far out of the face
    /// that edge of the outline is moved so that what is swept passes the
    /// wall at every height, the wall itself being noted to keep the swept
    /// solid to. `None` if the neighbour is no such wall; an error where
    /// the cylinder does not go as far as the push does.
    fn along_round(
        &self,
        c: CoedgeId,
        f: FaceId,
        point: Point3,
        n: Vec3,
        into: Vec3,
        neighbour: FaceId,
    ) -> Result<Option<f64>, HollowError> {
        let body = self.body;
        let Surface::Cylinder(cylinder) = body.surface(body.face(neighbour).surface()) else {
            return Ok(None);
        };
        let (origin, axis, radius) = (
            cylinder.frame().origin(),
            cylinder.frame().z(),
            cylinder.radius(),
        );
        let edge = body.edge(body.coedge(c).edge());
        let straight = matches!(body.curve(edge.curve()), Curve::Line(l)
            if l.direction().cross(axis).norm() <= 1e-9);
        if axis.dot(n).abs() > 1e-9 || !straight {
            return Ok(None);
        }
        let ended = || {
            HollowError::Unsupported(format!(
                "{} is round, and does not go as far as {} is pushed",
                self.name(neighbour),
                self.name(f)
            ))
        };
        // Seen along the axis: the axis stands `high` out of the face and
        // `aside` out of the face's edge, and at a height `z` out of the
        // face the wall is `half(z)` to either side of the axis.
        let out = -into;
        let centre = origin + axis * (point - origin).dot(axis);
        let (high, aside) = ((centre - point).dot(n), (centre - point).dot(out));
        let half = |z: f64| {
            let square = radius * radius - (z - high) * (z - high);
            (square > 0.0).then(|| square.sqrt())
        };
        let (near, far) = self.reach;
        // The wall is carried on as the whole cylinder, whether or not
        // the body's own face goes so far, as a flat wall is carried on
        // as its whole plane; but no further than the cylinder goes.
        let (Some(here), Some(a), Some(b)) = (half(0.0), half(near), half(far)) else {
            return Err(ended());
        };
        let within = aside < 0.0;
        let (grow, past) = if within {
            // Out past the wall at its widest.
            (radius + self.proud - here, 0.0)
        } else {
            // In towards the axis, to half of where the wall is at its
            // narrowest: within the wall at every height.
            let keep = 0.5 * a.min(b);
            if keep <= 10.0 * self.proud {
                return Err(ended());
            }
            (here - keep, 0.5 * keep)
        };
        // The wall runs as far along its axis as the edge does. Past an
        // end where the body stops, it is carried on a way, clear of what
        // is swept; at an end where the body goes on, as at the end of a
        // groove that stops short, it stops with the edge. Either way the
        // face at that end has to be flat and square to the axis, or the
        // edge would be another length at another height.
        let res = body.tolerance().resolution();
        let coedges = body.loop_(body.coedge(c).owner()).coedges();
        let Some(at) = coedges.iter().position(|&o| o == c) else {
            return Ok(None);
        };
        let count = coedges.len();
        let ends = [
            (body.coedge_start(c), coedges[(at + count - 1) % count]),
            (body.coedge_end(c), coedges[(at + 1) % count]),
        ];
        let over = 1.0 + radius;
        let mut span = [0.0; 2];
        for (k, (vertex, beside)) in ends.into_iter().enumerate() {
            let end = body.vertex(vertex).point();
            let along = (end - origin).dot(axis);
            let outwards = if (end - point).dot(axis) > 0.0 {
                axis
            } else {
                -axis
            };
            let cap = self.across(beside, f)?;
            let square = matches!(body.surface(body.face(cap).surface()), Surface::Plane(_))
                && self.outward(cap, end).cross(axis).norm() <= 1e-9;
            if !square {
                return Err(HollowError::Unsupported(format!(
                    "{} is round and lies along {}, and ends on {}, which is not flat and square to it",
                    self.name(neighbour),
                    self.name(f),
                    self.name(cap)
                )));
            }
            let open = self.outward(cap, end).dot(outwards) > 0.0;
            span[k] = along + if open { outwards.dot(axis) * over } else { 0.0 };
        }
        let (low, high) = (span[0].min(span[1]), span[0].max(span[1]));
        let toward = if within { out } else { -out };
        let mut rounds = self.rounds.borrow_mut();
        let start = origin + axis * low;
        if !rounds.iter().any(|t| {
            (t.radius - radius).abs() <= res
                && t.axis.cross(axis).norm() <= 1e-9
                && t.origin.distance(start) <= res
                && (t.length - (high - low)).abs() <= res
                && t.toward.dot(toward) > 0.0
        }) {
            rounds.push(Trim {
                origin: start,
                axis,
                length: high - low,
                toward,
                radius,
                within,
                past,
            });
        }
        Ok(Some(grow))
    }

    /// At the middle of coedge `c` of face `f`: the point, the way into the
    /// face across the edge, and how far a slab behind `f` goes on past
    /// the edge, which depends on how the neighbour meets it.
    fn past(&self, c: CoedgeId, f: FaceId) -> Result<(Point3, Vec3, f64), HollowError> {
        let Meeting {
            point,
            n,
            into,
            into_other,
            m,
            neighbour,
        } = self.meeting(c, f)?;
        let cos = into.dot(into_other);
        if let Some((outwards, height)) = self.push {
            // What is added carries a wall on exactly, and dips a little
            // into a step that rises from the face; what is cut away
            // stands a little clear of the walls that fall from it.
            let convex = into_other.dot(n) < 0.0;
            let room = if outwards != convex { self.proud } else { 0.0 };
            // A face that leans, carried on to the height, has moved
            // sideways by then: out of the face if it leans out.
            let across = -m.dot(into);
            if across.abs() <= 1e-9 {
                return Err(HollowError::Unsupported(format!(
                    "{} lies along {}",
                    self.name(neighbour),
                    self.name(f)
                )));
            }
            let lean = -height * m.dot(n) / across;
            // A flat face is carried on in its own plane, and a round wall
            // that stands square to the face, about the face's own normal,
            // straight up. A cone about the normal is the one round face
            // that leans and is still carried on exactly: along it the
            // outline's arc changes its radius evenly, which is what the
            // lean says. Any other round face has no plane to be carried
            // on in: taken at the edge it would be the plane that touches
            // it there, which is not the face, and the body made would be
            // another body. That is so even where that plane stands
            // square to the face, as beside a groove half a circle deep,
            // where nothing leans at the edge and the wall curves away
            // from it all the same.
            let about = |axis: Vec3| axis.cross(n).norm() <= 1e-9;
            let even = match self.body.surface(self.body.face(neighbour).surface()) {
                Surface::Plane(_) => true,
                Surface::Cylinder(cylinder) => about(cylinder.frame().z()),
                Surface::Cone(cone) => about(cone.frame().z()),
                _ => false,
            };
            if !even {
                // A cylinder lying along the face is carried on as the
                // cylinder it is.
                if let Some(grow) = self.along_round(c, f, point, n, into, neighbour)? {
                    return Ok((point, into, grow));
                }
                return Err(HollowError::Unsupported(format!(
                    "{} is round and does not stand square to {}, and a round face is carried on only where it does",
                    self.name(neighbour),
                    self.name(f)
                )));
            }
            if lean.abs() > self.body.tolerance().resolution() {
                self.leaned.set(true);
            }
            return Ok((point, into, lean + room));
        }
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
        Ok((point, into, grow))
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
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let mut inside = body.clone();
    // Cylinders already given their tube, by a point on the axis, its
    // direction and the radius: one cylinder may be several faces.
    let mut tubes: Vec<(Point3, Vec3, f64)> = Vec::new();
    // Faces of holes and bosses of several pieces, cylinders and cones
    // about one axis, already given their one slab.
    let mut chained: Vec<FaceId> = Vec::new();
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
                if seen || chained.contains(&f) {
                    None
                } else if let Some(run) = chain(&work, f)?.filter(|run| run.pieces.len() > 1) {
                    chained.extend(run.pieces.iter().flat_map(|p| p.faces.iter().copied()));
                    Some(chain_slab(&work, &id, feature, &run)?)
                } else {
                    tubes.push((origin, axis, radius));
                    Some(tube(&work, &id, feature, f, origin, axis, radius)?)
                }
            }
            Surface::Cone(_) => {
                if chained.contains(&f) {
                    None
                } else {
                    let run = chain(&work, f)?.ok_or_else(|| {
                        HollowError::Unsupported(format!(
                            "{} is not a whole cone between two circles about its axis",
                            work.name(f)
                        ))
                    })?;
                    chained.extend(run.pieces.iter().flat_map(|p| p.faces.iter().copied()));
                    Some(chain_slab(&work, &id, feature, &run)?)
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
    let name = work.name(f);
    let (sketch, frame) = flat_outline(work, f, work.proud)?;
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

/// The outline of flat face `f` as a sketch on its plane, lifted `lift`
/// out of the body and looking in, each edge moved out of the face by what
/// [`Work::past`] says.
fn flat_outline(work: &Work<'_>, f: FaceId, lift: f64) -> Result<(Sketch, Frame3), HollowError> {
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
    // Its axes are the face's own where it has them, so that a round wall
    // swept from it has its seam where the body's wall has its own.
    let own = match body.surface(face.surface()) {
        Surface::Plane(plane) => plane.frame().x(),
        _ => into.cross(n),
    };
    let frame = Frame3::new(first + n * lift, n, own)
        .or_else(|| Frame3::new(first + n * lift, n, into.cross(n)))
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
        // A straight side that has turned about, or shrunk to nothing, is
        // an edge that the moved outline no longer has.
        for i in 0..count {
            if let Side::Line { out, .. } = &sides[i] {
                let (from, to) = (
                    joints[i].last().expect("a joint has a point"),
                    &joints[(i + 1) % count][0],
                );
                // Along the side, with the face on the left: its way out,
                // turned a quarter turn.
                let run = (to[1] - from[1]) * out[0] - (to[0] - from[0]) * out[1];
                if run <= tol.resolution() {
                    return Err(HollowError::Unsupported(format!(
                        "an edge of {name} {GONE}"
                    )));
                }
            }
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
    Ok((sketch, frame))
}

/// How a push that would do away with an edge of its face is refused.
const GONE: &str = "would shrink to nothing";

/// Moves flat face `face` of `body` out by `distance`, or in if it is
/// negative: what its outline sweeps is joined to the body or cut from it,
/// so the faces that stand square to it carry on or are cut back. The
/// swept solid is named after `feature`; its far end, `feature:cap.end`, is
/// the face where it now is.
pub fn push_face(
    feature: &str,
    body: &Body,
    face: FaceId,
    distance: f64,
) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    if !distance.is_finite() || distance.abs() <= tol.resolution() {
        return Err(HollowError::BadThickness(distance));
    }
    let outwards = distance > 0.0;
    let proud = 1000.0 * tol.resolution();
    // What is added starts at the face, so that its sides run on from the
    // body's without overlapping them; what is cut starts a little
    // outside. Both end where the face is to be.
    let (near, far) = if outwards {
        (0.0, distance)
    } else {
        (proud, distance)
    };
    let at = |height: f64| Work {
        body,
        thickness: distance.abs(),
        proud,
        push: Some((outwards, height)),
        leaned: core::cell::Cell::new(false),
        reach: (near, far),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let (start, end) = (at(near), at(far));
    if matches!(
        body.surface(body.face(face).surface()),
        Surface::Cylinder(_)
    ) {
        return push_round(feature, body, face, distance);
    }
    if !matches!(body.surface(body.face(face).surface()), Surface::Plane(_)) {
        return Err(HollowError::Unsupported(format!(
            "{} is neither flat nor the wall of a round hole or boss",
            start.name(face)
        )));
    }
    let (sketch, frame) = flat_outline(&start, face, near)?;
    let (moved, moved_frame) = match flat_outline(&end, face, far) {
        // The outline loses an edge on the way: what is added is then
        // worked out from the planes of the faces round it.
        Err(HollowError::Unsupported(why)) if outwards && why.ends_with(GONE) => {
            return push_closing(feature, body, face, distance, why);
        }
        other => other?,
    };
    // Square to its neighbours, the outline is swept straight; where any
    // of them leans, what is added or cut runs from the outline as it is
    // to the outline as the neighbours, carried on, leave it.
    let tool = if end.leaned.get() || start.leaned.get() {
        crate::loft(
            feature,
            ("near", &sketch, frame),
            ("far", &moved, moved_frame),
        )
        .map_err(|e| HollowError::Tool(e.to_string()))?
    } else {
        extrude(feature, feature, &sketch, frame, far - near)
            .map_err(|e| HollowError::Tool(e.to_string()))?
    };
    // Kept to its own side of each round wall that lies along the face.
    // Outside a cylinder, what is swept loses the cylinder: the part of it
    // on the edge's side of the axis and a little past. Within one, it
    // loses what lies outside the cylinder on the edge's side: half a
    // sleeve round it, wide enough to take in all that is swept there.
    let mut tool = tool;
    for (i, round) in end.rounds.borrow().iter().enumerate() {
        let id = format!("{feature}.round{i}");
        let frame = Frame3::new(round.origin, round.axis, round.toward)
            .ok_or_else(|| HollowError::Tool(String::from("a round wall has no direction")))?;
        let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
        let r = round.radius;
        let mut section = Sketch::new(tol);
        section.add_point("o", 0.0, 0.0).map_err(fail)?;
        if round.within {
            let wide = 2.0 * r + 1.0;
            for (name, y) in [("a", -wide), ("b", -r), ("c", r), ("d", wide)] {
                section.add_point(name, 0.0, y).map_err(fail)?;
            }
            section.add_arc("outer", "o", "a", "d").map_err(fail)?;
            section.add_arc("inner", "o", "b", "c").map_err(fail)?;
            section.add_line("low", "a", "b").map_err(fail)?;
            section.add_line("high", "c", "d").map_err(fail)?;
        } else {
            let half = (r * r - round.past * round.past).max(0.0).sqrt();
            section.add_point("a", -round.past, -half).map_err(fail)?;
            section.add_point("b", -round.past, half).map_err(fail)?;
            section.add_arc("round", "o", "a", "b").map_err(fail)?;
            section.add_line("chord", "b", "a").map_err(fail)?;
        }
        let trim = extrude(&id, &id, &section, frame, round.length)
            .map_err(|e| HollowError::Tool(e.to_string()))?;
        tool = boolean(&tool, &trim, BooleanOp::Subtract)
            .map_err(HollowError::Boolean)?
            .ok_or(HollowError::TooThick)?;
    }
    let op = if outwards {
        BooleanOp::Union
    } else {
        BooleanOp::Subtract
    };
    boolean(body, &tool, op)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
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

/// One piece of a hole or boss: the faces of one cylinder or cone, and the
/// circles it runs between, each as its height along the axis and its
/// radius.
struct Piece {
    faces: Vec<FaceId>,
    ends: [[f64; 2]; 2],
}

/// A hole or boss of one or more pieces about one axis, in order from one
/// end to the other, with how far its slab goes on past each end.
struct Run {
    origin: Point3,
    axis: Vec3,
    across: Vec3,
    pieces: Vec<Piece>,
    past: [f64; 2],
    /// Whether the way out of the body lies to the left of the run, going
    /// along it with radius across and height up.
    left: bool,
}

/// The run of whole cylinders and cones about one axis that face `f` is
/// part of, joined end to end at circles. None if `f`'s cylinder is only
/// part of one, as a round along an edge is.
fn chain(work: &Work<'_>, f: FaceId) -> Result<Option<Run>, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let frame_of = |g: FaceId| match body.surface(body.face(g).surface()) {
        Surface::Cylinder(c) => Some((*c.frame(), c.radius(), 0.0)),
        Surface::Cone(c) => Some((*c.frame(), c.radius(), c.half_angle())),
        _ => None,
    };
    let Some((first, _, _)) = frame_of(f) else {
        return Ok(None);
    };
    let (origin, axis) = (first.origin(), first.z());
    let coaxial = |g: FaceId| {
        frame_of(g).is_some_and(|(fr, _, _)| {
            fr.z().cross(axis).norm() <= 1e-9
                && (fr.origin() - origin).cross(axis).norm() <= tol.resolution()
        })
    };
    let same = |g: FaceId, h: FaceId| match (frame_of(g), frame_of(h)) {
        (Some((a, ra, ha)), Some((b, rb, hb))) => {
            coaxial(g)
                && coaxial(h)
                && (ha - hb).abs() <= 1e-9
                && (ra - rb).abs() <= tol.resolution()
                && (ha.abs() <= 1e-9 || (a.origin() - b.origin()).norm() <= tol.resolution())
        }
        _ => false,
    };
    let unsupported = |g: FaceId| {
        HollowError::Unsupported(format!(
            "{} is not a whole cylinder or cone between two circles about its axis",
            work.name(g)
        ))
    };
    // Pieces, found from face to face; for each end circle of each, what
    // lies beyond: another piece, or how far the slab goes on.
    let mut pieces: Vec<Piece> = Vec::new();
    let mut beyond: Vec<[Beyond; 2]> = Vec::new();
    let mut queue = vec![f];
    let mut out = None;
    let mut across = None;
    while let Some(start) = queue.pop() {
        if pieces.iter().any(|p| p.faces.contains(&start)) {
            continue;
        }
        let mut faces = vec![start];
        let mut circles: Vec<([f64; 2], Beyond)> = Vec::new();
        let mut next = 0;
        while next < faces.len() {
            let g = faces[next];
            next += 1;
            for &loop_id in body.face(g).loops() {
                for &c in body.loop_(loop_id).coedges() {
                    let other = work.across(c, g)?;
                    match body.curve(body.edge(body.coedge(c).edge()).curve()) {
                        Curve::Line(_) if same(g, other) => {
                            if !faces.contains(&other) {
                                faces.push(other);
                            }
                        }
                        // A straight edge to anything else: part of a
                        // cylinder only.
                        Curve::Line(_) => return Ok(None),
                        Curve::Circle(_) if same(g, other) => {}
                        Curve::Circle(k) if k.frame().z().cross(axis).norm() <= 1e-9 => {
                            let at = [(k.frame().origin() - origin).dot(axis), k.radius()];
                            let grow = if coaxial(other) {
                                queue.push(other);
                                None
                            } else {
                                let (p, _, grow) = work.past(c, g)?;
                                let inside = work.inside_corner(c, g)?;
                                if out.is_none() {
                                    let radial = (p - origin) - axis * (p - origin).dot(axis);
                                    let unit = radial.normalized().ok_or_else(|| unsupported(g))?;
                                    let n = work.outward(g, p);
                                    out = Some((pieces.len(), [n.dot(unit), n.dot(axis)]));
                                    across = Some(unit);
                                }
                                Some((grow, inside))
                            };
                            if !circles.iter().any(|(q, _)| {
                                (q[0] - at[0]).abs() <= tol.resolution()
                                    && (q[1] - at[1]).abs() <= tol.resolution()
                            }) {
                                circles.push((at, grow));
                            }
                        }
                        _ => return Err(unsupported(g)),
                    }
                }
            }
        }
        let [a, b] = circles[..] else {
            return Err(unsupported(start));
        };
        pieces.push(Piece {
            faces,
            ends: [a.0, b.0],
        });
        beyond.push([a.1, b.1]);
    }
    // In order: from a piece with an end that meets no other piece, each
    // next piece being the one that shares the last one's far circle.
    let close = |p: [f64; 2], q: [f64; 2]| {
        (p[0] - q[0]).abs() <= tol.resolution() && (p[1] - q[1]).abs() <= tol.resolution()
    };
    let Some(first) = (0..pieces.len()).find(|&i| beyond[i].iter().any(Option::is_some)) else {
        return Err(unsupported(f));
    };
    let mut order = vec![first];
    let mut flipped = vec![beyond[first][0].is_none()];
    let (grow, _) = beyond[first][usize::from(flipped[0])].unwrap_or((0.0, false));
    let mut past = [grow, 0.0];
    loop {
        let last = *order.last().expect("not empty");
        let far = usize::from(!flipped[order.len() - 1]);
        if let Some((grow, _)) = beyond[last][far] {
            past[1] = grow;
            break;
        }
        let end = pieces[last].ends[far];
        let Some((i, k)) = (0..pieces.len())
            .filter(|i| !order.contains(i))
            .find_map(|i| {
                (0..2)
                    .find(|&k| close(pieces[i].ends[k], end))
                    .map(|k| (i, k))
            })
        else {
            return Err(unsupported(f));
        };
        order.push(i);
        flipped.push(k == 1);
    }
    if order.len() != pieces.len() {
        return Err(unsupported(f));
    }
    let (out_of, out) = out.ok_or_else(|| unsupported(f))?;
    let across = across.ok_or_else(|| unsupported(f))?;
    let mut sorted = Vec::with_capacity(pieces.len());
    let mut left = false;
    for (&i, &flip) in order.iter().zip(&flipped) {
        let p = &pieces[i];
        let ends = if flip { [p.ends[1], p.ends[0]] } else { p.ends };
        // The way out is told on one piece: it lies to one side of the
        // run, and to the same side of every piece.
        if i == out_of {
            let d = [ends[1][1] - ends[0][1], ends[1][0] - ends[0][0]];
            left = d[0] * out[1] - d[1] * out[0] > 0.0;
        }
        sorted.push(Piece {
            faces: p.faces.clone(),
            ends,
        });
    }
    Ok(Some(Run {
        origin,
        axis,
        across,
        pieces: sorted,
        past,
        left,
    }))
}

/// The slab behind a run of cylinders and cones about one axis: the band
/// between the run and the run moved a wall's thickness into the body, its
/// corners mitred, drawn in a plane through the axis and turned.
fn chain_slab(work: &Work<'_>, id: &str, feature: &str, run: &Run) -> Result<Body, HollowError> {
    let body = work.body;
    let tol = *body.tolerance();
    let name = work.name(run.pieces[0].faces[0]);
    // The run as points, radius then height, carried on past its ends.
    let mut points: Vec<[f64; 2]> = run
        .pieces
        .iter()
        .map(|p| [p.ends[0][1], p.ends[0][0]])
        .collect();
    let last = run.pieces.last().expect("a run has a piece").ends[1];
    points.push([last[1], last[0]]);
    let unit = |a: [f64; 2], b: [f64; 2]| -> Result<[f64; 2], HollowError> {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if l <= tol.resolution() {
            return Err(HollowError::Unsupported(format!(
                "{name} has a piece of no length"
            )));
        }
        Ok([d[0] / l, d[1] / l])
    };
    let count = points.len();
    let mut along = Vec::with_capacity(count - 1);
    for i in 0..count - 1 {
        along.push(unit(points[i], points[i + 1])?);
    }
    points[0] = [
        points[0][0] - along[0][0] * run.past[0],
        points[0][1] - along[0][1] * run.past[0],
    ];
    points[count - 1] = [
        points[count - 1][0] + along[count - 2][0] * run.past[1],
        points[count - 1][1] + along[count - 2][1] * run.past[1],
    ];
    // The way out of the body lies to one side of the run throughout.
    let side = if run.left { 1.0 } else { -1.0 };
    let normal = |d: [f64; 2]| [-d[1] * side, d[0] * side];
    // The run moved `by` along its normals, each corner where the moved
    // pieces before and after it cross.
    let moved = |by: f64| -> Vec<[f64; 2]> {
        (0..count)
            .map(|i| {
                let before = along[i.saturating_sub(1)];
                let after = along[i.min(count - 2)];
                let (n1, n2) = (normal(before), normal(after));
                let (c1, c2) = (
                    n1[0] * points[i][0] + n1[1] * points[i][1] + by,
                    n2[0] * points[i][0] + n2[1] * points[i][1] + by,
                );
                let det = n1[0] * n2[1] - n2[0] * n1[1];
                if det.abs() > 1e-9 {
                    [
                        (c1 * n2[1] - c2 * n1[1]) / det,
                        (n1[0] * c2 - n2[0] * c1) / det,
                    ]
                } else {
                    [points[i][0] + n2[0] * by, points[i][1] + n2[1] * by]
                }
            })
            .collect()
    };
    let inner = moved(-work.thickness);
    let mut section = moved(work.proud);
    section.extend(inner.iter().rev().copied());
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
    let frame = Frame3::new(run.origin, run.across.cross(run.axis), run.across)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut sketch = Sketch::new(tol);
    for (i, p) in section.iter().enumerate() {
        sketch
            .add_point(&format!("q{i}"), p[0], p[1])
            .map_err(fail)?;
    }
    let sides = section.len();
    for i in 0..sides {
        sketch
            .add_line(
                &format!("s{i}"),
                &format!("q{i}"),
                &format!("q{}", (i + 1) % sides),
            )
            .map_err(fail)?;
    }
    let mut slab = revolve(id, id, &sketch, frame, [0.0, 0.0], [0.0, 1.0], 360.0)
        .map_err(|e| HollowError::Tool(format!("behind {name}: {e}")))?;
    // The inside of the wall behind each piece: the slab's face through
    // the middle of that piece moved in.
    for (i, piece) in run.pieces.iter().enumerate() {
        let middle = [
            0.5 * (inner[i][0] + inner[i + 1][0]),
            0.5 * (inner[i][1] + inner[i + 1][1]),
        ];
        let probe = run.origin + run.across * middle[0] + run.axis * middle[1];
        let behind = work.name(piece.faces[0]);
        for g in slab.face_ids().collect::<Vec<_>>() {
            let surface = slab.surface(slab.face(g).surface());
            if !matches!(surface, Surface::Cylinder(_) | Surface::Cone(_)) {
                continue;
            }
            let (u, v) = surface.closest_parameters(probe);
            if surface.point(u, v).distance(probe) <= 100.0 * tol.resolution() {
                slab.rename_face(g, &format!("{feature}[1]{{{behind}}}"))
                    .map_err(|e| HollowError::Tool(e.to_string()))?;
            }
        }
    }
    Ok(slab)
}

/// Takes away the round hole or boss that face `face` is part of: a hole
/// is filled and a boss cut off, leaving the faces it stood in as they
/// would be without it. The hole or boss is the run of whole cylinders and
/// cones about one axis that the face belongs to, and must end on flat
/// faces square to that axis. The solid added or cut is named after
/// `feature`.
pub fn remove_round(feature: &str, body: &Body, face: FaceId) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let proud = 1000.0 * tol.resolution();
    // No wall is made here: the thickness only stands in where one is
    // asked for.
    let work = Work {
        body,
        thickness: proud,
        proud,
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let run = chain(&work, face)?.ok_or_else(|| {
        HollowError::Unsupported(format!(
            "{name} is not a whole round hole or boss about one axis"
        ))
    })?;
    square_ends(&work, &run)?;
    // The run as points, radius then height, and whether the body lies
    // outside it, as round a hole, or inside, as in a boss.
    let mut points: Vec<[f64; 2]> = run
        .pieces
        .iter()
        .map(|p| [p.ends[0][1], p.ends[0][0]])
        .collect();
    let last = run.pieces.last().expect("a run has a piece").ends[1];
    points.push([last[1], last[0]]);
    let first = [points[1][0] - points[0][0], points[1][1] - points[0][1]];
    let side = if run.left { 1.0 } else { -1.0 };
    let hole = -first[1] * side < 0.0 || (first[1] == 0.0 && first[0] * side > 0.0);
    // What fills a hole, or cuts a boss off, is the hole or the boss
    // itself, to its own radius and its own ends, and no larger. It was
    // made a little larger once, to stand clear of the faces it shares
    // with the body; but the body may have another face within that
    // little, as where a boss over a slot touches the slot's end, and
    // the tool then took a sliver of what was not the boss. Faces that
    // coincide are what a boolean is given here, and it deals with them.
    let count = points.len();
    let (low, high) = (points[0][1], points[count - 1][1]);
    let mut section = vec![[0.0, low]];
    section.extend(points.iter().copied());
    section.push([0.0, high]);
    section.dedup_by(|a, b| {
        (a[0] - b[0]).abs() <= tol.resolution() && (a[1] - b[1]).abs() <= tol.resolution()
    });
    let frame = Frame3::new(run.origin, run.across.cross(run.axis), run.across)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut sketch = Sketch::new(tol);
    for (i, p) in section.iter().enumerate() {
        sketch
            .add_point(&format!("q{i}"), p[0], p[1])
            .map_err(fail)?;
    }
    let sides = section.len();
    for i in 0..sides {
        sketch
            .add_line(
                &format!("s{i}"),
                &format!("q{i}"),
                &format!("q{}", (i + 1) % sides),
            )
            .map_err(fail)?;
    }
    let tool = revolve(
        feature,
        feature,
        &sketch,
        frame,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .map_err(|e| HollowError::Tool(format!("round {name}: {e}")))?;
    let op = if hole {
        BooleanOp::Union
    } else {
        BooleanOp::Subtract
    };
    boolean(body, &tool, op)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// Whether a run of cylinders and cones ends, each way, on a flat face
/// square to its axis: the face a hole opens in or stops at, or a boss
/// stands on or is topped by. Deleting the run, or moving its wall, fills
/// or cuts level with those faces, which is right only if they are flat
/// and level; on a dome or a slant it would leave a flat where the face
/// should run on. An error naming the face if not.
fn square_ends(work: &Work<'_>, run: &Run) -> Result<(), HollowError> {
    let body = work.body;
    let of_run = |g: FaceId| run.pieces.iter().any(|p| p.faces.contains(&g));
    for piece in &run.pieces {
        for &g in &piece.faces {
            for &l in body.face(g).loops() {
                for &c in body.loop_(l).coedges() {
                    let other = work.across(c, g)?;
                    if of_run(other) {
                        continue;
                    }
                    let at = body.vertex(body.coedge_start(c)).point();
                    let square =
                        matches!(body.surface(body.face(other).surface()), Surface::Plane(_))
                            && work.outward(other, at).cross(run.axis).norm() <= 1e-9;
                    if !square {
                        return Err(HollowError::Unsupported(format!(
                            "{} ends on {}, which is not a flat face square to its axis",
                            work.name(g),
                            work.name(other)
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Takes away what face `face` belongs to, leaving the body as it would
/// be without it: a round hole or boss, by any of its round faces; a
/// pocket, by its flat floor, or a boss, by its flat top; or a round along
/// an edge. The solid added or cut is named after `feature`.
pub fn remove_face(feature: &str, body: &Body, face: FaceId) -> Result<Body, HollowError> {
    match body.surface(body.face(face).surface()) {
        Surface::Plane(_) => match remove_flat(feature, body, face) {
            // Not a whole top: it may be what a cut has left of a round
            // boss's top, and the boss is then found by its wall.
            Err(HollowError::Unsupported(flat)) => match wall_under(body, face) {
                Some(wall) => match remove_cut_round(feature, body, wall) {
                    Err(HollowError::Unsupported(cut)) => {
                        Err(HollowError::Unsupported(format!("{flat}; and {cut}")))
                    }
                    other => other,
                },
                None => Err(HollowError::Unsupported(flat)),
            },
            other => other,
        },
        Surface::Cylinder(_) | Surface::Cone(_) => {
            let work = Work {
                body,
                thickness: 1000.0 * body.tolerance().resolution(),
                proud: 1000.0 * body.tolerance().resolution(),
                push: None,
                leaned: core::cell::Cell::new(false),
                reach: (0.0, 0.0),
                rounds: core::cell::RefCell::new(Vec::new()),
            };
            match chain(&work, face)? {
                Some(_) => remove_round(feature, body, face),
                // Part of a cylinder only: a round along an edge, or what
                // other features have left of a hole or a boss.
                None => match remove_edge_round(feature, body, face) {
                    Err(HollowError::Unsupported(round)) => {
                        match remove_cut_round(feature, body, face) {
                            Err(HollowError::Unsupported(cut)) => {
                                Err(HollowError::Unsupported(format!("{round}; and {cut}")))
                            }
                            other => other,
                        }
                    }
                    other => other,
                },
            }
        }
        _ => Err(HollowError::Unsupported(format!(
            "{} is not a face of a kind that is deleted yet",
            body.names().text(body.face(face).name())
        ))),
    }
}

/// The wall of the round boss that flat face `face` is the top of, or a
/// piece of the top of: a cylinder square to the face, facing away from
/// its axis, that the face meets at an outside corner along an arc. None
/// if the face meets no such wall, or the walls of more than one.
fn wall_under(body: &Body, face: FaceId) -> Option<FaceId> {
    let res = body.tolerance().resolution();
    let work = Work {
        body,
        thickness: 1000.0 * res,
        proud: 1000.0 * res,
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let mut found: Option<(FaceId, Point3, f64)> = None;
    for &l in body.face(face).loops() {
        for &c in body.loop_(l).coedges() {
            if !matches!(
                body.curve(body.edge(body.coedge(c).edge()).curve()),
                Curve::Circle(_)
            ) {
                continue;
            }
            let wall = work.across(c, face).ok()?;
            let Surface::Cylinder(cylinder) = body.surface(body.face(wall).surface()) else {
                continue;
            };
            let at = body.vertex(body.coedge_start(c)).point();
            let (origin, axis) = (cylinder.frame().origin(), cylinder.frame().z());
            let radial = (at - origin) - axis * (at - origin).dot(axis);
            let boss = work.outward(wall, at).dot(radial) > 0.0;
            let square = work.outward(face, at).cross(axis).norm() <= 1e-9;
            if !boss || !square || work.inside_corner(c, face).ok()? {
                continue;
            }
            match found {
                None => found = Some((wall, origin, cylinder.radius())),
                Some((_, o, r)) => {
                    if (o - origin).cross(axis).norm() > res || (r - cylinder.radius()).abs() > res
                    {
                        return None;
                    }
                }
            }
        }
    }
    found.map(|(wall, _, _)| wall)
}

/// Takes away what is left of a round hole or boss that flat faces have
/// cut into: `face` is a piece of its cylinder that ends sideways at
/// straight edges where flat faces along the axis cut it, as a slot
/// across a hole leaves the hole's wall in two pieces, and may have arcs
/// part of the way along where the floor of such a cut meets it.
///
/// The piece goes as it would if the faces that cut it ran on. A boss is
/// cut away whole, from its lowest level to its highest. A hole is filled
/// between those levels but for what the faces that cut it took, so a
/// slot across a hole is whole again once the hole's wall is gone, and
/// nothing of the slot is filled.
fn remove_cut_round(feature: &str, body: &Body, face: FaceId) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let res = tol.resolution();
    let work = Work {
        body,
        thickness: 1000.0 * res,
        proud: 1000.0 * res,
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let not_one = || {
        HollowError::Unsupported(format!(
            "{name} is not a piece of a round hole or boss cut by flat faces along its length: a piece of a cylinder, ending sideways at straight edges on flat faces, which either all look at one another or all look away"
        ))
    };
    let Surface::Cylinder(cylinder) = body.surface(body.face(face).surface()) else {
        return Err(not_one());
    };
    let (origin, axis, radius) = (
        cylinder.frame().origin(),
        cylinder.frame().z(),
        cylinder.radius(),
    );
    // The piece may be several faces: where the cylinder's seam falls in
    // it, it is two, joined along the seam. Its edges are arcs about the
    // axis, at two levels, and straight edges along the axis, each to
    // another face of the piece or to a flat face that cuts it.
    let same = |g: FaceId| match body.surface(body.face(g).surface()) {
        Surface::Cylinder(c) => {
            c.frame().z().cross(axis).norm() <= 1e-9
                && (c.frame().origin() - origin).cross(axis).norm() <= res
                && (c.radius() - radius).abs() <= res
        }
        _ => false,
    };
    let mut piece = vec![face];
    // Arcs, each with its level and the face across it; and the flat
    // faces across straight edges, each by a point of the edge and the
    // way the face looks.
    let mut arcs: Vec<(f64, FaceId, Point3)> = Vec::new();
    let mut cuts: Vec<(Point3, Vec3)> = Vec::new();
    // For each of those, how many straight edges of the piece lie on it.
    let mut edges_on: Vec<usize> = Vec::new();
    let mut at = None;
    let cut_by = |cuts: &mut Vec<(Point3, Vec3)>, p: Point3, n: Vec3| -> usize {
        match cuts
            .iter()
            .position(|&(q, m)| (m - n).norm() <= 1e-9 && (p - q).dot(n).abs() <= res)
        {
            Some(k) => k,
            None => {
                cuts.push((p, n));
                cuts.len() - 1
            }
        }
    };
    let mut next = 0;
    while next < piece.len() {
        let g = piece[next];
        next += 1;
        for &l in body.face(g).loops() {
            for &c in body.loop_(l).coedges() {
                let edge = body.edge(body.coedge(c).edge());
                let [t0, t1] = edge.interval();
                let curve = body.curve(edge.curve());
                let middle = curve.point(0.5 * (t0 + t1));
                at.get_or_insert(middle);
                let other = work.across(c, g)?;
                let joined = same(other);
                if joined && !piece.contains(&other) {
                    piece.push(other);
                }
                match curve {
                    Curve::Circle(k) if k.frame().z().cross(axis).norm() <= 1e-9 => {
                        if !joined {
                            arcs.push(((k.frame().origin() - origin).dot(axis), other, middle));
                        }
                    }
                    Curve::Line(_) if joined => {}
                    Curve::Line(_) => {
                        if !matches!(body.surface(body.face(other).surface()), Surface::Plane(_)) {
                            return Err(not_one());
                        }
                        let n = work.outward(other, middle);
                        // A flat face along the axis.
                        if n.dot(axis).abs() > 1e-9 {
                            return Err(not_one());
                        }
                        let k = cut_by(&mut cuts, middle, n);
                        edges_on.resize(cuts.len(), 0);
                        edges_on[k] += 1;
                    }
                    _ => return Err(not_one()),
                }
            }
        }
    }
    let Some(at) = at else {
        return Err(not_one());
    };
    let low = arcs.iter().map(|a| a.0).fold(f64::INFINITY, f64::min);
    let high = arcs.iter().map(|a| a.0).fold(f64::NEG_INFINITY, f64::max);
    if cuts.is_empty() || arcs.is_empty() || high - low <= res {
        return Err(not_one());
    }
    // A hole's wall faces its axis and a boss's faces away.
    let radial = (at - origin) - axis * (at - origin).dot(axis);
    let hole = work.outward(face, at).dot(radial) < 0.0;
    // Arcs between the piece's two ends are where something cut into it
    // part of the way along, as a slot across a hole's mouth does: the
    // floor of the cut, a flat face square to the axis, is one of the
    // faces that cut it.
    for &(h, other, middle) in &arcs {
        if h - low <= res || high - h <= res {
            continue;
        }
        let n = work.outward(other, middle);
        let flat = matches!(body.surface(body.face(other).surface()), Surface::Plane(_));
        if !flat || n.cross(axis).norm() > 1e-9 {
            if hole {
                return Err(not_one());
            }
            continue;
        }
        cut_by(&mut cuts, middle, n);
    }
    let tool_error = |what: &'static str| {
        let name = name.clone();
        move |e: crate::ExtrudeError| HollowError::Tool(format!("{what} of {name}: {e}"))
    };
    let across = cylinder.frame().x();
    let frame = Frame3::new(origin + axis * low, axis, across).ok_or_else(not_one)?;
    let mut round = Sketch::new(tol);
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    round.add_point("o", 0.0, 0.0).map_err(fail)?;
    round.add_circle("c", "o", radius).map_err(fail)?;
    let whole =
        extrude(feature, feature, &round, frame, high - low).map_err(tool_error("the plug"))?;
    // A block standing on the plane of a face that cuts the piece, in
    // front of the face or behind it.
    let reach = 4.0 * (radius + (high - low));
    let block = |k: usize, (p, n): (Point3, Vec3), front: bool| -> Result<Body, HollowError> {
        let n = if front { n } else { -n };
        let x = if n.cross(axis).norm() > 1e-9 {
            axis
        } else {
            across
        };
        let on = Frame3::new(p, n, x).ok_or_else(not_one)?;
        let mut square = Sketch::new(tol);
        for (q, x, y) in [
            ("p1", -reach, -reach),
            ("p2", reach, -reach),
            ("p3", reach, reach),
            ("p4", -reach, reach),
        ] {
            square.add_point(q, x, y).map_err(fail)?;
        }
        for (l, a, b) in [
            ("l1", "p1", "p2"),
            ("l2", "p2", "p3"),
            ("l3", "p3", "p4"),
            ("l4", "p4", "p1"),
        ] {
            square.add_line(l, a, b).map_err(fail)?;
        }
        let id = format!("{feature}.{}{k}", if front { "front" } else { "back" });
        extrude(&id, &id, &square, on, reach).map_err(tool_error("a block beside the plug"))
    };
    // A boss is cut away whole: what the faces that cut it took is gone
    // already. A hole is filled but for what those faces took, which is
    // told from how they stand to one another. Faces that look at each
    // other, as a slot's two sides and its floor do, enclose what they
    // took: it lies in front of all of them at once, and the rest of the
    // cylinder is filled. Faces that look away from each other, as the
    // two sides of a plate's corner do, each took all that lies in front
    // of it, and what is filled lies behind them all. A piece cut by one
    // face is either. Faces that do neither are not told apart yet.
    let mut plug = whole.clone();
    if hole {
        let in_front = |(p, _): (Point3, Vec3), (q, m): (Point3, Vec3)| (p - q).dot(m);
        let pairs: Vec<(usize, usize)> = (0..cuts.len())
            .flat_map(|a| {
                (0..cuts.len())
                    .filter(move |&b| b != a)
                    .map(move |b| (a, b))
            })
            .collect();
        let facing = pairs.iter().all(|&(a, b)| in_front(cuts[a], cuts[b]) > res);
        let apart = pairs
            .iter()
            .all(|&(a, b)| in_front(cuts[a], cuts[b]) <= res);
        if apart {
            for (k, &cut) in cuts.iter().enumerate() {
                plug = boolean(&plug, &block(k, cut, true)?, BooleanOp::Subtract)
                    .map_err(HollowError::Boolean)?
                    .ok_or_else(not_one)?;
            }
        } else if facing {
            // A cut that goes right across the hole meets its wall along
            // two lines on each side. One that comes in and stops inside
            // meets it along one, and where it stopped is gone with the
            // hole: run on, its sides would carry it right across, which
            // is not where it ended.
            if edges_on.contains(&1) {
                return Err(HollowError::Unsupported(format!(
                    "a cut ends inside {name}: where it ended is gone with the hole, and its sides run on would carry it across"
                )));
            }
            let mut taken = Some(whole.clone());
            for (k, &cut) in cuts.iter().enumerate() {
                taken = match taken {
                    Some(t) => boolean(&t, &block(k, cut, false)?, BooleanOp::Subtract)
                        .map_err(HollowError::Boolean)?,
                    None => None,
                };
            }
            if let Some(taken) = taken {
                plug = boolean(&whole, &taken, BooleanOp::Subtract)
                    .map_err(HollowError::Boolean)?
                    .ok_or_else(not_one)?;
            }
        } else {
            return Err(not_one());
        }
    }
    let op = if hole {
        BooleanOp::Union
    } else {
        BooleanOp::Subtract
    };
    boolean(body, &plug, op)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// Takes away the pocket whose floor, or the boss whose top, flat face
/// `face` is: the face is pushed back to where its walls end, so a pocket
/// is filled to its mouth and a boss cut off at its foot.
fn remove_flat(feature: &str, body: &Body, face: FaceId) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let work = Work {
        body,
        thickness: 1000.0 * tol.resolution(),
        proud: 1000.0 * tol.resolution(),
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let not_one = || {
        HollowError::Unsupported(format!(
            "{name} is not the floor of a pocket or the top of a boss: a flat face with one outline, whose walls all rise from it or all fall from it to one level"
        ))
    };
    let [outline] = body.face(face).loops() else {
        return Err(not_one());
    };
    let coedges = body.loop_(*outline).coedges();
    let first = *coedges.first().ok_or_else(not_one)?;
    let at = body.vertex(body.coedge_start(first)).point();
    let n = work.outward(face, at);
    // Its walls all meet it at inside corners, as a pocket's do its
    // floor, or all at outside ones, as a boss's do its top; and how far
    // each wall reaches from the face, which is the same for all.
    let mut pocket = None;
    let mut depth: Option<f64> = None;
    for &c in coedges {
        let inside = work.inside_corner(c, face)?;
        if *pocket.get_or_insert(inside) != inside {
            return Err(not_one());
        }
        let wall = work.across(c, face)?;
        let way = if inside { 1.0 } else { -1.0 };
        let mut reach: f64 = 0.0;
        for &l in body.face(wall).loops() {
            for &w in body.loop_(l).coedges() {
                let p = body.vertex(body.coedge_start(w)).point();
                reach = reach.max((p - at).dot(n) * way);
            }
        }
        match depth {
            Some(d) if (d - reach).abs() > tol.resolution() => return Err(not_one()),
            _ => depth = Some(reach),
        }
        // A boss stands on something and a pocket opens in something:
        // where the wall ends, far from the face, it turns the other way,
        // into the face the boss stands on or the pocket's mouth is in.
        for &l in body.face(wall).loops() {
            for &w in body.loop_(l).coedges() {
                let far = |p: Point3| ((p - at).dot(n) * way - reach).abs() <= tol.resolution();
                if far(body.vertex(body.coedge_start(w)).point())
                    && far(body.vertex(body.coedge_end(w)).point())
                {
                    if work.inside_corner(w, wall)? == inside {
                        return Err(not_one());
                    }
                    // And what it turns into is flat and level with the
                    // face: the pocket's mouth is in it, or the boss
                    // stands on it. On a face that slants or is round,
                    // filling to one level or cutting off at one is not
                    // what taking the pocket or the boss away leaves.
                    let beyond = work.across(w, wall)?;
                    let level =
                        matches!(body.surface(body.face(beyond).surface()), Surface::Plane(_))
                            && work.outward(beyond, at).cross(n).norm() <= 1e-9;
                    if beyond != face && !level {
                        return Err(not_one());
                    }
                }
            }
        }
    }
    let (pocket, depth) = (pocket.ok_or_else(not_one)?, depth.ok_or_else(not_one)?);
    if depth <= tol.resolution() {
        return Err(not_one());
    }
    push_face(feature, body, face, if pocket { depth } else { -depth })
}

/// Takes away the round along an edge that cylinder face `face` is: the
/// corner it rounded is put back, sharp, by joining on what lies between
/// the round and the two flat faces it runs into, carried on to meet.
fn remove_edge_round(feature: &str, body: &Body, face: FaceId) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let work = Work {
        body,
        thickness: 1000.0 * tol.resolution(),
        proud: 1000.0 * tol.resolution(),
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let not_one = || {
        HollowError::Unsupported(format!(
            "{name} is not a round along one edge between two flat faces, ending on flat faces square to it"
        ))
    };
    let Surface::Cylinder(cylinder) = body.surface(body.face(face).surface()) else {
        return Err(not_one());
    };
    let (origin, axis, radius) = (
        cylinder.frame().origin(),
        cylinder.frame().z(),
        cylinder.radius(),
    );
    let radial_of = |p: Point3| (p - origin) - axis * (p - origin).dot(axis);
    // Its two straight edges, where it runs into the flats, and its two
    // ends, arcs lying in flat faces square to its axis.
    let mut tangents: Vec<Vec3> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    let [outline] = body.face(face).loops() else {
        return Err(not_one());
    };
    for &c in body.loop_(*outline).coedges() {
        let other = work.across(c, face)?;
        let start = body.vertex(body.coedge_start(c)).point();
        let flat = |g: FaceId| matches!(body.surface(body.face(g).surface()), Surface::Plane(_));
        match body.curve(body.edge(body.coedge(c).edge()).curve()) {
            Curve::Line(l) if l.direction().cross(axis).norm() <= 1e-9 && flat(other) => {
                let out = radial_of(start).normalized().ok_or_else(not_one)?;
                // A round runs into the flat beside it smoothly: the flat
                // is square to the round's radius where they meet. A
                // cylinder that a flat face cuts across, as a boss with a
                // flat cut off it, meets it at a corner and is not a
                // round along an edge, though it has the same edges.
                if work.outward(other, start).cross(out).norm() > 1e-9 {
                    return Err(not_one());
                }
                tangents.push(out);
            }
            Curve::Circle(_)
                if flat(other) && work.outward(other, start).cross(axis).norm() <= 1e-9 =>
            {
                ends.push((start - origin).dot(axis));
            }
            _ => return Err(not_one()),
        }
    }
    let ([u1, u2], [h0, h1]) = (tangents[..].try_into().map_err(|_| not_one())?, {
        let pair: [f64; 2] = ends[..].try_into().map_err(|_| not_one())?;
        [pair[0].min(pair[1]), pair[0].max(pair[1])]
    });
    let (u1, u2): (Vec3, Vec3) = (u1, u2);
    // The body is inside the round, towards its axis: a round that adds
    // material, in an inside corner, is not this.
    let on_face = origin + axis * h0 + (u1 + u2).normalized().ok_or_else(not_one)? * radius;
    if work.outward(face, on_face).dot(radial_of(on_face)) <= 0.0 || 1.0 + u1.dot(u2) <= 1e-9 {
        return Err(not_one());
    }
    // Across the edge: the corner the flats meet at, the two places the
    // round runs into them, and the round's centre.
    let foot = origin + axis * h0;
    let corner = (u1 + u2) * (radius / (1.0 + u1.dot(u2)));
    let frame = Frame3::new(foot, axis, u1).ok_or_else(not_one)?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut sketch = Sketch::new(tol);
    let places = [corner, u1 * radius, Vec3::ZERO, u2 * radius];
    for (i, v) in places.iter().enumerate() {
        let [x, y, _] = frame.to_local(foot + *v);
        sketch.add_point(&format!("q{i}"), x, y).map_err(fail)?;
    }
    for i in 0..4 {
        sketch
            .add_line(
                &format!("s{i}"),
                &format!("q{i}"),
                &format!("q{}", (i + 1) % 4),
            )
            .map_err(fail)?;
    }
    let tool = extrude(feature, feature, &sketch, frame, h1 - h0)
        .map_err(|e| HollowError::Tool(format!("along {name}: {e}")))?;
    boolean(body, &tool, BooleanOp::Union)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// Moves the wall of a round hole or boss, cylinder face `face`, out of
/// the body by `distance`, or in if it is negative: a boss grows or
/// shrinks, and a hole, whose wall faces its own axis, narrows or widens.
/// The wall must be a whole cylinder that ends on flat faces square to
/// its axis. The ring added or cut is named after `feature`.
fn push_round(
    feature: &str,
    body: &Body,
    face: FaceId,
    distance: f64,
) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let proud = 1000.0 * tol.resolution();
    let work = Work {
        body,
        thickness: proud,
        proud,
        push: None,
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let run = chain(&work, face)?
        .filter(|run| {
            let [piece] = &run.pieces[..] else {
                return false;
            };
            (piece.ends[0][1] - piece.ends[1][1]).abs() <= tol.resolution()
        })
        .ok_or_else(|| {
            HollowError::Unsupported(format!(
                "{name} is not the whole wall of a round hole or boss, a cylinder that ends on flat faces square to it"
            ))
        })?;
    square_ends(&work, &run)?;
    let [low, high] = run.pieces[0].ends;
    let (radius, rise) = (low[1], high[0] - low[0]);
    // The body lies outside the wall, round a hole, or inside it, in a
    // boss: going up the wall, the way out is towards the axis or away.
    let hole = (rise > 0.0) == run.left;
    let moved = if hole {
        radius - distance
    } else {
        radius + distance
    };
    if moved <= proud {
        return Err(HollowError::Impossible(format!(
            "pushed {distance}, {name} would close up, its radius being {radius}: delete it instead"
        )));
    }
    // The ring between where the wall is and where it is to be, and no
    // more: from one radius to the other and from one end to the other.
    // It reached a little past each once, to stand clear of the faces it
    // shares with the body; but a hole widened until it comes under a
    // boss has the boss within that little, and the ring took a sliver
    // of its foot.
    let adds = distance > 0.0;
    let (inner, outer) = (radius.min(moved), radius.max(moved));
    let (from, to) = (low[0], high[0]);
    let section = [[inner, from], [outer, from], [outer, to], [inner, to]];
    let frame = Frame3::new(run.origin, run.across.cross(run.axis), run.across)
        .ok_or_else(|| HollowError::Tool(format!("{name} has no direction")))?;
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let mut sketch = Sketch::new(tol);
    for (i, p) in section.iter().enumerate() {
        sketch
            .add_point(&format!("q{i}"), p[0], p[1])
            .map_err(fail)?;
    }
    for i in 0..4 {
        sketch
            .add_line(
                &format!("s{i}"),
                &format!("q{i}"),
                &format!("q{}", (i + 1) % 4),
            )
            .map_err(fail)?;
    }
    let tool = revolve(
        feature,
        feature,
        &sketch,
        frame,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .map_err(|e| HollowError::Tool(format!("round {name}: {e}")))?;
    let op = if adds {
        BooleanOp::Union
    } else {
        BooleanOp::Subtract
    };
    boolean(body, &tool, op)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}

/// What is left of a large square when it is cut back to one side of each
/// of `lines`, a line being the points `p` with `a . p <= b`: its corners
/// in order.
fn clipped(lines: &[([f64; 2], f64)], half: f64) -> Vec<[f64; 2]> {
    let mut shape = vec![[-half, -half], [half, -half], [half, half], [-half, half]];
    for &(a, b) in lines {
        let over = |p: [f64; 2]| a[0] * p[0] + a[1] * p[1] - b;
        let mut next = Vec::with_capacity(shape.len() + 1);
        for i in 0..shape.len() {
            let (p, q) = (shape[i], shape[(i + 1) % shape.len()]);
            let (dp, dq) = (over(p), over(q));
            if dp <= 0.0 {
                next.push(p);
            }
            if (dp < 0.0 && dq > 0.0) || (dp > 0.0 && dq < 0.0) {
                let t = dp / (dp - dq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        shape = next;
        if shape.len() < 3 {
            return Vec::new();
        }
    }
    shape
}

/// The area of a shape given by its corners in order.
fn area_of(shape: &[[f64; 2]]) -> f64 {
    let twice: f64 = (0..shape.len())
        .map(|i| {
            let (p, q) = (shape[i], shape[(i + 1) % shape.len()]);
            p[0] * q[1] - p[1] * q[0]
        })
        .sum();
    twice.abs() / 2.0
}

/// Moves flat face `face` out by `distance` when the faces round it,
/// carried on, close in so far that the face loses an edge on the way, or
/// is brought to an edge or a point exactly there. What is added is what
/// lies over the face, under where it is to be, and inside the plane of
/// every face round it. So far for a face with one outline of straight
/// edges that bulges nowhere inwards, standing out from flat faces all
/// round; `why` is said otherwise.
fn push_closing(
    feature: &str,
    body: &Body,
    face: FaceId,
    distance: f64,
    why: String,
) -> Result<Body, HollowError> {
    let tol = *body.tolerance();
    let work = Work {
        body,
        thickness: distance,
        proud: 1000.0 * tol.resolution(),
        push: Some((true, 0.0)),
        leaned: core::cell::Cell::new(false),
        reach: (0.0, 0.0),
        rounds: core::cell::RefCell::new(Vec::new()),
    };
    let name = work.name(face);
    let not_yet = || HollowError::Unsupported(why.clone());
    let (Surface::Plane(plane), [outline]) = (
        body.surface(body.face(face).surface()),
        body.face(face).loops(),
    ) else {
        return Err(not_yet());
    };
    let coedges = body.loop_(*outline).coedges();
    let first = body.vertex(body.coedge_start(coedges[0])).point();
    let n = work.outward(face, first);
    let frame = Frame3::new(first, n, plane.frame().x()).ok_or_else(not_yet)?;
    // Each edge: where it starts, and the plane of the face across it, by
    // a point and the way out of the body.
    let mut corners = Vec::new();
    let mut planes = Vec::new();
    for &c in coedges {
        let Meeting {
            point,
            m,
            neighbour,
            ..
        } = work.meeting(c, face)?;
        let straight = matches!(
            body.curve(body.edge(body.coedge(c).edge()).curve()),
            Curve::Line(_)
        );
        let flat = matches!(
            body.surface(body.face(neighbour).surface()),
            Surface::Plane(_)
        );
        if !straight || !flat || work.inside_corner(c, face)? {
            return Err(not_yet());
        }
        let start = body.vertex(body.coedge_start(c)).point();
        let along = (body.vertex(body.coedge_end(c)).point() - start)
            .normalized()
            .ok_or_else(not_yet)?;
        let [x, y, _] = frame.to_local(start);
        corners.push([x, y]);
        planes.push((point, m, along));
    }
    let count = corners.len();
    let turns: Vec<f64> = (0..count)
        .map(|i| {
            let (p, q, r) = (
                corners[i],
                corners[(i + 1) % count],
                corners[(i + 2) % count],
            );
            (q[0] - p[0]) * (r[1] - q[1]) - (q[1] - p[1]) * (r[0] - q[0])
        })
        .collect();
    if !(turns.iter().all(|&t| t > 0.0) || turns.iter().all(|&t| t < 0.0)) {
        return Err(not_yet());
    }
    let reach = body
        .vertex_ids()
        .map(|v| body.vertex(v).point().distance(first))
        .fold(distance, f64::max);
    let large = 4.0 * (reach + distance);
    // The face as it would be at a height: inside every plane there.
    let left = |height: f64| {
        let lines: Vec<([f64; 2], f64)> = planes
            .iter()
            .map(|&(point, m, _)| {
                (
                    [m.dot(frame.x()), m.dot(frame.y())],
                    m.dot(point - first) - height * m.dot(n),
                )
            })
            .collect();
        area_of(&clipped(&lines, large))
    };
    // Something of the face is left where it is to be, or it comes to an
    // edge or a point just there: else the faces round it have met before,
    // and it can go no further than that.
    let some = tol.resolution() * reach;
    let top = if left(distance) > some {
        distance
    } else {
        let (mut low, mut high) = (0.0, distance);
        for _ in 0..80 {
            let middle = (low + high) / 2.0;
            if left(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        if distance - low > 10.0 * tol.resolution() {
            // To a billionth, so that 20 is not said as 19.999999999999996.
            let met = (low * 1e9).round() / 1e9;
            return Err(HollowError::Impossible(format!(
                "the faces round {name} meet {met} out from it, and it cannot be pushed further than that"
            )));
        }
        distance + reach
    };
    let fail = |e: mogambo_sketch::SketchError| HollowError::Tool(e.to_string());
    let square = |half: f64| -> Result<Sketch, HollowError> {
        let mut sketch = Sketch::new(tol);
        for (i, p) in [[-half, -half], [half, -half], [half, half], [-half, half]]
            .iter()
            .enumerate()
        {
            sketch
                .add_point(&format!("q{i}"), p[0], p[1])
                .map_err(fail)?;
        }
        for i in 0..4 {
            sketch
                .add_line(
                    &format!("s{i}"),
                    &format!("q{i}"),
                    &format!("q{}", (i + 1) % 4),
                )
                .map_err(fail)?;
        }
        Ok(sketch)
    };
    let tool_failed = |e: crate::ExtrudeError| HollowError::Tool(format!("over {name}: {e}"));
    let mut tool = extrude(feature, feature, &square(large)?, frame, top).map_err(tool_failed)?;
    for (i, &(point, m, along)) in planes.iter().enumerate() {
        let beyond = Frame3::new(point, m, along).ok_or_else(not_yet)?;
        let id = format!("{feature}_side{i}");
        let outside =
            extrude(&id, &id, &square(4.0 * large)?, beyond, 4.0 * large).map_err(tool_failed)?;
        tool = boolean(&tool, &outside, BooleanOp::Subtract)
            .map_err(HollowError::Boolean)?
            .ok_or_else(not_yet)?;
    }
    boolean(body, &tool, BooleanOp::Union)
        .map_err(HollowError::Boolean)?
        .ok_or(HollowError::TooThick)
}
