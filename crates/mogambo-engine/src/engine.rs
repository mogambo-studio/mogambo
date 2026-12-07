use std::collections::BTreeMap;

use mogambo_math::{LengthUnit, Point3, Tolerance, Transform3, Vec3};
use serde::Serialize;

use crate::command::{Command, Outcome, TransformSpec};
use crate::error::{CommandError, ErrorCode};

/// Everything a transaction must be able to restore.
#[derive(Debug, Clone, Default)]
struct State {
    // Ordered maps only: iteration order must never depend on a hash seed.
    points: BTreeMap<String, Point3>,
    next_point: u64,
}

/// A document and the means to change it.
///
/// Each command is atomic: it either succeeds completely or fails and leaves
/// the document exactly as it was.
#[derive(Debug, Clone, Default)]
pub struct Engine {
    tolerance: Tolerance,
    state: State,
    /// One saved state per open transaction, outermost first.
    saved: Vec<State>,
}

impl Engine {
    /// Creates an engine holding an empty document in millimetres.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an engine holding an empty document whose lengths are written
    /// in `unit`.
    pub fn with_unit(unit: LengthUnit) -> Self {
        Self {
            tolerance: Tolerance::for_unit(unit),
            ..Self::default()
        }
    }

    /// The document's tolerances.
    pub fn tolerance(&self) -> &Tolerance {
        &self.tolerance
    }

    /// Executes one command.
    pub fn execute(&mut self, command: &Command) -> Result<Outcome, CommandError> {
        match command {
            Command::PointCreate { id, at } => self.point_create(id.as_deref(), *at),
            Command::EntityTransform { targets, transform } => {
                self.entity_transform(targets, transform)
            }
            Command::MeasureDistance { from, to } => {
                let distance = self.point(from)?.distance(self.point(to)?);
                Ok(Outcome::Distance {
                    distance: finite(distance, "distance")?,
                })
            }
            Command::TxBegin {} => {
                self.saved.push(self.state.clone());
                Ok(Outcome::Done {})
            }
            Command::TxCommit {} => {
                self.saved.pop().ok_or_else(no_transaction)?;
                Ok(Outcome::Done {})
            }
            Command::TxRollback {} => {
                self.state = self.saved.pop().ok_or_else(no_transaction)?;
                Ok(Outcome::Done {})
            }
        }
    }

    /// Number of transactions currently open.
    pub fn open_transactions(&self) -> usize {
        self.saved.len()
    }

    /// Returns the current contents of the document.
    pub fn snapshot(&self) -> DocumentSnapshot {
        DocumentSnapshot {
            units: self.tolerance.unit().symbol(),
            points: self
                .state
                .points
                .iter()
                .map(|(id, p)| (id.clone(), p.to_array()))
                .collect(),
        }
    }

    fn point_create(&mut self, id: Option<&str>, at: [f64; 3]) -> Result<Outcome, CommandError> {
        let position = self.placeable(Point3::from_array(at), "at")?;
        let (id, next_point) = match id {
            Some(id) => {
                validate_id(id)?;
                if self.state.points.contains_key(id) {
                    return Err(CommandError::new(
                        ErrorCode::DuplicateId,
                        format!("a point named \"{id}\" already exists"),
                    )
                    .with_hint("choose another id, or omit `id` to have one assigned"));
                }
                (id.to_owned(), self.state.next_point)
            }
            None => {
                let mut n = self.state.next_point;
                loop {
                    n += 1;
                    let candidate = format!("point-{n}");
                    if !self.state.points.contains_key(&candidate) {
                        break (candidate, n);
                    }
                }
            }
        };
        self.state.next_point = next_point;
        self.state.points.insert(id.clone(), position);
        Ok(Outcome::PointCreated { id })
    }

    fn entity_transform(
        &mut self,
        targets: &[String],
        spec: &TransformSpec,
    ) -> Result<Outcome, CommandError> {
        let transform = build_transform(spec)?;
        // Compute every new position before changing anything, so a failure
        // part-way through leaves the document untouched.
        let mut moved = Vec::with_capacity(targets.len());
        for id in targets {
            let position = transform.apply_point(self.point(id)?);
            moved.push((id, self.placeable(position, "transformed position")?));
        }
        for (id, position) in moved {
            self.state.points.insert(id.clone(), position);
        }
        Ok(Outcome::Transformed {
            transformed: targets.to_vec(),
        })
    }

    /// Accepts a position only if it is finite and inside the model space.
    fn placeable(&self, p: Point3, what: &str) -> Result<Point3, CommandError> {
        let p = finite_point(p, what)?;
        if self.tolerance.contains(p) {
            return Ok(p);
        }
        let limit = self.tolerance.half_size();
        let unit = self.tolerance.unit().symbol();
        Err(CommandError::new(
            ErrorCode::OutsideModelSpace,
            format!(
                "`{what}` [{}, {}, {}] lies outside the model space",
                p.x, p.y, p.z
            ),
        )
        .with_hint(format!(
            "every coordinate must be within -{limit} to {limit} {unit} (500 m)"
        )))
    }

    fn point(&self, id: &str) -> Result<Point3, CommandError> {
        self.state.points.get(id).copied().ok_or_else(|| {
            let error = CommandError::new(
                ErrorCode::UnknownEntity,
                format!("no entity named \"{id}\""),
            );
            if self.state.points.is_empty() {
                error.with_hint("the document is empty; create the entity first")
            } else {
                let known: Vec<&str> = self.state.points.keys().map(String::as_str).collect();
                error.with_hint(format!("known entities: {}", known.join(", ")))
            }
        })
    }
}

/// The contents of a document at one moment, in wire form.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentSnapshot {
    /// The unit every length is written in, such as `mm`.
    pub units: &'static str,
    /// Every point, by identifier, as `[x, y, z]`.
    pub points: BTreeMap<String, [f64; 3]>,
}

fn build_transform(spec: &TransformSpec) -> Result<Transform3, CommandError> {
    match spec {
        TransformSpec::Translate { by } => {
            let by = Vec3::from_array(*by);
            if !by.is_finite() {
                return Err(not_finite("by"));
            }
            Ok(Transform3::translation(by))
        }
        TransformSpec::Rotate {
            axis,
            angle_deg,
            about,
        } => {
            let about = finite_point(Point3::from_array(*about), "about")?;
            let angle = finite(*angle_deg, "angle_deg")?;
            let axis = Vec3::from_array(*axis).normalized().ok_or_else(|| {
                CommandError::new(ErrorCode::InvalidValue, "rotation axis has no direction")
                    .with_hint("give `axis` a non-zero finite length, for example [0, 0, 1]")
            })?;
            Ok(Transform3::rotation(about, axis, angle))
        }
    }
}

fn validate_id(id: &str) -> Result<(), CommandError> {
    let valid = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if valid {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorCode::InvalidId,
            format!("\"{id}\" is not a valid identifier"),
        )
        .with_hint("use 1 to 128 characters from A-Z, a-z, 0-9, '_', '-' and '.'"))
    }
}

fn finite(value: f64, what: &str) -> Result<f64, CommandError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(not_finite(what))
    }
}

fn finite_point(p: Point3, what: &str) -> Result<Point3, CommandError> {
    if p.is_finite() {
        Ok(p)
    } else {
        Err(not_finite(what))
    }
}

fn not_finite(what: &str) -> CommandError {
    CommandError::new(
        ErrorCode::InvalidValue,
        format!("`{what}` is not a finite number"),
    )
    .with_hint("values must be finite; check for overflow in the inputs")
}

fn no_transaction() -> CommandError {
    CommandError::new(ErrorCode::NoTransaction, "no transaction is open")
        .with_hint("send `tx.begin` first")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(engine: &mut Engine, id: &str, at: [f64; 3]) {
        engine
            .execute(&Command::PointCreate {
                id: Some(id.into()),
                at,
            })
            .unwrap();
    }

    #[test]
    fn assigned_ids_skip_names_in_use() {
        let mut engine = Engine::new();
        create(&mut engine, "point-1", [0.0; 3]);
        let outcome = engine
            .execute(&Command::PointCreate {
                id: None,
                at: [1.0; 3],
            })
            .unwrap();
        assert_eq!(
            outcome,
            Outcome::PointCreated {
                id: "point-2".into()
            }
        );
    }

    #[test]
    fn duplicate_and_invalid_ids_are_rejected() {
        let mut engine = Engine::new();
        create(&mut engine, "a", [0.0; 3]);
        let duplicate = engine
            .execute(&Command::PointCreate {
                id: Some("a".into()),
                at: [0.0; 3],
            })
            .unwrap_err();
        assert_eq!(duplicate.code, ErrorCode::DuplicateId);
        let invalid = engine
            .execute(&Command::PointCreate {
                id: Some("has space".into()),
                at: [0.0; 3],
            })
            .unwrap_err();
        assert_eq!(invalid.code, ErrorCode::InvalidId);
    }

    #[test]
    fn failed_transform_changes_nothing() {
        let mut engine = Engine::new();
        create(&mut engine, "a", [1.0, 0.0, 0.0]);
        let before = engine.snapshot();
        let error = engine
            .execute(&Command::EntityTransform {
                targets: vec!["a".into(), "missing".into()],
                transform: TransformSpec::Translate { by: [1.0; 3] },
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownEntity);
        assert_eq!(error.hint.as_deref(), Some("known entities: a"));
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn rollback_restores_and_commit_keeps() {
        let mut engine = Engine::new();
        create(&mut engine, "a", [0.0; 3]);
        let before = engine.snapshot();

        engine.execute(&Command::TxBegin {}).unwrap();
        create(&mut engine, "b", [1.0; 3]);
        engine.execute(&Command::TxRollback {}).unwrap();
        assert_eq!(engine.snapshot(), before);

        engine.execute(&Command::TxBegin {}).unwrap();
        create(&mut engine, "b", [1.0; 3]);
        engine.execute(&Command::TxCommit {}).unwrap();
        assert_eq!(engine.snapshot().points.len(), 2);
        assert_eq!(engine.open_transactions(), 0);

        let error = engine.execute(&Command::TxCommit {}).unwrap_err();
        assert_eq!(error.code, ErrorCode::NoTransaction);
    }

    #[test]
    fn positions_must_lie_in_the_model_space() {
        let mut engine = Engine::with_unit(LengthUnit::Metre);
        create(&mut engine, "edge", [500.0, -500.0, 500.0]);
        let error = engine
            .execute(&Command::PointCreate {
                id: Some("far".into()),
                at: [500.5, 0.0, 0.0],
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::OutsideModelSpace);
        let before = engine.snapshot();
        let error = engine
            .execute(&Command::EntityTransform {
                targets: vec!["edge".into()],
                transform: TransformSpec::Translate {
                    by: [1.0, 0.0, 0.0],
                },
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::OutsideModelSpace);
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn zero_axis_is_rejected_with_a_hint() {
        let mut engine = Engine::new();
        create(&mut engine, "a", [1.0, 0.0, 0.0]);
        let error = engine
            .execute(&Command::EntityTransform {
                targets: vec!["a".into()],
                transform: TransformSpec::Rotate {
                    axis: [0.0; 3],
                    angle_deg: 90.0,
                    about: [0.0; 3],
                },
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidValue);
        assert!(error.hint.is_some());
    }
}
