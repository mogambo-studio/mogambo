//! Mogambo documents: the source of truth for a model (record 0010).
//!
//! A document is text in a small declarative language: a header,
//! parameters with units, sketches, features and expectations. Opening one
//! never runs code; [`build`] evaluates it into a model through the
//! engine's commands and checks every expectation, and [`format()`] writes it
//! in the one canonical layout. The grammar is in `docs/format/document.md`.

mod build;
pub mod files;
mod syntax;
mod write;

pub use build::{
    BuildError, BuildReport, ExpectationResult, build, build_exporting, build_in, build_then,
};
pub use files::Files;
pub use syntax::{
    Arg, Document, Expect, Expr, Feature, Item, ItemKind, Line, Plane, Pos, Sketch, SketchStmt,
    SyntaxError, Tolerance, parse,
};
pub use write::to_text;

/// Reads a document and writes it back in canonical form.
pub fn format(source: &str) -> Result<String, SyntaxError> {
    parse(source).map(|d| to_text(&d))
}
