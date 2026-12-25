//! Modelling operations: the features that make and change bodies.
//!
//! Every operation documents its naming contract (record 0007): the name of
//! every face, edge and vertex it creates, built only from feature and sketch
//! identifiers, so that names survive changes to dimensions.

mod blend;
mod boolean;
mod crossing;
mod extrude;
mod freeform;
mod hollow;
mod loft;
mod mass;
mod mesh;
mod nearest;
mod offset;
mod profile;
mod revolve;
mod shell;
mod sweep;

pub use blend::{Blend, BlendError, blend};
pub use boolean::{
    BooleanError, BooleanOp, EdgeInFace, FaceOutline, OnFace, boolean, face_outline, point_on_face,
    surfaces_meet,
};
pub use extrude::{ExtrudeError, extrude};
pub use hollow::{HollowError, hollow, push_face, remove_face};
pub use loft::{LoftError, loft, loft_guided, loft_through};
pub use mass::{MassError, MassProperties, mass_properties, set_measuring_work};
pub use mesh::{Mesh, MeshError, MeshOptions, MeshParts, tessellate, tessellate_parts};
pub use offset::{offset_sketch, offset_sketch_each, shell_revolved_profile};
pub use profile::{Profile, ProfileError, ProfileLoop, Segment, profiles};
pub use revolve::{RevolveError, revolve};
pub use shell::revolved_shell_tool;
pub use sweep::{PathSegment, SweepError, sweep};
