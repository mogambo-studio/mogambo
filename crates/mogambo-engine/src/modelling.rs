//! Sketches, features and measurements of bodies.

use mogambo_exchange::{checksum, step, stl, threemf, view};

/// The mesh file formats.
#[derive(Clone, Copy)]
enum MeshFormat {
    /// A picture of this width and height.
    Picture(usize, usize),
    Stl,
    ThreeMf,
    View,
}
use mogambo_math::{Frame3, Point3, Transform3, Vec3};
use mogambo_modeling::{
    Blend, BooleanError, BooleanOp, ExtrudeError, MassError, MeshOptions, RevolveError, boolean,
    extrude, mass_properties, revolve, tessellate_parts,
};
use mogambo_sketch::{Constraint, FailureKind, Sketch, SketchError, SolveFailure};

use crate::command::{
    AxisSpec, BlendSpec, Command, ConstraintKind, ConstraintSpec, EdgeQuery, EntitySpec,
    FreeEntity, NamedAxis, NamedPlane, Operation, Outcome, PatternLayout, PlaneSpec,
};
use crate::engine::{Engine, Feature, Shape, SketchState, finite};
use crate::error::{CommandError, ErrorCode};

impl Engine {
    /// Runs one of the modelling commands. On failure the caller restores
    /// the state.
    pub(crate) fn execute_modelling(&mut self, command: &Command) -> Result<Outcome, CommandError> {
        match command {
            Command::SketchCreate { id, plane } => {
                self.fresh_id(id)?;
                let plane = self.plane(plane)?;
                let sketch = Sketch::new(self.tolerance);
                self.state
                    .sketches
                    .insert(id.clone(), SketchState { plane, sketch });
                Ok(Outcome::SketchCreated { sketch: id.clone() })
            }
            Command::SketchAdd {
                sketch,
                entities,
                constraints,
            } => {
                let s = self.sketch_mut(sketch)?;
                // Points first, so that curves may be listed before the points
                // they use.
                let (points, curves): (Vec<_>, Vec<_>) = entities
                    .iter()
                    .partition(|e| matches!(e, EntitySpec::Point { .. }));
                for e in points.into_iter().chain(curves) {
                    add_entity(s, e)?;
                }
                for c in constraints {
                    add_constraint(s, c)?;
                }
                self.solve_and_rebuild(sketch)
            }
            Command::SketchDimension {
                sketch,
                constraint,
                value,
            } => {
                let value = finite(*value, "value")?;
                let s = self.sketch_mut(sketch)?;
                if s.constraint(constraint)
                    .is_some_and(|c| c.value().is_none())
                {
                    return Err(CommandError::new(
                        ErrorCode::WrongKind,
                        format!("constraint \"{constraint}\" is not a dimension"),
                    )
                    .with_hint("only distance, point_line_distance, radius, diameter and angle constraints have values"));
                }
                s.set_dimension(constraint, value).map_err(sketch_error)?;
                self.solve_and_rebuild(sketch)
            }
            Command::SketchRemove {
                sketch,
                constraints,
            } => {
                let s = self.sketch_mut(sketch)?;
                for c in constraints {
                    s.remove_constraint(c).map_err(sketch_error)?;
                }
                self.solve_and_rebuild(sketch)
            }
            Command::FeatureHole {
                id,
                sketch,
                spec,
                body,
            } => {
                let bad =
                    |what: &str| Err(CommandError::new(ErrorCode::InvalidValue, what.to_owned()));
                let positive = |v: f64| v.is_finite() && v > 0.0;
                if !positive(spec.diameter) {
                    return bad("a hole's `diameter` must be positive");
                }
                if spec.depth.is_some_and(|d| !positive(d)) {
                    return bad("a hole's `depth` must be positive");
                }
                if spec.counterbore.is_some() && spec.countersink.is_some() {
                    return bad("a hole is counterbored or countersunk, not both");
                }
                if let Some((d, h)) = spec.counterbore
                    && !(positive(h) && d > spec.diameter && spec.depth.is_none_or(|x| h < x))
                {
                    return bad(
                        "a counterbore is wider than the hole and shallower than it is deep",
                    );
                }
                if let Some((d, a)) = spec.countersink
                    && !(d > spec.diameter && a > 0.0 && a < 180.0)
                {
                    return bad(
                        "a countersink is wider than the hole, its angle between 0 and 180 degrees",
                    );
                }
                let shape = Shape::Hole { spec: spec.clone() };
                self.add_feature(id, sketch, shape, Operation::Cut, Some(body.as_str()))
            }
            Command::FeatureExtrude {
                id,
                sketch,
                distance,
                extent,
                draft,
                operation,
                body,
            } => {
                let draft = finite(*draft, "draft")?;
                if draft.abs() >= 90.0 {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`draft` must be less than 90 degrees either way",
                    ));
                }
                let shape = Shape::Extrude {
                    distance: finite(*distance, "distance")?,
                    extent: extent.clone(),
                    draft,
                };
                self.add_feature(id, sketch, shape, *operation, body.as_deref())
            }
            Command::FeatureRevolve {
                id,
                sketch,
                axis,
                angle,
                operation,
                body,
            } => {
                let (origin, direction) = match axis {
                    AxisSpec::Named(NamedAxis::X) => ([0.0, 0.0], [1.0, 0.0]),
                    AxisSpec::Named(NamedAxis::Y) => ([0.0, 0.0], [0.0, 1.0]),
                    AxisSpec::Line { origin, direction } => (*origin, *direction),
                };
                for (v, what) in [(origin, "axis origin"), (direction, "axis direction")] {
                    finite(v[0], what)?;
                    finite(v[1], what)?;
                }
                let shape = Shape::Revolve {
                    origin,
                    direction,
                    angle: finite(*angle, "angle")?,
                };
                self.add_feature(id, sketch, shape, *operation, body.as_deref())
            }
            Command::FeaturePattern {
                id,
                feature,
                count,
                layout,
            } => self.add_pattern(id, feature, *count, layout),
            Command::FeaturePatternAlong {
                id,
                feature,
                path,
                from,
                count,
                spacing,
            } => {
                self.fresh_id(id)?;
                let Some(original) = self
                    .state
                    .features
                    .iter()
                    .find(|f| &f.id == feature)
                    .cloned()
                else {
                    return Err(unknown(
                        feature,
                        "feature",
                        self.state.features.iter().map(|f| f.id.as_str()),
                    ));
                };
                if matches!(
                    original.shape,
                    Shape::Pattern { .. } | Shape::PatternAt { .. } | Shape::PatternAlong { .. }
                ) {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("\"{feature}\" is itself a pattern"),
                    ));
                }
                let Some(target) = original.body.clone() else {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("\"{feature}\" makes a new body, which a pattern cannot repeat"),
                    )
                    .with_hint("pattern a feature that joins, cuts or intersects a body"));
                };
                self.sketch_state(path)?;
                if let Some(s) = spacing
                    && finite(*s, "spacing")? <= 0.0
                {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "the pattern's `spacing` must be more than nothing",
                    ));
                }
                let made = Feature {
                    id: id.clone(),
                    sketch: original.sketch.clone(),
                    shape: Shape::PatternAlong {
                        source: feature.clone(),
                        path: path.clone(),
                        from: from.clone(),
                        count: *count,
                        spacing: *spacing,
                    },
                    operation: original.operation,
                    body: Some(target.clone()),
                };
                self.build(&made)?;
                self.state.features.push(made);
                let body = &self.state.bodies[&target];
                Ok(Outcome::BodyCreated {
                    body: target,
                    faces: body.face_ids().len(),
                    edges: body.edge_ids().len(),
                    vertices: body.vertex_ids().len(),
                })
            }
            Command::BodyPattern {
                id,
                body,
                count,
                layout,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::PatternBody {
                        motions: pattern_motions(*count, layout)?,
                    },
                    operation: Operation::Join,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[body];
                Ok(Outcome::BodyCreated {
                    body: body.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::FeaturePatternAt {
                id,
                feature,
                sketch,
                from,
            } => {
                self.fresh_id(id)?;
                let Some(original) = self
                    .state
                    .features
                    .iter()
                    .find(|f| &f.id == feature)
                    .cloned()
                else {
                    return Err(unknown(
                        feature,
                        "feature",
                        self.state.features.iter().map(|f| f.id.as_str()),
                    ));
                };
                if matches!(
                    original.shape,
                    Shape::Pattern { .. } | Shape::PatternAt { .. }
                ) {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("\"{feature}\" is itself a pattern"),
                    ));
                }
                let Some(target) = original.body.clone() else {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("\"{feature}\" makes a new body, which a pattern cannot repeat"),
                    )
                    .with_hint("pattern a feature that joins, cuts or intersects a body"));
                };
                self.sketch_state(sketch)?;
                let made = Feature {
                    id: id.clone(),
                    sketch: original.sketch.clone(),
                    shape: Shape::PatternAt {
                        source: feature.clone(),
                        points: sketch.clone(),
                        from: from.clone(),
                    },
                    operation: original.operation,
                    body: Some(target.clone()),
                };
                self.build(&made)?;
                self.state.features.push(made);
                let body = &self.state.bodies[&target];
                Ok(Outcome::BodyCreated {
                    body: target,
                    faces: body.face_ids().len(),
                    edges: body.edge_ids().len(),
                    vertices: body.vertex_ids().len(),
                })
            }
            Command::FeatureMirror {
                id,
                feature,
                origin,
                normal,
            } => self.add_mirror(id, feature, *origin, *normal),
            Command::FeatureShell {
                id,
                feature,
                thickness,
                open,
            } => {
                self.fresh_id(id)?;
                let original = self
                    .state
                    .features
                    .iter()
                    .find(|f| &f.id == feature)
                    .cloned()
                    .ok_or_else(|| {
                        unknown(
                            feature,
                            "feature",
                            self.state.features.iter().map(|f| f.id.as_str()),
                        )
                    })?;
                let shellable = matches!(
                    original.shape,
                    Shape::Extrude { .. } | Shape::Revolve { .. }
                );
                if !shellable || original.operation != Operation::New {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!(
                            "\"{feature}\" is not an extrusion or a revolution that makes a body"
                        ),
                    )
                    .with_hint("shell the extrusion or revolution that made the body"));
                }
                if matches!(original.shape, Shape::Extrude { .. })
                    && !matches!(open.as_str(), "end" | "start" | "none")
                {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`open` is end, start or none",
                    ));
                }
                let t = finite(*thickness, "thickness")?;
                if t <= self.tolerance.resolution() {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`thickness` must be positive",
                    ));
                }
                let f = Feature {
                    id: id.clone(),
                    sketch: original.sketch.clone(),
                    shape: Shape::Shell {
                        source: feature.clone(),
                        thickness: t,
                        open: open.clone(),
                    },
                    operation: Operation::Cut,
                    body: Some(feature.clone()),
                };
                self.build(&f)?;
                self.state.features.push(f);
                let b = &self.state.bodies[feature];
                Ok(Outcome::BodyCreated {
                    body: feature.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::FeatureSweep {
                id,
                sketch,
                path,
                operation,
                body,
            } => {
                self.sketch_state(path)?;
                let shape = Shape::Sweep { path: path.clone() };
                self.add_feature(id, sketch, shape, *operation, body.as_deref())
            }
            Command::FeatureLoft {
                id,
                sketch,
                to,
                through,
                guides,
                operation,
                body,
            } => {
                for s in through.iter().chain([to]).chain(guides) {
                    self.sketch_state(s)?;
                }
                let shape = Shape::Loft {
                    to: to.clone(),
                    through: through.clone(),
                    guides: guides.clone(),
                };
                self.add_feature(id, sketch, shape, *operation, body.as_deref())
            }
            Command::ImportStep { id, text, within } => {
                self.fresh_id(id)?;
                if let Some(w) = within
                    && !(w.is_finite() && *w >= 0.0)
                {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "the distance a file is healed within must be a length, not negative",
                    ));
                }
                let (read, healing) = mogambo_exchange::step_read::from_step_within(
                    text,
                    id,
                    &self.tolerance,
                    *within,
                )
                .map_err(|e| {
                    CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("the STEP file could not be read: {e}"),
                    )
                })?;
                let healed =
                    (healing.vertices + healing.edges > 0).then(|| crate::command::Healed {
                        vertices: healing.vertices,
                        edges: healing.edges,
                        furthest: healing.furthest,
                        moved: healing.moved.clone(),
                    });
                let bodies: Vec<(String, mogambo_topology::Body)> = if read.len() == 1 {
                    vec![(id.clone(), read.into_iter().next().expect("one body"))]
                } else {
                    read.into_iter()
                        .enumerate()
                        .map(|(k, b)| (format!("{id}.{}", k + 1), b))
                        .collect()
                };
                for (name, _) in &bodies {
                    if name != id && self.id_in_use(name) {
                        return Err(CommandError::new(
                            ErrorCode::DuplicateId,
                            format!("\"{name}\" is already in use"),
                        ));
                    }
                }
                let summary = bodies
                    .iter()
                    .map(|(n, b)| (n.clone(), b.face_ids().len()))
                    .collect();
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Import { bodies },
                    operation: Operation::New,
                    body: None,
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                Ok(Outcome::Imported {
                    bodies: summary,
                    healed,
                })
            }
            Command::FeatureBlend {
                id,
                body,
                edges,
                blend,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                if edges.is_empty() {
                    return Err(
                        CommandError::new(ErrorCode::InvalidValue, "`edges` is empty")
                            .with_hint("select at least one edge"),
                    );
                }
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Blend {
                        edges: edges.clone(),
                        blend: *blend,
                    },
                    operation: Operation::Join,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[body];
                Ok(Outcome::BodyCreated {
                    body: body.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::FaceDelete { id, face } => {
                self.fresh_id(id)?;
                let holder = self
                    .state
                    .bodies
                    .iter()
                    .find(|(_, b)| {
                        b.names().lookup(face).is_some_and(|r| {
                            b.face_ids()
                                .any(|f| b.names().matches(b.face(f).name(), r).is_some())
                        })
                    })
                    .map(|(name, _)| name.clone())
                    .ok_or_else(|| {
                        CommandError::new(
                            ErrorCode::UnknownEntity,
                            format!("no face is called {face}"),
                        )
                    })?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Remove { face: face.clone() },
                    operation: Operation::Join,
                    body: Some(holder.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[&holder];
                Ok(Outcome::BodyCreated {
                    body: holder,
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::FacePush { id, face, distance } => {
                self.fresh_id(id)?;
                let holder = self
                    .state
                    .bodies
                    .iter()
                    .find(|(_, b)| {
                        b.names().lookup(face).is_some_and(|r| {
                            b.face_ids()
                                .any(|f| b.names().matches(b.face(f).name(), r).is_some())
                        })
                    })
                    .map(|(name, _)| name.clone())
                    .ok_or_else(|| {
                        CommandError::new(
                            ErrorCode::UnknownEntity,
                            format!("no face is called {face}"),
                        )
                    })?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Push {
                        face: face.clone(),
                        distance: finite(*distance, "distance")?,
                    },
                    operation: Operation::Join,
                    body: Some(holder.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[&holder];
                Ok(Outcome::BodyCreated {
                    body: holder,
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::BodyShell {
                id,
                body,
                thickness,
                open,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Hollow {
                        thickness: finite(*thickness, "thickness")?,
                        open: open.clone(),
                    },
                    operation: Operation::Cut,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[body];
                Ok(Outcome::BodyCreated {
                    body: body.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::BodySplit {
                id,
                body,
                origin,
                normal,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                let o = Point3::from_array(*origin);
                let n = Vec3::from_array(*normal)
                    .normalized()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| {
                        CommandError::new(
                            ErrorCode::InvalidValue,
                            "the split's `normal` has no length",
                        )
                    })?;
                if !o.is_finite() {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "the split's `origin` is not finite",
                    ));
                }
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Split {
                        origin: o,
                        normal: n,
                    },
                    operation: Operation::Cut,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[id];
                Ok(Outcome::BodyCreated {
                    body: id.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::BodyCopy { id, body } => {
                self.fresh_id(id)?;
                self.body(body)?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Copy {
                        source: body.clone(),
                    },
                    operation: Operation::New,
                    body: None,
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[id];
                Ok(Outcome::BodyCreated {
                    body: id.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::BodyMove {
                id,
                body,
                transform,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Move {
                        motion: crate::engine::build_transform(transform)?,
                    },
                    operation: Operation::Join,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[body];
                Ok(Outcome::BodyCreated {
                    body: body.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::BodyCombine {
                id,
                body,
                with,
                operation,
                keep,
            } => {
                self.fresh_id(id)?;
                self.body(body)?;
                self.body(with)?;
                if body == with {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "a body cannot be combined with itself",
                    ));
                }
                if *operation == Operation::New {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`operation` is join, cut or intersect",
                    ));
                }
                let feature = Feature {
                    id: id.clone(),
                    sketch: String::new(),
                    shape: Shape::Combine {
                        with: with.clone(),
                        keep: *keep,
                    },
                    operation: *operation,
                    body: Some(body.clone()),
                };
                self.build(&feature)?;
                self.state.features.push(feature);
                let b = &self.state.bodies[body];
                Ok(Outcome::BodyCreated {
                    body: body.clone(),
                    faces: b.face_ids().len(),
                    edges: b.edge_ids().len(),
                    vertices: b.vertex_ids().len(),
                })
            }
            Command::MeasureInterference { a, b } => {
                let get = |id: &String| {
                    self.state.bodies.get(id).ok_or_else(|| {
                        unknown(id, "body", self.state.bodies.keys().map(String::as_str))
                    })
                };
                let (first, second) = (get(a)?, get(b)?);
                let failed = |why: String| {
                    CommandError::new(
                        ErrorCode::NotMeasurable,
                        format!("the overlap of \"{a}\" and \"{b}\" could not be found: {why}"),
                    )
                };
                let common = mogambo_modeling::boolean(
                    first,
                    second,
                    mogambo_modeling::BooleanOp::Intersect,
                )
                .map_err(|e| failed(e.to_string()))?;
                let volume = match common {
                    None => 0.0,
                    Some(c) => {
                        mass_properties(&c)
                            .map_err(|e| failed(e.to_string()))?
                            .volume
                    }
                };
                Ok(Outcome::Interference { volume })
            }
            Command::MeasureMass { body } => {
                let b = self.state.bodies.get(body).ok_or_else(|| {
                    unknown(body, "body", self.state.bodies.keys().map(String::as_str))
                })?;
                let m = mass_properties(b).map_err(|e| {
                    let error = CommandError::new(ErrorCode::NotMeasurable, e.to_string());
                    match e {
                        MassError::NotSolid => error,
                        MassError::OpenParameterLoop(_) => error.with_hint(
                            "this is a limitation of the engine, not a fault in the input",
                        ),
                    }
                })?;
                Ok(Outcome::Mass {
                    volume: m.volume,
                    area: m.area,
                    volume_error: m.volume_error,
                    area_error: m.area_error,
                    centroid: m.centroid.to_array(),
                    inertia: m.inertia,
                })
            }
            Command::ExportStl {
                bodies,
                file,
                chord,
            } => self.export_mesh(bodies, file, *chord, MeshFormat::Stl),
            Command::ExportPicture { bodies, file, size } => {
                let [w, h] = size.unwrap_or([640.0, 480.0]);
                let whole = |v: f64| v.fract() == 0.0 && (16.0..=2048.0).contains(&v);
                if !(whole(w) && whole(h)) {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`size` is a width and height in whole pixels, from 16 to 2048",
                    ));
                }
                self.export_mesh(
                    bodies,
                    file,
                    None,
                    MeshFormat::Picture(w as usize, h as usize),
                )
            }
            Command::Export3mf {
                bodies,
                file,
                chord,
            } => self.export_mesh(bodies, file, *chord, MeshFormat::ThreeMf),
            Command::ExportStep { bodies, file } => self.export_step(bodies, file),
            Command::ExportView {
                bodies,
                file,
                chord,
            } => self.export_mesh(bodies, file, *chord, MeshFormat::View),
            _ => unreachable!("not a modelling command"),
        }
    }

    fn export_mesh(
        &mut self,
        bodies: &[String],
        file: &str,
        chord: Option<f64>,
        format: MeshFormat,
    ) -> Result<Outcome, CommandError> {
        validate_file_name(
            file,
            match format {
                MeshFormat::Picture(..) => ".png",
                MeshFormat::Stl => ".stl",
                MeshFormat::ThreeMf => ".3mf",
                MeshFormat::View => ".mview",
            },
        )?;
        if bodies.is_empty() {
            return Err(
                CommandError::new(ErrorCode::InvalidValue, "`bodies` is empty")
                    .with_hint("name at least one body to export"),
            );
        }
        let mut options = MeshOptions::for_tolerance(&self.tolerance);
        if let Some(chord) = chord {
            let chord = finite(chord, "chord")?;
            if chord <= self.tolerance.resolution() {
                return Err(CommandError::new(
                    ErrorCode::InvalidValue,
                    format!("`chord` {chord} is not larger than the resolution"),
                ));
            }
            options.chord = chord;
        }
        let mut meshes = Vec::with_capacity(bodies.len());
        for id in bodies {
            let body =
                self.state.bodies.get(id).ok_or_else(|| {
                    unknown(id, "body", self.state.bodies.keys().map(String::as_str))
                })?;
            let parts = tessellate_parts(body, &options).map_err(|e| {
                CommandError::new(ErrorCode::ExportFailed, format!("body \"{id}\": {e}"))
                    .with_involved(vec![id.clone()])
            })?;
            meshes.push(parts);
        }
        let mm = self.tolerance.unit().millimetres();
        let bytes = match format {
            MeshFormat::Picture(w, h) => {
                let plain: Vec<&mogambo_modeling::Mesh> = meshes.iter().map(|p| &p.mesh).collect();
                mogambo_exchange::picture::to_png(&plain, w, h)
            }
            MeshFormat::Stl => {
                let plain: Vec<mogambo_modeling::Mesh> =
                    meshes.iter().map(|p| p.mesh.clone()).collect();
                stl::to_binary(&plain, mm)
            }
            MeshFormat::ThreeMf => {
                let named: Vec<(&str, &mogambo_modeling::Mesh)> = bodies
                    .iter()
                    .map(String::as_str)
                    .zip(meshes.iter().map(|p| &p.mesh))
                    .collect();
                threemf::to_3mf(&named, mm)
            }
            MeshFormat::View => {
                let mut list = Vec::with_capacity(bodies.len());
                for (id, parts) in bodies.iter().zip(&meshes) {
                    list.push((id.as_str(), self.body(id)?, parts));
                }
                view::to_view(&list, mm)
            }
        };
        let outcome = Outcome::Exported {
            file: file.to_owned(),
            triangles: Some(meshes.iter().map(|m| m.mesh.triangles.len()).sum()),
            bytes: bytes.len(),
            checksum: checksum(&bytes),
        };
        self.state.files.insert(file.to_owned(), bytes);
        Ok(outcome)
    }

    fn export_step(&mut self, bodies: &[String], file: &str) -> Result<Outcome, CommandError> {
        validate_file_name(file, ".step")?;
        if bodies.is_empty() {
            return Err(
                CommandError::new(ErrorCode::InvalidValue, "`bodies` is empty")
                    .with_hint("name at least one body to export"),
            );
        }
        let mut list = Vec::with_capacity(bodies.len());
        for id in bodies {
            list.push((id.as_str(), self.body(id)?));
        }
        let product = file.strip_suffix(".step").unwrap_or(file);
        let bytes = step::to_step(product, &list, self.tolerance.unit().millimetres())
            .map_err(|e| CommandError::new(ErrorCode::ExportFailed, e.to_string()))?;
        let outcome = Outcome::Exported {
            file: file.to_owned(),
            triangles: None,
            bytes: bytes.len(),
            checksum: checksum(&bytes),
        };
        self.state.files.insert(file.to_owned(), bytes);
        Ok(outcome)
    }

    fn body(&self, id: &str) -> Result<&mogambo_topology::Body, CommandError> {
        self.state
            .bodies
            .get(id)
            .ok_or_else(|| unknown(id, "body", self.state.bodies.keys().map(String::as_str)))
    }

    /// A PNG picture of every body there is, or `None` if there are none
    /// or one cannot be meshed. Nothing in the document changes.
    pub fn picture(&self, width: usize, height: usize) -> Option<Vec<u8>> {
        if self.state.bodies.is_empty() {
            return None;
        }
        let options = MeshOptions::for_tolerance(&self.tolerance);
        let mut meshes = Vec::with_capacity(self.state.bodies.len());
        for body in self.state.bodies.values() {
            meshes.push(tessellate_parts(body, &options).ok()?.mesh);
        }
        let all: Vec<&mogambo_modeling::Mesh> = meshes.iter().collect();
        Some(mogambo_exchange::picture::to_png(&all, width, height))
    }

    /// The face a name refers to: the face of that name, or, once later
    /// features have split or reshaped it, the first piece that still
    /// answers to it (record 0007).
    fn face_referred(
        &self,
        name: &str,
    ) -> Option<(&mogambo_topology::Body, mogambo_topology::FaceId)> {
        let bodies = || self.state.bodies.values();
        bodies()
            .find_map(|b| b.face_named(name).map(|f| (b, f)))
            .or_else(|| {
                bodies().find_map(|b| {
                    let names = b.names();
                    let wanted = names.lookup(name)?;
                    b.face_ids()
                        .find(|&f| names.matches(b.face(f).name(), wanted).is_some())
                        .map(|f| (b, f))
                })
            })
    }

    /// The name of the face of `body` that the point `at` lies on. The
    /// point is caught by any face it lies within a hundredth of a
    /// millimetre of, measured exactly to the face's own surface and
    /// inside its own edges, and the nearest of those is the face. Two
    /// faces equally near, as on the edge between them, are an error; a
    /// face's own seam is no edge.
    pub fn face_at(&self, body: &str, at: [f64; 3]) -> Result<String, CommandError> {
        use mogambo_modeling::OnFace;
        let solid = self.body(body)?;
        let p = crate::engine::finite_point(Point3::from_array(at), "at")?;
        let catch = 0.01 / self.tolerance.unit().millimetres();
        let same = 10.0 * self.tolerance.resolution();
        let name = |f| solid.names().text(solid.face(f).name()).to_owned();
        // Each face the point lands on, inside or on an edge, with how far
        // the point was from it; and the faces that could not be tried.
        let mut landed: Vec<(f64, String)> = Vec::new();
        let mut untried: Vec<String> = Vec::new();
        for face in solid.face_ids() {
            match mogambo_modeling::point_on_face(solid, face, p) {
                Ok((off, OnFace::Inside | OnFace::Edge)) => landed.push((off, name(face))),
                Ok((_, OnFace::Outside)) => {}
                Err(_) => untried.push(name(face)),
            }
        }
        landed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let place = format!("({}, {}, {})", at[0], at[1], at[2]);
        match landed.first() {
            Some((nearest, _)) if *nearest <= catch => {
                let tied: Vec<String> = landed
                    .iter()
                    .take_while(|(off, _)| off - nearest <= same)
                    .map(|(_, n)| n.clone())
                    .collect();
                match &tied[..] {
                    [one] => Ok(one.clone()),
                    several => Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!(
                            "{place} is where {} meet; give a point inside one face",
                            several.join(" and ")
                        ),
                    )
                    .with_involved(several.to_vec())),
                }
            }
            found => {
                let mut why = match found {
                    Some((d, n)) => format!(
                        "no face of \"{body}\" is at {place}; the nearest under it, {n}, is {d} away"
                    ),
                    None => format!("no face of \"{body}\" is at {place}"),
                };
                // Said only now: a face that could not be tried may be
                // the one meant.
                if !untried.is_empty() {
                    why.push_str(&format!(
                        "; {} could not be tried, its outline being of a kind not drawn yet",
                        untried.join(" and ")
                    ));
                }
                Err(CommandError::new(ErrorCode::UnknownEntity, why))
            }
        }
    }

    /// The name of the face of `body` of a kind, and of a size if one is
    /// given, that is nearest the point `at`, which need not lie on it. The
    /// kinds are `flat`, `cylinder`, `cone`, `ball`, `ring` and `freeform`;
    /// the size is a cylinder's or a ball's radius, or a ring's own, held
    /// to a hundredth of a millimetre. How near a face is, is measured
    /// exactly: to its surface where the point drops inside its edges, and
    /// else to the nearest of its edges. Two as near as each other are an
    /// error.
    pub fn face_near(
        &self,
        body: &str,
        at: [f64; 3],
        kind: &str,
        size: Option<f64>,
    ) -> Result<String, CommandError> {
        use mogambo_geometry::Surface;
        use mogambo_modeling::OnFace;
        const KINDS: [&str; 6] = ["flat", "cylinder", "cone", "ball", "ring", "freeform"];
        if !KINDS.contains(&kind) {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!(
                    "`{kind}` is not a kind of face; the kinds are {}",
                    KINDS.join(", ")
                ),
            ));
        }
        let solid = self.body(body)?;
        let p = crate::engine::finite_point(Point3::from_array(at), "at")?;
        let close = 0.01 / self.tolerance.unit().millimetres();
        let same = 10.0 * self.tolerance.resolution();
        let name = |f| solid.names().text(solid.face(f).name()).to_owned();
        // A face's kind, and its size where its kind has one.
        let kind_of = |f| match solid.surface(solid.face(f).surface()) {
            Surface::Plane(_) => ("flat", None),
            Surface::Cylinder(c) => ("cylinder", Some(c.radius())),
            Surface::Cone(_) => ("cone", None),
            Surface::Sphere(s) => ("ball", Some(s.radius())),
            Surface::Torus(t) => ("ring", Some(t.major_radius())),
            Surface::Nurbs(_) => ("freeform", None),
        };
        if size.is_some() && !matches!(kind, "cylinder" | "ball" | "ring") {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!(
                    "a {kind} face has no size to go by; a cylinder, a ball and a ring have a radius"
                ),
            ));
        }
        let mut found: Vec<(f64, String)> = Vec::new();
        let mut of_kind = 0;
        for face in solid.face_ids() {
            let (its, radius) = kind_of(face);
            if its != kind {
                continue;
            }
            of_kind += 1;
            if let (Some(wanted), Some(radius)) = (size, radius)
                && (wanted - radius).abs() > close
            {
                continue;
            }
            // To its edges: each is nearest at the foot of the point on
            // its curve, where that is within the edge, or at an end.
            let mut away = f64::INFINITY;
            for &l in solid.face(face).loops() {
                for &c in solid.loop_(l).coedges() {
                    let edge = solid.edge(solid.coedge(c).edge());
                    let curve = solid.curve(edge.curve());
                    let [t0, t1] = edge.interval();
                    let mut t = curve.closest_parameter(p);
                    if let Some(period) = curve.period() {
                        while t < t0 {
                            t += period;
                        }
                        while t > t1 {
                            t -= period;
                        }
                    }
                    for t in [t0, t1, t] {
                        if t >= t0 && t <= t1 {
                            away = away.min(curve.point(t).distance(p));
                        }
                    }
                }
            }
            if let Ok((off, OnFace::Inside | OnFace::Edge)) =
                mogambo_modeling::point_on_face(solid, face, p)
            {
                away = away.min(off);
            }
            if away.is_finite() {
                found.push((away, name(face)));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let place = format!("({}, {}, {})", at[0], at[1], at[2]);
        let Some((nearest, _)) = found.first() else {
            let why = match size {
                Some(size) if of_kind > 0 => format!(
                    "\"{body}\" has {of_kind} {kind} face{} but none of radius {size}",
                    if of_kind == 1 { "" } else { "s" }
                ),
                _ => format!("\"{body}\" has no {kind} face"),
            };
            return Err(CommandError::new(ErrorCode::UnknownEntity, why));
        };
        let tied: Vec<String> = found
            .iter()
            .take_while(|(away, _)| away - nearest <= same)
            .map(|(_, n)| n.clone())
            .collect();
        match &tied[..] {
            [one] => Ok(one.clone()),
            several => Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!(
                    "{} are as near {place} as each other; give a point nearer the one meant",
                    several.join(" and ")
                ),
            )
            .with_involved(several.to_vec())),
        }
    }

    /// Checks that a plane can be resolved now, without making anything.
    pub fn check_plane(&self, spec: &PlaneSpec) -> Result<(), CommandError> {
        self.plane(spec).map(|_| ())
    }

    fn plane(&self, spec: &PlaneSpec) -> Result<Frame3, CommandError> {
        let frame = match spec {
            PlaneSpec::Offset { base, distance } => {
                let b = self.plane(base)?;
                let d = finite(*distance, "distance")?;
                Frame3::new(b.origin() + b.z() * d, b.z(), b.x()).expect("a frame's own axes")
            }
            PlaneSpec::Face(name) => {
                let (body, f) = self.face_referred(name).ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::UnknownEntity,
                        format!("no face is called {name}"),
                    )
                })?;
                let face = body.face(f);
                let mogambo_geometry::Surface::Plane(p) = body.surface(face.surface()) else {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        format!("{name} is not flat, so it cannot hold a sketch"),
                    ));
                };
                let frame = p.frame();
                // Facing out of the body, whichever way its surface faces.
                if face.sense() == mogambo_topology::Sense::Same {
                    *frame
                } else {
                    Frame3::new(frame.origin(), -frame.z(), frame.x()).expect("a frame's own axes")
                }
            }
            PlaneSpec::Named(NamedPlane::Xy) => Frame3::WORLD,
            PlaneSpec::Named(NamedPlane::Yz) => Frame3::new(Point3::ORIGIN, Vec3::X, Vec3::Y)
                .expect("coordinate axes are perpendicular"),
            PlaneSpec::Named(NamedPlane::Zx) => Frame3::new(Point3::ORIGIN, Vec3::Y, Vec3::Z)
                .expect("coordinate axes are perpendicular"),
            PlaneSpec::Frame {
                origin,
                normal,
                x_axis,
            } => {
                let origin = self.placeable(Point3::from_array(*origin), "origin")?;
                let (normal, x_axis) = (Vec3::from_array(*normal), Vec3::from_array(*x_axis));
                if !(normal.is_finite() && x_axis.is_finite()) {
                    return Err(CommandError::new(
                        ErrorCode::InvalidValue,
                        "`normal` and `x_axis` must be finite",
                    ));
                }
                Frame3::new(origin, normal, x_axis).ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::InvalidValue,
                        "the plane's `normal` and `x_axis` do not define a frame",
                    )
                    .with_hint("both must be non-zero and must not be parallel")
                })?
            }
        };
        Ok(frame)
    }

    fn sketch_state(&self, id: &str) -> Result<&SketchState, CommandError> {
        self.state
            .sketches
            .get(id)
            .ok_or_else(|| unknown(id, "sketch", self.state.sketches.keys().map(String::as_str)))
    }

    fn sketch_mut(&mut self, id: &str) -> Result<&mut Sketch, CommandError> {
        self.sketch_state(id)?;
        Ok(&mut self
            .state
            .sketches
            .get_mut(id)
            .expect("checked above")
            .sketch)
    }

    /// Solves a sketch and rebuilds the features from the first one that
    /// uses it onwards, since each may change the bodies later ones use.
    fn solve_and_rebuild(&mut self, sketch: &str) -> Result<Outcome, CommandError> {
        let report = self.sketch_mut(sketch)?.solve().map_err(solve_error)?;
        let mut rebuilt = Vec::new();
        if let Some(first) = self
            .state
            .features
            .iter()
            .position(|f| f.uses_sketch(sketch))
        {
            let features = self.state.features.clone();
            self.state.bodies.clear();
            for (k, f) in features.iter().enumerate() {
                self.build(f)?;
                if k >= first {
                    rebuilt.push(f.id().to_owned());
                }
            }
        }
        Ok(Outcome::SketchSolved {
            sketch: sketch.to_owned(),
            degrees_of_freedom: report.degrees_of_freedom,
            under_defined: report
                .entities
                .into_iter()
                .filter(|e| e.free > 0)
                .map(|e| FreeEntity {
                    id: e.id,
                    free: e.free,
                })
                .collect(),
            redundant: report.redundant,
            rebuilt,
        })
    }

    /// Records a feature, builds it and reports the body it made or
    /// changed.
    fn add_feature(
        &mut self,
        id: &str,
        sketch: &str,
        shape: Shape,
        operation: Operation,
        body: Option<&str>,
    ) -> Result<Outcome, CommandError> {
        self.fresh_id(id)?;
        self.sketch_state(sketch)?;
        let target = match (operation, body) {
            (Operation::New, None) => id.to_owned(),
            (Operation::New, Some(_)) => {
                return Err(CommandError::new(
                    ErrorCode::InvalidValue,
                    "`body` is only used with a join, cut or intersect",
                )
                .with_hint("remove `body`, or set `operation`"));
            }
            (_, None) => {
                return Err(CommandError::new(
                    ErrorCode::InvalidValue,
                    "a join, cut or intersect needs the `body` it acts on",
                )
                .with_hint("add `body` with the identifier of an existing body"));
            }
            (_, Some(b)) => {
                self.body(b)?;
                b.to_owned()
            }
        };
        let feature = Feature {
            id: id.to_owned(),
            sketch: sketch.to_owned(),
            shape,
            operation,
            body: body.map(str::to_owned),
        };
        self.build(&feature)?;
        self.state.features.push(feature);
        let body = &self.state.bodies[&target];
        Ok(Outcome::BodyCreated {
            body: target,
            faces: body.face_ids().len(),
            edges: body.edge_ids().len(),
            vertices: body.vertex_ids().len(),
        })
    }

    /// Adds a pattern of the earlier feature `source`.
    fn add_pattern(
        &mut self,
        id: &str,
        source: &str,
        count: u32,
        layout: &PatternLayout,
    ) -> Result<Outcome, CommandError> {
        self.fresh_id(id)?;
        let Some(original) = self.state.features.iter().find(|f| f.id == source).cloned() else {
            return Err(unknown(
                source,
                "feature",
                self.state.features.iter().map(|f| f.id.as_str()),
            ));
        };
        if matches!(original.shape, Shape::Pattern { .. }) {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!("\"{source}\" is itself a pattern"),
            )
            .with_hint("pattern the feature it repeats, with a larger count"));
        }
        let Some(target) = original.body.clone() else {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!("\"{source}\" makes a new body, which a pattern cannot repeat"),
            )
            .with_hint("pattern a feature that joins, cuts or intersects a body"));
        };
        let motions = pattern_motions(count, layout)?;
        let feature = Feature {
            id: id.to_owned(),
            sketch: original.sketch.clone(),
            shape: Shape::Pattern {
                source: source.to_owned(),
                motions,
            },
            operation: original.operation,
            body: Some(target.clone()),
        };
        self.build(&feature)?;
        self.state.features.push(feature);
        let body = &self.state.bodies[&target];
        Ok(Outcome::BodyCreated {
            body: target,
            faces: body.face_ids().len(),
            edges: body.edge_ids().len(),
            vertices: body.vertex_ids().len(),
        })
    }

    /// The lines and arcs of sketch `path` as one chain in model space,
    /// starting from the end nearest `near`.
    fn path_segments(
        &self,
        path: &str,
        near: Point3,
    ) -> Result<Vec<mogambo_modeling::PathSegment>, CommandError> {
        use mogambo_modeling::PathSegment;
        use mogambo_sketch::Entity;
        let s = self.sketch_state(path)?;
        let bad = |why: &str| {
            CommandError::new(ErrorCode::FeatureFailed, format!("path \"{path}\": {why}"))
        };
        let at = |id: &str| -> Result<Point3, CommandError> {
            match s.sketch.entities().find(|(n, _)| *n == id) {
                Some((_, Entity::Point { x, y })) => Ok(s.plane.to_world(*x, *y, 0.0)),
                _ => Err(bad("a curve's end is not a point")),
            }
        };
        // Each curve with its end points.
        let mut curves: Vec<(&Entity, String, String)> = Vec::new();
        for (_, e) in s.sketch.entities() {
            match e {
                Entity::Line { start, end } | Entity::Arc { start, end, .. } => {
                    curves.push((e, start.clone(), end.clone()));
                }
                Entity::Circle { .. } => {
                    return Err(bad("a whole circle cannot be a path; use arcs"));
                }
                Entity::Ellipse { .. } => {
                    return Err(bad("an ellipse cannot be a path"));
                }
                Entity::Spline { .. } => {
                    return Err(bad("a spline cannot be a path yet"));
                }
                Entity::Point { .. } => {}
            }
        }
        if curves.is_empty() {
            return Err(bad("it has no lines or arcs"));
        }
        let mut count: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for (_, a, b) in &curves {
            *count.entry(a).or_default() += 1;
            *count.entry(b).or_default() += 1;
        }
        let ends: Vec<&str> = count
            .iter()
            .filter(|(_, n)| **n == 1)
            .map(|(p, _)| *p)
            .collect();
        if ends.len() != 2 || count.values().any(|&n| n > 2) {
            return Err(bad("its curves must form one open chain"));
        }
        let mut here = if at(ends[0])?.distance(near) <= at(ends[1])?.distance(near) {
            ends[0].to_owned()
        } else {
            ends[1].to_owned()
        };
        let mut used = vec![false; curves.len()];
        let mut out = Vec::with_capacity(curves.len());
        for _ in 0..curves.len() {
            let k = (0..curves.len())
                .find(|&k| !used[k] && (curves[k].1 == here || curves[k].2 == here))
                .ok_or_else(|| bad("its curves must form one open chain"))?;
            used[k] = true;
            let (e, a, b) = &curves[k];
            let forward = *a == here;
            let next = if forward { b.clone() } else { a.clone() };
            out.push(match e {
                Entity::Line { .. } => PathSegment::Line {
                    start: at(&here)?,
                    end: at(&next)?,
                },
                Entity::Arc { center, start, end } => {
                    let c = at(center)?;
                    let (u, v) = (at(start)? - c, at(end)? - c);
                    let n = s.plane.z();
                    let mut angle = mogambo_math::scalar::atan2(u.cross(v).dot(n), u.dot(v))
                        * 180.0
                        / mogambo_math::scalar::PI;
                    if angle <= 0.0 {
                        angle += 360.0;
                    }
                    PathSegment::Arc {
                        centre: c,
                        axis: if forward { n } else { -n },
                        start: at(&here)?,
                        angle,
                    }
                }
                _ => unreachable!("only lines and arcs are collected"),
            });
            here = next;
        }
        Ok(out)
    }

    /// Adds a mirror of the earlier feature `source`.
    fn add_mirror(
        &mut self,
        id: &str,
        source: &str,
        origin: [f64; 3],
        normal: [f64; 3],
    ) -> Result<Outcome, CommandError> {
        self.fresh_id(id)?;
        let Some(original) = self.state.features.iter().find(|f| f.id == source).cloned() else {
            return Err(unknown(
                source,
                "feature",
                self.state.features.iter().map(|f| f.id.as_str()),
            ));
        };
        if !matches!(
            original.shape,
            Shape::Extrude { .. } | Shape::Revolve { .. }
        ) {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!("\"{source}\" is not an extrusion or revolution"),
            )
            .with_hint("mirror a feature that sweeps a sketch"));
        }
        let Some(target) = original.body.clone() else {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                format!("\"{source}\" makes a new body, which a mirror cannot repeat"),
            )
            .with_hint("mirror a feature that joins, cuts or intersects a body"));
        };
        let o = Point3::from_array(origin);
        let n = Vec3::from_array(normal)
            .normalized()
            .filter(|n| n.is_finite())
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InvalidValue,
                    "the mirror's `normal` has no length",
                )
            })?;
        if !o.is_finite() {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                "the mirror's `origin` is not finite",
            ));
        }
        let feature = Feature {
            id: id.to_owned(),
            sketch: original.sketch.clone(),
            shape: Shape::Mirror {
                source: source.to_owned(),
                origin: o,
                normal: n,
            },
            operation: original.operation,
            body: Some(target.clone()),
        };
        self.build(&feature)?;
        self.state.features.push(feature);
        let body = &self.state.bodies[&target];
        Ok(Outcome::BodyCreated {
            body: target,
            faces: body.face_ids().len(),
            edges: body.edge_ids().len(),
            vertices: body.vertex_ids().len(),
        })
    }

    /// A sketch feature's tool reflected in a plane. The reflected profile
    /// lies on a right-handed frame whose X axis is the mirror image of the
    /// original's reversed, so sketch X coordinates change sign and arcs
    /// run the other way.
    fn mirrored_tool(
        &self,
        id: &str,
        sketch: &str,
        shape: &Shape,
        origin: Point3,
        normal: Vec3,
    ) -> Result<mogambo_topology::Body, CommandError> {
        let s = self.sketch_state(sketch)?;
        let reflect_v = |v: Vec3| v - normal * (2.0 * v.dot(normal));
        let reflect_p = |p: Point3| p - normal * (2.0 * (p - origin).dot(normal));
        let f = s.plane;
        let x = -reflect_v(f.x());
        let y = reflect_v(f.y());
        let frame = Frame3::new(reflect_p(f.origin()), x.cross(y), x).ok_or_else(|| {
            CommandError::new(
                ErrorCode::FeatureFailed,
                "the mirrored sketch plane is degenerate",
            )
        })?;
        let fail = |e: SketchError| {
            CommandError::new(ErrorCode::FeatureFailed, format!("mirroring \"{id}\": {e}"))
        };
        let mut mirrored = Sketch::new(self.tolerance);
        for (name, e) in s.sketch.entities() {
            if let mogambo_sketch::Entity::Point { x, y } = e {
                mirrored.add_point(name, -x, *y).map_err(fail)?;
            }
        }
        for (name, e) in s.sketch.entities() {
            match e {
                mogambo_sketch::Entity::Point { .. } => {}
                mogambo_sketch::Entity::Line { start, end } => {
                    mirrored.add_line(name, start, end).map_err(fail)?
                }
                mogambo_sketch::Entity::Circle { center, radius } => {
                    mirrored.add_circle(name, center, *radius).map_err(fail)?
                }
                mogambo_sketch::Entity::Arc { center, start, end } => {
                    mirrored.add_arc(name, center, end, start).map_err(fail)?
                }
                mogambo_sketch::Entity::Ellipse {
                    center,
                    major,
                    minor,
                    angle,
                } => mirrored
                    .add_ellipse(name, center, *major, *minor, 180.0 - angle)
                    .map_err(fail)?,
                mogambo_sketch::Entity::Spline {
                    through,
                    closed,
                    ends,
                } => {
                    let through: Vec<&str> = through.iter().map(String::as_str).collect();
                    // A direction turned over with the points.
                    let ends = ends.map(|a| a.map(|a| 180.0 - a));
                    mirrored
                        .add_spline_with_ends(name, &through, *closed, ends)
                        .map_err(fail)?
                }
            }
        }
        match shape {
            Shape::Extrude {
                distance,
                extent: crate::command::Extent::Blind,
                draft,
            } if *draft == 0.0 => {
                extrude(id, sketch, &mirrored, frame, *distance).map_err(|e| extrude_error(id, e))
            }
            Shape::Extrude { .. } => Err(CommandError::new(
                ErrorCode::FeatureFailed,
                format!(
                    "feature \"{id}\": mirrors of extrusions with an end condition or draft are not made yet"
                ),
            )),
            Shape::Revolve {
                origin: a,
                direction: d,
                angle,
            } => revolve(
                id,
                sketch,
                &mirrored,
                frame,
                [-a[0], a[1]],
                [-d[0], d[1]],
                -*angle,
            )
            .map_err(|e| revolve_error(id, e)),
            _ => unreachable!("checked when the mirror was made"),
        }
    }

    /// The solid a hole feature cuts: at each point of the sketch no curve
    /// uses, its section turned about the sketch's normal, going into the
    /// bodies: against the normal, as from a face, or along it when every
    /// body lies on that side of the sketch. Each hole's faces are named
    /// after its point.
    fn hole_tool(
        &self,
        id: &str,
        sketch: &str,
        sk: &mogambo_sketch::Sketch,
        plane: Frame3,
        spec: &crate::command::HoleSpec,
    ) -> Result<mogambo_topology::Body, CommandError> {
        use mogambo_sketch::Entity;
        let failed = |why: String| {
            CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
        };
        let mut used = std::collections::BTreeSet::new();
        for (_, e) in sk.entities() {
            match e {
                Entity::Line { start, end } => {
                    used.insert(start.clone());
                    used.insert(end.clone());
                }
                Entity::Arc { center, start, end } => {
                    used.extend([center.clone(), start.clone(), end.clone()]);
                }
                Entity::Circle { center, .. } | Entity::Ellipse { center, .. } => {
                    used.insert(center.clone());
                }
                Entity::Spline { through, .. } => used.extend(through.iter().cloned()),
                Entity::Point { .. } => {}
            }
        }
        let places: Vec<(String, f64, f64)> = sk
            .entities()
            .filter_map(|(name, e)| match e {
                Entity::Point { x, y } if !used.contains(name) => Some((name.to_owned(), *x, *y)),
                _ => None,
            })
            .collect();
        if places.is_empty() {
            return Err(failed(String::from(
                "its sketch has no point, apart from those curves use, to place a hole at",
            )));
        }
        // Which way the bodies lie, and how far through them it is.
        let through = |sign: f64| {
            self.extrude_extent(id, plane, sign, &crate::command::Extent::ThroughAll)
                .map(|(_, d)| d.abs())
        };
        let (along, through) = match (through(-1.0), through(1.0)) {
            (Ok(d), _) => (false, Ok(d)),
            (Err(_), Ok(d)) => (true, Ok(d)),
            (Err(e), Err(_)) => (false, Err(e)),
        };
        let depth = match spec.depth {
            Some(d) => d,
            None => through?,
        };
        // The section in (radius, height), height up the sketch's normal,
        // standing a little proud of the sketch plane.
        let r = 0.5 * spec.diameter;
        let proud = 1000.0 * self.tolerance.resolution();
        let mut section = vec![[0.0, proud]];
        match (spec.counterbore, spec.countersink) {
            (Some((d, h)), _) => {
                section.extend([[0.5 * d, proud], [0.5 * d, -h], [r, -h]]);
            }
            (None, Some((d, angle))) => {
                let (sin, cos) =
                    mogambo_math::scalar::sin_cos(mogambo_math::scalar::deg_to_rad(0.5 * angle));
                let tan = sin / cos;
                let top = 0.5 * d;
                let sink = (top - r) / tan;
                if sink >= depth {
                    return Err(failed(String::from(
                        "the countersink is deeper than the hole",
                    )));
                }
                section.extend([[top + proud * tan, proud], [r, -sink]]);
            }
            (None, None) => section.push([r, proud]),
        }
        section.extend([[r, -depth], [0.0, -depth]]);
        let mut tool: Option<mogambo_topology::Body> = None;
        for (point, x, y) in &places {
            let centre = plane.to_world(*x, *y, 0.0);
            // A plane through the hole's axis: radius along the sketch's y,
            // height along its normal, or against it to go in along it.
            let up = if along { -plane.y() } else { plane.y() };
            let frame = Frame3::new(centre, plane.x(), up).expect("the sketch's own axes");
            let mut profile = mogambo_sketch::Sketch::new(self.tolerance);
            let fail = |e: mogambo_sketch::SketchError| failed(e.to_string());
            for (k, p) in section.iter().enumerate() {
                profile
                    .add_point(&format!("q{k}"), p[0], p[1])
                    .map_err(fail)?;
            }
            let n = section.len();
            for k in 0..n {
                let name = match k {
                    0 => String::from("top"),
                    k if k + 2 == n => String::from("bottom"),
                    k if k + 1 == n => String::from("axis"),
                    k => format!("wall{k}"),
                };
                profile
                    .add_line(&name, &format!("q{k}"), &format!("q{}", (k + 1) % n))
                    .map_err(fail)?;
            }
            let source = format!("{sketch}.{point}");
            let one = revolve(id, &source, &profile, frame, [0.0, 0.0], [0.0, 1.0], 360.0)
                .map_err(|e| revolve_error(id, e))?;
            tool = Some(match tool {
                None => one,
                Some(t) => mogambo_modeling::boolean(&t, &one, mogambo_modeling::BooleanOp::Union)
                    .map_err(|e| failed(e.to_string()))?
                    .ok_or_else(|| failed(String::from("the holes vanished")))?,
            });
        }
        Ok(tool.expect("at least one place"))
    }

    /// Where an extrusion of the profile on `plane` starts and how far it
    /// goes, for its `extent`.
    fn extrude_extent(
        &self,
        id: &str,
        plane: Frame3,
        distance: f64,
        extent: &crate::command::Extent,
    ) -> Result<(Frame3, f64), CommandError> {
        use crate::command::Extent;
        let failed = |why: String| {
            CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
        };
        let z = plane.z();
        match extent {
            Extent::Blind => Ok((plane, distance)),
            Extent::MidPlane => {
                let start = plane.origin() - z * (0.5 * distance);
                let frame = Frame3::new(start, z, plane.x()).expect("the sketch plane's own axes");
                Ok((frame, distance))
            }
            Extent::ThroughAll => {
                // Past the farthest point of every body the way it points.
                let sign = if distance < 0.0 { -1.0 } else { 1.0 };
                let mut reach: f64 = 0.0;
                let mut size: f64 = 0.0;
                for body in self.state.bodies.values() {
                    let mut at = |p: mogambo_math::Point3| {
                        let v = p - plane.origin();
                        reach = reach.max(v.dot(z) * sign);
                        size = size.max(v.norm());
                    };
                    for v in body.vertex_ids() {
                        at(body.vertex(v).point());
                    }
                    for e in body.edge_ids() {
                        let edge = body.edge(e);
                        let curve = body.curve(edge.curve());
                        let [t0, t1] = edge.interval();
                        for k in 0..=16 {
                            at(curve.point(t0 + (t1 - t0) * f64::from(k) / 16.0));
                        }
                    }
                }
                if reach <= self.tolerance.resolution() {
                    return Err(failed(String::from(
                        "no body lies that way for it to go through",
                    )));
                }
                // Room to spare: a hundredth of the model's size beyond.
                Ok((
                    plane,
                    sign * (reach + 0.01 * size + 1000.0 * self.tolerance.resolution()),
                ))
            }
            Extent::UpTo(face) => {
                let found = self.face_referred(face);
                let (body, f) = found.ok_or_else(|| failed(format!("no face is called {face}")))?;
                let mogambo_geometry::Surface::Plane(target) = body.surface(body.face(f).surface())
                else {
                    return Err(failed(format!(
                        "{face} is not flat, so it cannot end an extrusion yet"
                    )));
                };
                if target.frame().z().cross(z).norm() > 1e-9 {
                    return Err(failed(format!("{face} is not parallel to the sketch")));
                }
                let length = (target.frame().origin() - plane.origin()).dot(z);
                if length.abs() <= self.tolerance.resolution() {
                    return Err(failed(format!("{face} lies on the sketch's plane")));
                }
                Ok((plane, length))
            }
        }
    }

    /// The solid a sketch-based feature sweeps, named as feature `id`.
    fn tool(
        &self,
        id: &str,
        sketch: &str,
        shape: &Shape,
    ) -> Result<mogambo_topology::Body, CommandError> {
        // What acts on a body as it stands has no tool to repeat. A
        // document can ask for one to be repeated, and is told so.
        let no_tool = || {
            CommandError::new(
                ErrorCode::Unsupported,
                format!(
                    "feature \"{id}\": what it repeats is not drawn from a sketch and cannot be repeated: a pattern, a push, a deletion, a round, a shell, a copy, a split, a move or an import"
                ),
            )
            .with_hint("repeat an extrusion, a revolution, a sweep, a loft, a hole or a mirror of one")
        };
        if !matches!(
            shape,
            Shape::Extrude { .. }
                | Shape::Hole { .. }
                | Shape::Revolve { .. }
                | Shape::Sweep { .. }
                | Shape::Loft { .. }
                | Shape::Mirror { .. }
        ) {
            return Err(no_tool());
        }
        let s = self.sketch_state(sketch)?;
        match shape {
            Shape::Extrude {
                distance,
                extent,
                draft,
            } => {
                let (frame, length) = self.extrude_extent(id, s.plane, *distance, extent)?;
                if *draft == 0.0 {
                    return extrude(id, sketch, &s.sketch, frame, length)
                        .map_err(|e| extrude_error(id, e));
                }
                // Drafted: a loft from the profile to the profile moved in
                // by the length times the draft's tangent, whose sides are
                // planes and cones, named as an extrusion's are.
                let (sin, cos) =
                    mogambo_math::scalar::sin_cos(mogambo_math::scalar::deg_to_rad(*draft));
                let inset = length.abs() * sin / cos;
                let far_profile =
                    mogambo_modeling::offset_sketch(&s.sketch, inset).map_err(|e| {
                        CommandError::new(
                            ErrorCode::FeatureFailed,
                            format!("feature \"{id}\": {e}"),
                        )
                    })?;
                let far = Frame3::new(frame.origin() + frame.z() * length, frame.z(), frame.x())
                    .expect("the sketch plane's own axes");
                mogambo_modeling::loft(id, (sketch, &s.sketch, frame), (sketch, &far_profile, far))
                    .map_err(|e| {
                        CommandError::new(
                            ErrorCode::FeatureFailed,
                            format!("feature \"{id}\": a drafted extrusion: {e}"),
                        )
                    })
            }
            Shape::Hole { spec } => self.hole_tool(id, sketch, &s.sketch, s.plane, spec),
            Shape::Revolve {
                origin,
                direction,
                angle,
            } => revolve(id, sketch, &s.sketch, s.plane, *origin, *direction, *angle)
                .map_err(|e| revolve_error(id, e)),
            Shape::Sweep { path } => {
                let segments = self.path_segments(path, s.plane.origin())?;
                mogambo_modeling::sweep(id, sketch, &s.sketch, s.plane, &segments).map_err(|e| {
                    CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
                })
            }
            Shape::Loft {
                to,
                through,
                guides,
            } => {
                let mut states = Vec::with_capacity(through.len() + 1);
                for name in through.iter().chain([to]) {
                    states.push((name, self.sketch_state(name)?));
                }
                let mut sections = vec![(sketch, &s.sketch, s.plane)];
                sections.extend(
                    states
                        .iter()
                        .map(|(name, t)| (name.as_str(), &t.sketch, t.plane)),
                );
                let mut paths = Vec::with_capacity(guides.len());
                for name in guides {
                    paths.push((name, self.sketch_state(name)?));
                }
                let paths: Vec<_> = paths
                    .iter()
                    .map(|(name, g)| (name.as_str(), &g.sketch, g.plane))
                    .collect();
                mogambo_modeling::loft_guided(id, &sections, &paths).map_err(|e| {
                    CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
                })
            }
            // A mirror's tool is the tool of what it reflects, reflected:
            // so a mirror can be repeated in a pattern as what it
            // reflects can.
            Shape::Mirror {
                source,
                origin,
                normal,
            } => {
                let original = self
                    .state
                    .features
                    .iter()
                    .find(|f| &f.id == source)
                    .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
                self.mirrored_tool(id, sketch, &original.shape, *origin, *normal)
            }
            Shape::Pattern { .. }
            | Shape::PatternAlong { .. }
            | Shape::PatternBody { .. }
            | Shape::PatternAt { .. }
            | Shape::Combine { .. }
            | Shape::Copy { .. }
            | Shape::Split { .. }
            | Shape::Hollow { .. }
            | Shape::Push { .. }
            | Shape::Remove { .. }
            | Shape::Move { .. }
            | Shape::Blend { .. }
            | Shape::Import { .. }
            | Shape::Shell { .. } => Err(no_tool()),
        }
    }

    /// Builds a feature's body from its current inputs.
    fn build(&mut self, feature: &Feature) -> Result<(), CommandError> {
        let Feature {
            id,
            sketch,
            shape,
            operation,
            body,
        } = feature;
        if let Shape::Import { bodies } = shape {
            for (name, b) in bodies {
                self.state.bodies.insert(name.clone(), b.clone());
            }
            return Ok(());
        }
        if let Shape::Remove { face } = shape {
            let target = body.as_deref().expect("a deletion acts on a body");
            // A face that later features cut in pieces answers to its
            // name as all of them, and all of them go: one at a time,
            // looked for again each time, since taking one away may take
            // others with it, as the two halves of a hole's wall go
            // together.
            let answering = |body: &mogambo_topology::Body| {
                let names = body.names();
                names
                    .lookup(face)
                    .map(|r| {
                        body.face_ids()
                            .filter(|&f| names.matches(body.face(f).name(), r).is_some())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            let mut current = self.body(target)?.clone();
            let pieces = answering(&current).len();
            if pieces == 0 {
                return Err(CommandError::new(
                    ErrorCode::UnknownEntity,
                    format!("feature \"{id}\": no face of body \"{target}\" is called {face}"),
                ));
            }
            for _ in 0..pieces {
                let Some(&one) = answering(&current).first() else {
                    break;
                };
                current = mogambo_modeling::remove_face(id, &current, one).map_err(|e| {
                    let (code, why) = match e {
                        mogambo_modeling::HollowError::Unsupported(what) => (
                            ErrorCode::Unsupported,
                            format!(
                                "{what}: what is deleted so far is a round hole or boss about one axis, a pocket by its floor or a boss by its top, a round along an edge, or what flat faces have left of a round hole or boss"
                            ),
                        ),
                        mogambo_modeling::HollowError::TooThick => (
                            ErrorCode::FeatureFailed,
                            String::from("nothing of the body would be left"),
                        ),
                        other => (ErrorCode::FeatureFailed, other.to_string()),
                    };
                    CommandError::new(code, format!("feature \"{id}\": {why}"))
                })?;
            }
            self.state.bodies.insert(target.to_owned(), current);
            return Ok(());
        }
        if let Shape::Push { face, distance } = shape {
            let target = body.as_deref().expect("a push acts on a body");
            // As a deletion: every piece of a face that was cut in pieces
            // is pushed, one at a time, each looked for again by the name
            // once the one before has moved and no longer answers to it.
            let answering = |body: &mogambo_topology::Body| {
                let names = body.names();
                names
                    .lookup(face)
                    .map(|r| {
                        body.face_ids()
                            .filter(|&f| names.matches(body.face(f).name(), r).is_some())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            let mut current = self.body(target)?.clone();
            let pieces = answering(&current).len();
            if pieces == 0 {
                return Err(CommandError::new(
                    ErrorCode::UnknownEntity,
                    format!("feature \"{id}\": no faces of body \"{target}\" answer to {face}"),
                ));
            }
            for _ in 0..pieces {
                let Some(&one) = answering(&current).first() else {
                    break;
                };
                current = mogambo_modeling::push_face(id, &current, one, *distance).map_err(|e| {
                    let code = match e {
                        mogambo_modeling::HollowError::Unsupported(_) => ErrorCode::Unsupported,
                        mogambo_modeling::HollowError::BadThickness(_) => ErrorCode::InvalidValue,
                        _ => ErrorCode::FeatureFailed,
                    };
                    let why = match e {
                        mogambo_modeling::HollowError::BadThickness(d) => {
                            format!("a face cannot be pushed by {d}")
                        }
                        mogambo_modeling::HollowError::Unsupported(what) => format!(
                            "{what}: what is pushed so far is a flat face, or the whole wall of a round hole or boss"
                        ),
                        mogambo_modeling::HollowError::TooThick => {
                            String::from("nothing of the body would be left")
                        }
                        other => other.to_string(),
                    };
                    CommandError::new(code, format!("feature \"{id}\": {why}"))
                })?;
            }
            self.state.bodies.insert(target.to_owned(), current);
            return Ok(());
        }
        if let Shape::Hollow { thickness, open } = shape {
            let target = body.as_deref().expect("a shell acts on a body");
            let current = self.body(target)?;
            let names = current.names();
            let mut faces = Vec::new();
            for wanted in open {
                let found: Vec<_> = names
                    .lookup(wanted)
                    .map(|r| {
                        current
                            .face_ids()
                            .filter(|&f| names.matches(current.face(f).name(), r).is_some())
                            .collect()
                    })
                    .unwrap_or_default();
                if found.is_empty() {
                    return Err(CommandError::new(
                        ErrorCode::UnknownEntity,
                        format!("feature \"{id}\": no face of \"{target}\" is called {wanted}"),
                    ));
                }
                faces.extend(found);
            }
            let hollowed =
                mogambo_modeling::hollow(id, current, *thickness, &faces).map_err(|e| {
                    let code = match e {
                        mogambo_modeling::HollowError::Unsupported(_) => ErrorCode::Unsupported,
                        mogambo_modeling::HollowError::BadThickness(_) => ErrorCode::InvalidValue,
                        _ => ErrorCode::FeatureFailed,
                    };
                    CommandError::new(code, format!("feature \"{id}\": {e}"))
                })?;
            self.state.bodies.insert(target.to_owned(), hollowed);
            return Ok(());
        }
        if let Shape::Split { origin, normal } = shape {
            let target = body.as_deref().expect("a split acts on a body");
            let failed = |why: String| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
            };
            let current = self.body(target)?;
            // How far the body reaches from the plane's point, every way.
            let mut size: f64 = 0.0;
            for v in current.vertex_ids() {
                size = size.max((current.vertex(v).point() - *origin).norm());
            }
            for e in current.edge_ids() {
                let edge = current.edge(e);
                let curve = current.curve(edge.curve());
                let [t0, t1] = edge.interval();
                for k in 0..=16 {
                    let p = curve.point(t0 + (t1 - t0) * f64::from(k) / 16.0);
                    size = size.max((p - *origin).norm());
                }
            }
            let frame = Frame3::new(*origin, *normal, Vec3::new(1.0, 0.0, 0.0))
                .or_else(|| Frame3::new(*origin, *normal, Vec3::new(0.0, 1.0, 0.0)))
                .ok_or_else(|| failed(String::from("the plane has no direction")))?;
            // A block on each side of the plane, bigger than the body: what
            // the body shares with each is one of the two parts.
            let h = 2.0 * size + 1000.0 * self.tolerance.resolution();
            let mut square = Sketch::new(self.tolerance);
            let fail = |e: SketchError| failed(e.to_string());
            let corners = [[-h, -h], [h, -h], [h, h], [-h, h]];
            for (k, c) in corners.iter().enumerate() {
                square
                    .add_point(&format!("p{k}"), c[0], c[1])
                    .map_err(fail)?;
            }
            for k in 0..4 {
                square
                    .add_line(
                        &format!("l{k}"),
                        &format!("p{k}"),
                        &format!("p{}", (k + 1) % 4),
                    )
                    .map_err(fail)?;
            }
            let rest_id = format!("{id}.rest");
            let ahead = mogambo_modeling::extrude(id, id, &square, frame, h)
                .map_err(|e| failed(e.to_string()))?;
            let behind = mogambo_modeling::extrude(&rest_id, &rest_id, &square, frame, -h)
                .map_err(|e| failed(e.to_string()))?;
            let part = |tool: &mogambo_topology::Body| {
                boolean(current, tool, BooleanOp::Intersect)
                    .map_err(|e| boolean_error(id, e))?
                    .ok_or_else(|| {
                        failed(format!("the plane does not pass through body \"{target}\""))
                    })
            };
            let (front, rest) = (part(&ahead)?, part(&behind)?);
            self.state.bodies.insert(id.clone(), front);
            self.state.bodies.insert(target.to_owned(), rest);
            return Ok(());
        }
        if let Shape::Copy { source } = shape {
            let copy = self.body(source)?.instance(id, &[1]).map_err(|e| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
            })?;
            self.state.bodies.insert(id.clone(), copy);
            return Ok(());
        }
        if let Shape::Move { motion } = shape {
            let target = body.as_deref().expect("a move acts on a body");
            let moved = self.body(target)?.moved(motion);
            self.state.bodies.insert(target.to_owned(), moved);
            return Ok(());
        }
        if let Shape::Combine { with, keep } = shape {
            let other = self.body(with)?.clone();
            self.combine(id, *operation, body.as_deref(), other)?;
            if !keep {
                self.state.bodies.remove(with);
            }
            return Ok(());
        }
        if let Shape::Blend { edges, blend } = shape {
            let target = body.as_deref().expect("a blend acts on a body");
            let current = self.body(target)?;
            let chosen = select_edges(current, edges)?;
            let spec = match blend {
                BlendSpec::Fillet(r) => Blend::Fillet(finite(*r, "radius")?),
                BlendSpec::Chamfer(d) => Blend::Chamfer(finite(*d, "distance")?),
            };
            let result = mogambo_modeling::blend(id, current, &chosen, spec).map_err(|e| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
            })?;
            self.state.bodies.insert(target.to_owned(), result);
            return Ok(());
        }
        if let Shape::Shell {
            source,
            thickness,
            open,
        } = shape
        {
            let original = self
                .state
                .features
                .iter()
                .find(|f| &f.id == source)
                .cloned()
                .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
            if let Shape::Revolve {
                origin,
                direction,
                angle,
            } = original.shape
                && (angle.abs() - 360.0).abs() > 1e-9
            {
                // Less than a whole turn: walls at the caps too, unless
                // `open` is the start or end cap, or a profile curve.
                let s = self.sketch_state(sketch)?;
                let (caps, curve) = match open.as_str() {
                    "start" => ((true, false), None),
                    "end" => ((false, true), None),
                    "none" => ((false, false), None),
                    other => ((false, false), Some(other)),
                };
                let tool = mogambo_modeling::revolved_shell_tool(
                    id, sketch, &s.sketch, s.plane, origin, direction, angle, *thickness, curve,
                    caps,
                )
                .map_err(|e| {
                    CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
                })?;
                return self.combine(id, Operation::Cut, body.as_deref(), tool);
            }
            if let Shape::Revolve {
                origin, direction, ..
            } = original.shape
            {
                // A whole revolution: the hollow is the profile moved in by
                // the thickness, turned the same way; `open` names the
                // profile curve whose face goes, or is none.
                let s = self.sketch_state(sketch)?;
                let open_curve = (open != "none").then_some(open.as_str());
                let inner = mogambo_modeling::shell_revolved_profile(
                    &s.sketch, origin, direction, *thickness, open_curve,
                )
                .map_err(|e| {
                    CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
                })?;
                let tool = revolve(id, sketch, &inner, s.plane, origin, direction, 360.0)
                    .map_err(|e| revolve_error(id, e))?;
                return self.combine(id, Operation::Cut, body.as_deref(), tool);
            }
            let Shape::Extrude {
                distance,
                ref extent,
                draft,
            } = original.shape
            else {
                unreachable!("checked when the shell was made");
            };
            if draft != 0.0 {
                return Err(CommandError::new(
                    ErrorCode::FeatureFailed,
                    format!("feature \"{id}\": shells of drafted extrusions are not made yet"),
                ));
            }
            let s = self.sketch_state(sketch)?;
            // The extrusion as it was made: where it starts, how far it goes.
            let (start, distance) = self.extrude_extent(id, s.plane, distance, extent)?;
            let inner = mogambo_modeling::offset_sketch(&s.sketch, *thickness).map_err(|e| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {e}"))
            })?;
            // Along the extrusion: from a wall in from the start, or past it
            // if open, to a wall short of the end, or past it if open.
            let t = *thickness;
            let from = if open == "start" { -t } else { t };
            let to = if open == "end" {
                distance.abs() + t
            } else {
                distance.abs() - t
            };
            if to <= from {
                return Err(CommandError::new(
                    ErrorCode::FeatureFailed,
                    format!("feature \"{id}\": the walls are thicker than the extrusion is long"),
                ));
            }
            let along = start.z() * distance.signum();
            let frame = Frame3::new(start.origin() + along * from, start.z(), start.x())
                .expect("the sketch plane's own axes");
            let tool = extrude(id, sketch, &inner, frame, (to - from) * distance.signum())
                .map_err(|e| extrude_error(id, e))?;
            return self.combine(id, Operation::Cut, body.as_deref(), tool);
        }
        if let Shape::Mirror {
            source,
            origin,
            normal,
        } = shape
        {
            let original = self
                .state
                .features
                .iter()
                .find(|f| &f.id == source)
                .cloned()
                .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
            let tool = self.mirrored_tool(id, sketch, &original.shape, *origin, *normal)?;
            return self.combine(id, *operation, body.as_deref(), tool);
        }
        if let Shape::PatternAlong {
            source,
            path,
            from,
            count,
            spacing,
        } = shape
        {
            use mogambo_modeling::PathSegment;
            let original = self
                .state
                .features
                .iter()
                .find(|f| &f.id == source)
                .cloned()
                .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
            let failed = |why: String| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
            };
            let s = self.sketch_state(path)?;
            let start = s
                .sketch
                .entities()
                .find_map(|(name, e)| match e {
                    mogambo_sketch::Entity::Point { x, y } if name == from => {
                        Some(s.plane.to_world(*x, *y, 0.0))
                    }
                    _ => None,
                })
                .ok_or_else(|| failed(format!("\"{from}\" is not a point of \"{path}\"")))?;
            let segments = self.path_segments(path, start)?;
            let length_of = |g: &PathSegment| match *g {
                PathSegment::Line { start, end } => (end - start).norm(),
                PathSegment::Arc {
                    centre,
                    start,
                    angle,
                    ..
                } => (start - centre).norm() * mogambo_math::scalar::deg_to_rad(angle.abs()),
            };
            let first = match segments.first() {
                Some(PathSegment::Line { start, .. } | PathSegment::Arc { start, .. }) => *start,
                None => return Err(failed(format!("\"{path}\" has no path"))),
            };
            if (first - start).norm() > self.tolerance.resolution() {
                return Err(failed(format!(
                    "\"{from}\" is not at an end of the path in \"{path}\""
                )));
            }
            let total: f64 = segments.iter().map(length_of).sum();
            let step = spacing.unwrap_or(total / f64::from(*count - 1));
            // Where the path is, a length `along` it from its start.
            let place = |along: f64| -> Point3 {
                let mut left = along;
                for (k, g) in segments.iter().enumerate() {
                    let l = length_of(g);
                    if left <= l || k + 1 == segments.len() {
                        let t = if l > 0.0 { (left / l).min(1.0) } else { 0.0 };
                        return match *g {
                            PathSegment::Line { start, end } => start + (end - start) * t,
                            PathSegment::Arc {
                                centre,
                                axis,
                                start,
                                angle,
                            } => Transform3::rotation(centre, axis, angle * t).apply_point(start),
                        };
                    }
                    left -= l;
                }
                first
            };
            for k in 1..*count {
                let along = step * f64::from(k);
                if along > total + self.tolerance.resolution() {
                    return Err(failed(format!(
                        "the path in \"{path}\" is {total} long, too short for {count} places {step} apart"
                    )));
                }
                let copy = format!("{id}.{k}");
                let tool = self
                    .tool(&copy, sketch, &original.shape)?
                    .moved(&Transform3::translation(place(along) - first));
                self.combine(id, *operation, body.as_deref(), tool)?;
            }
            return Ok(());
        }
        if let Shape::PatternBody { motions } = shape {
            let target = body.as_deref().expect("a pattern of a body acts on it");
            let original = self.body(target)?.clone();
            let failed = |why: String| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
            };
            let mut all = original.clone();
            for (k, motion) in motions.iter().enumerate() {
                // Place k is the original's; the copies count from 2.
                let copy = original
                    .instance(id, &[k as u32 + 2])
                    .map_err(|e| failed(e.to_string()))?
                    .moved(motion);
                all = boolean(&all, &copy, BooleanOp::Union)
                    .map_err(|e| boolean_error(id, e))?
                    .ok_or_else(|| failed(String::from("the copies vanished")))?;
            }
            self.state.bodies.insert(target.to_owned(), all);
            return Ok(());
        }
        if let Shape::PatternAt {
            source,
            points,
            from,
        } = shape
        {
            use mogambo_sketch::Entity;
            let original = self
                .state
                .features
                .iter()
                .find(|f| &f.id == source)
                .cloned()
                .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
            let failed = |why: String| {
                CommandError::new(ErrorCode::FeatureFailed, format!("feature \"{id}\": {why}"))
            };
            let s = self.sketch_state(points)?;
            let mut used = std::collections::BTreeSet::new();
            for (_, e) in s.sketch.entities() {
                match e {
                    Entity::Line { start, end } => {
                        used.extend([start.clone(), end.clone()]);
                    }
                    Entity::Arc { center, start, end } => {
                        used.extend([center.clone(), start.clone(), end.clone()]);
                    }
                    Entity::Circle { center, .. } | Entity::Ellipse { center, .. } => {
                        used.insert(center.clone());
                    }
                    Entity::Spline { through, .. } => used.extend(through.iter().cloned()),
                    Entity::Point { .. } => {}
                }
            }
            let places: Vec<(String, Point3)> = s
                .sketch
                .entities()
                .filter_map(|(name, e)| match e {
                    Entity::Point { x, y } if !used.contains(name) => {
                        Some((name.to_owned(), s.plane.to_world(*x, *y, 0.0)))
                    }
                    _ => None,
                })
                .collect();
            let start = places
                .iter()
                .find(|(name, _)| name == from)
                .map(|(_, p)| *p)
                .ok_or_else(|| {
                    failed(format!(
                        "\"{from}\" is not a point of \"{points}\" that stands free of its curves"
                    ))
                })?;
            let motions: Vec<Transform3> = places
                .iter()
                .filter(|(name, _)| name != from)
                .map(|(_, p)| Transform3::translation(*p - start))
                .collect();
            if motions.is_empty() {
                return Err(failed(format!(
                    "\"{points}\" has no point but \"{from}\" to put a copy at"
                )));
            }
            for (k, motion) in motions.iter().enumerate() {
                let copy = format!("{id}.{}", k + 1);
                let tool = self.tool(&copy, sketch, &original.shape)?.moved(motion);
                self.combine(id, *operation, body.as_deref(), tool)?;
            }
            return Ok(());
        }
        if let Shape::Pattern { source, motions } = shape {
            let original = self
                .state
                .features
                .iter()
                .find(|f| &f.id == source)
                .cloned()
                .ok_or_else(|| unknown(source, "feature", core::iter::empty()))?;
            for (k, motion) in motions.iter().enumerate() {
                let copy = format!("{id}.{}", k + 1);
                let tool = self.tool(&copy, sketch, &original.shape)?.moved(motion);
                self.combine(id, *operation, body.as_deref(), tool)?;
            }
            return Ok(());
        }
        let tool = self.tool(id, sketch, shape)?;
        if *operation == Operation::New {
            self.state.bodies.insert(id.clone(), tool);
            return Ok(());
        }
        self.combine(id, *operation, body.as_deref(), tool)
    }

    /// Joins, cuts or intersects `tool` with the body `target`, for
    /// feature `id`.
    fn combine(
        &mut self,
        id: &str,
        operation: Operation,
        body: Option<&str>,
        tool: mogambo_topology::Body,
    ) -> Result<(), CommandError> {
        let op = match operation {
            Operation::New => unreachable!("new bodies are not combined"),
            Operation::Join => BooleanOp::Union,
            Operation::Cut => BooleanOp::Subtract,
            Operation::Intersect => BooleanOp::Intersect,
        };
        let target = body.expect("checked when the feature was made");
        let result = boolean(self.body(target)?, &tool, op).map_err(|e| boolean_error(id, e))?;
        match result {
            Some(b) => {
                self.state.bodies.insert(target.to_owned(), b);
                Ok(())
            }
            None => Err(CommandError::new(
                ErrorCode::FeatureFailed,
                format!("feature \"{id}\" would leave nothing of body \"{target}\""),
            )
            .with_hint("a body cannot be empty; delete it instead, or change the feature")),
        }
    }
}

fn revolve_error(feature: &str, e: RevolveError) -> CommandError {
    let message = format!("feature \"{feature}\": {e}");
    match e {
        RevolveError::Profile(_) => CommandError::new(ErrorCode::InvalidProfile, message),
        RevolveError::BadAngle(_) | RevolveError::BadAxis => {
            CommandError::new(ErrorCode::InvalidValue, message)
                .with_hint("the angle is in degrees, more than 0 and at most 360")
        }
        RevolveError::CrossesAxis(c) => CommandError::new(ErrorCode::InvalidProfile, message)
            .with_hint("move the axis, or the profile, so that the profile lies on one side")
            .with_involved(vec![c]),
        RevolveError::Pole(c) => CommandError::new(ErrorCode::Unsupported, message)
            .with_hint("end the curve with a short segment square to the axis")
            .with_involved(vec![c]),
        RevolveError::SelfIntersecting(c) => {
            CommandError::new(ErrorCode::InvalidProfile, message).with_involved(vec![c])
        }
        _ => CommandError::new(ErrorCode::FeatureFailed, message),
    }
}

/// The edges of `body` that `queries` select, each once, in the body's
/// order. A query that selects nothing is an error: a reference never
/// silently comes to mean nothing (record 0007).
fn select_edges(
    body: &mogambo_topology::Body,
    queries: &[EdgeQuery],
) -> Result<Vec<mogambo_topology::EdgeId>, CommandError> {
    let names = body.names();
    let faces_of = |e: mogambo_topology::EdgeId| -> Vec<mogambo_topology::NameId> {
        body.edge(e)
            .coedges()
            .iter()
            .map(|&c| body.face(body.loop_(body.coedge(c).owner()).face()).name())
            .collect()
    };
    let refers = |entity: mogambo_topology::NameId, reference: &str| {
        names
            .lookup(reference)
            .is_some_and(|r| names.matches(entity, r).is_some())
    };
    let mut chosen = std::collections::BTreeSet::new();
    for q in queries {
        let mut any = false;
        for e in body.edge_ids() {
            let hit = match q {
                EdgeQuery::Between(a, b) => {
                    let f = faces_of(e);
                    f.len() == 2
                        && ((refers(f[0], a) && refers(f[1], b))
                            || (refers(f[0], b) && refers(f[1], a)))
                }
                EdgeQuery::Of(face) => faces_of(e).iter().any(|&f| refers(f, face)),
                EdgeQuery::Named(n) => refers(body.edge(e).name(), n),
            };
            if hit {
                any = true;
                chosen.insert(e);
            }
        }
        if !any {
            let what = match q {
                EdgeQuery::Between(a, b) => format!("no edge lies between {a} and {b}"),
                EdgeQuery::Of(f) => format!("no face matches {f}"),
                EdgeQuery::Named(n) => format!("no edge matches {n}"),
            };
            let mut faces: Vec<&str> = body
                .face_ids()
                .map(|f| names.text(body.face(f).name()))
                .collect();
            faces.truncate(12);
            return Err(CommandError::new(ErrorCode::UnknownEntity, what)
                .with_hint(format!("faces of the body include: {}", faces.join(", "))));
        }
    }
    Ok(chosen.into_iter().collect())
}

/// The motion of each copy of a pattern, the original excluded.
fn pattern_motions(count: u32, layout: &PatternLayout) -> Result<Vec<Transform3>, CommandError> {
    let bad = |what: &str| CommandError::new(ErrorCode::InvalidValue, what.to_owned());
    match layout {
        PatternLayout::Linear { direction, spacing } => {
            let d = Vec3::from_array(*direction)
                .normalized()
                .filter(|d| d.is_finite())
                .ok_or_else(|| bad("the pattern's `direction` has no length"))?;
            let spacing = finite(*spacing, "spacing")?;
            if spacing == 0.0 {
                return Err(bad("the pattern's `spacing` is zero"));
            }
            Ok((1..count)
                .map(|k| Transform3::translation(d * (spacing * f64::from(k))))
                .collect())
        }
        PatternLayout::Circular {
            origin,
            axis,
            angle,
        } => {
            let a = Vec3::from_array(*axis)
                .normalized()
                .filter(|a| a.is_finite())
                .ok_or_else(|| bad("the pattern's `axis` has no length"))?;
            let o = Point3::from_array(*origin);
            if !o.is_finite() {
                return Err(bad("the pattern's `origin` is not finite"));
            }
            let angle = finite(*angle, "angle")?;
            if angle == 0.0 || angle.abs() > 360.0 {
                return Err(bad(
                    "the pattern's `angle` is between 0 and 360 degrees, not 0",
                ));
            }
            // A full turn spaces the copies evenly; anything less puts the
            // last copy at the angle given.
            let step = if angle.abs() == 360.0 {
                angle / f64::from(count)
            } else {
                angle / f64::from(count - 1)
            };
            Ok((1..count)
                .map(|k| Transform3::rotation(o, a, step * f64::from(k)))
                .collect())
        }
    }
}

fn validate_file_name(file: &str, extension: &str) -> Result<(), CommandError> {
    let valid = file.len() <= 128
        && file.len() > extension.len()
        && file.ends_with(extension)
        && !file.starts_with('.')
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if valid {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorCode::InvalidValue,
            format!("\"{file}\" is not a valid file name"),
        )
        .with_hint(format!(
            "use a bare name ending in {extension}, of characters from A-Z, a-z, 0-9, '_', '-' and '.'; directories are chosen by the client"
        )))
    }
}

fn add_entity(s: &mut Sketch, e: &EntitySpec) -> Result<(), CommandError> {
    match e {
        EntitySpec::Point { id, at } => s.add_point(id, at[0], at[1]),
        EntitySpec::Line { id, from, to } => s.add_line(id, from, to),
        EntitySpec::Circle { id, center, radius } => s.add_circle(id, center, *radius),
        EntitySpec::Ellipse {
            id,
            center,
            major,
            minor,
            angle,
        } => s.add_ellipse(id, center, *major, *minor, *angle),
        EntitySpec::Spline {
            id,
            through,
            closed,
            start,
            end,
        } => {
            let through: Vec<&str> = through.iter().map(String::as_str).collect();
            s.add_spline_with_ends(id, &through, *closed, [*start, *end])
        }
        EntitySpec::Arc {
            id,
            center,
            from,
            to,
        } => s.add_arc(id, center, from, to),
    }
    .map_err(sketch_error)
}

fn add_constraint(s: &mut Sketch, spec: &ConstraintSpec) -> Result<(), CommandError> {
    let id = match &spec.id {
        Some(id) => id.clone(),
        None => (1..)
            .map(|n| format!("c-{n}"))
            .find(|c| s.constraint(c).is_none() && s.entity(c).is_none())
            .expect("an unused identifier exists"),
    };
    s.constrain(&id, constraint(&spec.kind))
        .map_err(sketch_error)
}

fn constraint(k: &ConstraintKind) -> Constraint {
    let s = String::clone;
    match k {
        ConstraintKind::Fixed { point, at } => Constraint::Fixed {
            point: s(point),
            at: *at,
        },
        ConstraintKind::Coincident { a, b } => Constraint::Coincident { a: s(a), b: s(b) },
        ConstraintKind::Horizontal { line } => Constraint::Horizontal { line: s(line) },
        ConstraintKind::Vertical { line } => Constraint::Vertical { line: s(line) },
        ConstraintKind::Parallel { a, b } => Constraint::Parallel { a: s(a), b: s(b) },
        ConstraintKind::Perpendicular { a, b } => Constraint::Perpendicular { a: s(a), b: s(b) },
        ConstraintKind::EqualLength { a, b } => Constraint::EqualLength { a: s(a), b: s(b) },
        ConstraintKind::EqualRadius { a, b } => Constraint::EqualRadius { a: s(a), b: s(b) },
        ConstraintKind::PointOnLine { point, line } => Constraint::PointOnLine {
            point: s(point),
            line: s(line),
        },
        ConstraintKind::PointOnCircle { point, curve } => Constraint::PointOnCircle {
            point: s(point),
            curve: s(curve),
        },
        ConstraintKind::Midpoint { point, line } => Constraint::Midpoint {
            point: s(point),
            line: s(line),
        },
        ConstraintKind::Symmetric { a, b, about } => Constraint::Symmetric {
            a: s(a),
            b: s(b),
            about: s(about),
        },
        ConstraintKind::Tangent { line, curve } => Constraint::Tangent {
            line: s(line),
            curve: s(curve),
        },
        ConstraintKind::Distance { a, b, value } => Constraint::Distance {
            a: s(a),
            b: s(b),
            value: *value,
        },
        ConstraintKind::PointLineDistance { point, line, value } => Constraint::PointLineDistance {
            point: s(point),
            line: s(line),
            value: *value,
        },
        ConstraintKind::Radius { curve, value } => Constraint::Radius {
            curve: s(curve),
            value: *value,
        },
        ConstraintKind::Diameter { curve, value } => Constraint::Diameter {
            curve: s(curve),
            value: *value,
        },
        ConstraintKind::Angle { a, b, degrees } => Constraint::Angle {
            a: s(a),
            b: s(b),
            degrees: *degrees,
        },
    }
}

fn unknown<'a>(id: &str, what: &str, known: impl Iterator<Item = &'a str>) -> CommandError {
    let known: Vec<&str> = known.collect();
    let error = CommandError::new(
        ErrorCode::UnknownEntity,
        format!("no {what} named \"{id}\""),
    );
    if known.is_empty() {
        error.with_hint(format!("the document has no {what} yet; create one first"))
    } else {
        error.with_hint(format!("known: {}", known.join(", ")))
    }
}

fn sketch_error(e: SketchError) -> CommandError {
    let message = e.to_string();
    match e {
        SketchError::InvalidId(_) => CommandError::new(ErrorCode::InvalidId, message)
            .with_hint("use 1 to 128 characters from A-Z, a-z, 0-9, '_', '-' and '.'"),
        SketchError::DuplicateId(id) => CommandError::new(ErrorCode::DuplicateId, message)
            .with_hint("identifiers must be unique within a sketch")
            .with_involved(vec![id]),
        SketchError::Unknown(id) => CommandError::new(ErrorCode::UnknownEntity, message)
            .with_hint("add the entity to the sketch first")
            .with_involved(vec![id]),
        SketchError::WrongKind { id, .. } => {
            CommandError::new(ErrorCode::WrongKind, message).with_involved(vec![id])
        }
        SketchError::InvalidValue(_) => CommandError::new(ErrorCode::InvalidValue, message),
    }
}

fn solve_error(f: SolveFailure) -> CommandError {
    let (code, hint) = match f.kind {
        FailureKind::Conflict => (
            ErrorCode::SketchConflict,
            "remove one of the constraints involved, or change a dimension so that they agree",
        ),
        FailureKind::Unreachable => (
            ErrorCode::SketchUnreachable,
            "move the geometry nearer the intended shape first, or change the dimension in smaller steps",
        ),
    };
    CommandError::new(code, f.message)
        .with_hint(hint)
        .with_involved(f.constraints)
}

fn boolean_error(feature: &str, e: BooleanError) -> CommandError {
    let message = format!("feature \"{feature}\": {e}");
    match e {
        BooleanError::Unsupported { a, b, .. } => CommandError::new(ErrorCode::Unsupported, message)
            .with_hint("change the design so that these faces meet differently, for example square to each other")
            .with_involved(vec![a, b]),
        BooleanError::NonManifold(at) => CommandError::new(ErrorCode::FeatureFailed, message)
            .with_hint("move the feature so that the bodies overlap or stay apart, rather than touch")
            .with_involved(vec![at]),
        _ => CommandError::new(ErrorCode::FeatureFailed, message),
    }
}

fn extrude_error(feature: &str, e: ExtrudeError) -> CommandError {
    match e {
        ExtrudeError::Profile(p) => CommandError::new(
            ErrorCode::InvalidProfile,
            format!("feature \"{feature}\": {p}"),
        ),
        ExtrudeError::BadDistance(_) => CommandError::new(
            ErrorCode::InvalidValue,
            format!("feature \"{feature}\": {e}"),
        ),
        other => CommandError::new(
            ErrorCode::FeatureFailed,
            format!("feature \"{feature}\": {other}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use crate::{ErrorCode, run_script};

    fn script(commands: &str) -> String {
        format!(r#"{{"mogambo": 0, "commands": [{commands}]}}"#)
    }

    const PLATE: &str = r#"
        {"op": "sketch.create", "id": "s"},
        {"op": "sketch.add", "sketch": "s",
         "entities": [
           {"kind": "point", "id": "p1", "at": [0, 0]},
           {"kind": "point", "id": "p2", "at": [20, 0]},
           {"kind": "point", "id": "p3", "at": [20, 10]},
           {"kind": "point", "id": "p4", "at": [0, 10]},
           {"kind": "point", "id": "o", "at": [10, 5]},
           {"kind": "line", "id": "l1", "from": "p1", "to": "p2"},
           {"kind": "line", "id": "l2", "from": "p2", "to": "p3"},
           {"kind": "line", "id": "l3", "from": "p3", "to": "p4"},
           {"kind": "line", "id": "l4", "from": "p4", "to": "p1"},
           {"kind": "circle", "id": "hole", "center": "o", "radius": 2}
         ],
         "constraints": [
           {"kind": "fixed", "point": "p1", "at": [0, 0]},
           {"kind": "fixed", "point": "o", "at": [10, 5]},
           {"kind": "horizontal", "line": "l1"},
           {"kind": "horizontal", "line": "l3"},
           {"kind": "vertical", "line": "l2"},
           {"kind": "vertical", "line": "l4"},
           {"id": "w", "kind": "distance", "a": "p1", "b": "p2", "value": 20},
           {"id": "h", "kind": "distance", "a": "p2", "b": "p3", "value": 10},
           {"id": "r", "kind": "radius", "curve": "hole", "value": 2}
         ]},
        {"op": "feature.extrude", "id": "b", "sketch": "s", "distance": 5}"#;

    #[test]
    fn a_rebuild_that_fails_changes_nothing() {
        let good = run_script(&script(PLATE));
        assert!(good.is_ok(), "{:?}", good.error);
        // A hole that cuts the plate's edge leaves no valid profile; the
        // dimension change is undone along with the rebuild.
        let bad = run_script(&script(&format!(
            r#"{PLATE}, {{"op": "sketch.dimension", "sketch": "s", "constraint": "r", "value": 7}}"#
        )));
        let failure = bad.error.unwrap();
        assert_eq!(failure.command, Some(3));
        assert_eq!(failure.error.code, ErrorCode::InvalidProfile);
        assert_eq!(bad.document, good.document);
    }

    #[test]
    fn a_conflict_names_the_constraints_and_changes_nothing() {
        let report = run_script(&script(&format!(
            r#"{PLATE}, {{"op": "sketch.add", "sketch": "s", "constraints": [
                {{"id": "too_wide", "kind": "distance", "a": "p1", "b": "p2", "value": 25}}]}}"#
        )));
        let failure = report.error.unwrap();
        assert_eq!(failure.error.code, ErrorCode::SketchConflict);
        assert!(failure.error.involved.contains(&"too_wide".to_owned()));
        assert!(failure.error.involved.contains(&"w".to_owned()));
        assert_eq!(report.document.sketches["s"].constraints, 9);
    }

    #[test]
    fn misspelt_constraint_fields_are_rejected() {
        let report = run_script(&script(
            r#"{"op": "sketch.create", "id": "s"},
               {"op": "sketch.add", "sketch": "s",
                "entities": [{"kind": "point", "id": "a", "at": [0, 0]}],
                "constraints": [{"kind": "fixed", "point": "a", "at": [0, 0], "pont": "a"}]}"#,
        ));
        let failure = report.error.unwrap();
        assert_eq!(failure.command, Some(1));
        assert_eq!(failure.error.code, ErrorCode::InvalidCommand);
    }

    #[test]
    fn profiles_and_references_are_checked() {
        let open = run_script(&script(
            r#"{"op": "sketch.create", "id": "s"},
               {"op": "sketch.add", "sketch": "s", "entities": [
                 {"kind": "point", "id": "a", "at": [0, 0]},
                 {"kind": "point", "id": "b", "at": [1, 0]},
                 {"kind": "line", "id": "l", "from": "a", "to": "b"}]},
               {"op": "feature.extrude", "id": "f", "sketch": "s", "distance": 1}"#,
        ));
        assert_eq!(open.error.unwrap().error.code, ErrorCode::InvalidProfile);
        assert!(open.document.bodies.is_empty());

        let missing = run_script(&script(r#"{"op": "measure.mass", "body": "nothing"}"#));
        assert_eq!(missing.error.unwrap().error.code, ErrorCode::UnknownEntity);

        let clash = run_script(&script(&format!(
            r#"{PLATE}, {{"op": "point.create", "id": "s", "at": [0, 0, 0]}}"#
        )));
        assert_eq!(clash.error.unwrap().error.code, ErrorCode::DuplicateId);
    }

    #[test]
    fn exports_are_returned_not_written() {
        let report = run_script(&script(&format!(
            r#"{PLATE}, {{"op": "export.stl", "bodies": ["b"], "file": "b.stl"}}"#
        )));
        assert!(report.is_ok(), "{:?}", report.error);
        let bytes = &report.files["b.stl"];
        assert_eq!(
            &bytes[80..84],
            &(((bytes.len() - 84) / 50) as u32).to_le_bytes()
        );

        for bad in ["../b.stl", "b.STL", ".stl", "dir/b.stl", "b.obj"] {
            let report = run_script(&script(&format!(
                r#"{PLATE}, {{"op": "export.stl", "bodies": ["b"], "file": "{bad}"}}"#
            )));
            assert_eq!(
                report.error.unwrap().error.code,
                ErrorCode::InvalidValue,
                "{bad}"
            );
            assert!(report.files.is_empty());
        }
    }

    /// Every `#n` a STEP file refers to is defined, once.
    #[test]
    fn step_files_are_self_consistent() {
        let report = run_script(&script(&format!(
            r#"{PLATE}, {{"op": "export.step", "bodies": ["b"], "file": "b.step"}}"#
        )));
        assert!(report.is_ok(), "{:?}", report.error);
        let text = String::from_utf8(report.files["b.step"].clone()).unwrap();
        assert!(text.starts_with("ISO-10303-21;"));
        assert!(text.ends_with("END-ISO-10303-21;\n"));
        let data = text.split("DATA;\n").nth(1).unwrap();
        let mut defined = std::collections::BTreeSet::new();
        let mut used = std::collections::BTreeSet::new();
        for line in data.lines().take_while(|l| *l != "ENDSEC;") {
            let (id, body) = line.split_once('=').unwrap();
            assert!(
                defined.insert(id[1..].parse::<u32>().unwrap()),
                "{id} twice"
            );
            let mut rest = body;
            while let Some(at) = rest.find('#') {
                let digits: String = rest[at + 1..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                used.insert(digits.parse::<u32>().unwrap());
                rest = &rest[at + 1..];
            }
        }
        assert!(used.is_subset(&defined));
        assert_eq!(data.matches("ADVANCED_FACE(").count(), 7);
        assert_eq!(data.matches("EDGE_CURVE(").count(), 15);
        assert_eq!(data.matches("VERTEX_POINT(").count(), 10);
        assert_eq!(data.matches("FACE_OUTER_BOUND(").count(), 6);
        assert!(data.contains("ADVANCED_FACE('b:side(s:hole)'"));
        assert!(data.contains("CYLINDRICAL_SURFACE("));
    }

    #[test]
    fn named_planes_are_right_handed() {
        for (plane, normal) in [("yz", [1.0, 0.0, 0.0]), ("zx", [0.0, 1.0, 0.0])] {
            let report = run_script(&script(&format!(
                r#"{{"op": "sketch.create", "id": "s", "plane": "{plane}"}}"#
            )));
            assert_eq!(report.document.sketches["s"].normal, normal);
        }
    }
}
