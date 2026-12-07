use std::collections::BTreeMap;

use mogambo_json::Value;
use mogambo_math::LengthUnit;

use crate::command::{Command, Outcome};
use crate::engine::{DocumentSnapshot, Engine};
use crate::error::{CommandError, ErrorCode};

/// The version of the command protocol this engine speaks.
///
/// Version 0 is unstable and may change without notice.
pub const PROTOCOL_VERSION: u32 = 0;

struct Script {
    mogambo: u32,
    units: Option<String>,
    // Kept as raw values so that a malformed command is reported with its
    // position instead of failing the whole file.
    commands: Vec<Value>,
}

fn read_script(source: &str) -> Result<Script, String> {
    let v = mogambo_json::parse(source).map_err(|e| e.to_string())?;
    let mut f = crate::wire::Fields::new(&v, "the script")?;
    let mogambo = f.req("mogambo", |v, at| {
        v.as_i64()
            .and_then(|i| u32::try_from(i).ok())
            .ok_or_else(|| format!("{at} must be a version number, not {}", v.kind()))
    })?;
    let units = f.opt("units", crate::wire::string)?;
    let commands = f.req("commands", |v, at| {
        crate::wire::array(v, at).map(<[Value]>::to_vec)
    })?;
    f.finish()?;
    Ok(Script {
        mogambo,
        units,
        commands,
    })
}

/// The result of running a script.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Protocol version of this report.
    pub mogambo: u32,
    /// One outcome per command that succeeded, in order.
    pub results: Vec<Outcome>,
    /// The failure that stopped the script, if any.
    pub error: Option<Failure>,
    /// The document as it stood when the script stopped.
    pub document: DocumentSnapshot,
    /// Files produced by export commands, by name. Not part of the JSON
    /// report; the client writes them where it chooses.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Report {
    /// True if every command succeeded.
    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }

    /// Serialises the report as indented JSON ending in a single newline.
    ///
    /// The output is canonical: the same report always gives the same bytes.
    pub fn to_json(&self) -> String {
        let mut text = self.to_json_value().to_pretty();
        text.push('\n');
        text
    }
}

/// A failure and where in the script it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Zero-based index of the failing command, or absent if the failure is
    /// not tied to one command.
    pub command: Option<usize>,
    /// The error itself.
    pub error: CommandError,
}

/// The result of running a batch of commands on an existing document.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchReport {
    /// One outcome per command that succeeded, in order.
    pub results: Vec<Outcome>,
    /// The failure that stopped the batch, if any. When there is one, the
    /// document is exactly as it was before the batch.
    pub error: Option<Failure>,
    /// The document after the batch.
    pub document: DocumentSnapshot,
}

/// Runs commands, given as JSON values, on a document, all or nothing: if
/// any fails, or transactions are left open, every change the batch made
/// is undone.
pub fn run_batch(engine: &mut Engine, commands: &[Value]) -> BatchReport {
    let before = engine.clone();
    let mut results = Vec::with_capacity(commands.len());
    let mut error = None;
    for (index, raw) in commands.iter().enumerate() {
        let command = match Command::from_json(raw) {
            Ok(c) => c,
            Err(e) => {
                error = Some(Failure {
                    command: Some(index),
                    error: CommandError::new(ErrorCode::InvalidCommand, e),
                });
                break;
            }
        };
        match engine.execute(&command) {
            Ok(outcome) => results.push(outcome),
            Err(e) => {
                error = Some(Failure {
                    command: Some(index),
                    error: e,
                });
                break;
            }
        }
    }
    if error.is_none() && engine.open_transactions() > before.open_transactions() {
        error = Some(Failure {
            command: None,
            error: CommandError::new(
                ErrorCode::OpenTransaction,
                "the batch ended with a transaction still open",
            )
            .with_hint("end each `tx.begin` with `tx.commit` or `tx.rollback`"),
        });
    }
    if error.is_some() {
        *engine = before;
    }
    BatchReport {
        results,
        error,
        document: engine.snapshot(),
    }
}

/// Runs a script: a JSON object of the form
/// `{"mogambo": 0, "units": "mm", "commands": [...]}`.
///
/// `units` is the unit every length in the script is written in, one of
/// `um`, `mm`, `cm`, `m`, `in` and `ft`. It is optional and defaults to `mm`.
///
/// Commands run in order against a new, empty document. The first failure
/// stops the script; the report then holds the outcomes of the commands
/// before it, the error, and the document as it stood. A script that ends
/// with a transaction still open is a failure.
pub fn run_script(source: &str) -> Report {
    let mut engine = Engine::new();
    let mut results = Vec::new();
    let error = run(source, &mut engine, &mut results).err();
    Report {
        mogambo: PROTOCOL_VERSION,
        results,
        error,
        document: engine.snapshot(),
        files: engine.files().clone(),
    }
}

fn run(source: &str, engine: &mut Engine, results: &mut Vec<Outcome>) -> Result<(), Failure> {
    let script = read_script(source).map_err(|e| Failure {
        command: None,
        error: CommandError::new(ErrorCode::InvalidScript, e)
            .with_hint("a script is {\"mogambo\": 0, \"commands\": [...]}"),
    })?;
    if script.mogambo != PROTOCOL_VERSION {
        return Err(Failure {
            command: None,
            error: CommandError::new(
                ErrorCode::UnsupportedVersion,
                format!(
                    "script uses protocol version {}, this engine speaks version {PROTOCOL_VERSION}",
                    script.mogambo
                ),
            ),
        });
    }
    if let Some(symbol) = &script.units {
        let unit = LengthUnit::from_symbol(symbol).ok_or_else(|| Failure {
            command: None,
            error: CommandError::new(
                ErrorCode::InvalidScript,
                format!("\"{symbol}\" is not a known length unit"),
            )
            .with_hint("use one of um, mm, cm, m, in, ft"),
        })?;
        *engine = Engine::with_unit(unit);
    }
    for (index, raw) in script.commands.into_iter().enumerate() {
        let command = Command::from_json(&raw).map_err(|e| Failure {
            command: Some(index),
            error: CommandError::new(ErrorCode::InvalidCommand, e),
        })?;
        let outcome = engine.execute(&command).map_err(|error| Failure {
            command: Some(index),
            error,
        })?;
        results.push(outcome);
    }
    if engine.open_transactions() > 0 {
        return Err(Failure {
            command: None,
            error: CommandError::new(
                ErrorCode::OpenTransaction,
                format!(
                    "the script ended with {} transaction(s) still open",
                    engine.open_transactions()
                ),
            )
            .with_hint("end each `tx.begin` with `tx.commit` or `tx.rollback`"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_index_of_a_malformed_command() {
        let report = run_script(
            r#"{"mogambo": 0, "commands": [
                {"op": "point.create", "id": "a", "at": [0, 0, 0]},
                {"op": "point.create", "id": "b", "att": [0, 0, 0]}
            ]}"#,
        );
        let failure = report.error.unwrap();
        assert_eq!(failure.command, Some(1));
        assert_eq!(failure.error.code, ErrorCode::InvalidCommand);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.document.points.len(), 1);
    }

    #[test]
    fn rejects_unknown_operations_and_versions() {
        let unknown = run_script(r#"{"mogambo": 0, "commands": [{"op": "nope"}]}"#);
        assert_eq!(unknown.error.unwrap().error.code, ErrorCode::InvalidCommand);
        let version = run_script(r#"{"mogambo": 99, "commands": []}"#);
        assert_eq!(
            version.error.unwrap().error.code,
            ErrorCode::UnsupportedVersion
        );
        let garbage = run_script("not json");
        assert_eq!(garbage.error.unwrap().error.code, ErrorCode::InvalidScript);
    }

    #[test]
    fn units_are_declared_in_the_script() {
        let inches = run_script(r#"{"mogambo": 0, "units": "in", "commands": []}"#);
        assert!(inches.is_ok());
        assert_eq!(inches.document.units, "in");
        let default = run_script(r#"{"mogambo": 0, "commands": []}"#);
        assert_eq!(default.document.units, "mm");
        let unknown = run_script(r#"{"mogambo": 0, "units": "furlong", "commands": []}"#);
        assert_eq!(unknown.error.unwrap().error.code, ErrorCode::InvalidScript);
    }

    #[test]
    fn an_unclosed_transaction_is_a_failure() {
        let report = run_script(r#"{"mogambo": 0, "commands": [{"op": "tx.begin"}]}"#);
        assert_eq!(report.error.unwrap().error.code, ErrorCode::OpenTransaction);
    }

    #[test]
    fn commands_are_read_from_json() {
        let text = r#"{"op":"entity.transform","targets":["a"],"transform":{"kind":"rotate","axis":[0.0,0.0,1.0],"angle_deg":90.0,"about":[0.0,0.0,0.0]}}"#;
        let command = Command::from_json(&mogambo_json::parse(text).unwrap()).unwrap();
        assert_eq!(
            command,
            Command::EntityTransform {
                targets: vec!["a".into()],
                transform: crate::TransformSpec::Rotate {
                    axis: [0.0, 0.0, 1.0],
                    angle_deg: 90.0,
                    about: [0.0; 3],
                },
            }
        );
    }
}
