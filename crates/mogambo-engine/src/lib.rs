//! The headless Mogambo engine.
//!
//! An [`Engine`] owns one document and changes it only by executing
//! [`Command`] values. Every client (the command line, scripts, the desktop
//! application, remote callers) drives the engine through the same commands,
//! so nothing can be done in one client that another cannot do.
//!
//! The engine has no global state, opens no window and performs no I/O. Many
//! engines can run side by side in one process.
//!
//! ```
//! use mogambo_engine::{Command, Engine, Outcome};
//!
//! let mut engine = Engine::new();
//! let outcome = engine
//!     .execute(&Command::PointCreate { id: Some("a".into()), at: [1.0, 2.0, 3.0] })
//!     .unwrap();
//! assert_eq!(outcome, Outcome::PointCreated { id: "a".into() });
//! ```
//!
//! [`run_script`] executes a whole command file and returns a [`Report`].
//! The same script always produces the same report, byte for byte, on every
//! platform.

mod command;
mod engine;
mod error;
mod modelling;
mod script;
mod wire;

pub use command::{
    AxisSpec, BlendSpec, Command, ConstraintKind, ConstraintSpec, EdgeQuery, EntitySpec, Extent,
    FreeEntity, Healed, HoleSpec, METRIC_HOLES, NamedAxis, NamedPlane, Operation, Outcome,
    PatternLayout, PlaneSpec, TransformSpec,
};
pub use engine::{BodySnapshot, DocumentSnapshot, Engine, SketchSnapshot};
pub use error::{CommandError, ErrorCode};
pub use script::{BatchReport, Failure, PROTOCOL_VERSION, Report, run_batch, run_script};

/// A concise reference to every command, written for people and for
/// programs such as AI agents that drive the engine.
pub const COMMAND_REFERENCE: &str = include_str!("reference.md");
