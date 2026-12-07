//! Faces as regions of a plane: their loops drawn in the surface's
//! parameters, unrolled so that lengths are true, and point containment.

use mogambo_geometry::{Curve, Surface, TAU};
use mogambo_math::{Point3, scalar};
use mogambo_topology::Sense;

/// A piece of a loop in the unrolled parameter plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Seg2 {
    /// A straight piece.
    Line { a: [f64; 2], b: [f64; 2] },
    /// A circular arc about `c` from angle `start`, sweeping `sweep`
    /// (positive anticlockwise).
    Arc {
        c: [f64; 2],
        r: f64,
        start: f64,
        sweep: f64,
    },
}

/// Where a point lies relative to a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Containment {
    Inside,
    Outside,
    Boundary,
}

/// One use of an edge in a loop, as booleans see it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Use<'a> {
    pub curve: &'a Curve,
    pub t0: f64,
    pub t1: f64,
    pub start: Point3,
    pub end: Point3,
    pub sense: Sense,
}

/// A face's region in its unrolled parameter plane.
#[derive(Debug, Clone)]
pub(crate) struct Domain {
    surface: Surface,
    /// The `u` every loop is unwrapped relative to, on periodic surfaces.
    u_ref: f64,
    pub loops: Vec<Vec<Seg2>>,
}

impl Domain {
    /// Draws a face's loops. `None` if the face's surface or one of its
    /// curves is of a kind not handled here.
    pub fn new(surface: &Surface, loops: &[Vec<Use<'_>>]) -> Option<Self> {
        let u_ref = loops
            .first()
            .and_then(|l| l.first())
            .map_or(0.0, |u| surface.closest_parameters(u.start).0);
        let mut d = Self {
            surface: *surface,
            u_ref,
            loops: Vec::with_capacity(loops.len()),
        };
        for l in loops {
            let segs = d.draw(l)?;
            d.loops.push(segs);
        }
        Some(d)
    }

    fn draw(&self, uses: &[Use<'_>]) -> Option<Vec<Seg2>> {
        let mut segs = Vec::with_capacity(uses.len());
        match &self.surface {
            Surface::Plane(p) => {
                let f = p.frame();
                let to2 = |q: Point3| {
                    let [x, y, _] = f.to_local(q);
                    [x, y]
                };
                for u in uses {
                    let (a, b) = (to2(u.start), to2(u.end));
                    match u.curve {
                        Curve::Line(_) => segs.push(Seg2::Line { a, b }),
                        Curve::Circle(k) => {
                            let c = to2(k.frame().origin());
                            let turn = if k.frame().z().dot(f.z()) > 0.0 {
                                1.0
                            } else {
                                -1.0
                            };
                            let dir = if u.sense == Sense::Same { 1.0 } else { -1.0 };
                            segs.push(Seg2::Arc {
                                c,
                                r: k.radius(),
                                start: scalar::atan2(a[1] - c[1], a[0] - c[0]),
                                sweep: (u.t1 - u.t0) * turn * dir,
                            });
                        }
                        Curve::Ellipse(_) => return None,
                    }
                }
            }
            Surface::Cylinder(cy) => {
                let f = cy.frame();
                let r = cy.radius();
                let first = uses.first()?;
                let (u0, _) = self.surface.closest_parameters(first.start);
                let mut u = unwrap(u0, self.u_ref);
                for w in uses {
                    let v_a = f.to_local(w.start)[2];
                    let v_b = f.to_local(w.end)[2];
                    match w.curve {
                        Curve::Line(l) => {
                            if l.direction().cross(f.z()).norm() > 1e-9 {
                                return None;
                            }
                            segs.push(Seg2::Line {
                                a: [u * r, v_a],
                                b: [u * r, v_b],
                            });
                        }
                        Curve::Circle(k) => {
                            let along = k.frame().z().dot(f.z());
                            if (along.abs() - 1.0).abs() > 1e-9 {
                                return None;
                            }
                            let dir = if w.sense == Sense::Same { 1.0 } else { -1.0 };
                            let du = (w.t1 - w.t0) * along.signum() * dir;
                            segs.push(Seg2::Line {
                                a: [u * r, v_a],
                                b: [(u + du) * r, v_b],
                            });
                            u += du;
                        }
                        Curve::Ellipse(_) => return None,
                    }
                }
            }
            _ => return None,
        }
        Some(segs)
    }

    /// The point's position in the unrolled plane, nearest the reference.
    fn to2(&self, p: Point3) -> [f64; 2] {
        match &self.surface {
            Surface::Plane(pl) => {
                let [x, y, _] = pl.frame().to_local(p);
                [x, y]
            }
            Surface::Cylinder(c) => {
                let (u, v) = self.surface.closest_parameters(p);
                [unwrap(u, self.u_ref) * c.radius(), v]
            }
            _ => [f64::NAN, f64::NAN],
        }
    }

    /// The unrolled period, if the surface is closed.
    fn period(&self) -> Option<f64> {
        match &self.surface {
            Surface::Cylinder(c) => Some(TAU * c.radius()),
            _ => None,
        }
    }

    /// Where `p`, a point on the surface, lies relative to the face.
    /// Points within `tol` of a loop are on the boundary.
    pub fn contains(&self, p: Point3, tol: f64) -> Containment {
        let q = self.to2(p);
        let shifts: &[f64] = if self.period().is_some() {
            &[0.0, -1.0, 1.0, -2.0, 2.0]
        } else {
            &[0.0]
        };
        let period = self.period().unwrap_or(0.0);
        let mut inside = false;
        for &k in shifts {
            let q = [q[0] + k * period, q[1]];
            if self.loops.iter().flatten().any(|s| distance(s, q) <= tol) {
                return Containment::Boundary;
            }
            if !inside {
                let w: f64 = self.loops.iter().flatten().map(|s| winding(s, q)).sum();
                inside = (w / TAU).round() != 0.0;
            }
        }
        if inside {
            Containment::Inside
        } else {
            Containment::Outside
        }
    }

    /// The signed area of loop `i`, positive if it runs anticlockwise in
    /// the unrolled plane.
    pub fn area(&self, i: usize) -> f64 {
        self.loops[i].iter().map(double_area).sum::<f64>() / 2.0
    }

    /// True if loop `i` lies inside loop `j`, judged by a point on loop
    /// `i`'s first piece.
    pub fn loop_inside(&self, i: usize, j: usize) -> bool {
        let Some(s) = self.loops[i].first() else {
            return false;
        };
        let q = midpoint(s);
        let w: f64 = self.loops[j].iter().map(|s| winding(s, q)).sum();
        (w / TAU).round() != 0.0
    }
}

fn unwrap(u: f64, reference: f64) -> f64 {
    u + TAU * ((reference - u) / TAU).round()
}

fn midpoint(s: &Seg2) -> [f64; 2] {
    match *s {
        Seg2::Line { a, b } => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
        Seg2::Arc { c, r, start, sweep } => {
            let (sn, cs) = scalar::sin_cos(start + sweep / 2.0);
            [c[0] + r * cs, c[1] + r * sn]
        }
    }
}

/// Twice the signed area swept from the origin by the piece.
fn double_area(s: &Seg2) -> f64 {
    match *s {
        Seg2::Line { a, b } => a[0] * b[1] - a[1] * b[0],
        Seg2::Arc { c, r, start, sweep } => {
            let (s0, c0) = scalar::sin_cos(start);
            let (s1, c1) = scalar::sin_cos(start + sweep);
            // ∫ x dy − y dx along the arc.
            r * r * sweep + c[0] * r * (s1 - s0) - c[1] * r * (c1 - c0)
        }
    }
}

fn angle_between(u: [f64; 2], v: [f64; 2]) -> f64 {
    scalar::atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1])
}

/// The signed angle the piece subtends at `q`.
fn winding(s: &Seg2, q: [f64; 2]) -> f64 {
    match *s {
        Seg2::Line { a, b } => {
            angle_between([a[0] - q[0], a[1] - q[1]], [b[0] - q[0], b[1] - q[1]])
        }
        Seg2::Arc { c, r, start, sweep } => {
            // Split into pieces of at most a quarter turn; for each, the
            // angle is the chord's, plus a full turn when `q` lies between
            // the chord and the arc.
            let n = ((sweep.abs() / (scalar::PI / 2.0)).ceil() as usize).max(1);
            let step = sweep / n as f64;
            let at = |t: f64| {
                let (sn, cs) = scalar::sin_cos(t);
                [c[0] + r * cs, c[1] + r * sn]
            };
            let mut total = 0.0;
            for k in 0..n {
                let (t0, t1) = (start + step * k as f64, start + step * (k + 1) as f64);
                let (a, b) = (at(t0), at(t1));
                let chord = angle_between([a[0] - q[0], a[1] - q[1]], [b[0] - q[0], b[1] - q[1]]);
                let m = at((t0 + t1) / 2.0);
                let side =
                    |p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                let (qx, qy) = (q[0] - c[0], q[1] - c[1]);
                let in_circle = qx * qx + qy * qy < r * r;
                let between = in_circle && side(q) * side(m) > 0.0;
                total += if between {
                    chord + TAU * step.signum()
                } else {
                    chord
                };
            }
            total
        }
    }
}

/// Distance from `q` to the piece.
fn distance(s: &Seg2, q: [f64; 2]) -> f64 {
    match *s {
        Seg2::Line { a, b } => {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
            };
            let (px, py) = (a[0] + t * dx - q[0], a[1] + t * dy - q[1]);
            scalar::sqrt(px * px + py * py)
        }
        Seg2::Arc { c, r, start, sweep } => {
            let (dx, dy) = (q[0] - c[0], q[1] - c[1]);
            let rho = scalar::sqrt(dx * dx + dy * dy);
            let angle = scalar::atan2(dy, dx);
            // Offset from the start, measured in the arc's direction.
            let off = if sweep >= 0.0 {
                (angle - start).rem_euclid(TAU)
            } else {
                (start - angle).rem_euclid(TAU)
            };
            if off <= sweep.abs() {
                (rho - r).abs()
            } else {
                let end = |t: f64| {
                    let (sn, cs) = scalar::sin_cos(t);
                    let (ex, ey) = (c[0] + r * cs - q[0], c[1] + r * sn - q[1]);
                    scalar::sqrt(ex * ex + ey * ey)
                };
                end(start).min(end(start + sweep))
            }
        }
    }
}
