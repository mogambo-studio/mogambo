//! Lofting between two profiles (record 0017).
//!
//! Each profile is one closed loop of lines and arcs (or a circle) on its
//! own plane, with the same number of curves as the other. The loops are
//! matched curve for curve, turned so they run the same way and started at
//! the corners nearest each other; each matched pair becomes a ruled
//! surface: straight lines join corresponding points. A ruled surface
//! between lines and arcs is exactly a NURBS surface, quadratic along the
//! profile and linear across, so the loft is exact. Its caps are the two
//! profiles' planes and its edges keep their exact lines, arcs and
//! circles.

use core::fmt;

use mogambo_geometry::{Curve, NurbsSurface, Surface, TAU, arc_weight};
use mogambo_math::{Frame3, Point3, Vec3, scalar};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, BodyBuilder, BodyKind, EdgeId, NameId, Sense, VertexId};

use crate::profile::{Segment, profiles};

/// Why a loft could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum LoftError {
    /// A profile is not one loop without holes.
    Profile(String),
    /// The profiles have different numbers of curves.
    Mismatch(usize, usize),
    /// The profiles lie on the same plane.
    Flat,
    /// The result failed its check.
    Invalid(String),
}

impl fmt::Display for LoftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile(why) => write!(f, "{why}"),
            Self::Mismatch(a, b) => write!(
                f,
                "the profiles must have as many curves each; they have {a} and {b}"
            ),
            Self::Flat => {
                f.write_str("the profiles lie on one plane, so there is nothing between them")
            }
            Self::Invalid(why) => write!(f, "the loft does not check: {why}"),
        }
    }
}

impl std::error::Error for LoftError {}

/// One curve of a loop in model space, in the direction of travel.
#[derive(Debug, Clone, Copy)]
enum Piece {
    Line {
        a: Point3,
        b: Point3,
    },
    /// Anticlockwise about `axis` from `a` by `sweep` radians (a full turn
    /// for a circle, where `a` is also the end).
    Arc {
        c: Point3,
        axis: Vec3,
        r: f64,
        a: Point3,
        sweep: f64,
    },
}

impl Piece {
    fn start(&self) -> Point3 {
        match *self {
            Self::Line { a, .. } | Self::Arc { a, .. } => a,
        }
    }

    fn end(&self) -> Point3 {
        match *self {
            Self::Line { b, .. } => b,
            Self::Arc {
                c, axis, a, sweep, ..
            } => c + rotate(a - c, axis, sweep),
        }
    }

    fn reversed(&self) -> Self {
        match *self {
            Self::Line { a, b } => Self::Line { a: b, b: a },
            Self::Arc {
                c, axis, r, sweep, ..
            } => Self::Arc {
                c,
                axis: -axis,
                r,
                a: self.end(),
                sweep,
            },
        }
    }

    /// Spans of at most a quarter turn, so the rational weights stay well
    /// away from zero.
    fn spans(&self) -> usize {
        match *self {
            Self::Line { .. } => 1,
            Self::Arc { sweep, .. } => (sweep / (TAU / 4.0) - 1e-9).ceil().max(1.0) as usize,
        }
    }

    /// The curve as quadratic NURBS control points and weights in `n`
    /// equal spans.
    fn quadratic(&self, n: usize) -> (Vec<Point3>, Vec<f64>) {
        let mut pts = Vec::with_capacity(2 * n + 1);
        let mut ws = Vec::with_capacity(2 * n + 1);
        match *self {
            Self::Line { a, b } => {
                for k in 0..=2 * n {
                    pts.push(a + (b - a) * (k as f64 / (2 * n) as f64));
                    ws.push(1.0);
                }
            }
            Self::Arc {
                c,
                axis,
                r: _,
                a,
                sweep,
            } => {
                let phi = sweep / n as f64;
                let w = arc_weight(phi);
                for k in 0..n {
                    pts.push(c + rotate(a - c, axis, phi * k as f64));
                    ws.push(1.0);
                    pts.push(c + rotate(a - c, axis, phi * (k as f64 + 0.5)) * (1.0 / w));
                    ws.push(w);
                }
                pts.push(c + rotate(a - c, axis, sweep));
                ws.push(1.0);
            }
        }
        (pts, ws)
    }

    /// The exact curve, from its start, and its parameter at the end.
    fn curve(&self, tol: &mogambo_math::Tolerance) -> Result<(Curve, f64), LoftError> {
        let bad = |e: mogambo_geometry::GeometryError| LoftError::Invalid(e.to_string());
        match *self {
            Self::Line { a, b } => Ok((Curve::line(tol, a, b - a).map_err(bad)?, a.distance(b))),
            Self::Arc {
                c,
                axis,
                r,
                a,
                sweep,
            } => {
                let frame = Frame3::new(c, axis, a - c).ok_or(LoftError::Flat)?;
                Ok((Curve::circle(tol, frame, r).map_err(bad)?, sweep))
            }
        }
    }
}

/// The analytic surface a side between `bottom` and `top` lies on: a plane
/// when they are lines with their four ends in one plane; when they are
/// arcs of one turn about a common axis, started at the same angle, a
/// cylinder if their radii are equal, otherwise a cone opening towards the
/// larger. `None` for any other pair, whose side is NURBS.
fn analytic_side(
    tol: &mogambo_math::Tolerance,
    bottom: &Piece,
    top: &Piece,
    x_axis: Vec3,
) -> Result<Option<Surface>, LoftError> {
    if let (Piece::Line { a, b }, Piece::Line { a: c, b: d }) = (*bottom, *top) {
        // Along the profile, then up: the normal points out, as the
        // ruled surface's would.
        let Some(normal) = (b - a).cross(c - a).normalized() else {
            return Ok(None);
        };
        let res = tol.resolution();
        if (d - a).dot(normal).abs() > res {
            return Ok(None);
        }
        let frame = Frame3::new(a, normal, b - a).ok_or(LoftError::Flat)?;
        let plane = Surface::plane(tol, frame).map_err(|e| LoftError::Invalid(e.to_string()))?;
        return Ok(Some(plane));
    }
    let (
        Piece::Arc {
            c: cb,
            axis: ab,
            r: rb,
            a: sb,
            sweep: wb,
        },
        Piece::Arc {
            c: ct,
            axis: at,
            r: rt,
            a: st,
            sweep: wt,
        },
    ) = (*bottom, *top)
    else {
        return Ok(None);
    };
    let res = tol.resolution();
    let rise = ct - cb;
    let h = rise.dot(ab);
    let same_axis = ab.dot(at) >= 1.0 - mogambo_math::Tolerance::ANGULAR
        && h > res
        && (rise - ab * h).norm() <= res;
    // The same sweep from the same angle, so each ruling joins points at
    // equal angles and lies on the surface.
    let (db, dt) = ((sb - cb) * (1.0 / rb), (st - ct) * (1.0 / rt));
    let aligned = (db - dt).norm() * rb.max(rt) <= res && (wb - wt).abs() * rb.max(rt) <= res;
    if !(same_axis && aligned) {
        return Ok(None);
    }
    let bad = |e: mogambo_geometry::GeometryError| LoftError::Invalid(e.to_string());
    if (rt - rb).abs() <= res {
        let frame = Frame3::new(cb, ab, x_axis).ok_or(LoftError::Flat)?;
        return Surface::cylinder(tol, frame, rb).map(Some).map_err(bad);
    }
    // Placed at the narrower end, with its axis towards the wider.
    let (origin, axis, r) = if rb < rt { (cb, ab, rb) } else { (ct, -ab, rt) };
    let half = scalar::atan2((rt - rb).abs(), h);
    let frame = Frame3::new(origin, axis, x_axis).ok_or(LoftError::Flat)?;
    match Surface::cone(tol, frame, r, half) {
        Ok(s) => Ok(Some(s)),
        // Too nearly a cylinder or a disc for a cone: leave it to NURBS.
        Err(mogambo_geometry::GeometryError::ConeAngleOutOfRange(_)) => Ok(None),
        Err(e) => Err(bad(e)),
    }
}

/// `v` turned about unit `axis` by `angle` radians (Rodrigues).
fn rotate(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let (s, c) = scalar::sin_cos(angle);
    v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
}

/// A sketch's one loop in model space, the sketch curve of each piece,
/// and the circle's id when the loop is one whole circle.
#[allow(clippy::type_complexity)]
fn loop_of(
    sketch: &Sketch,
    plane: Frame3,
) -> Result<(Vec<Piece>, Vec<String>, Option<String>), LoftError> {
    let ps = profiles(sketch).map_err(|e| LoftError::Profile(e.to_string()))?;
    let [p] = &ps[..] else {
        return Err(LoftError::Profile(String::from(
            "a loft profile must be one region",
        )));
    };
    if !p.holes.is_empty() {
        return Err(LoftError::Profile(String::from(
            "a loft profile cannot have holes yet",
        )));
    }
    let at = |q: [f64; 2]| plane.to_world(q[0], q[1], 0.0);
    let mut out = Vec::new();
    let mut ids = Vec::new();
    let whole = match &p.outer.segments[..] {
        [Segment::Circle { id, .. }] => Some(id.clone()),
        _ => None,
    };
    for s in &p.outer.segments {
        match s {
            Segment::Line { id, from, to, .. } => {
                out.push(Piece::Line {
                    a: at(*from),
                    b: at(*to),
                });
                ids.push(id.clone());
            }
            Segment::Arc {
                id,
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let axis = if *ccw { plane.z() } else { -plane.z() };
                let (c, a, b) = (at(*center), at(*from), at(*to));
                let (u, v) = (a - c, b - c);
                let mut sweep = scalar::atan2(u.cross(v).dot(axis), u.dot(v));
                if sweep <= 0.0 {
                    sweep += TAU;
                }
                out.push(Piece::Arc {
                    c,
                    axis,
                    r: *radius,
                    a,
                    sweep,
                });
                ids.push(id.clone());
            }
            Segment::Circle {
                id,
                center,
                radius,
                ccw,
            } => {
                // Two halves, so that no side face meets itself along a
                // seam, which its parameters could not tell apart.
                let axis = if *ccw { plane.z() } else { -plane.z() };
                let c = at(*center);
                for (k, start) in [plane.x(), -plane.x()].into_iter().enumerate() {
                    out.push(Piece::Arc {
                        c,
                        axis,
                        r: *radius,
                        a: c + start * *radius,
                        sweep: TAU / 2.0,
                    });
                    ids.push(format!("{id}.{}", k + 1));
                }
            }
        }
    }
    Ok((out, ids, whole))
}

/// The loop's turning about `n`: positive if anticlockwise.
fn turning(pieces: &[Piece], n: Vec3) -> f64 {
    let o = pieces[0].start();
    let mut sum = Vec3::ZERO;
    for p in pieces {
        // The arcs' bulges count too, through their middle points.
        let pts: Vec<Point3> = match *p {
            Piece::Line { a, b } => vec![a, b],
            Piece::Arc {
                c, axis, a, sweep, ..
            } => (0..=8)
                .map(|k| c + rotate(a - c, axis, sweep * k as f64 / 8.0))
                .collect(),
        };
        for w in pts.windows(2) {
            sum = sum + (w[0] - o).cross(w[1] - o);
        }
    }
    sum.dot(n)
}

/// Lofts from the profile in `from` to the one in `to`, each a sketch with
/// its identifier and plane. Faces are named after the curves of `from`.
pub fn loft(
    feature: &str,
    from: (&str, &Sketch, Frame3),
    to: (&str, &Sketch, Frame3),
) -> Result<Body, LoftError> {
    let tol = *from.1.tolerance();
    let (mut bottom, ids, whole_bottom) = loop_of(from.1, from.2)?;
    let (mut top, _, whole_top) = loop_of(to.1, to.2)?;
    if bottom.len() != top.len() {
        return Err(LoftError::Mismatch(bottom.len(), top.len()));
    }
    let mut n = bottom.len();
    let centre = |l: &[Piece]| {
        let s = l.iter().fold(Vec3::ZERO, |s, p| s + p.start().to_vec());
        s * (1.0 / l.len() as f64)
    };
    let rise = centre(&top) - centre(&bottom);
    let up = from.2.z() * rise.dot(from.2.z()).signum();
    if rise.dot(from.2.z()).abs() <= tol.resolution() {
        return Err(LoftError::Flat);
    }
    // Both loops anticlockwise about the direction of lofting.
    let orient = |l: &mut Vec<Piece>| {
        if turning(l, up) < 0.0 {
            *l = l.iter().rev().map(Piece::reversed).collect();
        }
    };
    let flipped_bottom = turning(&bottom, up) < 0.0;
    orient(&mut bottom);
    orient(&mut top);
    let mut ids: Vec<String> = if flipped_bottom {
        ids.into_iter().rev().collect()
    } else {
        ids
    };
    // Two whole circles about one axis: one side face, a cylinder or a
    // cone, closed along a seam as an extruded circle is. Where a circle
    // starts means nothing, so the top starts where the bottom does.
    if let (Some(id), Some(_)) = (&whole_bottom, &whole_top)
        && let (Piece::Arc { c, axis, r, a, .. }, Piece::Arc { c: ct, r: rt, .. }) =
            (bottom[0], top[0])
    {
        let start = (a - c) * (1.0 / r);
        let wb = Piece::Arc {
            c,
            axis,
            r,
            a,
            sweep: TAU,
        };
        let wt = Piece::Arc {
            c: ct,
            axis,
            r: rt,
            a: ct + start * rt,
            sweep: TAU,
        };
        if analytic_side(&tol, &wb, &wt, start)?.is_some() {
            bottom = vec![wb];
            top = vec![wt];
            ids = vec![id.clone()];
            n = 1;
        }
    }
    // Start the top where it lies nearest the bottom, corner for corner.
    let shift = (0..n)
        .min_by(|&a, &b| {
            let cost = |s: usize| {
                (0..n)
                    .map(|k| bottom[k].start().distance(top[(k + s) % n].start()))
                    .sum::<f64>()
            };
            cost(a).total_cmp(&cost(b))
        })
        .unwrap_or(0);
    top.rotate_left(shift);

    let mut b = BodyBuilder::new(BodyKind::Solid, tol);
    let name_err = |e: mogambo_topology::NameError| LoftError::Invalid(e.to_string());
    let cap_start = b
        .names()
        .generated(feature, "cap.start", &[])
        .map_err(name_err)?;
    let cap_end = b
        .names()
        .generated(feature, "cap.end", &[])
        .map_err(name_err)?;
    let mut sides: Vec<NameId> = Vec::with_capacity(n);
    for id in &ids {
        let source = b.names().generated(from.0, id, &[]).map_err(name_err)?;
        sides.push(
            b.names()
                .generated(feature, "side", &[source])
                .map_err(name_err)?,
        );
    }
    // Corners: the start of each piece, at the bottom and at the top.
    let mut vb: Vec<VertexId> = Vec::with_capacity(n);
    let mut vt: Vec<VertexId> = Vec::with_capacity(n);
    for k in 0..n {
        let before = sides[(k + n - 1) % n];
        let names_b = if n > 1 {
            vec![before, sides[k], cap_start]
        } else {
            vec![sides[k], cap_start]
        };
        let names_t = if n > 1 {
            vec![before, sides[k], cap_end]
        } else {
            vec![sides[k], cap_end]
        };
        let nb = b.names().vertex(&names_b).map_err(name_err)?;
        let nt = b.names().vertex(&names_t).map_err(name_err)?;
        vb.push(b.add_vertex(bottom[k].start(), nb));
        vt.push(b.add_vertex(top[k].start(), nt));
    }
    // Edges along the profiles, and the rulings joining corners.
    let mut eb: Vec<EdgeId> = Vec::with_capacity(n);
    let mut et: Vec<EdgeId> = Vec::with_capacity(n);
    let mut er: Vec<EdgeId> = Vec::with_capacity(n);
    for k in 0..n {
        let next = (k + 1) % n;
        for (pieces, vs, cap, out) in [
            (&bottom, &vb, cap_start, &mut eb),
            (&top, &vt, cap_end, &mut et),
        ] {
            let (curve, end) = pieces[k].curve(&tol)?;
            let cid = b.add_curve(curve);
            let name = b.names().edge(cap, sides[k]).map_err(name_err)?;
            out.push(b.add_edge(cid, [0.0, end], vs[k], vs[next], name));
        }
        let (a, c) = (bottom[k].start(), top[k].start());
        let line = Curve::line(&tol, a, c - a).map_err(|e| LoftError::Invalid(e.to_string()))?;
        let cid = b.add_curve(line);
        let name = if n > 1 {
            b.names()
                .edge(sides[(k + n - 1) % n], sides[k])
                .map_err(name_err)?
        } else {
            let source = b
                .names()
                .generated(from.0, &ids[0], &[])
                .map_err(name_err)?;
            b.names()
                .generated(feature, "seam", &[source])
                .map_err(name_err)?
        };
        er.push(b.add_edge(cid, [0.0, a.distance(c)], vb[k], vt[k], name));
    }
    // Side faces: ruled between matched pieces, along the profile in u
    // and from bottom to top in v, so u × v points out.
    let mut faces = Vec::with_capacity(n + 2);
    for k in 0..n {
        let x_axis = match bottom[k] {
            Piece::Arc { c, a, .. } => a - c,
            Piece::Line { a, b: end } => end - a,
        };
        if let Some(surface) = analytic_side(&tol, &bottom[k], &top[k], x_axis)? {
            let sid = b.add_surface(surface);
            let face = b.add_face(sid, Sense::Same, sides[k]);
            let next = (k + 1) % n;
            b.add_loop(
                face,
                &[
                    (eb[k], Sense::Same),
                    (er[next], Sense::Same),
                    (et[k], Sense::Reversed),
                    (er[k], Sense::Reversed),
                ],
            );
            faces.push(face);
            continue;
        }
        let spans = bottom[k].spans().max(top[k].spans());
        let (pb, wb) = bottom[k].quadratic(spans);
        let (pt, wt) = top[k].quadratic(spans);
        let mut knots = vec![0.0; 3];
        for s in 1..spans {
            let x = s as f64 / spans as f64;
            knots.extend([x, x]);
        }
        knots.extend([1.0; 3]);
        let mut points = Vec::with_capacity(2 * pb.len());
        let mut weights = Vec::with_capacity(2 * pb.len());
        for i in 0..pb.len() {
            points.extend([pb[i], pt[i]]);
            weights.extend([wb[i], wt[i]]);
        }
        let surface = NurbsSurface::new(
            &tol,
            2,
            1,
            knots,
            vec![0.0, 0.0, 1.0, 1.0],
            pb.len(),
            2,
            points,
            weights,
        )
        .map_err(|e| LoftError::Invalid(e.to_string()))?;
        let sid = b.add_surface(Surface::nurbs(surface));
        let face = b.add_face(sid, Sense::Same, sides[k]);
        let next = (k + 1) % n;
        b.add_loop(
            face,
            &[
                (eb[k], Sense::Same),
                (er[next], Sense::Same),
                (et[k], Sense::Reversed),
                (er[k], Sense::Reversed),
            ],
        );
        faces.push(face);
    }
    // Caps, each facing away from the other.
    for (plane, cap, edges, outward) in [(from.2, cap_start, &eb, -up), (to.2, cap_end, &et, up)] {
        let sid = b.add_surface(
            Surface::plane(&tol, plane).map_err(|e| LoftError::Invalid(e.to_string()))?,
        );
        let sense = if plane.z().dot(outward) > 0.0 {
            Sense::Same
        } else {
            Sense::Reversed
        };
        let face = b.add_face(sid, sense, cap);
        // Seen from outside a loop runs anticlockwise: the top's way along
        // the profile, the bottom's against it.
        let uses: Vec<(EdgeId, Sense)> = if outward.dot(up) > 0.0 {
            edges.iter().map(|&e| (e, Sense::Same)).collect()
        } else {
            edges.iter().rev().map(|&e| (e, Sense::Reversed)).collect()
        };
        b.add_loop(face, &uses);
        faces.push(face);
    }
    // Where two pieces meet twice, as two half circles do, their rulings
    // and corners are told apart by the order of the pieces (record 0007).
    let keyed_edges: Vec<(EdgeId, String)> = er
        .iter()
        .enumerate()
        .map(|(k, &e)| (e, format!("{k:04}")))
        .collect();
    let keyed_vertices: Vec<(VertexId, String)> = vb
        .iter()
        .chain(&vt)
        .enumerate()
        .map(|(k, &v)| (v, format!("{:04}", k % n)))
        .collect();
    b.give_ordinals(&keyed_edges, &keyed_vertices)
        .map_err(name_err)?;
    let shell = b.add_shell(&faces);
    b.add_lump(&[shell]);
    b.finish().map_err(|problems| {
        let first: Vec<String> = problems.iter().take(3).map(|p| p.to_string()).collect();
        LoftError::Invalid(first.join("; "))
    })
}
