//! A smooth curve through points.
//!
//! The curve is the cubic spline through the points in order, its bend
//! changing without a jump from one point to the next. It is walked by
//! the straight distance between the points. An open one stops bending at
//! its two ends; a closed one runs smoothly through its first point
//! again. It comes out as cubic Bézier pieces, one between each point and
//! the next.

use mogambo_math::scalar;

/// One cubic Bézier piece: its two ends and, between them, the two
/// points that shape it.
pub type Bezier = [[f64; 2]; 4];

/// Solves a system whose row `i` is `a[i]·x[i-1] + b[i]·x[i] + c[i]·x[i+1]
/// = r[i]`, the first row having no `a` and the last no `c`.
fn tridiagonal(a: &[f64], b: &[f64], c: &[f64], r: &[f64]) -> Vec<f64> {
    let n = r.len();
    let mut cp = vec![0.0; n];
    let mut x = vec![0.0; n];
    let mut pivot = b[0];
    x[0] = r[0] / pivot;
    for i in 1..n {
        cp[i] = c[i - 1] / pivot;
        pivot = b[i] - a[i] * cp[i];
        x[i] = (r[i] - a[i] * x[i - 1]) / pivot;
    }
    for i in (0..n.saturating_sub(1)).rev() {
        x[i] -= cp[i + 1] * x[i + 1];
    }
    x
}

/// As [`tridiagonal`], but the rows go round: the first row's `a` is the
/// last unknown's and the last row's `c` the first's. There are three
/// rows or more.
fn cyclic(a: &[f64], b: &[f64], c: &[f64], r: &[f64]) -> Vec<f64> {
    let n = r.len();
    // The two corner terms are taken out as one outer product, and put
    // back by Sherman and Morrison's formula.
    let gamma = -b[0];
    let mut bb = b.to_vec();
    bb[0] = b[0] - gamma;
    bb[n - 1] = b[n - 1] - a[0] * c[n - 1] / gamma;
    let mut u = vec![0.0; n];
    u[0] = gamma;
    u[n - 1] = c[n - 1];
    let y = tridiagonal(a, &bb, c, r);
    let z = tridiagonal(a, &bb, c, &u);
    let last = a[0] / gamma;
    let factor = (y[0] + last * y[n - 1]) / (1.0 + z[0] + last * z[n - 1]);
    (0..n).map(|i| y[i] - factor * z[i]).collect()
}

/// The pieces of the curve through `points`, one from each point to the
/// next, and when `closed` one more from the last back to the first.
///
/// `None` if there are fewer than two points, or fewer than three for a
/// closed curve, or if a point lies within `resolution` of the next.
pub fn spline_through(points: &[[f64; 2]], closed: bool, resolution: f64) -> Option<Vec<Bezier>> {
    spline_with_ends(points, closed, [None, None], resolution)
}

/// As [`spline_through`], with the direction an open curve leaves its
/// first point in, or arrives at its last in, or both, given as unit
/// vectors. An end given none does not bend. The curve passes a given
/// end at one length a length walked, as it is walked everywhere by the
/// straight distance between its points. A closed curve has no ends, and
/// with any given there is `None`.
pub fn spline_with_ends(
    points: &[[f64; 2]],
    closed: bool,
    ends: [Option<[f64; 2]>; 2],
    resolution: f64,
) -> Option<Vec<Bezier>> {
    let n = points.len();
    if n < 2 || (closed && (n < 3 || ends != [None, None])) {
        return None;
    }
    let pieces = if closed { n } else { n - 1 };
    let next = |i: usize| (i + 1) % n;
    let mut h = Vec::with_capacity(pieces);
    for i in 0..pieces {
        let (p, q) = (points[i], points[next(i)]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let len = scalar::sqrt(dx * dx + dy * dy);
        if !len.is_finite() || len <= resolution {
            return None;
        }
        h.push(len);
    }
    // The second derivative at each point, one coordinate at a time.
    let mut second = vec![[0.0; 2]; n];
    for axis in 0..2 {
        let slope = |i: usize| (points[next(i)][axis] - points[i][axis]) / h[i];
        if closed {
            let before = |i: usize| (i + n - 1) % n;
            let a: Vec<f64> = (0..n).map(|i| h[before(i)]).collect();
            let b: Vec<f64> = (0..n).map(|i| 2.0 * (h[before(i)] + h[i])).collect();
            let r: Vec<f64> = (0..n)
                .map(|i| 6.0 * (slope(i) - slope(before(i))))
                .collect();
            for (i, m) in cyclic(&a, &b, &h, &r).into_iter().enumerate() {
                second[i][axis] = m;
            }
        } else {
            // A row to each point. Between the ends, the bend may not
            // jump; an end either does not bend, or leaves or arrives in
            // the direction given.
            let last = n - 1;
            let (mut a, mut b, mut c, mut r) =
                (vec![0.0; n], vec![1.0; n], vec![0.0; n], vec![0.0; n]);
            for i in 1..last {
                a[i] = h[i - 1];
                b[i] = 2.0 * (h[i - 1] + h[i]);
                c[i] = h[i];
                r[i] = 6.0 * (slope(i) - slope(i - 1));
            }
            if let Some(leaving) = ends[0] {
                b[0] = 2.0 * h[0];
                c[0] = h[0];
                r[0] = 6.0 * (slope(0) - leaving[axis]);
            }
            if let Some(arriving) = ends[1] {
                a[last] = h[last - 1];
                b[last] = 2.0 * h[last - 1];
                r[last] = 6.0 * (arriving[axis] - slope(last - 1));
            }
            for (i, m) in tridiagonal(&a, &b, &c, &r).into_iter().enumerate() {
                second[i][axis] = m;
            }
        }
    }
    let mut out = Vec::with_capacity(pieces);
    for i in 0..pieces {
        let j = next(i);
        let (p, q) = (points[i], points[j]);
        let mut piece = [p, p, q, q];
        for axis in 0..2 {
            let slope = (q[axis] - p[axis]) / h[i];
            let (m0, m1) = (second[i][axis], second[j][axis]);
            // The curve's speed at the two ends, times the piece's length.
            let leaving = (slope - h[i] * (2.0 * m0 + m1) / 6.0) * h[i];
            let arriving = (slope + h[i] * (m0 + 2.0 * m1) / 6.0) * h[i];
            piece[1][axis] = p[axis] + leaving / 3.0;
            piece[2][axis] = q[axis] - arriving / 3.0;
        }
        out.push(piece);
    }
    Some(out)
}

/// The point of a piece at `t`, from 0 at its start to 1 at its end.
pub fn bezier_point(b: &Bezier, t: f64) -> [f64; 2] {
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    let mut p = [0.0; 2];
    for (k, wk) in w.iter().enumerate() {
        p[0] += wk * b[k][0];
        p[1] += wk * b[k][1];
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12
    }

    #[test]
    fn points_in_a_row_give_a_straight_curve() {
        // Unevenly spaced on y = 2x + 1: nothing bends, so each piece's
        // shaping points lie a third and two thirds of the way along it.
        let xs = [0.0, 1.0, 4.0, 5.5, 9.0];
        let pts: Vec<[f64; 2]> = xs.iter().map(|&x| [x, 2.0 * x + 1.0]).collect();
        let pieces = spline_through(&pts, false, 1e-9).unwrap();
        assert_eq!(pieces.len(), 4);
        for (i, b) in pieces.iter().enumerate() {
            let (p, q) = (pts[i], pts[i + 1]);
            let at = |f: f64| [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f];
            assert!(near(b[0], p) && near(b[3], q));
            assert!(near(b[1], at(1.0 / 3.0)), "{b:?}");
            assert!(near(b[2], at(2.0 / 3.0)), "{b:?}");
        }
    }

    #[test]
    fn a_closed_curve_through_a_square_s_corners() {
        // Through (r,0), (0,r), (-r,0), (0,-r), equal steps apart. By
        // hand, with the step as the unit: the second derivatives of x
        // are (-3r, 0, 3r, 0), from (M[i-1] + 4M[i] + M[i+1])/6 being
        // the second difference of (r, 0, -r, 0); so on the first piece
        // x = r(1.5s - 0.5s^3) with s = 1 - t, and y the same in t. That
        // leaves the first point going straight up at 1.5r a step, and
        // arrives at the second going straight left: the shaping points
        // are (r, r/2) and (r/2, r).
        let r = 10.0;
        let pts = [[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r]];
        let pieces = spline_through(&pts, true, 1e-9).unwrap();
        assert_eq!(pieces.len(), 4);
        let first = pieces[0];
        assert!(near(first[0], [r, 0.0]) && near(first[3], [0.0, r]));
        assert!(near(first[1], [r, r / 2.0]), "{first:?}");
        assert!(near(first[2], [r / 2.0, r]), "{first:?}");
        // Halfway: 1.5/2 - 0.5/8 = 0.6875 of r, in both.
        assert!(near(bezier_point(&first, 0.5), [0.6875 * r, 0.6875 * r]));
        // The last piece comes back to the start as smoothly.
        let last = pieces[3];
        assert!(near(last[3], [r, 0.0]) && near(last[2], [r, -r / 2.0]));
    }

    #[test]
    fn an_open_curve_does_not_bend_at_its_ends() {
        let pts = [[0.0, 0.0], [3.0, 2.0], [7.0, -1.0], [10.0, 4.0]];
        let pieces = spline_through(&pts, false, 1e-9).unwrap();
        // The second derivative of a Bézier piece at its start is
        // 6(b0 - 2 b1 + b2), and at its end 6(b1 - 2 b2 + b3).
        let (a, z) = (pieces[0], pieces[2]);
        for axis in 0..2 {
            assert!((a[0][axis] - 2.0 * a[1][axis] + a[2][axis]).abs() < 1e-12);
            assert!((z[1][axis] - 2.0 * z[2][axis] + z[3][axis]).abs() < 1e-12);
        }
        // And where two pieces meet, direction and bend agree.
        for w in pieces.windows(2) {
            let (b, c) = (w[0], w[1]);
            let step = |q: &Bezier| {
                let (dx, dy) = (q[3][0] - q[0][0], q[3][1] - q[0][1]);
                scalar::sqrt(dx * dx + dy * dy)
            };
            let (hb, hc) = (step(&b), step(&c));
            for axis in 0..2 {
                let out = 3.0 * (b[3][axis] - b[2][axis]) / hb;
                let on = 3.0 * (c[1][axis] - c[0][axis]) / hc;
                assert!((out - on).abs() < 1e-12);
                let bend_out = 6.0 * (b[1][axis] - 2.0 * b[2][axis] + b[3][axis]) / (hb * hb);
                let bend_on = 6.0 * (c[0][axis] - 2.0 * c[1][axis] + c[2][axis]) / (hc * hc);
                assert!((bend_out - bend_on).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn ends_leave_and_arrive_as_given() {
        // Two points 12 apart, leaving straight up and arriving heading
        // straight on. The one piece is then the cubic with those ends
        // and speeds of one length a length: its shaping points are a
        // third of 12 along each direction, (0, 4) and (8, 0).
        let pts = [[0.0, 0.0], [12.0, 0.0]];
        let ends = [Some([0.0, 1.0]), Some([1.0, 0.0])];
        let pieces = spline_with_ends(&pts, false, ends, 1e-9).unwrap();
        assert_eq!(pieces.len(), 1);
        assert!(near(pieces[0][1], [0.0, 4.0]), "{:?}", pieces[0]);
        assert!(near(pieces[0][2], [8.0, 0.0]), "{:?}", pieces[0]);
        // Through more points: each end as given, at that speed, and
        // nothing jumping between.
        let pts = [[0.0, 0.0], [3.0, 2.0], [7.0, -1.0], [10.0, 4.0]];
        let ends = [Some([0.6, 0.8]), None];
        let pieces = spline_with_ends(&pts, false, ends, 1e-9).unwrap();
        let first = pieces[0];
        let h = scalar::sqrt(13.0);
        for axis in 0..2 {
            let leaving = 3.0 * (first[1][axis] - first[0][axis]) / h;
            assert!((leaving - [0.6, 0.8][axis]).abs() < 1e-12);
            // The far end, given nothing, does not bend.
            let z = pieces[2];
            assert!((z[1][axis] - 2.0 * z[2][axis] + z[3][axis]).abs() < 1e-12);
        }
        for w in pieces.windows(2) {
            let (b, c) = (w[0], w[1]);
            let step = |q: &Bezier| {
                let (dx, dy) = (q[3][0] - q[0][0], q[3][1] - q[0][1]);
                scalar::sqrt(dx * dx + dy * dy)
            };
            let (hb, hc) = (step(&b), step(&c));
            for axis in 0..2 {
                let out = 3.0 * (b[3][axis] - b[2][axis]) / hb;
                let on = 3.0 * (c[1][axis] - c[0][axis]) / hc;
                assert!((out - on).abs() < 1e-12);
                let bend_out = 6.0 * (b[1][axis] - 2.0 * b[2][axis] + b[3][axis]) / (hb * hb);
                let bend_on = 6.0 * (c[0][axis] - 2.0 * c[1][axis] + c[2][axis]) / (hc * hc);
                assert!((bend_out - bend_on).abs() < 1e-12);
            }
        }
        // A closed curve has no ends.
        let ring = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert!(spline_with_ends(&ring, true, [Some([1.0, 0.0]), None], 1e-9).is_none());
    }

    #[test]
    fn too_few_or_doubled_points_give_no_curve() {
        assert!(spline_through(&[[0.0, 0.0]], false, 1e-9).is_none());
        assert!(spline_through(&[[0.0, 0.0], [1.0, 0.0]], true, 1e-9).is_none());
        assert!(spline_through(&[[0.0, 0.0], [0.0, 0.0], [1.0, 0.0]], false, 1e-9).is_none());
        // Closed, the last point must not sit on the first.
        assert!(spline_through(&[[0.0, 0.0], [1.0, 0.0], [0.0, 0.0]], true, 1e-9).is_none());
    }
}
