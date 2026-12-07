//! Topology for Mogambo.
//!
//! This crate will hold the boundary representation: bodies, faces, edges and
//! vertices and how they connect. It starts with what every topological
//! entity carries from the moment it exists: a persistent [`name`].
//!
//! See `docs/decisions/0007-persistent-naming-and-selection.md`.

pub mod name;

pub use name::{Match, Name, NameError, NameId, NameTable, ParseError};
