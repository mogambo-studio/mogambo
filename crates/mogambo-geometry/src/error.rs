use core::fmt;

/// Why a curve or surface could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum GeometryError {
    /// A number is infinite or not a number.
    NotFinite(&'static str),
    /// A position lies outside the model space.
    OutsideModelSpace(&'static str),
    /// A length is not larger than the resolution, or is larger than the
    /// model space.
    LengthOutOfRange {
        /// Which length.
        what: &'static str,
        /// Its value, in document units.
        value: f64,
        /// The smallest value allowed (exclusive).
        min: f64,
        /// The largest value allowed (inclusive).
        max: f64,
    },
    /// A direction has no length.
    ZeroDirection(&'static str),
    /// A cone's half-angle is not strictly between 0 and 90 degrees.
    ConeAngleOutOfRange(f64),
    /// An ellipse's major radius is smaller than its minor radius.
    EllipseAxesOutOfOrder {
        /// The major radius given.
        major: f64,
        /// The minor radius given.
        minor: f64,
    },
    /// A NURBS curve's or surface's data does not define one.
    BadNurbs(&'static str),
    /// An intersection curve's points do not make a curve.
    BadIntersection(&'static str),
    /// A torus's major radius does not exceed its minor radius by more than
    /// the resolution, so the torus would intersect itself.
    TorusSelfIntersects {
        /// The major radius given.
        major: f64,
        /// The minor radius given.
        minor: f64,
    },
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFinite(what) => write!(f, "`{what}` is not a finite number"),
            Self::OutsideModelSpace(what) => write!(f, "`{what}` lies outside the model space"),
            Self::LengthOutOfRange {
                what,
                value,
                min,
                max,
            } => write!(
                f,
                "`{what}` is {value}; it must be larger than {min} and at most {max}"
            ),
            Self::ZeroDirection(what) => write!(f, "`{what}` has no direction"),
            Self::ConeAngleOutOfRange(angle) => write!(
                f,
                "cone half-angle {angle} rad must be strictly between 0 and pi/2"
            ),
            Self::EllipseAxesOutOfOrder { major, minor } => write!(
                f,
                "ellipse major radius {major} is smaller than minor radius {minor}"
            ),
            Self::BadNurbs(why) => write!(f, "NURBS {why}"),
            Self::BadIntersection(why) => write!(f, "intersection curve {why}"),
            Self::TorusSelfIntersects { major, minor } => write!(
                f,
                "torus major radius {major} must exceed minor radius {minor}"
            ),
        }
    }
}

impl std::error::Error for GeometryError {}
