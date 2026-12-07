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
}
