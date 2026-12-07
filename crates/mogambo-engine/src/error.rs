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
}

impl CommandError {
    /// Creates an error with no hint.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
        }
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
}
