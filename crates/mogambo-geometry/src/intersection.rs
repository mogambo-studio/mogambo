use mogambo_math::{Point3, Tolerance, Transform3, Vec3};

use crate::{CurveDerivatives, GeometryError, Surface, check_point};

/// Where two surfaces meet, when that has no closed form: one branch of
/// the intersection, held as a smooth curve through points that lie on
/// both surfaces.
///
/// Between consecutive points the curve is the cubic that matches both
/// points and the curve's direction at each (a Hermite cubic), so the
/// whole curve has a continuous tangent. Points are spaced so that the
/// cubic stays within a small fraction of the resolution of both
/// surfaces; the spacing is the caller's, who traced the points.
///
/// The parameter is the length of the chord polygon, which is close to
/// arc length, so the curve moves at about unit speed. A closed curve's
/// period is its total length.
#[derive(Debug, Clone, PartialEq)]
pub struct Intersection {
    surfaces: [Surface; 2],
    points: Vec<Point3>,
    tangents: Vec<Vec3>,
    knots: Vec<f64>,
    closed: bool,
}

impl Intersection {
    pub(crate) fn new(
        tol: &Tolerance,
        surfaces: [Surface; 2],
        mut points: Vec<Point3>,
        tangents: Vec<Vec3>,
        closed: bool,
    ) -> Result<Self, GeometryError> {
        if points.len() < 2 || points.len() != tangents.len() {
            return Err(GeometryError::BadIntersection(
                "needs at least two points, each with a tangent",
            ));
        }
        for &p in &points {
            check_point(tol, "intersection point", p)?;
        }
        let mut tangents: Vec<Vec3> = tangents
            .into_iter()
            .map(|t| {
                t.normalized()
                    .ok_or(GeometryError::ZeroDirection("intersection tangent"))
            })
            .collect::<Result<_, _>>()?;
        if closed {
            points.push(points[0]);
            tangents.push(tangents[0]);
        }
        let mut knots = Vec::with_capacity(points.len());
        knots.push(0.0);
        for w in points.windows(2) {
            let step = w[0].distance(w[1]);
            if step <= tol.resolution() {
                return Err(GeometryError::BadIntersection(
                    "two consecutive points coincide",
                ));
            }
            knots.push(knots[knots.len() - 1] + step);
        }
        Ok(Self {
            surfaces,
            points,
            tangents,
            knots,
            closed,
        })
    }

    /// The two surfaces, in the order the curve's direction follows:
    /// it runs along the cross product of their normals.
    pub const fn surfaces(&self) -> &[Surface; 2] {
        &self.surfaces
    }

    /// The points the curve passes through, in order. A closed curve's
    /// last point repeats its first.
    pub fn points(&self) -> &[Point3] {
        &self.points
    }

    /// The unit tangent at each point.
    pub fn tangents(&self) -> &[Vec3] {
        &self.tangents
    }

    /// The parameter at each point.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// Whether the curve closes on itself.
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// The parameter at the last point.
    pub fn length(&self) -> f64 {
        self.knots[self.knots.len() - 1]
    }

    /// The four Bézier control points of piece `k`, between points `k`
    /// and `k + 1`.
    pub fn bezier(&self, k: usize) -> [Point3; 4] {
        let h = self.knots[k + 1] - self.knots[k];
        let (p0, p1) = (self.points[k], self.points[k + 1]);
        [
            p0,
            p0 + self.tangents[k] * (h / 3.0),
            p1 - self.tangents[k + 1] * (h / 3.0),
            p1,
        ]
    }

    /// For a closed curve, `t` brought into `[0, length)`, and the number
    /// of whole periods removed.
    fn wrap(&self, t: f64) -> (f64, f64) {
        if !self.closed {
            return (t, 0.0);
        }
        let l = self.length();
        let turns = (t / l).floor();
        let w = t - turns * l;
        if w >= l || w < 0.0 {
            (0.0, turns)
        } else {
            (w, turns)
        }
    }

    /// The piece holding parameter `t` (after wrapping) and the local
    /// parameter in it, in `[0, 1]` inside the curve.
    fn locate(&self, t: f64) -> (usize, f64) {
        let n = self.knots.len() - 1;
        let k = self.knots.partition_point(|&x| x <= t).clamp(1, n) - 1;
        let h = self.knots[k + 1] - self.knots[k];
        (k, (t - self.knots[k]) / h)
    }

    pub(crate) fn derivatives(&self, t: f64) -> CurveDerivatives {
        let (t, _) = self.wrap(t);
        let (k, s) = self.locate(t);
        let h = self.knots[k + 1] - self.knots[k];
        let b = self.bezier(k);
        let (point, d1, d2) = bezier_eval(&b, s);
        CurveDerivatives {
            point,
            first: d1 * (1.0 / h),
            second: d2 * (1.0 / (h * h)),
        }
    }

    /// The parameters of the points strictly between `t0` and `t1` where
    /// one cubic piece meets the next, in increasing order. A point within
    /// rounding of either end is left out, so that no piece is vanishingly
    /// short; across so small a gap the neighbouring cubic is used.
    pub fn breaks(&self, t0: f64, t1: f64) -> Vec<f64> {
        let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
        let gap = 1e-9 * (1.0 + self.length());
        let (lo_in, hi_in) = (lo + gap, hi - gap);
        let mut out = Vec::new();
        let l = self.length();
        let mut offset = if self.closed {
            (lo / l).floor() * l
        } else {
            0.0
        };
        // Once round for each time the range goes round a closed curve:
        // which is no times that can be counted if the curve has no
        // length, or the range no end.
        let rounds = if self.closed && l > 0.0 && (hi - lo).is_finite() {
            ((hi - offset) / l).ceil().clamp(1.0, 4096.0) as usize
        } else {
            1
        };
        for _ in 0..rounds {
            for &k in &self.knots {
                let x = k + offset;
                if x > lo_in && x < hi_in && out.last().is_none_or(|&y| x > y) {
                    out.push(x);
                }
            }
            offset += l;
        }
        out
    }

    pub(crate) fn closest_parameter(&self, p: Point3) -> f64 {
        let n = self.points.len() - 1;
        // A piece lies within the hull of its control points, so its
        // distance from `p` is at least the chord's distance less the
        // control points' distance from the chord.
        let mut bounds = Vec::with_capacity(n);
        let mut best_upper = f64::INFINITY;
        for k in 0..n {
            let b = self.bezier(k);
            let chord = segment_distance(p, b[0], b[3]);
            let bulge = segment_distance(b[1], b[0], b[3]).max(segment_distance(b[2], b[0], b[3]));
            bounds.push(chord - bulge);
            best_upper = best_upper.min(chord + bulge);
        }
        let mut best = (f64::INFINITY, 0.0);
        for k in 0..n {
            if bounds[k] > best_upper {
                continue;
            }
            let b = self.bezier(k);
            let (d, s) = closest_on_bezier(&b, p);
            let h = self.knots[k + 1] - self.knots[k];
            let t = self.knots[k] + s * h;
            if d < best.0 {
                best = (d, t);
            }
        }
        if self.closed && best.1 >= self.length() {
            0.0
        } else {
            best.1
        }
    }

    pub(crate) fn transformed(&self, t: &Transform3) -> Self {
        Self {
            surfaces: [
                self.surfaces[0].transformed(t),
                self.surfaces[1].transformed(t),
            ],
            points: self.points.iter().map(|&p| t.apply_point(p)).collect(),
            tangents: self.tangents.iter().map(|&v| t.apply_vector(v)).collect(),
            knots: self.knots.clone(),
            closed: self.closed,
        }
    }

    /// The curve between `t0 < t1` as Bézier pieces, each four control
    /// points, split exactly where `t0` and `t1` fall inside a piece.
    pub fn bezier_pieces(&self, t0: f64, t1: f64) -> Vec<[Point3; 4]> {
        let mut cuts = vec![t0];
        cuts.extend(self.breaks(t0, t1));
        cuts.push(t1);
        cuts.windows(2)
            .filter(|w| w[1] > w[0])
            .map(|w| {
                let mid = 0.5 * (w[0] + w[1]);
                let (wrapped, turns) = self.wrap(mid);
                let (k, _) = self.locate(wrapped);
                let shift = turns * if self.closed { self.length() } else { 0.0 };
                let h = self.knots[k + 1] - self.knots[k];
                let s0 = (w[0] - shift - self.knots[k]) / h;
                let s1 = (w[1] - shift - self.knots[k]) / h;
                sub_bezier(&self.bezier(k), s0, s1)
            })
            .collect()
    }
}

fn lerp(a: Point3, b: Point3, s: f64) -> Point3 {
    a + (b - a) * s
}

/// The point of a cubic Bézier curve at `s`, and its first two
/// derivatives with respect to `s`.
fn bezier_eval(b: &[Point3; 4], s: f64) -> (Point3, Vec3, Vec3) {
    let r = 1.0 - s;
    let (d0, d1, d2) = (b[1] - b[0], b[2] - b[1], b[3] - b[2]);
    let point = b[0]
        + d0 * (3.0 * r * r * s)
        + (b[2] - b[0]) * (3.0 * r * s * s)
        + (b[3] - b[0]) * (s * s * s);
    let first = (d0 * (r * r) + d1 * (2.0 * r * s) + d2 * (s * s)) * 3.0;
    let second = ((d1 - d0) * r + (d2 - d1) * s) * 6.0;
    (point, first, second)
}

/// The cubic Bézier curve `b` restricted to `[s0, s1]`, as its own control
/// points.
fn sub_bezier(b: &[Point3; 4], s0: f64, s1: f64) -> [Point3; 4] {
    // Blossom the cubic: its control points on [s0, s1] are the polar
    // values at (s0,s0,s0), (s0,s0,s1), (s0,s1,s1) and (s1,s1,s1).
    let blossom = |x: f64, y: f64, z: f64| {
        let level = |p: [Point3; 4], u: f64| {
            [
                lerp(p[0], p[1], u),
                lerp(p[1], p[2], u),
                lerp(p[2], p[3], u),
            ]
        };
        let a = level(*b, x);
        let c = [lerp(a[0], a[1], y), lerp(a[1], a[2], y)];
        lerp(c[0], c[1], z)
    };
    [
        blossom(s0, s0, s0),
        blossom(s0, s0, s1),
        blossom(s0, s1, s1),
        blossom(s1, s1, s1),
    ]
}

/// The distance from `p` to the segment from `a` to `b`.
fn segment_distance(p: Point3, a: Point3, b: Point3) -> f64 {
    let ab = b - a;
    let len2 = ab.norm_squared();
    let s = if len2 > 0.0 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * s)
}

/// The distance from `p` to the closest point of the cubic `b` on
/// `[0, 1]`, and that point's parameter.
fn closest_on_bezier(b: &[Point3; 4], p: Point3) -> (f64, f64) {
    const STARTS: usize = 8;
    let mut best = (f64::INFINITY, 0.0);
    for i in 0..=STARTS {
        let mut s = i as f64 / STARTS as f64;
        for _ in 0..30 {
            let (q, d1, d2) = bezier_eval(b, s);
            let g = (q - p).dot(d1);
            let dg = d1.dot(d1) + (q - p).dot(d2);
            if dg <= 0.0 {
                break;
            }
            let next = (s - g / dg).clamp(0.0, 1.0);
            if (next - s).abs() < 1e-15 {
                s = next;
                break;
            }
            s = next;
        }
        let d = bezier_eval(b, s).0.distance(p);
        if d < best.0 {
            best = (d, s);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Curve, TAU};
    use mogambo_math::Frame3;
    use mogambo_math::scalar;

    /// A circle of radius 10 sampled as an intersection curve.
    fn sampled_circle(n: usize) -> Curve {
        let tol = Tolerance::default();
        let plane = Surface::plane(&tol, Frame3::WORLD).unwrap();
        let cyl = Surface::cylinder(&tol, Frame3::WORLD, 10.0).unwrap();
        let points = (0..n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                Point3::new(10.0 * scalar::cos(a), 10.0 * scalar::sin(a), 0.0)
            })
            .collect();
        let tangents = (0..n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                Vec3::new(-scalar::sin(a), scalar::cos(a), 0.0)
            })
            .collect();
        Curve::intersection(&tol, [plane, cyl], points, tangents, true).unwrap()
    }

    #[test]
    fn a_sampled_circle_stays_on_the_circle() {
        let c = sampled_circle(200);
        let Curve::Intersection(i) = &c else { panic!() };
        let l = i.length();
        assert!((l - TAU * 10.0).abs() < 1e-2);
        for k in 0..1000 {
            let t = l * k as f64 / 1000.0;
            let p = c.point(t);
            let r = scalar::sqrt(p.x * p.x + p.y * p.y);
            assert!((r - 10.0).abs() < 1e-6, "{r}");
            let back = c.closest_parameter(p);
            assert!(
                (back - t).abs() < 1e-7 || (back - t).abs() > l - 1e-7,
                "{t} {back}"
            );
        }
        // Speed is close to one and the period wraps.
        assert!((c.derivatives(1.0).first.norm() - 1.0).abs() < 1e-3);
        assert!(c.point(l + 1.0).distance(c.point(1.0)) < 1e-12);
    }

    #[test]
    fn bezier_pieces_trace_the_same_curve() {
        let c = sampled_circle(40);
        let Curve::Intersection(i) = &c else { panic!() };
        let (t0, t1) = (3.3, i.length() + 5.1);
        let pieces = i.bezier_pieces(t0, t1);
        assert!(pieces[0][0].distance(c.point(t0)) < 1e-12);
        assert!(pieces[pieces.len() - 1][3].distance(c.point(t1)) < 1e-12);
        for w in pieces.windows(2) {
            assert!(w[0][3].distance(w[1][0]) < 1e-12);
        }
        for b in &pieces {
            let p = bezier_eval(b, 0.37).0;
            let t = c.closest_parameter(p);
            assert!(c.point(t).distance(p) < 1e-9);
        }
    }
}
