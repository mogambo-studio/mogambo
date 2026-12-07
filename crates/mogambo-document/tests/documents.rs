//! Documents: building, expectations, units, errors and canonical form.

use std::path::Path;

use mogambo_document::{build, format, parse, to_text};

fn examples() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format/examples");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "mog"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    assert!(!out.is_empty());
    out
}

#[test]
fn examples_build_meet_their_expectations_and_are_canonical() {
    for (name, text) in examples() {
        let report = build(&text);
        assert!(
            report.is_ok(),
            "{name}: {:?} {:?}",
            report.error,
            report.expectations
        );
        assert!(
            !report.expectations.is_empty(),
            "{name} states no expectations"
        );
        assert_eq!(
            format(&text).unwrap(),
            text,
            "{name} is not in canonical form"
        );
    }
}

#[test]
fn formatting_is_canonical_and_idempotent() {
    let messy = "# A part.\nmogambo   0\nunits mm\n\n\nkernel 1\nparam a=2*(3+4 mm) # seven twice\n\n\nparam b = a/2\nsketch s on xy {\n# corner\npoint p at (0,0)\n    circle c centre p radius b\n}\nextrude e {\nsketch=s\n  distance = 1 mm\n}\nexpect volume(e)=1 mm3 within 100%\n# The end.\n";
    let once = format(messy).unwrap();
    assert_eq!(
        once,
        "# A part.\nmogambo 0\nunits mm\nkernel 1\n\nparam a = 2 * (3 + 4 mm)  # seven twice\nparam b = a / 2\n\nsketch s on xy {\n  # corner\n  point p at (0, 0)\n  circle c centre p radius b\n}\n\nextrude e {\n  sketch = s\n  distance = 1 mm\n}\n\nexpect volume(e) = 1 mm3 within 100 %\n\n# The end.\n"
    );
    assert_eq!(format(&once).unwrap(), once);
    assert_eq!(
        parse(&once).unwrap().without_positions(),
        parse(messy).unwrap().without_positions()
    );
    let doc = parse(&once).unwrap();
    assert_eq!(to_text(&doc), once);
}

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n";

fn disc(body: &str) -> String {
    format!(
        "{HEAD}{body}\nsketch s on xy {{\n  point o at (0, 0)\n  circle c centre o radius r\n}}\n\nextrude d {{\n  sketch = s\n  distance = h\n}}\n"
    )
}

#[test]
fn units_convert_and_expectations_are_checked() {
    // A document in inches with a radius given in millimetres.
    let text = disc("param r = 25.4 mm\nparam h = 2\n").replace("units mm", "units in")
        + "\nexpect volume(d) = 6.283185307179586 in3\nexpect faces(d) = 3\n";
    let report = build(&text);
    assert!(
        report.is_ok(),
        "{:?} {:?}",
        report.error,
        report.expectations
    );

    let wrong =
        disc("param r = 1 mm\nparam h = 1 mm\n") + "\nexpect volume(d) = 4 mm3 within 1 %\n";
    let report = build(&wrong);
    assert!(report.error.is_none());
    assert!(!report.is_ok());
    let e = &report.expectations[0];
    assert!(!e.met && (e.actual.unwrap() - std::f64::consts::PI).abs() < 1e-9);
}

#[test]
fn mistakes_are_located_and_explained() {
    for (text, line, needle) in [
        (
            disc("param r = 1 mm + 30 deg\nparam h = 1\n"),
            4,
            "cannot add a length and an angle",
        ),
        (disc("param r = 1\n"), 13, "no parameter is named `h`"),
        (
            disc("param r = 1\nparam h = 1\nparam r = 2\n"),
            6,
            "defined twice",
        ),
        (
            format!("{HEAD}param a = 1 furlong\n"),
            4,
            "expected the end of the line",
        ),
        (format!("{HEAD}widget w {{\n}}\n"), 4, "not a statement"),
        (
            disc("param r = 1\nparam h = 1\n").replace("distance = h", "distance = h\n  depth = 3"),
            15,
            "no argument `depth`",
        ),
        (
            format!("{HEAD}param a = sqrt(1 mm)\n"),
            4,
            "no square root of a length",
        ),
        (
            disc("param r = 1\nparam h = 1\n").replace("units mm", "units furlong"),
            1,
            "not a length unit",
        ),
    ] {
        let report = build(&text);
        let e = report
            .error
            .unwrap_or_else(|| panic!("no error for:\n{text}"));
        assert_eq!(e.pos.line, line, "{}: {}", e.message, text);
        assert!(
            e.message.contains(needle),
            "{} does not mention {needle}",
            e.message
        );
    }
}

#[test]
fn engine_errors_point_at_the_statement() {
    let text = disc("param r = 1\nparam h = 0\n");
    let e = build(&text).error.unwrap();
    assert_eq!(e.pos.line, 12);
    assert_eq!(e.code, "invalid_value");
}
