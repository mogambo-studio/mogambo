//! Lofting between two profiles (record 0017).
//!
//! Each profile is one closed loop of lines and arcs (or a circle) on its
//! own plane, with the same number of curves as the other. The loops are
//! matched curve for curve, turned so they run the same way and started at
//! the corners nearest each other; each matched pair becomes a ruled
//! surface: straight lines join corresponding points. A ruled surface
//! between lines and arcs is exactly a NURBS surface, quadratic along the
//! profile and linear across, so the loft is exact; where a spline is one
//! of the pair it is cubic along the profile, and as exact. Its caps are the two
//! profiles' planes and its edges keep their exact lines, arcs and
//! circles.

use core::fmt;

use mogambo_geometry::{Curve, NurbsCurve, NurbsSurface, Surface, TAU, arc_weight};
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
#[derive(Debug, Clone)]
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
    /// Part of an ellipse: the points `c + u cos t + v sin t` for `t` from
    /// `from` on by `sweep` radians, `u` its larger radius and `v`, square
    /// to it, its smaller.
    Ellipse {
        c: Point3,
        u: Vec3,
        v: Vec3,
        from: f64,
        sweep: f64,
    },
    /// A smooth curve as cubic Bézier pieces end to end.
    Spline {
        pieces: Vec<[Point3; 4]>,
    },
}

/// The point of a cubic Bézier piece where its three blossom arguments
/// are `u`: its point at `t` when all three are `t`, and with two values
/// the shaping points of the stretch between them.
fn blossom(b: &[Point3; 4], u: [f64; 3]) -> Point3 {
    let mix = |p: Point3, q: Point3, t: f64| p + (q - p) * t;
    let a = [
        mix(b[0], b[1], u[0]),
        mix(b[1], b[2], u[0]),
        mix(b[2], b[3], u[0]),
    ];
    mix(mix(a[0], a[1], u[1]), mix(a[1], a[2], u[1]), u[2])
}

/// The point of an ellipse at an angle.
fn on_ellipse(c: Point3, u: Vec3, v: Vec3, t: f64) -> Point3 {
    let (sin, cos) = scalar::sin_cos(t);
    c + u * cos + v * sin
}

impl Piece {
    fn start(&self) -> Point3 {
        match *self {
            Self::Line { a, .. } | Self::Arc { a, .. } => a,
            Self::Ellipse { c, u, v, from, .. } => on_ellipse(c, u, v, from),
            Self::Spline { ref pieces } => pieces[0][0],
        }
    }

    fn end(&self) -> Point3 {
        match *self {
            Self::Line { b, .. } => b,
            Self::Arc {
                c, axis, a, sweep, ..
            } => c + rotate(a - c, axis, sweep),
            Self::Ellipse {
                c,
                u,
                v,
                from,
                sweep,
            } => on_ellipse(c, u, v, from + sweep),
            Self::Spline { ref pieces } => pieces[pieces.len() - 1][3],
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
            // Turned over, it runs back from where it ended.
            Self::Ellipse {
                c,
                u,
                v,
                from,
                sweep,
            } => Self::Ellipse {
                c,
                u,
                v: -v,
                from: -(from + sweep),
                sweep,
            },
            Self::Spline { ref pieces } => Self::Spline {
                pieces: pieces
                    .iter()
                    .rev()
                    .map(|b| [b[3], b[2], b[1], b[0]])
                    .collect(),
            },
        }
    }

    /// Spans of at most a quarter turn, so the rational weights stay well
    /// away from zero; a spline's are its pieces.
    fn spans(&self) -> usize {
        match *self {
            Self::Line { .. } => 1,
            Self::Arc { sweep, .. } | Self::Ellipse { sweep, .. } => {
                (sweep / (TAU / 4.0) - 1e-9).ceil().max(1.0) as usize
            }
            Self::Spline { ref pieces } => pieces.len(),
        }
    }

    /// The degree the curve is exact at: lines, arcs and ellipses are
    /// quadratic, a spline cubic.
    fn degree(&self) -> usize {
        match self {
            Self::Spline { .. } => 3,
            _ => 2,
        }
    }

    /// The curve as NURBS control points and weights of `degree`, in `n`
    /// spans, each a Bézier piece: `n` is at least [`Piece::spans`] and
    /// `degree` at least [`Piece::degree`], and no more than three.
    fn control(&self, n: usize, degree: usize) -> (Vec<Point3>, Vec<f64>) {
        if let Self::Spline { pieces } = self {
            // More spans than pieces: the first pieces are cut in equal
            // parts, which leaves the curve as it is.
            let m = pieces.len();
            let mut pts = vec![pieces[0][0]];
            for (i, piece) in pieces.iter().enumerate() {
                let parts = n / m + usize::from(i < n % m);
                if parts == 1 {
                    pts.extend([piece[1], piece[2], piece[3]]);
                    continue;
                }
                for j in 0..parts {
                    let (t0, t1) = (j as f64 / parts as f64, (j + 1) as f64 / parts as f64);
                    pts.push(blossom(piece, [t0, t0, t1]));
                    pts.push(blossom(piece, [t0, t1, t1]));
                    pts.push(if j + 1 == parts {
                        piece[3]
                    } else {
                        blossom(piece, [t1, t1, t1])
                    });
                }
            }
            let ws = vec![1.0; pts.len()];
            return (pts, ws);
        }
        let (pts, ws) = self.quadratic(n);
        if degree == 2 {
            return (pts, ws);
        }
        // Raised a degree, span by span, on the weighted points: the same
        // curve, with two shaping points to a span in place of one.
        let h = |k: usize| (pts[k].to_vec() * ws[k], ws[k]);
        let unweighted = |(p, w): (Vec3, f64)| (Point3::new(p.x / w, p.y / w, p.z / w), w);
        let mut out = vec![pts[0]];
        let mut weights = vec![ws[0]];
        for span in 0..n {
            let (h0, h1, h2) = (h(2 * span), h(2 * span + 1), h(2 * span + 2));
            let first = ((h0.0 + h1.0 * 2.0) * (1.0 / 3.0), (h0.1 + 2.0 * h1.1) / 3.0);
            let second = ((h1.0 * 2.0 + h2.0) * (1.0 / 3.0), (2.0 * h1.1 + h2.1) / 3.0);
            for (p, w) in [unweighted(first), unweighted(second)] {
                out.push(p);
                weights.push(w);
            }
            out.push(pts[2 * span + 2]);
            weights.push(ws[2 * span + 2]);
        }
        (out, weights)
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
            // A circle stretched, so with a circle's weights: its points
            // and the corners between them are stretched with it.
            Self::Ellipse {
                c,
                u,
                v,
                from,
                sweep,
            } => {
                let phi = sweep / n as f64;
                let w = arc_weight(phi);
                for k in 0..n {
                    let t = from + phi * k as f64;
                    pts.push(on_ellipse(c, u, v, t));
                    ws.push(1.0);
                    let (sin, cos) = scalar::sin_cos(t + phi / 2.0);
                    pts.push(c + (u * cos + v * sin) * (1.0 / w));
                    ws.push(w);
                }
                pts.push(on_ellipse(c, u, v, from + sweep));
                ws.push(1.0);
            }
            Self::Spline { .. } => unreachable!("a spline is cubic: see `control`"),
        }
        (pts, ws)
    }

    /// The exact curve, and its parameters at the start and the end.
    fn curve(&self, tol: &mogambo_math::Tolerance) -> Result<(Curve, [f64; 2]), LoftError> {
        let bad = |e: mogambo_geometry::GeometryError| LoftError::Invalid(e.to_string());
        match *self {
            Self::Line { a, b } => Ok((
                Curve::line(tol, a, b - a).map_err(bad)?,
                [0.0, a.distance(b)],
            )),
            Self::Spline { ref pieces } => {
                let n = pieces.len();
                let (points, weights) = self.control(n, 3);
                let curve =
                    NurbsCurve::new(tol, 3, profile_knots(n, 3), points, weights).map_err(bad)?;
                Ok((Curve::Nurbs(std::sync::Arc::new(curve)), [0.0, 1.0]))
            }
            Self::Ellipse {
                c,
                u,
                v,
                from,
                sweep,
            } => {
                let frame = Frame3::new(c, u.cross(v), u).ok_or(LoftError::Flat)?;
                Ok((
                    Curve::ellipse(tol, frame, u.norm(), v.norm()).map_err(bad)?,
                    [from, from + sweep],
                ))
            }
            Self::Arc {
                c,
                axis,
                r,
                a,
                sweep,
            } => {
                let frame = Frame3::new(c, axis, a - c).ok_or(LoftError::Flat)?;
                Ok((Curve::circle(tol, frame, r).map_err(bad)?, [0.0, sweep]))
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
    if let (&Piece::Line { a, b }, &Piece::Line { a: c, b: d }) = (bottom, top) {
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
        &Piece::Arc {
            c: cb,
            axis: ab,
            r: rb,
            a: sb,
            sweep: wb,
        },
        &Piece::Arc {
            c: ct,
            axis: at,
            r: rt,
            a: st,
            sweep: wt,
        },
    ) = (bottom, top)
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

/// The knots of a curve of `degree` along a profile piece in `spans` equal
/// spans, each knot inside repeated `degree` times, so the spans are
/// Bézier pieces joined as their control points join them.
pub(crate) fn profile_knots(spans: usize, degree: usize) -> Vec<f64> {
    let mut knots = vec![0.0; degree + 1];
    for s in 1..spans {
        knots.extend(vec![s as f64 / spans as f64; degree]);
    }
    knots.extend(vec![1.0; degree + 1]);
    knots
}

/// The B-spline basis functions of `degree` on `knots` at `t`, the first
/// `count` of them (Cox and de Boor).
fn basis_row(knots: &[f64], degree: usize, count: usize, t: f64) -> Vec<f64> {
    let m = knots.len();
    let mut b: Vec<f64> = (0..m - 1)
        .map(|i| f64::from(u8::from(knots[i] <= t && t < knots[i + 1])))
        .collect();
    if t >= knots[m - 1]
        && let Some(i) = (0..m - 1).rev().find(|&i| knots[i] < knots[i + 1])
    {
        b[i] = 1.0;
    }
    for d in 1..=degree {
        for i in 0..m - 1 - d {
            let left = if knots[i + d] > knots[i] {
                (t - knots[i]) / (knots[i + d] - knots[i]) * b[i]
            } else {
                0.0
            };
            let right = if knots[i + d + 1] > knots[i + 1] {
                (knots[i + d + 1] - t) / (knots[i + d + 1] - knots[i + 1]) * b[i + 1]
            } else {
                0.0
            };
            b[i] = left + right;
        }
    }
    b.truncate(count);
    b
}

/// Solves `a x = rhs` for four right-hand sides at once, by elimination
/// with partial pivoting.
fn solve4(mut a: Vec<Vec<f64>>, mut rhs: Vec<[f64; 4]>) -> Option<Vec<[f64; 4]>> {
    let n = a.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-14 {
            return None;
        }
        a.swap(c, p);
        rhs.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            for k in c..n {
                a[r][k] -= f * a[c][k];
            }
            for k in 0..4 {
                rhs[r][k] -= f * rhs[c][k];
            }
        }
    }
    let mut x = vec![[0.0; 4]; n];
    for r in (0..n).rev() {
        for k in 0..4 {
            let mut v = rhs[r][k];
            for j in r + 1..n {
                v -= a[r][j] * x[j][k];
            }
            x[r][k] = v / a[r][r];
        }
    }
    Some(x)
}

/// Homogeneous control points `[x·w, y·w, z·w, w]`: for each section, for
/// each piece, the piece in its common number of spans and degree.
type Rows = Vec<Vec<Vec<[f64; 4]>>>;

/// The common number of spans of each piece across the loops, and the
/// common degree: the most any loop needs.
fn common_spans(loops: &[&[Piece]]) -> Vec<(usize, usize)> {
    (0..loops[0].len())
        .map(|k| {
            (
                loops.iter().map(|l| l[k].spans()).max().unwrap_or(1),
                loops.iter().map(|l| l[k].degree()).max().unwrap_or(2),
            )
        })
        .collect()
}

/// Each loop's pieces as homogeneous control points, in the spans and
/// degree given for each piece.
fn rows(loops: &[&[Piece]], spans: &[(usize, usize)]) -> Rows {
    loops
        .iter()
        .map(|l| {
            l.iter()
                .zip(spans)
                .map(|(piece, &(n, degree))| {
                    let (p, w) = piece.control(n, degree);
                    p.iter()
                        .zip(&w)
                        .map(|(p, &w)| [p.x * w, p.y * w, p.z * w, w])
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// B-splines along the loft through rows of control points: the degree,
/// the knots, and for each piece and control point its B-spline's
/// control points, one per station.
struct Fit {
    degree: usize,
    knots: Vec<f64>,
    control: Vec<Vec<Vec<[f64; 4]>>>,
}

/// Interpolates `rows` at `stations`, which rise from 0 to 1, with
/// B-splines of up to the third degree on knots averaged from the
/// stations (Piegl and Tiller, 9.8).
fn fit(stations: &[f64], rows: &Rows) -> Result<Fit, LoftError> {
    let count = stations.len();
    let degree = (count - 1).min(3);
    let mut knots = vec![0.0; degree + 1];
    for j in 1..count - degree {
        knots.push(stations[j..j + degree].iter().sum::<f64>() / degree as f64);
    }
    knots.extend(vec![1.0; degree + 1]);
    let matrix: Vec<Vec<f64>> = stations
        .iter()
        .map(|&v| basis_row(&knots, degree, count, v))
        .collect();
    let mut control = Vec::with_capacity(rows[0].len());
    for k in 0..rows[0].len() {
        let mut piece = Vec::with_capacity(rows[0][k].len());
        for i in 0..rows[0][k].len() {
            let column: Vec<[f64; 4]> = rows.iter().map(|r| r[k][i]).collect();
            piece.push(solve4(matrix.clone(), column).ok_or_else(|| {
                LoftError::Invalid(String::from("the sections cannot be interpolated"))
            })?);
        }
        control.push(piece);
    }
    Ok(Fit {
        degree,
        knots,
        control,
    })
}

impl Fit {
    /// The rows the fit passes through at `v`.
    fn at(&self, v: f64) -> Vec<Vec<[f64; 4]>> {
        let count = self.control[0][0].len();
        let b = basis_row(&self.knots, self.degree, count, v);
        self.control
            .iter()
            .map(|piece| {
                piece
                    .iter()
                    .map(|column| {
                        let mut h = [0.0; 4];
                        for (c, &bj) in column.iter().zip(&b) {
                            for t in 0..4 {
                                h[t] += bj * c[t];
                            }
                        }
                        h
                    })
                    .collect()
            })
            .collect()
    }

    /// Each side's surface, quadratic or cubic along the profile, and the
    /// curve its first edge along the loft follows.
    fn sides(
        &self,
        tol: &mogambo_math::Tolerance,
        spans: &[(usize, usize)],
    ) -> Result<Vec<(NurbsSurface, Curve)>, LoftError> {
        let bad = |e: mogambo_geometry::GeometryError| LoftError::Invalid(e.to_string());
        let count = self.control[0][0].len();
        let mut out = Vec::with_capacity(self.control.len());
        for (piece, &(n, across)) in self.control.iter().zip(spans) {
            let along = piece.len();
            let mut points = Vec::with_capacity(along * count);
            let mut weights = Vec::with_capacity(along * count);
            for column in piece {
                for h in column {
                    if h[3].is_nan() || h[3] <= 0.0 {
                        return Err(LoftError::Invalid(String::from(
                            "the sections turn too differently to loft smoothly",
                        )));
                    }
                    points.push(Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3]));
                    weights.push(h[3]);
                }
            }
            let edge = NurbsCurve::new(
                tol,
                self.degree,
                self.knots.clone(),
                points[..count].to_vec(),
                weights[..count].to_vec(),
            )
            .map_err(bad)?;
            let surface = NurbsSurface::new(
                tol,
                across,
                self.degree,
                profile_knots(n, across),
                self.knots.clone(),
                along,
                count,
                points,
                weights,
            )
            .map_err(bad)?;
            out.push((surface, Curve::Nurbs(std::sync::Arc::new(edge))));
        }
        Ok(out)
    }
}

/// Each side through every loop, in order, at stations spaced by the
/// distances between the loops' centres; see [`Fit::sides`].
fn smooth_sides(
    tol: &mogambo_math::Tolerance,
    loops: &[&[Piece]],
) -> Result<Vec<(NurbsSurface, Curve)>, LoftError> {
    let centre = |l: &[Piece]| {
        let s = l.iter().fold(Vec3::ZERO, |s, p| s + p.start().to_vec());
        s * (1.0 / l.len() as f64)
    };
    let mut stations = vec![0.0];
    for w in loops.windows(2) {
        let d = (centre(w[1]) - centre(w[0])).norm();
        stations.push(stations[stations.len() - 1] + d);
    }
    let total = stations[stations.len() - 1];
    if total <= tol.resolution() {
        return Err(LoftError::Flat);
    }
    for v in &mut stations {
        *v /= total;
    }
    let spans = common_spans(loops);
    fit(&stations, &rows(loops, &spans))?.sides(tol, &spans)
}

/// A guide curve: lines and arcs end to end, walked by length.
struct Guide {
    pieces: Vec<Piece>,
    lengths: Vec<f64>,
    total: f64,
}

impl Piece {
    fn length(&self) -> f64 {
        match *self {
            Self::Line { a, b } => a.distance(b),
            Self::Arc { r, sweep, .. } => r * sweep,
            // No guide is an ellipse or a spline; were one, its length is
            // summed along chords, neither's having a closed form.
            Self::Ellipse { .. } | Self::Spline { .. } => (0..256)
                .map(|k| {
                    self.along(k as f64 / 256.0)
                        .distance(self.along((k + 1) as f64 / 256.0))
                })
                .sum(),
        }
    }

    /// The point a fraction `f` of the way along.
    fn along(&self, f: f64) -> Point3 {
        match *self {
            Self::Line { a, b } => a + (b - a) * f,
            Self::Arc {
                c, axis, a, sweep, ..
            } => c + rotate(a - c, axis, sweep * f),
            Self::Ellipse {
                c,
                u,
                v,
                from,
                sweep,
            } => on_ellipse(c, u, v, from + sweep * f),
            Self::Spline { ref pieces } => {
                let m = pieces.len();
                let x = f.clamp(0.0, 1.0) * m as f64;
                let i = (x as usize).min(m - 1);
                let t = x - i as f64;
                blossom(&pieces[i], [t, t, t])
            }
        }
    }
}

impl Guide {
    /// The one chain of lines and arcs in a sketch, in model space.
    fn of(sketch: &Sketch, plane: Frame3) -> Result<Self, LoftError> {
        let at = |id: &str| -> Result<Point3, LoftError> {
            let [x, y] = sketch
                .point(id)
                .ok_or_else(|| LoftError::Profile(format!("the guide has no point {id}")))?;
            Ok(plane.to_world(x, y, 0.0))
        };
        let mut loose = Vec::new();
        for (id, e) in sketch.entities() {
            match e {
                mogambo_sketch::Entity::Line { start, end } => loose.push(Piece::Line {
                    a: at(start)?,
                    b: at(end)?,
                }),
                mogambo_sketch::Entity::Arc {
                    center, start, end, ..
                } => {
                    let (c, a, b) = (at(center)?, at(start)?, at(end)?);
                    let (u, v) = (a - c, b - c);
                    let axis = plane.z();
                    let mut sweep = scalar::atan2(u.cross(v).dot(axis), u.dot(v));
                    if sweep <= 0.0 {
                        sweep += TAU;
                    }
                    loose.push(Piece::Arc {
                        c,
                        axis,
                        r: u.norm(),
                        a,
                        sweep,
                    });
                }
                mogambo_sketch::Entity::Circle { .. } => {
                    return Err(LoftError::Profile(format!(
                        "a guide is an open chain of lines and arcs; {id} is a circle"
                    )));
                }
                _ => {}
            }
        }
        if loose.is_empty() {
            return Err(LoftError::Profile(String::from("a guide needs a curve")));
        }
        // Chain from an end that nothing else meets.
        let close = |p: Point3, q: Point3| p.distance(q) <= 1e-9 * (1.0 + p.to_vec().norm());
        let free = |p: Point3, me: usize, all: &[Piece]| {
            !all.iter()
                .enumerate()
                .any(|(k, o)| k != me && (close(o.start(), p) || close(o.end(), p)))
        };
        let first = (0..loose.len())
            .find_map(|k| {
                if free(loose[k].start(), k, &loose) {
                    Some(loose[k].clone())
                } else if free(loose[k].end(), k, &loose) {
                    Some(loose[k].reversed())
                } else {
                    None
                }
            })
            .ok_or_else(|| LoftError::Profile(String::from("a guide must be open, not a loop")))?;
        let mut used = vec![false; loose.len()];
        let start_index = (0..loose.len())
            .find(|&k| {
                close(loose[k].start(), first.start()) || close(loose[k].end(), first.start())
            })
            .expect("the first piece");
        used[start_index] = true;
        let mut pieces = vec![first];
        loop {
            let end = pieces[pieces.len() - 1].end();
            let Some(k) = (0..loose.len()).find(|&k| {
                !used[k] && (close(loose[k].start(), end) || close(loose[k].end(), end))
            }) else {
                break;
            };
            used[k] = true;
            pieces.push(if close(loose[k].start(), end) {
                loose[k].clone()
            } else {
                loose[k].reversed()
            });
        }
        if used.iter().any(|u| !u) {
            return Err(LoftError::Profile(String::from(
                "a guide must be one chain of curves, end to end",
            )));
        }
        let lengths: Vec<f64> = pieces.iter().map(Piece::length).collect();
        let total = lengths.iter().sum();
        Ok(Self {
            pieces,
            lengths,
            total,
        })
    }

    fn reversed(&self) -> Self {
        Self {
            pieces: self.pieces.iter().rev().map(Piece::reversed).collect(),
            lengths: self.lengths.iter().rev().copied().collect(),
            total: self.total,
        }
    }

    /// The point a fraction `s` of its length along.
    fn at(&self, s: f64) -> Point3 {
        let mut left = s.clamp(0.0, 1.0) * self.total;
        for (p, &l) in self.pieces.iter().zip(&self.lengths) {
            if left <= l || l == 0.0 {
                return p.along(if l > 0.0 { left / l } else { 0.0 });
            }
            left -= l;
        }
        self.pieces[self.pieces.len() - 1].end()
    }

    /// The fraction along it of the point nearest `p`, and the distance.
    fn nearest(&self, p: Point3) -> (f64, f64) {
        let n = 64 * self.pieces.len();
        let d = |s: f64| self.at(s).distance(p);
        let k = (0..=n)
            .min_by(|&a, &b| d(a as f64 / n as f64).total_cmp(&d(b as f64 / n as f64)))
            .unwrap_or(0);
        let (mut lo, mut hi) = (
            (k as f64 - 1.0).max(0.0) / n as f64,
            (k as f64 + 1.0).min(n as f64) / n as f64,
        );
        for _ in 0..100 {
            let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if d(m1) < d(m2) {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        let s = 0.5 * (lo + hi);
        (s, d(s))
    }
}

/// The rigid motion and scaling, about no fixed axis, taking `b1` to `g1`
/// and `b2` to `g2`, applied to homogeneous `h`; with no second pair, the
/// move taking `b1` to `g1`.
fn place(h: [f64; 4], b1: Point3, g1: Point3, second: Option<(Point3, Point3)>) -> [f64; 4] {
    let w = h[3];
    let x = Vec3::new(h[0], h[1], h[2]) * (1.0 / w) - b1.to_vec();
    let moved = match second {
        None => x,
        Some((b2, g2)) => {
            let (from, to) = (b2 - b1, g2 - g1);
            let scale = to.norm() / from.norm();
            let (a, b) = (from * (1.0 / from.norm()), to * (1.0 / to.norm()));
            let axis = a.cross(b);
            let turned = match axis.normalized() {
                Some(k) => rotate(x, k, scalar::atan2(axis.norm(), a.dot(b))),
                None => x,
            };
            turned * scale
        }
    };
    let p = g1.to_vec() + moved;
    [p.x * w, p.y * w, p.z * w, w]
}

/// Sides through every loop whose corners follow `guides`: one guide moves
/// each section along it; two also turn and scale it. Sections between
/// the loops are blended from them, placed on the guides, and the sides
/// interpolate enough of them that they are within a hundredth of the
/// resolution of the sections placed exactly (record 0017).
fn guided_sides(
    tol: &mogambo_math::Tolerance,
    loops: &[&[Piece]],
    guides: &[Guide],
) -> Result<Vec<(NurbsSurface, Curve)>, LoftError> {
    if guides.len() > 2 {
        return Err(LoftError::Profile(String::from(
            "a loft takes one or two guides",
        )));
    }
    let near = 1000.0 * tol.resolution();
    // Each guide from the corner of the first loop it starts at, through a
    // corner of every loop, by the same corner.
    let mut corners = Vec::new();
    let mut placed: Vec<Guide> = Vec::new();
    for g in guides {
        let start = |g: &Guide| g.at(0.0);
        let first = loops[0];
        let found = (0..first.len()).find_map(|k| {
            if first[k].start().distance(start(g)) <= near {
                Some((k, false))
            } else if first[k].start().distance(g.at(1.0)) <= near {
                Some((k, true))
            } else {
                None
            }
        });
        let (k, flip) = found.ok_or_else(|| {
            LoftError::Profile(String::from(
                "a guide must start at a corner of the first profile",
            ))
        })?;
        let g = if flip {
            g.reversed()
        } else {
            Guide {
                pieces: g.pieces.clone(),
                lengths: g.lengths.clone(),
                total: g.total,
            }
        };
        corners.push(k);
        placed.push(g);
    }
    // Where each loop lies along each guide.
    let mut along: Vec<Vec<f64>> = Vec::new();
    for (g, &k) in placed.iter().zip(&corners) {
        let mut s = Vec::with_capacity(loops.len());
        for (j, l) in loops.iter().enumerate() {
            let (t, d) = g.nearest(l[k].start());
            if d > near {
                return Err(LoftError::Profile(format!(
                    "a guide must pass through a corner of every profile; it misses profile {}",
                    j + 1
                )));
            }
            s.push(if j == 0 {
                0.0
            } else if j + 1 == loops.len() {
                1.0
            } else {
                t
            });
        }
        if s.windows(2).any(|w| w[1] <= w[0]) {
            return Err(LoftError::Profile(String::from(
                "a guide must meet the profiles in order",
            )));
        }
        along.push(s);
    }
    let spans = common_spans(loops);
    let real = rows(loops, &spans);
    let base = fit(&along[0], &real)?;
    // The second guide's fraction at the first's, piecewise straight
    // between the loops.
    let second_at = |s: f64| -> f64 {
        let (a, b) = (&along[0], &along[1]);
        let j = (0..a.len() - 1)
            .find(|&j| s <= a[j + 1])
            .unwrap_or(a.len() - 2);
        let f = (s - a[j]) / (a[j + 1] - a[j]);
        b[j] + (b[j + 1] - b[j]) * f
    };
    let section = |s: f64| -> Vec<Vec<[f64; 4]>> {
        if let Some(j) = along[0].iter().position(|&a| (a - s).abs() <= 1e-15) {
            return real[j].clone();
        }
        let blend = base.at(s);
        let corner = |k: usize| {
            let h = blend[k][0];
            Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3])
        };
        let (b1, g1) = (corner(corners[0]), placed[0].at(s));
        let second = (placed.len() == 2).then(|| (corner(corners[1]), placed[1].at(second_at(s))));
        blend
            .iter()
            .map(|piece| piece.iter().map(|&h| place(h, b1, g1, second)).collect())
            .collect()
    };
    let bound = 0.01 * tol.resolution();
    let mut per = 8;
    loop {
        // Stations at the loops and evenly between them.
        let mut stations = Vec::new();
        for w in along[0].windows(2) {
            for m in 0..per {
                stations.push(w[0] + (w[1] - w[0]) * m as f64 / per as f64);
            }
        }
        stations.push(1.0);
        let made: Rows = stations.iter().map(|&s| section(s)).collect();
        let result = fit(&stations, &made)?;
        // How far the fit strays between stations, by its control points.
        let mut worst: f64 = 0.0;
        for w in stations.windows(2) {
            let m = 0.5 * (w[0] + w[1]);
            let (want, got) = (section(m), result.at(m));
            for (pw, pg) in want.iter().zip(&got) {
                for (hw, hg) in pw.iter().zip(pg) {
                    let p = Vec3::new(hw[0] / hw[3], hw[1] / hw[3], hw[2] / hw[3]);
                    let q = Vec3::new(hg[0] / hg[3], hg[1] / hg[3], hg[2] / hg[3]);
                    worst = worst.max((p - q).norm() + (hw[3] - hg[3]).abs() * p.norm());
                }
            }
        }
        if worst <= bound {
            return result.sides(tol, &spans);
        }
        if per >= 256 {
            return Err(LoftError::Invalid(format!(
                "the guides bend too sharply to follow within {bound}"
            )));
        }
        per *= 2;
    }
}

/// `v` turned about unit `axis` by `angle` radians (Rodrigues).
pub(crate) fn rotate(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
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
            Segment::Ellipse {
                id,
                center,
                major,
                minor,
                angle,
                ccw,
            } => {
                // Two halves, as a circle is.
                let (sin, cos) = scalar::sin_cos(scalar::deg_to_rad(*angle));
                let u = (plane.x() * cos + plane.y() * sin) * *major;
                let across = (plane.y() * cos - plane.x() * sin) * *minor;
                let v = if *ccw { across } else { -across };
                for k in 0..2 {
                    out.push(Piece::Ellipse {
                        c: at(*center),
                        u,
                        v,
                        from: TAU / 2.0 * k as f64,
                        sweep: TAU / 2.0,
                    });
                    ids.push(format!("{id}.{}", k + 1));
                }
            }
            Segment::Spline {
                id, pieces, closed, ..
            } => {
                let lift = |b: &[[f64; 2]; 4]| b.map(at);
                if *closed {
                    // Two halves, as a circle is.
                    let half = pieces.len() / 2;
                    for (k, part) in [&pieces[..half], &pieces[half..]].into_iter().enumerate() {
                        out.push(Piece::Spline {
                            pieces: part.iter().map(lift).collect(),
                        });
                        ids.push(format!("{id}.{}", k + 1));
                    }
                } else {
                    out.push(Piece::Spline {
                        pieces: pieces.iter().map(lift).collect(),
                    });
                    ids.push(id.clone());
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
            Piece::Ellipse { .. } => (0..=8).map(|k| p.along(k as f64 / 8.0)).collect(),
            Piece::Spline { ref pieces } => {
                let steps = 8 * pieces.len();
                (0..=steps)
                    .map(|k| p.along(k as f64 / steps as f64))
                    .collect()
            }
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
    loft_through(feature, &[from, to])
}

/// A solid lofted through `sections` in order, each one sketch's one loop:
/// between two, ruled as [`loft`] makes them; through more, smooth faces
/// that pass through every section, interpolated along the loft with
/// B-splines of up to the third degree.
pub fn loft_through(
    feature: &str,
    sections: &[(&str, &Sketch, Frame3)],
) -> Result<Body, LoftError> {
    loft_guided(feature, sections, &[])
}

/// A loft through `sections` whose sides follow one or two `guides`, each a
/// sketch's one open chain of lines and arcs from a corner of the first
/// profile through a corner of each of the others: one guide moves each
/// section along it, two also turn and scale it.
pub fn loft_guided(
    feature: &str,
    sections: &[(&str, &Sketch, Frame3)],
    guides: &[(&str, &Sketch, Frame3)],
) -> Result<Body, LoftError> {
    let [from, .., to] = sections else {
        return Err(LoftError::Profile(String::from(
            "a loft needs two profiles or more",
        )));
    };
    let (from, to) = (*from, *to);
    let tol = *from.1.tolerance();
    let (mut bottom, ids, whole_bottom) = loop_of(from.1, from.2)?;
    let (mut top, _, whole_top) = loop_of(to.1, to.2)?;
    let mut middle = Vec::new();
    for s in &sections[1..sections.len() - 1] {
        middle.push(loop_of(s.1, s.2)?.0);
    }
    for l in middle.iter().chain([&top]) {
        if l.len() != bottom.len() {
            return Err(LoftError::Mismatch(bottom.len(), l.len()));
        }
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
    for l in &mut middle {
        orient(l);
    }
    let mut ids: Vec<String> = if flipped_bottom {
        ids.into_iter().rev().collect()
    } else {
        ids
    };
    // Two whole circles about one axis: one side face, a cylinder or a
    // cone, closed along a seam as an extruded circle is. Where a circle
    // starts means nothing, so the top starts where the bottom does.
    if let (Some(id), Some(_)) = (&whole_bottom, &whole_top)
        && middle.is_empty()
        && guides.is_empty()
        && let (&Piece::Arc { c, axis, r, a, .. }, &Piece::Arc { c: ct, r: rt, .. }) =
            (&bottom[0], &top[0])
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
    // Start each section where it lies nearest the one before, corner for
    // corner.
    let align = |before: &[Piece], l: &mut Vec<Piece>| {
        let shift = (0..n)
            .min_by(|&a, &b| {
                let cost = |s: usize| {
                    (0..n)
                        .map(|k| before[k].start().distance(l[(k + s) % n].start()))
                        .sum::<f64>()
                };
                cost(a).total_cmp(&cost(b))
            })
            .unwrap_or(0);
        l.rotate_left(shift);
    };
    for k in 0..middle.len() {
        let before = if k == 0 {
            bottom.clone()
        } else {
            middle[k - 1].clone()
        };
        align(&before, &mut middle[k]);
    }
    let last = middle.last().cloned().unwrap_or_else(|| bottom.clone());
    align(&last, &mut top);
    // Through more than two sections every side is smooth NURBS, and the
    // sides meet along curves through the sections' corners.
    let loops: Vec<&[Piece]> = std::iter::once(&bottom[..])
        .chain(middle.iter().map(|l| &l[..]))
        .chain(std::iter::once(&top[..]))
        .collect();
    let smooth = if !guides.is_empty() {
        let paths: Vec<Guide> = guides
            .iter()
            .map(|g| Guide::of(g.1, g.2))
            .collect::<Result<_, _>>()?;
        Some(guided_sides(&tol, &loops, &paths)?)
    } else if middle.is_empty() {
        None
    } else {
        Some(smooth_sides(&tol, &loops)?)
    };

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
            let (curve, interval) = pieces[k].curve(&tol)?;
            let cid = b.add_curve(curve);
            let name = b.names().edge(cap, sides[k]).map_err(name_err)?;
            out.push(b.add_edge(cid, interval, vs[k], vs[next], name));
        }
        let (a, c) = (bottom[k].start(), top[k].start());
        let (ruling, end) = match &smooth {
            Some(made) => (made[k].1.clone(), 1.0),
            None => (
                Curve::line(&tol, a, c - a).map_err(|e| LoftError::Invalid(e.to_string()))?,
                a.distance(c),
            ),
        };
        let cid = b.add_curve(ruling);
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
        er.push(b.add_edge(cid, [0.0, end], vb[k], vt[k], name));
    }
    // Side faces: ruled between matched pieces, along the profile in u
    // and from bottom to top in v, so u × v points out.
    let mut faces = Vec::with_capacity(n + 2);
    for k in 0..n {
        if let Some(made) = &smooth {
            let sid = b.add_surface(Surface::nurbs(made[k].0.clone()));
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
        let x_axis = match bottom[k] {
            Piece::Arc { c, a, .. } => a - c,
            Piece::Line { a, b: end } => end - a,
            Piece::Ellipse { u, .. } => u,
            Piece::Spline { ref pieces } => pieces[0][3] - pieces[0][0],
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
        let degree = bottom[k].degree().max(top[k].degree());
        let (pb, wb) = bottom[k].control(spans, degree);
        let (pt, wt) = top[k].control(spans, degree);
        let knots = profile_knots(spans, degree);
        let mut points = Vec::with_capacity(2 * pb.len());
        let mut weights = Vec::with_capacity(2 * pb.len());
        for i in 0..pb.len() {
            points.extend([pb[i], pt[i]]);
            weights.extend([wb[i], wt[i]]);
        }
        let surface = NurbsSurface::new(
            &tol,
            degree,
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
