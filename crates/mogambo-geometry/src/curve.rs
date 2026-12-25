use mogambo_math::{Frame3, Point3, Tolerance, Transform3, Vec3, scalar};

use std::sync::Arc;

use crate::{
    GeometryError, Intersection, Surface, TAU, angle_of, check_length, check_point, wrap_angle,
};

/// A straight line `P(t) = o + t·d`, with `d` a unit vector, so `t` is arc
/// length from the origin `o`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    origin: Point3,
    direction: Vec3,
}

impl Line {
    /// The point at parameter zero.
    pub const fn origin(&self) -> Point3 {
        self.origin
    }

    /// The unit direction of increasing parameter.
    pub const fn direction(&self) -> Vec3 {
        self.direction
    }
}

/// A circle `P(t) = c + r(cos t·x + sin t·y)` in the XY plane of its frame,
/// centred on the frame's origin. Its natural direction is anticlockwise
/// about the frame's Z axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    frame: Frame3,
    radius: f64,
}

impl Circle {
    /// The placement: origin at the centre, Z along the axis.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The radius.
    pub const fn radius(&self) -> f64 {
        self.radius
    }
}

/// An ellipse `P(t) = c + a cos t·x + b sin t·y`, with `a >= b`, in the XY
/// plane of its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    frame: Frame3,
    major: f64,
    minor: f64,
}

impl Ellipse {
    /// The placement: origin at the centre, X along the major axis.
    pub const fn frame(&self) -> &Frame3 {
        &self.frame
    }

    /// The major radius `a`, along the frame's X axis.
    pub const fn major_radius(&self) -> f64 {
        self.major
    }

    /// The minor radius `b`, along the frame's Y axis.
    pub const fn minor_radius(&self) -> f64 {
        self.minor
    }
}

/// A position on a curve and its first two derivatives with respect to the
/// parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveDerivatives {
    /// `P(t)`.
    pub point: Point3,
    /// `P'(t)`.
    pub first: Vec3,
    /// `P''(t)`.
    pub second: Vec3,
}

/// A curve in three dimensions.
///
/// Analytic curves are small values; an intersection curve is shared, so
/// cloning any curve is cheap.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// A straight line.
    Line(Line),
    /// A circle.
    Circle(Circle),
    /// An ellipse.
    Ellipse(Ellipse),
    /// Where two surfaces meet, when that has no closed form.
    Intersection(Arc<Intersection>),
    /// A NURBS curve, for shapes no analytic curve describes (record 0017).
    Nurbs(Arc<crate::NurbsCurve>),
}

impl Curve {
    /// A line through `origin` in `direction`. The direction is normalised.
    pub fn line(tol: &Tolerance, origin: Point3, direction: Vec3) -> Result<Self, GeometryError> {
        let origin = check_point(tol, "origin", origin)?;
        let direction = direction
            .normalized()
            .ok_or(GeometryError::ZeroDirection("direction"))?;
        Ok(Self::Line(Line { origin, direction }))
    }

    /// A circle of `radius` about the Z axis of `frame`.
    pub fn circle(tol: &Tolerance, frame: Frame3, radius: f64) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        let radius = check_length(tol, "radius", radius)?;
        Ok(Self::Circle(Circle { frame, radius }))
    }

    /// An ellipse with radii `major` along X and `minor` along Y of `frame`.
    pub fn ellipse(
        tol: &Tolerance,
        frame: Frame3,
        major: f64,
        minor: f64,
    ) -> Result<Self, GeometryError> {
        check_point(tol, "frame origin", frame.origin())?;
        let major = check_length(tol, "major radius", major)?;
        let minor = check_length(tol, "minor radius", minor)?;
        if major < minor {
            return Err(GeometryError::EllipseAxesOutOfOrder { major, minor });
        }
        Ok(Self::Ellipse(Ellipse {
            frame,
            major,
            minor,
        }))
    }

    /// One branch of the intersection of two surfaces, through `points`
    /// on both with unit `tangents` there. A closed curve's points do not
    /// repeat the first at the end.
    pub fn intersection(
        tol: &Tolerance,
        surfaces: [Surface; 2],
        points: Vec<Point3>,
        tangents: Vec<Vec3>,
        closed: bool,
    ) -> Result<Self, GeometryError> {
        Intersection::new(tol, surfaces, points, tangents, closed)
            .map(|i| Self::Intersection(Arc::new(i)))
    }

    /// The period of the parameter, if the curve is closed.
    pub fn period(&self) -> Option<f64> {
        match self {
            Self::Line(_) => None,
            Self::Circle(_) | Self::Ellipse(_) => Some(TAU),
            Self::Intersection(i) => i.is_closed().then(|| i.length()),
            // Closed NURBS curves are read as open ones from their start.
            Self::Nurbs(_) => None,
        }
    }

    /// The parameters strictly between `t0` and `t1` where the curve's
    /// definition changes from one smooth piece to the next. Analytic
    /// curves have none; an intersection curve breaks at its points.
    /// Integration and sampling should not straddle these.
    pub fn breaks(&self, t0: f64, t1: f64) -> Vec<f64> {
        match self {
            Self::Intersection(i) => i.breaks(t0, t1),
            Self::Nurbs(n) => n
                .knots()
                .iter()
                .copied()
                .filter(|&k| k > t0.min(t1) && k < t0.max(t1))
                .fold(Vec::new(), |mut v, k| {
                    if v.last() != Some(&k) {
                        v.push(k);
                    }
                    v
                }),
            _ => Vec::new(),
        }
    }

    /// The point at parameter `t`.
    pub fn point(&self, t: f64) -> Point3 {
        self.derivatives(t).point
    }

    /// The point at parameter `t` and its first two derivatives.
    pub fn derivatives(&self, t: f64) -> CurveDerivatives {
        match self {
            Self::Line(l) => CurveDerivatives {
                point: l.origin + l.direction * t,
                first: l.direction,
                second: Vec3::ZERO,
            },
            Self::Circle(c) => {
                let (s, co) = scalar::sin_cos(t);
                let f = &c.frame;
                let r = c.radius;
                CurveDerivatives {
                    point: f.to_world(r * co, r * s, 0.0),
                    first: f.vector_to_world(-r * s, r * co, 0.0),
                    second: f.vector_to_world(-r * co, -r * s, 0.0),
                }
            }
            Self::Ellipse(e) => {
                let (s, co) = scalar::sin_cos(t);
                let f = &e.frame;
                let (a, b) = (e.major, e.minor);
                CurveDerivatives {
                    point: f.to_world(a * co, b * s, 0.0),
                    first: f.vector_to_world(-a * s, b * co, 0.0),
                    second: f.vector_to_world(-a * co, -b * s, 0.0),
                }
            }
            Self::Intersection(i) => i.derivatives(t),
            Self::Nurbs(n) => n.derivatives(t),
        }
    }

    /// How sharply the curve bends at `t`: one over the radius of the
    /// circle that fits it best there, and nothing where it is straight.
    pub fn curvature(&self, t: f64) -> f64 {
        let d = self.derivatives(t);
        let speed = d.first.norm();
        if speed == 0.0 {
            return 0.0;
        }
        d.first.cross(d.second).norm() / (speed * speed * speed)
    }

    /// The length of the curve between two parameters, in either order.
    /// Lines and circles are measured exactly; any other curve is summed,
    /// each smooth piece of it settled to about a part in 10^13.
    pub fn length(&self, t0: f64, t1: f64) -> f64 {
        let (lo, hi) = (t0.min(t1), t0.max(t1));
        match self {
            Self::Line(_) => hi - lo,
            Self::Circle(c) => c.radius * (hi - lo),
            _ => {
                let mut cuts = vec![lo];
                cuts.extend(self.breaks(lo, hi));
                cuts.push(hi);
                // The length by one rule a stretch, to say what is small
                // beside it; then each stretch halved until it settles,
                // with so many halvings to spend among them all.
                let rough: f64 = cuts.windows(2).map(|w| self.rule(w[0], w[1])).sum();
                let mut work = 20_000u32;
                cuts.windows(2)
                    .map(|w| {
                        let whole = self.rule(w[0], w[1]);
                        self.settled(w[0], w[1], whole, (rough, 0), &mut work)
                    })
                    .sum()
            }
        }
    }

    /// One five-point Gauss rule for the length between `a` and `b`.
    fn rule(&self, a: f64, b: f64) -> f64 {
        const NODES: [(f64, f64); 5] = [
            (0.0, 0.568_888_888_888_888_9),
            (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
            (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
            (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
            (0.906_179_845_938_664, 0.236_926_885_056_189_1),
        ];
        let (mid, half) = ((a + b) / 2.0, (b - a) / 2.0);
        NODES
            .iter()
            .map(|&(x, w)| w * half * self.derivatives(mid + x * half).first.norm())
            .sum()
    }

    /// The length between `a` and `b`, halved until halving again changes
    /// it by less than a part in 10^13 of itself, or by nothing that
    /// shows beside the whole curve's length `rough`.
    ///
    /// It always ends. A stretch that will not settle, as one with a
    /// cusp in it or one whose speed is not a number, was once halved
    /// forty deep on every side, which is more halvings than there is
    /// time for; now there are `work` halvings for the whole curve, and
    /// when they are spent each stretch is taken as it stands.
    fn settled(
        &self,
        a: f64,
        b: f64,
        whole: f64,
        (rough, depth): (f64, u32),
        work: &mut u32,
    ) -> f64 {
        let mid = (a + b) / 2.0;
        let (left, right) = (self.rule(a, mid), self.rule(mid, b));
        let (sum, change) = (left + right, (left + right - whole).abs());
        if depth >= 40
            || *work == 0
            || !change.is_finite()
            || change <= 1e-13 * sum
            || change <= 1e-16 * rough
        {
            return sum;
        }
        *work -= 1;
        self.settled(a, mid, left, (rough, depth + 1), work)
            + self.settled(mid, b, right, (rough, depth + 1), work)
    }

    /// The parameter of the point on the curve closest to `p`.
    ///
    /// For closed curves the result is in `[0, 2π)`. Where several points
    /// are equally close, the smallest such parameter is returned: the
    /// centre of a circle gives 0, the centre of an ellipse gives π/2.
    pub fn closest_parameter(&self, p: Point3) -> f64 {
        match self {
            Self::Line(l) => (p - l.origin).dot(l.direction),
            Self::Circle(c) => {
                let [a, b, _] = c.frame.to_local(p);
                angle_of(a, b)
            }
            Self::Ellipse(e) => {
                let [a, b, _] = e.frame.to_local(p);
                ellipse_closest_parameter(e.major, e.minor, a, b)
            }
            Self::Intersection(i) => i.closest_parameter(p),
            Self::Nurbs(n) => n.closest_parameter(p),
        }
    }

    /// The curve moved by a rigid transform. The parameterisation moves with
    /// it: the moved curve at `t` is the moved point of the original at `t`.
    pub fn transformed(&self, t: &Transform3) -> Self {
        match self {
            Self::Line(l) => Self::Line(Line {
                origin: t.apply_point(l.origin),
                direction: t.apply_vector(l.direction),
            }),
            Self::Circle(c) => Self::Circle(Circle {
                frame: c.frame.transformed(t),
                ..*c
            }),
            Self::Ellipse(e) => Self::Ellipse(Ellipse {
                frame: e.frame.transformed(t),
                ..*e
            }),
            Self::Intersection(i) => Self::Intersection(Arc::new(i.transformed(t))),
            Self::Nurbs(n) => Self::Nurbs(Arc::new(n.transformed(t))),
        }
    }
}

/// The parameter of the point on the ellipse `(a cos t, b sin t)` closest to
/// `(x, y)`, with `a >= b > 0`.
///
/// Works in the first quadrant and restores signs afterwards. In the first
/// quadrant, with both coordinates positive, the closest point is
/// `(a²x/(s+a²), b²y/(s+b²))` for the unique root `s` of a function that is
/// strictly decreasing on a known bracket, found by bisection to full
/// precision. Bisection always converges and takes the same steps on every
/// platform. On the axes the closest point has a closed form.
fn ellipse_closest_parameter(a: f64, b: f64, x: f64, y: f64) -> f64 {
    let (x0, y0) = (x.abs(), y.abs());
    let (cx, cy) = if y0 > 0.0 {
        if x0 > 0.0 {
            // Scale so the minor radius is 1: z = (x0/a, y0/b), r = (a/b)^2.
            let (z0, z1) = (x0 / a, y0 / b);
            let r0 = (a / b) * (a / b);
            let g = z0 * z0 + z1 * z1 - 1.0;
            let s = if g == 0.0 {
                0.0
            } else {
                let n0 = r0 * z0;
                let mut lo = z1 - 1.0;
                let mut hi = if g < 0.0 {
                    0.0
                } else {
                    scalar::sqrt(n0 * n0 + z1 * z1) - 1.0
                };
                let mut s = 0.5 * (lo + hi);
                for _ in 0..2100 {
                    s = 0.5 * (lo + hi);
                    if s == lo || s == hi {
                        break;
                    }
                    let (q0, q1) = (n0 / (s + r0), z1 / (s + 1.0));
                    let value = q0 * q0 + q1 * q1 - 1.0;
                    if value > 0.0 {
                        lo = s;
                    } else if value < 0.0 {
                        hi = s;
                    } else {
                        break;
                    }
                }
                s
            };
            (r0 * x0 / (s + r0), y0 / (s + 1.0))
        } else {
            (0.0, b)
        }
    } else {
        let limit = (a * a - b * b) / a;
        if x0 < limit {
            let cx = a * a * x0 / (a * a - b * b);
            let ratio = cx / a;
            (cx, b * scalar::sqrt((1.0 - ratio * ratio).max(0.0)))
        } else {
            (a, 0.0)
        }
    };
    // Restore signs. A zero coordinate keeps the positive choice, which gives
    // the smallest parameter among equally close points.
    let cx = if x < 0.0 { -cx } else { cx };
    let cy = if y < 0.0 { -cy } else { cy };
    wrap_angle(scalar::atan2(cy / b, cx / a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mogambo_testkit::Rng;

    fn tol() -> Tolerance {
        Tolerance::default()
    }

    fn random_frame(rng: &mut Rng) -> Frame3 {
        loop {
            let origin = rng.point_in_cube(1000.0);
            if let Some(f) = Frame3::new(origin, rng.unit_vector(), rng.unit_vector()) {
                return f;
            }
        }
    }

    fn random_curve(rng: &mut Rng) -> Curve {
        let t = tol();
        match rng.index(3) {
            0 => Curve::line(&t, rng.point_in_cube(1000.0), rng.unit_vector()).unwrap(),
            1 => Curve::circle(&t, random_frame(rng), rng.uniform(0.1, 200.0)).unwrap(),
            _ => {
                let a = rng.uniform(0.1, 200.0);
                let b = a * rng.uniform(0.05, 1.0);
                Curve::ellipse(&t, random_frame(rng), a, b).unwrap()
            }
        }
    }

    fn same_angle(a: f64, b: f64) -> bool {
        let d = wrap_angle(a - b);
        d < 1e-9 || TAU - d < 1e-9
    }

    #[test]
    fn derivatives_match_finite_differences() {
        let mut rng = Rng::new(1);
        for _ in 0..500 {
            let c = random_curve(&mut rng);
            let t = rng.uniform(-10.0, 10.0);
            let h = 1e-5;
            let d = c.derivatives(t);
            let (p0, p1) = (c.point(t - h), c.point(t + h));
            let first = (p1 - p0) * (0.5 / h);
            let scale = d.first.norm().max(1.0);
            assert!((first - d.first).norm() < 1e-4 * scale, "{c:?} at {t}");
            let (f0, f1) = (c.derivatives(t - h).first, c.derivatives(t + h).first);
            let second = (f1 - f0) * (0.5 / h);
            assert!((second - d.second).norm() < 1e-4 * scale, "{c:?} at {t}");
        }
    }

    /// A point on the curve, or offset from it within the curve's plane by
    /// less than the radius of curvature, comes back to its own parameter.
    #[test]
    fn closest_parameter_inverts_evaluation() {
        let mut rng = Rng::new(2);
        for _ in 0..2000 {
            let c = random_curve(&mut rng);
            let t = match c.period() {
                Some(p) => rng.uniform(0.0, p),
                None => rng.uniform(-500.0, 500.0),
            };
            let found = c.closest_parameter(c.point(t));
            let ok = match c.period() {
                Some(_) => same_angle(found, t),
                None => (found - t).abs() < 1e-9,
            };
            assert!(ok, "{c:?}: {t} came back as {found}");
        }
    }

    #[test]
    fn ellipse_closest_point_beats_dense_sampling() {
        let mut rng = Rng::new(3);
        let frame = Frame3::WORLD;
        for _ in 0..300 {
            let a = rng.uniform(1.0, 10.0);
            let b = a * rng.uniform(0.05, 1.0);
            let e = Curve::ellipse(&tol(), frame, a, b).unwrap();
            let p = Point3::new(rng.uniform(-15.0, 15.0), rng.uniform(-15.0, 15.0), 0.0);
            let best = p.distance(e.point(e.closest_parameter(p)));
            let sampled = (0..20_000)
                .map(|i| p.distance(e.point(TAU * f64::from(i) / 20_000.0)))
                .fold(f64::INFINITY, f64::min);
            assert!(best <= sampled + 1e-9, "a={a} b={b} p={p:?}");
        }
    }

    #[test]
    fn ties_choose_the_smallest_parameter() {
        let t = tol();
        let circle = Curve::circle(&t, Frame3::WORLD, 2.0).unwrap();
        assert_eq!(circle.closest_parameter(Point3::ORIGIN), 0.0);
        let ellipse = Curve::ellipse(&t, Frame3::WORLD, 3.0, 1.0).unwrap();
        let centre = ellipse.closest_parameter(Point3::ORIGIN);
        assert!((centre - scalar::PI / 2.0).abs() < 1e-15);
        // On the major axis inside the evolute: two closest points, upper wins.
        let inside = ellipse.closest_parameter(Point3::new(-1.0, 0.0, 0.0));
        assert!(inside > scalar::PI / 2.0 && inside < scalar::PI);
        assert_eq!(
            circle
                .closest_parameter(Point3::new(1.0, -0.0, 0.0))
                .to_bits(),
            0
        );
    }

    #[test]
    fn transforms_commute_with_evaluation() {
        let mut rng = Rng::new(4);
        for _ in 0..200 {
            let c = random_curve(&mut rng);
            let motion = Transform3::rotation(
                rng.point_in_cube(100.0),
                rng.unit_vector(),
                rng.uniform(-360.0, 360.0),
            )
            .then(&Transform3::translation(rng.unit_vector() * 50.0));
            let t = rng.uniform(-5.0, 5.0);
            let moved = c.transformed(&motion).point(t);
            assert!(moved.distance(motion.apply_point(c.point(t))) < 1e-10);
        }
    }

    #[test]
    fn degenerate_curves_are_rejected() {
        let t = tol();
        assert_eq!(
            Curve::line(&t, Point3::ORIGIN, Vec3::ZERO),
            Err(GeometryError::ZeroDirection("direction"))
        );
        assert!(matches!(
            Curve::circle(&t, Frame3::WORLD, 1e-6),
            Err(GeometryError::LengthOutOfRange { .. })
        ));
        assert!(matches!(
            Curve::circle(&t, Frame3::WORLD, f64::NAN),
            Err(GeometryError::NotFinite(_))
        ));
        assert!(matches!(
            Curve::ellipse(&t, Frame3::WORLD, 1.0, 2.0),
            Err(GeometryError::EllipseAxesOutOfOrder { .. })
        ));
        assert!(matches!(
            Curve::line(&t, Point3::new(6e5, 0.0, 0.0), Vec3::X),
            Err(GeometryError::OutsideModelSpace(_))
        ));
    }

    #[test]
    fn curves_bend_and_measure_as_worked_by_hand() {
        let tol = Tolerance::default();
        let pi = scalar::PI;
        let line = Curve::line(&tol, Point3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 3.0, 4.0)).unwrap();
        assert_eq!(line.curvature(2.0), 0.0);
        assert_eq!(line.length(-1.0, 4.5), 5.5);
        let circle = Curve::circle(&tol, Frame3::WORLD, 4.0).unwrap();
        assert!((circle.curvature(1.0) - 0.25).abs() < 1e-15);
        assert!((circle.length(0.5, 2.0) - 6.0).abs() < 1e-15);
        // An ellipse of radii 5 and 3: at the end of its larger radius it
        // bends at a / b^2 and at the end of its smaller at b / a^2, and
        // its length is the Gauss-Kummer series.
        let ellipse = Curve::ellipse(&tol, Frame3::WORLD, 5.0, 3.0).unwrap();
        assert!((ellipse.curvature(0.0) - 5.0 / 9.0).abs() < 1e-14);
        assert!((ellipse.curvature(pi / 2.0) - 3.0 / 25.0).abs() < 1e-14);
        let h: f64 = (2.0 / 8.0) * (2.0 / 8.0);
        let (mut series, mut term) = (1.0, 1.0);
        for n in 1..60 {
            let ratio = (2.0 * n as f64 - 3.0) / (2.0 * n as f64);
            term *= ratio * ratio * h;
            series += term;
        }
        let around = pi * 8.0 * series;
        assert!((ellipse.length(0.0, 2.0 * pi) - around).abs() < 1e-12 * around);
        assert!((ellipse.length(pi, 0.0) - around / 2.0).abs() < 1e-12 * around);
        // A quarter circle of radius 6 as a rational B-spline.
        let quarter = Curve::Nurbs(std::sync::Arc::new(
            crate::NurbsCurve::new(
                &tol,
                2,
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                vec![
                    Point3::new(6.0, 0.0, 0.0),
                    Point3::new(6.0, 6.0, 0.0),
                    Point3::new(0.0, 6.0, 0.0),
                ],
                vec![1.0, crate::arc_weight(pi / 2.0), 1.0],
            )
            .unwrap(),
        ));
        assert!((quarter.curvature(0.3) - 1.0 / 6.0).abs() < 1e-13);
        assert!((quarter.length(0.0, 1.0) - 3.0 * pi).abs() < 1e-12);
    }
}
