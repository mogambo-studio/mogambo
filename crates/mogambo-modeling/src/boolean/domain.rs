//! Faces as regions of a plane: their loops drawn in the surface's
//! parameters, scaled so that the plane is roughly the surface unrolled,
//! and point containment.
//!
//! Lines and circles on planes are drawn exactly as lines and arcs. Every
//! other curve is drawn exactly too, by its parameter: a coarse polyline
//! that is refined, where a question needs it, by evaluating the curve
//! itself. Distances to those curves are measured in space, not in the
//! drawing, so the drawing only has to be right topologically.

use mogambo_geometry::{Curve, Surface, TAU};
use mogambo_math::{Point3, scalar};
use mogambo_topology::Sense;

/// A piece of a loop in the parameter plane.
#[derive(Debug, Clone, PartialEq)]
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
    /// Where a loop passes through a pole, along the line the pole is drawn
    /// as. It closes the drawing but is not a boundary.
    Pole { a: [f64; 2], b: [f64; 2] },
    /// Any other curve: parameters `ts` in the order the loop runs, their
    /// images `pts`, and for each piece between them a bound on how far it
    /// strays from its chord.
    Curve {
        curve: Curve,
        ts: Vec<f64>,
        pts: Vec<[f64; 2]>,
        sags: Vec<f64>,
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

/// A face's region in its parameter plane.
#[derive(Debug, Clone)]
pub(crate) struct Domain {
    surface: Surface,
    /// Scales of `u` and `v`, so that the plane is roughly the surface
    /// unrolled.
    su: f64,
    sv: f64,
    /// The parameters every loop is unwrapped relative to, on periodic
    /// surfaces.
    u_ref: f64,
    v_ref: f64,
    res: f64,
    pub loops: Vec<Vec<Seg2>>,
}

impl Domain {
    /// Draws a face's loops. `outer` is the sign of the area an outer loop
    /// has in the drawing, which places loops that run through two poles.
    /// `None` if a loop cannot be drawn.
    pub fn new(surface: &Surface, loops: &[Vec<Use<'_>>], res: f64, outer: f64) -> Option<Self> {
        let starts = || loops.iter().flatten().map(|u| u.start);
        let (su, sv) = match surface {
            Surface::Plane(_) => (1.0, 1.0),
            Surface::Cylinder(c) => (c.radius(), 1.0),
            Surface::Cone(c) => {
                // Unrolled at the mean distance of the boundary from the axis.
                let (mut sum, mut count) = (0.0, 0.0);
                for p in starts() {
                    let [x, y, _] = c.frame().to_local(p);
                    sum += scalar::sqrt(x * x + y * y);
                    count += 1.0;
                }
                let mean = if count > 0.0 { sum / count } else { 0.0 };
                (if mean > res { mean } else { 1.0 }, 1.0)
            }
            Surface::Sphere(s) => (s.radius(), s.radius()),
            Surface::Torus(t) => (t.major_radius() + t.minor_radius(), t.minor_radius()),
            Surface::Nurbs(n) => {
                // Scaled by how fast the surface moves in the middle of its
                // domain, so drawn distances are near true ones.
                let ((u0, u1), (v0, v1)) = n.domain();
                let d = n.derivatives(0.5 * (u0 + u1), 0.5 * (v0 + v1));
                (d.du.norm().max(res), d.dv.norm().max(res))
            }
        };
        let mut d = Self {
            surface: surface.clone(),
            su,
            sv,
            u_ref: 0.0,
            v_ref: 0.0,
            res,
            loops: Vec::with_capacity(loops.len()),
        };
        if let Some(p) = starts().find(|&p| !d.is_pole(p)) {
            let (u, v) = surface.closest_parameters(p);
            (d.u_ref, d.v_ref) = (u, v);
        }
        for l in loops {
            let segs = match surface {
                Surface::Plane(_) => d.draw_plane(l)?,
                _ => d.draw_curved(l, outer)?,
            };
            d.loops.push(segs);
        }
        Some(d)
    }

    pub(crate) fn is_pole(&self, p: Point3) -> bool {
        let (u, v) = self.surface.closest_parameters(p);
        self.surface.derivatives(u, v).du.norm() <= self.res
    }

    /// The image of `p`, a point on the surface, unwrapped to lie nearest
    /// `near`. At a pole, where `u` means nothing, `u` is `near`'s.
    pub(crate) fn image(&self, p: Point3, near: [f64; 2]) -> [f64; 2] {
        let (nu, nv) = (near[0] / self.su, near[1] / self.sv);
        let (u, v) = self.surface.closest_parameters_near(p, (nu, nv), self.res);
        // At a pole `u` means nothing, on a surface that closes on itself
        // or on one that does not.
        let u = if self.is_pole(p) {
            nu
        } else if self.surface.u_period().is_none() {
            u
        } else {
            unwrap(u, nu)
        };
        let v = match self.surface.v_period() {
            Some(_) => unwrap(v, nv),
            None => v,
        };
        [u * self.su, v * self.sv]
    }

    fn reference(&self) -> [f64; 2] {
        [self.u_ref * self.su, self.v_ref * self.sv]
    }

    fn draw_plane(&self, uses: &[Use<'_>]) -> Option<Vec<Seg2>> {
        let Surface::Plane(p) = &self.surface else {
            return None;
        };
        let f = p.frame();
        let to2 = |q: Point3| {
            let [x, y, _] = f.to_local(q);
            [x, y]
        };
        let mut segs = Vec::with_capacity(uses.len());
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
                Curve::Ellipse(_) | Curve::Intersection(_) | Curve::Nurbs(_) => {
                    segs.push(self.piece(u, None)?);
                }
            }
        }
        Some(segs)
    }

    /// Draws a loop on a closed surface. Between poles the loop is drawn
    /// continuously; at a pole it jumps along the pole's line. With one
    /// pole the loop is one stretch. With two, the second stretch lies
    /// within a turn of the first, on the side that gives the loop the
    /// orientation of an outer loop.
    fn draw_curved(&self, uses: &[Use<'_>], outer: f64) -> Option<Vec<Seg2>> {
        let poles: Vec<usize> = (0..uses.len())
            .filter(|&k| self.is_pole(uses[k].start))
            .collect();
        if poles.is_empty() {
            let mut segs = Vec::with_capacity(uses.len());
            let mut here = None;
            for u in uses {
                let s = self.piece(u, here)?;
                here = Some(end(&s));
                segs.push(s);
            }
            return Some(segs);
        }
        // Two stretches are placed a turn apart, which needs a surface
        // that closes on itself; one stretch needs nothing.
        if poles.len() > 2 {
            return None;
        }
        let n = uses.len();
        let mut sections: Vec<Vec<Seg2>> = Vec::new();
        for (i, &p) in poles.iter().enumerate() {
            let next = poles.get(i + 1).copied().unwrap_or(poles[0] + n);
            let mut segs = Vec::new();
            let mut here = None;
            for k in p..next {
                let s = self.piece(&uses[k % n], here)?;
                here = Some(end(&s));
                segs.push(s);
            }
            sections.push(segs);
        }
        let join = |sections: &[Vec<Seg2>]| {
            let mut out = Vec::new();
            for (i, sec) in sections.iter().enumerate() {
                out.extend(sec.iter().cloned());
                let next = &sections[(i + 1) % sections.len()];
                let (a, b) = (end(sec.last()?), start(next.first()?));
                if a != b {
                    out.push(Seg2::Pole { a, b });
                }
            }
            Some(out)
        };
        if sections.len() == 2 && self.surface.u_period().is_some() {
            let period = TAU * self.su;
            let base = sections[1].clone();
            let mut best: Option<(f64, Vec<Seg2>)> = None;
            for m in -2..=2 {
                sections[1] = base
                    .iter()
                    .map(|s| shifted(s, f64::from(m) * period))
                    .collect();
                let drawn = join(&sections)?;
                let area: f64 = drawn.iter().map(double_area).sum();
                // The stretches must enclose a region, not lie on each other.
                let least = self.res * period;
                if area * outer > least && best.as_ref().is_none_or(|b| area.abs() < b.0) {
                    best = Some((area.abs(), drawn));
                }
            }
            return best.map(|b| b.1);
        }
        join(&sections)
    }

    /// One edge use drawn as a curve, starting nearest `near`, or the
    /// reference if there is none.
    fn piece(&self, u: &Use<'_>, near: Option<[f64; 2]>) -> Option<Seg2> {
        let (ta, tb) = match u.sense {
            Sense::Same => (u.t0, u.t1),
            Sense::Reversed => (u.t1, u.t0),
        };
        let ts: Vec<f64> = match u.curve {
            Curve::Line(_) => vec![ta, tb],
            Curve::Nurbs(n) => {
                // Several samples in every knot span.
                let mut breaks = u.curve.breaks(ta, tb);
                if ta > tb {
                    breaks.reverse();
                }
                let mut cuts = vec![ta];
                cuts.extend(breaks);
                cuts.push(tb);
                let per = 4 * n.degree();
                let mut ts = Vec::with_capacity(per * cuts.len());
                for w in cuts.windows(2) {
                    for k in 0..per {
                        ts.push(w[0] + (w[1] - w[0]) * k as f64 / per as f64);
                    }
                }
                ts.push(tb);
                ts
            }
            Curve::Intersection(_) => {
                // Every point where the cubics meet, and one between each.
                let mut breaks = u.curve.breaks(ta, tb);
                if ta > tb {
                    breaks.reverse();
                }
                let mut cuts = vec![ta];
                cuts.extend(breaks);
                cuts.push(tb);
                let mut ts = Vec::with_capacity(2 * cuts.len());
                for w in cuts.windows(2) {
                    ts.push(w[0]);
                    ts.push(0.5 * (w[0] + w[1]));
                }
                ts.push(tb);
                ts
            }
            _ => {
                let n = (((tb - ta).abs() / (TAU / 64.0)).ceil() as usize).max(2);
                (0..=n)
                    .map(|k| ta + (tb - ta) * k as f64 / n as f64)
                    .collect()
            }
        };
        let n = ts.len() - 1;
        let points: Vec<Point3> = (0..=n)
            .map(|k| match k {
                0 => u.start,
                k if k == n => u.end,
                k => u.curve.point(ts[k]),
            })
            .collect();
        let first = (0..=n).find(|&k| !self.is_pole(points[k]))?;
        let mut pts = vec![[0.0; 2]; n + 1];
        pts[first] = self.image(points[first], near.unwrap_or_else(|| self.reference()));
        for k in first + 1..=n {
            pts[k] = self.image(points[k], pts[k - 1]);
        }
        for k in (0..first).rev() {
            pts[k] = self.image(points[k], pts[k + 1]);
        }
        let sags = (0..n)
            .map(|k| self.sag(u.curve, ts[k], pts[k], ts[k + 1], pts[k + 1]))
            .collect();
        Some(Seg2::Curve {
            curve: u.curve.clone(),
            ts,
            pts,
            sags,
        })
    }

    /// A bound on how far the curve between `ta` and `tb` strays from the
    /// chord between their images: twice the furthest of three samples.
    fn sag(&self, curve: &Curve, ta: f64, a: [f64; 2], tb: f64, b: [f64; 2]) -> f64 {
        let mut most: f64 = 0.0;
        for f in [0.25, 0.5, 0.75] {
            let m = self.image(curve.point(ta + (tb - ta) * f), a);
            most = most.max(segment_distance(a, b, m));
        }
        2.0 * most
    }

    /// The point's position in the plane, nearest the reference.
    fn to2(&self, p: Point3) -> [f64; 2] {
        self.image(p, self.reference())
    }

    /// Where `p`, a point on the surface, lies relative to the face.
    /// Points within `tol` of a loop are on the boundary.
    pub fn contains(&self, p: Point3, tol: f64) -> Containment {
        let segs = || self.loops.iter().flatten();
        if segs().any(|s| match s {
            Seg2::Curve { curve, ts, .. } => curve_distance(curve, ts, p) <= tol,
            _ => false,
        }) {
            return Containment::Boundary;
        }
        let q = self.to2(p);
        let mut w = 0.0;
        for (du, dv) in self.shifts() {
            let q = [q[0] + du, q[1] + dv];
            if segs().any(|s| flat_distance(s, q).is_some_and(|d| d <= tol)) {
                return Containment::Boundary;
            }
            w += segs().map(|s| self.winding(s, q)).sum::<f64>();
        }
        if (w / TAU).round() != 0.0 {
            Containment::Inside
        } else {
            Containment::Outside
        }
    }

    /// The scales the drawing's two directions are drawn at: a parameter
    /// times its scale is its place in the drawing.
    pub(crate) fn scales(&self) -> [f64; 2] {
        [self.su, self.sv]
    }

    /// The signed area of loop `i`, positive if it runs anticlockwise in
    /// the plane.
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
        let w: f64 = self
            .shifts()
            .map(|(du, dv)| {
                let q = [q[0] + du, q[1] + dv];
                self.loops[j]
                    .iter()
                    .map(|s| self.winding(s, q))
                    .sum::<f64>()
            })
            .sum();
        (w / TAU).round() != 0.0
    }

    /// Offsets by whole periods at which a point is tested. On a closed
    /// surface loops may be drawn up to two periods from the reference;
    /// a point's winding number is the sum over its copies, which counts
    /// every loop once whichever period it was drawn in.
    fn shifts(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        const K: [f64; 7] = [0.0, -1.0, 1.0, -2.0, 2.0, -3.0, 3.0];
        let us = if self.surface.u_period().is_some() {
            7
        } else {
            1
        };
        let vs = if self.surface.v_period().is_some() {
            7
        } else {
            1
        };
        K[..us].iter().flat_map(move |&i| {
            K[..vs]
                .iter()
                .map(move |&j| (i * TAU * self.su, j * TAU * self.sv))
        })
    }

    /// The signed angle the piece subtends at `q`.
    fn winding(&self, s: &Seg2, q: [f64; 2]) -> f64 {
        match s {
            Seg2::Curve {
                curve,
                ts,
                pts,
                sags,
            } => (0..sags.len())
                .map(|k| {
                    self.curve_winding(
                        curve,
                        (ts[k], pts[k]),
                        (ts[k + 1], pts[k + 1]),
                        sags[k],
                        q,
                        0,
                    )
                })
                .sum(),
            _ => flat_winding(s, q),
        }
    }

    /// The angle a piece of a curve subtends at `q`: its chord's, once `q`
    /// is further from the chord than the curve strays, else the sum over
    /// its halves.
    fn curve_winding(
        &self,
        curve: &Curve,
        (ta, a): (f64, [f64; 2]),
        (tb, b): (f64, [f64; 2]),
        sag: f64,
        q: [f64; 2],
        depth: u32,
    ) -> f64 {
        // Only a stretch that passes within its own sag of `q` is halved,
        // so of the two halves at most the one `q` is beside goes on:
        // forty deep, not two to the fortieth. A sag that is not a number
        // is beside nothing.
        if depth >= 40 || !sag.is_finite() || segment_distance(a, b, q) > sag {
            return angle_between([a[0] - q[0], a[1] - q[1]], [b[0] - q[0], b[1] - q[1]]);
        }
        let tm = (ta + tb) / 2.0;
        let m = self.image(curve.point(tm), a);
        let s1 = self.sag(curve, ta, a, tm, m);
        let s2 = self.sag(curve, tm, m, tb, b);
        self.curve_winding(curve, (ta, a), (tm, m), s1, q, depth + 1)
            + self.curve_winding(curve, (tm, m), (tb, b), s2, q, depth + 1)
    }
}

fn unwrap(u: f64, reference: f64) -> f64 {
    u + TAU * ((reference - u) / TAU).round()
}

fn start(s: &Seg2) -> [f64; 2] {
    match s {
        Seg2::Line { a, .. } | Seg2::Pole { a, .. } => *a,
        Seg2::Arc { c, r, start, .. } => {
            let (sn, cs) = scalar::sin_cos(*start);
            [c[0] + r * cs, c[1] + r * sn]
        }
        Seg2::Curve { pts, .. } => pts[0],
    }
}

fn end(s: &Seg2) -> [f64; 2] {
    match s {
        Seg2::Line { b, .. } | Seg2::Pole { b, .. } => *b,
        Seg2::Arc { c, r, start, sweep } => {
            let (sn, cs) = scalar::sin_cos(start + sweep);
            [c[0] + r * cs, c[1] + r * sn]
        }
        Seg2::Curve { pts, .. } => pts[pts.len() - 1],
    }
}

/// The piece moved by `dx` along `u`.
fn shifted(s: &Seg2, dx: f64) -> Seg2 {
    let mv = |p: [f64; 2]| [p[0] + dx, p[1]];
    match s {
        Seg2::Line { a, b } => Seg2::Line {
            a: mv(*a),
            b: mv(*b),
        },
        Seg2::Pole { a, b } => Seg2::Pole {
            a: mv(*a),
            b: mv(*b),
        },
        Seg2::Arc { c, r, start, sweep } => Seg2::Arc {
            c: mv(*c),
            r: *r,
            start: *start,
            sweep: *sweep,
        },
        Seg2::Curve {
            curve,
            ts,
            pts,
            sags,
        } => Seg2::Curve {
            curve: curve.clone(),
            ts: ts.clone(),
            pts: pts.iter().map(|&p| mv(p)).collect(),
            sags: sags.clone(),
        },
    }
}

fn midpoint(s: &Seg2) -> [f64; 2] {
    match s {
        Seg2::Line { a, b } | Seg2::Pole { a, b } => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
        Seg2::Arc { c, r, start, sweep } => {
            let (sn, cs) = scalar::sin_cos(start + sweep / 2.0);
            [c[0] + r * cs, c[1] + r * sn]
        }
        Seg2::Curve { pts, .. } => {
            let k = pts.len() / 2;
            if pts.len() % 2 == 0 {
                [
                    (pts[k - 1][0] + pts[k][0]) / 2.0,
                    (pts[k - 1][1] + pts[k][1]) / 2.0,
                ]
            } else {
                pts[k]
            }
        }
    }
}

/// Twice the signed area swept from the origin by the piece.
fn double_area(s: &Seg2) -> f64 {
    match s {
        Seg2::Line { a, b } | Seg2::Pole { a, b } => a[0] * b[1] - a[1] * b[0],
        Seg2::Arc { c, r, start, sweep } => {
            let (s0, c0) = scalar::sin_cos(*start);
            let (s1, c1) = scalar::sin_cos(start + sweep);
            // ∫ x dy − y dx along the arc.
            r * r * sweep + c[0] * r * (s1 - s0) - c[1] * r * (c1 - c0)
        }
        Seg2::Curve { pts, .. } => pts
            .windows(2)
            .map(|w| w[0][0] * w[1][1] - w[0][1] * w[1][0])
            .sum(),
    }
}

fn angle_between(u: [f64; 2], v: [f64; 2]) -> f64 {
    scalar::atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1])
}

/// The signed angle a line, pole or arc subtends at `q`.
fn flat_winding(s: &Seg2, q: [f64; 2]) -> f64 {
    match *s {
        Seg2::Line { a, b } | Seg2::Pole { a, b } => {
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
        Seg2::Curve { .. } => unreachable!("curves wind through the domain"),
    }
}

fn segment_distance(a: [f64; 2], b: [f64; 2], q: [f64; 2]) -> f64 {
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

/// Distance in the plane from `q` to a line or arc; `None` for pieces
/// measured otherwise.
fn flat_distance(s: &Seg2, q: [f64; 2]) -> Option<f64> {
    match *s {
        Seg2::Line { a, b } => Some(segment_distance(a, b, q)),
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
            Some(if off <= sweep.abs() {
                (rho - r).abs()
            } else {
                let end = |t: f64| {
                    let (sn, cs) = scalar::sin_cos(t);
                    let (ex, ey) = (c[0] + r * cs - q[0], c[1] + r * sn - q[1]);
                    scalar::sqrt(ex * ex + ey * ey)
                };
                end(start).min(end(start + sweep))
            })
        }
        Seg2::Pole { .. } | Seg2::Curve { .. } => None,
    }
}

/// Distance in space from `p` to the stretch of `curve` between the first
/// and last of `ts`.
fn curve_distance(curve: &Curve, ts: &[f64], p: Point3) -> f64 {
    let (a, b) = (ts[0], ts[ts.len() - 1]);
    let (lo, hi) = (a.min(b), a.max(b));
    let mut best = ts
        .iter()
        .map(|&t| curve.point(t).distance(p))
        .fold(f64::INFINITY, f64::min);
    let t = curve.closest_parameter(p);
    let candidates: &[f64] = if curve.period().is_some() {
        &[0.0, -TAU, TAU, -2.0 * TAU, 2.0 * TAU]
    } else {
        &[0.0]
    };
    for &k in candidates {
        let t = t + k;
        if (lo..=hi).contains(&t) {
            best = best.min(curve.point(t).distance(p));
        }
    }
    best
}
