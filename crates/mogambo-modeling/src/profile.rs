//! Profiles: the closed regions of a sketch that features sweep.

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use mogambo_math::scalar;
use mogambo_sketch::{Bezier, Entity, Sketch, bezier_point};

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
    /// A whole ellipse, which is a loop by itself.
    Ellipse {
        /// The sketch ellipse.
        id: String,
        /// The centre.
        center: [f64; 2],
        /// The larger radius.
        major: f64,
        /// The smaller radius.
        minor: f64,
        /// The angle of the larger radius from the X axis, in degrees.
        angle: f64,
        /// True if the loop runs anticlockwise.
        ccw: bool,
    },
    /// A smooth curve through points: between two of them, or closed, when
    /// it is a loop by itself.
    Spline {
        /// The sketch spline.
        id: String,
        /// Its cubic pieces, in loop direction.
        pieces: Vec<Bezier>,
        /// The sketch point it starts at.
        from_point: String,
        /// The sketch point it ends at: the same one if it is closed.
        to_point: String,
        /// True if it runs on from its last point to its first.
        closed: bool,
    },
}

/// Twice the signed area a cubic piece contributes to its loop: the sum of
/// `x dy - y dx` along it, a polynomial of the fifth degree, which three
/// Gauss points sum exactly.
fn bezier_double_area(b: &Bezier) -> f64 {
    let half = 0.5 * scalar::sqrt(0.6);
    let mut sum = 0.0;
    for (t, w) in [
        (0.5 - half, 5.0 / 18.0),
        (0.5, 8.0 / 18.0),
        (0.5 + half, 5.0 / 18.0),
    ] {
        let s = 1.0 - t;
        let p = bezier_point(b, t);
        let d = |k: usize| {
            3.0 * (s * s * (b[1][k] - b[0][k])
                + 2.0 * s * t * (b[2][k] - b[1][k])
                + t * t * (b[3][k] - b[2][k]))
        };
        sum += w * (p[0] * d(1) - p[1] * d(0));
    }
    sum
}

impl Segment {
    /// The sketch entity this segment comes from.
    pub fn id(&self) -> &str {
        match self {
            Self::Line { id, .. }
            | Self::Arc { id, .. }
            | Self::Circle { id, .. }
            | Self::Ellipse { id, .. }
            | Self::Spline { id, .. } => id,
        }
    }

    /// The sketch point where the segment starts, in loop direction. A full
    /// circle has none.
    pub fn from_point(&self) -> Option<&str> {
        match self {
            Self::Line { from_point, .. }
            | Self::Arc { from_point, .. }
            | Self::Spline {
                from_point,
                closed: false,
                ..
            } => Some(from_point),
            Self::Circle { .. } | Self::Ellipse { .. } | Self::Spline { .. } => None,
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
            Self::Ellipse {
                id,
                center,
                major,
                minor,
                angle,
                ccw,
            } => Self::Ellipse {
                id,
                center,
                major,
                minor,
                angle,
                ccw: !ccw,
            },
            Self::Spline {
                id,
                pieces,
                from_point,
                to_point,
                closed,
            } => Self::Spline {
                id,
                pieces: pieces
                    .iter()
                    .rev()
                    .map(|b| [b[3], b[2], b[1], b[0]])
                    .collect(),
                from_point: to_point,
                to_point: from_point,
                closed,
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
            Self::Ellipse {
                id,
                center,
                major,
                minor,
                angle,
                ccw,
            } => Self::Ellipse {
                id,
                center: m(center),
                major,
                minor,
                angle: -angle,
                ccw: !ccw,
            },
            Self::Spline {
                id,
                pieces,
                from_point,
                to_point,
                closed,
            } => Self::Spline {
                id,
                pieces: pieces.iter().map(|b| b.map(m)).collect(),
                from_point,
                to_point,
                closed,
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
            Self::Ellipse {
                major, minor, ccw, ..
            } => {
                let a = TAU * major * minor;
                if *ccw { a } else { -a }
            }
            Self::Spline { pieces, .. } => pieces.iter().map(bezier_double_area).sum(),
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
            Self::Ellipse {
                center,
                major,
                minor,
                angle,
                ccw,
                ..
            } => {
                let (sin, cos) = scalar::sin_cos(scalar::deg_to_rad(*angle));
                let way = if *ccw { TAU } else { -TAU };
                (0..32)
                    .map(|i| {
                        let (s, c) = scalar::sin_cos(way * i as f64 / 32.0);
                        let (x, y) = (major * c, minor * s);
                        [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
                    })
                    .collect()
            }
            Self::Spline { pieces, .. } => pieces
                .iter()
                .flat_map(|b| (0..16).map(move |k| bezier_point(b, k as f64 / 16.0)))
                .collect(),
        }
    }

    /// The segment walked in short straight steps, its end included.
    pub(crate) fn polyline(&self) -> Vec<[f64; 2]> {
        let mut points = self.samples();
        points.push(match self {
            Self::Line { to, .. } | Self::Arc { to, .. } => *to,
            Self::Circle { .. } | Self::Ellipse { .. } => points[0],
            Self::Spline { pieces, .. } => pieces[pieces.len() - 1][3],
        });
        points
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
    /// Two curves cross, touch or overlap other than at a point they share
    /// as ends.
    Crossing(String, String),
    /// Two points in a row of a spline lie on one another.
    Spline(String),
    /// A curve ends at a point a spline passes through between its ends.
    Joined(String, String),
    /// Which outline lies inside which could not be told: carries a curve
    /// of the outline in question.
    Nesting(String),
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
            Self::Nesting(c) => write!(
                f,
                "the outline through {c} could not be told to lie inside or outside the others; outlines that touch or nearly touch are the usual cause"
            ),
            Self::Joined(s, p) => write!(
                f,
                "a curve ends at point {p}, which the spline {s} passes through between its ends; end the spline there, or the curve elsewhere"
            ),
            Self::Spline(s) => write!(
                f,
                "two points in a row of the spline {s} lie on one another; move them apart"
            ),
            Self::Crossing(a, b) if a == b => {
                write!(f, "{a} crosses itself; a profile's outline may not cross")
            }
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

/// Finds the regions formed by every line, arc and circle of a solved
/// sketch: each an outer loop with the holes directly inside it. A loop
/// inside a hole starts a region of its own (an island).
pub fn profiles(sketch: &Sketch) -> Result<Vec<Profile>, ProfileError> {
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
            Entity::Ellipse {
                center,
                major,
                minor,
                angle,
            } => loops.push(ProfileLoop {
                segments: vec![Segment::Ellipse {
                    id: id.to_owned(),
                    center: point(center),
                    major: *major,
                    minor: *minor,
                    angle: *angle,
                    ccw: true,
                }],
            }),
            Entity::Spline {
                through, closed, ..
            } => {
                let pieces = sketch
                    .spline(id)
                    .ok_or_else(|| ProfileError::Spline(id.to_owned()))?;
                let last = if *closed { 0 } else { through.len() - 1 };
                let s = Segment::Spline {
                    id: id.to_owned(),
                    pieces,
                    from_point: through[0].clone(),
                    to_point: through[last].clone(),
                    closed: *closed,
                };
                if *closed {
                    loops.push(ProfileLoop { segments: vec![s] });
                } else {
                    open.push(s);
                }
            }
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
            }
            | Segment::Spline {
                from_point,
                to_point,
                closed: false,
                ..
            } => (from_point.clone(), to_point.clone()),
            Segment::Circle { .. } | Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("circles, ellipses and closed splines are not open segments")
            }
        }
    };
    let mut at: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, s) in open.iter().enumerate() {
        let (a, b) = ends(s);
        at.entry(a).or_default().push(i);
        at.entry(b).or_default().push(i);
    }
    // A spline's points between its ends are no place for a curve to end.
    for (id, e) in sketch.entities() {
        if let Entity::Spline {
            through, closed, ..
        } = e
        {
            let inner = if *closed {
                &through[..]
            } else {
                &through[1..through.len() - 1]
            };
            if let Some(p) = inner.iter().find(|p| at.contains_key(*p)) {
                return Err(ProfileError::Joined(id.to_owned(), p.clone()));
            }
        }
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

    // Loops nest: a loop inside an even number of others bounds material
    // on its inside and starts a region; one inside an odd number is a hole
    // in the region of the loop directly around it.
    let polygons: Vec<Vec<[f64; 2]>> = loops.iter().map(ProfileLoop::polygon).collect();
    let around: Vec<Vec<usize>> = (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|&j| j != i && inside(polygons[i][0], &polygons[j]))
                .collect()
        })
        .collect();
    let depth = |i: usize| around[i].len();
    let mut regions: Vec<(usize, Vec<usize>)> = (0..loops.len())
        .filter(|&i| depth(i) % 2 == 0)
        .map(|i| (i, Vec::new()))
        .collect();
    for i in (0..loops.len()).filter(|&i| depth(i) % 2 == 1) {
        // The loop directly around a hole is the one around it that is
        // itself inside all the others.
        let parent = around[i]
            .iter()
            .copied()
            .find(|&j| depth(j) + 1 == depth(i))
            .ok_or_else(|| ProfileError::Nesting(loops[i].segments[0].id().to_owned()))?;
        if let Some(region) = regions.iter_mut().find(|r| r.0 == parent) {
            region.1.push(i);
        }
    }
    let orient = |l: &ProfileLoop, ccw: bool| {
        if (l.area() > 0.0) == ccw {
            l.clone()
        } else {
            l.reversed()
        }
    };
    Ok(regions
        .into_iter()
        .map(|(outer, holes)| Profile {
            outer: orient(&loops[outer], true),
            holes: holes.iter().map(|&h| orient(&loops[h], false)).collect(),
        })
        .collect())
}
