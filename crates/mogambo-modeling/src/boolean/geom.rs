//! The geometric questions booleans ask: where curves meet surfaces, where
//! surfaces meet each other, where rays meet surfaces.
//!
//! Every answer is exact for the analytic cases handled. Cases not yet
//! handled say so; nothing is approximated.

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar};

/// Where a curve meets a surface.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CurveSurface {
    /// The curve crosses or touches the surface at these parameters.
    Points(Vec<f64>),
    /// The curve lies in the surface.
    Contained,
    /// Not handled yet.
    Unsupported,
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
pub(crate) fn curve_surface(tol: &Tolerance, curve: &Curve, surface: &Surface) -> CurveSurface {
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
                return CurveSurface::Unsupported;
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
        _ => CurveSurface::Unsupported,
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
    let wrap = |t: f64| t.rem_euclid(mogambo_geometry::TAU);
    if (ratio.abs() - 1.0).abs() * amp <= res {
        let base = if ratio > 0.0 { 0.0 } else { scalar::PI };
        return vec![wrap(phi + base)];
    }
    let delta = scalar::acos(ratio.clamp(-1.0, 1.0));
    let mut roots = vec![wrap(phi + delta), wrap(phi - delta)];
    roots.sort_by(f64::total_cmp);
    roots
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
            if n.dot(f.z()).abs() > Tolerance::ANGULAR * 10.0 {
                // An ellipse.
                return SurfaceSurface::Unsupported;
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
        _ => SurfaceSurface::Unsupported,
    }
}

/// Distances `t > 0` along the ray from `o` in unit direction `d` at which
/// it meets `surface`, with the cosine of the angle to the surface normal
/// at each. `None` if the surface type is not handled.
pub(crate) fn ray_surface(o: Point3, d: Vec3, surface: &Surface) -> Option<Vec<(f64, f64)>> {
    match surface {
        Surface::Plane(p) => {
            let n = p.frame().z();
            let along = d.dot(n);
            if along == 0.0 {
                return Some(Vec::new());
            }
            let t = (p.frame().origin() - o).dot(n) / along;
            Some(vec![(t, along)])
        }
        Surface::Cylinder(c) => {
            let f = c.frame();
            let [ox, oy, _] = f.to_local(o);
            let [dx, dy, _] = f.vector_to_local(d);
            let a = dx * dx + dy * dy;
            if a == 0.0 {
                return Some(Vec::new());
            }
            let b = 2.0 * (ox * dx + oy * dy);
            let cc = ox * ox + oy * oy - c.radius() * c.radius();
            let disc = b * b - 4.0 * a * cc;
            if disc < 0.0 {
                return Some(Vec::new());
            }
            let s = scalar::sqrt(disc);
            let mut hits = Vec::new();
            for t in [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)] {
                let (px, py) = (ox + t * dx, oy + t * dy);
                let cos = (px * dx + py * dy) / c.radius();
                hits.push((t, cos));
            }
            Some(hits)
        }
        _ => None,
    }
}

/// Distance from `p` to `surface`, for the surfaces booleans handle.
pub(crate) fn surface_distance(p: Point3, surface: &Surface) -> Option<f64> {
    match surface {
        Surface::Plane(pl) => Some(pl.frame().to_local(p)[2].abs()),
        Surface::Cylinder(c) => {
            let [x, y, _] = c.frame().to_local(p);
            Some((scalar::sqrt(x * x + y * y) - c.radius()).abs())
        }
        _ => None,
    }
}

/// True if the surface type is one booleans handle.
pub(crate) fn supported(surface: &Surface) -> bool {
    matches!(surface, Surface::Plane(_) | Surface::Cylinder(_))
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
        let CurveSurface::Points(ts) = curve_surface(&tol, &circle, &plane) else {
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
