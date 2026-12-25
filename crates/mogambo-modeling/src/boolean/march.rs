//! Intersection curves of surfaces that have no closed form, traced by
//! marching along both surfaces at once.
//!
//! Two steps, both inside a box that holds the two faces concerned:
//!
//! 1. **Finding every branch.** One surface's parameters are searched by
//!    subdivision. The other surface's signed distance changes by no more
//!    than the distance moved, so a cell whose centre lies further from
//!    the other surface than the cell's own reach holds no intersection
//!    and is dropped. Cells that remain are subdivided down to a small
//!    size, and a point on the intersection is found in each by bisection.
//!    A branch is missed only if it is a closed loop smaller than the
//!    smallest cell, which means the surfaces almost touch.
//! 2. **Tracing a branch.** From a point on both surfaces, step along the
//!    cross product of their normals and return to both surfaces by
//!    Newton's method. A step is kept only if the cubic through its ends
//!    stays within a small fraction of the resolution of the true
//!    intersection at its middle, and the direction turns little;
//!    otherwise it is halved. Tracing ends when the curve leaves the box
//!    or closes on itself.
//!
//! Where the surfaces meet tangentially the direction is undefined. Such
//! cases are refused rather than guessed.

use mogambo_geometry::{Curve, Surface, TAU};
use mogambo_math::{Point3, Tolerance, Vec3, scalar};

use super::geom::signed_distance;

/// The box to trace in, as its low and high corners.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Region {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

impl Region {
    fn diagonal(&self) -> f64 {
        let d: f64 = (0..3)
            .map(|k| {
                let e = self.hi[k] - self.lo[k];
                e * e
            })
            .sum();
        scalar::sqrt(d)
    }

    /// How far `p` lies outside the box, or zero inside it.
    fn outside(&self, p: Point3) -> f64 {
        let c = p.to_array();
        let d: f64 = (0..3)
            .map(|k| {
                let e = (self.lo[k] - c[k]).max(c[k] - self.hi[k]).max(0.0);
                e * e
            })
            .sum();
        scalar::sqrt(d)
    }
}

/// The intersection of `a` and `b` inside `region`, or `None` if it cannot
/// be traced reliably, such as where the surfaces meet tangentially.
pub(crate) fn intersect(
    tol: &Tolerance,
    a: &Surface,
    b: &Surface,
    region: Region,
) -> Option<Vec<Curve>> {
    let res = tol.resolution();
    let extent = region.diagonal();
    if !(extent.is_finite() && extent > 0.0) {
        return Some(Vec::new());
    }
    let tracer = Tracer {
        a,
        b,
        res,
        region,
        fit: 0.01 * res,
        hmin: res,
        hmax: extent / 8.0,
    };
    let seeds = seeds(a, b, region, res, (extent / 256.0).max(100.0 * res))?;
    let mut traced: Vec<Traced> = Vec::new();
    for seed in seeds {
        // A seed on the edge of a freeform surface's domain is on the
        // boundary of every face on it, which the edges of those faces
        // account for; a branch that crosses that edge has seeds inside
        // too. Tracing from each such seed would end at once, and where
        // the surfaces meet along the edge there are hundreds of them.
        if at_domain_edge(seed, a).is_some() || at_domain_edge(seed, b).is_some() {
            continue;
        }
        if traced.iter().any(|t| t.near(seed, 100.0 * res)) {
            continue;
        }
        let t = tracer.trace(seed)?;
        traced.push(t);
    }
    let mut curves = Vec::with_capacity(traced.len());
    for t in traced {
        if t.points.len() < 2 {
            continue;
        }
        curves.push(
            Curve::intersection(tol, [a.clone(), b.clone()], t.points, t.tangents, t.closed)
                .ok()?,
        );
    }
    Some(curves)
}

/// The signed distance to `s` and its gradient, a unit vector; `None` where
/// the gradient is undefined, on an axis or at a centre.
fn distance_and_gradient(p: Point3, s: &Surface) -> Option<(f64, Vec3)> {
    distance_and_gradient_from(p, s, &mut None)
}

/// The same, going on from where the nearest point of a spline surface
/// was last found, and leaving where it is found now. Searching the whole
/// surface for it is nearly all the work there is here, and a point that
/// has moved a little has its nearest place beside the last.
fn distance_and_gradient_from(
    p: Point3,
    s: &Surface,
    last: &mut Option<(f64, f64)>,
) -> Option<(f64, Vec3)> {
    // On a spline surface both come from the nearest point: it is found
    // once for the two.
    if let Surface::Nurbs(n) = s {
        let (u, v) = match *last {
            Some(near) => n.nearest_from(p, near),
            None => n.closest_parameters(p),
        };
        *last = Some((u, v));
        let g = n.normal(u, v);
        if g.norm() == 0.0 {
            return None;
        }
        let r = p - n.point(u, v);
        let d = r.norm();
        return Some((if r.dot(g) < 0.0 { -d } else { d }, g));
    }
    let d = signed_distance(p, s);
    let g = match s {
        Surface::Nurbs(_) => return None,
        Surface::Plane(pl) => pl.frame().z(),
        Surface::Cylinder(c) => {
            let [x, y, _] = c.frame().to_local(p);
            let rho = scalar::sqrt(x * x + y * y);
            if rho == 0.0 {
                return None;
            }
            c.frame().vector_to_world(x / rho, y / rho, 0.0)
        }
        Surface::Cone(c) => {
            let [x, y, z] = c.frame().to_local(p);
            let rho = scalar::sqrt(x * x + y * y);
            let (sin, cos) = scalar::sin_cos(c.half_angle());
            let h = z - c.apex_v();
            if rho * sin + h * cos >= 0.0 {
                if rho == 0.0 {
                    return None;
                }
                c.frame()
                    .vector_to_world(cos * x / rho, cos * y / rho, -sin)
            } else {
                let n = scalar::sqrt(rho * rho + h * h);
                if n == 0.0 {
                    return None;
                }
                c.frame().vector_to_world(x / n, y / n, h / n)
            }
        }
        Surface::Sphere(sp) => {
            let [x, y, z] = sp.frame().to_local(p);
            let n = scalar::sqrt(x * x + y * y + z * z);
            if n == 0.0 {
                return None;
            }
            sp.frame().vector_to_world(x / n, y / n, z / n)
        }
        Surface::Torus(t) => {
            let [x, y, z] = t.frame().to_local(p);
            let rho = scalar::sqrt(x * x + y * y);
            let q = rho - t.major_radius();
            let n = scalar::sqrt(q * q + z * z);
            if rho == 0.0 || n == 0.0 {
                return None;
            }
            t.frame()
                .vector_to_world(q / n * x / rho, q / n * y / rho, z / n)
        }
    };
    Some((d, g))
}

/// Below this sine of the angle between the normals the surfaces are
/// treated as tangent where they meet.
const TANGENT: f64 = 1e-6;

/// The point on both surfaces reached from `p` by Newton's method on the
/// two distances, each step the shortest that zeroes both linearised.
fn project(p: Point3, a: &Surface, b: &Surface, res: f64) -> Option<Point3> {
    let mut p = p;
    let eps = 1e-3 * res;
    // Each step moves the point a little: its place on each surface is
    // gone on to from the last, after the first is searched for. A point
    // found to be within `eps` of a place on a surface is on the surface,
    // whichever place it is.
    let (mut on_a, mut on_b) = (None, None);
    for _ in 0..40 {
        let (da, ga) = distance_and_gradient_from(p, a, &mut on_a)?;
        let (db, gb) = distance_and_gradient_from(p, b, &mut on_b)?;
        if da.abs() <= eps && db.abs() <= eps {
            return Some(p);
        }
        let c = ga.dot(gb);
        let det = 1.0 - c * c;
        if det <= TANGENT * TANGENT {
            return None;
        }
        let x = (-da + c * db) / det;
        let y = (-db + c * da) / det;
        p = p + ga * x + gb * y;
        if !p.is_finite() {
            return None;
        }
    }
    None
}

/// The direction of the intersection at `p`: the cross product of the
/// normals, in the order of the surfaces.
fn tangent(p: Point3, a: &Surface, b: &Surface) -> Option<Vec3> {
    let (_, ga) = distance_and_gradient(p, a)?;
    let (_, gb) = distance_and_gradient(p, b)?;
    let t = ga.cross(gb);
    if t.norm() <= TANGENT {
        return None;
    }
    t.normalized()
}

struct Traced {
    points: Vec<Point3>,
    tangents: Vec<Vec3>,
    closed: bool,
}

impl Traced {
    /// Whether `p` lies within `within` of the traced curve. Each cubic
    /// piece stays within its control points' distance of its chord, so
    /// the chord's distance less that bulge is a lower bound.
    fn near(&self, p: Point3, within: f64) -> bool {
        let n = self.points.len();
        let pieces = if self.closed { n } else { n - 1 };
        (0..pieces).any(|k| {
            let (a, b) = (self.points[k], self.points[(k + 1) % n]);
            let h = a.distance(b);
            let ta = self.tangents[k];
            let tb = self.tangents[(k + 1) % n];
            let c1 = a + ta * (h / 3.0);
            let c2 = b - tb * (h / 3.0);
            let bulge = segment_distance(c1, a, b).max(segment_distance(c2, a, b));
            segment_distance(p, a, b) - bulge <= within
        })
    }
}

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

struct Tracer<'a> {
    a: &'a Surface,
    b: &'a Surface,
    res: f64,
    region: Region,
    /// How far the cubic through a step may stray from the intersection.
    fit: f64,
    hmin: f64,
    hmax: f64,
}

/// The most points one branch may have before tracing gives up.
const MAX_POINTS: usize = 100_000;

impl Tracer<'_> {
    fn trace(&self, seed: Point3) -> Option<Traced> {
        let t0 = tangent(seed, self.a, self.b)?;
        let (fwd, fwd_t, closed) = self.march(seed, t0, 1.0)?;
        if closed {
            return Some(Traced {
                points: fwd,
                tangents: fwd_t,
                closed: true,
            });
        }
        let (back, back_t, _) = self.march(seed, t0, -1.0)?;
        let mut points: Vec<Point3> = back[1..].iter().rev().copied().collect();
        let mut tangents: Vec<Vec3> = back_t[1..].iter().rev().copied().collect();
        points.extend(fwd);
        tangents.extend(fwd_t);
        Some(Traced {
            points,
            tangents,
            closed: false,
        })
    }

    /// How far the cubic from `p` to `q`, leaving along `dp` and arriving
    /// along `dq` (unit, in the direction of travel), strays from the
    /// intersection at its middle; `None` if its middle cannot be brought
    /// back to both surfaces.
    fn misfit(&self, p: Point3, dp: Vec3, q: Point3, dq: Vec3) -> Option<f64> {
        let h = p.distance(q);
        let mid = p + (q - p) * 0.5 + (dp - dq) * (h / 8.0);
        let on = project(mid, self.a, self.b, self.res)?;
        Some(on.distance(mid))
    }

    /// Marches from `seed` along `sign` times the tangent until the curve
    /// leaves the region or returns to `seed`. Returns the points, their
    /// tangents (in the curve's own direction) and whether it closed.
    #[allow(clippy::type_complexity)]
    fn march(&self, seed: Point3, t0: Vec3, sign: f64) -> Option<(Vec<Point3>, Vec<Vec3>, bool)> {
        let mut points = vec![seed];
        let mut tangents = vec![t0];
        let mut h = (self.hmax / 8.0).max(self.hmin);
        let mut travelled = 0.0;
        loop {
            if points.len() > MAX_POINTS {
                return None;
            }
            let p = points[points.len() - 1];
            let t = tangents[tangents.len() - 1];
            let dir = t * sign;
            // Close the loop when the start is within reach ahead.
            if sign > 0.0 && points.len() > 2 {
                let back = seed - p;
                let dist = back.norm();
                if dist <= 1.5 * h && back.dot(dir) > 0.0 && travelled > 2.0 * dist {
                    let ok = self.misfit(p, dir, seed, t0).is_some_and(|m| m <= self.fit);
                    let turn = dir.dot(t0);
                    if ok && turn > 0.95 {
                        return Some((points, tangents, true));
                    }
                    h = (dist / 2.0).min(h);
                }
            }
            let guess = p + dir * h;
            let at_edge = beyond_domain(guess, self.a) || beyond_domain(guess, self.b);
            if h < self.hmin && !at_edge {
                return None;
            }
            // A freeform face lies inside its surface's parameter domain:
            // a curve reaching the domain's edge has left every face on it.
            // The step is shortened until the curve ends within the
            // resolution of the edge, where the face's corner can be.
            if at_edge {
                // Where the curve meets the edge: bisect along the step,
                // returning each trial to both surfaces.
                let (mut lo, mut hi) = (0.0, h);
                let mut end = None;
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    match project(p + dir * mid, self.a, self.b, self.res) {
                        Some(q) if !beyond_domain(q, self.a) && !beyond_domain(q, self.b) => {
                            lo = mid;
                            end = Some(q);
                        }
                        _ => hi = mid,
                    }
                }
                if let Some(q) = end
                    && let Some(tq) = tangent(q, self.a, self.b)
                {
                    let k = points.len();
                    if q.distance(p) > self.res {
                        points.push(q);
                        tangents.push(tq);
                    } else if k >= 2 && q.distance(points[k - 2]) > self.res {
                        points[k - 1] = q;
                        tangents[k - 1] = tq;
                    }
                }
                return Some((points, tangents, false));
            }
            let step = project(guess, self.a, self.b, self.res).and_then(|q| {
                let tq = tangent(q, self.a, self.b)?;
                let dq = tq * sign;
                let forward = (q - p).dot(dir) > 0.0;
                let close = q.distance(guess) <= 0.5 * h;
                let turn = dq.dot(dir) >= 0.95;
                if !(forward && close && turn) {
                    return Some(None);
                }
                let m = self.misfit(p, dir, q, dq)?;
                Some((m <= self.fit).then_some((q, tq, m)))
            });
            match step {
                None => {
                    // Not even the middle could be brought to both
                    // surfaces: try a shorter step before giving up.
                    h /= 2.0;
                }
                Some(None) => h /= 2.0,
                Some(Some((q, tq, m))) => {
                    travelled += p.distance(q);
                    points.push(q);
                    tangents.push(tq);
                    if self.region.outside(q) > 0.0 {
                        return Some((points, tangents, false));
                    }
                    if m < self.fit / 8.0 {
                        h = (h * 1.5).min(self.hmax);
                    }
                }
            }
        }
    }
}

/// True if `p` projects onto the edge of a NURBS surface's domain, so lies
/// beyond the surface rather than over it.
fn beyond_domain(p: Point3, s: &Surface) -> bool {
    let Surface::Nurbs(n) = s else { return false };
    let Some((u, v)) = at_domain_edge(p, s) else {
        return false;
    };
    // On the edge: beyond it only if not on the surface itself.
    n.point(u, v).distance(p) > 0.0 && signed_distance(p, s).abs() > 0.0 && {
        let d = n.derivatives(u, v);
        let r = p - d.point;
        // Moving off the edge, not off the surface's face.
        r.dot(d.du).abs() + r.dot(d.dv).abs() > 1e-9 * r.norm()
    }
}

/// The parameters `p` projects to on a NURBS surface, if they lie on the
/// edge of its domain.
fn at_domain_edge(p: Point3, s: &Surface) -> Option<(f64, f64)> {
    let Surface::Nurbs(n) = s else { return None };
    let (u, v) = n.closest_parameters(p);
    let ((u0, u1), (v0, v1)) = n.domain();
    let edge = |t: f64, lo: f64, hi: f64| t <= lo + 1e-9 * (hi - lo) || t >= hi - 1e-9 * (hi - lo);
    (edge(u, u0, u1) || edge(v, v0, v1)).then_some((u, v))
}

/// The parameter rectangle of `s` that can reach `region`, as
/// `([u0, u1], [v0, v1])`.
fn parameter_box(s: &Surface, region: Region) -> Option<([f64; 2], [f64; 2])> {
    let corners: Vec<Point3> = (0..8)
        .map(|k| {
            Point3::new(
                if k & 1 == 0 {
                    region.lo[0]
                } else {
                    region.hi[0]
                },
                if k & 2 == 0 {
                    region.lo[1]
                } else {
                    region.hi[1]
                },
                if k & 4 == 0 {
                    region.lo[2]
                } else {
                    region.hi[2]
                },
            )
        })
        .collect();
    let span = |f: &dyn Fn(Point3) -> f64| {
        corners
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &c| {
                let x = f(c);
                [lo.min(x), hi.max(x)]
            })
    };
    let half = scalar::PI / 2.0;
    match s {
        Surface::Plane(p) => Some((
            span(&|c| p.frame().to_local(c)[0]),
            span(&|c| p.frame().to_local(c)[1]),
        )),
        Surface::Cylinder(c) => Some(([0.0, TAU], span(&|q| c.frame().to_local(q)[2]))),
        Surface::Cone(c) => {
            let [lo, hi] = span(&|q| c.frame().to_local(q)[2]);
            let lo = lo.max(c.apex_v());
            (hi > lo).then_some(([0.0, TAU], [lo, hi]))
        }
        Surface::Sphere(_) => Some(([0.0, TAU], [-half, half])),
        Surface::Torus(_) => Some(([0.0, TAU], [0.0, TAU])),
        Surface::Nurbs(n) => {
            let ((u0, u1), (v0, v1)) = n.domain();
            Some(([u0, u1], [v0, v1]))
        }
    }
}

/// Bounds on how fast the surface moves with each parameter over
/// `v ∈ [v0, v1]`.
fn speeds(s: &Surface, v0: f64, v1: f64) -> (f64, f64) {
    match s {
        Surface::Plane(_) => (1.0, 1.0),
        Surface::Cylinder(c) => (c.radius(), 1.0),
        Surface::Cone(c) => {
            let (sin, cos) = scalar::sin_cos(c.half_angle());
            let tan = sin / cos;
            let r = (c.radius() + v0 * tan)
                .abs()
                .max((c.radius() + v1 * tan).abs());
            (r, 1.0 / cos)
        }
        Surface::Sphere(sp) => (sp.radius(), sp.radius()),
        Surface::Torus(t) => (t.major_radius() + t.minor_radius(), t.minor_radius()),
        Surface::Nurbs(n) => n.speed_bounds(),
    }
}

/// Points on both surfaces, at least one on every branch of their
/// intersection in `region` except loops smaller than `leaf`.
fn seeds(a: &Surface, b: &Surface, region: Region, res: f64, leaf: f64) -> Option<Vec<Point3>> {
    let Some(([u0, u1], [v0, v1])) = parameter_box(a, region) else {
        return Some(Vec::new());
    };
    if !(u1 > u0 && v1 > v0) {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    let mut stack = vec![(u0, u1, v0, v1)];
    let mut cells = 0usize;
    while let Some((ua, ub, va, vb)) = stack.pop() {
        cells += 1;
        if cells > 4_000_000 {
            return None;
        }
        let (uc, vc) = (0.5 * (ua + ub), 0.5 * (va + vb));
        let p = a.point(uc, vc);
        let (su, sv) = speeds(a, va, vb);
        let reach = 0.5 * ((ub - ua) * su + (vb - va) * sv);
        if region.outside(p) > reach {
            continue;
        }
        if signed_distance(p, b).abs() > reach {
            continue;
        }
        if reach > leaf {
            // Split the longer side, measured on the surface.
            if (ub - ua) * su >= (vb - va) * sv {
                stack.push((uc, ub, va, vb));
                stack.push((ua, uc, va, vb));
            } else {
                stack.push((ua, ub, vc, vb));
                stack.push((ua, ub, va, vc));
            }
            continue;
        }
        if let Some(s) = seed_in(a, b, (ua, ub, va, vb), res) {
            out.push(s);
        }
    }
    Some(out)
}

/// A point on both surfaces from a small cell of `a`'s parameters, if `b`'s
/// signed distance changes sign across the cell or nearly vanishes in it.
fn seed_in(
    a: &Surface,
    b: &Surface,
    (ua, ub, va, vb): (f64, f64, f64, f64),
    res: f64,
) -> Option<Point3> {
    let at = |i: usize, j: usize| {
        let u = ua + (ub - ua) * i as f64 / 2.0;
        let v = va + (vb - va) * j as f64 / 2.0;
        (u, v)
    };
    // Only which side of `b` each point is on is wanted, many times, and
    // every seed is put on both surfaces after: the first round of the
    // search for a nearest place does.
    let d = |(u, v): (f64, f64)| {
        let p = a.point(u, v);
        match b {
            Surface::Nurbs(n) => {
                let (u, v) = n.closest_parameters_rough(p);
                let r = p - n.point(u, v);
                if r.dot(n.normal(u, v)) < 0.0 {
                    -r.norm()
                } else {
                    r.norm()
                }
            }
            _ => signed_distance(p, b),
        }
    };
    let mut pairs = Vec::with_capacity(12);
    for i in 0..3 {
        for j in 0..3 {
            if i < 2 {
                pairs.push((at(i, j), at(i + 1, j)));
            }
            if j < 2 {
                pairs.push((at(i, j), at(i, j + 1)));
            }
        }
    }
    for (x, y) in pairs {
        let (dx, dy) = (d(x), d(y));
        let start = if dx.abs() <= res {
            x
        } else if dy.abs() <= res {
            y
        } else if (dx < 0.0) != (dy < 0.0) {
            // Bisect between them on the surface.
            let (mut lo, mut hi) = (x, y);
            let low_negative = dx < 0.0;
            for _ in 0..64 {
                let mid = (0.5 * (lo.0 + hi.0), 0.5 * (lo.1 + hi.1));
                if mid == lo || mid == hi {
                    break;
                }
                if (d(mid) < 0.0) == low_negative {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        } else {
            continue;
        };
        if let Some(p) = project(a.point(start.0, start.1), a, b, res) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use mogambo_math::Frame3;

    fn region(r: f64) -> Region {
        Region {
            lo: [-r; 3],
            hi: [r; 3],
        }
    }

    #[test]
    fn crossing_cylinders_give_two_loops_on_both_surfaces() {
        let tol = Tolerance::default();
        let shaft = Surface::cylinder(&tol, Frame3::WORLD, 10.0).unwrap();
        let pin_frame = Frame3::new(Point3::new(0.0, 0.0, 2.0), Vec3::X, Vec3::Y).unwrap();
        let pin = Surface::cylinder(&tol, pin_frame, 4.0).unwrap();
        let curves = intersect(&tol, &shaft, &pin, region(30.0)).unwrap();
        assert_eq!(curves.len(), 2);
        for c in &curves {
            let Curve::Intersection(i) = c else { panic!() };
            assert!(i.is_closed());
            let l = i.length();
            for k in 0..2000 {
                let p = c.point(l * k as f64 / 2000.0);
                assert!(
                    signed_distance(p, &shaft).abs() < 1e-6,
                    "{}",
                    signed_distance(p, &shaft)
                );
                assert!(signed_distance(p, &pin).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn tangent_cylinders_are_refused() {
        let tol = Tolerance::default();
        let a = Surface::cylinder(&tol, Frame3::WORLD, 5.0).unwrap();
        let f = Frame3::new(Point3::ORIGIN, Vec3::X, Vec3::Y).unwrap();
        let b = Surface::cylinder(&tol, f, 5.0).unwrap();
        assert!(intersect(&tol, &a, &b, region(20.0)).is_none());
    }

    #[test]
    fn an_oblique_plane_through_a_cone_traces_an_open_branch() {
        let tol = Tolerance::default();
        let cone = Surface::cone(&tol, Frame3::WORLD, 5.0, 0.4).unwrap();
        let f = Frame3::new(
            Point3::new(0.0, 0.0, 3.0),
            Vec3::new(1.0, 0.0, 0.2),
            Vec3::Y,
        )
        .unwrap();
        let plane = Surface::plane(&tol, f).unwrap();
        let curves = intersect(&tol, &cone, &plane, region(20.0)).unwrap();
        assert_eq!(curves.len(), 1);
        let Curve::Intersection(i) = &curves[0] else {
            panic!()
        };
        assert!(!i.is_closed());
        for k in 0..=500 {
            let p = curves[0].point(i.length() * k as f64 / 500.0);
            assert!(signed_distance(p, &cone).abs() < 1e-6);
            assert!(signed_distance(p, &plane).abs() < 1e-6);
        }
    }
}
