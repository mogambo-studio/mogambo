//! Trimming and offsetting sketch curves, by editing the document's text.
//!
//! Both work on the sketch as solved, read from a build of the document,
//! and write what they make as statements with constraints, so the result
//! follows later edits: a trimmed end stays on the curve that cut it, and
//! an offset line stays parallel to its original at the distance given.

use std::collections::{BTreeMap, BTreeSet};

use mogambo_document::{Files, SketchStmt};

use crate::sketching::{Namer, find, names, number, parse, uses};

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P) -> f64 {
    dot(a, a).sqrt()
}
fn dist(a: P, b: P) -> f64 {
    norm(sub(a, b))
}

/// Increases with the angle of `v` from +x, over [0, 4): orders directions
/// without trigonometry, which is not the same on every platform.
fn pseudo_angle(v: P) -> f64 {
    let s = v[0].abs() + v[1].abs();
    if s == 0.0 {
        return 0.0;
    }
    let r = v[0] / s;
    if v[1] >= 0.0 { 1.0 - r } else { 3.0 + r }
}

/// How far round anticlockwise `v` lies from `from`, in [0, 4).
fn turn(from: P, v: P) -> f64 {
    (pseudo_angle(v) - pseudo_angle(from)).rem_euclid(4.0)
}

/// A curve as solved.
#[derive(Debug, Clone, Copy)]
enum Geo {
    Line {
        a: P,
        b: P,
    },
    Circle {
        c: P,
        r: f64,
    },
    /// Anticlockwise from `f` to `t` about `c`.
    Arc {
        c: P,
        r: f64,
        f: P,
        t: P,
    },
}

/// A curve of the sketch: its name, the points it is drawn on, where it
/// is, and the line of its statement.
#[derive(Debug, Clone)]
struct Curve {
    id: String,
    points: Vec<String>,
    geo: Geo,
    line: usize,
}

/// The sketch's curves and points as the document builds them.
fn solved(
    files: &Files,
    source: &str,
    sketch: &str,
) -> Result<(Vec<Curve>, BTreeMap<String, P>), String> {
    // With the document's folder, so that one that imports still builds.
    let report = mogambo_document::build_in(source, files, &|_| Vec::new());
    let snap = report
        .document
        .as_ref()
        .and_then(|d| d.sketches.get(sketch))
        .ok_or_else(|| format!("{sketch} does not solve; fix it first"))?;
    let points = snap.points.clone();
    let at = |p: &str| {
        points
            .get(p)
            .copied()
            .ok_or_else(|| format!("{p} is not solved"))
    };
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let mut curves = Vec::new();
    for l in &s.lines {
        let (id, pts, geo) = match &l.stmt {
            SketchStmt::Line { id, from, to } => (
                id,
                vec![from.clone(), to.clone()],
                Geo::Line {
                    a: at(from)?,
                    b: at(to)?,
                },
            ),
            SketchStmt::Circle { id, centre, .. } => {
                let r = *snap
                    .radii
                    .get(id)
                    .ok_or_else(|| format!("{id} is not solved"))?;
                (id, vec![centre.clone()], Geo::Circle { c: at(centre)?, r })
            }
            SketchStmt::Arc {
                id,
                centre,
                from,
                to,
            } => {
                let (c, f, t) = (at(centre)?, at(from)?, at(to)?);
                (
                    id,
                    vec![centre.clone(), from.clone(), to.clone()],
                    Geo::Arc {
                        c,
                        r: dist(f, c),
                        f,
                        t,
                    },
                )
            }
            _ => continue,
        };
        curves.push(Curve {
            id: id.clone(),
            points: pts,
            geo,
            line: l.pos.line,
        });
    }
    Ok((curves, points))
}

/// Where the lines or circles `a` and `b` carry on to meet: the whole line
/// or circle, not only the drawn part.
fn meet_whole(a: Geo, b: Geo) -> Vec<P> {
    let circle = |g: Geo| match g {
        Geo::Circle { c, r } | Geo::Arc { c, r, .. } => Some((c, r)),
        Geo::Line { .. } => None,
    };
    match (a, b) {
        (Geo::Line { a: p, b: q }, Geo::Line { a: u, b: v }) => {
            let (d, e) = (sub(q, p), sub(v, u));
            let den = cross(d, e);
            if den.abs() <= 1e-12 * norm(d) * norm(e) {
                return Vec::new();
            }
            let s = cross(sub(u, p), e) / den;
            vec![add(p, scale(d, s))]
        }
        (Geo::Line { a: p, b: q }, g) | (g, Geo::Line { a: p, b: q }) => {
            let (c, r) = circle(g).expect("a circle");
            let d = sub(q, p);
            let dd = dot(d, d);
            let s0 = dot(sub(c, p), d) / dd;
            let foot = add(p, scale(d, s0));
            let h2 = r * r - dot(sub(foot, c), sub(foot, c));
            if h2 < -1e-12 * r * r {
                return Vec::new();
            }
            let h = h2.max(0.0).sqrt() / dd.sqrt();
            vec![add(foot, scale(d, -h)), add(foot, scale(d, h))]
        }
        (g, k) => {
            let ((c1, r1), (c2, r2)) = (circle(g).expect("a circle"), circle(k).expect("a circle"));
            let d = dist(c1, c2);
            if d <= 1e-12 * (r1 + r2) || d > r1 + r2 || d < (r1 - r2).abs() {
                return Vec::new();
            }
            let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h = (r1 * r1 - a * a).max(0.0).sqrt();
            let u = scale(sub(c2, c1), 1.0 / d);
            let m = add(c1, scale(u, a));
            let n = [-u[1], u[0]];
            vec![add(m, scale(n, h)), add(m, scale(n, -h))]
        }
    }
}

/// Where `q`, a point on the whole line or circle of `g`, lies along it:
/// from 0 at the start to 1 at the end of a line, and for a circle or arc
/// how far round from the arc's start (or +x), in [0, 4).
fn along(g: Geo, q: P) -> f64 {
    match g {
        Geo::Line { a, b } => dot(sub(q, a), sub(b, a)) / dot(sub(b, a), sub(b, a)),
        Geo::Circle { c, .. } => pseudo_angle(sub(q, c)),
        Geo::Arc { c, f, .. } => turn(sub(f, c), sub(q, c)),
    }
}

/// The drawn extent of `g` in the measure of [`along`].
fn extent(g: Geo) -> f64 {
    match g {
        Geo::Line { .. } => 1.0,
        Geo::Circle { .. } => 4.0,
        Geo::Arc { c, f, t, .. } => {
            let s = turn(sub(f, c), sub(t, c));
            if s == 0.0 { 4.0 } else { s }
        }
    }
}

/// Whether `q`, on the whole line or circle of `g`, is on its drawn part.
fn on_drawn(g: Geo, q: P, tol: f64) -> bool {
    let size = match g {
        Geo::Line { a, b } => dist(a, b),
        Geo::Circle { r, .. } | Geo::Arc { r, .. } => r,
    };
    let x = along(g, q);
    let eps = tol / size.max(tol);
    match g {
        Geo::Circle { .. } => true,
        Geo::Line { .. } => x >= -eps && x <= 1.0 + eps,
        Geo::Arc { .. } => x <= extent(g) + eps || x >= 4.0 - eps,
    }
}

/// Rewrites, appends and inserts statements in a sketch block: `replace`
/// sets a statement's line, `append` goes at the end of the block, and
/// `before` goes just before line `at`, which must not be after the end.
fn edit(
    source: &str,
    sketch: &str,
    replace: &[(usize, String)],
    append: &[String],
    before: Option<(usize, Vec<String>)>,
) -> Result<String, String> {
    let mut lines: Vec<String> = source.split('\n').map(str::to_owned).collect();
    let indent = |l: &str| l[..l.len() - l.trim_start().len()].to_owned();
    for (n, text) in replace {
        let old = lines.get(n - 1).ok_or("a statement's line is missing")?;
        lines[n - 1] = format!("{}{text}", indent(old));
    }
    let items = parse(source)?;
    let (_, start) = find(&items, sketch)?;
    let close = (start..lines.len())
        .find(|&i| lines[i].trim_start().starts_with('}'))
        .ok_or("the sketch's block has no closing brace")?;
    lines.splice(close..close, append.iter().map(|a| format!("  {a}")));
    if let Some((at, added)) = before {
        let pad = indent(&lines[at - 1]);
        lines.splice(at - 1..at - 1, added.iter().map(|a| format!("{pad}{a}")));
    }
    Ok(lines.join("\n"))
}

/// The constraint that keeps `point` on curve `on`.
fn stays_on(point: &str, on: &Curve) -> String {
    match on.geo {
        Geo::Line { .. } => format!("point_on_line {point} {}", on.id),
        _ => format!("point_on_circle {point} {}", on.id),
    }
}

/// Removes the piece of `curve` around `click` that runs between the
/// nearest places other curves cross it, or the whole curve if none do.
/// Returns the new source.
pub fn trim(
    files: &Files,
    source: &str,
    sketch: &str,
    curve: &str,
    click: P,
) -> Result<String, String> {
    let (curves, _) = solved(files, source, sketch)?;
    let target = curves
        .iter()
        .find(|c| c.id == curve)
        .ok_or_else(|| format!("no curve {curve} in {sketch}"))?;
    let g = target.geo;
    let size = match g {
        Geo::Line { a, b } => dist(a, b),
        Geo::Circle { r, .. } | Geo::Arc { r, .. } => r,
    };
    let tol = 1e-7 * size.max(1.0);
    // Crossings strictly inside the drawn part, with the curve that cuts.
    let mut cuts: Vec<(f64, P, &Curve)> = Vec::new();
    for other in curves.iter().filter(|c| c.id != curve) {
        for q in meet_whole(g, other.geo) {
            if !(on_drawn(g, q, tol) && on_drawn(other.geo, q, tol)) {
                continue;
            }
            let x = along(g, q);
            let inside = match g {
                Geo::Circle { .. } => true,
                _ => x > tol / size && x < extent(g) - tol / size,
            };
            if inside {
                cuts.push((x, q, other));
            }
        }
    }
    let x = along(g, click);
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let mut namer = Namer(names(s));
    let whole = || crate::sketching::delete(source, sketch, &[curve.to_owned()]);
    if let Geo::Circle { .. } = g {
        if cuts.len() < 2 {
            return whole();
        }
        // The cuts next after and before the click going round: what is
        // left runs from the one after round to the one before.
        let rel = |y: f64| (y - x).rem_euclid(4.0);
        let next = cuts
            .iter()
            .min_by(|a, b| rel(a.0).total_cmp(&rel(b.0)))
            .expect("cuts");
        let prev = cuts
            .iter()
            .max_by(|a, b| rel(a.0).total_cmp(&rel(b.0)))
            .expect("cuts");
        let (pn, pp) = (namer.next("p"), namer.next("p"));
        let new_points = vec![
            format!(
                "point {pn} at ({}, {})",
                number(next.1[0]),
                number(next.1[1])
            ),
            format!(
                "point {pp} at ({}, {})",
                number(prev.1[0]),
                number(prev.1[1])
            ),
        ];
        let arc = format!("arc {curve} centre {} from {pn} to {pp}", target.points[0]);
        return edit(
            source,
            sketch,
            &[(target.line, arc)],
            &[stays_on(&pn, next.2), stays_on(&pp, prev.2)],
            Some((target.line, new_points)),
        );
    }
    let below = cuts
        .iter()
        .filter(|c| c.0 < x)
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let above = cuts
        .iter()
        .filter(|c| c.0 > x)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if below.is_none() && above.is_none() {
        return whole();
    }
    let (first, last) = match g {
        Geo::Line { .. } => (target.points[0].clone(), target.points[1].clone()),
        _ => (target.points[1].clone(), target.points[2].clone()),
    };
    let write = |from: &str, to: &str, id: &str| match g {
        Geo::Line { .. } => format!("line {id} from {from} to {to}"),
        _ => format!("arc {id} centre {} from {from} to {to}", target.points[0]),
    };
    let mut new_points = Vec::new();
    let mut append = Vec::new();
    let mut point =
        |c: &(f64, P, &Curve), new_points: &mut Vec<String>, append: &mut Vec<String>| {
            let n = namer.next("p");
            new_points.push(format!(
                "point {n} at ({}, {})",
                number(c.1[0]),
                number(c.1[1])
            ));
            append.push(stays_on(&n, c.2));
            n
        };
    let (statement, dropped) = match (below, above) {
        (Some(lo), Some(hi)) => {
            // Split: the first part keeps the name, the second is new.
            let pl = point(lo, &mut new_points, &mut append);
            let ph = point(hi, &mut new_points, &mut append);
            let second = namer.next(match g {
                Geo::Line { .. } => "l",
                _ => "a",
            });
            append.push(write(&ph, &last, &second));
            // Being level or upright holds for both parts.
            for l in &s.lines {
                if let SketchStmt::Constraint { kind, refs, .. } = &l.stmt
                    && (kind == "horizontal" || kind == "vertical")
                    && refs.len() == 1
                    && refs[0] == curve
                {
                    append.push(format!("{kind} {second}"));
                }
            }
            (write(&first, &pl, curve), None)
        }
        (Some(lo), None) => {
            let pl = point(lo, &mut new_points, &mut append);
            (write(&first, &pl, curve), Some(last))
        }
        (None, Some(hi)) => {
            let ph = point(hi, &mut new_points, &mut append);
            (write(&ph, &last, curve), Some(first))
        }
        (None, None) => unreachable!("handled above"),
    };
    let mut out = edit(
        source,
        sketch,
        &[(target.line, statement)],
        &append,
        Some((target.line, new_points)),
    )?;
    out = drop_measures(&out, sketch, curve)?;
    // The end cut off goes too, if nothing else is drawn on it.
    if let Some(p) = dropped {
        let items = parse(&out)?;
        let (s, _) = find(&items, sketch)?;
        let used = s.lines.iter().any(|l| {
            !matches!(l.stmt, SketchStmt::Constraint { .. }) && uses(&l.stmt).contains(&p.as_str())
        });
        if !used {
            out = crate::sketching::delete(&out, sketch, &[p])?;
        }
    }
    Ok(out)
}

/// Carries the end of line `curve` nearer `click` on to the first curve
/// that lies beyond it, where it then stays. Returns the new source.
pub fn extend(
    files: &Files,
    source: &str,
    sketch: &str,
    curve: &str,
    click: P,
) -> Result<String, String> {
    let (curves, _) = solved(files, source, sketch)?;
    let target = curves
        .iter()
        .find(|c| c.id == curve)
        .ok_or_else(|| format!("no curve {curve} in {sketch}"))?;
    let g = target.geo;
    let Geo::Line { a, b } = g else {
        return Err(String::from("only lines are extended so far"));
    };
    let tol = 1e-7 * dist(a, b).max(1.0);
    let eps = tol / dist(a, b).max(tol);
    // The end nearer the click, and how far past it each crossing lies.
    let far = along(g, click) > 0.5;
    let past = |q: P| {
        let x = along(g, q);
        if far { x - 1.0 } else { -x }
    };
    let mut reached: Option<(f64, P, &Curve)> = None;
    for other in curves.iter().filter(|c| c.id != curve) {
        for q in meet_whole(g, other.geo) {
            let d = past(q);
            if d > eps && on_drawn(other.geo, q, tol) && reached.is_none_or(|r| d < r.0) {
                reached = Some((d, q, other));
            }
        }
    }
    let (_, q, onto) = reached.ok_or("nothing lies beyond that end of the line for it to reach")?;
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let mut namer = Namer(names(s));
    let old = &target.points[usize::from(far)];
    let kept = &target.points[usize::from(!far)];
    let pn = namer.next("p");
    let point = format!("point {pn} at ({}, {})", number(q[0]), number(q[1]));
    let line = if far {
        format!("line {curve} from {kept} to {pn}")
    } else {
        format!("line {curve} from {pn} to {kept}")
    };
    // Whether anything else is drawn on, or holds, the end left behind.
    let orphan = !s.lines.iter().any(|l| {
        l.pos.line != target.line
            && !matches!(&l.stmt, SketchStmt::Point { id, .. } if id == old)
            && uses(&l.stmt).contains(&old.as_str())
    });
    let out = edit(
        source,
        sketch,
        &[(target.line, line)],
        &[stays_on(&pn, onto)],
        Some((target.line, vec![point])),
    )?;
    let out = drop_measures(&out, sketch, curve)?;
    if orphan {
        crate::sketching::delete(&out, sketch, std::slice::from_ref(old))
    } else {
        Ok(out)
    }
}

/// Removes the constraints on `curve`'s length, which trimming changes.
fn drop_measures(source: &str, sketch: &str, curve: &str) -> Result<String, String> {
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let doomed: BTreeSet<usize> = s
        .lines
        .iter()
        .filter(|l| {
            matches!(&l.stmt, SketchStmt::Constraint { kind, refs, .. }
                if matches!(kind.as_str(), "distance" | "equal_length" | "midpoint")
                    && refs.iter().any(|r| r == curve))
        })
        .map(|l| l.pos.line)
        .collect();
    Ok(source
        .split('\n')
        .enumerate()
        .filter(|(i, _)| !doomed.contains(&(i + 1)))
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// One chosen curve in a chain, and whether it is walked from its end.
struct Step<'a> {
    curve: &'a Curve,
    reversed: bool,
}

impl Step<'_> {
    /// The end the walk leaves from and the one it arrives at, by name.
    fn ends(&self) -> (&str, &str) {
        let p = &self.curve.points;
        let (a, b) = match self.curve.geo {
            Geo::Line { .. } => (&p[0], &p[1]),
            _ => (&p[1], &p[2]),
        };
        if self.reversed { (b, a) } else { (a, b) }
    }
}

/// The chosen curves joined end to end, each chain in walking order, and
/// whether it closes. Circles are chains of their own.
fn chains<'a>(chosen: &[&'a Curve]) -> Vec<(Vec<Step<'a>>, bool)> {
    let ends = |c: &Curve| -> Option<(String, String)> {
        match c.geo {
            Geo::Line { .. } => Some((c.points[0].clone(), c.points[1].clone())),
            Geo::Arc { .. } => Some((c.points[1].clone(), c.points[2].clone())),
            Geo::Circle { .. } => None,
        }
    };
    let mut used = vec![false; chosen.len()];
    let mut out = Vec::new();
    for (k, c) in chosen.iter().enumerate() {
        if ends(c).is_none() {
            used[k] = true;
            out.push((
                vec![Step {
                    curve: c,
                    reversed: false,
                }],
                true,
            ));
        }
    }
    let touching = |p: &str, used: &[bool]| {
        (0..chosen.len())
            .find(|&k| !used[k] && ends(chosen[k]).is_some_and(|(x, y)| x == p || y == p))
    };
    while let Some(seed) = (0..chosen.len()).find(|&k| !used[k]) {
        used[seed] = true;
        let mut steps = std::collections::VecDeque::from([Step {
            curve: chosen[seed],
            reversed: false,
        }]);
        // Onward from the seed's end, then back from its start.
        loop {
            let arrive = steps.back().expect("a step").ends().1.to_owned();
            let Some(k) = touching(&arrive, &used) else {
                break;
            };
            used[k] = true;
            let (x, _) = ends(chosen[k]).expect("not a circle");
            steps.push_back(Step {
                curve: chosen[k],
                reversed: x != arrive,
            });
        }
        loop {
            let leave = steps.front().expect("a step").ends().0.to_owned();
            let Some(k) = touching(&leave, &used) else {
                break;
            };
            used[k] = true;
            let (_, y) = ends(chosen[k]).expect("not a circle");
            steps.push_front(Step {
                curve: chosen[k],
                reversed: y != leave,
            });
        }
        let steps: Vec<Step<'a>> = steps.into_iter().collect();
        let closed = steps.len() > 1 && steps[0].ends().0 == steps[steps.len() - 1].ends().1;
        out.push((steps, closed));
    }
    out
}

/// The offset of one step, `left` to the left of its walk: its new
/// geometry, from its start to its end as walked.
fn offset_geo(step: &Step<'_>, left: f64) -> Result<Geo, String> {
    match step.curve.geo {
        Geo::Line { a, b } => {
            let (a, b) = if step.reversed { (b, a) } else { (a, b) };
            let d = sub(b, a);
            let n = scale([-d[1], d[0]], left / norm(d));
            Ok(Geo::Line {
                a: add(a, n),
                b: add(b, n),
            })
        }
        Geo::Arc { c, r, f, t } => {
            // Left of an anticlockwise walk is towards the centre.
            let r2 = if step.reversed { r + left } else { r - left };
            if r2 <= 0.0 {
                return Err(format!(
                    "{} is too small to offset so far inward",
                    step.curve.id
                ));
            }
            let k = r2 / r;
            let (f, t) = (add(c, scale(sub(f, c), k)), add(c, scale(sub(t, c), k)));
            let (f, t) = if step.reversed { (t, f) } else { (f, t) };
            Ok(Geo::Arc { c, r: r2, f, t })
        }
        Geo::Circle { .. } => unreachable!("circles are offset on their own"),
    }
}

/// The start and end of an offset step as walked.
fn walked_ends(g: Geo) -> (P, P) {
    match g {
        Geo::Line { a, b } => (a, b),
        Geo::Arc { f, t, .. } => (f, t),
        Geo::Circle { .. } => unreachable!("circles have no ends"),
    }
}

/// Offsets the chosen curves by `distance`: closed loops and circles
/// outward (inward if negative), open chains to the left of the way they
/// run from their first end. Corners join where the offset curves meet.
/// Returns the new source and the new curves.
pub fn offset(
    files: &Files,
    source: &str,
    sketch: &str,
    ids: &[String],
    distance: f64,
) -> Result<(String, Vec<String>), String> {
    if !(distance.is_finite() && distance != 0.0) {
        return Err(String::from("an offset needs a distance other than zero"));
    }
    let (curves, _) = solved(files, source, sketch)?;
    let chosen: Vec<&Curve> = ids
        .iter()
        .map(|id| {
            curves
                .iter()
                .find(|c| &c.id == id)
                .ok_or_else(|| format!("no curve {id} in {sketch}"))
        })
        .collect::<Result<_, _>>()?;
    if chosen.is_empty() {
        return Err(String::from("choose curves to offset"));
    }
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let mut namer = Namer(names(s));
    let mut added = Vec::new();
    let mut made = Vec::new();
    for (steps, closed) in chains(&chosen) {
        if let [Step { curve, .. }] = &steps[..]
            && let Geo::Circle { r, .. } = curve.geo
        {
            let r2 = r + distance;
            if r2 <= 0.0 {
                return Err(format!("{} is too small to offset so far inward", curve.id));
            }
            let n = namer.next("c");
            added.push(format!(
                "circle {n} centre {} radius {}",
                curve.points[0],
                number(r2)
            ));
            made.push(n);
            continue;
        }
        // Outward for a closed loop: right of an anticlockwise walk.
        let left = if closed {
            let mut area = 0.0;
            for st in &steps {
                let g = offset_geo(st, 0.0)?;
                let (p, q) = walked_ends(g);
                area += cross(p, q);
                if let Geo::Arc { c, r, f, t } = st.curve.geo {
                    // The arc's own area beside its chord, signed by the
                    // way it is walked.
                    let chord = dist(f, t);
                    let half = (r * r - chord * chord / 4.0).max(0.0).sqrt();
                    let bulge = if extent(st.curve.geo) > 2.0 {
                        r + half
                    } else {
                        r - half
                    };
                    let sign = if st.reversed { -1.0 } else { 1.0 };
                    area += sign * bulge * chord;
                    let _ = c;
                }
            }
            if area > 0.0 { -distance } else { distance }
        } else {
            distance
        };
        let geos: Vec<Geo> = steps
            .iter()
            .map(|st| offset_geo(st, left))
            .collect::<Result<_, _>>()?;
        let n = steps.len();
        // Corner k joins step k − 1's end to step k's start.
        let corner = |k: usize| -> P {
            let (prev, next) = (geos[(k + n - 1) % n], geos[k]);
            let (end, start) = (walked_ends(prev).1, walked_ends(next).0);
            if dist(end, start) <= 1e-9 * distance.abs().max(1.0) {
                return end;
            }
            let mid = scale(add(end, start), 0.5);
            meet_whole(prev, next)
                .into_iter()
                .min_by(|a, b| dist(*a, mid).total_cmp(&dist(*b, mid)))
                .unwrap_or(mid)
        };
        let mut corners: Vec<P> = Vec::with_capacity(n + 1);
        for k in 0..n {
            corners.push(if k == 0 && !closed {
                walked_ends(geos[0]).0
            } else {
                corner(k)
            });
        }
        corners.push(if closed {
            corners[0]
        } else {
            walked_ends(geos[n - 1]).1
        });
        let mut names_at: Vec<String> = Vec::with_capacity(n + 1);
        for (k, p) in corners.iter().enumerate() {
            if closed && k == n {
                names_at.push(names_at[0].clone());
                continue;
            }
            let name = namer.next("p");
            added.push(format!(
                "point {name} at ({}, {})",
                number(p[0]),
                number(p[1])
            ));
            names_at.push(name);
        }
        for (k, st) in steps.iter().enumerate() {
            let (from, to) = (&names_at[k], &names_at[k + 1]);
            match st.curve.geo {
                Geo::Line { .. } => {
                    let l = namer.next("l");
                    added.push(format!("line {l} from {from} to {to}"));
                    added.push(format!("parallel {l} {}", st.curve.id));
                    added.push(format!(
                        "point_line_distance {from} {} = {}",
                        st.curve.id,
                        number(distance.abs())
                    ));
                    made.push(l);
                }
                Geo::Arc { .. } => {
                    let a = namer.next("a");
                    let (f, t) = if st.reversed { (to, from) } else { (from, to) };
                    added.push(format!(
                        "arc {a} centre {} from {f} to {t}",
                        st.curve.points[0]
                    ));
                    made.push(a);
                }
                Geo::Circle { .. } => unreachable!("circles are offset on their own"),
            }
        }
    }
    let (_, start) = find(&items, sketch)?;
    Ok((crate::sketching::insert(source, start, &added)?, made))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sketch_of(body: &str) -> String {
        format!("mogambo 0\nunits mm\nkernel 1\n\nsketch s on xy {{\n{body}}}\n")
    }

    fn builds(source: &str) -> BTreeMap<String, P> {
        let r = mogambo_document::build(source);
        assert!(r.error.is_none(), "{:?}\n{source}", r.error);
        r.document.unwrap().sketches["s"].points.clone()
    }

    /// A cross: a level line and an upright one through it, both from
    /// x or y = −10 to 10.
    fn cross_sketch() -> String {
        sketch_of(
            "  point a at (-10, 0)\n  point b at (10, 0)\n  point c at (0, -10)\n  point d at (0, 10)\n  line h from a to b\n  line v from c to d\n  horizontal h\n  vertical v\n  distance a b = 20\n",
        )
    }

    #[test]
    fn trimming_a_line_past_a_crossing_shortens_it() {
        let src = trim(&Files::none(), &cross_sketch(), "s", "h", [6.0, 0.0]).unwrap();
        let pts = builds(&src);
        // h now runs from a to a new point on v, and b is gone.
        assert!(!pts.contains_key("b"), "{src}");
        assert!(src.contains("line h from a to p1"), "{src}");
        assert!(src.contains("point_on_line p1 v"), "{src}");
        assert!(
            !src.contains("distance a b"),
            "the length went with b\n{src}"
        );
        assert!(dist(pts["p1"], [0.0, 0.0]) < 1e-6, "{:?}", pts["p1"]);
    }

    #[test]
    fn trimming_between_two_crossings_splits_and_alone_deletes() {
        // Two uprights cross the level line: trimming between them splits.
        let src = sketch_of(
            "  point a at (-10, 0)\n  point b at (10, 0)\n  point c at (-5, -5)\n  point d at (-5, 5)\n  point e at (5, -5)\n  point f at (5, 5)\n  line h from a to b\n  line u from c to d\n  line w from e to f\n  horizontal h\n",
        );
        let out = trim(&Files::none(), &src, "s", "h", [0.0, 0.0]).unwrap();
        builds(&out);
        assert!(out.contains("line h from a to p1"), "{out}");
        assert!(out.contains("line l1 from p2 to b"), "{out}");
        assert!(out.contains("horizontal l1"), "{out}");
        // A line nothing crosses goes altogether.
        let alone = sketch_of("  point a at (0, 0)\n  point b at (5, 0)\n  line h from a to b\n");
        let out = trim(&Files::none(), &alone, "s", "h", [2.0, 0.0]).unwrap();
        assert!(!out.contains("line h"), "{out}");
    }

    #[test]
    fn trimming_a_circle_leaves_an_arc() {
        // A circle of radius 5 about the origin, crossed by a level line
        // at y = 3: trimming the top leaves the arc below.
        let src = sketch_of(
            "  point o at (0, 0)\n  circle c centre o radius 5\n  point a at (-10, 3)\n  point b at (10, 3)\n  line h from a to b\n",
        );
        let out = trim(&Files::none(), &src, "s", "c", [0.0, 5.0]).unwrap();
        let pts = builds(&out);
        assert!(out.contains("arc c centre o from p1 to p2"), "{out}");
        // Anticlockwise from (−4, 3) round the bottom to (4, 3).
        assert!(dist(pts["p1"], [-4.0, 3.0]) < 1e-6, "{:?}", pts["p1"]);
        assert!(dist(pts["p2"], [4.0, 3.0]) < 1e-6, "{:?}", pts["p2"]);
    }

    #[test]
    fn trimming_an_arc_before_a_crossing_moves_its_start() {
        // The upper half circle of radius 5, crossed by the y axis: trimming
        // its first quarter leaves the arc from the top to (−5, 0).
        let src = sketch_of(
            "  point o at (0, 0)\n  point f at (5, 0)\n  point t at (-5, 0)\n  arc a centre o from f to t\n  point u at (0, -10)\n  point w at (0, 10)\n  line v from u to w\n",
        );
        let out = trim(&Files::none(), &src, "s", "a", [3.0, 4.0]).unwrap();
        let pts = builds(&out);
        assert!(out.contains("arc a centre o from p1 to t"), "{out}");
        assert!(!pts.contains_key("f"), "{out}");
        assert!(dist(pts["p1"], [0.0, 5.0]) < 1e-6, "{:?}", pts["p1"]);
    }

    #[test]
    fn offsetting_a_rectangle_outward_joins_its_corners() {
        let src = sketch_of(
            "  point p1 at (0, 0)\n  point p2 at (20, 0)\n  point p3 at (20, 10)\n  point p4 at (0, 10)\n  line l1 from p1 to p2\n  line l2 from p2 to p3\n  line l3 from p3 to p4\n  line l4 from p4 to p1\n  horizontal l1\n  horizontal l3\n  vertical l2\n  vertical l4\n",
        );
        let ids: Vec<String> = ["l1", "l2", "l3", "l4"].map(String::from).to_vec();
        let (out, made) = offset(&Files::none(), &src, "s", &ids, 2.0).unwrap();
        assert_eq!(made.len(), 4, "{out}");
        let pts = builds(&out);
        // Four new corners, 2 outside the old ones.
        let mut corners: Vec<P> = pts
            .iter()
            .filter(|(k, _)| !["p1", "p2", "p3", "p4"].contains(&k.as_str()))
            .map(|(_, p)| *p)
            .collect();
        corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        let want = [[-2.0, -2.0], [-2.0, 12.0], [22.0, -2.0], [22.0, 12.0]];
        for (got, want) in corners.iter().zip(want) {
            assert!(dist(*got, want) < 1e-6, "{got:?} vs {want:?}\n{out}");
        }
        // Inward, the other way.
        let (out, _) = offset(&Files::none(), &src, "s", &ids, -2.0).unwrap();
        let pts = builds(&out);
        assert!(pts.values().any(|p| dist(*p, [2.0, 2.0]) < 1e-6), "{out}");
    }

    #[test]
    fn offsetting_circles_and_a_slot() {
        let circle = sketch_of("  point o at (0, 0)\n  circle c centre o radius 5\n");
        let (out, made) = offset(&Files::none(), &circle, "s", &[String::from("c")], 2.0).unwrap();
        assert_eq!(made, vec![String::from("c1")]);
        assert!(out.contains("circle c1 centre o radius 7"), "{out}");
        builds(&out);
        // A slot: two level lines joined by half circles at each end,
        // anticlockwise round, 20 long between centres, radius 5.
        let slot = sketch_of(
            "  point o1 at (0, 0)\n  point o2 at (20, 0)\n  point a at (0, -5)\n  point b at (20, -5)\n  point c at (20, 5)\n  point d at (0, 5)\n  line bottom from a to b\n  arc right centre o2 from b to c\n  line top from c to d\n  arc left centre o1 from d to a\n",
        );
        let ids: Vec<String> = ["bottom", "right", "top", "left"]
            .map(String::from)
            .to_vec();
        let (out, made) = offset(&Files::none(), &slot, "s", &ids, 1.0).unwrap();
        assert_eq!(made.len(), 4, "{out}");
        let pts = builds(&out);
        // Tangent joins: the new corners lie 1 further out from the old.
        for (old, want) in [
            ("a", [0.0, -6.0]),
            ("b", [20.0, -6.0]),
            ("c", [20.0, 6.0]),
            ("d", [0.0, 6.0]),
        ] {
            assert!(
                pts.values().any(|p| dist(*p, want) < 1e-6),
                "no corner beside {old} at {want:?}\n{out}"
            );
        }
    }

    #[test]
    fn extending_a_line_carries_its_end_to_the_next_curve() {
        // A level line that stops short of an upright one, and of a circle
        // beyond it.
        let src = sketch_of(
            "  point a at (0, 0)\n  point b at (10, 0)\n  point c at (20, -10)\n  point d at (20, 10)\n  point o at (40, 0)\n  line h from a to b\n  line v from c to d\n  circle k centre o radius 5\n",
        );
        let out = extend(&Files::none(), &src, "s", "h", [9.0, 0.0]).unwrap();
        let pts = builds(&out);
        assert!(out.contains("line h from a to p1"), "{out}");
        assert!(out.contains("point_on_line p1 v"), "{out}");
        assert!(!pts.contains_key("b"), "the old end is gone\n{out}");
        assert!(dist(pts["p1"], [20.0, 0.0]) < 1e-6, "{:?}", pts["p1"]);
        // Again, and it goes on to the circle's near side.
        let out = extend(&Files::none(), &out, "s", "h", [19.0, 0.0]).unwrap();
        let pts = builds(&out);
        assert!(out.contains("point_on_circle p2 k"), "{out}");
        assert!(dist(pts["p2"], [35.0, 0.0]) < 1e-6, "{:?}", pts["p2"]);
        // Nothing lies beyond its other end.
        let e = extend(&Files::none(), &out, "s", "h", [1.0, 0.0]).unwrap_err();
        assert!(e.contains("nothing lies beyond"), "{e}");
    }

    #[test]
    fn a_document_that_imports_is_trimmed_with_its_folder() {
        // A sketch beside an imported part: the tools build the document
        // to see the sketch solved, which needs the part's file.
        let dir = std::env::temp_dir().join(format!("mogambo-trim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cube.step"),
            include_str!("../../mogambo-exchange/tests/data/cube-metres.step"),
        )
        .unwrap();
        let src = cross_sketch().replace(
            "kernel 1\n\n",
            "kernel 1\n\nimport cube from \"cube.step\"\n\n",
        );
        let out = trim(&Files::in_folder(&dir), &src, "s", "h", [6.0, 0.0]).unwrap();
        assert!(out.contains("line h from a to p1"), "{out}");
        assert!(out.contains("import cube from \"cube.step\""), "{out}");
        let out = extend(&Files::in_folder(&dir), &out, "s", "h", [-1.0, 0.0]);
        assert!(out.is_err_and(|e| e.contains("nothing lies beyond")));
        // With no folder the part cannot be read, and the tool says the
        // sketch could not be built rather than reading it some other way.
        assert!(trim(&Files::none(), &src, "s", "h", [6.0, 0.0]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
