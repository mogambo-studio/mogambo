//! Curves and surfaces.
//!
//! Every edge of a model lies on a [`Curve`] and every face on a
//! [`Surface`]. Both are closed sets of types, so that every operation must
//! handle every type explicitly. Analytic types are placed by a
//! [`Frame3`](mogambo_math::Frame3) and parameterised as ISO 10303-42 (STEP)
//! parameterises them, so that exchange is exact.
//!
//! Construction validates against the document's
//! [`Tolerance`](mogambo_math::Tolerance): geometry that is degenerate at the
//! model's resolution is an error, never a value.
//!
//! See `docs/decisions/0008-geometry-representation.md`.

mod curve;
mod error;
mod intersection;
mod nurbs;
mod surface;

pub use curve::{Circle, Curve, CurveDerivatives, Ellipse, Line};
pub use error::GeometryError;
pub use intersection::Intersection;
pub use nurbs::{NurbsCurve, NurbsSurface, arc_weight};
pub use surface::{Cone, Cylinder, Plane, Sphere, Surface, SurfaceDerivatives, Torus};

use mogambo_math::scalar;

/// One full turn in radians: the period of every periodic parameter.
pub const TAU: f64 = 2.0 * scalar::PI;

/// Maps an angle to the representative in `[0, 2π)`. Negative zero becomes
/// zero, so equal angles have equal bits.
pub(crate) fn wrap_angle(t: f64) -> f64 {
    let r = t % TAU;
    let r = if r < 0.0 { r + TAU } else { r + 0.0 };
    // Adding TAU to a tiny negative remainder can round up to TAU itself.
    if r >= TAU { 0.0 } else { r }
}

/// The angle of the local point `(a, b)` about the origin, in `[0, 2π)`.
/// The angle of the origin itself is zero.
pub(crate) fn angle_of(a: f64, b: f64) -> f64 {
    wrap_angle(scalar::atan2(b, a))
}

/// Accepts a length only if it is finite, larger than the resolution and no
/// larger than the edge of the model cube.
pub(crate) fn check_length(
    tol: &mogambo_math::Tolerance,
    what: &'static str,
    value: f64,
) -> Result<f64, GeometryError> {
    if !value.is_finite() {
        return Err(GeometryError::NotFinite(what));
    }
    let (min, max) = (tol.resolution(), 2.0 * tol.half_size());
    if value > min && value <= max {
        Ok(value)
    } else {
        Err(GeometryError::LengthOutOfRange {
            what,
            value,
            min,
            max,
        })
    }
}

/// Accepts a position only if it is finite and inside the model space.
pub(crate) fn check_point(
    tol: &mogambo_math::Tolerance,
    what: &'static str,
    p: mogambo_math::Point3,
) -> Result<mogambo_math::Point3, GeometryError> {
    if !p.is_finite() {
        Err(GeometryError::NotFinite(what))
    } else if !tol.contains(p) {
        Err(GeometryError::OutsideModelSpace(what))
    } else {
        Ok(p)
    }
}
