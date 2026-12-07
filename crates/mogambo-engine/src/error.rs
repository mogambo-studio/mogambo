use core::fmt;

use serde::Serialize;

/// Why a command failed.
///
/// Errors are structured so that a program can act on them: `code` is stable
/// and machine-readable, `message` says what went wrong, and `hint` says what
/// would fix it when the engine can tell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    /// Stable machine-readable category.
    pub code: ErrorCode,
    /// What went wrong, in one sentence.
    pub message: String,
    /// What would fix it, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Identifiers of the entities or constraints involved, when the
    /// failure is about particular ones, such as the constraints in a
    /// conflict.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub involved: Vec<String>,
}

impl CommandError {
    /// Creates an error with no hint.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            involved: Vec::new(),
        }
    }

    /// Names the entities or constraints involved.
    pub fn with_involved(mut self, involved: Vec<String>) -> Self {
        self.involved = involved;
        self
    }

    /// Adds a hint describing how to fix the problem.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for CommandError {}

/// Stable categories of failure. New codes may be added; existing codes keep
/// their meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The script is not valid JSON or does not have the expected shape.
    InvalidScript,
    /// The script was written for a protocol version this engine does not
    /// speak.
    UnsupportedVersion,
    /// The command is not a known operation or has the wrong fields.
    InvalidCommand,
    /// A value is out of range or not usable, such as a zero-length axis.
    InvalidValue,
    /// A position lies outside the model space, the cube of 1 km centred on
    /// the origin.
    OutsideModelSpace,
    /// An identifier is malformed.
    InvalidId,
    /// An identifier is already in use.
    DuplicateId,
    /// No entity has the given identifier.
    UnknownEntity,
    /// `tx.commit` or `tx.rollback` was sent with no transaction open.
    NoTransaction,
    /// The script ended with a transaction still open.
    OpenTransaction,
    /// An entity exists but is not of the kind the command needs, such as a
    /// line where a point is required.
    WrongKind,
    /// The sketch's constraints cannot all hold at once. `involved` lists
    /// the constraints in conflict.
    SketchConflict,
    /// The constraints may be satisfiable, but not by moving the sketch
    /// continuously from its current shape. `involved` lists the
    /// constraints concerned.
    SketchUnreachable,
    /// The sketch does not form a closed profile a feature can use.
    InvalidProfile,
    /// A feature could not be built from valid inputs.
    FeatureFailed,
    /// The inputs are valid but call for geometry the engine does not
    /// handle yet, such as a boolean between two cylinders at an angle.
    /// `involved` names the entities concerned.
    Unsupported,
    /// The body has no mass properties, for example because it is not a
    /// solid.
    NotMeasurable,
    /// A body could not be written in the requested format.
    ExportFailed,
}
