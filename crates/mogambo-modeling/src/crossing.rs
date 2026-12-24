//! Whether the curves of a profile cross or touch one another.
//!
//! The curves of a valid profile meet only at the sketch points they share
//! as ends. Anything else, a loop crossing itself, a hole cutting the outer
//! boundary, or a hole touching another, would make a body whose faces
//! intersect, so it is found here, before any body is built.

use mogambo_math::{Tolerance, scalar};

use crate::profile::Segment;

const TAU: f64 = 2.0 * scalar::PI;

/// A segment as a point set.
#[derive(Debug, Clone, Copy)]
enum Shape {
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    /// A circle, or the anticlockwise arc from `start` sweeping `sweep`.
    Round {
        c: [f64; 2],
        r: f64,
        arc: Option<(f64, f64)>,
    },
}

impl Shape {
    fn of(s: &Segment) -> Self {
        match s {
            Segment::Line { from, to, .. } => Self::Line { a: *from, b: *to },
            Segment::Arc {
                center,
                radius,
                from,
                to,
                ccw,
                ..
            } => {
                let (p, q) = if *ccw { (from, to) } else { (to, from) };
                let start = angle(*center, *p);
                Self::Round {
                    c: *center,
                    r: *radius,
                    arc: Some((start, Segment::arc_sweep(*center, *p, *q))),
                }
            }
            Segment::Circle { center, radius, .. } => Self::Round {
                c: *center,
                r: *radius,
                arc: None,
            },
            Segment::Ellipse { .. } | Segment::Spline { .. } => {
                unreachable!("ellipses and splines are left out of the exact check")
            }
        }
    }

    /// True if `p`, known to lie on the underlying line or circle, lies on
    /// the segment, within `tol`.
    fn holds(&self, p: [f64; 2], tol: f64) -> bool {
        match *self {
            Self::Line { a, b } => {
                let d = sub(b, a);
                let len2 = dot(d, d);
                let t = dot(sub(p, a), d) / len2;
                let slack = tol / scalar::sqrt(len2);
                (-slack..=1.0 + slack).contains(&t)
            }
            Self::Round { c, r, arc } => match arc {
                None => true,
                Some((start, sweep)) => {
                    let off = (angle(c, p) - start).rem_euclid(TAU);
                    let slack = tol / r;
                    off <= sweep + slack || off >= TAU - slack
                }
            },
        }
    }
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(a, b);
    scalar::sqrt(dot(d, d))
}

fn angle(c: [f64; 2], p: [f64; 2]) -> f64 {
    scalar::atan2(p[1] - c[1], p[0] - c[0])
}

/// Where the underlying curves of two shapes meet: isolated points, or
/// `None` if they coincide along a stretch (overlap).
fn meetings(s: Shape, t: Shape, tol: f64) -> Option<Vec<[f64; 2]>> {
    match (s, t) {
        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => {
            let (u, v) = (sub(b, a), sub(d, c));
            let cross = u[0] * v[1] - u[1] * v[0];
            let (lu, lv) = (scalar::sqrt(dot(u, u)), scalar::sqrt(dot(v, v)));
            let w = sub(c, a);
            if cross.abs() <= Tolerance::ANGULAR * lu * lv {
                // Parallel: they overlap if `c` lies on the line through `a`
                // and their projections share more than a point.
                let off = (u[0] * w[1] - u[1] * w[0]).abs() / lu;
                if off > tol {
                    return Some(Vec::new());
                }
                let t0 = dot(w, u) / lu;
                let t1 = dot(sub(d, a), u) / lu;
                let (lo, hi) = (t0.min(t1), t0.max(t1));
                let overlap = hi.min(lu) - lo.max(0.0);
                return if overlap > tol {
                    None
                } else if overlap >= -tol {
                    // They touch end to end.
                    let p = if (lo - lu).abs() <= tol || (hi - lu).abs() <= tol {
                        b
                    } else {
                        a
                    };
                    Some(vec![p])
                } else {
                    Some(Vec::new())
                };
            }
            let k = (w[0] * v[1] - w[1] * v[0]) / cross;
            Some(vec![[a[0] + u[0] * k, a[1] + u[1] * k]])
        }
        (Shape::Line { a, b }, Shape::Round { c, r, .. })
        | (Shape::Round { c, r, .. }, Shape::Line { a, b }) => {
            let u = sub(b, a);
            let lu = scalar::sqrt(dot(u, u));
            let dir = [u[0] / lu, u[1] / lu];
            let along = dot(sub(c, a), dir);
            let foot = [a[0] + dir[0] * along, a[1] + dir[1] * along];
            let d = dist(foot, c);
            if d > r + tol {
                Some(Vec::new())
            } else if d >= r - tol {
                Some(vec![foot])
            } else {
                let h = scalar::sqrt(r * r - d * d);
                Some(vec![
                    [foot[0] - dir[0] * h, foot[1] - dir[1] * h],
                    [foot[0] + dir[0] * h, foot[1] + dir[1] * h],
                ])
            }
        }
        (Shape::Round { c: c1, r: r1, .. }, Shape::Round { c: c2, r: r2, .. }) => {
            let d = dist(c1, c2);
            if d <= tol {
                // Concentric: the same circle overlaps, otherwise apart.
                return if (r1 - r2).abs() <= tol {
                    None
                } else {
                    Some(Vec::new())
                };
            }
            if d > r1 + r2 + tol || d < (r1 - r2).abs() - tol {
                return Some(Vec::new());
            }
            let e = [(c2[0] - c1[0]) / d, (c2[1] - c1[1]) / d];
            let a = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
            let h2 = r1 * r1 - a * a;
            let base = [c1[0] + e[0] * a, c1[1] + e[1] * a];
            if h2 <= 0.0 {
                return Some(vec![base]);
            }
            let h = scalar::sqrt(h2);
            Some(vec![
                [base[0] - e[1] * h, base[1] + e[0] * h],
                [base[0] + e[1] * h, base[1] - e[0] * h],
            ])
        }
    }
}

/// Ends of a segment, as sketch point identifiers and positions.
fn ends(s: &Segment) -> Vec<(&str, [f64; 2])> {
    match s {
        Segment::Line {
            from,
            to,
            from_point,
            to_point,
            ..
        }
        | Segment::Arc {
            from,
            to,
            from_point,
            to_point,
            ..
        } => vec![(from_point.as_str(), *from), (to_point.as_str(), *to)],
        Segment::Circle { .. } | Segment::Ellipse { .. } | Segment::Spline { .. } => Vec::new(),
    }
}

/// The first pair of segments, in the order given, that cross, touch or
/// overlap anywhere other than at a sketch point they share as ends.
pub(crate) fn first_crossing<'a>(segments: &[&'a Segment], tol: f64) -> Option<(&'a str, &'a str)> {
    // A spline is checked by walking it, and whatever it is checked
    // against, in short straight steps: a crossing is found, a bare touch
    // is not.
    for (i, s) in segments.iter().enumerate() {
        let Segment::Spline { closed, .. } = s else {
            continue;
        };
        let walked = s.polyline();
        if steps_cross(&walked, &walked, Some(*closed)) {
            return Some((s.id(), s.id()));
        }
        for (j, t) in segments.iter().enumerate() {
            if j == i || (j < i && matches!(t, Segment::Spline { .. })) {
                continue;
            }
            if steps_cross(&walked, &t.polyline(), None) {
                let (first, second) = if i < j { (s, t) } else { (t, s) };
                return Some((first.id(), second.id()));
            }
        }
    }
    // An ellipse is not checked against the others yet: so far it is
    // used only as a profile by itself.
    let segments: Vec<&'a Segment> = segments
        .iter()
        .copied()
        .filter(|s| !matches!(s, Segment::Ellipse { .. } | Segment::Spline { .. }))
        .collect();
    let shapes: Vec<Shape> = segments.iter().map(|s| Shape::of(s)).collect();
    for i in 0..segments.len() {
        for j in i + 1..segments.len() {
            let (s, t) = (shapes[i], shapes[j]);
            let shared: Vec<[f64; 2]> = ends(segments[i])
                .into_iter()
                .filter(|(id, _)| ends(segments[j]).iter().any(|(other, _)| other == id))
                .map(|(_, p)| p)
                .collect();
            let crosses = match meetings(s, t, tol) {
                // Overlapping along a stretch. Two different arcs of one
                // circle may still only meet at shared ends.
                None => overlaps(s, t, tol),
                Some(points) => points.into_iter().any(|p| {
                    s.holds(p, tol)
                        && t.holds(p, tol)
                        && !shared.iter().any(|&q| dist(p, q) <= tol * 10.0)
                }),
            };
            if crosses {
                return Some((segments[i].id(), segments[j].id()));
            }
        }
    }
    None
}

/// Whether a step of `a` crosses a step of `b` from one side to the
/// other. With `itself`, the two are one walk, whose neighbouring steps
/// are left out, the last and the first too when it is closed.
fn steps_cross(a: &[[f64; 2]], b: &[[f64; 2]], itself: Option<bool>) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let steps = a.len() - 1;
    for (i, s) in a.windows(2).enumerate() {
        for (j, t) in b.windows(2).enumerate() {
            if let Some(closed) = itself
                && (j <= i + 1 || (closed && i == 0 && j == steps - 1))
            {
                continue;
            }
            let across = side(t[0], t[1], s[0]) * side(t[0], t[1], s[1]) < 0.0;
            if across && side(s[0], s[1], t[0]) * side(s[0], s[1], t[1]) < 0.0 {
                return true;
            }
        }
    }
    false
}

/// Whether two shapes on the same line or circle share more than points.
fn overlaps(s: Shape, t: Shape, tol: f64) -> bool {
    match (s, t) {
        (
            Shape::Round {
                arc: Some((a0, sa)),
                r,
                c,
            },
            Shape::Round {
                arc: Some((b0, sb)),
                ..
            },
        ) => {
            // Test the midpoints of each arc against the other.
            let mid = |start: f64, sweep: f64| {
                let (sn, cs) = scalar::sin_cos(start + sweep / 2.0);
                [c[0] + r * cs, c[1] + r * sn]
            };
            t.holds(mid(a0, sa), tol) || s.holds(mid(b0, sb), tol)
        }
        // Lines along one line that share more than a point, or a circle
        // and anything on it, always overlap.
        _ => true,
    }
}
