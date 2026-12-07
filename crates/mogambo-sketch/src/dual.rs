//! Forward-mode automatic differentiation.
//!
//! A [`Dual`] carries a value and its gradient with respect to up to
//! [`MAX_VARS`] local variables. Constraint equations are written once, over
//! `Dual`, and their exact derivatives come out alongside their values.

use core::ops::{Add, Div, Mul, Neg, Sub};

use mogambo_math::scalar;

/// The most variables one constraint equation may involve.
pub const MAX_VARS: usize = 8;

/// A value and its gradient with respect to local variables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dual {
    /// The value.
    pub v: f64,
    /// Partial derivatives with respect to each local variable.
    pub g: [f64; MAX_VARS],
}

impl Dual {
    /// A constant: zero gradient.
    pub const fn constant(v: f64) -> Self {
        Self {
            v,
            g: [0.0; MAX_VARS],
        }
    }

    /// The local variable number `index`, with value `v`.
    pub fn variable(v: f64, index: usize) -> Self {
        let mut g = [0.0; MAX_VARS];
        g[index] = 1.0;
        Self { v, g }
    }

    fn map(self, v: f64, slope: f64) -> Self {
        let mut g = self.g;
        for x in &mut g {
            *x *= slope;
        }
        Self { v, g }
    }

    /// Square root. At zero the derivative is infinite; the gradient is set
    /// to zero there so that callers see a flat, finite function.
    pub fn sqrt(self) -> Self {
        let r = scalar::sqrt(self.v);
        if r > 0.0 {
            self.map(r, 0.5 / r)
        } else {
            Self::constant(r)
        }
    }

    /// Absolute value, with the derivative of the side the value is on.
    pub fn abs(self) -> Self {
        if self.v < 0.0 { -self } else { self }
    }

    /// Four-quadrant arctangent of `y / x`.
    pub fn atan2(y: Self, x: Self) -> Self {
        let v = scalar::atan2(y.v, x.v);
        let d = x.v * x.v + y.v * y.v;
        let mut g = [0.0; MAX_VARS];
        if d > 0.0 {
            for (i, gi) in g.iter_mut().enumerate() {
                *gi = (x.v * y.g[i] - y.v * x.g[i]) / d;
            }
        }
        Self { v, g }
    }
}

impl Add for Dual {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        let mut g = self.g;
        for (a, b) in g.iter_mut().zip(o.g) {
            *a += b;
        }
        Self { v: self.v + o.v, g }
    }
}

impl Sub for Dual {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        self + (-o)
    }
}

impl Neg for Dual {
    type Output = Self;
    fn neg(self) -> Self {
        self.map(-self.v, -1.0)
    }
}

impl Mul for Dual {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        let mut g = [0.0; MAX_VARS];
        for (i, gi) in g.iter_mut().enumerate() {
            *gi = self.g[i] * o.v + self.v * o.g[i];
        }
        Self { v: self.v * o.v, g }
    }
}

impl Div for Dual {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let mut g = [0.0; MAX_VARS];
        let inv = 1.0 / o.v;
        for (i, gi) in g.iter_mut().enumerate() {
            *gi = (self.g[i] - self.v * inv * o.g[i]) * inv;
        }
        Self { v: self.v * inv, g }
    }
}

impl Mul<f64> for Dual {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        self.map(self.v * s, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivatives_of_a_composite_function() {
        // f(x, y) = sqrt(x^2 + y^2) / y at (3, 4): value 5/4.
        let x = Dual::variable(3.0, 0);
        let y = Dual::variable(4.0, 1);
        let f = (x * x + y * y).sqrt() / y;
        assert_eq!(f.v, 1.25);
        // df/dx = x / (r y) = 3/20; df/dy = y/(r y) - r/y^2 = 1/5 - 5/16.
        assert!((f.g[0] - 0.15).abs() < 1e-15);
        assert!((f.g[1] - (0.2 - 0.3125)).abs() < 1e-15);
    }

    #[test]
    fn atan2_gradient() {
        let y = Dual::variable(1.0, 0);
        let x = Dual::variable(1.0, 1);
        let a = Dual::atan2(y, x);
        assert!((a.v - scalar::PI / 4.0).abs() < 1e-15);
        assert!((a.g[0] - 0.5).abs() < 1e-15 && (a.g[1] + 0.5).abs() < 1e-15);
    }

    #[test]
    fn sqrt_at_zero_is_finite() {
        let z = Dual::variable(0.0, 0).sqrt();
        assert_eq!(z.v, 0.0);
        assert!(z.g.iter().all(|g| g.is_finite()));
    }
}
