//! Sketch entities, constraints and the sketch that holds them.

use core::fmt;
use std::collections::BTreeMap;

use mogambo_math::Tolerance;

/// A sketch entity. Lines, circles and arcs refer to points by identifier,
/// so that geometry is shared: two lines meeting at a corner use one point.
#[derive(Debug, Clone, PartialEq)]
pub enum Entity {
    /// A point.
    Point {
        /// X coordinate, in document units.
        x: f64,
        /// Y coordinate, in document units.
        y: f64,
    },
    /// A line segment between two points.
    Line {
        /// The start point.
        start: String,
        /// The end point.
        end: String,
    },
    /// A full circle.
    Circle {
        /// The centre point.
        center: String,
        /// The radius, in document units.
        radius: f64,
    },
    /// An arc running anticlockwise from `start` to `end` about `center`.
    /// Its two end points are kept at the same distance from the centre.
    Arc {
        /// The centre point.
        center: String,
        /// The start point.
        start: String,
        /// The end point.
        end: String,
    },
    /// A whole ellipse. Its centre is a point, and moves with it; its
    /// radii and the way it is turned are as given, and no constraint
    /// refers to it yet.
    Ellipse {
        /// The centre point.
        center: String,
        /// The larger radius, in document units.
        major: f64,
        /// The smaller radius, in document units.
        minor: f64,
        /// The angle of the larger radius from the X axis, anticlockwise,
        /// in degrees.
        angle: f64,
    },
    /// A smooth curve through points, in order: see
    /// [`spline_through`](crate::spline_through). The points move with the
    /// sketch and the curve with them; no constraint refers to it yet.
    Spline {
        /// The points it passes through.
        through: Vec<String>,
        /// True if it runs on from its last point to its first.
        closed: bool,
        /// The direction an open one leaves its first point in and the
        /// one it arrives at its last in, each an angle from the X axis,
        /// anticlockwise, in degrees. An end given none does not bend.
        ends: [Option<f64>; 2],
    },
}

impl Entity {
    fn kind(&self) -> Kind {
        match self {
            Self::Point { .. } => Kind::Point,
            Self::Line { .. } => Kind::Line,
            Self::Circle { .. } | Self::Arc { .. } => Kind::Curve,
            Self::Ellipse { .. } => Kind::Ellipse,
            Self::Spline { .. } => Kind::Spline,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Point,
    Line,
    Curve,
    Ellipse,
    Spline,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Point => "a point",
            Self::Line => "a line",
            Self::Curve => "a circle or arc",
            Self::Ellipse => "an ellipse",
            Self::Spline => "a spline",
        })
    }
}

/// A constraint between sketch entities. Dimensions carry their value.
#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    /// The point stays at `at`.
    Fixed {
        /// The point.
        point: String,
        /// Where it stays.
        at: [f64; 2],
    },
    /// Two points are the same point.
    Coincident {
        /// One point.
        a: String,
        /// The other point.
        b: String,
    },
    /// The line is parallel to the X axis.
    Horizontal {
        /// The line.
        line: String,
    },
    /// The line is parallel to the Y axis.
    Vertical {
        /// The line.
        line: String,
    },
    /// Two lines are parallel.
    Parallel {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two lines are perpendicular.
    Perpendicular {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two lines have the same length.
    EqualLength {
        /// One line.
        a: String,
        /// The other line.
        b: String,
    },
    /// Two circles or arcs have the same radius.
    EqualRadius {
        /// One circle or arc.
        a: String,
        /// The other circle or arc.
        b: String,
    },
    /// The point lies on the line, extended if necessary.
    PointOnLine {
        /// The point.
        point: String,
        /// The line.
        line: String,
    },
    /// The point lies on the circle or arc, extended to a full circle.
    PointOnCircle {
        /// The point.
        point: String,
        /// The circle or arc.
        curve: String,
    },
    /// The point is the midpoint of the line.
    Midpoint {
        /// The point.
        point: String,
        /// The line.
        line: String,
    },
    /// Two points are mirror images in a line.
    Symmetric {
        /// One point.
        a: String,
        /// The other point.
        b: String,
        /// The mirror line.
        about: String,
    },
    /// The line touches the circle or arc.
    Tangent {
        /// The line.
        line: String,
        /// The circle or arc.
        curve: String,
    },
    /// The distance between two points.
    Distance {
        /// One point.
        a: String,
        /// The other point.
        b: String,
        /// The distance, in document units.
        value: f64,
    },
    /// The distance from a point to a line.
    PointLineDistance {
        /// The point.
        point: String,
        /// The line.
        line: String,
        /// The distance, in document units.
        value: f64,
    },
    /// The radius of a circle or arc.
    Radius {
        /// The circle or arc.
        curve: String,
        /// The radius, in document units.
        value: f64,
    },
    /// The diameter of a circle or arc.
    Diameter {
        /// The circle or arc.
        curve: String,
        /// The diameter, in document units.
        value: f64,
    },
    /// The angle from line `a` to line `b`, anticlockwise, in degrees.
    Angle {
        /// The first line.
        a: String,
        /// The second line.
        b: String,
        /// The angle in degrees.
        degrees: f64,
    },
}

impl Constraint {
    /// The value of a dimension, or `None` for a geometric constraint.
    pub fn value(&self) -> Option<f64> {
        match self {
            Self::Distance { value, .. }
            | Self::PointLineDistance { value, .. }
            | Self::Radius { value, .. }
            | Self::Diameter { value, .. } => Some(*value),
            Self::Angle { degrees, .. } => Some(*degrees),
            _ => None,
        }
    }

    pub(crate) fn set_value(&mut self, v: f64) {
        match self {
            Self::Distance { value, .. }
            | Self::PointLineDistance { value, .. }
            | Self::Radius { value, .. }
            | Self::Diameter { value, .. } => *value = v,
            Self::Angle { degrees, .. } => *degrees = v,
            _ => {}
        }
    }

    pub(crate) fn is_angle(&self) -> bool {
        matches!(self, Self::Angle { .. })
    }

    /// The entities the constraint refers to, with the kind each must be.
    fn references(&self) -> Vec<(&str, Kind)> {
        use Kind::{Curve, Line, Point};
        match self {
            Self::Fixed { point, .. } => vec![(point, Point)],
            Self::Coincident { a, b } | Self::Distance { a, b, .. } => {
                vec![(a, Point), (b, Point)]
            }
            Self::Horizontal { line } | Self::Vertical { line } => vec![(line, Line)],
            Self::Parallel { a, b }
            | Self::Perpendicular { a, b }
            | Self::EqualLength { a, b }
            | Self::Angle { a, b, .. } => vec![(a, Line), (b, Line)],
            Self::EqualRadius { a, b } => vec![(a, Curve), (b, Curve)],
            Self::PointOnLine { point, line }
            | Self::Midpoint { point, line }
            | Self::PointLineDistance { point, line, .. } => vec![(point, Point), (line, Line)],
            Self::PointOnCircle { point, curve } => vec![(point, Point), (curve, Curve)],
            Self::Symmetric { a, b, about } => vec![(a, Point), (b, Point), (about, Line)],
            Self::Tangent { line, curve } => vec![(line, Line), (curve, Curve)],
            Self::Radius { curve, .. } | Self::Diameter { curve, .. } => vec![(curve, Curve)],
        }
        .into_iter()
        .map(|(id, kind)| (id.as_str(), kind))
        .collect()
    }
}

/// Why a sketch edit was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum SketchError {
    /// An identifier is not 1 to 128 characters from `A-Z a-z 0-9 _ - .`.
    InvalidId(String),
    /// An identifier is already in use.
    DuplicateId(String),
    /// No entity or constraint has this identifier.
    Unknown(String),
    /// An entity is not of the kind required.
    WrongKind {
        /// The entity.
        id: String,
        /// What it needed to be.
        expected: String,
    },
    /// A value is not finite, or is out of range.
    InvalidValue(String),
}

impl fmt::Display for SketchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(f, "\"{id}\" is not a valid identifier"),
            Self::DuplicateId(id) => write!(f, "\"{id}\" is already in use"),
            Self::Unknown(id) => write!(f, "nothing is named \"{id}\""),
            Self::WrongKind { id, expected } => write!(f, "\"{id}\" is not {expected}"),
            Self::InvalidValue(what) => write!(f, "{what}"),
        }
    }
}

impl std::error::Error for SketchError {}

/// A 2D sketch: entities, constraints and the tolerance they are solved to.
///
/// Entities and constraints are kept in order of identifier, so the system of
/// equations is the same however the sketch was built.
#[derive(Debug, Clone)]
pub struct Sketch {
    pub(crate) tolerance: Tolerance,
    pub(crate) entities: BTreeMap<String, Entity>,
    pub(crate) constraints: BTreeMap<String, Constraint>,
    /// Dimension values at the last successful solve, for continuation.
    pub(crate) solved: BTreeMap<String, f64>,
}

fn check_id(id: &str) -> Result<(), SketchError> {
    let ok = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok {
        Ok(())
    } else {
        Err(SketchError::InvalidId(id.to_owned()))
    }
}

impl Sketch {
    /// An empty sketch solved against `tolerance`.
    pub fn new(tolerance: Tolerance) -> Self {
        Self {
            tolerance,
            entities: BTreeMap::new(),
            constraints: BTreeMap::new(),
            solved: BTreeMap::new(),
        }
    }

    fn fresh(&self, id: &str) -> Result<(), SketchError> {
        check_id(id)?;
        if self.entities.contains_key(id) || self.constraints.contains_key(id) {
            return Err(SketchError::DuplicateId(id.to_owned()));
        }
        Ok(())
    }

    fn expect(&self, id: &str, kind: Kind) -> Result<(), SketchError> {
        match self.entities.get(id) {
            None => Err(SketchError::Unknown(id.to_owned())),
            Some(e) if e.kind() == kind => Ok(()),
            Some(_) => Err(SketchError::WrongKind {
                id: id.to_owned(),
                expected: kind.to_string(),
            }),
        }
    }

    fn finite(&self, what: &str, v: f64) -> Result<f64, SketchError> {
        if v.is_finite() && v.abs() <= 2.0 * self.tolerance.half_size() {
            Ok(v)
        } else {
            Err(SketchError::InvalidValue(format!(
                "{what} must be a finite number within the model space"
            )))
        }
    }

    /// Adds a point.
    pub fn add_point(&mut self, id: &str, x: f64, y: f64) -> Result<(), SketchError> {
        self.fresh(id)?;
        let (x, y) = (self.finite("x", x)?, self.finite("y", y)?);
        self.entities.insert(id.to_owned(), Entity::Point { x, y });
        Ok(())
    }

    /// Adds a line between two existing points.
    pub fn add_line(&mut self, id: &str, start: &str, end: &str) -> Result<(), SketchError> {
        self.fresh(id)?;
        self.expect(start, Kind::Point)?;
        self.expect(end, Kind::Point)?;
        if start == end {
            return Err(SketchError::InvalidValue(
                "a line needs two different points".into(),
            ));
        }
        self.entities.insert(
            id.to_owned(),
            Entity::Line {
                start: start.to_owned(),
                end: end.to_owned(),
            },
        );
        Ok(())
    }

    /// Adds a circle about an existing point.
    pub fn add_circle(&mut self, id: &str, center: &str, radius: f64) -> Result<(), SketchError> {
        self.fresh(id)?;
        self.expect(center, Kind::Point)?;
        let radius = self.finite("radius", radius)?;
        if radius <= self.tolerance.resolution() {
            return Err(SketchError::InvalidValue(
                "radius must be larger than the resolution".into(),
            ));
        }
        self.entities.insert(
            id.to_owned(),
            Entity::Circle {
                center: center.to_owned(),
                radius,
            },
        );
        Ok(())
    }

    /// Adds a whole ellipse about an existing point, its larger radius
    /// `major` turned `angle` degrees anticlockwise from the X axis.
    pub fn add_ellipse(
        &mut self,
        id: &str,
        center: &str,
        major: f64,
        minor: f64,
        angle: f64,
    ) -> Result<(), SketchError> {
        self.fresh(id)?;
        self.expect(center, Kind::Point)?;
        let major = self.finite("major radius", major)?;
        let minor = self.finite("minor radius", minor)?;
        let angle = self.finite("angle", angle)?;
        if minor <= self.tolerance.resolution() {
            return Err(SketchError::InvalidValue(
                "an ellipse's radii must be larger than the resolution".into(),
            ));
        }
        if major < minor {
            return Err(SketchError::InvalidValue(
                "an ellipse's major radius is its larger one".into(),
            ));
        }
        self.entities.insert(
            id.to_owned(),
            Entity::Ellipse {
                center: center.to_owned(),
                major,
                minor,
                angle,
            },
        );
        Ok(())
    }

    /// Adds a smooth curve through existing points, in order: open, from
    /// the first to the last, or `closed`, running on to the first again.
    pub fn add_spline(
        &mut self,
        id: &str,
        through: &[&str],
        closed: bool,
    ) -> Result<(), SketchError> {
        self.add_spline_with_ends(id, through, closed, [None, None])
    }

    /// As [`Sketch::add_spline`], with the direction an open spline
    /// leaves its first point in, or arrives at its last in, or both:
    /// angles from the X axis, anticlockwise, in degrees.
    pub fn add_spline_with_ends(
        &mut self,
        id: &str,
        through: &[&str],
        closed: bool,
        ends: [Option<f64>; 2],
    ) -> Result<(), SketchError> {
        self.fresh(id)?;
        if closed && ends != [None, None] {
            return Err(SketchError::InvalidValue(
                "a closed spline has no ends to give a direction".into(),
            ));
        }
        for angle in ends.into_iter().flatten() {
            self.finite("angle", angle)?;
        }
        for p in through {
            self.expect(p, Kind::Point)?;
        }
        let least = if closed { 3 } else { 2 };
        if through.len() < least {
            return Err(SketchError::InvalidValue(format!(
                "{} spline needs {least} points or more",
                if closed { "a closed" } else { "a" }
            )));
        }
        for (i, p) in through.iter().enumerate() {
            if through[..i].contains(p) {
                return Err(SketchError::InvalidValue(format!(
                    "a spline passes through each of its points once; {p} is given twice"
                )));
            }
        }
        self.entities.insert(
            id.to_owned(),
            Entity::Spline {
                through: through.iter().map(|p| (*p).to_owned()).collect(),
                closed,
                ends,
            },
        );
        Ok(())
    }

    /// Adds an arc about `center`, anticlockwise from `start` to `end`.
    pub fn add_arc(
        &mut self,
        id: &str,
        center: &str,
        start: &str,
        end: &str,
    ) -> Result<(), SketchError> {
        self.fresh(id)?;
        for p in [center, start, end] {
            self.expect(p, Kind::Point)?;
        }
        if center == start || center == end || start == end {
            return Err(SketchError::InvalidValue(
                "an arc needs three different points".into(),
            ));
        }
        self.entities.insert(
            id.to_owned(),
            Entity::Arc {
                center: center.to_owned(),
                start: start.to_owned(),
                end: end.to_owned(),
            },
        );
        Ok(())
    }

    /// Adds a constraint. It takes effect at the next [`Sketch::solve`].
    pub fn constrain(&mut self, id: &str, constraint: Constraint) -> Result<(), SketchError> {
        self.fresh(id)?;
        for (entity, kind) in constraint.references() {
            self.expect(entity, kind)?;
        }
        if let Some(v) = constraint.value() {
            self.finite("a dimension", v)?;
            let negative_length = !constraint.is_angle() && v < 0.0;
            if negative_length {
                return Err(SketchError::InvalidValue(
                    "a length dimension cannot be negative".into(),
                ));
            }
        }
        if let Constraint::Fixed { at, .. } = constraint {
            self.finite("x", at[0])?;
            self.finite("y", at[1])?;
        }
        self.constraints.insert(id.to_owned(), constraint);
        Ok(())
    }

    /// Changes the value of a dimension. It takes effect at the next solve,
    /// which moves continuously from the old value to the new one.
    pub fn set_dimension(&mut self, id: &str, value: f64) -> Result<(), SketchError> {
        let value = self.finite("a dimension", value)?;
        let c = self
            .constraints
            .get_mut(id)
            .ok_or_else(|| SketchError::Unknown(id.to_owned()))?;
        if c.value().is_none() {
            return Err(SketchError::WrongKind {
                id: id.to_owned(),
                expected: "a dimension".into(),
            });
        }
        if !c.is_angle() && value < 0.0 {
            return Err(SketchError::InvalidValue(
                "a length dimension cannot be negative".into(),
            ));
        }
        c.set_value(value);
        Ok(())
    }

    /// Removes a constraint.
    pub fn remove_constraint(&mut self, id: &str) -> Result<Constraint, SketchError> {
        self.solved.remove(id);
        self.constraints
            .remove(id)
            .ok_or_else(|| SketchError::Unknown(id.to_owned()))
    }

    /// The entity with this identifier.
    pub fn entity(&self, id: &str) -> Option<&Entity> {
        self.entities.get(id)
    }

    /// The constraint with this identifier.
    pub fn constraint(&self, id: &str) -> Option<&Constraint> {
        self.constraints.get(id)
    }

    /// Every entity, in order of identifier.
    pub fn entities(&self) -> impl Iterator<Item = (&str, &Entity)> {
        self.entities.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Every constraint, in order of identifier.
    pub fn constraints(&self) -> impl Iterator<Item = (&str, &Constraint)> {
        self.constraints.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// The position of a point.
    pub fn point(&self, id: &str) -> Option<[f64; 2]> {
        match self.entities.get(id)? {
            Entity::Point { x, y } => Some([*x, *y]),
            _ => None,
        }
    }

    /// The radius of a circle or arc.
    pub fn radius(&self, id: &str) -> Option<f64> {
        match self.entities.get(id)? {
            Entity::Circle { radius, .. } => Some(*radius),
            Entity::Arc { center, start, .. } => {
                let [cx, cy] = self.point(center)?;
                let [sx, sy] = self.point(start)?;
                Some(mogambo_math::scalar::sqrt(
                    (sx - cx) * (sx - cx) + (sy - cy) * (sy - cy),
                ))
            }
            _ => None,
        }
    }

    /// The cubic pieces of a spline as it now lies, one from each of its
    /// points to the next. `None` if `id` is no spline, or if two of its
    /// points in a row have come to lie on one another.
    pub fn spline(&self, id: &str) -> Option<Vec<crate::Bezier>> {
        let Entity::Spline {
            through,
            closed,
            ends,
        } = self.entities.get(id)?
        else {
            return None;
        };
        let ends = ends.map(|angle| {
            angle.map(|degrees| {
                let (sin, cos) =
                    mogambo_math::scalar::sin_cos(mogambo_math::scalar::deg_to_rad(degrees));
                [cos, sin]
            })
        });
        let points: Vec<[f64; 2]> = through
            .iter()
            .map(|p| self.point(p))
            .collect::<Option<_>>()?;
        crate::spline_with_ends(&points, *closed, ends, self.tolerance.resolution())
    }

    /// The tolerance the sketch is solved to.
    pub fn tolerance(&self) -> &Tolerance {
        &self.tolerance
    }
}
