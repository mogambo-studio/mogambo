//! Profiles: the closed regions of a sketch that features sweep.

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use mogambo_math::scalar;
use mogambo_sketch::{Entity, Sketch};

use crate::crossing::first_crossing;

const TAU: f64 = 2.0 * scalar::PI;

/// One curve of a profile loop, oriented in the direction the loop runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Segment {
    /// A straight segment from `from` to `to`.
    Line {
        /// The sketch line.
        id: String,
        /// Start of the segment in loop direction.
        from: [f64; 2],
        /// End of the segment in loop direction.
        to: [f64; 2],
        /// The sketch point at `from`.
        from_point: String,
        /// The sketch point at `to`.
        to_point: String,
    },
    /// A circular arc from `from` to `to`.
    Arc {
        /// The sketch arc.
        id: String,
        /// The centre.
        center: [f64; 2],
        /// The radius.
        radius: f64,
        /// Start of the arc in loop direction.
        from: [f64; 2],
        /// End of the arc in loop direction.
        to: [f64; 2],
        /// The sketch point at `from`.
        from_point: String,
        /// The sketch point at `to`.
        to_point: String,
        /// True if the loop runs anticlockwise around the centre here.
        ccw: bool,
    },
    /// A full circle, which is a loop by itself.
    Circle {
        /// The sketch circle.
        id: String,
        /// The centre.
        center: [f64; 2],
        /// The radius.
        radius: f64,
        /// True if the loop runs anticlockwise.
        ccw: bool,
    },
}

impl Segment {
    /// The sketch entity this segment comes from.
    pub fn id(&self) -> &str {
        match self {
            Self::Line { id, .. } | Self::Arc { id, .. } | Self::Circle { id, .. } => id,
        }
    }

    /// The sketch point where the segment starts, in loop direction. A full
    /// circle has none.
    pub fn from_point(&self) -> Option<&str> {
        match self {
            Self::Line { from_point, .. } | Self::Arc { from_point, .. } => Some(from_point),
            Self::Circle { .. } => None,
        }
    }

    /// The anticlockwise angle swept from `from` to `to` about the centre,
    /// in `(0, 2π)`.
    pub fn arc_sweep(center: [f64; 2], from: [f64; 2], to: [f64; 2]) -> f64 {
        let a0 = scalar::atan2(from[1] - center[1], from[0] - center[0]);
        let a1 = scalar::atan2(to[1] - center[1], to[0] - center[0]);
        let d = (a1 - a0).rem_euclid(TAU);
        if d == 0.0 { TAU } else { d }
    }

    fn reversed(&self) -> Self {
        match self.clone() {
            Self::Line {
                id,
                from,
                to,
                from_point,
                to_point,
            } => Self::Line {
                id,
                from: to,
                to: from,
                from_point: to_point,
                to_point: from_point,
            },
            Self::Arc {
                id,
                center,
                radius,
                from,
                to,
                from_point,
                to_point,
                ccw,
            } => Self::Arc {
                id,
                center,
                radius,
                from: to,
                to: from,
                from_point: to_point,
                to_point: from_point,
                ccw: !ccw,
            },
            Self::Circle {
                id,
                center,
                radius,
                ccw,
            } => Self::Circle {
                id,
                center,
                radius,
                ccw: !ccw,
            },
        }
    }

    fn mirrored(&self) -> Self {
        let m = |p: [f64; 2]| [p[0], -p[1]];
        match self.clone() {
            Self::Line {
                id,
                from,
                to,
                from_point,
                to_point,
            } => Self::Line {
                id,
                from: m(from),
                to: m(to),
                from_point,
                to_point,
            },
            Self::Arc {
                id,
                center,
                radius,
                from,
                to,
                from_point,
                to_point,
                ccw,
            } => Self::Arc {
                id,
                center: m(center),
                radius,
                from: m(from),
                to: m(to),
                from_point,
                to_point,
                ccw: !ccw,
            },
            Self::Circle {
                id,
                center,
                radius,
                ccw,
            } => Self::Circle {
                id,
                center: m(center),
                radius,
                ccw: !ccw,
            },
        }
    }

    /// Twice the signed area this segment contributes to its loop, by
    /// Green's theorem.
    fn double_area(&self) -> f64 {
        let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
        match self {
            Self::Line { from, to, .. } => cross(*from, *to),
            Self::Arc {
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let sweep = Self::arc_sweep(*center, *from, *to);
                let signed = if *ccw { sweep } else { sweep - TAU };
                let chord = [to[0] - from[0], to[1] - from[1]];
                cross(*center, chord) + radius * radius * signed
            }
            Self::Circle { radius, ccw, .. } => {
                let a = TAU * radius * radius;
                if *ccw { a } else { -a }
            }
        }
    }

    /// Points along the segment in loop direction, excluding its end.
    fn samples(&self) -> Vec<[f64; 2]> {
        let around = |center: [f64; 2], radius: f64, start: f64, sweep: f64, n: usize| {
            (0..n)
                .map(|i| {
                    let (s, c) = scalar::sin_cos(start + sweep * i as f64 / n as f64);
                    [center[0] + radius * c, center[1] + radius * s]
                })
                .collect::<Vec<_>>()
        };
        match self {
            Self::Line { from, .. } => vec![*from],
            Self::Arc {
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let start = scalar::atan2(from[1] - center[1], from[0] - center[0]);
                let sweep = Self::arc_sweep(*center, *from, *to);
                let signed = if *ccw { sweep } else { sweep - TAU };
                around(*center, *radius, start, signed, 16)
            }
            Self::Circle {
                center,
                radius,
                ccw,
                ..
            } => around(*center, *radius, 0.0, if *ccw { TAU } else { -TAU }, 32),
        }
    }
}

/// A closed chain of segments, each starting where the previous one ends.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileLoop {
    /// The segments, in loop order.
    pub segments: Vec<Segment>,
}

impl ProfileLoop {
    /// The signed area: positive if the loop runs anticlockwise.
    pub fn area(&self) -> f64 {
        0.5 * self.segments.iter().map(Segment::double_area).sum::<f64>()
    }

    fn reversed(&self) -> Self {
        Self {
            segments: self.segments.iter().rev().map(Segment::reversed).collect(),
        }
    }

    fn polygon(&self) -> Vec<[f64; 2]> {
        self.segments.iter().flat_map(Segment::samples).collect()
    }
}

/// A region to sweep: an outer loop running anticlockwise and hole loops
/// running clockwise, so the region is always to the left of every loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// The outer boundary.
    pub outer: ProfileLoop,
    /// The holes.
    pub holes: Vec<ProfileLoop>,
}

impl Profile {
    /// The profile reflected in the sketch's X axis, still oriented with the
    /// region on the left. Used to sweep towards negative Z.
    pub fn mirrored(&self) -> Self {
        let flip = |l: &ProfileLoop| {
            ProfileLoop {
                segments: l.segments.iter().map(Segment::mirrored).collect(),
            }
            .reversed()
        };
        Self {
            outer: flip(&self.outer),
            holes: self.holes.iter().map(flip).collect(),
        }
    }

    /// Every loop: the outer one first.
    pub fn loops(&self) -> impl Iterator<Item = &ProfileLoop> {
        core::iter::once(&self.outer).chain(&self.holes)
    }

    /// The enclosed area.
    pub fn area(&self) -> f64 {
        self.loops().map(ProfileLoop::area).sum()
    }
}

/// Why a sketch does not form a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// The sketch has no lines, arcs or circles.
    Empty,
    /// A point ends only one curve, so the outline is not closed.
    Open(String),
    /// More than two curves meet at a point.
    Branching(String),
    /// The loops do not form a single region with holes.
    SeparateRegions(usize),
    /// A loop lies inside a hole.
    Island(String),
    /// Two curves cross, touch or overlap other than at a point they share
    /// as ends.
    Crossing(String, String),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "the sketch has no lines, arcs or circles"),
            Self::Open(p) => write!(
                f,
                "the outline is open at point {p}: it ends only one curve; connect it or remove it"
            ),
            Self::Branching(p) => write!(
                f,
                "more than two curves meet at point {p}; a profile's outline must not branch"
            ),
            Self::SeparateRegions(n) => write!(
                f,
                "the sketch forms {n} separate regions; one region with holes is supported"
            ),
            Self::Island(id) => write!(
                f,
                "the loop through {id} lies inside a hole; islands are not supported yet"
            ),
            Self::Crossing(a, b) => write!(
                f,
                "{a} and {b} cross or touch; curves of a profile may meet only at shared end points"
            ),
        }
    }
}

impl std::error::Error for ProfileError {}

fn inside(point: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = polygon.len();
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a[1] > point[1]) != (b[1] > point[1]) {
            let x = a[0] + (point[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if point[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Finds the profile formed by every line, arc and circle of a solved sketch.
pub fn profile(sketch: &Sketch) -> Result<Profile, ProfileError> {
    let point = |id: &str| sketch.point(id).expect("sketch references are checked");

    // Forward-oriented open segments, and full circles.
    let mut open: Vec<Segment> = Vec::new();
    let mut loops: Vec<ProfileLoop> = Vec::new();
    for (id, e) in sketch.entities() {
        match e {
            Entity::Line { start, end } => open.push(Segment::Line {
                id: id.to_owned(),
                from: point(start),
                to: point(end),
                from_point: start.clone(),
                to_point: end.clone(),
            }),
            Entity::Arc { center, start, end } => open.push(Segment::Arc {
                id: id.to_owned(),
                center: point(center),
                radius: sketch.radius(id).expect("arcs have radii"),
                from: point(start),
                to: point(end),
                from_point: start.clone(),
                to_point: end.clone(),
                ccw: true,
            }),
            Entity::Circle { center, radius } => loops.push(ProfileLoop {
                segments: vec![Segment::Circle {
                    id: id.to_owned(),
                    center: point(center),
                    radius: *radius,
                    ccw: true,
                }],
            }),
            Entity::Point { .. } => {}
        }
    }
    if open.is_empty() && loops.is_empty() {
        return Err(ProfileError::Empty);
    }

    let ends = |s: &Segment| -> (String, String) {
        match s {
            Segment::Line {
                from_point,
                to_point,
                ..
            }
            | Segment::Arc {
                from_point,
                to_point,
                ..
            } => (from_point.clone(), to_point.clone()),
            Segment::Circle { .. } => unreachable!("circles are not open segments"),
        }
    };
    let mut at: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, s) in open.iter().enumerate() {
        let (a, b) = ends(s);
        at.entry(a).or_default().push(i);
        at.entry(b).or_default().push(i);
    }
    for (p, uses) in &at {
        match uses.len() {
            2 => {}
            1 => return Err(ProfileError::Open(p.clone())),
            _ => return Err(ProfileError::Branching(p.clone())),
        }
    }

    let mut used = BTreeSet::new();
    for first in 0..open.len() {
        if used.contains(&first) {
            continue;
        }
        let mut segments = Vec::new();
        let mut current = first;
        let mut forward = true;
        loop {
            used.insert(current);
            let s = if forward {
                open[current].clone()
            } else {
                open[current].reversed()
            };
            let (_, next_point) = ends(&s);
            segments.push(s);
            let uses = &at[&next_point];
            let next = if uses[0] == current { uses[1] } else { uses[0] };
            if next == first {
                break;
            }
            forward = ends(&open[next]).0 == next_point;
            current = next;
        }
        loops.push(ProfileLoop { segments });
    }

    let all: Vec<&Segment> = loops.iter().flat_map(|l| &l.segments).collect();
    if let Some((a, b)) = first_crossing(&all, sketch.tolerance().resolution()) {
        return Err(ProfileError::Crossing(a.to_owned(), b.to_owned()));
    }

    // The loop of largest area is the outer boundary; the rest must be holes
    // directly inside it.
    let outer_index = loops.iter().enumerate().fold(0, |best, (i, l)| {
        if l.area().abs() > loops[best].area().abs() {
            i
        } else {
            best
        }
    });
    let outer = loops.remove(outer_index);
    let outer_polygon = outer.polygon();
    let polygons: Vec<Vec<[f64; 2]>> = loops.iter().map(ProfileLoop::polygon).collect();
    let mut separate = 1;
    for (i, l) in loops.iter().enumerate() {
        let probe = polygons[i][0];
        if !inside(probe, &outer_polygon) {
            separate += 1;
            continue;
        }
        for (j, other) in polygons.iter().enumerate() {
            if i != j && inside(probe, other) {
                return Err(ProfileError::Island(l.segments[0].id().to_owned()));
            }
        }
    }
    if separate > 1 {
        return Err(ProfileError::SeparateRegions(separate));
    }

    let outer = if outer.area() < 0.0 {
        outer.reversed()
    } else {
        outer
    };
    let holes = loops
        .into_iter()
        .map(|l| if l.area() > 0.0 { l.reversed() } else { l })
        .collect();
    Ok(Profile { outer, holes })
}
