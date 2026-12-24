//! Offsetting a sketch's profile inward, exactly (record 0017).
//!
//! A profile's loops keep their region on the left, so moving each segment
//! to its left by a distance moves it inward: a line moves parallel to
//! itself, an arc or circle changes its radius about the same centre.
//! Neighbouring segments are then joined again where they meet: at the
//! moved joint where they were tangent, otherwise at the intersection of
//! the moved curves nearest it. Holes grow, so walls form around them.
//!
//! Lines and arcs offset to lines and arcs, so whatever is made from the
//! offset profile stays exact. The new sketch's curves keep the names of
//! the curves they follow, so an inner wall is named after the outer one.

use mogambo_sketch::Sketch;

use crate::profile::{ProfileLoop, Segment, profiles};

type P2 = [f64; 2];

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}
fn len(a: P2) -> f64 {
    mogambo_math::scalar::sqrt(a[0] * a[0] + a[1] * a[1])
}
fn dist(a: P2, b: P2) -> f64 {
    len(sub(a, b))
}

/// A segment moved to its left.
#[derive(Clone, Copy)]
enum Moved {
    Line { a: P2, b: P2 },
    Arc { c: P2, r: f64, ccw: bool },
}

/// The curve of `s` moved left by `d`, and its moved start and end.
fn moved(s: &Segment, d: f64) -> Result<(Moved, P2, P2), String> {
    match s {
        Segment::Ellipse { .. } => Err(String::from("an ellipse is not offset yet")),
        Segment::Spline { .. } => Err(String::from("a spline is not offset yet")),
        Segment::Line { from, to, .. } => {
            let dir = sub(*to, *from);
            let l = len(dir);
            let left = [-dir[1] / l * d, dir[0] / l * d];
            let (a, b) = (add(*from, left), add(*to, left));
            Ok((Moved::Line { a, b }, a, b))
        }
        Segment::Arc {
            center,
            radius,
            from,
            to,
            ccw,
            ..
        } => {
            // Left of an anticlockwise arc is towards its centre.
            let r = if *ccw { radius - d } else { radius + d };
            if r <= 0.0 {
                return Err(String::from("the wall is thicker than an arc's radius"));
            }
            let on = |p: P2| add(*center, scale(sub(p, *center), r / radius));
            Ok((
                Moved::Arc {
                    c: *center,
                    r,
                    ccw: *ccw,
                },
                on(*from),
                on(*to),
            ))
        }
        Segment::Circle { .. } => unreachable!("circles are loops of their own"),
    }
}

/// Where two moved curves meet, nearest `near`.
fn meet(a: Moved, b: Moved, near: P2) -> Option<P2> {
    let mut found: Vec<P2> = Vec::new();
    match (a, b) {
        (Moved::Line { a: p, b: q }, Moved::Line { a: r, b: s }) => {
            let (d1, d2) = (sub(q, p), sub(s, r));
            let den = d1[0] * d2[1] - d1[1] * d2[0];
            if den.abs() > 1e-12 * len(d1) * len(d2) {
                let t = ((r[0] - p[0]) * d2[1] - (r[1] - p[1]) * d2[0]) / den;
                found.push(add(p, scale(d1, t)));
            }
        }
        (Moved::Line { a: p, b: q }, Moved::Arc { c, r, .. })
        | (Moved::Arc { c, r, .. }, Moved::Line { a: p, b: q }) => {
            let d = sub(q, p);
            let l = len(d);
            let u = scale(d, 1.0 / l);
            let w = sub(p, c);
            let bq = w[0] * u[0] + w[1] * u[1];
            let disc = bq * bq - (w[0] * w[0] + w[1] * w[1] - r * r);
            if disc >= 0.0 {
                let root = mogambo_math::scalar::sqrt(disc);
                for t in [-bq - root, -bq + root] {
                    found.push(add(p, scale(u, t)));
                }
            }
        }
        (Moved::Arc { c: c1, r: r1, .. }, Moved::Arc { c: c2, r: r2, .. }) => {
            let d = dist(c1, c2);
            if d > 0.0 && d <= r1 + r2 && d >= (r1 - r2).abs() {
                let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
                let h = mogambo_math::scalar::sqrt((r1 * r1 - a * a).max(0.0));
                let u = scale(sub(c2, c1), 1.0 / d);
                let m = add(c1, scale(u, a));
                found.push(add(m, [-u[1] * h, u[0] * h]));
                found.push(add(m, [u[1] * h, -u[0] * h]));
            }
        }
    }
    found
        .into_iter()
        .min_by(|x, y| dist(*x, near).total_cmp(&dist(*y, near)))
}

/// The sketch of every profile in `sketch` moved inward by `d`.
pub fn offset_sketch(sketch: &Sketch, d: f64) -> Result<Sketch, String> {
    offset_sketch_each(sketch, &|_| d)
}

/// The sketch of every profile in `sketch` with each curve moved inward by
/// `d` of the curve's name: zero leaves it in place, a negative distance
/// moves it outward.
pub fn offset_sketch_each(sketch: &Sketch, d: &dyn Fn(&str) -> f64) -> Result<Sketch, String> {
    let tol = *sketch.tolerance();
    let mut out = Sketch::new(tol);
    let profiles = profiles(sketch).map_err(|e| e.to_string())?;
    let mut n = 0usize;
    for profile in &profiles {
        for lp in core::iter::once(&profile.outer).chain(&profile.holes) {
            n += 1;
            offset_loop(&mut out, lp, d, n)?;
        }
    }
    Ok(out)
}

/// The profile of a revolution's hollow: each curve moved inward by
/// `thickness`, except lines on the axis `origin` + t·`direction`, which
/// make no face and stay, and the curve `open`, whose face is to be removed
/// and which moves outward past it.
pub fn shell_revolved_profile(
    sketch: &Sketch,
    origin: [f64; 2],
    direction: [f64; 2],
    thickness: f64,
    open: Option<&str>,
) -> Result<Sketch, String> {
    let tol = sketch.tolerance().resolution();
    let dl = len(direction);
    if dl == 0.0 {
        return Err(String::from("the axis has no direction"));
    }
    let off_axis = |p: P2| {
        let v = sub(p, origin);
        (v[0] * direction[1] - v[1] * direction[0]).abs() / dl
    };
    let profiles = profiles(sketch).map_err(|e| e.to_string())?;
    let mut on_axis = std::collections::BTreeSet::new();
    let mut known = std::collections::BTreeSet::new();
    for profile in &profiles {
        for lp in core::iter::once(&profile.outer).chain(&profile.holes) {
            for s in &lp.segments {
                match s {
                    Segment::Line { id, from, to, .. } => {
                        known.insert(id.clone());
                        if off_axis(*from) <= tol && off_axis(*to) <= tol {
                            on_axis.insert(id.clone());
                        }
                    }
                    Segment::Arc { id, .. }
                    | Segment::Circle { id, .. }
                    | Segment::Ellipse { id, .. }
                    | Segment::Spline { id, .. } => {
                        known.insert(id.clone());
                    }
                }
            }
        }
    }
    if let Some(o) = open {
        if !known.contains(o) {
            return Err(format!("the profile has no curve {o} to open"));
        }
        if on_axis.contains(o) {
            return Err(format!("{o} lies on the axis, so it makes no face to open"));
        }
    }
    offset_sketch_each(sketch, &|id| {
        if on_axis.contains(id) {
            0.0
        } else if Some(id) == open {
            -thickness
        } else {
            thickness
        }
    })
}

fn offset_loop(
    out: &mut Sketch,
    lp: &ProfileLoop,
    d: &dyn Fn(&str) -> f64,
    n: usize,
) -> Result<(), String> {
    let fail = |e: mogambo_sketch::SketchError| e.to_string();
    if let [
        Segment::Circle {
            id,
            center,
            radius,
            ccw,
        },
    ] = &lp.segments[..]
    {
        let d = d(id);
        let r = if *ccw { radius - d } else { radius + d };
        if r <= 0.0 {
            return Err(String::from("the wall is thicker than a circle's radius"));
        }
        let c = format!("c{n}");
        out.add_point(&c, center[0], center[1]).map_err(fail)?;
        out.add_circle(id, &c, r).map_err(fail)?;
        return Ok(());
    }
    let moves: Vec<(Moved, P2, P2)> = lp
        .segments
        .iter()
        .map(|s| moved(s, d(s.id())))
        .collect::<Result<_, _>>()?;
    let k = moves.len();
    // The joint before each segment: where it meets the one before.
    let mut joints = Vec::with_capacity(k);
    for i in 0..k {
        let (prev, _, prev_end) = moves[(i + k - 1) % k];
        let (this, this_start, _) = moves[i];
        let joint = if dist(prev_end, this_start) <= 1e-9 * (1.0 + len(this_start)) {
            this_start
        } else {
            meet(prev, this, this_start).ok_or_else(|| {
                String::from("the walls cannot be joined at a corner; the shell is too thick here")
            })?
        };
        joints.push(joint);
    }
    // A straight side moved in past the side across from it comes out
    // running backwards between its two new corners: the outline has
    // passed through itself, and there is nothing left inside it there.
    for i in 0..k {
        if let Moved::Line { a, b } = moves[i].0 {
            let (was, is) = (sub(b, a), sub(joints[(i + 1) % k], joints[i]));
            let along = was[0] * is[0] + was[1] * is[1];
            if along <= 1e-9 * len(was) * len(was) {
                return Err(format!(
                    "the wall is as thick as the part is narrow at {}, or thicker: nothing is left inside it there",
                    lp.segments[i].id()
                ));
            }
        }
    }
    for (i, j) in joints.iter().enumerate() {
        out.add_point(&format!("j{n}.{i}"), j[0], j[1])
            .map_err(fail)?;
    }
    for i in 0..k {
        let (a, b) = (format!("j{n}.{i}"), format!("j{n}.{}", (i + 1) % k));
        let id = lp.segments[i].id().to_owned();
        match moves[i].0 {
            Moved::Line { .. } => out.add_line(&id, &a, &b).map_err(fail)?,
            Moved::Arc { c, ccw, .. } => {
                let cn = format!("c{n}.{i}");
                out.add_point(&cn, c[0], c[1]).map_err(fail)?;
                if ccw {
                    out.add_arc(&id, &cn, &a, &b).map_err(fail)?;
                } else {
                    out.add_arc(&id, &cn, &b, &a).map_err(fail)?;
                }
            }
        }
    }
    Ok(())
}
