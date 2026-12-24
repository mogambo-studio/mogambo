use std::collections::BTreeMap;

use mogambo_math::{Frame3, LengthUnit, Point3, Tolerance, Transform3, Vec3};
use mogambo_sketch::{Entity, Sketch};
use mogambo_topology::Body;

use crate::command::{Command, Operation, Outcome, TransformSpec};
use crate::error::{CommandError, ErrorCode};

/// Everything a transaction must be able to restore.
#[derive(Debug, Clone, Default)]
pub(crate) struct State {
    // Ordered maps only: iteration order must never depend on a hash seed.
    pub(crate) points: BTreeMap<String, Point3>,
    pub(crate) next_point: u64,
    pub(crate) sketches: BTreeMap<String, SketchState>,
    /// Features in build order.
    pub(crate) features: Vec<Feature>,
    /// The body each feature made, by feature identifier.
    pub(crate) bodies: BTreeMap<String, Body>,
    /// Files produced by export commands, by name.
    pub(crate) files: BTreeMap<String, Vec<u8>>,
}

/// A sketch and the plane it lies on.
#[derive(Debug, Clone)]
pub(crate) struct SketchState {
    pub(crate) plane: Frame3,
    pub(crate) sketch: Sketch,
}

/// A recipe for a body, rebuilt whenever its inputs change.
#[derive(Debug, Clone)]
pub(crate) struct Feature {
    pub(crate) id: String,
    pub(crate) sketch: String,
    pub(crate) shape: Shape,
    pub(crate) operation: Operation,
    /// The body acted on, unless the operation is `new`.
    pub(crate) body: Option<String>,
}

/// How a feature sweeps its sketch's profile.
#[derive(Debug, Clone)]
pub(crate) enum Shape {
    Extrude {
        distance: f64,
        extent: crate::command::Extent,
        draft: f64,
    },
    /// Holes at the sketch's free points.
    Hole { spec: crate::command::HoleSpec },
    Revolve {
        origin: [f64; 2],
        direction: [f64; 2],
        angle: f64,
    },
    /// Another feature's tool, made again at places along a path drawn in
    /// a sketch, starting from its end `from`.
    PatternAlong {
        source: String,
        path: String,
        from: String,
        count: u32,
        spacing: Option<f64>,
    },
    /// The feature's body, repeated by each motion and joined to itself.
    PatternBody { motions: Vec<Transform3> },
    /// Another feature's tool, made again at each point of a sketch that
    /// no curve uses, measured from the point `from`.
    PatternAt {
        source: String,
        points: String,
        from: String,
    },
    /// Another feature's tool, made again and moved by each motion.
    Pattern {
        source: String,
        motions: Vec<Transform3>,
    },
    /// The body an extrusion made, hollowed.
    Shell {
        source: String,
        thickness: f64,
        open: String,
    },
    /// The profile swept along the path in another sketch.
    Sweep { path: String },
    /// A loft from the profile through others to the one in `to`.
    Loft {
        to: String,
        through: Vec<String>,
        guides: Vec<String>,
    },
    /// Another feature's tool, reflected in the plane through `origin`
    /// with unit `normal`.
    Mirror {
        source: String,
        origin: Point3,
        normal: Vec3,
    },
    /// Bodies read from a file, kept as read.
    Import { bodies: Vec<(String, Body)> },
    /// The round hole or boss a face of the feature's body is part of,
    /// taken away.
    Remove { face: String },
    /// A flat face of the feature's body moved out or in.
    Push { face: String, distance: f64 },
    /// The feature's body hollowed, face by face.
    Hollow { thickness: f64, open: Vec<String> },
    /// The feature's body cut at the plane through `origin` with unit
    /// `normal`: the part ahead of it becomes a new body.
    Split { origin: Point3, normal: Vec3 },
    /// A new body: another as it stands, its parts named as instances.
    Copy { source: String },
    /// The feature's body, moved.
    Move { motion: Transform3 },
    /// Another body, joined to this feature's body, cut from it or
    /// intersected with it, and removed unless kept.
    Combine { with: String, keep: bool },
    /// Fillets or chamfers of the edges the queries select.
    Blend {
        edges: Vec<crate::command::EdgeQuery>,
        blend: crate::command::BlendSpec,
    },
}

impl Feature {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn uses_sketch(&self, sketch_id: &str) -> bool {
        self.sketch == sketch_id
            || matches!(&self.shape, Shape::Sweep { path } if path == sketch_id)
            || matches!(&self.shape, Shape::PatternAt { points, .. } if points == sketch_id)
            || matches!(&self.shape, Shape::PatternAlong { path, .. } if path == sketch_id)
            || matches!(&self.shape, Shape::Loft { to, through, guides }
                if to == sketch_id
                    || through.iter().chain(guides).any(|t| t == sketch_id))
    }
}

/// A document and the means to change it.
///
/// Each command is atomic: it either succeeds completely or fails and leaves
/// the document exactly as it was.
#[derive(Debug, Clone, Default)]
pub struct Engine {
    pub(crate) tolerance: Tolerance,
    pub(crate) state: State,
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
            Command::SketchCreate { .. }
            | Command::SketchAdd { .. }
            | Command::SketchDimension { .. }
            | Command::SketchRemove { .. }
            | Command::FeatureExtrude { .. }
            | Command::FeatureHole { .. }
            | Command::FeatureRevolve { .. }
            | Command::FeaturePattern { .. }
            | Command::FeaturePatternAt { .. }
            | Command::BodyPattern { .. }
            | Command::FeaturePatternAlong { .. }
            | Command::FeatureBlend { .. }
            | Command::FeatureMirror { .. }
            | Command::FeatureSweep { .. }
            | Command::FeatureLoft { .. }
            | Command::FeatureShell { .. }
            | Command::BodyCombine { .. }
            | Command::BodyMove { .. }
            | Command::BodyCopy { .. }
            | Command::BodySplit { .. }
            | Command::BodyShell { .. }
            | Command::FacePush { .. }
            | Command::FaceDelete { .. }
            | Command::ImportStep { .. }
            | Command::MeasureMass { .. }
            | Command::MeasureInterference { .. }
            | Command::ExportStl { .. }
            | Command::ExportPicture { .. }
            | Command::Export3mf { .. }
            | Command::ExportStep { .. }
            | Command::ExportView { .. } => {
                // These commands change several things in turn; undo them all
                // if any step fails.
                let before = self.state.clone();
                let result = self.execute_modelling(command);
                if result.is_err() {
                    self.state = before;
                }
                result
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
            sketches: self
                .state
                .sketches
                .iter()
                .map(|(id, s)| (id.clone(), SketchSnapshot::of(s)))
                .collect(),
            bodies: self
                .state
                .bodies
                .iter()
                .map(|(id, b)| (id.clone(), BodySnapshot::of(b)))
                .collect(),
        }
    }

    /// Files produced by export commands so far, by name.
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.state.files
    }

    /// True if a point, sketch, feature or body already has the identifier.
    pub(crate) fn id_in_use(&self, id: &str) -> bool {
        self.state.points.contains_key(id)
            || self.state.sketches.contains_key(id)
            || self.state.bodies.contains_key(id)
            || self.state.features.iter().any(|f| {
                f.id() == id
                    // A pattern's copies are named as features `<id>.<k>`.
                    || match &f.shape {
                        Shape::Pattern { motions, .. } => id
                            .strip_prefix(f.id())
                            .and_then(|rest| rest.strip_prefix('.'))
                            .and_then(|k| k.parse::<usize>().ok())
                            .is_some_and(|k| k >= 1 && k <= motions.len()),
                        // However many points its sketch comes to have.
                        Shape::PatternAt { .. } | Shape::PatternAlong { .. } => id
                            .strip_prefix(f.id())
                            .and_then(|rest| rest.strip_prefix('.'))
                            .is_some_and(|k| k.parse::<usize>().is_ok()),
                        _ => false,
                    }
            })
    }

    /// Accepts a new document-level identifier.
    pub(crate) fn fresh_id(&self, id: &str) -> Result<(), CommandError> {
        validate_id(id)?;
        if self.id_in_use(id) {
            return Err(CommandError::new(
                ErrorCode::DuplicateId,
                format!("\"{id}\" is already in use"),
            )
            .with_hint("choose another id"));
        }
        Ok(())
    }

    fn point_create(&mut self, id: Option<&str>, at: [f64; 3]) -> Result<Outcome, CommandError> {
        let position = self.placeable(Point3::from_array(at), "at")?;
        let (id, next_point) = match id {
            Some(id) => {
                validate_id(id)?;
                if self.id_in_use(id) {
                    return Err(CommandError::new(
                        ErrorCode::DuplicateId,
                        format!("\"{id}\" is already in use"),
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
                    if !self.id_in_use(&candidate) {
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
    pub(crate) fn placeable(&self, p: Point3, what: &str) -> Result<Point3, CommandError> {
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
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentSnapshot {
    /// The unit every length is written in, such as `mm`.
    pub units: &'static str,
    /// Every point, by identifier, as `[x, y, z]`.
    pub points: BTreeMap<String, [f64; 3]>,
    /// Every sketch, by identifier.
    pub sketches: BTreeMap<String, SketchSnapshot>,
    /// Every body, by identifier.
    pub bodies: BTreeMap<String, BodySnapshot>,
}

/// A sketch, in wire form.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchSnapshot {
    /// The sketch's origin in the world.
    pub origin: [f64; 3],
    /// The sketch plane's normal.
    pub normal: [f64; 3],
    /// The sketch's X direction.
    pub x_axis: [f64; 3],
    /// Every point, by identifier, as `[x, y]` in the sketch plane.
    pub points: BTreeMap<String, [f64; 2]>,
    /// The radius of every circle, by identifier.
    pub radii: BTreeMap<String, f64>,
    /// Every ellipse, by identifier: its larger radius, its smaller, and
    /// the angle of the larger from the X axis in degrees.
    pub ellipses: BTreeMap<String, [f64; 3]>,
    /// Every spline, by identifier, as points along it close enough
    /// together to draw it by: sixteen steps between each two of the
    /// points it passes through, a closed one ending where it began.
    pub splines: BTreeMap<String, Vec<[f64; 2]>>,
    /// Number of constraints.
    pub constraints: usize,
}

impl SketchSnapshot {
    fn of(s: &SketchState) -> Self {
        let mut points = BTreeMap::new();
        let mut radii = BTreeMap::new();
        let mut ellipses = BTreeMap::new();
        let mut splines = BTreeMap::new();
        for (id, entity) in s.sketch.entities() {
            match entity {
                Entity::Point { x, y } => {
                    points.insert(id.to_owned(), [*x, *y]);
                }
                Entity::Circle { radius, .. } => {
                    radii.insert(id.to_owned(), *radius);
                }
                Entity::Ellipse {
                    major,
                    minor,
                    angle,
                    ..
                } => {
                    ellipses.insert(id.to_owned(), [*major, *minor, *angle]);
                }
                Entity::Spline { .. } => {
                    // None while two of its points in a row coincide.
                    if let Some(pieces) = s.sketch.spline(id) {
                        let mut walk: Vec<[f64; 2]> = pieces
                            .iter()
                            .flat_map(|b| {
                                (0..16)
                                    .map(move |k| mogambo_sketch::bezier_point(b, k as f64 / 16.0))
                            })
                            .collect();
                        walk.push(pieces[pieces.len() - 1][3]);
                        splines.insert(id.to_owned(), walk);
                    }
                }
                Entity::Line { .. } | Entity::Arc { .. } => {}
            }
        }
        Self {
            origin: s.plane.origin().to_array(),
            normal: s.plane.z().to_array(),
            x_axis: s.plane.x().to_array(),
            points,
            radii,
            ellipses,
            splines,
            constraints: s.sketch.constraints().count(),
        }
    }
}

/// A body, in wire form.
#[derive(Debug, Clone, PartialEq)]
pub struct BodySnapshot {
    /// Number of faces.
    pub faces: usize,
    /// Number of edges.
    pub edges: usize,
    /// Number of vertices.
    pub vertices: usize,
}

impl BodySnapshot {
    fn of(b: &Body) -> Self {
        Self {
            faces: b.face_ids().len(),
            edges: b.edge_ids().len(),
            vertices: b.vertex_ids().len(),
        }
    }
}

pub(crate) fn build_transform(spec: &TransformSpec) -> Result<Transform3, CommandError> {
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

pub(crate) fn validate_id(id: &str) -> Result<(), CommandError> {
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

pub(crate) fn finite(value: f64, what: &str) -> Result<f64, CommandError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(not_finite(what))
    }
}

pub(crate) fn finite_point(p: Point3, what: &str) -> Result<Point3, CommandError> {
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
