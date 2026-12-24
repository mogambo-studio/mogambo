//! Adding features from the interface, by editing the document's text.
//!
//! Each button turns into one statement, written before the document's
//! expectations, with sensible defaults a person can then edit: the text
//! stays the model (record 0016).

use std::collections::BTreeSet;

use mogambo_document::{Expr, Item, ItemKind, Plane};

use crate::sketching::{Namer, number, parse};

/// What a feature button was given.
pub struct Request<'a> {
    /// `extrude`, `cut`, `revolve`, `hole`, `shell` or `fillet`.
    pub kind: &'a str,
    /// The chosen sketch, for features made from one.
    pub sketch: Option<&'a str>,
    /// The chosen face's name and body, for a fillet.
    pub face: Option<(&'a str, &'a str)>,
    /// The size typed: a distance, diameter, thickness or radius.
    pub value: f64,
}

/// The body the document's features last made: the last feature that makes
/// a new body.
fn last_body(items: &[Item]) -> Option<String> {
    items.iter().rev().find_map(|i| match &i.kind {
        ItemKind::Feature(f)
            if matches!(f.op.as_str(), "extrude" | "revolve" | "sweep" | "loft")
                && !f.args.iter().any(|a| {
                    a.name == "operation" && !matches!(&a.value, Expr::Name(n) if n == "new")
                }) =>
        {
            Some(f.id.clone())
        }
        _ => None,
    })
}

/// A face's name as the document writes it: `end(f)`, `start(f)` or
/// `side(f, curve)`.
fn face_expr(name: &str) -> Result<String, String> {
    let unknown =
        || format!("{name} is not a face a document can name yet; choose a cap or a side");
    // A face features merged into one: `merge(a; b)`, written merged(a, b).
    if let Some(inner) = name
        .strip_prefix("merge(")
        .and_then(|r| r.strip_suffix(')'))
    {
        let mut parts = Vec::new();
        let (mut depth, mut start) = (0usize, 0usize);
        for (i, ch) in inner.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ';' if depth == 0 => {
                    parts.push(face_expr(inner[start..i].trim())?);
                    start = i + 1;
                }
                _ => {}
            }
        }
        parts.push(face_expr(inner[start..].trim())?);
        return Ok(format!("merged({})", parts.join(", ")));
    }
    let (feature, rest) = name.split_once(':').ok_or_else(unknown)?;
    // Faces a fillet or pattern made belong to pieces such as `f.corner1`.
    if feature.contains('.') {
        return Err(unknown());
    }
    match rest {
        "cap.end" => Ok(format!("end({feature})")),
        "cap.start" => Ok(format!("start({feature})")),
        _ => {
            let inner = rest
                .strip_prefix("side(")
                .and_then(|r| r.strip_suffix(')'))
                .ok_or_else(unknown)?;
            let (_, curve) = inner.split_once(':').ok_or_else(unknown)?;
            if curve.contains(['(', ':', '.']) {
                return Err(unknown());
            }
            Ok(format!("side({feature}, {curve})"))
        }
    }
}

/// Adds the feature a button asks for. Returns the new source and the
/// feature's name.
pub fn add(source: &str, req: &Request<'_>) -> Result<(String, String), String> {
    let items = parse(source)?;
    let used: BTreeSet<String> = items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Sketch(s) => Some(s.id.clone()),
            ItemKind::Feature(f) => Some(f.id.clone()),
            ItemKind::Param { name, .. }
            | ItemKind::Plane { name, .. }
            | ItemKind::Import { name, .. } => Some(name.clone()),
            ItemKind::Expect(_) => None,
        })
        .collect();
    let mut namer = Namer(used);
    let sketch = || req.sketch.ok_or("choose a sketch first");
    let on_face = |name: &str| {
        items.iter().any(|i| {
            matches!(&i.kind, ItemKind::Sketch(s) if s.id == name && matches!(s.plane, Plane::Face(_)))
        })
    };
    let body = last_body(&items);
    let need_body = || {
        body.clone()
            .ok_or("there is no body yet; extrude or revolve a sketch first")
    };
    let size = |what: &str| -> Result<String, String> {
        if req.value.is_finite() && req.value > 0.0 {
            Ok(number(req.value))
        } else {
            Err(format!("{what} must be a positive number"))
        }
    };
    let (name, lines) = match req.kind {
        "extrude" | "revolve" => {
            let s = sketch()?;
            let name = namer.next(req.kind);
            let mut lines = vec![format!("  sketch = {s}")];
            if req.kind == "extrude" {
                lines.push(format!("  distance = {}", size("a distance")?));
            } else {
                lines.push(String::from("  axis = y"));
            }
            // Onto the body there is, or a new one if there is none.
            if let Some(b) = &body {
                lines.push(String::from("  operation = join"));
                lines.push(format!("  body = {b}"));
            }
            (name, lines)
        }
        "cut" => {
            let s = sketch()?;
            let b = need_body()?;
            // A sketch on a face looks out of the body: cut back into it.
            let into = if on_face(s) { "-1" } else { "1" };
            (
                namer.next("cut"),
                vec![
                    format!("  sketch = {s}"),
                    format!("  distance = {into}"),
                    String::from("  extent = through_all"),
                    String::from("  operation = cut"),
                    format!("  body = {b}"),
                ],
            )
        }
        "hole" => {
            let s = sketch()?;
            (
                namer.next("hole"),
                vec![
                    format!("  sketch = {s}"),
                    format!("  body = {}", need_body()?),
                    format!("  diameter = {}", size("a diameter")?),
                ],
            )
        }
        "shell" => (
            namer.next("shell"),
            vec![
                format!("  feature = {}", need_body()?),
                format!("  thickness = {}", size("a thickness")?),
            ],
        ),
        "fillet" => {
            let (face, face_body) = req.face.ok_or("click a face of the model first")?;
            (
                namer.next("fillet"),
                vec![
                    format!("  body = {face_body}"),
                    format!("  edges = edges({})", face_expr(face)?),
                    format!("  radius = {}", size("a radius")?),
                ],
            )
        }
        other => return Err(format!("no feature button is called \"{other}\"")),
    };
    let op = match req.kind {
        "cut" => "extrude",
        k => k,
    };
    let mut block = vec![format!("{op} {name} {{")];
    block.extend(lines);
    block.push(String::from("}"));
    // Before the expectations, which check what the features made.
    let mut text: Vec<&str> = source.split('\n').collect();
    let at = items
        .iter()
        .find(|i| matches!(i.kind, ItemKind::Expect(_)))
        .map(|i| i.pos.line - 1 - i.comments.len());
    let out = match at {
        Some(at) => {
            let mut added: Vec<&str> = block.iter().map(String::as_str).collect();
            added.push("");
            text.splice(at..at, added);
            text.join("\n")
        }
        None => format!("{}\n\n{}\n", source.trim_end(), block.join("\n")),
    };
    Ok((out, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "mogambo 0\nunits mm\nkernel 1\n\nsketch base on xy {\n  point a at (0, 0)\n  point b at (60, 0)\n  point c at (60, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n";

    fn builds(source: &str) -> f64 {
        let r = mogambo_document::build(source);
        assert!(r.error.is_none(), "{:?}\n{source}", r.error);
        let doc = r.document.unwrap();
        assert_eq!(doc.bodies.len(), 1, "{source}");
        doc.bodies.values().next().unwrap().faces as f64
    }

    fn request<'a>(kind: &'a str, sketch: Option<&'a str>, value: f64) -> Request<'a> {
        Request {
            kind,
            sketch,
            face: None,
            value,
        }
    }

    #[test]
    fn buttons_build_a_part_step_by_step() {
        // A plate, a boss on its top, a hole through, a round and a shell.
        let (src, plate) = add(DOC, &request("extrude", Some("base"), 10.0)).unwrap();
        assert_eq!(plate, "extrude1");
        assert_eq!(builds(&src), 6.0);
        let src = format!(
            "{src}\nsketch top on end(extrude1) {{\n  point o at (30, 15)\n  circle rim centre o radius 8\n}}\n\nsketch spot on end(extrude1) {{\n  point p at (10, 15)\n}}\n\nsketch slot on end(extrude1) {{\n  point o at (50, 15)\n  circle rim centre o radius 3\n}}\n"
        );
        // A second extrusion joins the body there is.
        let (src, boss) = add(&src, &request("extrude", Some("top"), 5.0)).unwrap();
        assert!(src.contains("operation = join\n  body = extrude1"), "{src}");
        assert_eq!(boss, "extrude2");
        builds(&src);
        let (src, _) = add(&src, &request("hole", Some("spot"), 4.0)).unwrap();
        builds(&src);
        // A cut from a sketch on a face goes back into the body.
        let (cut, name) = add(&src, &request("cut", Some("slot"), 0.0)).unwrap();
        assert_eq!(name, "cut1");
        assert!(
            cut.contains("extrude cut1 {\n  sketch = slot\n  distance = -1"),
            "{cut}"
        );
        builds(&cut);
        // A fillet of the edges round a clicked face.
        let round = Request {
            kind: "fillet",
            sketch: None,
            face: Some(("extrude1:cap.start", "extrude1")),
            value: 2.0,
        };
        let (src, _) = add(&src, &round).unwrap();
        assert!(src.contains("edges = edges(start(extrude1))"), "{src}");
        builds(&src);
        // Nothing to cut from, and nothing chosen, are said plainly.
        assert!(add(DOC, &request("cut", Some("base"), 0.0)).is_err());
        assert!(add(DOC, &request("extrude", None, 10.0)).is_err());
        assert!(add(DOC, &request("extrude", Some("base"), -1.0)).is_err());
    }

    #[test]
    fn features_go_before_the_expectations() {
        let doc = format!("{DOC}\n# The plate's size.\nexpect volume(extrude1) = 18000\n");
        let (src, _) = add(&doc, &request("extrude", Some("base"), 10.0)).unwrap();
        let feature = src.find("extrude extrude1").unwrap();
        assert!(feature < src.find("# The plate's size.").unwrap(), "{src}");
        let r = mogambo_document::build(&src);
        assert!(r.is_ok(), "{:?} {:?}", r.error, r.expectations);
        assert_eq!(face_expr("f:side(s:l1)").unwrap(), "side(f, l1)");
        assert_eq!(
            face_expr("merge(base:side(o:front); up:cap.start)").unwrap(),
            "merged(side(base, front), start(up))"
        );
        assert!(face_expr("f.corner1:side(ball:round)").is_err());
    }
}
