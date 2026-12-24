//! The geometric questions booleans ask: where curves meet surfaces, where
//! surfaces meet each other, where rays meet surfaces.
//!
//! Every answer is exact for the analytic cases handled. Surface pairs
//! with no closed form answer `Unsupported` here and are traced by
//! `march`; a traced curve meets a surface where sampling and bisection
//! along its pieces find it.

use mogambo_geometry::{Curve, Surface, TAU};
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar};

use super::poly;

/// Where a curve meets a surface.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CurveSurface {
    /// The curve crosses or touches the surface at these parameters.
    Points(Vec<f64>),
    /// The curve lies in the surface.
    Contained,
}

/// Where two surfaces meet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SurfaceSurface {
    /// Along these curves.
    Curves(Vec<Curve>),
    /// The surfaces are the same point set.
    Coincident,
    /// Not handled yet.
    Unsupported,
}

fn parallel(u: Vec3, v: Vec3) -> bool {
    u.cross(v).norm() <= Tolerance::ANGULAR * 10.0
}

/// The parameters at which `curve` meets `surface`.
///
/// `range` is the part of a line that matters; closed curves are searched
/// whole.
pub(crate) fn curve_surface(
    tol: &Tolerance,
    curve: &Curve,
    range: (f64, f64),
    surface: &Surface,
) -> CurveSurface {
    let res = tol.resolution();
    match (curve, surface) {
        (Curve::Line(l), Surface::Plane(p)) => {
            let (n, o) = (p.frame().z(), p.frame().origin());
            let along = l.direction().dot(n);
            let off = (l.origin() - o).dot(n);
            if along.abs() <= Tolerance::ANGULAR * 10.0 {
                return if off.abs() <= res {
                    CurveSurface::Contained
                } else {
                    CurveSurface::Points(Vec::new())
                };
            }
            CurveSurface::Points(vec![-off / along])
        }
        (Curve::Line(l), Surface::Cylinder(c)) => {
            let f = c.frame();
            let [ox, oy, _] = f.to_local(l.origin());
            let [dx, dy, _] = f.vector_to_local(l.direction());
            let r = c.radius();
            let a = dx * dx + dy * dy;
            if a <= Tolerance::ANGULAR * 10.0 {
                // Parallel to the axis.
                let d = scalar::sqrt(ox * ox + oy * oy);
                return if (d - r).abs() <= res {
                    CurveSurface::Contained
                } else {
                    CurveSurface::Points(Vec::new())
                };
            }
            // |o + t d|² = r² in the plane across the axis.
            let b = 2.0 * (ox * dx + oy * dy);
            let cc = ox * ox + oy * oy - r * r;
            CurveSurface::Points(quadratic(a, b, cc, res))
        }
        (Curve::Circle(k), Surface::Plane(p)) => {
            let (n, o) = (p.frame().z(), p.frame().origin());
            let kf = k.frame();
            if parallel(kf.z(), n) {
                return if (kf.origin() - o).dot(n).abs() <= res {
                    CurveSurface::Contained
                } else {
                    CurveSurface::Points(Vec::new())
                };
            }
            // The circle is c + r(cos t x + sin t y); its height above the
            // plane is h + r(cos t·(x·n) + sin t·(y·n)).
            let h = (kf.origin() - o).dot(n);
            let (a, b) = (kf.x().dot(n), kf.y().dot(n));
            CurveSurface::Points(sinusoid_roots(k.radius() * a, k.radius() * b, h, res))
        }
        (Curve::Circle(k), Surface::Cylinder(c)) => {
            let kf = k.frame();
            let f = c.frame();
            if !parallel(kf.z(), f.z()) {
                return general_curve_surface(curve, range, surface, res);
            }
            // Both circles lie in planes across the axis: compare them in the
            // circle's plane.
            let [cx, cy, _] = f.to_local(kf.origin());
            let d = scalar::sqrt(cx * cx + cy * cy);
            let (r1, r2) = (k.radius(), c.radius());
            if d <= res {
                return if (r1 - r2).abs() <= res {
                    CurveSurface::Contained
                } else {
                    CurveSurface::Points(Vec::new())
                };
            }
            // Points on the circle at distance r2 from the axis.
            let axis_here = f.origin() + f.z() * (kf.origin() - f.origin()).dot(f.z());
            let points = circle_circle(kf, r1, axis_here, r2, res);
            CurveSurface::Points(
                points
                    .into_iter()
                    .map(|p| curve.closest_parameter(p))
                    .collect(),
            )
        }
        _ => general_curve_surface(curve, range, surface, res),
    }
}

/// The points where the circle of radius `r1` in `frame` meets the circle of
/// radius `r2` about `c2`, which lies in the same plane.
fn circle_circle(frame: &Frame3, r1: f64, c2: Point3, r2: f64, res: f64) -> Vec<Point3> {
    let [x2, y2, _] = frame.to_local(c2);
    let d = scalar::sqrt(x2 * x2 + y2 * y2);
    if d > r1 + r2 + res || d < (r1 - r2).abs() - res || d <= res {
        return Vec::new();
    }
    let (ex, ey) = (x2 / d, y2 / d);
    let a = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
    let h2 = r1 * r1 - a * a;
    let (bx, by) = (ex * a, ey * a);
    if h2 <= res * res {
        return vec![frame.to_world(bx, by, 0.0)];
    }
    let h = scalar::sqrt(h2);
    vec![
        frame.to_world(bx - ey * h, by + ex * h, 0.0),
        frame.to_world(bx + ey * h, by - ex * h, 0.0),
    ]
}

/// Real roots of `a t² + b t + c = 0` with `a > 0`, a double root once.
fn quadratic(a: f64, b: f64, c: f64, res: f64) -> Vec<f64> {
    let disc = b * b - 4.0 * a * c;
    // A discriminant this small means the line passes within the resolution
    // of touching: one point.
    let touch = 4.0 * a * res * res;
    if disc < -touch {
        return Vec::new();
    }
    if disc <= touch {
        return vec![-b / (2.0 * a)];
    }
    let s = scalar::sqrt(disc);
    // The stable form avoids cancellation.
    let q = -0.5 * (b + s.copysign(b));
    let (t1, t2) = (q / a, c / q);
    if t1 < t2 { vec![t1, t2] } else { vec![t2, t1] }
}

/// Angles `t` in `[0, 2π)` where `a cos t + b sin t + h = 0`.
fn sinusoid_roots(a: f64, b: f64, h: f64, res: f64) -> Vec<f64> {
    let amp = scalar::sqrt(a * a + b * b);
    if amp <= res {
        return Vec::new();
    }
    // a cos t + b sin t = amp cos(t − φ).
    let phi = scalar::atan2(b, a);
    let ratio = -h / amp;
    if ratio.abs() > 1.0 + res / amp {
        return Vec::new();
    }
    let wrap = |t: f64| t.rem_euclid(TAU);
    if (ratio.abs() - 1.0).abs() * amp <= res {
        let base = if ratio > 0.0 { 0.0 } else { scalar::PI };
        return vec![wrap(phi + base)];
    }
    let delta = scalar::acos(ratio.clamp(-1.0, 1.0));
    let mut roots = vec![wrap(phi + delta), wrap(phi - delta)];
    roots.sort_by(f64::total_cmp);
    roots
}

/// Where two cylinders of one radius whose axes cross meet: two ellipses
/// through the crossing, in the planes that mirror one axis onto the other.
/// They touch where the ellipses cross, which tracing cannot pass; fillets
/// of one radius meeting at a corner, and tees of equal pipes, are this.
/// `None` for any other pair.
fn crossing_cylinders(
    tol: &Tolerance,
    c1: &mogambo_geometry::Cylinder,
    c2: &mogambo_geometry::Cylinder,
) -> Option<Vec<Curve>> {
    let res = tol.resolution();
    let r = c1.radius();
    if (r - c2.radius()).abs() > res {
        return None;
    }
    let (u1, u2) = (c1.frame().z(), c2.frame().z());
    let n = u1.cross(u2);
    let sin = n.norm();
    if sin <= 1e-6 {
        return None;
    }
    // The axes cross if the line joining them has no length.
    let between = c2.frame().origin() - c1.frame().origin();
    if (between.dot(n) / sin).abs() > res {
        return None;
    }
    // Where: the point of axis 1 nearest axis 2.
    let t = between.cross(u2).dot(n) / (sin * sin);
    let centre = c1.frame().origin() + u1 * t;
    let n = n * (1.0 / sin);
    // Axis 2 the way that makes the angle between them at most a right
    // angle or not: both bisectors are used, so either way will do.
    let cos = u1.dot(u2);
    let mut out = Vec::with_capacity(2);
    for (major_dir, half_sin) in [
        // In the plane across u1 − u2, the ellipse runs out along u1 + u2.
        (u1 + u2, scalar::sqrt((1.0 - cos) / 2.0)),
        (u1 - u2, scalar::sqrt((1.0 + cos) / 2.0)),
    ] {
        let normal = n.cross(major_dir);
        let frame = Frame3::new(centre, normal, major_dir)?;
        out.push(Curve::ellipse(tol, frame, r / half_sin, r).ok()?);
    }
    Some(out)
}

/// Where two surfaces meet.
pub(crate) fn surface_surface(tol: &Tolerance, a: &Surface, b: &Surface) -> SurfaceSurface {
    let res = tol.resolution();
    match (a, b) {
        (Surface::Plane(p), Surface::Plane(q)) => {
            let (n1, n2) = (p.frame().z(), q.frame().z());
            let dir = n1.cross(n2);
            if dir.norm() <= Tolerance::ANGULAR * 10.0 {
                let gap = (q.frame().origin() - p.frame().origin()).dot(n1);
                return if gap.abs() <= res {
                    SurfaceSurface::Coincident
                } else {
                    SurfaceSurface::Curves(Vec::new())
                };
            }
            let dir = dir.normalized().expect("checked non-zero");
            // The point on both planes nearest the first plane's origin.
            let (d1, d2) = (
                n1.dot(p.frame().origin().to_vec()),
                n2.dot(q.frame().origin().to_vec()),
            );
            let n12 = n1.dot(n2);
            let det = 1.0 - n12 * n12;
            let (c1, c2) = ((d1 - d2 * n12) / det, (d2 - d1 * n12) / det);
            let point = n1 * c1 + n2 * c2;
            let origin = Point3::new(point.x, point.y, point.z);
            match Curve::line(tol, origin, dir) {
                Ok(line) => SurfaceSurface::Curves(vec![line]),
                Err(_) => SurfaceSurface::Curves(Vec::new()),
            }
        }
        (Surface::Cylinder(c1), Surface::Cylinder(c2))
            if let Some(curves) = crossing_cylinders(tol, c1, c2) =>
        {
            SurfaceSurface::Curves(curves)
        }
        (Surface::Plane(p), Surface::Cylinder(c)) | (Surface::Cylinder(c), Surface::Plane(p)) => {
            let n = p.frame().z();
            let f = c.frame();
            let r = c.radius();
            if parallel(n, f.z()) {
                // A circle across the axis, in the cylinder's own frame so
                // that its parameter matches the cylinder's.
                let height = (p.frame().origin() - f.origin()).dot(n) / f.z().dot(n);
                let centre = f.origin() + f.z() * height;
                let frame = Frame3::new(centre, f.z(), f.x()).expect("a frame's axes");
                return match Curve::circle(tol, frame, r) {
                    Ok(circle) => SurfaceSurface::Curves(vec![circle]),
                    Err(_) => SurfaceSurface::Curves(Vec::new()),
                };
            }
            let cos = n.dot(f.z());
            if cos.abs() > Tolerance::ANGULAR * 10.0 {
                // An ellipse, centred where the axis meets the plane, with
                // its major axis along the axis's shadow on the plane.
                let height = (p.frame().origin() - f.origin()).dot(n) / cos;
                let centre = f.origin() + f.z() * height;
                let Some(frame) = Frame3::new(centre, n, f.z() - n * cos) else {
                    return SurfaceSurface::Unsupported;
                };
                return match Curve::ellipse(tol, frame, r / cos.abs(), r) {
                    Ok(e) => SurfaceSurface::Curves(vec![e]),
                    Err(_) => SurfaceSurface::Unsupported,
                };
            }
            // The axis is parallel to the plane: lines along the axis.
            let foot = f.origin() - n * (f.origin() - p.frame().origin()).dot(n);
            let d = (f.origin() - p.frame().origin()).dot(n).abs();
            if d > r + res {
                return SurfaceSurface::Curves(Vec::new());
            }
            let across = n.cross(f.z());
            let half = scalar::sqrt((r * r - d * d).max(0.0));
            let offsets: Vec<f64> = if half <= res {
                vec![0.0]
            } else {
                vec![-half, half]
            };
            SurfaceSurface::Curves(
                offsets
                    .into_iter()
                    .filter_map(|o| Curve::line(tol, foot + across * o, f.z()).ok())
                    .collect(),
            )
        }
        (Surface::Cylinder(c1), Surface::Cylinder(c2)) => {
            let (f1, f2) = (c1.frame(), c2.frame());
            if !parallel(f1.z(), f2.z()) {
                return SurfaceSurface::Unsupported;
            }
            let [x, y, _] = f1.to_local(f2.origin());
            let d = scalar::sqrt(x * x + y * y);
            let (r1, r2) = (c1.radius(), c2.radius());
            if d <= res {
                return if (r1 - r2).abs() <= res {
                    SurfaceSurface::Coincident
                } else {
                    SurfaceSurface::Curves(Vec::new())
                };
            }
            let axis2 = f1.to_world(x, y, 0.0);
            SurfaceSurface::Curves(
                circle_circle(f1, r1, axis2, r2, res)
                    .into_iter()
                    .filter_map(|p| Curve::line(tol, p, f1.z()).ok())
                    .collect(),
            )
        }
        (Surface::Plane(p), s) | (s, Surface::Plane(p)) => plane_revolution(tol, p, s),
        _ => revolution_pair(tol, a, b),
    }
}

/// A surface's meridian: its section by a half-plane through its axis,
/// in coordinates `(ρ, z)` of distance from the axis and height along it.
#[derive(Debug, Clone, Copy)]
enum Meridian {
    /// The line through `p` in unit direction `d`.
    Line { p: [f64; 2], d: [f64; 2] },
    /// The circle about `c` of radius `r`.
    Circle { c: [f64; 2], r: f64 },
}

/// A surface of revolution's axis, as its frame's Z, and meridian.
fn revolution(s: &Surface) -> Option<(Frame3, Meridian)> {
    match s {
        Surface::Plane(_) | Surface::Nurbs(_) => None,
        Surface::Cylinder(c) => Some((
            *c.frame(),
            Meridian::Line {
                p: [c.radius(), 0.0],
                d: [0.0, 1.0],
            },
        )),
        Surface::Cone(c) => {
            let (sin, cos) = scalar::sin_cos(c.half_angle());
            Some((
                *c.frame(),
                Meridian::Line {
                    p: [c.radius(), 0.0],
                    d: [sin, cos],
                },
            ))
        }
        Surface::Sphere(s) => Some((
            *s.frame(),
            Meridian::Circle {
                c: [0.0, 0.0],
                r: s.radius(),
            },
        )),
        Surface::Torus(t) => Some((
            *t.frame(),
            Meridian::Circle {
                c: [t.major_radius(), 0.0],
                r: t.minor_radius(),
            },
        )),
    }
}

/// Where two meridians in one half-plane meet, off the axis; `None` if
/// they coincide.
fn meet(a: Meridian, b: Meridian, res: f64) -> Option<Vec<[f64; 2]>> {
    let points = match (a, b) {
        (Meridian::Line { p, d }, Meridian::Line { p: q, d: e }) => {
            let cross = d[0] * e[1] - d[1] * e[0];
            let w = [q[0] - p[0], q[1] - p[1]];
            if cross.abs() <= Tolerance::ANGULAR * 10.0 {
                if (w[0] * d[1] - w[1] * d[0]).abs() <= res {
                    return None;
                }
                Vec::new()
            } else {
                let t = (w[0] * e[1] - w[1] * e[0]) / cross;
                vec![[p[0] + t * d[0], p[1] + t * d[1]]]
            }
        }
        (Meridian::Line { p, d }, Meridian::Circle { c, r })
        | (Meridian::Circle { c, r }, Meridian::Line { p, d }) => {
            let w = [p[0] - c[0], p[1] - c[1]];
            quadratic(
                1.0,
                2.0 * (w[0] * d[0] + w[1] * d[1]),
                w[0] * w[0] + w[1] * w[1] - r * r,
                res,
            )
            .into_iter()
            .map(|t| [p[0] + t * d[0], p[1] + t * d[1]])
            .collect()
        }
        (Meridian::Circle { c, r }, Meridian::Circle { c: k, r: s }) => {
            let (dx, dy) = (k[0] - c[0], k[1] - c[1]);
            let d = scalar::sqrt(dx * dx + dy * dy);
            if d <= res {
                if (r - s).abs() <= res {
                    return None;
                }
                Vec::new()
            } else if d > r + s + res || d < (r - s).abs() - res {
                Vec::new()
            } else {
                let (ex, ey) = (dx / d, dy / d);
                let along = (d * d + r * r - s * s) / (2.0 * d);
                let h2 = r * r - along * along;
                let (bx, by) = (c[0] + ex * along, c[1] + ey * along);
                if h2 <= res * res {
                    vec![[bx, by]]
                } else {
                    let h = scalar::sqrt(h2);
                    vec![[bx - ey * h, by + ex * h], [bx + ey * h, by - ex * h]]
                }
            }
        }
    };
    Some(points.into_iter().filter(|q| q[0] > res).collect())
}

/// The circles about the axis of `f` through the meridian points `points`.
fn circles(tol: &Tolerance, f: &Frame3, points: Option<Vec<[f64; 2]>>) -> SurfaceSurface {
    let Some(points) = points else {
        return SurfaceSurface::Coincident;
    };
    SurfaceSurface::Curves(
        points
            .into_iter()
            .filter_map(|[rho, z]| {
                let frame = Frame3::new(f.origin() + f.z() * z, f.z(), f.x())?;
                Curve::circle(tol, frame, rho).ok()
            })
            .collect(),
    )
}

/// A unit vector square to `n`, or none if `n` has no direction.
fn any_perpendicular(n: Vec3) -> Option<Vec3> {
    let helper = if n.x.abs() < 0.6 { Vec3::X } else { Vec3::Y };
    n.cross(helper).normalized()
}

/// Where a plane meets a cone, sphere or torus.
fn plane_revolution(tol: &Tolerance, p: &mogambo_geometry::Plane, s: &Surface) -> SurfaceSurface {
    let res = tol.resolution();
    let (n, o) = (p.frame().z(), p.frame().origin());
    if let Surface::Sphere(sp) = s {
        // Every plane is across some axis of a sphere.
        let c = sp.frame().origin();
        let h = (c - o).dot(n);
        let rho = scalar::sqrt((sp.radius() * sp.radius() - h * h).max(0.0));
        if h.abs() >= sp.radius() || rho <= res {
            return SurfaceSurface::Curves(Vec::new());
        }
        let Some(frame) = any_perpendicular(n).and_then(|x| Frame3::new(c - n * h, n, x)) else {
            return SurfaceSurface::Unsupported;
        };
        return match Curve::circle(tol, frame, rho) {
            Ok(k) => SurfaceSurface::Curves(vec![k]),
            Err(_) => SurfaceSurface::Curves(Vec::new()),
        };
    }
    let Some((f, m)) = revolution(s) else {
        return SurfaceSurface::Unsupported;
    };
    let z = f.z();
    if parallel(n, z) {
        let h = (o - f.origin()).dot(z);
        let across = Meridian::Line {
            p: [0.0, h],
            d: [1.0, 0.0],
        };
        return circles(tol, &f, meet(m, across, res));
    }
    if n.dot(z).abs() <= Tolerance::ANGULAR * 10.0 && (f.origin() - o).dot(n).abs() <= res {
        // The plane holds the axis: the meridian lies in it on either side.
        let e = n.cross(z).normalized().expect("perpendicular unit vectors");
        let mut curves = Vec::new();
        for side in [1.0, -1.0] {
            let at = |rho: f64, h: f64| f.origin() + e * (side * rho) + z * h;
            let made = match m {
                Meridian::Line { p, d } => {
                    Curve::line(tol, at(p[0], p[1]), e * (side * d[0]) + z * d[1])
                }
                Meridian::Circle { c, r } => match Frame3::new(at(c[0], c[1]), n, e) {
                    Some(frame) => Curve::circle(tol, frame, r),
                    None => return SurfaceSurface::Unsupported,
                },
            };
            if let Ok(curve) = made {
                curves.push(curve);
            }
        }
        return SurfaceSurface::Curves(curves);
    }
    SurfaceSurface::Unsupported
}

/// Where two curved surfaces that share an axis meet. A sphere shares any
/// axis through its centre.
fn revolution_pair(tol: &Tolerance, a: &Surface, b: &Surface) -> SurfaceSurface {
    let res = tol.resolution();
    let (base, other) = match (a, b) {
        (Surface::Sphere(_), x) if !matches!(x, Surface::Sphere(_)) => (b, a),
        _ => (a, b),
    };
    let (f, m) = match (base, other) {
        (Surface::Sphere(x), Surface::Sphere(y)) => {
            let (ca, cb) = (x.frame().origin(), y.frame().origin());
            if ca.distance(cb) <= res {
                return if (x.radius() - y.radius()).abs() <= res {
                    SurfaceSurface::Coincident
                } else {
                    SurfaceSurface::Curves(Vec::new())
                };
            }
            let dir = (cb - ca).normalized().expect("distinct centres");
            let Some(frame) = any_perpendicular(dir).and_then(|x| Frame3::new(ca, dir, x)) else {
                return SurfaceSurface::Unsupported;
            };
            (
                frame,
                Meridian::Circle {
                    c: [0.0, 0.0],
                    r: x.radius(),
                },
            )
        }
        _ => match revolution(base) {
            Some(r) => r,
            None => return SurfaceSurface::Unsupported,
        },
    };
    let on_axis = |p: Point3| {
        let [x, y, h] = f.to_local(p);
        (scalar::sqrt(x * x + y * y) <= res).then_some(h)
    };
    let theirs = if let Surface::Sphere(s) = other {
        let Some(h) = on_axis(s.frame().origin()) else {
            return SurfaceSurface::Unsupported;
        };
        Meridian::Circle {
            c: [0.0, h],
            r: s.radius(),
        }
    } else {
        let Some((g, mo)) = revolution(other) else {
            return SurfaceSurface::Unsupported;
        };
        let Some(h) = on_axis(g.origin()).filter(|_| parallel(f.z(), g.z())) else {
            return SurfaceSurface::Unsupported;
        };
        let sign = f.z().dot(g.z()).signum();
        match mo {
            Meridian::Line { p, d } => Meridian::Line {
                p: [p[0], h + sign * p[1]],
                d: [d[0], sign * d[1]],
            },
            Meridian::Circle { c, r } => Meridian::Circle {
                c: [c[0], h + sign * c[1]],
                r,
            },
        }
    };
    circles(tol, &f, meet(m, theirs, res))
}

/// Signed distance from `p` to the surface, positive on the side its
/// natural normal points to.
pub(crate) fn signed_distance(p: Point3, surface: &Surface) -> f64 {
    match surface {
        Surface::Nurbs(n) => {
            // The distance to the closest point, on the side the normal
            // there points to.
            let (u, v) = n.closest_parameters(p);
            let r = p - n.point(u, v);
            let d = r.norm();
            if r.dot(n.normal(u, v)) < 0.0 { -d } else { d }
        }
        Surface::Plane(pl) => pl.frame().to_local(p)[2],
        Surface::Cylinder(c) => {
            let [x, y, _] = c.frame().to_local(p);
            scalar::sqrt(x * x + y * y) - c.radius()
        }
        Surface::Cone(c) => {
            let [x, y, z] = c.frame().to_local(p);
            let rho = scalar::sqrt(x * x + y * y);
            let (sin, cos) = scalar::sin_cos(c.half_angle());
            let h = z - c.apex_v();
            if rho * sin + h * cos >= 0.0 {
                rho * cos - h * sin
            } else {
                // Beyond the apex, which is the nearest point.
                scalar::sqrt(rho * rho + h * h)
            }
        }
        Surface::Sphere(s) => {
            let [x, y, z] = s.frame().to_local(p);
            scalar::sqrt(x * x + y * y + z * z) - s.radius()
        }
        Surface::Torus(t) => {
            let [x, y, z] = t.frame().to_local(p);
            let rho = scalar::sqrt(x * x + y * y) - t.major_radius();
            scalar::sqrt(rho * rho + z * z) - t.minor_radius()
        }
    }
}

/// The surface's frame, and a length that brings its size to about one so
/// that the polynomials below are well scaled.
fn local(surface: &Surface) -> (Frame3, f64) {
    match surface {
        Surface::Plane(p) => (*p.frame(), 1.0),
        Surface::Cylinder(c) => (*c.frame(), c.radius()),
        Surface::Cone(c) => (*c.frame(), if c.radius() > 0.0 { c.radius() } else { 1.0 }),
        Surface::Sphere(s) => (*s.frame(), s.radius()),
        Surface::Torus(t) => (*t.frame(), t.major_radius()),
        Surface::Nurbs(_) => (Frame3::WORLD, 1.0),
    }
}

/// The surface's equation with each local coordinate, divided by `l`,
/// given as a ratio of polynomials `x/w`, `y/w`, `z/w`: zero where the
/// curve those coordinates trace meets the surface. The cone's equation
/// includes its other nappe, and the caller discards points there.
fn implicit(surface: &Surface, l: f64, [x, y, z, w]: &[Vec<f64>; 4]) -> Vec<f64> {
    let sq = |a: &[f64]| poly::mul(a, a);
    let rho2 = poly::add(&sq(x), &sq(y));
    match surface {
        Surface::Nurbs(_) => unreachable!("NURBS surfaces are sampled, not solved"),
        Surface::Plane(_) => z.clone(),
        Surface::Cylinder(c) => {
            let r = c.radius() / l;
            poly::sub(&rho2, &poly::scale(&sq(w), r * r))
        }
        Surface::Cone(c) => {
            let (sin, cos) = scalar::sin_cos(c.half_angle());
            let g = poly::add(&poly::scale(w, c.radius() / l), &poly::scale(z, sin / cos));
            poly::sub(&rho2, &sq(&g))
        }
        Surface::Sphere(s) => {
            let r = s.radius() / l;
            poly::sub(&poly::add(&rho2, &sq(z)), &poly::scale(&sq(w), r * r))
        }
        Surface::Torus(t) => {
            let (big, a) = (t.major_radius() / l, t.minor_radius() / l);
            let s = poly::add(
                &poly::add(&rho2, &sq(z)),
                &poly::scale(&sq(w), big * big - a * a),
            );
            poly::sub(
                &sq(&s),
                &poly::scale(&poly::mul(&sq(w), &rho2), 4.0 * big * big),
            )
        }
    }
}

/// A stretch of a curve written as polynomials in a parameter `s` on
/// `[lo, hi]`. Lines use their own parameter. Conics use `s = tan(θ/2)`
/// with `θ = t − offset`, in two charts each covering half a turn, so `s`
/// stays within `[-1, 1]` and nothing runs off to infinity.
struct Chart {
    coords: [Vec<f64>; 4],
    lo: f64,
    hi: f64,
    offset: Option<f64>,
}

impl Chart {
    fn param(&self, s: f64) -> f64 {
        match self.offset {
            None => s,
            Some(o) => 2.0 * scalar::atan(s) + o,
        }
    }
}

fn charts(curve: &Curve, range: (f64, f64), f: &Frame3, l: f64) -> Vec<Chart> {
    let point = |p: Point3| f.to_local(p).map(|k| k / l);
    let vector = |v: Vec3| f.vector_to_local(v).map(|k| k / l);
    let (frame, a, b) = match curve {
        Curve::Intersection(_) | Curve::Nurbs(_) => unreachable!("sampled, not charted"),
        Curve::Line(line) => {
            let (o, d) = (point(line.origin()), vector(line.direction()));
            let coord = |k: usize| vec![o[k], d[k]];
            return vec![Chart {
                coords: [coord(0), coord(1), coord(2), vec![1.0]],
                lo: range.0,
                hi: range.1,
                offset: None,
            }];
        }
        Curve::Circle(c) => (c.frame(), c.radius(), c.radius()),
        Curve::Ellipse(e) => (e.frame(), e.major_radius(), e.minor_radius()),
    };
    let c = point(frame.origin());
    let ax = vector(frame.x() * a);
    let by = vector(frame.y() * b);
    [(0.0, 1.0), (scalar::PI, -1.0)]
        .into_iter()
        .map(|(offset, sign)| {
            let coord =
                |k: usize| vec![c[k] + sign * ax[k], 2.0 * sign * by[k], c[k] - sign * ax[k]];
            Chart {
                coords: [coord(0), coord(1), coord(2), vec![1.0, 0.0, 1.0]],
                lo: -1.0,
                hi: 1.0,
                offset: Some(offset),
            }
        })
        .collect()
}

/// Newton's method on the distance to the surface, from a root of the
/// polynomial, for full precision. Steps are kept only while they help.
fn polish(curve: &Curve, surface: &Surface, mut t: f64) -> f64 {
    for _ in 0..8 {
        let d = curve.derivatives(t);
        let g = signed_distance(d.point, surface);
        let (u, v) = surface.closest_parameters(d.point);
        let slope = surface.normal(u, v).dot(d.first);
        if g == 0.0 || slope == 0.0 {
            break;
        }
        let next = t - g / slope;
        if !next.is_finite() || signed_distance(curve.point(next), surface).abs() >= g.abs() {
            break;
        }
        t = next;
    }
    t
}

/// The parameters in `range` (for a line; a closed curve is searched
/// whole) at which the curve meets the surface, each point once.
fn curve_roots(curve: &Curve, range: (f64, f64), surface: &Surface, res: f64) -> Vec<f64> {
    let (f, l) = local(surface);
    let g = |t: f64| signed_distance(curve.point(t), surface);
    let mut found = Vec::new();
    for chart in charts(curve, range, &f, l) {
        let p = implicit(surface, l, &chart.coords);
        let (roots, turns) = poly::crossings_and_turns(&p, chart.lo, chart.hi);
        for s in roots {
            let t = polish(curve, surface, chart.param(s));
            if g(t).abs() <= 10.0 * res {
                found.push(t);
            }
        }
        // Where the curve touches the surface without crossing it.
        for s in turns {
            let t = chart.param(s);
            if g(t).abs() <= res {
                found.push(t);
            }
        }
    }
    if let Some(p) = curve.period() {
        for t in &mut found {
            *t = t.rem_euclid(p);
        }
    }
    found.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for t in found {
        let p = curve.point(t);
        if out.iter().all(|&u| curve.point(u).distance(p) > 10.0 * res) {
            out.push(t);
        }
    }
    out
}

/// Where any curve meets any surface: from the roots of the surface's
/// equation along the curve.
fn general_curve_surface(
    curve: &Curve,
    range: (f64, f64),
    surface: &Surface,
    res: f64,
) -> CurveSurface {
    let (lo, hi) = match curve.period() {
        Some(p) => (0.0, p),
        None => {
            let pad = 1e-3 * (range.1 - range.0).abs() + 10.0 * res;
            (range.0.min(range.1) - pad, range.0.max(range.1) + pad)
        }
    };
    let lies_in = (0..=8).all(|k| {
        let t = lo + (hi - lo) * f64::from(k) / 8.0;
        signed_distance(curve.point(t), surface).abs() <= res
    });
    if lies_in {
        return CurveSurface::Contained;
    }
    if matches!(curve, Curve::Intersection(_) | Curve::Nurbs(_))
        || matches!(surface, Surface::Nurbs(_))
    {
        return CurveSurface::Points(sampled_roots(curve, (lo, hi), surface, res));
    }
    CurveSurface::Points(curve_roots(curve, (lo, hi), surface, res))
}

/// The box around a NURBS surface's control points, which holds the
/// surface since its weights are positive.
fn control_box(n: &mogambo_geometry::NurbsSurface) -> ([f64; 3], [f64; 3]) {
    n.points().iter().fold(
        ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
        |(lo, hi), q| {
            let q = [q.x, q.y, q.z];
            (
                [lo[0].min(q[0]), lo[1].min(q[1]), lo[2].min(q[2])],
                [hi[0].max(q[0]), hi[1].max(q[1]), hi[2].max(q[2])],
            )
        },
    )
}

/// The distance from `p` to the box from `lo` to `hi`.
fn box_distance(p: Point3, lo: [f64; 3], hi: [f64; 3]) -> f64 {
    let gap = |k: usize, x: f64| (lo[k] - x).max(x - hi[k]).max(0.0);
    let (gx, gy, gz) = (gap(0, p.x), gap(1, p.y), gap(2, p.z));
    scalar::sqrt(gx * gx + gy * gy + gz * gz)
}

/// Where a curve with no polynomial form meets a surface: the signed
/// distance is sampled along each smooth piece, sign changes are bisected,
/// and close approaches are searched for a touch.
fn sampled_roots(curve: &Curve, (lo, hi): (f64, f64), surface: &Surface, res: f64) -> Vec<f64> {
    // A freeform surface can be crossed anywhere along a straight piece,
    // so it is sampled more finely.
    let per_piece: usize = match (curve, surface) {
        (_, Surface::Nurbs(_)) => 256,
        (Curve::Nurbs(n), _) => 16 * n.degree(),
        _ => 8,
    };
    let g = |t: f64| signed_distance(curve.point(t), surface);
    let mut cuts = vec![lo];
    cuts.extend(curve.breaks(lo, hi));
    cuts.push(hi);
    let mut ts = Vec::new();
    for w in cuts.windows(2) {
        for k in 0..per_piece {
            ts.push(w[0] + (w[1] - w[0]) * k as f64 / per_piece as f64);
        }
    }
    ts.push(hi);
    // Between neighbouring samples the curve stays within about the chord
    // of each. A freeform surface lies in the box of its control points,
    // so a step whose ends are both farther from that box than twice the
    // chord can neither cross nor touch it, and its distances are not
    // asked for: each is a projection.
    let points: Vec<Point3> = ts.iter().map(|&t| curve.point(t)).collect();
    let chord: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
    let bounds = match surface {
        Surface::Nurbs(n) => Some(control_box(n)),
        _ => None,
    };
    let far = |k: usize| {
        bounds.is_some_and(|(lo, hi)| {
            let margin = 2.0 * chord[k] + res;
            box_distance(points[k], lo, hi) > margin && box_distance(points[k + 1], lo, hi) > margin
        })
    };
    let skip: Vec<bool> = (0..chord.len()).map(far).collect();
    let values: Vec<f64> = (0..ts.len())
        .map(|k| {
            let needed = (k > 0 && !skip[k - 1]) || (k < skip.len() && !skip[k]);
            if needed { g(ts[k]) } else { f64::NAN }
        })
        .collect();
    let mut found = Vec::new();
    for k in 0..ts.len() - 1 {
        if skip[k] {
            continue;
        }
        let (a, b) = (values[k], values[k + 1]);
        if a == 0.0 {
            found.push(ts[k]);
        } else if (a < 0.0) != (b < 0.0) && b != 0.0 {
            let (mut x, mut y) = (ts[k], ts[k + 1]);
            for _ in 0..80 {
                let m = 0.5 * (x + y);
                if m == x || m == y {
                    break;
                }
                if (g(m) < 0.0) == (a < 0.0) {
                    x = m;
                } else {
                    y = m;
                }
            }
            // A change of sign is a crossing only where the curve is on the
            // surface: beside a freeform patch's edge the sign can change
            // without one.
            let t = polish(curve, surface, 0.5 * (x + y));
            if g(t).abs() <= 10.0 * res {
                found.push(t);
            }
        }
        // A close approach without a crossing may be a touch, unless the
        // curve is too far away anywhere near this sample to reach it.
        if k > 0
            && !values[k - 1].is_nan()
            && a.abs() <= 2.0 * chord[k - 1].max(chord[k]) + res
            && (values[k - 1] < 0.0) == (a < 0.0)
            && (b < 0.0) == (a < 0.0)
            && a.abs() <= a.abs().min(values[k - 1].abs()).min(b.abs())
        {
            let (mut x, mut y) = (ts[k - 1], ts[k + 1]);
            for _ in 0..100 {
                let (m1, m2) = (x + (y - x) / 3.0, y - (y - x) / 3.0);
                if g(m1).abs() < g(m2).abs() {
                    y = m2;
                } else {
                    x = m1;
                }
            }
            let t = 0.5 * (x + y);
            if g(t).abs() <= res {
                found.push(t);
            }
        }
    }
    if values[values.len() - 1] == 0.0 {
        found.push(hi);
    }
    if let Some(p) = curve.period() {
        for t in &mut found {
            *t = t.rem_euclid(p);
        }
    }
    found.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for t in found {
        let p = curve.point(t);
        if out.iter().all(|&u| curve.point(u).distance(p) > 10.0 * res) {
            out.push(t);
        }
    }
    out
}

/// Distances `t` in `(0, max_t]` along the ray from `o` in unit direction
/// `d` at which it meets `surface`, with the cosine of the angle to the
/// surface normal at each.
pub(crate) fn ray_surface(
    o: Point3,
    d: Vec3,
    surface: &Surface,
    max_t: f64,
    res: f64,
) -> Vec<(f64, f64)> {
    match surface {
        Surface::Plane(p) => {
            let n = p.frame().z();
            let along = d.dot(n);
            if along == 0.0 {
                return Vec::new();
            }
            let t = (p.frame().origin() - o).dot(n) / along;
            vec![(t, along)]
        }
        Surface::Cylinder(c) => {
            let f = c.frame();
            let [ox, oy, _] = f.to_local(o);
            let [dx, dy, _] = f.vector_to_local(d);
            let a = dx * dx + dy * dy;
            if a == 0.0 {
                return Vec::new();
            }
            let b = 2.0 * (ox * dx + oy * dy);
            let cc = ox * ox + oy * oy - c.radius() * c.radius();
            let disc = b * b - 4.0 * a * cc;
            if disc < 0.0 {
                return Vec::new();
            }
            let s = scalar::sqrt(disc);
            let mut hits = Vec::new();
            for t in [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)] {
                let (px, py) = (ox + t * dx, oy + t * dy);
                let cos = (px * dx + py * dy) / c.radius();
                hits.push((t, cos));
            }
            hits
        }
        _ => {
            let Ok(line) = Curve::line(&Tolerance::default(), o, d) else {
                return Vec::new();
            };
            let roots = if matches!(surface, Surface::Nurbs(_)) {
                sampled_roots(&line, (0.0, max_t), surface, res)
            } else {
                curve_roots(&line, (0.0, max_t), surface, res)
            };
            roots
                .into_iter()
                .map(|t| {
                    let p = line.point(t);
                    let (u, v) = surface.closest_parameters(p);
                    (t, surface.normal(u, v).dot(d))
                })
                .collect()
        }
    }
}

/// Distance from `p` to `surface`.
pub(crate) fn surface_distance(p: Point3, surface: &Surface) -> f64 {
    signed_distance(p, surface).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_crosses_an_oblique_plane_twice() {
        let tol = Tolerance::default();
        let circle = Curve::circle(&tol, Frame3::WORLD, 2.0).unwrap();
        let plane = Surface::plane(
            &tol,
            Frame3::new(
                Point3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 1.0),
                Vec3::Y,
            )
            .unwrap(),
        )
        .unwrap();
        let CurveSurface::Points(ts) = curve_surface(&tol, &circle, (0.0, TAU), &plane) else {
            panic!()
        };
        assert_eq!(ts.len(), 2);
        for t in ts {
            assert!((circle.point(t).x - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn a_plane_across_a_cylinder_gives_a_circle_in_its_frame() {
        let tol = Tolerance::default();
        let cyl = Surface::cylinder(&tol, Frame3::WORLD, 3.0).unwrap();
        let plane = Surface::plane(
            &tol,
            Frame3::new(Point3::new(0.0, 0.0, 5.0), -Vec3::Z, Vec3::X).unwrap(),
        )
        .unwrap();
        let SurfaceSurface::Curves(c) = surface_surface(&tol, &plane, &cyl) else {
            panic!()
        };
        let Curve::Circle(k) = c[0] else { panic!() };
        assert_eq!(k.frame().origin(), Point3::new(0.0, 0.0, 5.0));
        assert_eq!(k.frame().z(), Vec3::Z);
    }
}
