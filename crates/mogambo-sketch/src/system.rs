//! The system of equations behind a sketch.
//!
//! Each point contributes two unknowns and each circle its radius. Each
//! constraint contributes one or two equations, and each arc one, keeping
//! its end points at equal distance from its centre. Equations are written
//! over [`Dual`] numbers, so their derivatives are exact.

use std::collections::BTreeMap;

use mogambo_math::{Tolerance, scalar};

use crate::dual::{Dual, MAX_VARS};
use crate::model::{Constraint, Entity};

/// What an equation measures, which decides the residual it must reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Measure {
    Length,
    Angle,
}

impl Measure {
    /// The largest residual that counts as solved: far inside the model's
    /// resolution, so solved geometry meets the kernel's tolerance with room
    /// to spare.
    pub(crate) fn tolerance(self, tol: &Tolerance) -> f64 {
        match self {
            Self::Length => 1e-3 * tol.resolution(),
            Self::Angle => Tolerance::ANGULAR,
        }
    }
}

/// Where a group of equations comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    Constraint(String),
    Arc(String),
}

impl Source {
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Constraint(id) => id.clone(),
            Self::Arc(id) => format!("{id} (arc radius)"),
        }
    }
}

/// The equations of one constraint or arc.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub source: Source,
    /// The unknowns the equations involve, in the order the evaluation first
    /// touches them.
    pub locals: Vec<usize>,
    pub first: usize,
}

/// The unknowns, equations and structure of a sketch.
#[derive(Debug, Clone)]
pub(crate) struct System {
    pub values: Vec<f64>,
    points: BTreeMap<String, usize>,
    radii: BTreeMap<String, usize>,
    pub groups: Vec<Group>,
    /// For each equation, its group.
    pub equation_group: Vec<usize>,
    pub measures: Vec<Measure>,
}

struct Locals<'a> {
    values: &'a [f64],
    map: Vec<usize>,
}

impl Locals<'_> {
    fn var(&mut self, global: usize) -> Dual {
        let local = match self.map.iter().position(|&g| g == global) {
            Some(i) => i,
            None => {
                assert!(
                    self.map.len() < MAX_VARS,
                    "an equation involves too many unknowns"
                );
                self.map.push(global);
                self.map.len() - 1
            }
        };
        Dual::variable(self.values[global], local)
    }
}

type P = (Dual, Dual);

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: P, b: P) -> Dual {
    a.0 * b.1 - a.1 * b.0
}

fn dot(a: P, b: P) -> Dual {
    a.0 * b.0 + a.1 * b.1
}

fn norm(a: P) -> Dual {
    dot(a, a).sqrt()
}

impl System {
    pub(crate) fn build(
        entities: &BTreeMap<String, Entity>,
        constraints: &BTreeMap<String, Constraint>,
    ) -> Self {
        let mut values = Vec::new();
        let mut points = BTreeMap::new();
        let mut radii = BTreeMap::new();
        for (id, e) in entities {
            match e {
                Entity::Point { x, y } => {
                    points.insert(id.clone(), values.len());
                    values.extend([*x, *y]);
                }
                Entity::Circle { radius, .. } => {
                    radii.insert(id.clone(), values.len());
                    values.push(*radius);
                }
                Entity::Line { .. }
                | Entity::Arc { .. }
                | Entity::Ellipse { .. }
                | Entity::Spline { .. } => {}
            }
        }
        let mut system = Self {
            values,
            points,
            radii,
            groups: Vec::new(),
            equation_group: Vec::new(),
            measures: Vec::new(),
        };
        let sources = constraints
            .keys()
            .map(|id| Source::Constraint(id.clone()))
            .chain(
                entities
                    .iter()
                    .filter(|(_, e)| matches!(e, Entity::Arc { .. }))
                    .map(|(id, _)| Source::Arc(id.clone())),
            );
        for source in sources {
            let (residuals, locals) =
                system.evaluate(&source, entities, constraints, &system.values);
            let group = system.groups.len();
            system.groups.push(Group {
                source,
                locals,
                first: system.measures.len(),
            });
            for (_, m) in residuals {
                system.equation_group.push(group);
                system.measures.push(m);
            }
        }
        system
    }

    pub(crate) fn equations(&self) -> usize {
        self.measures.len()
    }

    /// The unknowns of an entity: a point's coordinates, a circle's centre
    /// and radius, a line's or an arc's points.
    pub(crate) fn entity_unknowns(
        &self,
        id: &str,
        entities: &BTreeMap<String, Entity>,
    ) -> Vec<usize> {
        let point = |p: &str| {
            let k = self.points[p];
            [k, k + 1]
        };
        match &entities[id] {
            Entity::Point { .. } => point(id).to_vec(),
            Entity::Line { start, end } => [point(start), point(end)].concat(),
            Entity::Circle { center, .. } => {
                let mut v = point(center).to_vec();
                v.push(self.radii[id]);
                v
            }
            Entity::Arc { center, start, end } => {
                [point(center), point(start), point(end)].concat()
            }
            Entity::Ellipse { center, .. } => point(center).to_vec(),
            Entity::Spline { through, .. } => through.iter().flat_map(|p| point(p)).collect(),
        }
    }

    /// Evaluates a group at `values`, returning its residuals and the
    /// unknowns they involve.
    pub(crate) fn evaluate(
        &self,
        source: &Source,
        entities: &BTreeMap<String, Entity>,
        constraints: &BTreeMap<String, Constraint>,
        values: &[f64],
    ) -> (Vec<(Dual, Measure)>, Vec<usize>) {
        let mut l = Locals {
            values,
            map: Vec::new(),
        };
        let residuals = match source {
            Source::Arc(id) => {
                let Entity::Arc { center, start, end } = &entities[id] else {
                    unreachable!("arc sources name arcs")
                };
                let c = self.point(&mut l, center);
                let s = self.point(&mut l, start);
                let e = self.point(&mut l, end);
                vec![(norm(sub(s, c)) - norm(sub(e, c)), Measure::Length)]
            }
            Source::Constraint(id) => self.constraint(&mut l, &constraints[id], entities),
        };
        (residuals, l.map)
    }

    fn point(&self, l: &mut Locals, id: &str) -> P {
        let k = self.points[id];
        (l.var(k), l.var(k + 1))
    }

    fn line(&self, l: &mut Locals, id: &str, entities: &BTreeMap<String, Entity>) -> (P, P) {
        let Entity::Line { start, end } = &entities[id] else {
            unreachable!("constraints are checked to refer to lines")
        };
        (self.point(l, start), self.point(l, end))
    }

    fn curve(&self, l: &mut Locals, id: &str, entities: &BTreeMap<String, Entity>) -> (P, Dual) {
        match &entities[id] {
            Entity::Circle { center, .. } => {
                let c = self.point(l, center);
                (c, l.var(self.radii[id]))
            }
            Entity::Arc { center, start, .. } => {
                let c = self.point(l, center);
                let s = self.point(l, start);
                (c, norm(sub(s, c)))
            }
            _ => unreachable!("constraints are checked to refer to curves"),
        }
    }

    fn constraint(
        &self,
        l: &mut Locals,
        c: &Constraint,
        ents: &BTreeMap<String, Entity>,
    ) -> Vec<(Dual, Measure)> {
        use Measure::{Angle, Length};
        let k = Dual::constant;
        // Signed distance from p to the line through s and e.
        let signed = |p: P, s: P, e: P| cross(sub(p, s), sub(e, s)) / norm(sub(e, s));
        match c {
            Constraint::Fixed { point, at } => {
                let p = self.point(l, point);
                vec![(p.0 - k(at[0]), Length), (p.1 - k(at[1]), Length)]
            }
            Constraint::Coincident { a, b } => {
                let (a, b) = (self.point(l, a), self.point(l, b));
                vec![(a.0 - b.0, Length), (a.1 - b.1, Length)]
            }
            Constraint::Horizontal { line } => {
                let (s, e) = self.line(l, line, ents);
                vec![(e.1 - s.1, Length)]
            }
            Constraint::Vertical { line } => {
                let (s, e) = self.line(l, line, ents);
                vec![(e.0 - s.0, Length)]
            }
            Constraint::Parallel { a, b } | Constraint::Perpendicular { a, b } => {
                let (s1, e1) = self.line(l, a, ents);
                let (s2, e2) = self.line(l, b, ents);
                let (d1, d2) = (sub(e1, s1), sub(e2, s2));
                let scale = norm(d1) * norm(d2);
                let r = if matches!(c, Constraint::Parallel { .. }) {
                    cross(d1, d2)
                } else {
                    dot(d1, d2)
                };
                vec![(r / scale, Angle)]
            }
            Constraint::EqualLength { a, b } => {
                let (s1, e1) = self.line(l, a, ents);
                let (s2, e2) = self.line(l, b, ents);
                vec![(norm(sub(e1, s1)) - norm(sub(e2, s2)), Length)]
            }
            Constraint::EqualRadius { a, b } => {
                let (_, r1) = self.curve(l, a, ents);
                let (_, r2) = self.curve(l, b, ents);
                vec![(r1 - r2, Length)]
            }
            Constraint::PointOnLine { point, line } => {
                let p = self.point(l, point);
                let (s, e) = self.line(l, line, ents);
                vec![(signed(p, s, e), Length)]
            }
            Constraint::PointOnCircle { point, curve } => {
                let p = self.point(l, point);
                let (c, r) = self.curve(l, curve, ents);
                vec![(norm(sub(p, c)) - r, Length)]
            }
            Constraint::Midpoint { point, line } => {
                let p = self.point(l, point);
                let (s, e) = self.line(l, line, ents);
                vec![
                    (p.0 - (s.0 + e.0) * 0.5, Length),
                    (p.1 - (s.1 + e.1) * 0.5, Length),
                ]
            }
            Constraint::Symmetric { a, b, about } => {
                let (pa, pb) = (self.point(l, a), self.point(l, b));
                let (s, e) = self.line(l, about, ents);
                let mid = ((pa.0 + pb.0) * 0.5, (pa.1 + pb.1) * 0.5);
                let d = sub(e, s);
                vec![
                    (signed(mid, s, e), Length),
                    (dot(sub(pb, pa), d) / norm(d), Length),
                ]
            }
            Constraint::Tangent { line, curve } => {
                let (s, e) = self.line(l, line, ents);
                let (c, r) = self.curve(l, curve, ents);
                vec![(signed(c, s, e).abs() - r, Length)]
            }
            Constraint::Distance { a, b, value } => {
                let (a, b) = (self.point(l, a), self.point(l, b));
                vec![(norm(sub(a, b)) - k(*value), Length)]
            }
            Constraint::PointLineDistance { point, line, value } => {
                let p = self.point(l, point);
                let (s, e) = self.line(l, line, ents);
                vec![(signed(p, s, e).abs() - k(*value), Length)]
            }
            Constraint::Radius { curve, value } => {
                let (_, r) = self.curve(l, curve, ents);
                vec![(r - k(*value), Length)]
            }
            Constraint::Diameter { curve, value } => {
                let (_, r) = self.curve(l, curve, ents);
                vec![(r * 2.0 - k(*value), Length)]
            }
            Constraint::Angle { a, b, degrees } => {
                let (s1, e1) = self.line(l, a, ents);
                let (s2, e2) = self.line(l, b, ents);
                let (d1, d2) = (sub(e1, s1), sub(e2, s2));
                let mut r =
                    Dual::atan2(cross(d1, d2), dot(d1, d2)) - k(scalar::deg_to_rad(*degrees));
                // The same angle, measured the short way round.
                let pi = scalar::PI;
                r.v %= 2.0 * pi;
                if r.v > pi {
                    r.v -= 2.0 * pi;
                } else if r.v <= -pi {
                    r.v += 2.0 * pi;
                }
                vec![(r, Angle)]
            }
        }
    }

    /// Writes solved values back into the entities.
    pub(crate) fn store(&self, entities: &mut BTreeMap<String, Entity>) {
        for (id, e) in entities.iter_mut() {
            match e {
                Entity::Point { x, y } => {
                    let k = self.points[id];
                    *x = self.values[k];
                    *y = self.values[k + 1];
                }
                Entity::Circle { radius, .. } => *radius = self.values[self.radii[id]],
                Entity::Line { .. }
                | Entity::Arc { .. }
                | Entity::Ellipse { .. }
                | Entity::Spline { .. } => {}
            }
        }
    }
}
