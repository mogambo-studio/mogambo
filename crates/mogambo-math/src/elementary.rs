//! Sine, cosine and the inverse trigonometric functions, computed here.
//!
//! Every operation is an IEEE 754 addition, subtraction, multiplication,
//! division or square root, which are exactly specified, so these
//! functions give the same bits on every platform. Results are within one
//! unit in the last place of the true value, and usually the correctly
//! rounded value itself; the tests check this against values computed to
//! hundreds of digits.
//!
//! The methods are the classical ones:
//!
//! - **Argument reduction** for sine and cosine writes `x = k·π/2 + r` with
//!   `|r| <= π/4`, keeping `r` as an unevaluated sum of two doubles. For
//!   moderate `x`, π/2 is split into parts short enough that `k` times each
//!   part is exact (Cody and Waite). For large `x`, `x·2/π` is formed exactly
//!   in integer arithmetic from 1216 bits of 2/π (Payne and Hanek).
//! - **Polynomials** on the reduced argument are the Taylor series, which
//!   converge fast enough on `|r| <= π/4` to be exact to well below a unit
//!   in the last place, with the reduction's low part fed in as a
//!   correction.
//! - **Arctangent** subtracts the nearest of `atan(k/8)`, `k = 0..8`, held to
//!   double-double precision, leaving an argument below 1/16 for its series.
//!
//! The constants were computed to 500 digits and rounded to the nearest
//! double.

/// π/2 in three parts: the first two have 33 significant bits, so `k` times
/// either is exact for `|k| < 2^20`.
const PIO2_1: f64 = 1.570_796_326_734_125_6;
const PIO2_2: f64 = 6.077_100_506_303_966e-11;
const PIO2_3: f64 = 2.022_266_248_795_950_6e-21;
const PIO2_3LO: f64 = 1.008_585_403_587_248_3e-37;
const INV_PIO2: f64 = core::f64::consts::FRAC_2_PI;

/// π and π/2 as double-doubles `hi + lo`, and π/4 rounded.
const PI_HI: f64 = core::f64::consts::PI;
const PI_LO: f64 = 1.224_646_799_147_353_2e-16;
const PIO2_HI: f64 = core::f64::consts::FRAC_PI_2;
const PIO2_LO: f64 = 6.123_233_995_736_766e-17;
const PIO4_HI: f64 = core::f64::consts::FRAC_PI_4;

/// The first 1216 bits of 2/π, most significant first.
const TWO_OVER_PI: [u64; 19] = [
    0xa2f9_836e_4e44_1529,
    0xfc27_57d1_f534_ddc0,
    0xdb62_9599_3c43_9041,
    0xfe51_63ab_debb_c561,
    0xb724_6e3a_424d_d2e0,
    0x0649_2eea_09d1_921c,
    0xfe1d_eb1c_b129_a73e,
    0xe882_35f5_2ebb_4484,
    0xe99c_7026_b45f_7e41,
    0x3991_d639_8353_39f4,
    0x9c84_5f8b_bdf9_283b,
    0x1ff8_97ff_de05_980f,
    0xef2f_118b_5a0a_6d1f,
    0x6d36_7ecf_27cb_09b7,
    0x4f46_3f66_9e5f_ea2d,
    0x7527_bac7_ebe5_f17b,
    0x3d07_39f7_8a52_92ea,
    0x6bfb_5fb1_1f8d_5d08,
    0x5603_3046_fc7b_6bab,
];

/// `atan(k/8)` for `k = 0..=8`, as double-doubles.
const ATAN_HI: [f64; 9] = [
    0.0,
    0.124_354_994_546_761_44,
    0.244_978_663_126_864_14,
    0.358_770_670_270_572_25,
    0.463_647_609_000_806_1,
    0.558_599_315_343_562_4,
    0.643_501_108_793_284_4,
    0.718_829_999_621_624_5,
    core::f64::consts::FRAC_PI_4,
];
const ATAN_LO: [f64; 9] = [
    0.0,
    -3.125_324_142_453_938_3e-18,
    1.069_875_561_873_445_1e-17,
    -2.462_381_558_263_863_5e-17,
    2.269_877_745_296_168_7e-17,
    -5.455_630_548_591_626_4e-18,
    1.583_478_505_144_428_6e-17,
    -2.147_838_844_445_698_3e-17,
    3.061_616_997_868_383e-17,
];

/// `a + b` exactly, as `(sum, error)` (Knuth's two-sum).
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

/// Splits a double into two halves of 26 bits each (Dekker).
fn split(a: f64) -> (f64, f64) {
    let c = 134_217_729.0 * a; // 2^27 + 1
    let hi = c - (c - a);
    (hi, a - hi)
}

/// `a·b` exactly, as `(product, error)` (Dekker's two-product).
fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    (p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

/// Reduces `x` to `r = x - k·π/2` with `|r|` about π/4 or less, returning
/// `(k mod 4, r_hi, r_lo)`.
fn reduce(x: f64) -> (u32, f64, f64) {
    if x.abs() < 1.0e6 {
        let k = (x * INV_PIO2).round();
        // k·PIO2_1 and k·PIO2_2 are exact; the subtractions are made exact
        // with two-sum, so no bit is lost however close x is to k·π/2.
        let (a, ae) = two_sum(x, -k * PIO2_1);
        let (b, be) = two_sum(a, -k * PIO2_2);
        let (c3, c3e) = two_prod(k, PIO2_3);
        let (s, se) = two_sum(b, -c3);
        let lo = se + ae + be - c3e - k * PIO2_3LO;
        let (hi, lo) = two_sum(s, lo);
        let q = (k as i64).rem_euclid(4) as u32;
        return (q, hi, lo);
    }
    let (q, hi, lo) = reduce_large(x.abs());
    if x < 0.0 {
        ((4 - q) % 4, -hi, -lo)
    } else {
        (q, hi, lo)
    }
}

/// Payne–Hanek reduction for large positive `x`: forms `x·2/π` exactly in
/// integer arithmetic, keeping the two bits above the binary point and 128
/// below it.
fn reduce_large(x: f64) -> (u32, f64, f64) {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64 - 1075; // x = m · 2^exp
    let m = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    // Word i of 2/π is worth up to 2^-64(i+1), so its least significant
    // bit in the product is worth 2^(exp - 64(i+1)). Words whose least
    // bit is worth 8 or more add only multiples of four quarter turns, and
    // are skipped; the four words used then reach at least 190 bits below
    // the binary point.
    let first = ((exp - 3).max(0) / 64) as usize;
    // m times four words of 2/π: a 5-limb product, least significant first.
    let mut limbs = [0u64; 5];
    for (i, &w) in TWO_OVER_PI[first..first + 4].iter().rev().enumerate() {
        let p = u128::from(m) * u128::from(w);
        let mut carry = p;
        let mut j = i;
        while carry != 0 && j < 5 {
            let sum = u128::from(limbs[j]) + (carry & u128::from(u64::MAX));
            limbs[j] = sum as u64;
            carry = (carry >> 64) + (sum >> 64);
            j += 1;
        }
    }
    // The product's least significant bit is worth 2^shift.
    let shift = exp - 64 * (first as i64 + 4);
    let point = (-shift) as u32; // bits below the binary point
    let bit = |k: u32| (limbs[(k / 64) as usize] >> (k % 64)) & 1;
    let q = (bit(point) | (bit(point + 1) << 1)) as u32;
    // The 128 bits just below the binary point.
    let mut frac: u128 = 0;
    for k in 0..128 {
        let pos = point as i64 - 1 - k;
        let b = if pos >= 0 { bit(pos as u32) } else { 0 };
        frac = (frac << 1) | u128::from(b);
    }
    // Round to the nearest quarter turn: a fraction of a half or more
    // belongs to the next one, and leaves a negative remainder.
    let (q, f) = if frac >> 127 == 1 {
        ((q + 1) % 4, frac as i128) // as i128 wraps to frac - 2^128
    } else {
        (q, frac as i128)
    };
    // r = f · 2^-128 · π/2, in double-double.
    let fh = f as f64;
    let fl = (f - fh as i128) as f64;
    let scale = 2f64.powi_exact(-128);
    let (fh, fl) = (fh * scale, fl * scale);
    let (p, pe) = two_prod(fh, PIO2_HI);
    let lo = pe + fh * PIO2_LO + fl * PIO2_HI;
    let (hi, lo) = two_sum(p, lo);
    (q, hi, lo)
}

/// Powers of two, exactly, without the platform's `powi`.
trait PowExact {
    fn powi_exact(self, n: i32) -> f64;
}

impl PowExact for f64 {
    fn powi_exact(self, n: i32) -> f64 {
        debug_assert!(self == 2.0 && (-1022..=1023).contains(&n));
        f64::from_bits(((1023 + n) as u64) << 52)
    }
}

/// `sin(hi + lo)` for `|hi| <= π/4` or a little more.
fn sin_kernel(hi: f64, lo: f64) -> f64 {
    let z = hi * hi;
    let p = z
        * (-1.0 / 6.0
            + z * (1.0 / 120.0
                + z * (-1.0 / 5040.0
                    + z * (1.0 / 362_880.0
                        + z * (-1.0 / 39_916_800.0
                            + z * (1.0 / 6_227_020_800.0
                                + z * (-1.0 / 1_307_674_368_000.0
                                    + z * (1.0 / 355_687_428_096_000.0))))))));
    hi + (hi * p + lo * (1.0 - 0.5 * z))
}

/// `cos(hi + lo)` for `|hi| <= π/4` or a little more.
fn cos_kernel(hi: f64, lo: f64) -> f64 {
    let z = hi * hi;
    let c = z
        * z
        * (1.0 / 24.0
            + z * (-1.0 / 720.0
                + z * (1.0 / 40_320.0
                    + z * (-1.0 / 3_628_800.0
                        + z * (1.0 / 479_001_600.0
                            + z * (-1.0 / 87_178_291_200.0
                                + z * (1.0 / 20_922_789_888_000.0
                                    + z * (-1.0 / 6_402_373_705_728_000.0))))))));
    let hz = 0.5 * z;
    let w = 1.0 - hz;
    // `w` lost the low bits of `1 - hz`; add them back with the rest.
    w + (((1.0 - w) - hz) + (c - hi * lo))
}

/// Sine and cosine of `x` radians, as `(sin, cos)`.
pub(crate) fn sin_cos(x: f64) -> (f64, f64) {
    if !x.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    if x.abs() < 7.4e-9 {
        // sin x = x and cos x = 1 to within half a unit in the last place.
        return (x, 1.0);
    }
    let (q, hi, lo) = reduce(x);
    let (s, c) = (sin_kernel(hi, lo), cos_kernel(hi, lo));
    match q {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// `atan(u + du)` for `0 <= u <= 1` and `du` far smaller, as a
/// double-double.
fn atan_core(u: f64, du: f64) -> (f64, f64) {
    let k = (u * 8.0).round() as usize;
    let c = k as f64 / 8.0;
    // atan(u) = atan(c) + atan(t) with t = (u - c) / (1 + u·c), |t| <= 1/16.
    let t = if k == 0 {
        u
    } else {
        let (uc, uce) = two_prod(u, c);
        let (den, dene) = two_sum(1.0, uc);
        let num = u - c; // exact: u and c are close
        let t0 = num / den;
        // One correction step for the rounding of the denominator.
        t0 - t0 * (dene + uce) / den
    };
    let p = t * t;
    let series = t
        * p
        * (-1.0 / 3.0
            + p * (1.0 / 5.0
                + p * (-1.0 / 7.0
                    + p * (1.0 / 9.0
                        + p * (-1.0 / 11.0
                            + p * (1.0 / 13.0
                                + p * (-1.0 / 15.0
                                    + p * (1.0 / 17.0
                                        + p * (-1.0 / 19.0 + p * (1.0 / 21.0))))))))));
    // The low part of the argument moves the result by du / (1 + u²).
    let shift = du / (1.0 + u * u);
    let (h, e) = two_sum(ATAN_HI[k], t);
    two_sum(h, e + series + ATAN_LO[k] + shift)
}

/// `a / b` for double-doubles, to about 106 bits, as a double-double.
fn dd_div(a: f64, al: f64, b: f64, bl: f64) -> (f64, f64) {
    let q = a / b;
    let (p, pe) = two_prod(q, b);
    // The remainder a - q·b, to working precision.
    let r = ((a - p) - pe) + al - q * bl;
    two_sum(q, r / b)
}

/// `atan(y / x)` for double-doubles `y >= 0`, `x > 0`, as a double-double
/// in `[0, π/2]`. The ratio is formed to double-double precision, so its
/// rounding does not reach the result.
fn atan_ratio(y: f64, yl: f64, x: f64, xl: f64) -> (f64, f64) {
    if y <= x {
        let (u, du) = dd_div(y, yl, x, xl);
        atan_core(u, du)
    } else {
        let (u, du) = dd_div(x, xl, y, yl);
        let (h, l) = atan_core(u, du);
        let (s, e) = two_sum(PIO2_HI, -h);
        two_sum(s, e + (PIO2_LO - l))
    }
}

/// Arctangent, in `[-π/2, π/2]`.
pub(crate) fn atan(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x.abs() < 7.4e-9 {
        return x;
    }
    // Beyond 2^66, π/2 - 1/x rounds to π/2; above that, forming 1/x to
    // double-double would overflow.
    if x.abs() > 7.4e19 {
        return PIO2_HI.copysign(x);
    }
    let (h, l) = atan_ratio(x.abs(), 0.0, 1.0, 0.0);
    (h + l).copysign(x)
}

/// Four-quadrant arctangent of `y/x`, in `[-π, π]`, with the IEEE 754 rules
/// for zeros and infinities.
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    atan2_dd(y, 0.0, x, 0.0)
}

/// `atan2` of double-doubles `y + yl` and `x + xl`. The low parts are used
/// only for finite, non-zero arguments.
fn atan2_dd(y: f64, yl: f64, x: f64, xl: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    let negative_x = x.is_sign_negative();
    if y == 0.0 {
        return if negative_x { PI_HI.copysign(y) } else { y };
    }
    if x == 0.0 {
        return PIO2_HI.copysign(y);
    }
    if x.is_infinite() || y.is_infinite() {
        let a = match (x.is_infinite(), y.is_infinite(), negative_x) {
            (true, true, false) => PIO4_HI,
            (true, true, true) => 3.0 * PIO4_HI,
            (true, false, false) => 0.0,
            (true, false, true) => PI_HI,
            _ => PIO2_HI,
        };
        return a.copysign(y);
    }
    // A tiny ratio is its own arctangent to the last bit, and IEEE division
    // rounds it correctly even among subnormals, which double-double
    // arithmetic would not.
    if y.abs() <= x.abs() * 7.4e-9 {
        let q = (y / x).abs();
        let r = if negative_x {
            let (s, e) = two_sum(PI_HI, -q);
            s + (e + PI_LO)
        } else {
            q
        };
        return r.copysign(y);
    }
    let (ay, ayl) = if y < 0.0 { (-y, -yl) } else { (y, yl) };
    let (ax, axl) = if x < 0.0 { (-x, -xl) } else { (x, xl) };
    // Scale both so their ratio neither overflows nor loses precision as a
    // subnormal: only the ratio matters.
    let (ay, ayl, ax, axl) = if ay.max(ax) > 1e300 || ay.min(ax) < 1e-300 {
        let k = 2f64.powi_exact(-ay.max(ax).log2_exact());
        (ay * k, ayl * k, ax * k, axl * k)
    } else {
        (ay, ayl, ax, axl)
    };
    let (h, l) = atan_ratio(ay, ayl, ax, axl);
    let r = if negative_x {
        let (s, e) = two_sum(PI_HI, -h);
        s + (e + (PI_LO - l))
    } else {
        h + l
    };
    r.copysign(y)
}

/// The exponent of a positive finite double, exactly.
trait Log2Exact {
    fn log2_exact(self) -> i32;
}

impl Log2Exact for f64 {
    fn log2_exact(self) -> i32 {
        let e = ((self.to_bits() >> 52) & 0x7ff) as i32;
        // Clamp so the scale factor stays a normal power of two.
        (e - 1023).clamp(-1000, 1000)
    }
}

/// `sqrt(1 - x²)` for `|x| <= 1`, as a double-double.
fn cosine_of_arcsine(x: f64) -> (f64, f64) {
    let (a, ae) = two_sum(1.0, -x);
    let (b, be) = two_sum(1.0, x);
    let (p, pe) = two_prod(a, b);
    let (w, wl) = two_sum(p, pe + a * be + ae * b);
    let s = w.sqrt();
    if s == 0.0 {
        return (0.0, 0.0);
    }
    let (s2, s2e) = two_prod(s, s);
    (s, ((w - s2) - s2e + wl) / (2.0 * s))
}

/// Arcsine, in `[-π/2, π/2]`; NaN outside `[-1, 1]`.
pub(crate) fn asin(x: f64) -> f64 {
    if x.is_nan() || x.abs() > 1.0 {
        return f64::NAN;
    }
    let (c, cl) = cosine_of_arcsine(x);
    atan2_dd(x, 0.0, c, cl)
}

/// Arccosine, in `[0, π]`; NaN outside `[-1, 1]`.
pub(crate) fn acos(x: f64) -> f64 {
    if x.is_nan() || x.abs() > 1.0 {
        return f64::NAN;
    }
    let (s, sl) = cosine_of_arcsine(x);
    atan2_dd(s, sl, x, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance in units in the last place between two finite doubles.
    fn ulps(a: f64, b: f64) -> u64 {
        let key = |x: f64| {
            let b = x.to_bits() as i64;
            if b < 0 { i64::MIN - b } else { b }
        };
        key(a).abs_diff(key(b))
    }

    #[test]
    fn exact_values() {
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
        assert_eq!(sin_cos(-0.0).0.to_bits(), (-0.0f64).to_bits());
        assert_eq!(atan2(0.0, -1.0), PI_HI);
        assert_eq!(atan2(-0.0, -1.0), -PI_HI);
        assert_eq!(atan2(1.0, 0.0), PIO2_HI);
        assert_eq!(atan2(f64::INFINITY, -f64::INFINITY), 3.0 * PIO4_HI);
        assert_eq!(atan(1.0), PIO4_HI);
        assert_eq!(atan(-1e300), -PIO2_HI);
        assert_eq!(atan(f64::MAX), PIO2_HI);
        assert_eq!(asin(1.0), PIO2_HI);
        assert_eq!(acos(-1.0), PI_HI);
        assert!(asin(1.5).is_nan() && acos(f64::NAN).is_nan());
        assert!(sin_cos(f64::INFINITY).0.is_nan());
    }

    /// Checked against values computed to hundreds of digits and rounded
    /// correctly; see `reference.rs`.
    #[test]
    fn within_one_unit_of_the_true_value() {
        let mut worst = 0;
        let mut exact = 0;
        let mut total = 0;
        let mut check = |name: &str, input: String, got: f64, want: f64| {
            let d = ulps(got, want);

            assert!(
                d <= 1,
                "{name}({input}) = {got:e}, true value {want:e}: {d} ulps"
            );
            worst = worst.max(d);
            exact += usize::from(d == 0);
            total += 1;
        };
        for &(x, s, c) in crate::reference::SIN_COS {
            let (x, s, c) = (f64::from_bits(x), f64::from_bits(s), f64::from_bits(c));
            let (gs, gc) = sin_cos(x);
            check("sin", format!("{x:e}"), gs, s);
            check("cos", format!("{x:e}"), gc, c);
        }
        for &(y, x, a) in crate::reference::ATAN2 {
            let (y, x, a) = (f64::from_bits(y), f64::from_bits(x), f64::from_bits(a));
            check("atan2", format!("{y:e}, {x:e}"), atan2(y, x), a);
        }
        for &(x, a, c) in crate::reference::ASIN_ACOS {
            let (x, a, c) = (f64::from_bits(x), f64::from_bits(a), f64::from_bits(c));
            check("asin", format!("{x:e}"), asin(x), a);
            check("acos", format!("{x:e}"), acos(x), c);
        }
        // Nearly every result must be the correctly rounded value itself.
        assert!(
            exact * 100 >= total * 99,
            "only {exact} of {total} correctly rounded"
        );
    }
}
