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
//! Deliberately simple for now: where several rounded edges meet at a
//! corner, each tool is cut separately rather than blended into a corner
//! patch, and two equal fillets meeting at a corner give cylinders that
//! touch tangentially, which booleans refuse. Corner blends are the
//! upgrade, when rolling-ball surfaces exist.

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
    for (k, &e) in edges.iter().enumerate() {
        let name = body.names().text(body.edge(e).name()).to_owned();
        let id = format!("{feature}.{}", k + 1);
        let edge = body.edge(e);
        let curve = body.curve(edge.curve()).clone();
        let [t0, t1] = edge.interval();
        let sides =
            sides(body, e, 0.5 * (t0 + t1)).ok_or_else(|| BlendError::Unsupported(name.clone()))?;
        let (phi, w) = opening(sides.into, &name)?;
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
