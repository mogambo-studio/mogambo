//! 2D sketches and the constraint solver.
//!
//! A [`Sketch`] holds points, lines, circles and arcs, and [`Constraint`]s
//! between them. [`Sketch::solve`] moves the geometry until every constraint
//! holds, keeping the shape continuously connected to the one it started
//! from, and reports what is still free to move and which constraints are
//! redundant. When the constraints cannot hold, it names them and leaves the
//! sketch unchanged.
//!
//! ```
//! use mogambo_math::Tolerance;
//! use mogambo_sketch::{Constraint, Sketch};
//!
//! let mut s = Sketch::new(Tolerance::default());
//! s.add_point("a", 0.0, 0.0).unwrap();
//! s.add_point("b", 9.0, 1.0).unwrap();
//! s.add_line("l", "a", "b").unwrap();
//! s.constrain("fix", Constraint::Fixed { point: "a".into(), at: [0.0, 0.0] }).unwrap();
//! s.constrain("flat", Constraint::Horizontal { line: "l".into() }).unwrap();
//! s.constrain("len", Constraint::Distance { a: "a".into(), b: "b".into(), value: 10.0 }).unwrap();
//! let report = s.solve().unwrap();
//! assert!(report.is_fully_defined());
//! let [x, y] = s.point("b").unwrap();
//! assert!((x - 10.0).abs() < 1e-9 && y.abs() < 1e-9);
//! ```
//!
//! See `docs/decisions/0011-sketch-constraint-solver.md`.

mod dual;
mod linalg;
mod model;
mod solve;
mod spline;
mod system;

pub use model::{Constraint, Entity, Sketch, SketchError};
pub use solve::{EntityStatus, FailureKind, SolveFailure, SolveReport};
pub use spline::{Bezier, bezier_point, spline_through, spline_with_ends};
