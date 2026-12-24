//! The canonical form: one layout for every document.
//!
//! One statement or argument per line, two spaces of indentation inside a
//! block, single spaces around `=` and between words, a blank line before
//! every block and between groups of different statements, and no
//! alignment, so that changing one line never changes another. Comments
//! stay with the statement they were written beside, and numbers are
//! written exactly as they were typed. Formatting a formatted document
//! changes nothing.

use core::fmt::Write as _;

use crate::syntax::{
    Arg, Document, Expect, Expr, Feature, Item, ItemKind, Line, Plane, Sketch, SketchStmt,
};

/// Writes a document in canonical form.
pub fn to_text(doc: &Document) -> String {
    let mut out = String::new();
    comments(&mut out, &doc.leading, "");
    let _ = writeln!(out, "mogambo {}", doc.version);
    let _ = writeln!(out, "units {}", doc.units);
    let _ = writeln!(out, "kernel {}", doc.kernel);
    let mut previous: Option<&'static str> = None;
    for item in &doc.items {
        let group = group(item);
        // Consecutive parameters, and consecutive expectations, stay
        // together; everything else is separated by a blank line.
        let together = previous == Some(group) && matches!(group, "param" | "expect");
        if !together {
            out.push('\n');
        }
        previous = Some(group);
        write_item(&mut out, item);
    }
    if !doc.trailing.is_empty() {
        out.push('\n');
        comments(&mut out, &doc.trailing, "");
    }
    out
}

fn group(item: &Item) -> &'static str {
    match item.kind {
        ItemKind::Param { .. } => "param",
        ItemKind::Plane { .. } => "plane",
        ItemKind::Import { .. } => "import",
        ItemKind::Sketch(_) => "sketch",
        ItemKind::Feature(_) => "feature",
        ItemKind::Expect(_) => "expect",
    }
}

fn comments(out: &mut String, lines: &[String], indent: &str) {
    for c in lines {
        if c.is_empty() {
            let _ = writeln!(out, "{indent}#");
        } else {
            let _ = writeln!(out, "{indent}# {c}");
        }
    }
}

fn end(out: &mut String, note: &Option<String>) {
    if let Some(n) = note {
        let _ = write!(out, "  # {n}");
    }
    out.push('\n');
}

fn write_item(out: &mut String, item: &Item) {
    comments(out, &item.comments, "");
    match &item.kind {
        ItemKind::Param { name, value } => {
            let _ = write!(out, "param {name} = {}", expr(value));
            end(out, &item.note);
        }
        ItemKind::Import { name, file, within } => {
            let _ = write!(out, "import {name} from \"{file}\"");
            if let Some(within) = within {
                let _ = write!(out, " within {}", expr(within));
            }
            end(out, &item.note);
        }
        ItemKind::Plane { name, base, offset } => {
            let _ = match offset {
                Some(d) => write!(out, "plane {name} = offset({}, {})", plane(base), expr(d)),
                None => write!(out, "plane {name} = {}", plane(base)),
            };
            end(out, &item.note);
        }
        ItemKind::Sketch(s) => sketch(out, s, &item.note),
        ItemKind::Feature(f) => feature(out, f, &item.note),
        ItemKind::Expect(e) => {
            expectation(out, e);
            end(out, &item.note);
        }
    }
}

fn plane(p: &Plane) -> String {
    match p {
        Plane::Named(n) => n.clone(),
        Plane::Face(e) => expr(e),
        Plane::Frame { origin, normal, x } => format!(
            "plane(origin: {}, normal: {}, x: {})",
            tuple(origin),
            tuple(normal),
            tuple(x)
        ),
    }
}

fn sketch(out: &mut String, s: &Sketch, note: &Option<String>) {
    let plane = plane(&s.plane);
    let _ = write!(out, "sketch {} on {plane} {{", s.id);
    end(out, note);
    for l in &s.lines {
        sketch_line(out, l);
    }
    comments(out, &s.trailing, "  ");
    out.push_str("}\n");
}

fn sketch_line(out: &mut String, l: &Line) {
    comments(out, &l.comments, "  ");
    out.push_str("  ");
    match &l.stmt {
        SketchStmt::Point { id, at } => {
            let _ = write!(out, "point {id} at {}", tuple(at));
        }
        SketchStmt::Line { id, from, to } => {
            let _ = write!(out, "line {id} from {from} to {to}");
        }
        SketchStmt::Driven { id, kind, refs } => {
            let _ = write!(out, "driven {id}: {kind} {}", refs.join(" "));
        }
        SketchStmt::Ellipse {
            id,
            centre,
            radii,
            angle,
        } => {
            let _ = write!(out, "ellipse {id} centre {centre} radii {}", tuple(radii));
            if let Some(angle) = angle {
                let _ = write!(out, " angle {}", expr(angle));
            }
        }
        SketchStmt::Spline {
            id,
            through,
            closed,
            start,
            end,
        } => {
            let _ = write!(out, "spline {id} through {}", through.join(" "));
            if *closed {
                out.push_str(" closed");
            }
            if let Some(start) = start {
                let _ = write!(out, " start {}", expr(start));
            }
            if let Some(end) = end {
                let _ = write!(out, " end {}", expr(end));
            }
        }
        SketchStmt::Circle {
            id,
            centre,
            diameter,
            size,
        } => {
            let which = if *diameter { "diameter" } else { "radius" };
            let _ = write!(out, "circle {id} centre {centre} {which} {}", expr(size));
        }
        SketchStmt::Arc {
            id,
            centre,
            from,
            to,
        } => {
            let _ = write!(out, "arc {id} centre {centre} from {from} to {to}");
        }
        SketchStmt::Constraint {
            id,
            kind,
            refs,
            at,
            about,
            value,
        } => {
            if let Some(id) = id {
                let _ = write!(out, "{id}: ");
            }
            out.push_str(kind);
            for r in refs {
                let _ = write!(out, " {r}");
            }
            if let Some(at) = at {
                let _ = write!(out, " at {}", tuple(at));
            }
            if let Some(about) = about {
                let _ = write!(out, " about {about}");
            }
            if let Some(v) = value {
                let _ = write!(out, " = {}", expr(v));
            }
        }
    }
    end(out, &l.note);
}

fn feature(out: &mut String, f: &Feature, note: &Option<String>) {
    let _ = write!(out, "{} {} {{", f.op, f.id);
    end(out, note);
    for a in &f.args {
        arg(out, a);
    }
    comments(out, &f.trailing, "  ");
    out.push_str("}\n");
}

fn arg(out: &mut String, a: &Arg) {
    comments(out, &a.comments, "  ");
    let _ = write!(out, "  {} = {}", a.name, expr(&a.value));
    end(out, &a.note);
}

fn expectation(out: &mut String, e: &Expect) {
    out.push_str("expect ");
    if let Some(id) = &e.id {
        let _ = write!(out, "{id}: ");
    }
    let bodies = match &e.other {
        Some(other) => format!("{}, {other}", e.body),
        None => e.body.clone(),
    };
    let _ = write!(out, "{}({bodies}) = {}", e.measure, expr(&e.value));
    if let Some(t) = &e.within {
        let _ = write!(
            out,
            " within {}{}",
            expr(&t.amount),
            if t.percent { " %" } else { "" }
        );
    }
}

fn tuple<const N: usize>(items: &[Expr; N]) -> String {
    let parts: Vec<String> = items.iter().map(expr).collect();
    format!("({})", parts.join(", "))
}

/// An expression, as written, with canonical spacing.
pub fn expr(e: &Expr) -> String {
    match e {
        Expr::Number { text, unit } => match unit {
            Some(u) => format!("{text} {u}"),
            None => text.clone(),
        },
        Expr::Name(n) => n.clone(),
        Expr::Neg(x) => format!("-{}", expr(x)),
        Expr::Binary { op, left, right } => format!("{} {op} {}", expr(left), expr(right)),
        Expr::Call { name, args } => {
            let parts: Vec<String> = args.iter().map(expr).collect();
            format!("{name}({})", parts.join(", "))
        }
        Expr::Paren(x) => format!("({})", expr(x)),
    }
}
