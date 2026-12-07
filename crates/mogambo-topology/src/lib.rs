//! Topology for Mogambo: the boundary representation.
//!
//! A [`Body`] is made of lumps, shells, faces, loops, coedges, edges and
//! vertices, each face and edge attached to the surface or curve it lies on.
//! Every face, edge and vertex carries a persistent [`name`]. Bodies are
//! values: operations build new bodies rather than editing old ones. The only
//! way to make a body is a [`BodyBuilder`], which checks the result
//! completely, so an invalid body can never exist.
//!
//! See `docs/decisions/0007-persistent-naming-and-selection.md` and
//! `docs/decisions/0009-boundary-representation.md`.

mod brep;
mod check;
pub mod name;

pub use brep::{
    Body, BodyBuilder, BodyKind, Coedge, CoedgeId, CurveId, Edge, EdgeId, Face, FaceId, Loop,
    LoopId, Lump, LumpId, Sense, Shell, ShellId, SurfaceId, Vertex, VertexId,
};
pub use check::{Problem, ProblemCode};
pub use name::{Match, Name, NameError, NameId, NameTable, ParseError};
