//! Non-uniform rational B-spline curves and surfaces: the one general
//! curve and surface type (record 0017), for what no analytic type
//! describes exactly.
//!
//! Knot vectors are clamped: the first and last knots repeat `degree + 1`
//! times, so a curve starts and ends at its first and last control points.
//! Evaluation uses de Boor's recurrence for the basis functions and their
//! derivatives (Piegl and Tiller, algorithm A2.3) on homogeneous points,
//! with only `+ − × ÷`, so it gives the same bits on every platform
//! (record 0004).
//!
//! Projection, the closest point to a given point, starts from the best of
//! a grid of samples a few per knot span and finishes with Newton's
//! method. Exact certification by subdivision of the control net (record
//! 0017) comes with the kernel's use of these types in intersections.

use mogambo_math::{Point3, Tolerance, Transform3, Vec3, scalar};

use crate::{CurveDerivatives, GeometryError, SurfaceDerivatives, check_point};

/// Checks a knot vector for `count` control points of `degree`.
fn check_knots(degree: usize, count: usize, knots: &[f64]) -> Result<(), GeometryError> {
    let bad = |why: &'static str| Err(GeometryError::BadNurbs(why));
    if degree == 0 || degree > MAX_DEGREE {
        return bad("degree must be from one to eight");
    }
    if count < degree + 1 {
        return bad("needs at least degree + 1 control points");
    }
    if knots.len() != count + degree + 1 {
        return bad("needs control points + degree + 1 knots");
    }
    if knots.iter().any(|k| !k.is_finite()) || knots.windows(2).any(|w| w[1] < w[0]) {
        return bad("knots must be finite and never decrease");
    }
    let (first, last) = (knots[0], knots[knots.len() - 1]);
    if knots[..=degree].iter().any(|&k| k != first)
        || knots[knots.len() - degree - 1..].iter().any(|&k| k != last)
    {
        return bad("knots must be clamped: the first and last repeat degree + 1 times");
    }
    if last <= first {
        return bad("the knots span no interval");
    }
    // No interior knot may repeat more than `degree` times, or the curve
    // could break apart there.
    let mut run = 1;
    for w in knots[degree..knots.len() - degree].windows(2) {
        run = if w[1] == w[0] { run + 1 } else { 1 };
        if run > degree && w[1] != last {
            return bad("an interior knot repeats more than degree times");
        }
    }
    Ok(())
}

fn check_weights(weights: &[f64], count: usize) -> Result<(), GeometryError> {
    if weights.len() != count {
        return Err(GeometryError::BadNurbs(
            "needs one weight per control point",
        ));
    }
    if weights.iter().any(|w| !(w.is_finite() && *w > 0.0)) {
        return Err(GeometryError::BadNurbs(
            "weights must be positive and finite",
        ));
    }
    Ok(())
}

/// The knot span holding `t`: the `i` with `knots[i] <= t < knots[i + 1]`,
/// the last non-empty span at the end of the domain.
fn span(degree: usize, knots: &[f64], t: f64) -> usize {
    let n = knots.len() - degree - 2;
    if t >= knots[n + 1] {
        // The last non-empty span.
        let mut i = n;
        while i > degree && knots[i] == knots[i + 1] {
            i -= 1;
        }
        return i;
    }
    if t <= knots[degree] {
        return degree;
    }
    let (mut lo, mut hi) = (degree, n + 1);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if t < knots[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

/// For `t` on the knot that starts span `i`, the non-empty span before it,
/// which `t` also borders.
fn span_before(degree: usize, knots: &[f64], i: usize, t: f64) -> Option<usize> {
    if t != knots[i] {
        return None;
    }
    let mut j = i;
    while j > degree {
        j -= 1;
        if knots[j] < knots[j + 1] {
            return Some(j);
        }
    }
    None
}

/// Two points this close are one place: a tenth of the model's
/// resolution, in millimetres. A search that has come this near the
/// point it was given has found it.
const SAME_PLACE: f64 = 1e-6;

/// The highest degree handled. Every common use is degree 3 or below.
pub const MAX_DEGREE: usize = 8;

/// Basis values and derivatives: `[k][j]` is the `k`-th derivative of the
/// `j`-th non-zero basis function, for `k` up to two.
type Basis = [[f64; MAX_DEGREE + 1]; 3];

/// The non-zero basis functions at `t` in span `i` and their first `d`
/// derivatives (Piegl and Tiller, A2.3), on the stack.
fn basis(degree: usize, knots: &[f64], i: usize, t: f64, d: usize) -> Basis {
    let p = degree;
    let mut ndu = [[0.0; MAX_DEGREE + 1]; MAX_DEGREE + 1];
    let mut left = [0.0; MAX_DEGREE + 1];
    let mut right = [0.0; MAX_DEGREE + 1];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = t - knots[i + 1 - j];
        right[j] = knots[i + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = ndu[r][j - 1] / ndu[j][r];
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let mut ders: Basis = [[0.0; MAX_DEGREE + 1]; 3];
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    let mut a = [[0.0; MAX_DEGREE + 1]; 2];
    for r in 0..=p {
        let (mut s1, mut s2) = (0usize, 1usize);
        a[0][0] = 1.0;
        for k in 1..=d {
            let mut dv = 0.0;
            let rk = r as isize - k as isize;
            let pk = p as isize - k as isize;
            if r >= k {
                a[s2][0] = a[s1][0] / ndu[(pk + 1) as usize][rk as usize];
                dv = a[s2][0] * ndu[rk as usize][pk as usize];
            }
            let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
            let j2 = if (r as isize - 1) <= pk { k - 1 } else { p - r };
            for j in j1..=j2 {
                let jj = (rk + j as isize) as usize;
                a[s2][j] = (a[s1][j] - a[s1][j - 1]) / ndu[(pk + 1) as usize][jj];
                dv += a[s2][j] * ndu[jj][pk as usize];
            }
            if r as isize <= pk {
                a[s2][k] = -a[s1][k - 1] / ndu[(pk + 1) as usize][r];
                dv += a[s2][k] * ndu[r][pk as usize];
            }
            ders[k][r] = dv;
            core::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = p as f64;
    for (k, row) in ders.iter_mut().enumerate().take(d + 1).skip(1) {
        for x in row.iter_mut() {
            *x *= factor;
        }
        factor *= (p - k) as f64;
    }
    ders
}

/// A NURBS curve.
#[derive(Debug, Clone, PartialEq)]
pub struct NurbsCurve {
    degree: usize,
    knots: Vec<f64>,
    points: Vec<Point3>,
    weights: Vec<f64>,
}

impl NurbsCurve {
    /// A curve of `degree` through the clamped `knots`, shaped by `points`
    /// with `weights` (all one for a non-rational curve).
    pub fn new(
        tol: &Tolerance,
        degree: usize,
        knots: Vec<f64>,
        points: Vec<Point3>,
        weights: Vec<f64>,
    ) -> Result<Self, GeometryError> {
        check_knots(degree, points.len(), &knots)?;
        check_weights(&weights, points.len())?;
        for &p in &points {
            check_point(tol, "control point", p)?;
        }
        Ok(Self {
            degree,
            knots,
            points,
            weights,
        })
    }

    /// The degree.
    pub fn degree(&self) -> usize {
        self.degree
    }
    /// The knots.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }
    /// The control points.
    pub fn points(&self) -> &[Point3] {
        &self.points
    }
    /// The weights.
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// The parameter interval.
    pub fn domain(&self) -> (f64, f64) {
        (
            self.knots[self.degree],
            self.knots[self.knots.len() - self.degree - 1],
        )
    }

    /// The point at `t`, clamped to the domain, and its first two
    /// derivatives.
    pub fn derivatives(&self, t: f64) -> CurveDerivatives {
        let (lo, hi) = self.domain();
        let t = t.clamp(lo, hi);
        let p = self.degree;
        let i = span(p, &self.knots, t);
        let n = basis(p, &self.knots, i, t, 2.min(p));
        // Homogeneous sums: A = Σ N w P and w = Σ N w, for each derivative.
        let mut a = [Vec3::ZERO; 3];
        let mut w = [0.0; 3];
        for (k, row) in n.iter().enumerate().take(2.min(p) + 1) {
            for (j, &b) in row.iter().enumerate().take(p + 1) {
                let idx = i - p + j;
                let wb = b * self.weights[idx];
                a[k] = a[k] + self.points[idx].to_vec() * wb;
                w[k] += wb;
            }
        }
        let c = a[0] * (1.0 / w[0]);
        let c1 = (a[1] - c * w[1]) * (1.0 / w[0]);
        let c2 = (a[2] - c1 * (2.0 * w[1]) - c * w[2]) * (1.0 / w[0]);
        CurveDerivatives {
            point: Point3::from_array([c.x, c.y, c.z]),
            first: c1,
            second: c2,
        }
    }

    /// The point at `t`.
    pub fn point(&self, t: f64) -> Point3 {
        self.derivatives(t).point
    }

    /// The parameter of the point closest to `p`.
    pub fn closest_parameter(&self, p: Point3) -> f64 {
        let (lo, hi) = self.domain();
        let spans = self.knots.windows(2).filter(|w| w[1] > w[0]).count().max(1);
        let n = 16 * spans * self.degree;
        // Even samples, and every knot: where the curve may have a kink.
        let mut ts: Vec<f64> = (0..=n)
            .map(|k| lo + (hi - lo) * k as f64 / n as f64)
            .collect();
        ts.extend(self.knots.iter().copied());
        ts.sort_by(f64::total_cmp);
        ts.dedup();
        let n = ts.len() - 1;
        let ds: Vec<f64> = ts.iter().map(|&t| self.point(t).distance(p)).collect();
        let mut best = (f64::INFINITY, lo);
        // Every sample nearer than its neighbours starts a refinement: the
        // nearest point lies in one of their basins.
        for k in 0..=n {
            let local = (k == 0 || ds[k] <= ds[k - 1]) && (k == n || ds[k] <= ds[k + 1]);
            if !local {
                continue;
            }
            // On a knot the point borders two spans: refine in both.
            let i = span(self.degree, &self.knots, ts[k]);
            let mut t = self.refine(p, ts[k], self.knots[i].max(lo), self.knots[i + 1].min(hi));
            if let Some(j) = span_before(self.degree, &self.knots, i, ts[k]) {
                let other = self.refine(p, ts[k], self.knots[j].max(lo), self.knots[j + 1].min(hi));
                if self.point(other).distance(p) < self.point(t).distance(p) {
                    t = other;
                }
            }
            let d = self.point(t).distance(p).min(ds[k]);
            let t = if self.point(t).distance(p) <= ds[k] {
                t
            } else {
                ts[k]
            };
            if d < best.0 {
                best = (d, t);
            }
        }
        best.1
    }

    /// Newton's method on the distance to `p`, from `t`.
    fn refine(&self, p: Point3, mut t: f64, lo: f64, hi: f64) -> f64 {
        for _ in 0..40 {
            let d = self.derivatives(t);
            let r = d.point - p;
            let g = r.dot(d.first);
            let h = d.first.dot(d.first) + r.dot(d.second);
            if h <= 0.0 {
                break;
            }
            let next = (t - g / h).clamp(lo, hi);
            if (next - t).abs() <= 1e-15 * (1.0 + t.abs()) {
                return next;
            }
            t = next;
        }
        t
    }

    /// The curve moved by a rigid transform.
    pub fn transformed(&self, t: &Transform3) -> Self {
        Self {
            points: self.points.iter().map(|&p| t.apply_point(p)).collect(),
            ..self.clone()
        }
    }
}

/// A NURBS surface: a grid of control points, `count_u` along `u` by
/// `count_v` along `v`, stored a row of `v` at a time.
#[derive(Debug, Clone)]
pub struct NurbsSurface {
    degree_u: usize,
    degree_v: usize,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    count_u: usize,
    count_v: usize,
    points: Vec<Point3>,
    weights: Vec<f64>,
    /// The grid of points the search for a nearest place starts from, on
    /// each patch, worked out the first time it is wanted and kept: it
    /// is most of what a search costs, and the same for every point
    /// searched for. Something derived, not part of the surface: two
    /// surfaces are equal whatever each has worked out.
    samples: std::sync::OnceLock<Vec<Vec<Point3>>>,
}

impl PartialEq for NurbsSurface {
    fn eq(&self, other: &Self) -> bool {
        self.degree_u == other.degree_u
            && self.degree_v == other.degree_v
            && self.knots_u == other.knots_u
            && self.knots_v == other.knots_v
            && self.count_u == other.count_u
            && self.count_v == other.count_v
            && self.points == other.points
            && self.weights == other.weights
    }
}

impl NurbsSurface {
    /// A surface of the given degrees through the clamped knots, shaped by
    /// `points[i * count_v + j]` with matching `weights`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tol: &Tolerance,
        degree_u: usize,
        degree_v: usize,
        knots_u: Vec<f64>,
        knots_v: Vec<f64>,
        count_u: usize,
        count_v: usize,
        points: Vec<Point3>,
        weights: Vec<f64>,
    ) -> Result<Self, GeometryError> {
        check_knots(degree_u, count_u, &knots_u)?;
        check_knots(degree_v, count_v, &knots_v)?;
        if points.len() != count_u * count_v {
            return Err(GeometryError::BadNurbs(
                "needs count_u × count_v control points",
            ));
        }
        check_weights(&weights, points.len())?;
        for &p in &points {
            check_point(tol, "control point", p)?;
        }
        Ok(Self {
            degree_u,
            degree_v,
            knots_u,
            knots_v,
            count_u,
            count_v,
            points,
            weights,
            samples: std::sync::OnceLock::new(),
        })
    }

    /// The parameter intervals along `u` and `v`.
    pub fn domain(&self) -> ((f64, f64), (f64, f64)) {
        let d = |p: usize, k: &[f64]| (k[p], k[k.len() - p - 1]);
        (
            d(self.degree_u, &self.knots_u),
            d(self.degree_v, &self.knots_v),
        )
    }

    /// The degrees along `u` and `v`.
    pub fn degrees(&self) -> (usize, usize) {
        (self.degree_u, self.degree_v)
    }
    /// The knots along `u` and `v`.
    pub fn knots(&self) -> (&[f64], &[f64]) {
        (&self.knots_u, &self.knots_v)
    }
    /// The number of control points along `u` and `v`.
    pub fn counts(&self) -> (usize, usize) {
        (self.count_u, self.count_v)
    }
    /// The control points, a row of `v` at a time.
    pub fn points(&self) -> &[Point3] {
        &self.points
    }
    /// The weights.
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// The point at `(u, v)`, clamped to the domain, and its derivatives.
    pub fn derivatives(&self, u: f64, v: f64) -> SurfaceDerivatives {
        let ((u0, u1), (v0, v1)) = self.domain();
        let (u, v) = (u.clamp(u0, u1), v.clamp(v0, v1));
        let (p, q) = (self.degree_u, self.degree_v);
        let (iu, iv) = (span(p, &self.knots_u, u), span(q, &self.knots_v, v));
        let nu = basis(p, &self.knots_u, iu, u, 2.min(p));
        let nv = basis(q, &self.knots_v, iv, v, 2.min(q));
        let (du_max, dv_max) = (2.min(p), 2.min(q));
        let get =
            |rows: &Basis, k: usize, max: usize, j: usize| if k <= max { rows[k][j] } else { 0.0 };
        // Homogeneous sums for each derivative order (ku, kv) up to two.
        let mut a = [[Vec3::ZERO; 3]; 3];
        let mut w = [[0.0; 3]; 3];
        for ku in 0..3 {
            for kv in 0..3 - ku {
                for i in 0..=p {
                    let bu = get(&nu, ku, du_max, i);
                    if bu == 0.0 {
                        continue;
                    }
                    for j in 0..=q {
                        let b = bu * get(&nv, kv, dv_max, j);
                        if b == 0.0 {
                            continue;
                        }
                        let idx = (iu - p + i) * self.count_v + (iv - q + j);
                        let wb = b * self.weights[idx];
                        a[ku][kv] = a[ku][kv] + self.points[idx].to_vec() * wb;
                        w[ku][kv] += wb;
                    }
                }
            }
        }
        let inv = 1.0 / w[0][0];
        let s = a[0][0] * inv;
        let su = (a[1][0] - s * w[1][0]) * inv;
        let sv = (a[0][1] - s * w[0][1]) * inv;
        let suu = (a[2][0] - su * (2.0 * w[1][0]) - s * w[2][0]) * inv;
        let svv = (a[0][2] - sv * (2.0 * w[0][1]) - s * w[0][2]) * inv;
        let suv = (a[1][1] - su * w[0][1] - sv * w[1][0] - s * w[1][1]) * inv;
        SurfaceDerivatives {
            point: Point3::from_array([s.x, s.y, s.z]),
            du: su,
            dv: sv,
            duu: suu,
            duv: suv,
            dvv: svv,
        }
    }

    /// The point at `(u, v)`, clamped to the domain: the sums of
    /// [`derivatives`](Self::derivatives) of order zero alone, in the same
    /// order, so the same to the last bit.
    pub fn point(&self, u: f64, v: f64) -> Point3 {
        let ((u0, u1), (v0, v1)) = self.domain();
        let (u, v) = (u.clamp(u0, u1), v.clamp(v0, v1));
        let (p, q) = (self.degree_u, self.degree_v);
        let (iu, iv) = (span(p, &self.knots_u, u), span(q, &self.knots_v, v));
        let nu = basis(p, &self.knots_u, iu, u, 0);
        let nv = basis(q, &self.knots_v, iv, v, 0);
        let mut a = Vec3::ZERO;
        let mut w = 0.0;
        for (i, &bu) in nu[0].iter().enumerate().take(p + 1) {
            if bu == 0.0 {
                continue;
            }
            for (j, &bv) in nv[0].iter().enumerate().take(q + 1) {
                let b = bu * bv;
                if b == 0.0 {
                    continue;
                }
                let idx = (iu - p + i) * self.count_v + (iv - q + j);
                let wb = b * self.weights[idx];
                a = a + self.points[idx].to_vec() * wb;
                w += wb;
            }
        }
        let s = a * (1.0 / w);
        Point3::from_array([s.x, s.y, s.z])
    }

    /// The unit normal at `(u, v)`, along `∂S/∂u × ∂S/∂v`, or zero where
    /// the surface is degenerate.
    pub fn normal(&self, u: f64, v: f64) -> Vec3 {
        let cross = |u: f64, v: f64| {
            let d = self.derivatives(u, v);
            let n = d.du.cross(d.dv);
            // Where one direction has shrunk to nothing the product is a
            // rounding, pointing anywhere.
            (n.norm() > 1e-9 * d.du.norm().max(d.dv.norm()) * d.du.norm().max(d.dv.norm()))
                .then(|| n.normalized())
                .flatten()
        };
        if let Some(n) = cross(u, v) {
            return n;
        }
        // At a point the surface comes to, as the pole of a dome, the
        // normal is the one it tends to from inside: taken a little way
        // towards the middle of the surface, and a little further if that
        // is not yet clear of the point.
        let ((u0, u1), (v0, v1)) = self.domain();
        let (mu, mv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let mut share = 1e-6;
        while share < 0.5 {
            if let Some(n) = cross(u + (mu - u) * share, v + (mv - v) * share) {
                return n;
            }
            share *= 10.0;
        }
        Vec3::ZERO
    }

    /// The parameters of the point closest to `p`.
    ///
    /// Each patch of knot spans lies within the box of its control points,
    /// its weights being positive, so the distance to that box bounds the
    /// distance to the patch from below. Patches are searched nearest box
    /// first, and those whose box is farther than the closest point found
    /// so far are skipped.
    pub fn closest_parameters(&self, p: Point3) -> (f64, f64) {
        self.closest_parameters_searched(p, true)
    }

    /// The parameters of the closest point found by the first round of
    /// the search alone: what [`closest_parameters`](Self::closest_parameters)
    /// finds except across a fold, where it may find the far side. For
    /// asking, many times over, which side of the surface a point is on
    /// when it is not on it, where the answer is checked after.
    pub fn closest_parameters_rough(&self, p: Point3) -> (f64, f64) {
        self.closest_parameters_searched(p, false)
    }

    fn closest_parameters_searched(&self, p: Point3, wide: bool) -> (f64, f64) {
        let ((u0, _), (v0, _)) = self.domain();
        let spans = |degree: usize, knots: &[f64]| -> Vec<usize> {
            (degree..knots.len() - degree - 1)
                .filter(|&i| knots[i + 1] > knots[i])
                .collect()
        };
        let mut patches = Vec::new();
        for &iu in &spans(self.degree_u, &self.knots_u) {
            for &iv in &spans(self.degree_v, &self.knots_v) {
                patches.push((self.patch_bound(p, iu, iv), iu, iv));
            }
        }
        patches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = (f64::INFINITY, u0, v0);
        for (bound, iu, iv) in patches {
            if bound >= best.0 {
                break;
            }
            self.closest_in_patch(p, iu, iv, &mut best, wide);
        }
        (best.1, best.2)
    }

    /// The parameters of `p`, a point meant to be on the surface, found by
    /// Newton's method from `near` when that reaches a point within
    /// `within` of `p`, which no other point can be nearer than by more than
    /// `within`; otherwise those of the closest point.
    pub fn closest_parameters_near(&self, p: Point3, near: (f64, f64), within: f64) -> (f64, f64) {
        self.parameters_from(p, near, within)
            .unwrap_or_else(|| self.closest_parameters(p))
    }

    /// How many patches the surface is made of: the spans between knots
    /// along `u` times those along `v`.
    pub fn patch_count(&self) -> usize {
        let spans = |degree: usize, knots: &[f64]| {
            (degree..knots.len() - degree - 1)
                .filter(|&i| knots[i + 1] > knots[i])
                .count()
        };
        spans(self.degree_u, &self.knots_u) * spans(self.degree_v, &self.knots_v)
    }

    /// The parameters of the place the descent from `near` comes to: the
    /// nearest to `p` on the part of the surface `near` is on, which need
    /// not be the nearest of the whole surface. For going on from a place
    /// just found to one beside it.
    pub fn nearest_from(&self, p: Point3, near: (f64, f64)) -> (f64, f64) {
        let ((u0, u1), (v0, v1)) = self.domain();
        self.refine(p, near.0.clamp(u0, u1), near.1.clamp(v0, v1))
    }

    /// The parameters of `p`, found by going on from `near`: by Newton's
    /// method from there, in the patch `near` is in and those beside it.
    /// None if that reaches no point within `within` of `p`. Nothing is
    /// looked for further off, so what is found is on the part of the
    /// surface that `near` is on, where the nearest point of the whole
    /// surface may be on another.
    pub fn parameters_from(&self, p: Point3, near: (f64, f64), within: f64) -> Option<(f64, f64)> {
        let ((u0, u1), (v0, v1)) = self.domain();
        let near = (near.0.clamp(u0, u1), near.1.clamp(v0, v1));
        let (u, v) = self.refine(p, near.0, near.1);
        if self.point(u, v).distance(p) <= within {
            return Some((u, v));
        }
        // That looked in the patch `near` is in. The point may be just
        // over a knot line in the next, as each point of an edge is in
        // turn: so the patches beside it are tried, each from the place
        // in it nearest `near`, and of those that reach the point the
        // one nearest `near` in the surface's own parameters is taken.
        // Nearest in space will not do: where a surface folds back
        // beside itself, as at a knot it may, the far side of the fold
        // is as near in space and nowhere near in parameters.
        let beside = |degree: usize, knots: &[f64], t: f64| -> Vec<usize> {
            let spans: Vec<usize> = (degree..knots.len() - degree - 1)
                .filter(|&i| knots[i + 1] > knots[i])
                .collect();
            let here = span(degree, knots, t);
            let at = spans.iter().position(|&i| i == here).unwrap_or(0);
            spans[at.saturating_sub(1)..(at + 2).min(spans.len())].to_vec()
        };
        let mut found: Option<(f64, f64, f64)> = None;
        for &iu in &beside(self.degree_u, &self.knots_u, near.0) {
            for &iv in &beside(self.degree_v, &self.knots_v, near.1) {
                let from = (
                    near.0.clamp(self.knots_u[iu], self.knots_u[iu + 1]),
                    near.1.clamp(self.knots_v[iv], self.knots_v[iv + 1]),
                );
                let (a, b) = self.refine_in(p, from.0, from.1, iu, iv);
                if self.point(a, b).distance(p) <= within {
                    let far = (a - near.0).abs() + (b - near.1).abs();
                    if found.is_none_or(|f| far < f.0) {
                        found = Some((far, a, b));
                    }
                }
            }
        }
        found.map(|(_, a, b)| (a, b))
    }

    /// The distance from `p` to the box around the control points of the
    /// patch of spans `iu` and `iv`.
    fn patch_bound(&self, p: Point3, iu: usize, iv: usize) -> f64 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for i in iu - self.degree_u..=iu {
            for j in iv - self.degree_v..=iv {
                let q = self.points[i * self.count_v + j];
                for (k, x) in [q.x, q.y, q.z].into_iter().enumerate() {
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
        }
        let gap = |k: usize, x: f64| (lo[k] - x).max(x - hi[k]).max(0.0);
        let (gx, gy, gz) = (gap(0, p.x), gap(1, p.y), gap(2, p.z));
        scalar::sqrt(gx * gx + gy * gy + gz * gz)
    }

    /// Improves `best`, as `(distance, u, v)`, with the closest point to `p`
    /// on the patch of spans `iu` and `iv`: Newton's method from each
    /// sample of a grid over it nearer than its neighbours.
    /// The spans along `u` and along `v` that are not empty: the patches
    /// are each of the one with each of the other.
    fn spans(&self) -> (Vec<usize>, Vec<usize>) {
        let not_empty = |degree: usize, knots: &[f64]| -> Vec<usize> {
            (degree..knots.len() - degree - 1)
                .filter(|&i| knots[i + 1] > knots[i])
                .collect()
        };
        (
            not_empty(self.degree_u, &self.knots_u),
            not_empty(self.degree_v, &self.knots_v),
        )
    }

    /// The grid of samples of the patch of spans `iu` and `iv`, as kept.
    fn patch_samples(&self, iu: usize, iv: usize) -> &[Point3] {
        let all = self.samples.get_or_init(|| {
            let (su, sv) = self.spans();
            let mut all = Vec::with_capacity(su.len() * sv.len());
            for &a in &su {
                for &b in &sv {
                    all.push(self.sample_patch(a, b));
                }
            }
            all
        });
        let (su, sv) = self.spans();
        let a = su.iter().position(|&x| x == iu).unwrap_or(0);
        let b = sv.iter().position(|&x| x == iv).unwrap_or(0);
        &all[a * sv.len() + b]
    }

    /// The points of the patch of spans `iu` and `iv` at a grid of
    /// `8 degree + 1` samples each way, a row of `v` at a time. The grid
    /// shares its basis values along each line: the patch's weighted
    /// control points are summed along u once per row of samples, then
    /// along v.
    fn sample_patch(&self, iu: usize, iv: usize) -> Vec<Point3> {
        let (nu, nv) = (8 * self.degree_u, 8 * self.degree_v);
        let samples = |n: usize, lo: f64, hi: f64| -> Vec<f64> {
            (0..=n)
                .map(|k| lo + (hi - lo) * k as f64 / n as f64)
                .collect()
        };
        let us = samples(nu, self.knots_u[iu], self.knots_u[iu + 1]);
        let vs = samples(nv, self.knots_v[iv], self.knots_v[iv + 1]);
        let (dp, dq) = (self.degree_u, self.degree_v);
        let bv: Vec<Basis> = vs
            .iter()
            .map(|&v| basis(dq, &self.knots_v, iv, v, 0))
            .collect();
        let mut out = Vec::with_capacity((nu + 1) * (nv + 1));
        let mut row = [(Vec3::ZERO, 0.0); MAX_DEGREE + 1];
        for &u in &us {
            let bu = basis(dp, &self.knots_u, iu, u, 0);
            for (j, r) in row.iter_mut().enumerate().take(dq + 1) {
                *r = (Vec3::ZERO, 0.0);
                for (k, &b) in bu[0].iter().enumerate().take(dp + 1) {
                    let idx = (iu - dp + k) * self.count_v + (iv - dq + j);
                    let wb = b * self.weights[idx];
                    r.0 = r.0 + self.points[idx].to_vec() * wb;
                    r.1 += wb;
                }
            }
            for b in &bv {
                let (mut a, mut w) = (Vec3::ZERO, 0.0);
                for (r, &bj) in row.iter().zip(b[0].iter()).take(dq + 1) {
                    a = a + r.0 * bj;
                    w += r.1 * bj;
                }
                let s = a * (1.0 / w);
                out.push(Point3::from_array([s.x, s.y, s.z]));
            }
        }
        out
    }

    fn closest_in_patch(
        &self,
        p: Point3,
        iu: usize,
        iv: usize,
        best: &mut (f64, f64, f64),
        wide: bool,
    ) {
        let (nu, nv) = (8 * self.degree_u, 8 * self.degree_v);
        let place = |i: usize, n: usize, lo: f64, hi: f64| lo + (hi - lo) * i as f64 / n as f64;
        let at = |i: usize, j: usize| {
            (
                place(i, nu, self.knots_u[iu], self.knots_u[iu + 1]),
                place(j, nv, self.knots_v[iv], self.knots_v[iv + 1]),
            )
        };
        let places = self.patch_samples(iu, iv);
        let ds: Vec<f64> = places.iter().map(|q| q.distance(p)).collect();
        let d_at = |i: isize, j: isize| {
            if i < 0 || j < 0 || i > nu as isize || j > nv as isize {
                f64::INFINITY
            } else {
                ds[i as usize * (nv + 1) + j as usize]
            }
        };
        // The descent starts from each sample nearer than its
        // neighbours. That finds the nearest place unless the surface
        // folds back beside itself: there is then a place on each side
        // of the fold that nothing nearby is nearer than, and the one
        // sample nearer than its neighbours may be on the side `p` is
        // not. The descent from it stops across the fold from `p`, the
        // fold's width away, with the surface under `p` never tried: a
        // cup that folds at its lip had a point on its own wall found a
        // fiftieth off. So if what the first round finds is not `p`
        // itself, to within `SAME_PLACE`, a second round starts from
        // every sample that `p` is within a cell and a half of, nearest
        // or not. It was tried once without the grid being kept, and
        // made the booleans three times as slow; with it kept, a sample
        // costs a subtraction.
        let reach_at = |i: usize, j: usize| {
            let (ii, jj) = (i as isize, j as isize);
            [(ii - 1, jj), (ii + 1, jj), (ii, jj - 1), (ii, jj + 1)]
                .into_iter()
                .filter(|&(a, b)| a >= 0 && b >= 0 && a <= nu as isize && b <= nv as isize)
                .map(|(a, b)| {
                    places[a as usize * (nv + 1) + b as usize].distance(places[i * (nv + 1) + j])
                })
                .fold(0.0, f64::max)
        };
        for second in [false, true] {
            if second && (!wide || best.0 <= SAME_PLACE) {
                break;
            }
            for i in 0..=nu {
                for j in 0..=nv {
                    let (ii, jj) = (i as isize, j as isize);
                    let here = d_at(ii, jj);
                    let lowest = here <= d_at(ii - 1, jj)
                        && here <= d_at(ii + 1, jj)
                        && here <= d_at(ii, jj - 1)
                        && here <= d_at(ii, jj + 1);
                    if lowest == second || (second && here > 1.5 * reach_at(i, j)) {
                        continue;
                    }
                    let (u, v) = at(i, j);
                    let (u, v) = self.refine(p, u, v);
                    let d = self.point(u, v).distance(p);
                    let (d, u, v) = if d <= here {
                        (d, u, v)
                    } else {
                        (here, at(i, j).0, at(i, j).1)
                    };
                    if d < best.0 {
                        *best = (d, u, v);
                    }
                }
            }
        }
    }

    /// Newton's method on the distance to `p`, from `(u, v)`: within the
    /// patch of knot spans holding it, and on into the next where it
    /// comes to the patch's edge.
    fn refine(&self, p: Point3, u: f64, v: f64) -> (f64, f64) {
        // On a knot line the point borders two spans: try both.
        let spans = |degree: usize, knots: &[f64], t: f64| {
            let i = span(degree, knots, t);
            let mut out = vec![i];
            out.extend(span_before(degree, knots, i, t));
            out
        };
        let mut best = (self.point(u, v).distance(p), u, v);
        // Within a patch the descent stops at the patch's edge when the
        // point lies beyond it, in the next. It is taken up there, from
        // where it stopped: over a knot line the surface is one surface,
        // and the place found is still the one gone on to from `(u, v)`,
        // not another the surface has as near. A few patches at most:
        // from close by, as every use here is, one is the rule.
        for _ in 0..8 {
            let (from_u, from_v) = (best.1, best.2);
            let mut nearer = false;
            for &iu in &spans(self.degree_u, &self.knots_u, from_u) {
                for &iv in &spans(self.degree_v, &self.knots_v, from_v) {
                    let (a, b) = self.refine_in(p, from_u, from_v, iu, iv);
                    let d = self.point(a, b).distance(p);
                    if d < best.0 {
                        best = (d, a, b);
                        nearer = true;
                    }
                }
            }
            if !nearer {
                break;
            }
        }
        (best.1, best.2)
    }

    /// Newton's method within the patch of spans `iu` and `iv`.
    fn refine_in(&self, p: Point3, mut u: f64, mut v: f64, iu: usize, iv: usize) -> (f64, f64) {
        let (u0, u1) = (self.knots_u[iu], self.knots_u[iu + 1]);
        let (v0, v1) = (self.knots_v[iv], self.knots_v[iv + 1]);
        let dist = |u: f64, v: f64| self.point(u, v).distance(p);
        let mut here = dist(u, v);
        for _ in 0..60 {
            let d = self.derivatives(u, v);
            let r = d.point - p;
            let (gu, gv) = (r.dot(d.du), r.dot(d.dv));
            // A coordinate held at the patch's edge, with the descent
            // pushing it further out, stays there; the other moves alone.
            let held_u = (u <= u0 && gu > 0.0) || (u >= u1 && gu < 0.0);
            let held_v = (v <= v0 && gv > 0.0) || (v >= v1 && gv < 0.0);
            if held_u && held_v {
                break;
            }
            // Newton on the gradient of |S − p|² / 2, and Gauss–Newton,
            // whose matrix is never indefinite, if Newton does not help.
            let solve = |huu: f64, huv: f64, hvv: f64| -> Option<(f64, f64)> {
                match (held_u, held_v) {
                    (true, false) => (hvv > 0.0).then(|| (0.0, gv / hvv)),
                    (false, true) => (huu > 0.0).then(|| (gu / huu, 0.0)),
                    _ => {
                        let det = huu * hvv - huv * huv;
                        (det > 0.0)
                            .then(|| ((hvv * gu - huv * gv) / det, (huu * gv - huv * gu) / det))
                    }
                }
            };
            let newton = solve(
                d.du.dot(d.du) + r.dot(d.duu),
                d.du.dot(d.dv) + r.dot(d.duv),
                d.dv.dot(d.dv) + r.dot(d.dvv),
            );
            let gauss = solve(d.du.dot(d.du), d.du.dot(d.dv), d.dv.dot(d.dv));
            // Where the surface comes to a point one coordinate moves
            // nothing, both matrices are singular and neither step exists.
            // Then each coordinate that does move the point is tried by
            // itself, which leaves the pole; from beside it the steps
            // above work again.
            let (euu, evv) = (d.du.dot(d.du), d.dv.dot(d.dv));
            let along_v = (!held_v && evv > 0.0 && euu <= 1e-12 * evv).then(|| (0.0, gv / evv));
            let along_u = (!held_u && euu > 0.0 && evv <= 1e-12 * euu).then(|| (gu / euu, 0.0));
            let mut moved = false;
            for step in [newton, gauss, along_v, along_u].into_iter().flatten() {
                let mut k = 1.0;
                for _ in 0..30 {
                    let (nu_, nv_) = (
                        (u - k * step.0).clamp(u0, u1),
                        (v - k * step.1).clamp(v0, v1),
                    );
                    // A step that no longer changes the parameters has
                    // converged; shortening it further cannot help.
                    let negligible =
                        (nu_ - u).abs() + (nv_ - v).abs() <= 1e-15 * (1.0 + u.abs() + v.abs());
                    if negligible {
                        break;
                    }
                    let there = dist(nu_, nv_);
                    if there < here {
                        moved = true;
                        u = nu_;
                        v = nv_;
                        here = there;
                        break;
                    }
                    k *= 0.5;
                }
                if moved {
                    break;
                }
            }
            if !moved {
                break;
            }
        }
        (u, v)
    }

    /// Bounds on `|∂S/∂u|` and `|∂S/∂v|` over the whole surface, from the
    /// control net: a B-spline's derivative is a B-spline whose control
    /// points are scaled differences of its own, so its size is at most the
    /// largest of them; a rational surface's is larger by at most the square
    /// of its weights' spread.
    pub fn speed_bounds(&self) -> (f64, f64) {
        let (wmin, wmax) = self
            .weights
            .iter()
            .fold((f64::INFINITY, 0.0_f64), |(a, b), &w| (a.min(w), b.max(w)));
        let spread = (wmax / wmin) * (wmax / wmin);
        let (p, q) = (self.degree_u, self.degree_v);
        let at = |i: usize, j: usize| self.points[i * self.count_v + j];
        let mut su: f64 = 0.0;
        for i in 0..self.count_u - 1 {
            let gap = self.knots_u[i + p + 1] - self.knots_u[i + 1];
            if gap > 0.0 {
                for j in 0..self.count_v {
                    su = su.max(at(i + 1, j).distance(at(i, j)) * p as f64 / gap);
                }
            }
        }
        let mut sv: f64 = 0.0;
        for j in 0..self.count_v - 1 {
            let gap = self.knots_v[j + q + 1] - self.knots_v[j + 1];
            if gap > 0.0 {
                for i in 0..self.count_u {
                    sv = sv.max(at(i, j + 1).distance(at(i, j)) * q as f64 / gap);
                }
            }
        }
        (su * spread, sv * spread)
    }

    /// The surface moved by a rigid transform.
    pub fn transformed(&self, t: &Transform3) -> Self {
        Self {
            points: self.points.iter().map(|&p| t.apply_point(p)).collect(),
            samples: std::sync::OnceLock::new(),
            ..self.clone()
        }
    }
}

/// The weight of a rational quadratic's middle point for an arc of
/// `angle` radians: `cos(angle / 2)`.
pub fn arc_weight(angle: f64) -> f64 {
    scalar::cos(angle / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mogambo_testkit::Rng;

    fn tol() -> Tolerance {
        Tolerance::default()
    }

    /// A full circle of radius `r` as nine-point rational quadratic.
    fn circle(r: f64) -> NurbsCurve {
        let w = arc_weight(scalar::PI / 2.0);
        let pts = [
            (1.0, 0.0),
            (1.0, 1.0),
            (0.0, 1.0),
            (-1.0, 1.0),
            (-1.0, 0.0),
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (1.0, 0.0),
        ];
        NurbsCurve::new(
            &tol(),
            2,
            vec![
                0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
            ],
            pts.iter()
                .map(|&(x, y)| Point3::new(r * x, r * y, 0.0))
                .collect(),
            (0..9).map(|k| if k % 2 == 1 { w } else { 1.0 }).collect(),
        )
        .unwrap()
    }

    #[test]
    fn a_rational_circle_is_exact() {
        let c = circle(7.0);
        for k in 0..=1000 {
            let p = c.point(k as f64 / 1000.0);
            let r = scalar::sqrt(p.x * p.x + p.y * p.y);
            assert!((r - 7.0).abs() < 1e-12, "{r}");
        }
    }

    fn random_curve(rng: &mut Rng) -> NurbsCurve {
        let degree = 1 + rng.index(4);
        let n = degree + 1 + rng.index(5);
        let inner = n - degree - 1;
        let mut knots = vec![0.0; degree + 1];
        let mut cuts: Vec<f64> = (0..inner).map(|_| rng.uniform(0.05, 0.95)).collect();
        cuts.sort_by(f64::total_cmp);
        knots.extend(cuts);
        knots.extend(vec![1.0; degree + 1]);
        NurbsCurve::new(
            &tol(),
            degree,
            knots,
            (0..n).map(|_| rng.point_in_cube(50.0)).collect(),
            (0..n).map(|_| rng.uniform(0.5, 2.0)).collect(),
        )
        .unwrap()
    }

    #[test]
    fn curve_derivatives_match_finite_differences() {
        let mut rng = Rng::new(17);
        for _ in 0..300 {
            let c = random_curve(&mut rng);
            let t = rng.uniform(0.02, 0.98);
            // Away from knots, where derivatives may jump.
            if c.knots().iter().any(|k| (k - t).abs() < 2e-4) {
                continue;
            }
            let h = 1e-6;
            let d = c.derivatives(t);
            let first = (c.point(t + h) - c.point(t - h)) * (0.5 / h);
            let scale = d.first.norm().max(1.0);
            assert!(
                (first - d.first).norm() < 1e-4 * scale,
                "degree {}",
                c.degree()
            );
            if c.degree() >= 2 {
                let second = (c.derivatives(t + h).first - c.derivatives(t - h).first) * (0.5 / h);
                assert!((second - d.second).norm() < 1e-3 * d.second.norm().max(1.0) * scale);
            }
        }
    }

    #[test]
    fn curve_projection_beats_dense_sampling() {
        let mut rng = Rng::new(18);
        for _ in 0..100 {
            let c = random_curve(&mut rng);
            let p = rng.point_in_cube(60.0);
            let best = c.point(c.closest_parameter(p)).distance(p);
            let sampled = (0..=20_000)
                .map(|k| c.point(k as f64 / 20_000.0).distance(p))
                .fold(f64::INFINITY, f64::min);
            assert!(best <= sampled + 1e-9, "{best} vs {sampled}");
        }
    }

    /// A quarter of a cylinder of radius `r` and height `h`: a rational
    /// quadratic arc in `u` swept linearly in `v`.
    fn cylinder_patch(r: f64, h: f64) -> NurbsSurface {
        let w = arc_weight(scalar::PI / 2.0);
        let arc = [(r, 0.0, 1.0), (r, r, w), (0.0, r, 1.0)];
        let mut points = Vec::new();
        let mut weights = Vec::new();
        for &(x, y, wt) in &arc {
            for z in [0.0, h] {
                points.push(Point3::new(x, y, z));
                weights.push(wt);
            }
        }
        NurbsSurface::new(
            &tol(),
            2,
            1,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            3,
            2,
            points,
            weights,
        )
        .unwrap()
    }

    #[test]
    fn a_rational_cylinder_patch_is_exact_with_outward_normals() {
        let s = cylinder_patch(4.0, 10.0);
        for i in 0..=20 {
            for j in 0..=20 {
                let (u, v) = (i as f64 / 20.0, j as f64 / 20.0);
                let p = s.point(u, v);
                assert!((scalar::sqrt(p.x * p.x + p.y * p.y) - 4.0).abs() < 1e-12);
                assert!((p.z - 10.0 * v).abs() < 1e-12);
                let n = s.normal(u, v);
                // Along u the arc turns anticlockwise, along v it rises, so
                // du × dv points outward.
                assert!(n.dot(Vec3::new(p.x, p.y, 0.0)) > 0.0);
            }
        }
    }

    #[test]
    fn surface_derivatives_and_projection() {
        let s = cylinder_patch(4.0, 10.0);
        let h = 1e-6;
        for (u, v) in [(0.3, 0.4), (0.7, 0.1), (0.5, 0.9)] {
            let d = s.derivatives(u, v);
            let du = (s.point(u + h, v) - s.point(u - h, v)) * (0.5 / h);
            let dv = (s.point(u, v + h) - s.point(u, v - h)) * (0.5 / h);
            assert!((du - d.du).norm() < 1e-5 * d.du.norm());
            assert!((dv - d.dv).norm() < 1e-5 * d.dv.norm().max(1.0));
            let duu = (s.derivatives(u + h, v).du - s.derivatives(u - h, v).du) * (0.5 / h);
            assert!((duu - d.duu).norm() < 1e-3 * d.duu.norm().max(1.0));
            let duv = (s.derivatives(u, v + h).du - s.derivatives(u, v - h).du) * (0.5 / h);
            assert!((duv - d.duv).norm() < 1e-4);
        }
        // A point outside the cylinder projects onto it along the radius.
        let p = Point3::new(6.0, 6.0, 3.0);
        let (u, v) = s.closest_parameters(p);
        let q = s.point(u, v);
        let expect = Point3::new(4.0 / scalar::sqrt(2.0), 4.0 / scalar::sqrt(2.0), 3.0);
        assert!(q.distance(expect) < 1e-10, "{q:?}");
    }

    #[test]
    fn surface_projection_beats_dense_sampling() {
        let mut rng = Rng::new(19);
        for _ in 0..20 {
            let (p, q) = (1 + rng.index(3), 1 + rng.index(3));
            let (nu, nv) = (p + 1 + rng.index(3), q + 1 + rng.index(3));
            let knots = |rng: &mut Rng, d: usize, n: usize| {
                let mut k = vec![0.0; d + 1];
                let mut cuts: Vec<f64> = (0..n - d - 1).map(|_| rng.uniform(0.1, 0.9)).collect();
                cuts.sort_by(f64::total_cmp);
                k.extend(cuts);
                k.extend(vec![1.0; d + 1]);
                k
            };
            let (ku, kv) = (knots(&mut rng, p, nu), knots(&mut rng, q, nv));
            // A gently curved sheet over a grid, so it does not fold.
            let points = (0..nu * nv)
                .map(|k| {
                    Point3::new(
                        (k / nv) as f64 * 10.0,
                        (k % nv) as f64 * 10.0,
                        rng.uniform(-4.0, 4.0),
                    )
                })
                .collect();
            let s = NurbsSurface::new(
                &tol(),
                p,
                q,
                ku,
                kv,
                nu,
                nv,
                points,
                (0..nu * nv).map(|_| rng.uniform(0.7, 1.4)).collect(),
            )
            .unwrap();
            let target = Point3::new(
                rng.uniform(-5.0, 40.0),
                rng.uniform(-5.0, 40.0),
                rng.uniform(-10.0, 10.0),
            );
            let (u, v) = s.closest_parameters(target);
            let best = s.point(u, v).distance(target);
            let mut sampled = (f64::INFINITY, 0.0, 0.0);
            for i in 0..=150 {
                for j in 0..=150 {
                    let (su, sv) = (i as f64 / 150.0, j as f64 / 150.0);
                    let d = s.point(su, sv).distance(target);
                    if d < sampled.0 {
                        sampled = (d, su, sv);
                    }
                }
            }
            assert!(
                best <= sampled.0 + 1e-9,
                "{best} at {u},{v} vs {sampled:?}; degrees {:?} knots {:?}",
                s.degrees(),
                s.knots()
            );
        }
    }

    #[test]
    fn bad_knots_and_weights_are_refused() {
        let pts = vec![
            Point3::ORIGIN,
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(2.0, 1.0, 0.0),
        ];
        let ok = |k: Vec<f64>, w: Vec<f64>| NurbsCurve::new(&tol(), 2, k, pts.clone(), w);
        assert!(ok(vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![1.0; 3]).is_ok());
        assert!(ok(vec![0.0, 0.0, 0.5, 1.0, 1.0, 1.0], vec![1.0; 3]).is_err());
        assert!(ok(vec![0.0, 0.0, 0.0, 1.0, 1.0], vec![1.0; 3]).is_err());
        assert!(ok(vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![1.0, -1.0, 1.0]).is_err());
    }
}
