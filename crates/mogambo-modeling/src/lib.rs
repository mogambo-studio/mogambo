//! Modelling operations: the features that make and change bodies.
//!
//! Every operation documents its naming contract (record 0007): the name of
//! every face, edge and vertex it creates, built only from feature and sketch
//! identifiers, so that names survive changes to dimensions.

mod crossing;
mod extrude;
mod mass;
mod profile;

pub use extrude::{ExtrudeError, extrude};
pub use mass::{MassError, MassProperties, mass_properties};
pub use profile::{Profile, ProfileError, ProfileLoop, Segment, profile};
