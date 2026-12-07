//! Deterministic maths primitives for Mogambo.
//!
//! Everything in this crate gives bit-identical results on every supported
//! platform. That rules out the elementary functions of the platform maths
//! library (`f64::sin` and friends), which differ between systems; the
//! [`scalar`] module provides reproducible replacements.
//!
//! The types are deliberately small:
//!
//! - [`Vec3`] is a direction or displacement.
//! - [`Point3`] is a position. Points and vectors are distinct types so that
//!   meaningless operations, such as adding two positions, do not compile.
//! - [`Transform3`] is a rigid motion: a rotation followed by a translation.

//! - [`Tolerance`] decides when two positions or directions are the same, in
//!   the document's [`LengthUnit`].

pub mod scalar;
mod tolerance;
mod transform;
mod vector;

pub use tolerance::{LengthUnit, Tolerance};
pub use transform::Transform3;
pub use vector::{Point3, Vec3};
