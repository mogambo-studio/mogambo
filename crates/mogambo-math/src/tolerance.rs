//! Units, the model space and the tolerance model.
//!
//! Every geometric decision of the form "are these the same?" is made by a
//! method of [`Tolerance`], and nowhere else. Kernel code never compares a
//! distance or an angle with a literal epsilon.
//!
//! The model space is fixed in physical terms: a cube one kilometre on a side,
//! centred on the origin, resolved to ten nanometres. Two positions closer
//! than the resolution are the same position. A document's length unit only
//! changes how those physical quantities are written as numbers, so the
//! numerical behaviour of the kernel is identical in every unit.
//!
//! See `docs/decisions/0006-units-model-space-and-tolerance.md`.

use crate::{Point3, Vec3};

/// The unit in which a document writes lengths.
///
/// Coordinates are stored exactly as written, in this unit. The kernel never
/// converts them; it converts its own tolerances instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum LengthUnit {
    /// One micrometre, 0.001 mm.
    Micrometre,
    /// One millimetre. The default.
    #[default]
    Millimetre,
    /// One centimetre, 10 mm.
    Centimetre,
    /// One metre, 1000 mm.
    Metre,
    /// One international inch, exactly 25.4 mm.
    Inch,
    /// One international foot, exactly 304.8 mm.
    Foot,
}

impl LengthUnit {
    /// Every unit, in order of size.
    pub const ALL: [Self; 6] = [
        Self::Micrometre,
        Self::Millimetre,
        Self::Centimetre,
        Self::Inch,
        Self::Foot,
        Self::Metre,
    ];

    /// The length of one of this unit, in millimetres.
    pub const fn millimetres(self) -> f64 {
        match self {
            Self::Micrometre => 0.001,
            Self::Millimetre => 1.0,
            Self::Centimetre => 10.0,
            Self::Metre => 1000.0,
            Self::Inch => 25.4,
            Self::Foot => 304.8,
        }
    }

    /// The canonical ASCII symbol: `um`, `mm`, `cm`, `m`, `in` or `ft`.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Micrometre => "um",
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Metre => "m",
            Self::Inch => "in",
            Self::Foot => "ft",
        }
    }

    /// Parses a canonical symbol. Only the exact symbols returned by
    /// [`LengthUnit::symbol`] are accepted.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.symbol() == symbol)
    }
}

/// The tolerances of one document: what counts as the same position, the
/// same direction, and how far from the origin geometry may lie.
///
/// A `Tolerance` is a value, passed to whatever needs it, never a global. Its
/// physical meaning is the same for every document; only the numbers change
/// with the unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    unit: LengthUnit,
    resolution: f64,
    half_size: f64,
}

impl Tolerance {
    /// Linear resolution in millimetres: 10 nm. Positions closer than this
    /// are the same position.
    pub const RESOLUTION_MM: f64 = 1e-5;

    /// Half the edge of the model cube in millimetres: 500 m. Every
    /// coordinate of every position satisfies `|c| <= HALF_SIZE_MM`.
    pub const HALF_SIZE_MM: f64 = 5e5;

    /// Angular resolution in radians. Directions closer than this are the
    /// same direction.
    ///
    /// It is the linear resolution divided by the edge of the model cube, so
    /// that two lines from a common point that are judged parallel stay
    /// within the linear resolution of each other across the whole model.
    pub const ANGULAR: f64 = 1e-11;

    /// The tolerances for a document whose lengths are written in `unit`.
    pub fn for_unit(unit: LengthUnit) -> Self {
        Self {
            unit,
            resolution: Self::RESOLUTION_MM / unit.millimetres(),
            half_size: Self::HALF_SIZE_MM / unit.millimetres(),
        }
    }

    /// The document's length unit.
    pub const fn unit(&self) -> LengthUnit {
        self.unit
    }

    /// Linear resolution in document units.
    pub const fn resolution(&self) -> f64 {
        self.resolution
    }

    /// Half the edge of the model cube in document units.
    pub const fn half_size(&self) -> f64 {
        self.half_size
    }

    /// True if `p` lies inside the model cube. Non-finite points do not.
    pub fn contains(&self, p: Point3) -> bool {
        p.to_array().iter().all(|c| c.abs() <= self.half_size)
    }

    /// True if `a` and `b` are the same position.
    pub fn points_coincide(&self, a: Point3, b: Point3) -> bool {
        (b - a).norm_squared() <= self.resolution * self.resolution
    }

    /// True if a length is indistinguishable from zero.
    pub fn is_zero_length(&self, length: f64) -> bool {
        length.abs() <= self.resolution
    }

    /// True if the unit vectors `u` and `v` lie along the same line, pointing
    /// either way.
    ///
    /// Both arguments must be unit vectors, as returned by
    /// [`Vec3::normalized`].
    pub fn directions_parallel(&self, u: Vec3, v: Vec3) -> bool {
        // |u x v| is the sine of the angle between them, which equals the
        // angle to well below the angular resolution.
        u.cross(v).norm_squared() <= Self::ANGULAR * Self::ANGULAR
    }

    /// True if the unit vectors `u` and `v` are the same direction.
    pub fn directions_equal(&self, u: Vec3, v: Vec3) -> bool {
        u.dot(v) > 0.0 && self.directions_parallel(u, v)
    }
}

impl Default for Tolerance {
    fn default() -> Self {
        Self::for_unit(LengthUnit::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angular_resolution_matches_linear_over_the_model() {
        let edge = 2.0 * Tolerance::HALF_SIZE_MM;
        let derived = Tolerance::RESOLUTION_MM / edge;
        assert!((derived - Tolerance::ANGULAR).abs() <= Tolerance::ANGULAR * 1e-15);
    }

    /// The resolution must sit far above the rounding error of a coordinate
    /// at the edge of the model, leaving room for error to accumulate through
    /// a construction. At least 2^16 units in the last place is required.
    #[test]
    fn resolution_has_headroom_at_the_edge_of_the_model() {
        for unit in LengthUnit::ALL {
            let t = Tolerance::for_unit(unit);
            let edge = t.half_size();
            let ulp = f64::from_bits(edge.to_bits() + 1) - edge;
            assert!(t.resolution() / ulp > 65536.0, "{unit:?}");
        }
    }

    #[test]
    fn symbols_round_trip() {
        for unit in LengthUnit::ALL {
            assert_eq!(LengthUnit::from_symbol(unit.symbol()), Some(unit));
        }
        assert_eq!(LengthUnit::from_symbol("MM"), None);
        assert_eq!(LengthUnit::from_symbol("inch"), None);
    }

    #[test]
    fn the_model_cube_is_one_kilometre_in_every_unit() {
        let mm = Tolerance::for_unit(LengthUnit::Millimetre);
        let inch = Tolerance::for_unit(LengthUnit::Inch);
        assert!(mm.contains(Point3::new(5e5, -5e5, 0.0)));
        assert!(!mm.contains(Point3::new(5.000001e5, 0.0, 0.0)));
        assert!(inch.contains(Point3::new(19685.0, 0.0, 0.0)));
        assert!(!inch.contains(Point3::new(19686.0, 0.0, 0.0)));
        assert!(!mm.contains(Point3::new(f64::NAN, 0.0, 0.0)));
    }

    #[test]
    fn coincidence_is_judged_at_the_resolution() {
        let t = Tolerance::default();
        let p = Point3::new(100.0, 200.0, 300.0);
        assert!(t.points_coincide(p, p + Vec3::new(0.9e-5, 0.0, 0.0)));
        assert!(!t.points_coincide(p, p + Vec3::new(1.1e-5, 0.0, 0.0)));
        assert!(t.is_zero_length(-1e-5));
        assert!(!t.is_zero_length(2e-5));
    }

    #[test]
    fn parallel_and_equal_directions() {
        let t = Tolerance::default();
        let nearly_x = Vec3::new(1.0, 5e-12, 0.0).normalized().unwrap();
        let off_x = Vec3::new(1.0, 5e-11, 0.0).normalized().unwrap();
        assert!(t.directions_parallel(Vec3::X, nearly_x));
        assert!(t.directions_parallel(Vec3::X, -nearly_x));
        assert!(t.directions_equal(Vec3::X, nearly_x));
        assert!(!t.directions_equal(Vec3::X, -nearly_x));
        assert!(!t.directions_parallel(Vec3::X, off_x));
    }
}
