//! Small dense linear algebra: Householder QR, damped least squares, rank
//! and null space.
//!
//! Everything here performs the same operations in the same order on every
//! platform. Ties in pivot selection go to the lowest index.

use mogambo_math::scalar;

/// A dense matrix stored by rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Matrix {
    /// A matrix of zeros.
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    /// The entry at row `r`, column `c`.
    pub fn get(&self, r: usize, c: usize) -> f64 {
        self.data[r * self.cols + c]
    }

    /// Sets the entry at row `r`, column `c`.
    pub fn set(&mut self, r: usize, c: usize, v: f64) {
        self.data[r * self.cols + c] = v;
    }

    /// The transpose.
    pub fn transpose(&self) -> Self {
        let mut t = Self::zeros(self.cols, self.rows);
        for r in 0..self.rows {
            for c in 0..self.cols {
                t.set(c, r, self.get(r, c));
            }
        }
        t
    }
}

/// Applies the Householder reflection that zeroes column `k` of `a` below
/// row `k` to columns `k..` of `a` and to `extra` (a right-hand side).
/// Returns the new diagonal entry.
fn householder_step(a: &mut Matrix, k: usize, extra: &mut [f64]) -> f64 {
    let m = a.rows;
    let mut norm = 0.0;
    for i in k..m {
        norm += a.get(i, k) * a.get(i, k);
    }
    let norm = scalar::sqrt(norm);
    if norm == 0.0 {
        return 0.0;
    }
    let alpha = if a.get(k, k) > 0.0 { -norm } else { norm };
    // v = x - alpha e1, stored in a temporary.
    let mut v: Vec<f64> = (k..m).map(|i| a.get(i, k)).collect();
    v[0] -= alpha;
    let vv: f64 = v.iter().map(|x| x * x).sum();
    if vv == 0.0 {
        return alpha;
    }
    for c in k..a.cols {
        let dot: f64 = (k..m).map(|i| v[i - k] * a.get(i, c)).sum();
        let s = 2.0 * dot / vv;
        for i in k..m {
            a.set(i, c, a.get(i, c) - s * v[i - k]);
        }
    }
    if !extra.is_empty() {
        let dot: f64 = (k..m).map(|i| v[i - k] * extra[i]).sum();
        let s = 2.0 * dot / vv;
        for i in k..m {
            extra[i] -= s * v[i - k];
        }
    }
    alpha
}

/// Solves `min |J d + r|^2 + lambda |d|^2` for `d`.
///
/// With `lambda > 0` the solution is unique even when `J` is rank-deficient,
/// and as `lambda` shrinks it approaches the minimum-norm least-squares
/// solution. That is the step that moves free geometry as little as possible.
pub fn damped_least_squares(j: &Matrix, r: &[f64], lambda: f64) -> Vec<f64> {
    let (m, n) = (j.rows, j.cols);
    let mut a = Matrix::zeros(m + n, n);
    for i in 0..m {
        for c in 0..n {
            a.set(i, c, j.get(i, c));
        }
    }
    let damp = scalar::sqrt(lambda.max(0.0));
    for c in 0..n {
        a.set(m + c, c, damp);
    }
    let mut b: Vec<f64> = r
        .iter()
        .map(|x| -x)
        .chain(core::iter::repeat_n(0.0, n))
        .collect();
    for k in 0..n {
        householder_step(&mut a, k, &mut b);
    }
    let mut d = vec![0.0; n];
    for k in (0..n).rev() {
        let mut s = b[k];
        for (c, dc) in d.iter().enumerate().skip(k + 1) {
            s -= a.get(k, c) * dc;
        }
        let diag = a.get(k, k);
        d[k] = if diag != 0.0 { s / diag } else { 0.0 };
    }
    d
}

/// A QR factorisation with column pivoting: `A P = Q R`.
#[derive(Debug, Clone)]
pub struct PivotedQr {
    /// The factor `R`, stored in the first rows of a copy of `A`.
    r: Matrix,
    /// `perm[k]` is the original column placed at position `k`.
    pub perm: Vec<usize>,
    /// The numerical rank.
    pub rank: usize,
}

/// Factorises `a` with column pivoting. A column whose remaining norm is at
/// most `rel_tol` times the largest initial column norm ends the factorisation,
/// and the number of columns taken before it is the rank.
pub fn pivoted_qr(a: &Matrix, rel_tol: f64) -> PivotedQr {
    pivoted_qr_below(a, rel_tol * largest_column_norm(a).max(1.0))
}

/// The largest norm of a column of `a`.
pub fn largest_column_norm(a: &Matrix) -> f64 {
    (0..a.cols)
        .map(|c| scalar::sqrt((0..a.rows).map(|i| a.get(i, c) * a.get(i, c)).sum()))
        .fold(0.0, f64::max)
}

/// As [`pivoted_qr`], ending where the remaining column norm is at most
/// `threshold`.
pub fn pivoted_qr_below(a: &Matrix, threshold: f64) -> PivotedQr {
    let (m, n) = (a.rows, a.cols);
    let mut r = a.clone();
    let mut perm: Vec<usize> = (0..n).collect();
    // A sketch's Jacobian is mostly zeros. Each column keeps the rows where
    // it is not zero, in order, and every sum runs over those alone: the
    // terms left out are zeros, so the sums, and with them every decision
    // and every value, are those of the dense factorisation, found in a
    // fraction of the time.
    let mut rows_of: Vec<Vec<usize>> = (0..n)
        .map(|c| (0..m).filter(|&i| r.get(i, c) != 0.0).collect())
        .collect();
    let column_norm = |r: &Matrix, rows: &[usize], c: usize, from: usize| -> f64 {
        scalar::sqrt(
            rows.iter()
                .filter(|&&i| i >= from)
                .map(|&i| r.get(i, c) * r.get(i, c))
                .sum(),
        )
    };
    // Each column's norm below the current row, found again only where a
    // step changed the column or the row it passed held one of its values:
    // elsewhere the same terms would be summed again.
    let mut norms: Vec<f64> = (0..n).map(|c| column_norm(&r, &rows_of[c], c, 0)).collect();
    let mut rank = 0;
    for k in 0..m.min(n) {
        let (_, largest) = (k..n)
            .map(|c| (c, norms[c]))
            .fold((k, -1.0), |acc, x| if x.1 > acc.1 { x } else { acc });
        if largest <= threshold {
            break;
        }
        // Of the columns within a tenth of the largest, the one with the
        // fewest values, so the factorisation stays sparse.
        let best = (k..n)
            .filter(|&c| norms[c] >= 0.1 * largest)
            .min_by_key(|&c| rows_of[c].len())
            .unwrap_or(k);
        if best != k {
            for i in 0..m {
                let t = r.get(i, k);
                r.set(i, k, r.get(i, best));
                r.set(i, best, t);
            }
            perm.swap(k, best);
            rows_of.swap(k, best);
            norms.swap(k, best);
        }
        let changed = sparse_householder_step(&mut r, k, &mut rows_of);
        rank += 1;
        let mut dirty = vec![false; n];
        for c in changed {
            dirty[c] = true;
        }
        for c in k + 1..n {
            if dirty[c] || rows_of[c].binary_search(&k).is_ok() {
                norms[c] = column_norm(&r, &rows_of[c], c, k + 1);
            }
        }
    }
    PivotedQr { r, perm, rank }
}

/// [`householder_step`] without `extra`, touching only rows where the
/// reflector is not zero and columns it changes, and keeping `rows_of`.
/// Returns the columns it changed.
fn sparse_householder_step(a: &mut Matrix, k: usize, rows_of: &mut [Vec<usize>]) -> Vec<usize> {
    let mut changed = Vec::new();
    let below: Vec<usize> = rows_of[k].iter().copied().filter(|&i| i >= k).collect();
    let mut norm = 0.0;
    for &i in &below {
        norm += a.get(i, k) * a.get(i, k);
    }
    let norm = scalar::sqrt(norm);
    if norm == 0.0 {
        return changed;
    }
    let alpha = if a.get(k, k) > 0.0 { -norm } else { norm };
    // v = x − α e₁ on the rows where it is not zero, row k among them.
    let mut v: Vec<(usize, f64)> = Vec::with_capacity(below.len() + 1);
    if below.first() != Some(&k) {
        v.push((k, -alpha));
    }
    for &i in &below {
        let x = a.get(i, k);
        v.push((i, if i == k { x - alpha } else { x }));
    }
    let vv: f64 = v.iter().map(|&(_, x)| x * x).sum();
    if vv == 0.0 {
        return changed;
    }
    let cols = a.cols;
    for (c, rows) in rows_of.iter_mut().enumerate().take(cols).skip(k) {
        let dot: f64 = v.iter().map(|&(i, x)| x * a.get(i, c)).sum();
        if dot == 0.0 {
            continue;
        }
        changed.push(c);
        let s = 2.0 * dot / vv;
        for &(i, x) in &v {
            a.set(i, c, a.get(i, c) - s * x);
        }
        // The column's rows now: its old ones and the reflector's, less
        // any that became zero, in order.
        let old = std::mem::take(rows);
        let mut merged = Vec::with_capacity(old.len() + v.len());
        let (mut p, mut q) = (0, 0);
        while p < old.len() || q < v.len() {
            let i = match (old.get(p), v.get(q)) {
                (Some(&o), Some(&(w, _))) if o == w => {
                    p += 1;
                    q += 1;
                    o
                }
                (Some(&o), Some(&(w, _))) if o < w => {
                    p += 1;
                    o
                }
                (Some(_), Some(&(w, _))) | (None, Some(&(w, _))) => {
                    q += 1;
                    w
                }
                (Some(&o), None) => {
                    p += 1;
                    o
                }
                (None, None) => unreachable!("the loop ends first"),
            };
            if a.get(i, c) != 0.0 {
                merged.push(i);
            }
        }
        *rows = merged;
    }
    changed
}

/// A basis of the null space of `a`: directions `d` with `a d = 0`, one per
/// missing rank.
#[cfg(test)]
pub fn null_space(a: &Matrix, rel_tol: f64) -> Vec<Vec<f64>> {
    null_space_below(a, rel_tol * largest_column_norm(a).max(1.0))
}

/// As [`null_space`], with the rank decided by an absolute `threshold`.
pub fn null_space_below(a: &Matrix, threshold: f64) -> Vec<Vec<f64>> {
    let n = a.cols;
    let qr = pivoted_qr_below(a, threshold);
    let k = qr.rank;
    let mut basis = Vec::new();
    for free in k..n {
        // Solve R11 z = -R12[:, free] by back substitution.
        let mut z = vec![0.0; k];
        for i in (0..k).rev() {
            let mut s = -qr.r.get(i, free);
            for (c, zc) in z.iter().enumerate().skip(i + 1) {
                s -= qr.r.get(i, c) * zc;
            }
            z[i] = s / qr.r.get(i, i);
        }
        let mut v = vec![0.0; n];
        for (i, zi) in z.into_iter().enumerate() {
            v[qr.perm[i]] = zi;
        }
        v[qr.perm[free]] = 1.0;
        basis.push(v);
    }
    basis
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matrix(rows: &[&[f64]]) -> Matrix {
        let mut m = Matrix::zeros(rows.len(), rows[0].len());
        for (i, row) in rows.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                m.set(i, j, v);
            }
        }
        m
    }

    #[test]
    fn damped_least_squares_solves_a_square_system() {
        let j = matrix(&[&[2.0, 1.0], &[1.0, 3.0]]);
        // Solve J d = -r with r = -(1, 2): d = (0.2, 0.6).
        let d = damped_least_squares(&j, &[-1.0, -2.0], 0.0);
        assert!((d[0] - 0.2).abs() < 1e-15 && (d[1] - 0.6).abs() < 1e-15);
    }

    #[test]
    fn damped_least_squares_gives_the_minimum_norm_step() {
        // One equation, two unknowns: x + y = 2. Minimum norm is (1, 1).
        let j = matrix(&[&[1.0, 1.0]]);
        let d = damped_least_squares(&j, &[-2.0], 1e-14);
        assert!((d[0] - 1.0).abs() < 1e-9 && (d[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rank_and_null_space() {
        let a = matrix(&[&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0], &[1.0, 0.0, 1.0]]);
        let qr = pivoted_qr(&a, 1e-12);
        assert_eq!(qr.rank, 2);
        let basis = null_space(&a, 1e-12);
        assert_eq!(basis.len(), 1);
        for row in 0..3 {
            let dot: f64 = (0..3).map(|c| a.get(row, c) * basis[0][c]).sum();
            assert!(dot.abs() < 1e-12);
        }
    }

    #[test]
    fn transpose_swaps_shape() {
        let a = matrix(&[&[1.0, 2.0, 3.0]]);
        let t = a.transpose();
        assert_eq!((t.rows, t.cols), (3, 1));
        assert_eq!(t.get(2, 0), 3.0);
    }
}
