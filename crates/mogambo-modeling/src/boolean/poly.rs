//! Polynomials of one variable and their real roots on an interval.
//!
//! Coefficients are stored lowest power first. Roots are isolated exactly:
//! the roots of the derivative split the interval into pieces on which the
//! polynomial is monotone, so each piece holds at most one root, found by
//! bisection. Nothing depends on a starting guess, and the result is the
//! same on every platform.

/// `Σ c[i] xⁱ`, by Horner's rule.
pub(crate) fn eval(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, &k| acc * x + k)
}

pub(crate) fn add(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; a.len().max(b.len())];
    for (i, &k) in a.iter().enumerate() {
        out[i] += k;
    }
    for (i, &k) in b.iter().enumerate() {
        out[i] += k;
    }
    out
}

pub(crate) fn sub(a: &[f64], b: &[f64]) -> Vec<f64> {
    add(a, &scale(b, -1.0))
}

pub(crate) fn mul(a: &[f64], b: &[f64]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, &x) in a.iter().enumerate() {
        for (j, &y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    out
}

pub(crate) fn scale(a: &[f64], k: f64) -> Vec<f64> {
    a.iter().map(|&x| x * k).collect()
}

fn derivative(c: &[f64]) -> Vec<f64> {
    c.iter()
        .enumerate()
        .skip(1)
        .map(|(i, &k)| k * i as f64)
        .collect()
}

/// The index of the highest non-zero coefficient, if any.
fn degree(c: &[f64]) -> Option<usize> {
    c.iter().rposition(|&k| k != 0.0)
}

/// Where the polynomial changes sign in `[lo, hi]`, in increasing order,
/// and the points in between where its derivative does, at which it may
/// touch zero without crossing.
pub(crate) fn crossings_and_turns(c: &[f64], lo: f64, hi: f64) -> (Vec<f64>, Vec<f64>) {
    let Some(n) = degree(c) else {
        return (Vec::new(), Vec::new());
    };
    let c = &c[..=n];
    let turns = if n >= 2 {
        crossings_and_turns(&derivative(c), lo, hi).0
    } else {
        Vec::new()
    };
    let mut points = Vec::with_capacity(turns.len() + 2);
    points.push(lo);
    points.extend(turns.iter().copied().filter(|&x| x > lo && x < hi));
    points.push(hi);
    let mut roots = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (fa, fb) = (eval(c, a), eval(c, b));
        if fa == 0.0 {
            if roots.last() != Some(&a) {
                roots.push(a);
            }
            continue;
        }
        if fb == 0.0 || (fa < 0.0) == (fb < 0.0) {
            continue;
        }
        roots.push(bisect(c, a, b, fa));
    }
    if eval(c, hi) == 0.0 && roots.last() != Some(&hi) {
        roots.push(hi);
    }
    (roots, turns)
}

/// The root in `(a, b)`, where the polynomial is monotone and has value
/// `fa` at `a` and the opposite sign at `b`.
fn bisect(c: &[f64], mut a: f64, mut b: f64, fa: f64) -> f64 {
    let negative_at_a = fa < 0.0;
    for _ in 0..200 {
        let m = a + (b - a) / 2.0;
        if m <= a || m >= b {
            break;
        }
        let fm = eval(c, m);
        if fm == 0.0 {
            return m;
        }
        if (fm < 0.0) == negative_at_a {
            a = m;
        } else {
            b = m;
        }
    }
    a + (b - a) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_simple_root_of_a_product() {
        // (x − 1)(x + 2)(x − 0.5)(x − 3)
        let p = mul(
            &mul(&[-1.0, 1.0], &[2.0, 1.0]),
            &mul(&[-0.5, 1.0], &[-3.0, 1.0]),
        );
        let (roots, _) = crossings_and_turns(&p, -10.0, 10.0);
        let want = [-2.0, 0.5, 1.0, 3.0];
        assert_eq!(roots.len(), 4);
        for (r, w) in roots.iter().zip(want) {
            assert!((r - w).abs() < 1e-12, "{r} vs {w}");
        }
    }

    #[test]
    fn a_double_root_is_a_turn_not_a_crossing() {
        // (x − 1)²(x + 1)
        let p = mul(&mul(&[-1.0, 1.0], &[-1.0, 1.0]), &[1.0, 1.0]);
        let (roots, turns) = crossings_and_turns(&p, -5.0, 5.0);
        // The double root is found as a turn, and as a root only if the
        // polynomial is exactly zero there.
        assert!((roots[0] + 1.0).abs() < 1e-12);
        assert!(roots[1..].iter().all(|r| (r - 1.0).abs() < 1e-9));
        assert!(turns.iter().any(|t| (t - 1.0).abs() < 1e-9));
    }

    #[test]
    fn roots_outside_the_interval_are_ignored() {
        let (roots, _) = crossings_and_turns(&[-4.0, 0.0, 1.0], 0.0, 10.0);
        assert_eq!(roots, vec![2.0]);
    }
}
