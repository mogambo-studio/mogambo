//! Reproducible elementary functions on `f64`.
//!
//! IEEE 754 fixes the result of `+`, `-`, `*`, `/`, square root and remainder
//! exactly, so those are safe to use directly. It does not fix the result of
//! `sin`, `atan` and the other elementary functions, and platform maths
//! libraries disagree in the last bits. Every function here is computed in
//! software, in this crate, from those exact operations alone, so the same
//! input gives the same bits on every system.
//!
//! Only the functions the kernel uses exist. Others, such as `exp` or `ln`,
//! are added here, with reference tests, when something needs them.
//!
//! # Accuracy
//!
//! | Function | Bound | Checked against |
//! |---|---|---|
//! | `sin`, `cos`, `sin_cos` | 1 ulp, any finite input | 1302 values computed to 800 digits; 30 million random inputs |
//! | `atan`, `atan2` | 1 ulp, any input, IEEE 754 rules for zeros and infinities | 318 + 1 reference values; 30 million random inputs, subnormals included |
//! | `asin`, `acos` | 1 ulp on `[-1, 1]`, NaN outside | 602 reference values, many beside ±1; 30 million random inputs |
//! | `sqrt` | correctly rounded | IEEE 754 itself |
//! | `sin_cos_deg` | exact at multiples of 90°, else as `sin_cos` | |
//!
//! Of the reference values, 99.1% come out correctly rounded; the rest are
//! one unit in the last place away.
//!
//! All kernel code must use these functions. The workspace lint configuration
//! rejects the `f64` methods they replace.

use crate::elementary;

/// The ratio of a circle's circumference to its diameter.
pub const PI: f64 = core::f64::consts::PI;

/// Sine of an angle in radians.
pub fn sin(x: f64) -> f64 {
    elementary::sin_cos(x).0
}

/// Cosine of an angle in radians.
pub fn cos(x: f64) -> f64 {
    elementary::sin_cos(x).1
}

/// Sine and cosine of an angle in radians, as `(sin, cos)`.
pub fn sin_cos(x: f64) -> (f64, f64) {
    elementary::sin_cos(x)
}

/// Arcsine, in radians.
pub fn asin(x: f64) -> f64 {
    elementary::asin(x)
}

/// Arccosine, in radians.
pub fn acos(x: f64) -> f64 {
    elementary::acos(x)
}

/// Arctangent, in radians.
pub fn atan(x: f64) -> f64 {
    elementary::atan(x)
}

/// Four-quadrant arctangent of `y / x`, in radians.
pub fn atan2(y: f64, x: f64) -> f64 {
    elementary::atan2(y, x)
}

/// Square root. Exactly rounded by IEEE 754, so the hardware result is used.
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

/// `x` moved by whole `period`s to lie from `lo` up to, not at,
/// `lo + period`.
///
/// It is worked out and not stepped to: a loop that adds a period until a
/// number is large enough does not end for one that is not finite, and
/// takes as long as you like for one that is far away. A number that is
/// not finite, or a period that is not above nothing, gives `x` back.
pub fn raised_to(x: f64, lo: f64, period: f64) -> f64 {
    if !x.is_finite() || !lo.is_finite() || !period.is_finite() || period <= 0.0 {
        return x;
    }
    lo + (x - lo).rem_euclid(period)
}

/// Converts degrees to radians.
pub fn deg_to_rad(degrees: f64) -> f64 {
    degrees * (PI / 180.0)
}

/// Sine and cosine of an angle in degrees, as `(sin, cos)`.
///
/// Multiples of 90 degrees give exact results: a quarter turn has a cosine of
/// exactly zero, not `6.1e-17`. Going through radians cannot do this, because
/// `PI / 2` is not representable. Exact quarter turns keep axis-aligned
/// geometry axis-aligned.
pub fn sin_cos_deg(degrees: f64) -> (f64, f64) {
    // The remainder of a finite value is exact, so no precision is lost here.
    let reduced = degrees % 360.0;
    let positive = if reduced < 0.0 {
        reduced + 360.0
    } else {
        reduced
    };
    if positive == 0.0 {
        (0.0, 1.0)
    } else if positive == 90.0 {
        (1.0, 0.0)
    } else if positive == 180.0 {
        (0.0, -1.0)
    } else if positive == 270.0 {
        (-1.0, 0.0)
    } else {
        sin_cos(deg_to_rad(reduced))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_are_exact() {
        assert_eq!(sin_cos_deg(0.0), (0.0, 1.0));
        assert_eq!(sin_cos_deg(90.0), (1.0, 0.0));
        assert_eq!(sin_cos_deg(180.0), (0.0, -1.0));
        assert_eq!(sin_cos_deg(270.0), (-1.0, 0.0));
        assert_eq!(sin_cos_deg(-90.0), (-1.0, 0.0));
        assert_eq!(sin_cos_deg(450.0), (1.0, 0.0));
        assert_eq!(sin_cos_deg(-720.0), (0.0, 1.0));
    }

    #[test]
    fn general_angles_match_known_values() {
        let (s, c) = sin_cos_deg(30.0);
        assert!((s - 0.5).abs() < 1e-15);
        assert!((c - sqrt(3.0) / 2.0).abs() < 1e-15);
    }

    /// Pins exact bit patterns. If this fails on any platform, the functions
    /// above are not reproducible there and the determinism guarantee is void.
    #[test]
    fn results_are_bit_exact() {
        // The correctly rounded values.
        assert_eq!(sin(1.0).to_bits(), 0x3FEA_ED54_8F09_0CEE);
        assert_eq!(cos(1.0).to_bits(), 0x3FE1_4A28_0FB5_068C);
        assert_eq!(atan2(1.0, 2.0).to_bits(), 0x3FDD_AC67_0561_BB4F);
        assert_eq!(asin(0.3).to_bits(), 0x3FD3_8015_9E14_F6FF);
        assert_eq!(acos(0.3).to_bits(), 0x3FF4_41F5_ECBE_EF59);
        // Needs full-precision argument reduction.
        assert_eq!(sin(1e22).to_bits(), 0xBFEB_453A_B76B_F397);
    }

    #[test]
    fn a_number_is_raised_into_a_turn_and_never_stepped_to() {
        let turn = 2.0 * PI;
        // Already there, below, above, far below and far above.
        assert_eq!(raised_to(1.0, 0.0, turn), 1.0);
        assert!((raised_to(-1.0, 0.0, turn) - (turn - 1.0)).abs() < 1e-15);
        assert!((raised_to(1.0 + 3.0 * turn, 0.0, turn) - 1.0).abs() < 1e-14);
        assert!((raised_to(5.0, 10.0, 4.0) - 13.0).abs() < 1e-15);
        for x in [-1e300, 1e300, 1e18, -1e18] {
            let r = raised_to(x, -3.0, turn);
            assert!((-3.0..-3.0 + turn).contains(&r), "{x} gave {r}");
        }
        // The low end is in the turn and the high end is not.
        assert_eq!(raised_to(0.0, 0.0, turn), 0.0);
        assert_eq!(raised_to(turn, 0.0, turn), 0.0);
        // What is not a number, or has no end, comes back as it went:
        // a loop adding turns to it would never have come back at all.
        assert!(raised_to(f64::NAN, 0.0, turn).is_nan());
        assert_eq!(raised_to(f64::INFINITY, 0.0, turn), f64::INFINITY);
        assert_eq!(raised_to(1.0, 0.0, 0.0), 1.0);
        assert_eq!(raised_to(1.0, 0.0, f64::NAN), 1.0);
        assert_eq!(raised_to(1.0, f64::NEG_INFINITY, turn), 1.0);
    }
}
