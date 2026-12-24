//! The wire format: commands read from JSON, results written to it.
//!
//! Every conversion is written out by hand, so the protocol is exactly
//! what this file says. Reading is strict: an unknown field, a missing
//! one or a value of the wrong kind is an error naming the field, so a
//! misspelling is never a silent default.

use std::collections::BTreeMap;

use mogambo_json::Value;

use crate::command::{
    AxisSpec, BlendSpec, Command, ConstraintKind, ConstraintSpec, EdgeQuery, EntitySpec, Extent,
    FreeEntity, HoleSpec, METRIC_HOLES, NamedAxis, NamedPlane, Operation, Outcome, PatternLayout,
    PlaneSpec, TransformSpec,
};
use crate::engine::{BodySnapshot, DocumentSnapshot, SketchSnapshot};
use crate::error::{CommandError, ErrorCode};
use crate::script::{BatchReport, Failure, Report};

/// The fields of one JSON object, read one by one; whatever is left over at
/// the end is an error.
pub(crate) struct Fields<'a> {
    what: String,
    pairs: &'a [(String, Value)],
    used: Vec<bool>,
    known: Vec<&'static str>,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(v: &'a Value, what: impl Into<String>) -> Result<Self, String> {
        let what = what.into();
        let pairs = v
            .as_object()
            .ok_or_else(|| format!("{what} must be an object, not {}", v.kind()))?;
        Ok(Self {
            what,
            used: vec![false; pairs.len()],
            pairs,
            known: Vec::new(),
        })
    }

    fn take(&mut self, key: &'static str) -> Option<&'a Value> {
        self.known.push(key);
        let i = self.pairs.iter().position(|(k, _)| k == key)?;
        self.used[i] = true;
        Some(&self.pairs[i].1)
    }

    fn field(&self, key: &str) -> String {
        format!("`{key}` in {}", self.what)
    }

    pub(crate) fn req<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value, &str) -> Result<T, String>,
    ) -> Result<T, String> {
        let at = self.field(key);
        match self.take(key) {
            Some(v) => read(v, &at),
            None => {
                // A missing field is often a misspelt one.
                let given: Vec<String> = self
                    .pairs
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| !self.used[i])
                    .map(|(_, (k, _))| format!("`{k}`"))
                    .collect();
                if given.is_empty() {
                    Err(format!("missing {at}"))
                } else {
                    Err(format!("missing {at}; unrecognised: {}", given.join(", ")))
                }
            }
        }
    }

    pub(crate) fn opt<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value, &str) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let at = self.field(key);
        self.take(key).map(|v| read(v, &at)).transpose()
    }

    /// Fails if any field was not read.
    pub(crate) fn finish(self) -> Result<(), String> {
        for (i, (k, _)) in self.pairs.iter().enumerate() {
            if !self.used[i] {
                return Err(format!(
                    "unknown field `{k}` in {}; expected {}",
                    self.what,
                    self.known
                        .iter()
                        .map(|k| format!("`{k}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn string(v: &Value, at: &str) -> Result<String, String> {
    v.as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{at} must be a string, not {}", v.kind()))
}

fn truth(v: &Value, at: &str) -> Result<bool, String> {
    v.as_bool()
        .ok_or_else(|| format!("{at} must be true or false, not {}", v.kind()))
}

pub(crate) fn number(v: &Value, at: &str) -> Result<f64, String> {
    v.as_f64()
        .ok_or_else(|| format!("{at} must be a number, not {}", v.kind()))
}

pub(crate) fn array<'a>(v: &'a Value, at: &str) -> Result<&'a [Value], String> {
    v.as_array()
        .ok_or_else(|| format!("{at} must be an array, not {}", v.kind()))
}

fn numbers<const N: usize>(v: &Value, at: &str) -> Result<[f64; N], String> {
    let items = array(v, at)?;
    if items.len() != N {
        return Err(format!("{at} must have {N} numbers, not {}", items.len()));
    }
    let mut out = [0.0; N];
    for (o, item) in out.iter_mut().zip(items) {
        *o = number(item, at)?;
    }
    Ok(out)
}

fn strings(v: &Value, at: &str) -> Result<Vec<String>, String> {
    array(v, at)?.iter().map(|x| string(x, at)).collect()
}

/// One of a fixed set of words.
fn word<T: Copy>(v: &Value, at: &str, words: &[(&str, T)]) -> Result<T, String> {
    let s = string(v, at)?;
    words
        .iter()
        .find(|(w, _)| *w == s)
        .map(|&(_, t)| t)
        .ok_or_else(|| {
            let list: Vec<String> = words.iter().map(|(w, _)| format!("\"{w}\"")).collect();
            format!("{at} is \"{s}\"; expected one of {}", list.join(", "))
        })
}

impl Command {
    /// Reads a command from its JSON form, an object whose `op` names it.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let mut f = Fields::new(v, "a command")?;
        let op = f.req("op", string)?;
        let mut f = Fields {
            what: format!("`{op}`"),
            ..f
        };
        let command = match op.as_str() {
            "point.create" => Self::PointCreate {
                id: f.opt("id", string)?,
                at: f.req("at", numbers::<3>)?,
            },
            "entity.transform" => Self::EntityTransform {
                targets: f.req("targets", strings)?,
                transform: f.req("transform", transform)?,
            },
            "measure.distance" => Self::MeasureDistance {
                from: f.req("from", string)?,
                to: f.req("to", string)?,
            },
            "sketch.create" => Self::SketchCreate {
                id: f.req("id", string)?,
                plane: f.opt("plane", plane)?.unwrap_or_default(),
            },
            "sketch.add" => Self::SketchAdd {
                sketch: f.req("sketch", string)?,
                entities: f
                    .opt("entities", |v, at| {
                        array(v, at)?.iter().map(entity).collect()
                    })?
                    .unwrap_or_default(),
                constraints: f
                    .opt("constraints", |v, at| {
                        array(v, at)?.iter().map(constraint).collect()
                    })?
                    .unwrap_or_default(),
            },
            "sketch.dimension" => Self::SketchDimension {
                sketch: f.req("sketch", string)?,
                constraint: f.req("constraint", string)?,
                value: f.req("value", number)?,
            },
            "sketch.remove" => Self::SketchRemove {
                sketch: f.req("sketch", string)?,
                constraints: f.req("constraints", strings)?,
            },
            "feature.extrude" => {
                let id = f.req("id", string)?;
                let sketch = f.req("sketch", string)?;
                let extent = match (f.opt("extent", string)?.as_deref(), f.opt("up_to", string)?) {
                    (None | Some("blind"), None) => Extent::Blind,
                    (Some("mid_plane"), None) => Extent::MidPlane,
                    (Some("through_all"), None) => Extent::ThroughAll,
                    (None | Some("up_to"), Some(face)) => Extent::UpTo(face),
                    (Some(other), None) => {
                        return Err(format!(
                            "extent is \"{other}\"; expected \"blind\", \"mid_plane\" or \"through_all\", or give up_to"
                        ));
                    }
                    (Some(_), Some(_)) => {
                        return Err(String::from("give extent or up_to, not both"));
                    }
                };
                // Through all and up to a face need only a direction.
                let distance = match f.opt("distance", number)? {
                    Some(d) => d,
                    None if matches!(extent, Extent::ThroughAll | Extent::UpTo(_)) => 1.0,
                    None => return Err(String::from("missing `distance` in feature.extrude")),
                };
                Self::FeatureExtrude {
                    id,
                    sketch,
                    distance,
                    extent,
                    draft: f.opt("draft", number)?.unwrap_or(0.0),
                    operation: f.opt("operation", operation)?.unwrap_or_default(),
                    body: f.opt("body", string)?,
                }
            }
            "feature.hole" => {
                let id = f.req("id", string)?;
                let sketch = f.req("sketch", string)?;
                let body = f.req("body", string)?;
                // A diameter, or a metric size and fit.
                let diameter = match (f.opt("diameter", number)?, f.opt("size", string)?) {
                    (Some(d), None) => d,
                    (None, Some(size)) => {
                        let fit = f
                            .opt("fit", string)?
                            .unwrap_or_else(|| String::from("clearance"));
                        let (_, tap, clear) = METRIC_HOLES
                            .iter()
                            .find(|(n, _, _)| *n == size)
                            .ok_or_else(|| format!("no metric size is called \"{size}\""))?;
                        match fit.as_str() {
                            "tapped" => *tap,
                            "clearance" => *clear,
                            other => {
                                return Err(format!(
                                    "fit is \"{other}\"; expected \"clearance\" or \"tapped\""
                                ));
                            }
                        }
                    }
                    _ => {
                        return Err(String::from(
                            "a hole takes `diameter` or `size`, one of them",
                        ));
                    }
                };
                let pair = |v: &Value, at: &str| -> Result<(f64, f64), String> {
                    let [a, b] = numbers::<2>(v, at)?;
                    Ok((a, b))
                };
                Self::FeatureHole {
                    id,
                    sketch,
                    spec: HoleSpec {
                        diameter,
                        depth: f.opt("depth", number)?,
                        counterbore: f.opt("counterbore", pair)?,
                        countersink: f.opt("countersink", pair)?,
                    },
                    body,
                }
            }
            "feature.revolve" => Self::FeatureRevolve {
                id: f.req("id", string)?,
                sketch: f.req("sketch", string)?,
                axis: f.req("axis", axis)?,
                angle: f.opt("angle", number)?.unwrap_or(360.0),
                operation: f.opt("operation", operation)?.unwrap_or_default(),
                body: f.opt("body", string)?,
            },
            "feature.pattern_along" => {
                let count = f.req("count", number)?;
                if count.fract() != 0.0 || !(2.0..=1000.0).contains(&count) {
                    return Err(format!(
                        "`count` is a whole number from 2 to 1000, not {count}"
                    ));
                }
                Self::FeaturePatternAlong {
                    id: f.req("id", string)?,
                    feature: f.req("feature", string)?,
                    path: f.req("path", string)?,
                    from: f.req("from", string)?,
                    count: count as u32,
                    spacing: f.opt("spacing", number)?,
                }
            }
            "feature.pattern_at" => Self::FeaturePatternAt {
                id: f.req("id", string)?,
                feature: f.req("feature", string)?,
                sketch: f.req("sketch", string)?,
                from: f.req("from", string)?,
            },
            "feature.pattern" | "body.pattern" => {
                let id = f.req("id", string)?;
                let whole = op == "body.pattern";
                let feature = f.req(if whole { "body" } else { "feature" }, string)?;
                let count = f.req("count", number)?;
                if count.fract() != 0.0 || !(2.0..=1000.0).contains(&count) {
                    return Err(format!(
                        "`count` is a whole number from 2 to 1000, not {count}"
                    ));
                }
                let linear = f.opt("linear", linear)?;
                let circular = f.opt("circular", circular)?;
                let layout = match (linear, circular) {
                    (Some(l), None) => l,
                    (None, Some(c)) => c,
                    _ => return Err(String::from("a pattern is either `linear` or `circular`")),
                };
                if whole {
                    Self::BodyPattern {
                        id,
                        body: feature,
                        count: count as u32,
                        layout,
                    }
                } else {
                    Self::FeaturePattern {
                        id,
                        feature,
                        count: count as u32,
                        layout,
                    }
                }
            }
            "feature.sweep" => Self::FeatureSweep {
                id: f.req("id", string)?,
                sketch: f.req("sketch", string)?,
                path: f.req("path", string)?,
                operation: f.opt("operation", operation)?.unwrap_or_default(),
                body: f.opt("body", string)?,
            },
            "feature.loft" => Self::FeatureLoft {
                id: f.req("id", string)?,
                sketch: f.req("sketch", string)?,
                to: f.req("to", string)?,
                through: f.opt("through", strings)?.unwrap_or_default(),
                guides: f.opt("guides", strings)?.unwrap_or_default(),
                operation: f.opt("operation", operation)?.unwrap_or_default(),
                body: f.opt("body", string)?,
            },
            "face.delete" => Self::FaceDelete {
                id: f.req("id", string)?,
                face: f.req("face", string)?,
            },
            "face.push" => Self::FacePush {
                id: f.req("id", string)?,
                face: f.req("face", string)?,
                distance: f.req("distance", number)?,
            },
            "body.shell" => Self::BodyShell {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                thickness: f.req("thickness", number)?,
                open: f.opt("open", strings)?.unwrap_or_default(),
            },
            "body.split" => Self::BodySplit {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                origin: f.req("origin", numbers::<3>)?,
                normal: f.req("normal", numbers::<3>)?,
            },
            "body.copy" => Self::BodyCopy {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
            },
            "body.move" => Self::BodyMove {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                transform: f.req("transform", transform)?,
            },
            "body.combine" => Self::BodyCombine {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                with: f.req("with", string)?,
                operation: f.req("operation", operation)?,
                keep: f.opt("keep", truth)?.unwrap_or(false),
            },
            "feature.shell" => Self::FeatureShell {
                id: f.req("id", string)?,
                feature: f.req("feature", string)?,
                thickness: f.req("thickness", number)?,
                open: f
                    .opt("open", string)?
                    .unwrap_or_else(|| String::from("end")),
            },
            "feature.mirror" => Self::FeatureMirror {
                id: f.req("id", string)?,
                feature: f.req("feature", string)?,
                origin: f.req("origin", numbers::<3>)?,
                normal: f.req("normal", numbers::<3>)?,
            },
            "feature.fillet" => Self::FeatureBlend {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                edges: f.req("edges", edge_queries)?,
                blend: BlendSpec::Fillet(f.req("radius", number)?),
            },
            "feature.chamfer" => Self::FeatureBlend {
                id: f.req("id", string)?,
                body: f.req("body", string)?,
                edges: f.req("edges", edge_queries)?,
                blend: BlendSpec::Chamfer(f.req("distance", number)?),
            },
            "measure.interference" => Self::MeasureInterference {
                a: f.req("a", string)?,
                b: f.req("b", string)?,
            },
            "measure.mass" => Self::MeasureMass {
                body: f.req("body", string)?,
            },
            "export.picture" => Self::ExportPicture {
                bodies: f.req("bodies", strings)?,
                file: f.req("file", string)?,
                size: f.opt("size", numbers::<2>)?,
            },
            "export.stl" => Self::ExportStl {
                bodies: f.req("bodies", strings)?,
                file: f.req("file", string)?,
                chord: f.opt("chord", number)?,
            },
            "export.3mf" => Self::Export3mf {
                bodies: f.req("bodies", strings)?,
                file: f.req("file", string)?,
                chord: f.opt("chord", number)?,
            },
            "export.view" => Self::ExportView {
                bodies: f.req("bodies", strings)?,
                file: f.req("file", string)?,
                chord: f.opt("chord", number)?,
            },
            "import.step" => Self::ImportStep {
                id: f.req("id", string)?,
                text: f.req("text", string)?,
                within: f.opt("within", number)?,
            },
            "export.step" => Self::ExportStep {
                bodies: f.req("bodies", strings)?,
                file: f.req("file", string)?,
            },
            "tx.begin" => Self::TxBegin {},
            "tx.commit" => Self::TxCommit {},
            "tx.rollback" => Self::TxRollback {},
            _ => return Err(format!("no command is called \"{op}\"")),
        };
        f.finish()?;
        Ok(command)
    }
}

fn operation(v: &Value, at: &str) -> Result<Operation, String> {
    word(
        v,
        at,
        &[
            ("new", Operation::New),
            ("join", Operation::Join),
            ("cut", Operation::Cut),
            ("intersect", Operation::Intersect),
        ],
    )
}

fn transform(v: &Value, _: &str) -> Result<TransformSpec, String> {
    let mut f = Fields::new(v, "a transform")?;
    let kind = f.req("kind", string)?;
    let t = match kind.as_str() {
        "translate" => TransformSpec::Translate {
            by: f.req("by", numbers::<3>)?,
        },
        "rotate" => TransformSpec::Rotate {
            axis: f.req("axis", numbers::<3>)?,
            angle_deg: f.req("angle_deg", number)?,
            about: f.opt("about", numbers::<3>)?.unwrap_or([0.0; 3]),
        },
        _ => {
            return Err(format!(
                "no transform is called \"{kind}\"; use translate or rotate"
            ));
        }
    };
    f.finish()?;
    Ok(t)
}

fn plane(v: &Value, at: &str) -> Result<PlaneSpec, String> {
    if let Some(face) = v.as_str().and_then(|s| s.contains(':').then_some(s)) {
        // A face's name, such as "plate:cap.end".
        return Ok(PlaneSpec::Face(face.to_owned()));
    }
    if v.as_str().is_some() {
        let named = word(
            v,
            at,
            &[
                ("xy", NamedPlane::Xy),
                ("yz", NamedPlane::Yz),
                ("zx", NamedPlane::Zx),
            ],
        )?;
        return Ok(PlaneSpec::Named(named));
    }
    if v.get("offset").is_some() {
        let mut f = Fields::new(v, "a plane")?;
        let p = PlaneSpec::Offset {
            base: Box::new(f.req("offset", plane)?),
            distance: f.req("distance", number)?,
        };
        f.finish()?;
        return Ok(p);
    }
    let mut f = Fields::new(v, "a plane")?;
    let p = PlaneSpec::Frame {
        origin: f.req("origin", numbers::<3>)?,
        normal: f.req("normal", numbers::<3>)?,
        x_axis: f.req("x_axis", numbers::<3>)?,
    };
    f.finish()?;
    Ok(p)
}

fn edge_queries(v: &Value, at: &str) -> Result<Vec<EdgeQuery>, String> {
    array(v, at)?
        .iter()
        .map(|q| {
            let mut f = Fields::new(q, "an edge query")?;
            let between = f.opt("between", strings)?;
            let of = f.opt("of", string)?;
            let name = f.opt("name", string)?;
            f.finish()?;
            match (between, of, name) {
                (Some(b), None, None) if b.len() == 2 => Ok(EdgeQuery::Between(b[0].clone(), b[1].clone())),
                (None, Some(o), None) => Ok(EdgeQuery::Of(o)),
                (None, None, Some(n)) => Ok(EdgeQuery::Named(n)),
                _ => Err(format!(
                    "{at}: an edge query is {{\"between\": [face, face]}}, {{\"of\": face}} or {{\"name\": edge}}"
                )),
            }
        })
        .collect()
}

fn linear(v: &Value, _: &str) -> Result<PatternLayout, String> {
    let mut f = Fields::new(v, "a linear pattern")?;
    let l = PatternLayout::Linear {
        direction: f.req("direction", numbers::<3>)?,
        spacing: f.req("spacing", number)?,
    };
    f.finish()?;
    Ok(l)
}

fn circular(v: &Value, _: &str) -> Result<PatternLayout, String> {
    let mut f = Fields::new(v, "a circular pattern")?;
    let c = PatternLayout::Circular {
        origin: f.req("origin", numbers::<3>)?,
        axis: f.req("axis", numbers::<3>)?,
        angle: f.opt("angle", number)?.unwrap_or(360.0),
    };
    f.finish()?;
    Ok(c)
}

fn axis(v: &Value, at: &str) -> Result<AxisSpec, String> {
    if v.as_str().is_some() {
        let named = word(v, at, &[("x", NamedAxis::X), ("y", NamedAxis::Y)])?;
        return Ok(AxisSpec::Named(named));
    }
    let mut f = Fields::new(v, "an axis")?;
    let a = AxisSpec::Line {
        origin: f.req("origin", numbers::<2>)?,
        direction: f.req("direction", numbers::<2>)?,
    };
    f.finish()?;
    Ok(a)
}

fn entity(v: &Value) -> Result<EntitySpec, String> {
    let mut f = Fields::new(v, "a sketch entity")?;
    let kind = f.req("kind", string)?;
    let mut f = Fields {
        what: format!("a sketch {kind}"),
        ..f
    };
    let e = match kind.as_str() {
        "point" => EntitySpec::Point {
            id: f.req("id", string)?,
            at: f.req("at", numbers::<2>)?,
        },
        "line" => EntitySpec::Line {
            id: f.req("id", string)?,
            from: f.req("from", string)?,
            to: f.req("to", string)?,
        },
        "circle" => EntitySpec::Circle {
            id: f.req("id", string)?,
            center: f.req("center", string)?,
            radius: f.req("radius", number)?,
        },
        "ellipse" => EntitySpec::Ellipse {
            id: f.req("id", string)?,
            center: f.req("center", string)?,
            major: f.req("major", number)?,
            minor: f.req("minor", number)?,
            angle: f.opt("angle", number)?.unwrap_or(0.0),
        },
        "spline" => EntitySpec::Spline {
            id: f.req("id", string)?,
            through: f.req("through", strings)?,
            closed: f.opt("closed", truth)?.unwrap_or(false),
            start: f.opt("start", number)?,
            end: f.opt("end", number)?,
        },
        "arc" => EntitySpec::Arc {
            id: f.req("id", string)?,
            center: f.req("center", string)?,
            from: f.req("from", string)?,
            to: f.req("to", string)?,
        },
        _ => {
            return Err(format!(
                "no sketch entity is called \"{kind}\"; use point, line, circle, arc, ellipse or spline"
            ));
        }
    };
    f.finish()?;
    Ok(e)
}

fn constraint(v: &Value) -> Result<ConstraintSpec, String> {
    let mut f = Fields::new(v, "a constraint")?;
    let id = f.opt("id", string)?;
    let kind = f.req("kind", string)?;
    let mut f = Fields {
        what: format!("a {kind} constraint"),
        ..f
    };
    let s = string;
    let k = match kind.as_str() {
        "fixed" => ConstraintKind::Fixed {
            point: f.req("point", s)?,
            at: f.req("at", numbers::<2>)?,
        },
        "coincident" => ConstraintKind::Coincident {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
        },
        "horizontal" => ConstraintKind::Horizontal {
            line: f.req("line", s)?,
        },
        "vertical" => ConstraintKind::Vertical {
            line: f.req("line", s)?,
        },
        "parallel" => ConstraintKind::Parallel {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
        },
        "perpendicular" => ConstraintKind::Perpendicular {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
        },
        "equal_length" => ConstraintKind::EqualLength {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
        },
        "equal_radius" => ConstraintKind::EqualRadius {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
        },
        "point_on_line" => ConstraintKind::PointOnLine {
            point: f.req("point", s)?,
            line: f.req("line", s)?,
        },
        "point_on_circle" => ConstraintKind::PointOnCircle {
            point: f.req("point", s)?,
            curve: f.req("curve", s)?,
        },
        "midpoint" => ConstraintKind::Midpoint {
            point: f.req("point", s)?,
            line: f.req("line", s)?,
        },
        "symmetric" => ConstraintKind::Symmetric {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
            about: f.req("about", s)?,
        },
        "tangent" => ConstraintKind::Tangent {
            line: f.req("line", s)?,
            curve: f.req("curve", s)?,
        },
        "distance" => ConstraintKind::Distance {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
            value: f.req("value", number)?,
        },
        "point_line_distance" => ConstraintKind::PointLineDistance {
            point: f.req("point", s)?,
            line: f.req("line", s)?,
            value: f.req("value", number)?,
        },
        "radius" => ConstraintKind::Radius {
            curve: f.req("curve", s)?,
            value: f.req("value", number)?,
        },
        "diameter" => ConstraintKind::Diameter {
            curve: f.req("curve", s)?,
            value: f.req("value", number)?,
        },
        "angle" => ConstraintKind::Angle {
            a: f.req("a", s)?,
            b: f.req("b", s)?,
            degrees: f.req("degrees", number)?,
        },
        _ => return Err(format!("no constraint is called \"{kind}\"")),
    };
    f.finish()?;
    Ok(ConstraintSpec { id, kind: k })
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::object(pairs)
}

fn names(v: &[String]) -> Value {
    Value::Array(v.iter().map(|s| Value::from(s.as_str())).collect())
}

impl Outcome {
    /// The outcome's JSON form.
    pub fn to_json(&self) -> Value {
        match self {
            Self::PointCreated { id } => obj(vec![("id", id.as_str().into())]),
            Self::Transformed { transformed } => obj(vec![("transformed", names(transformed))]),
            Self::Distance { distance } => obj(vec![("distance", (*distance).into())]),
            Self::SketchCreated { sketch } => obj(vec![("sketch", sketch.as_str().into())]),
            Self::SketchSolved {
                sketch,
                degrees_of_freedom,
                under_defined,
                redundant,
                rebuilt,
            } => obj(vec![
                ("sketch", sketch.as_str().into()),
                ("degrees_of_freedom", (*degrees_of_freedom).into()),
                (
                    "under_defined",
                    Value::Array(under_defined.iter().map(FreeEntity::to_json).collect()),
                ),
                ("redundant", names(redundant)),
                ("rebuilt", names(rebuilt)),
            ]),
            Self::Imported { bodies, healed } => {
                let mut pairs = vec![(
                    "imported",
                    Value::Array(
                        bodies
                            .iter()
                            .map(|(b, f)| {
                                Value::object([
                                    ("body", Value::from(b.as_str())),
                                    ("faces", Value::from(*f)),
                                ])
                            })
                            .collect(),
                    ),
                )];
                if let Some(h) = healed {
                    pairs.push(("healed", h.to_json()));
                }
                obj(pairs)
            }
            Self::BodyCreated {
                body,
                faces,
                edges,
                vertices,
            } => obj(vec![
                ("body", body.as_str().into()),
                ("faces", (*faces).into()),
                ("edges", (*edges).into()),
                ("vertices", (*vertices).into()),
            ]),
            Self::Interference { volume } => obj(vec![("volume", (*volume).into())]),
            Self::Mass {
                volume,
                area,
                volume_error,
                area_error,
                centroid,
                inertia,
            } => obj(vec![
                ("volume", (*volume).into()),
                ("area", (*area).into()),
                ("volume_error", (*volume_error).into()),
                ("area_error", (*area_error).into()),
                ("centroid", (*centroid).into()),
                (
                    "inertia",
                    Value::Array(inertia.iter().map(|row| Value::from(*row)).collect()),
                ),
            ]),
            Self::Exported {
                file,
                triangles,
                bytes,
                checksum,
            } => {
                let mut pairs = vec![("file", file.as_str().into())];
                if let Some(t) = triangles {
                    pairs.push(("triangles", (*t).into()));
                }
                pairs.push(("bytes", (*bytes).into()));
                pairs.push(("checksum", checksum.as_str().into()));
                obj(pairs)
            }
            Self::Done {} => Value::Object(Vec::new()),
        }
    }
}

impl FreeEntity {
    fn to_json(&self) -> Value {
        obj(vec![
            ("id", self.id.as_str().into()),
            ("free", self.free.into()),
        ])
    }
}

impl ErrorCode {
    /// The code as written on the wire, such as `unknown_entity`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidScript => "invalid_script",
            Self::UnsupportedVersion => "unsupported_version",
            Self::InvalidCommand => "invalid_command",
            Self::InvalidValue => "invalid_value",
            Self::OutsideModelSpace => "outside_model_space",
            Self::InvalidId => "invalid_id",
            Self::DuplicateId => "duplicate_id",
            Self::UnknownEntity => "unknown_entity",
            Self::NoTransaction => "no_transaction",
            Self::OpenTransaction => "open_transaction",
            Self::WrongKind => "wrong_kind",
            Self::SketchConflict => "sketch_conflict",
            Self::SketchUnreachable => "sketch_unreachable",
            Self::InvalidProfile => "invalid_profile",
            Self::FeatureFailed => "feature_failed",
            Self::Unsupported => "unsupported",
            Self::NotMeasurable => "not_measurable",
            Self::ExportFailed => "export_failed",
        }
    }
}

impl CommandError {
    /// Appends the error's fields to an object being built.
    fn push_fields(&self, pairs: &mut Vec<(&'static str, Value)>) {
        pairs.push(("code", self.code.as_str().into()));
        pairs.push(("message", self.message.as_str().into()));
        if let Some(h) = &self.hint {
            pairs.push(("hint", h.as_str().into()));
        }
        if !self.involved.is_empty() {
            pairs.push(("involved", names(&self.involved)));
        }
    }

    /// The error's JSON form.
    pub fn to_json(&self) -> Value {
        let mut pairs = Vec::new();
        self.push_fields(&mut pairs);
        obj(pairs)
    }
}

impl Failure {
    /// The failure's JSON form: the error's fields, after the index of the
    /// failing command when there is one.
    pub fn to_json(&self) -> Value {
        let mut pairs = Vec::new();
        if let Some(c) = self.command {
            pairs.push(("command", c.into()));
        }
        self.error.push_fields(&mut pairs);
        obj(pairs)
    }
}

fn map<T>(m: &BTreeMap<String, T>, f: impl Fn(&T) -> Value) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), f(v))).collect())
}

impl DocumentSnapshot {
    /// The document's JSON form.
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![
            ("units", self.units.into()),
            ("points", map(&self.points, |p| (*p).into())),
        ];
        if !self.sketches.is_empty() {
            pairs.push(("sketches", map(&self.sketches, SketchSnapshot::to_json)));
        }
        if !self.bodies.is_empty() {
            pairs.push(("bodies", map(&self.bodies, BodySnapshot::to_json)));
        }
        obj(pairs)
    }
}

impl SketchSnapshot {
    fn to_json(&self) -> Value {
        let mut pairs = vec![
            ("origin", self.origin.into()),
            ("normal", self.normal.into()),
            ("x_axis", self.x_axis.into()),
            ("points", map(&self.points, |p| (*p).into())),
        ];
        if !self.radii.is_empty() {
            pairs.push(("radii", map(&self.radii, |&r| r.into())));
        }
        if !self.ellipses.is_empty() {
            pairs.push(("ellipses", map(&self.ellipses, |e| Value::from(e.to_vec()))));
        }
        if !self.splines.is_empty() {
            pairs.push((
                "splines",
                map(&self.splines, |walk| {
                    Value::from(
                        walk.iter()
                            .map(|p| Value::from(p.to_vec()))
                            .collect::<Vec<_>>(),
                    )
                }),
            ));
        }
        pairs.push(("constraints", self.constraints.into()));
        obj(pairs)
    }
}

impl crate::command::Healed {
    /// As it is written in a result: the counts, the furthest move, and
    /// each thing moved with how far.
    pub fn to_json(&self) -> Value {
        Value::object([
            ("vertices", Value::from(self.vertices)),
            ("edges", Value::from(self.edges)),
            ("furthest", Value::from(self.furthest)),
            (
                "moved",
                Value::Array(
                    self.moved
                        .iter()
                        .map(|(what, by)| {
                            Value::object([
                                ("what", Value::from(what.as_str())),
                                ("by", Value::from(*by)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

impl BodySnapshot {
    fn to_json(&self) -> Value {
        obj(vec![
            ("faces", self.faces.into()),
            ("edges", self.edges.into()),
            ("vertices", self.vertices.into()),
        ])
    }
}

impl Report {
    /// The report's JSON form.
    pub fn to_json_value(&self) -> Value {
        let mut pairs = vec![
            ("mogambo", self.mogambo.into()),
            (
                "results",
                Value::Array(self.results.iter().map(Outcome::to_json).collect()),
            ),
        ];
        if let Some(e) = &self.error {
            pairs.push(("error", e.to_json()));
        }
        pairs.push(("document", self.document.to_json()));
        obj(pairs)
    }
}

impl BatchReport {
    /// The report's JSON form.
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![(
            "results",
            Value::Array(self.results.iter().map(Outcome::to_json).collect()),
        )];
        if let Some(e) = &self.error {
            pairs.push(("error", e.to_json()));
        }
        pairs.push(("document", self.document.to_json()));
        obj(pairs)
    }
}
