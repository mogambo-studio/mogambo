//! Chamfers and fillets of edges.
//!
//! Each edge gets a tool: the solid between the edge and the chamfer's
//! plane or the fillet's round, swept along the edge. A convex edge loses
//! its tool; a concave edge gains it. The booleans then do the rest, so a
//! chamfer or fillet is exactly as robust as they are.
//!
//! Two kinds of edge are handled, which between them cover most edges of
//! machined parts:
//!
//! - a straight edge between two flat faces, where the tool is the section
//!   extruded along the edge;
//! - a circle where a flat face meets a cylinder square to it, such as the
//!   rim of a hole or a boss, where the tool is the section turned about
//!   the cylinder's axis.
//!
//! Where three filleted edges meet square to one another at a convex
//! corner, as at the corners of a box, the rolling ball's corner is an
//! exact sphere (record 0017): each edge's tool stops a radius short of
//! the corner, and a corner tool, a cube less the ball, takes the rest.
//! At other corners each tool is still cut separately, for now.

use core::fmt;

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Vec3, scalar};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, EdgeId, Sense};

use crate::{BooleanError, BooleanOp, boolean, extrude, revolve};

/// Which blend, and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blend {
    /// A flat cut, setting back this distance along both faces.
    Chamfer(f64),
    /// A round of this radius.
    Fillet(f64),
}

/// Why edges could not be blended.
#[derive(Debug, Clone, PartialEq)]
pub enum BlendError {
    /// The size is not finite or not larger than the resolution.
    BadSize(f64),
    /// The edge is not one of the kinds handled. Carries the edge's name.
    Unsupported(String),
    /// The faces at the edge meet at no angle: they are tangent.
    Tangent(String),
    /// The tool could not be made.
    Tool(String),
    /// Applying the tool failed.
    Boolean(BooleanError),
    /// The blend would remove the whole body.
    Empty,
    /// The blend reaches further across a face than the face goes: the
    /// edge, the face, and how far it reaches.
    TooWide(String, String, f64),
    /// The blends of two edges overlap on the face between them: the two
    /// edges and the face.
    Overlap(String, String, String),
    /// A straight edge ends on a face that is not flat and square to it:
    /// the edge and the face.
    End(String, String),
    /// A round edge is only part of its circle. Carries the edge's name.
    Part(String),
}

impl fmt::Display for BlendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadSize(s) => write!(f, "size {s} must be finite and larger than the resolution"),
            Self::Unsupported(e) => write!(
                f,
                "edge {e} is not one blends handle yet: a straight edge between flat faces, or a circle where a flat face meets a cylinder square to it"
            ),
            Self::Tangent(e) => write!(
                f,
                "the faces at edge {e} are tangent, so there is no edge to blend"
            ),
            Self::Tool(why) => write!(f, "the blend's shape could not be made: {why}"),
            Self::Boolean(e) => write!(f, "{e}"),
            Self::Empty => f.write_str("the blend would leave nothing of the body"),
            Self::TooWide(edge, face, reach) => write!(
                f,
                "the blend of edge {edge} would reach {reach} across face {face}, which is not that wide there; use a smaller size"
            ),
            Self::Overlap(a, b, face) => write!(
                f,
                "the blends of edges {a} and {b} would overlap on face {face}, which lies between them; use a smaller size"
            ),
            Self::Part(edge) => write!(
                f,
                "edge {edge} is only part of a circle, the rest of the rim being cut away or built over: a blend goes all the way round a rim, and no part of one yet"
            ),
            Self::End(edge, face) => write!(
                f,
                "edge {edge} ends on face {face}, which is not flat and square to it: a blend is carried to such an end, or to a corner a ball rounds, and no other yet"
            ),
        }
    }
}

impl std::error::Error for BlendError {}

/// The two faces at an edge: for each, the unit direction leaving the
/// edge across the face, at `at`, and the face's outward normal there.
struct Sides {
    into: [Vec3; 2],
    normal: [Vec3; 2],
    surfaces: [Surface; 2],
}

fn sides(body: &Body, e: EdgeId, at: f64) -> Option<Sides> {
    sides_at(body, e, at)
}

fn sides_at(body: &Body, e: EdgeId, at: f64) -> Option<Sides> {
    let edge = body.edge(e);
    let curve = body.curve(edge.curve());
    let d = curve.derivatives(at);
    let coedges = edge.coedges();
    if coedges.len() != 2 {
        return None;
    }
    let mut into = [Vec3::ZERO; 2];
    let mut normal = [Vec3::ZERO; 2];
    let mut surfaces = Vec::with_capacity(2);
    for (k, &c) in coedges.iter().enumerate() {
        let coedge = body.coedge(c);
        let face = body.face(body.loop_(coedge.owner()).face());
        let surface = body.surface(face.surface()).clone();
        let (u, v) = surface.closest_parameters(d.point);
        let n = surface.normal(u, v);
        let n = if face.sense() == Sense::Same { n } else { -n };
        let t = if coedge.sense() == Sense::Same {
            d.first
        } else {
            -d.first
        };
        // Loops keep their face on the left, seen from outside.
        into[k] = n.cross(t).normalized()?;
        normal[k] = n;
        surfaces.push(surface);
    }
    Some(Sides {
        into,
        normal,
        surfaces: [surfaces[0].clone(), surfaces[1].clone()],
    })
}

/// The section of the tool in coordinates `(a, b)` along `x` and `y`, with
/// the edge at the origin and the faces leaving along `(1, 0)` and
/// `(cos φ, sin φ)`: a list of named points, and the lines and the arc
/// joining them.
struct Section {
    points: Vec<(&'static str, [f64; 2])>,
    lines: Vec<(&'static str, &'static str, &'static str)>,
    /// `(id, centre, from, to)`, anticlockwise.
    arc: Option<(&'static str, &'static str, &'static str, &'static str)>,
}

/// The section, standing `proud` beyond the two faces along `away1` and
/// `away2` (each face's normal, in section coordinates, pointing to the
/// side where the extra slice changes nothing), so that the tool's flat
/// sides never coincide with the faces.
fn section(blend: Blend, phi: f64, proud: f64, away1: [f64; 2], away2: [f64; 2]) -> Section {
    let (s, c) = scalar::sin_cos(phi);
    let (t1, t2) = match blend {
        Blend::Chamfer(d) => ([d, 0.0], [d * c, d * s]),
        // Tangent at distance r / tan(φ/2) from the edge.
        Blend::Fillet(r) => {
            let a = r * (1.0 + c) / s;
            ([a, 0.0], [a * c, a * s])
        }
    };
    let off = |p: [f64; 2], v: [f64; 2]| [p[0] + proud * v[0], p[1] + proud * v[1]];
    let mut points = vec![
        ("one", t1),
        ("one_out", off(t1, away1)),
        ("corner", off(off([0.0, 0.0], away1), away2)),
        ("two_out", off(t2, away2)),
        ("two", t2),
    ];
    let mut lines = vec![
        ("face1", "one", "one_out"),
        ("back1", "one_out", "corner"),
        ("back2", "corner", "two_out"),
        ("face2", "two_out", "two"),
    ];
    let arc = match blend {
        Blend::Chamfer(_) => {
            lines.push(("chamfer", "two", "one"));
            None
        }
        Blend::Fillet(r) => {
            // Centred on the bisector, a radius from both faces.
            points.push(("centre", [t1[0], r]));
            Some(("round", "centre", "two", "one"))
        }
    };
    Section { points, lines, arc }
}

/// A sketch of the section, with points mapped by `map` from section
/// coordinates to the sketch's, and the arc reversed if `mirrored`.
fn sketch_of(
    tol: &mogambo_math::Tolerance,
    s: &Section,
    map: impl Fn([f64; 2]) -> [f64; 2],
    mirrored: bool,
) -> Result<Sketch, BlendError> {
    let fail = |e: mogambo_sketch::SketchError| BlendError::Tool(e.to_string());
    let mut sk = Sketch::new(*tol);
    for &(id, p) in &s.points {
        let [x, y] = map(p);
        sk.add_point(id, x, y).map_err(fail)?;
    }
    for &(id, a, b) in &s.lines {
        sk.add_line(id, a, b).map_err(fail)?;
    }
    if let Some((id, centre, from, to)) = s.arc {
        let (from, to) = if mirrored { (to, from) } else { (from, to) };
        sk.add_arc(id, centre, from, to).map_err(fail)?;
    }
    Ok(sk)
}

/// The angle between the two faces' directions leaving the edge, and the
/// unit vector completing the first into a basis of their plane.
fn opening(into: [Vec3; 2], edge: &str) -> Result<(f64, Vec3), BlendError> {
    let c = into[0].dot(into[1]).clamp(-1.0, 1.0);
    let w = (into[1] - into[0] * c)
        .normalized()
        .ok_or_else(|| BlendError::Tangent(edge.to_owned()))?;
    let phi = scalar::acos(c);
    if phi < 1e-6 || phi > scalar::PI - 1e-6 {
        return Err(BlendError::Tangent(edge.to_owned()));
    }
    Ok((phi, w))
}

/// A convex corner where three chosen edges meet, at any angles.
struct BallCorner {
    vertex: mogambo_topology::VertexId,
    at: Point3,
    edges: [EdgeId; 3],
    /// Unit directions along the edges, away from the corner.
    away: [Vec3; 3],
    /// The centre of the ball that touches all three faces from inside.
    centre: Point3,
    /// Unit normals into the body of the face opposite each edge: the one
    /// the other two edges lie in.
    inward: [Vec3; 3],
    /// How far along each edge its fillet stops: where the plane through
    /// the ball's centre, square to the edge, crosses it.
    stops: [f64; 3],
}

/// The corners of `body` where exactly three edges meet, all of them among
/// `edges`, straight, convex and between flat faces, each long enough for
/// its fillet to stop short of the corner.
fn ball_corners(body: &Body, edges: &[EdgeId], radius: f64) -> Vec<BallCorner> {
    let res = body.tolerance().resolution();
    let straight_convex = |e: EdgeId| -> bool {
        let edge = body.edge(e);
        let [t0, t1] = edge.interval();
        matches!(body.curve(edge.curve()), Curve::Line(_))
            && sides(body, e, 0.5 * (t0 + t1)).is_some_and(|s| {
                matches!(s.surfaces, [Surface::Plane(_), Surface::Plane(_)])
                    && s.into[1].dot(s.normal[0]) < 0.0
            })
    };
    let mut out = Vec::new();
    for v in body.vertex_ids() {
        let at = body.vertex(v).point();
        let meeting: Vec<EdgeId> = body
            .edge_ids()
            .filter(|&e| body.edge(e).start() == v || body.edge(e).end() == v)
            .collect();
        let [a, b, c] = meeting[..] else { continue };
        if ![a, b, c]
            .iter()
            .all(|e| edges.contains(e) && straight_convex(*e))
        {
            continue;
        }
        let away = [a, b, c].map(|e| {
            let edge = body.edge(e);
            let other = if edge.start() == v {
                edge.end()
            } else {
                edge.start()
            };
            body.vertex(other).point() - at
        });
        let unit = away.map(|d| d * (1.0 / d.norm()));
        // The face opposite edge k holds the other two; its normal into
        // the body leans along edge k.
        let mut inward = [unit[0]; 3];
        let mut flat = false;
        for k in 0..3 {
            let n = unit[(k + 1) % 3].cross(unit[(k + 2) % 3]);
            match n.normalized() {
                Some(n) if n.dot(unit[k]).abs() > 1e-9 => {
                    inward[k] = if n.dot(unit[k]) > 0.0 { n } else { -n };
                }
                _ => flat = true,
            }
        }
        if flat {
            continue;
        }
        // The point a radius from all three faces.
        let [n1, n2, n3] = inward;
        let det = n1.dot(n2.cross(n3));
        if det.abs() < 1e-12 {
            continue;
        }
        let offset = (n2.cross(n3) + n3.cross(n1) + n1.cross(n2)) * (radius / det);
        let stops = unit.map(|u| offset.dot(u));
        if (0..3).any(|k| stops[k] <= res || away[k].norm() < stops[k] - res) {
            continue;
        }
        out.push(BallCorner {
            vertex: v,
            at,
            edges: [a, b, c],
            away: unit,
            centre: at + offset,
            inward,
            stops,
        });
    }
    out
}

/// What a fillet of `radius` removes at a ball corner: what lies on the
/// corner's side of the three planes through the ball's centre square to
/// the edges, where the edges' fillets stop, less the ball that touches
/// all three faces.
///
/// Those planes make a three-sided pyramid with its point at the ball's
/// centre. Its tip lies inside the ball, so the tool is made without it: a
/// loft between two triangles that the pyramid cuts from planes facing the
/// corner, one inside the ball and one beyond the corner.
fn corner_tool(
    tol: &mogambo_math::Tolerance,
    id: &str,
    corner: &BallCorner,
    radius: f64,
) -> Result<Body, BlendError> {
    let fail = |e: String| BlendError::Tool(e);
    let sk_fail = |e: mogambo_sketch::SketchError| BlendError::Tool(e.to_string());
    let [d1, d2, d3] = corner.away;
    let centre = corner.centre;
    let proud = 1000.0 * tol.resolution();
    // Towards the corner from the centre, and the pyramid's three edges:
    // each runs from the centre to where the ball touches a face, and on.
    let facing = (-(d1 + d2 + d3))
        .normalized()
        .ok_or_else(|| fail(String::from("a corner's edges cancel")))?;
    let rays = corner.inward.map(|n| -n);
    let lean = rays.map(|r| r.dot(facing));
    if lean.iter().any(|&l| l <= 1e-9) {
        return Err(fail(String::from("a corner too sharp to round")));
    }
    // The far triangle clears the corner and where the fillets stop; the
    // near one is inside the ball.
    let mut far: f64 = facing.dot(corner.at - centre);
    for (k, d) in corner.away.iter().enumerate() {
        far = far.max(facing.dot(corner.at + *d * corner.stops[k] - centre));
    }
    for l in lean {
        far = far.max(radius * l);
    }
    let far = far + radius + proud;
    let near = 0.5 * radius * lean.iter().fold(f64::INFINITY, |a, &b| a.min(b));
    let x_hint = rays[0] - facing * lean[0];
    let triangle = |height: f64| -> Result<(Sketch, Frame3), BlendError> {
        let frame = Frame3::new(centre + facing * height, facing, x_hint)
            .ok_or_else(|| fail(String::from("a corner's frame")))?;
        let mut sk = Sketch::new(*tol);
        for (k, name) in ["a", "b", "c"].into_iter().enumerate() {
            let at = centre + rays[k] * (height / lean[k]);
            let [x, y, _] = frame.to_local(at);
            sk.add_point(name, x, y).map_err(sk_fail)?;
        }
        for (n, p, q) in [("ab", "a", "b"), ("bc", "b", "c"), ("ca", "c", "a")] {
            sk.add_line(n, p, q).map_err(sk_fail)?;
        }
        Ok((sk, frame))
    };
    let (small, small_frame) = triangle(near)?;
    let (large, large_frame) = triangle(far)?;
    let pyramid = crate::loft(
        id,
        ("near", &small, small_frame),
        ("far", &large, large_frame),
    )
    .map_err(|e| fail(e.to_string()))?;
    // The ball, turned about an axis whose poles and seam lie outside the
    // pyramid: along d1 − d2, its seam towards d1 + d2 + d3.
    let axis = d1 - d2;
    let frame = Frame3::new(centre, axis.cross(d1 + d2 + d3), axis)
        .ok_or_else(|| fail(String::from("a ball's frame")))?;
    let mut semi = Sketch::new(*tol);
    semi.add_point("o", 0.0, 0.0).map_err(sk_fail)?;
    semi.add_point("n", radius, 0.0).map_err(sk_fail)?;
    semi.add_point("s", -radius, 0.0).map_err(sk_fail)?;
    semi.add_arc("round", "o", "n", "s").map_err(sk_fail)?;
    semi.add_line("axis", "s", "n").map_err(sk_fail)?;
    let ball = revolve(id, "ball", &semi, frame, [0.0, 0.0], [1.0, 0.0], 360.0)
        .map_err(|e| fail(e.to_string()))?;
    boolean(&pyramid, &ball, BooleanOp::Subtract)
        .map_err(BlendError::Boolean)?
        .ok_or(BlendError::Empty)
}

/// Blends `edges` of `body`, naming the new faces after `feature`. Edges
/// on one circle are blended once.
pub fn blend(
    feature: &str,
    body: &Body,
    edges: &[EdgeId],
    blend: Blend,
) -> Result<Body, BlendError> {
    let tol = *body.tolerance();
    let size = match blend {
        Blend::Chamfer(d) => d,
        Blend::Fillet(r) => r,
    };
    if !size.is_finite() || size <= tol.resolution() {
        return Err(BlendError::BadSize(size));
    }
    let mut tools: Vec<(Body, bool)> = Vec::new();
    let mut circles: Vec<(Point3, f64)> = Vec::new();
    // For each edge and each face beside it: how far its blend reaches
    // across the face, and the point it reaches at the edge's middle.
    let mut reaches: Vec<(EdgeId, mogambo_topology::FaceId, f64, Point3)> = Vec::new();
    // Corners the rolling ball rounds to a sphere, and the edge ends there.
    let corners = match blend {
        Blend::Fillet(r) => ball_corners(body, edges, r),
        Blend::Chamfer(_) => Vec::new(),
    };
    // How far short of vertex `v` the fillet of edge `e` stops, if a ball
    // rounds the corner there.
    let stops_short = |e: EdgeId, v: mogambo_topology::VertexId| {
        corners.iter().find_map(|c| {
            let k = c.edges.iter().position(|&x| x == e)?;
            (c.vertex == v).then_some(c.stops[k])
        })
    };
    for (k, &e) in edges.iter().enumerate() {
        let name = body.names().text(body.edge(e).name()).to_owned();
        let id = format!("{feature}.{}", k + 1);
        let edge = body.edge(e);
        let curve = body.curve(edge.curve()).clone();
        let [t0, t1] = edge.interval();
        let sides =
            sides(body, e, 0.5 * (t0 + t1)).ok_or_else(|| BlendError::Unsupported(name.clone()))?;
        let (phi, w) = opening(sides.into, &name)?;
        // How far the blend reaches across each face from the edge: to
        // where a round is tangent, or a chamfer's setback. It must still
        // be on the face there, all along the edge; a blend wider than a
        // face beside it is no blend of that edge, though the tool would
        // cut something.
        let reach = match blend {
            Blend::Chamfer(d) => d,
            Blend::Fillet(r) => {
                let (sin, cos) = scalar::sin_cos(phi);
                r * (1.0 + cos) / sin
            }
        };
        let beside: Vec<mogambo_topology::FaceId> = edge
            .coedges()
            .iter()
            .map(|&c| body.loop_(body.coedge(c).owner()).face())
            .collect();
        for share in [0.25, 0.5, 0.75] {
            let t = t0 + (t1 - t0) * share;
            let here = sides_at(body, e, t).ok_or_else(|| BlendError::Unsupported(name.clone()))?;
            for (k, &face) in beside.iter().enumerate() {
                let p = curve.point(t) + here.into[k] * reach;
                if let Ok((_, crate::OnFace::Outside)) = crate::point_on_face(body, face, p) {
                    return Err(BlendError::TooWide(
                        name.clone(),
                        body.names().text(body.face(face).name()).to_owned(),
                        reach,
                    ));
                }
                if share == 0.5 {
                    reaches.push((e, face, reach, p));
                }
            }
        }
        // That looked at three places along the edge. Between them
        // something else may stand within the blend's reach: another
        // hole in the face, a boss's foot on it, a notch in its side. So
        // every other edge of the two faces is gone along too, and none
        // may come nearer the edge than the blend reaches. Edges that
        // meet this one at its ends are its ends' business.
        let ends = [edge.start(), edge.end()];
        // How near a point is to this edge: to the part of its curve
        // that is the edge, not to the rest of a circle it is an arc of.
        let (lo, hi) = (t0.min(t1), t0.max(t1));
        let nearest = |p: Point3| {
            let mut t = curve.closest_parameter(p);
            if let Some(period) = curve.period() {
                while t < lo {
                    t += period;
                }
                while t >= lo + period {
                    t -= period;
                }
            }
            if (lo..=hi).contains(&t) {
                curve.point(t).distance(p)
            } else {
                curve.point(lo).distance(p).min(curve.point(hi).distance(p))
            }
        };
        for &face in &beside {
            for &l in body.face(face).loops() {
                for &c in body.loop_(l).coedges() {
                    let x = body.coedge(c).edge();
                    let other = body.edge(x);
                    if x == e || ends.contains(&other.start()) || ends.contains(&other.end()) {
                        continue;
                    }
                    let [a, b] = other.interval();
                    let path = body.curve(other.curve());
                    // Exactly, where both are straight or arcs and stand
                    // to one another in a way that has an exact answer.
                    // Otherwise by going along the other edge: at 33
                    // places, which finds how near those places are and
                    // may miss a nearer one between two of them. That is
                    // left only for edges that are traced or splines, or
                    // askew to this one.
                    let near = crate::nearest::least_distance(&curve, [t0, t1], path, [a, b])
                        .unwrap_or_else(|| {
                            (0..=32)
                                .map(|k| nearest(path.point(a + (b - a) * f64::from(k) / 32.0)))
                                .fold(f64::INFINITY, f64::min)
                        });
                    if near < reach - 10.0 * tol.resolution() {
                        return Err(BlendError::TooWide(
                            name.clone(),
                            body.names().text(body.face(face).name()).to_owned(),
                            reach,
                        ));
                    }
                }
            }
        }
        let convex = sides.into[1].dot(sides.normal[0]) < 0.0;
        // Outward into air for a cut, inward into material for an addition.
        let side = if convex { 1.0 } else { -1.0 };
        let in_section = |v: Vec3| [side * v.dot(sides.into[0]), side * v.dot(w)];
        let proud = 1000.0 * tol.resolution();
        let sec = section(
            blend,
            phi,
            proud,
            in_section(sides.normal[0]),
            in_section(sides.normal[1]),
        );
        let tool = match (&curve, sides.surfaces) {
            (Curve::Line(_), [Surface::Plane(_), Surface::Plane(_)]) => {
                let start = body.vertex(edge.start()).point();
                let end = body.vertex(edge.end()).point();
                let along = (end - start)
                    .normalized()
                    .ok_or_else(|| BlendError::Unsupported(name.clone()))?;
                // The tool ends square at each end of the edge, which
                // is the blend's end only where the face the edge runs
                // into is flat and square to it. Where that face slants
                // or is round, the corner goes on past the square end or
                // stops short of it, and the tool would leave a sliver
                // unblended or cut into what lies beyond.
                for v in [edge.start(), edge.end()] {
                    if stops_short(e, v).is_some() {
                        continue;
                    }
                    for other in body.edge_ids() {
                        let o = body.edge(other);
                        if other == e || (o.start() != v && o.end() != v) {
                            continue;
                        }
                        for &c in o.coedges() {
                            let g = body.loop_(body.coedge(c).owner()).face();
                            if beside.contains(&g) {
                                continue;
                            }
                            let square = match body.surface(body.face(g).surface()) {
                                Surface::Plane(p) => p.frame().z().cross(along).norm() <= 1e-9,
                                _ => false,
                            };
                            if !square {
                                return Err(BlendError::End(
                                    name.clone(),
                                    body.names().text(body.face(g).name()).to_owned(),
                                ));
                            }
                        }
                    }
                }
                // A radius short of each corner a ball rounds.
                let start = match stops_short(e, edge.start()) {
                    Some(d) => start + along * d,
                    None => start,
                };
                let end = match stops_short(e, edge.end()) {
                    Some(d) => end - along * d,
                    None => end,
                };
                let left = (end - start).dot(along);
                if left < -tol.resolution() {
                    return Err(BlendError::Tool(format!(
                        "the fillets at the two ends of {name} overlap; use a smaller radius"
                    )));
                }
                if left <= tol.resolution() {
                    // The corners' balls meet: nothing of the edge is left.
                    continue;
                }
                let z = sides.into[0].cross(w);
                let origin = if z.dot(along) > 0.0 { start } else { end };
                let frame = Frame3::new(origin, z, sides.into[0])
                    .ok_or_else(|| BlendError::Unsupported(name.clone()))?;
                let sk = sketch_of(&tol, &sec, |p| p, false)?;
                extrude(&id, "edge", &sk, frame, start.distance(end))
                    .map_err(|e| BlendError::Tool(e.to_string()))?
            }
            (Curve::Circle(k), [a, b]) => {
                let cylinder = match (a, b) {
                    (Surface::Plane(_), Surface::Cylinder(c))
                    | (Surface::Cylinder(c), Surface::Plane(_)) => c,
                    _ => return Err(BlendError::Unsupported(name)),
                };
                let axis = cylinder.frame().z();
                let centre = k.frame().origin();
                let [x, y, _] = cylinder.frame().to_local(centre);
                if k.frame().z().cross(axis).norm() > 1e-9
                    || scalar::sqrt(x * x + y * y) > tol.resolution()
                {
                    return Err(BlendError::Unsupported(name));
                }
                if circles.iter().any(|&(c, r)| {
                    c.distance(centre) <= tol.resolution()
                        && (r - k.radius()).abs() <= tol.resolution()
                }) {
                    continue;
                }
                circles.push((centre, k.radius()));
                // The tool goes all the way round, so the edge must: the
                // edges of the body on this circle, between these two
                // kinds of face, add up to a whole turn. Where part of
                // the rim is gone, cut away or built over, a ring all
                // round would round what is not this edge.
                // Which way a flat face looks.
                let looks = |f: mogambo_topology::FaceId| {
                    let face = body.face(f);
                    match body.surface(face.surface()) {
                        Surface::Plane(p) if face.sense() == mogambo_topology::Sense::Same => {
                            Some(p.frame().z())
                        }
                        Surface::Plane(p) => Some(-p.frame().z()),
                        _ => None,
                    }
                };
                let Some(way) = beside.iter().find_map(|&f| looks(f)) else {
                    return Err(BlendError::Unsupported(name));
                };
                // An arc of the same circle that lies in a flat face
                // looking the other way is another edge: where a hole
                // comes up under a boss, its wall meets the boss's
                // underside along the rest of the circle its rim is on.
                let turn: f64 = body
                    .edge_ids()
                    .filter_map(|x| {
                        let o = body.edge(x);
                        let same_way = o.coedges().iter().any(|&c| {
                            looks(body.loop_(body.coedge(c).owner()).face())
                                .is_some_and(|n| n.dot(way) > 0.999)
                        });
                        match body.curve(o.curve()) {
                            Curve::Circle(c)
                                if same_way
                                    && c.frame().origin().distance(centre) <= tol.resolution()
                                    && (c.radius() - k.radius()).abs() <= tol.resolution()
                                    && c.frame().z().cross(axis).norm() <= 1e-9 =>
                            {
                                let [a, b] = o.interval();
                                Some((b - a).abs())
                            }
                            _ => None,
                        }
                    })
                    .sum();
                if turn < 2.0 * scalar::PI - 1e-9 {
                    return Err(BlendError::Part(name));
                }
                let p = curve.point(0.5 * (t0 + t1));
                let radial = (p - centre)
                    .normalized()
                    .ok_or_else(|| BlendError::Unsupported(name.clone()))?;
                let frame = Frame3::new(centre, radial.cross(axis), radial)
                    .ok_or_else(|| BlendError::Unsupported(name.clone()))?;
                // Section coordinates to (radius, height) about the axis.
                let to_sketch = |q: [f64; 2]| {
                    let v = (p - centre) + sides.into[0] * q[0] + w * q[1];
                    [v.dot(radial), v.dot(axis)]
                };
                let det = sides.into[0].dot(radial) * w.dot(axis)
                    - sides.into[0].dot(axis) * w.dot(radial);
                let sk = sketch_of(&tol, &sec, to_sketch, det < 0.0)?;
                revolve(&id, "edge", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0)
                    .map_err(|e| BlendError::Tool(e.to_string()))?
            }
            _ => return Err(BlendError::Unsupported(name)),
        };
        tools.push((tool, convex));
    }
    // Two blended edges with a face between them, that do not meet: each
    // blend takes a strip of the face along its edge, and the strips may
    // touch but not overlap.
    for &(e, face, _, reached) in &reaches {
        for &(other, other_face, other_reach, _) in &reaches {
            let (a, b) = (body.edge(e), body.edge(other));
            let meet = [a.start(), a.end()]
                .iter()
                .any(|v| *v == b.start() || *v == b.end());
            if other == e || other_face != face || meet {
                continue;
            }
            let curve = body.curve(b.curve());
            let nearest = curve.point(curve.closest_parameter(reached));
            if reached.distance(nearest) < other_reach - tol.resolution() {
                let text = |id: EdgeId| body.names().text(body.edge(id).name()).to_owned();
                return Err(BlendError::Overlap(
                    text(e),
                    text(other),
                    body.names().text(body.face(face).name()).to_owned(),
                ));
            }
        }
    }
    for (k, c) in corners.iter().enumerate() {
        let id = format!("{feature}.corner{}", k + 1);
        tools.push((corner_tool(&tol, &id, c, size)?, true));
    }
    let mut out = body.clone();
    for (tool, convex) in tools {
        let op = if convex {
            BooleanOp::Subtract
        } else {
            BooleanOp::Union
        };
        out = boolean(&out, &tool, op)
            .map_err(BlendError::Boolean)?
            .ok_or(BlendError::Empty)?;
    }
    Ok(out)
}
