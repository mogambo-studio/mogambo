//! Drawing in a sketch by editing the document's text.
//!
//! The document is the model (record 0016): every drawing tool turns into
//! statements added to, or removed from, a sketch block, which is then
//! built like any other change. New names are the first free of `p1`,
//! `p2`, ... for points, `l`, `c` and `a` for lines, circles and arcs.

use std::collections::BTreeSet;

use mogambo_document::{Item, ItemKind, Sketch, SketchStmt};

/// A place a tool was clicked: an existing point, or new coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    /// An existing point, by name.
    Point(String),
    /// A new point at these sketch coordinates.
    New(f64, f64),
}

/// What a drawing tool makes.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A line between two places.
    Line(At, At),
    /// A rectangle square to the sketch's axes, by opposite corners.
    Rectangle(At, At),
    /// A circle by its centre and radius.
    Circle(At, f64),
    /// An arc anticlockwise about a centre, from one place to another.
    Arc(At, At, At),
    /// A straight slot: two centres and the radius of its round ends.
    Slot(At, At, f64),
    /// A spline through places in order, closed if true.
    Spline(Vec<At>, bool),
}

/// The kinds of constraint the interface may add.
const KINDS: &[&str] = &[
    "coincident",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "equal_length",
    "equal_radius",
    "point_on_line",
    "point_on_circle",
    "midpoint",
    "tangent",
    "distance",
    "point_line_distance",
    "radius",
    "diameter",
    "angle",
];

/// Kinds that take a value.
const DIMENSIONS: &[&str] = &[
    "distance",
    "point_line_distance",
    "radius",
    "diameter",
    "angle",
];

/// A number as the document should show it: to a hundredth, no `-0`.
pub fn number(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let t = format!("{r}");
    if t == "-0" { String::from("0") } else { t }
}

pub(crate) fn parse(source: &str) -> Result<Vec<Item>, String> {
    Ok(mogambo_document::parse(source)
        .map_err(|e| e.message)?
        .items)
}

/// The sketch called `name`, and the line its block starts on.
pub(crate) fn find<'a>(items: &'a [Item], name: &str) -> Result<(&'a Sketch, usize), String> {
    items
        .iter()
        .find_map(|i| match &i.kind {
            ItemKind::Sketch(s) if s.id == name => Some((&**s, i.pos.line)),
            _ => None,
        })
        .ok_or_else(|| format!("no sketch is called {name}"))
}

/// Every name used in a sketch: entities and named constraints.
pub(crate) fn names(s: &Sketch) -> BTreeSet<String> {
    s.lines
        .iter()
        .filter_map(|l| match &l.stmt {
            SketchStmt::Point { id, .. }
            | SketchStmt::Line { id, .. }
            | SketchStmt::Circle { id, .. }
            | SketchStmt::Ellipse { id, .. }
            | SketchStmt::Spline { id, .. }
            | SketchStmt::Arc { id, .. }
            | SketchStmt::Driven { id, .. } => Some(id.clone()),
            SketchStmt::Constraint { id, .. } => id.clone(),
        })
        .collect()
}

/// The names a statement refers to.
pub(crate) fn uses(stmt: &SketchStmt) -> Vec<&str> {
    match stmt {
        SketchStmt::Point { .. } => Vec::new(),
        SketchStmt::Driven { refs, .. } => refs.iter().map(String::as_str).collect(),
        SketchStmt::Line { from, to, .. } => vec![from, to],
        SketchStmt::Circle { centre, .. } | SketchStmt::Ellipse { centre, .. } => vec![centre],
        SketchStmt::Spline { through, .. } => through.iter().map(String::as_str).collect(),
        SketchStmt::Arc {
            centre, from, to, ..
        } => vec![centre, from, to],
        SketchStmt::Constraint { refs, about, .. } => refs
            .iter()
            .map(String::as_str)
            .chain(about.as_deref())
            .collect(),
    }
}

pub(crate) fn id_of(stmt: &SketchStmt) -> Option<&str> {
    match stmt {
        SketchStmt::Point { id, .. }
        | SketchStmt::Line { id, .. }
        | SketchStmt::Circle { id, .. }
        | SketchStmt::Ellipse { id, .. }
        | SketchStmt::Spline { id, .. }
        | SketchStmt::Arc { id, .. }
        | SketchStmt::Driven { id, .. } => Some(id),
        SketchStmt::Constraint { id, .. } => id.as_deref(),
    }
}

/// Free names, in turn, with a given prefix.
pub(crate) struct Namer(pub(crate) BTreeSet<String>);

impl Namer {
    pub(crate) fn next(&mut self, prefix: &str) -> String {
        let mut k = 1;
        loop {
            let n = format!("{prefix}{k}");
            if self.0.insert(n.clone()) {
                return n;
            }
            k += 1;
        }
    }
}

/// Inserts `added` lines at the end of the sketch block starting on line
/// `start` (counting from one).
pub(crate) fn insert(source: &str, start: usize, added: &[String]) -> Result<String, String> {
    let mut lines: Vec<&str> = source.split('\n').collect();
    let close = (start..lines.len())
        .find(|&i| lines[i].trim_start().starts_with('}'))
        .ok_or("the sketch's block has no closing brace")?;
    let text: Vec<String> = added.iter().map(|a| format!("  {a}")).collect();
    lines.splice(close..close, text.iter().map(String::as_str));
    Ok(lines.join("\n"))
}

/// Adds an empty sketch on a named plane at the end of the document.
pub fn new_sketch(source: &str, plane: &str) -> Result<(String, String), String> {
    if !matches!(plane, "xy" | "yz" | "zx") {
        return Err(String::from("a new sketch goes on xy, yz or zx"));
    }
    let items = parse(source)?;
    let used: BTreeSet<String> = items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Sketch(s) => Some(s.id.clone()),
            ItemKind::Feature(f) => Some(f.id.clone()),
            ItemKind::Param { name, .. }
            | ItemKind::Plane { name, .. }
            | ItemKind::Import { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    let name = Namer(used).next("sketch");
    let mut out = source.trim_end().to_owned();
    out.push_str(&format!("\n\nsketch {name} on {plane} {{\n}}\n"));
    Ok((out, name))
}

/// Adds what a drawing tool made to a sketch. Returns the new source and
/// the points the tool's places became, in order.
pub fn draw(source: &str, sketch: &str, shape: &Shape) -> Result<(String, Vec<String>), String> {
    let items = parse(source)?;
    let (s, start) = find(&items, sketch)?;
    let mut namer = Namer(names(s));
    let mut added: Vec<String> = Vec::new();
    // Each place becomes a point name; new points are written first.
    let place = |at: &At, added: &mut Vec<String>, namer: &mut Namer| -> Result<String, String> {
        match at {
            At::Point(p) => {
                if !s
                    .lines
                    .iter()
                    .any(|l| matches!(&l.stmt, SketchStmt::Point { id, .. } if id == p))
                {
                    return Err(format!("no point {p} in {sketch}"));
                }
                Ok(p.clone())
            }
            At::New(x, y) => {
                if !x.is_finite() || !y.is_finite() {
                    return Err(String::from("coordinates must be numbers"));
                }
                let n = namer.next("p");
                added.push(format!("point {n} at ({}, {})", number(*x), number(*y)));
                Ok(n)
            }
        }
    };
    let used: Vec<String> = match shape {
        Shape::Line(a, b) => {
            let (a, b) = level(a, b);
            if a == b {
                return Err(String::from("a line needs two different places"));
            }
            let auto = auto_constraint(&a, &b);
            let pa = place(&a, &mut added, &mut namer)?;
            let pb = place(&b, &mut added, &mut namer)?;
            if pa == pb {
                return Err(String::from("a line needs two different points"));
            }
            let l = namer.next("l");
            added.push(format!("line {l} from {pa} to {pb}"));
            if let Some(kind) = auto {
                added.push(format!("{kind} {l}"));
            }
            vec![pa, pb]
        }
        Shape::Rectangle(a, b) => {
            let (At::New(x0, y0), At::New(x1, y1)) = (corner(s, a)?, corner(s, b)?) else {
                unreachable!("corners are coordinates")
            };
            if (x1 - x0).abs() < 1e-9 || (y1 - y0).abs() < 1e-9 {
                return Err(String::from("a rectangle needs a width and a height"));
            }
            let corners = [a.clone(), At::New(x1, y0), b.clone(), At::New(x0, y1)];
            let mut ps = Vec::new();
            for c in &corners {
                ps.push(place(c, &mut added, &mut namer)?);
            }
            let mut ls = Vec::new();
            for k in 0..4 {
                let l = namer.next("l");
                added.push(format!("line {l} from {} to {}", ps[k], ps[(k + 1) % 4]));
                ls.push(l);
            }
            added.push(format!("horizontal {}", ls[0]));
            added.push(format!("horizontal {}", ls[2]));
            added.push(format!("vertical {}", ls[1]));
            added.push(format!("vertical {}", ls[3]));
            vec![ps[0].clone(), ps[2].clone()]
        }
        Shape::Circle(c, r) => {
            if !(r.is_finite() && *r > 0.0) {
                return Err(String::from("a circle needs a positive radius"));
            }
            let pc = place(c, &mut added, &mut namer)?;
            let n = namer.next("c");
            added.push(format!("circle {n} centre {pc} radius {}", number(*r)));
            vec![pc]
        }
        Shape::Slot(a, b, r) => {
            if !(r.is_finite() && *r > 0.0) {
                return Err(String::from("a slot needs a width"));
            }
            let (At::New(ax, ay), At::New(bx, by)) = (corner(s, a)?, corner(s, b)?) else {
                unreachable!("corners are coordinates")
            };
            let l = len(bx - ax, by - ay);
            if l < 1e-9 {
                return Err(String::from("a slot needs two different centres"));
            }
            // Across the slot, to the left of the way from a to b.
            let (nx, ny) = (-(by - ay) / l * r, (bx - ax) / l * r);
            let pa = place(a, &mut added, &mut namer)?;
            let pb = place(b, &mut added, &mut namer)?;
            if pa == pb {
                return Err(String::from("a slot needs two different centres"));
            }
            // Round the outline anticlockwise: along the right side, about
            // the far centre, back along the left side, about the near one.
            let right_a = place(&At::New(ax - nx, ay - ny), &mut added, &mut namer)?;
            let right_b = place(&At::New(bx - nx, by - ny), &mut added, &mut namer)?;
            let left_b = place(&At::New(bx + nx, by + ny), &mut added, &mut namer)?;
            let left_a = place(&At::New(ax + nx, ay + ny), &mut added, &mut namer)?;
            let (side1, far, side2, near) = (
                namer.next("l"),
                namer.next("a"),
                namer.next("l"),
                namer.next("a"),
            );
            added.push(format!("line {side1} from {right_a} to {right_b}"));
            added.push(format!("arc {far} centre {pb} from {right_b} to {left_b}"));
            added.push(format!("line {side2} from {left_b} to {left_a}"));
            added.push(format!("arc {near} centre {pa} from {left_a} to {right_a}"));
            // Its sides stay tangent to its ends, and its ends alike.
            for side in [&side1, &side2] {
                for end in [&far, &near] {
                    added.push(format!("tangent {side} {end}"));
                }
            }
            added.push(format!("equal_radius {near} {far}"));
            vec![pa, pb]
        }
        Shape::Spline(places, closed) => {
            let least = if *closed { 3 } else { 2 };
            if places.len() < least {
                return Err(format!(
                    "{} spline needs {least} places or more",
                    if *closed { "a closed" } else { "a" }
                ));
            }
            let mut ps: Vec<String> = Vec::new();
            for at in places {
                let p = place(at, &mut added, &mut namer)?;
                if ps.contains(&p) {
                    return Err(format!(
                        "a spline passes through each point once, and {p} twice"
                    ));
                }
                // The words that end a spline's list of points.
                if matches!(p.as_str(), "closed" | "start" | "end") {
                    return Err(format!(
                        "a point named {p} cannot be on a spline; give it another name"
                    ));
                }
                ps.push(p);
            }
            let n = namer.next("s");
            added.push(format!(
                "spline {n} through {}{}",
                ps.join(" "),
                if *closed { " closed" } else { "" }
            ));
            ps
        }
        Shape::Arc(c, a, b) => {
            // A new end point goes on the circle the start sets.
            let b = match (corner(s, c)?, corner(s, a)?, b) {
                (At::New(cx, cy), At::New(ax, ay), At::New(bx, by)) => {
                    let r = len(ax - cx, ay - cy);
                    let d = len(bx - cx, by - cy);
                    if d < 1e-12 {
                        return Err(String::from("an arc's end cannot be its centre"));
                    }
                    At::New(cx + (bx - cx) * r / d, cy + (by - cy) * r / d)
                }
                (_, _, b) => b.clone(),
            };
            let pc = place(c, &mut added, &mut namer)?;
            let pa = place(a, &mut added, &mut namer)?;
            let pb = place(&b, &mut added, &mut namer)?;
            if pc == pa || pc == pb || pa == pb {
                return Err(String::from("an arc needs a centre and two different ends"));
            }
            let n = namer.next("a");
            added.push(format!("arc {n} centre {pc} from {pa} to {pb}"));
            vec![pc, pa, pb]
        }
    };
    Ok((insert(source, start, &added)?, used))
}

/// The coordinates of a place, as written in the sketch: `At::New` always.
fn corner(s: &Sketch, at: &At) -> Result<At, String> {
    match at {
        At::New(..) => Ok(at.clone()),
        At::Point(p) => s
            .lines
            .iter()
            .find_map(|l| match &l.stmt {
                SketchStmt::Point { id, at } if id == p => Some(at),
                _ => None,
            })
            .and_then(|at| Some(At::New(plain(&at[0])?, plain(&at[1])?)))
            .ok_or_else(|| format!("{p} is placed by an expression; draw from plain points")),
    }
}

/// The length of `(x, y)`; square roots are exact everywhere.
fn len(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// A coordinate written as a plain number.
fn plain(e: &mogambo_document::Expr) -> Option<f64> {
    use mogambo_document::Expr;
    match e {
        Expr::Number { text, unit: None } => text.parse().ok(),
        Expr::Neg(inner) => plain(inner).map(|v| -v),
        _ => None,
    }
}

/// Lines drawn within three degrees of level or upright are made exactly
/// so, by moving a new end; the constraint then keeps them so.
fn level(a: &At, b: &At) -> (At, At) {
    if let (At::New(x0, y0), At::New(x1, y1)) = (a, b) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        // tan 3°.
        let slope = 0.052_407_779_283_041_2;
        if dy.abs() <= dx.abs() * slope {
            return (a.clone(), At::New(*x1, *y0));
        }
        if dx.abs() <= dy.abs() * slope {
            return (a.clone(), At::New(*x0, *y1));
        }
    }
    (a.clone(), b.clone())
}

/// `horizontal` or `vertical` for a line between new places that is
/// exactly level or upright.
fn auto_constraint(a: &At, b: &At) -> Option<&'static str> {
    let (At::New(x0, y0), At::New(x1, y1)) = (a, b) else {
        return None;
    };
    if y0 == y1 {
        Some("horizontal")
    } else if x0 == x1 {
        Some("vertical")
    } else {
        None
    }
}

/// Adds a constraint, with a value for dimensions.
pub fn constrain(
    source: &str,
    sketch: &str,
    kind: &str,
    refs: &[String],
    value: Option<f64>,
) -> Result<String, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("\"{kind}\" is not a constraint the sketcher adds"));
    }
    let items = parse(source)?;
    let (s, start) = find(&items, sketch)?;
    let known = names(s);
    if refs.is_empty() {
        return Err(String::from("choose what to constrain first"));
    }
    for r in refs {
        if !known.contains(r) {
            return Err(format!("no {r} in {sketch}"));
        }
    }
    let mut text = format!("{kind} {}", refs.join(" "));
    if DIMENSIONS.contains(&kind) {
        let v = value
            .filter(|v| v.is_finite())
            .ok_or("a dimension needs a value")?;
        if kind == "angle" {
            text.push_str(&format!(" = {} deg", number(v)));
        } else {
            text.push_str(&format!(" = {}", number(v)));
        }
    }
    insert(source, start, &[text])
}

/// Removes entities, everything drawn on removed points, every
/// constraint on anything removed, and points left unused that only the
/// chosen curves used.
pub fn delete(source: &str, sketch: &str, ids: &[String]) -> Result<String, String> {
    let items = parse(source)?;
    let (s, _) = find(&items, sketch)?;
    let mut gone: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    // Curves on removed points go too, and so on until nothing changes.
    loop {
        let before = gone.len();
        for l in &s.lines {
            if let Some(id) = id_of(&l.stmt)
                && !matches!(l.stmt, SketchStmt::Constraint { .. })
                && uses(&l.stmt).iter().any(|u| gone.contains(u))
            {
                gone.insert(id);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    // Points the chosen curves used that nothing kept uses.
    let freed: BTreeSet<&str> = s
        .lines
        .iter()
        .filter(|l| id_of(&l.stmt).is_some_and(|id| ids.iter().any(|i| i == id)))
        .flat_map(|l| uses(&l.stmt))
        .collect();
    for p in freed {
        let used = s.lines.iter().any(|l| {
            let removed = id_of(&l.stmt).is_some_and(|id| gone.contains(id));
            !removed
                && !matches!(l.stmt, SketchStmt::Constraint { .. })
                && uses(&l.stmt).contains(&p)
        });
        if !used {
            gone.insert(p);
        }
    }
    let doomed: BTreeSet<usize> = s
        .lines
        .iter()
        .filter(|l| {
            id_of(&l.stmt).is_some_and(|id| gone.contains(id))
                || (matches!(l.stmt, SketchStmt::Constraint { .. })
                    && uses(&l.stmt).iter().any(|u| gone.contains(u)))
        })
        .map(|l| l.pos.line)
        .collect();
    if doomed.is_empty() {
        return Err(String::from("nothing chosen is in the sketch"));
    }
    Ok(source
        .split('\n')
        .enumerate()
        .filter(|(i, _)| !doomed.contains(&(i + 1)))
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "mogambo 0\nunits mm\nkernel 1\n\nsketch s on xy {\n  point a at (0, 0)\n  point b at (10, 0)\n  line ab from a to b\n}\n";

    fn builds(source: &str) {
        let r = mogambo_document::build(source);
        assert!(r.error.is_none(), "{:?}\n{source}", r.error);
    }

    #[test]
    fn a_new_sketch_takes_a_free_name() {
        let (src, name) = new_sketch(DOC, "yz").unwrap();
        assert_eq!(name, "sketch1");
        assert!(src.ends_with("sketch sketch1 on yz {\n}\n"), "{src}");
        builds(&src);
        assert!(new_sketch(DOC, "up").is_err());
    }

    #[test]
    fn lines_snap_level_and_reuse_points() {
        let src = draw(
            DOC,
            "s",
            &Shape::Line(At::Point("b".into()), At::New(10.2, 8.0)),
        )
        .unwrap()
        .0;
        // Within three degrees of upright, from an existing point: not
        // levelled, since only new ends move.
        assert!(src.contains("point p1 at (10.2, 8)"), "{src}");
        assert!(src.contains("line l1 from b to p1\n}"), "{src}");
        builds(&src);
        let src = draw(
            DOC,
            "s",
            &Shape::Line(At::New(0.0, 5.0), At::New(20.0, 5.5)),
        )
        .unwrap()
        .0;
        assert!(src.contains("point p2 at (20, 5)"), "{src}");
        assert!(src.contains("horizontal l1"), "{src}");
        builds(&src);
    }

    #[test]
    fn rectangles_circles_and_arcs_build() {
        let src = draw(
            DOC,
            "s",
            &Shape::Rectangle(At::New(0.0, 20.0), At::New(30.0, 40.0)),
        )
        .unwrap()
        .0;
        assert_eq!(src.matches("horizontal").count(), 2);
        assert_eq!(src.matches("vertical").count(), 2);
        builds(&src);
        let src = draw(&src, "s", &Shape::Circle(At::New(15.0, 30.0), 4.0))
            .unwrap()
            .0;
        assert!(src.contains("circle c1 centre p5 radius 4"), "{src}");
        builds(&src);
        let src = draw(
            DOC,
            "s",
            &Shape::Arc(At::New(5.0, 0.0), At::Point("b".into()), At::New(5.0, 9.0)),
        )
        .unwrap()
        .0;
        // The end is put on the circle through the start.
        assert!(src.contains("point p2 at (5, 5)"), "{src}");
        builds(&src);
    }

    #[test]
    fn constraints_and_dimensions() {
        let src = constrain(DOC, "s", "horizontal", &["ab".into()], None).unwrap();
        assert!(src.contains("  horizontal ab\n}"), "{src}");
        builds(&src);
        let src = constrain(&src, "s", "distance", &["a".into(), "b".into()], Some(12.5)).unwrap();
        assert!(src.contains("distance a b = 12.5"), "{src}");
        builds(&src);
        assert!(constrain(DOC, "s", "distance", &["a".into(), "b".into()], None).is_err());
        assert!(constrain(DOC, "s", "explode", &["a".into()], None).is_err());
        assert!(constrain(DOC, "s", "horizontal", &["zz".into()], None).is_err());
    }

    #[test]
    fn deleting_takes_what_depends_on_it() {
        let src = constrain(DOC, "s", "horizontal", &["ab".into()], None).unwrap();
        let out = delete(&src, "s", &["ab".into()]).unwrap();
        // The line, its constraint and its now unused points.
        assert!(!out.contains("ab") && !out.contains("point a"), "{out}");
        builds(&out);
        let out = delete(&src, "s", &["a".into()]).unwrap();
        assert!(out.contains("point b") && !out.contains("line"), "{out}");
        builds(&out);
    }

    #[test]
    fn a_spline_goes_through_the_places_clicked() {
        let doc = "mogambo 0\nunits mm\nkernel 1\n\nsketch s on xy {\n}\n";
        // Closed, through the corners of a square 10 out: by hand it
        // encloses 61 r^2 / 20 = 305, so 1525 extruded by 5.
        let corners = vec![
            At::New(10.0, 0.0),
            At::New(0.0, 10.0),
            At::New(-10.0, 0.0),
            At::New(0.0, -10.0),
        ];
        let (source, points) = draw(doc, "s", &Shape::Spline(corners, true)).unwrap();
        assert_eq!(points, ["p1", "p2", "p3", "p4"]);
        assert!(
            source.contains("spline s1 through p1 p2 p3 p4 closed"),
            "{source}"
        );
        let text = format!(
            "{source}\nextrude e {{\n  sketch = s\n  distance = 5\n}}\n\nexpect volume(e) = 1525 within 0.0000001 %\n"
        );
        let report = mogambo_document::build(&text);
        assert!(report.error.is_none(), "{:?}", report.error);
        assert!(report.is_ok(), "{:?}", report.expectations);
        // Open, from a point already there to new places.
        let doc = "mogambo 0\nunits mm\nkernel 1\n\nsketch s on xy {\n  point a at (0, 0)\n}\n";
        let places = vec![At::Point("a".into()), At::New(5.0, 5.0), At::New(10.0, 0.0)];
        let (source, points) = draw(doc, "s", &Shape::Spline(places, false)).unwrap();
        assert_eq!(points, ["a", "p1", "p2"]);
        assert!(source.contains("spline s1 through a p1 p2\n"), "{source}");
        // Too few places, or one twice.
        let one = Shape::Spline(vec![At::New(0.0, 0.0)], false);
        assert!(
            draw(doc, "s", &one)
                .unwrap_err()
                .contains("2 places or more")
        );
        let two = Shape::Spline(vec![At::New(0.0, 0.0), At::New(1.0, 0.0)], true);
        assert!(
            draw(doc, "s", &two)
                .unwrap_err()
                .contains("3 places or more")
        );
        let twice = Shape::Spline(
            vec![
                At::Point("a".into()),
                At::New(1.0, 0.0),
                At::Point("a".into()),
            ],
            false,
        );
        assert!(draw(doc, "s", &twice).unwrap_err().contains("a twice"));
    }

    #[test]
    fn a_slot_is_two_sides_tangent_to_two_round_ends() {
        let doc = "mogambo 0\nunits mm\nkernel 1\n\nsketch s on xy {\n}\n";
        let (source, centres) = draw(
            doc,
            "s",
            &Shape::Slot(At::New(0.0, 0.0), At::New(30.0, 0.0), 5.0),
        )
        .unwrap();
        assert_eq!(centres, ["p1", "p2"]);
        for line in [
            "point p3 at (0, -5)",
            "point p6 at (0, 5)",
            "line l1 from p3 to p4",
            "arc a1 centre p2 from p4 to p5",
            "arc a2 centre p1 from p6 to p3",
            "tangent l2 a2",
            "equal_radius a2 a1",
        ] {
            assert!(source.contains(line), "{line}\n{source}");
        }
        // It builds, solved, into the slot's solid: a 30 by 10 rectangle
        // and a circle of radius 5, 4 thick.
        let text = format!(
            "{source}\nextrude e {{\n  sketch = s\n  distance = 4\n}}\n\nexpect volume(e) = (30 * 10 + 3.141592653589793 * 25) * 4\n"
        );
        let report = mogambo_document::build(&text);
        assert!(report.error.is_none(), "{:?}", report.error);
        assert!(report.is_ok(), "{:?}", report.expectations);
    }
}
