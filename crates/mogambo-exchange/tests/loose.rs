//! Files that are loose, or wrong: one of the problems solid modellers
//! struggle with (the hard-problems section of `docs/parity.md`).
//!
//! A plate 40 by 30 by 10 with holes of radius 2 and 3 through it, as
//! Mogambo writes it, with one thing at a time moved off where it belongs
//! by more and more, or its shell damaged. The rule is the one the other
//! stress sets keep: what is read is right, or the file is refused saying
//! what is out and by how much. A loose file has no one volume: one whose
//! parts disagree by a distance is right to within that distance over the
//! body's whole area.

use mogambo_exchange::step_read::from_step;
use mogambo_math::Tolerance;
use mogambo_modeling::mass_properties;

const PLATE: &str = include_str!("data/plate-two-holes.step");

/// The file with one line of it replaced.
fn with(line: &str, replacement: &str) -> String {
    assert_eq!(PLATE.matches(line).count(), 1, "{line}");
    PLATE.replace(line, replacement)
}

/// The plate less its two holes, and its whole area: its outside, less
/// the holes' four openings, and the holes' walls.
fn by_hand() -> (f64, f64) {
    let pi = std::f64::consts::PI;
    (
        12000.0 - 130.0 * pi,
        2.0 * (1200.0 + 400.0 + 300.0) - 2.0 * pi * (4.0 + 9.0) + 2.0 * pi * (2.0 + 3.0) * 10.0,
    )
}

/// What reading a file came to: its volume, or why it was refused.
fn read(text: &str) -> Result<f64, String> {
    let bodies = from_step(text, "part", &Tolerance::default()).map_err(|e| e.to_string())?;
    Ok(bodies
        .iter()
        .map(|b| mass_properties(b).expect("a body read is measured").volume)
        .sum())
}

#[test]
fn loose_files_are_read_right_or_refused_by_name() {
    let (volume, area) = by_hand();
    assert!((read(PLATE).unwrap() - volume).abs() <= 1e-9 * volume);
    let (mut right, mut refused) = (0, 0);
    for off in [1e-7, 1e-6, 1e-5, 1e-4, 1e-3, 1e-2, 1e-1] {
        let cases = [
            (
                "a vertex off its edges",
                with(
                    "#3=CARTESIAN_POINT('',(40.0,0.0,0.0));",
                    &format!("#3=CARTESIAN_POINT('',(40.0,0.0,{off:?}));"),
                ),
                "from its vertex",
            ),
            (
                "a line off its face",
                with(
                    "#13=CARTESIAN_POINT('',(40.0,0.0,0.0));",
                    &format!("#13=CARTESIAN_POINT('',(40.0,{off:?},0.0));"),
                ),
                "from its vertex",
            ),
            (
                "a plane off its edges",
                with(
                    "#35=CARTESIAN_POINT('',(0.0,0.0,0.0));",
                    &format!("#35=CARTESIAN_POINT('',(0.0,{off:?},0.0));"),
                ),
                "from the surface of face plate:side(base:l0)",
            ),
            (
                "a circle off its cylinder",
                with(
                    "#137=CIRCLE('',#136,2.0);",
                    &format!("#137=CIRCLE('',#136,{:?});", 2.0 + off),
                ),
                "from its vertex",
            ),
        ];
        for (what, text, names) in cases {
            match read(&text) {
                Ok(got) => {
                    // Read: then within the looseness over the whole area,
                    // and only a file loose by the resolution or less.
                    assert!(
                        (got - volume).abs() <= off * area,
                        "{what} by {off}: read as {got}, not {volume}"
                    );
                    assert!(off <= 1e-5, "{what} by {off} was read without a word");
                    right += 1;
                }
                Err(why) => {
                    // Refused: then saying what is out, and by how much.
                    assert!(off >= 1e-5, "{what} by {off}, within the resolution: {why}");
                    assert!(why.contains(names), "{what} by {off}: {why}");
                    let said = why
                        .split_whitespace()
                        .filter_map(|w| w.parse::<f64>().ok())
                        .any(|d| (d - off).abs() <= 1e-6 * off);
                    assert!(said, "{what} by {off}, the distance not said: {why}");
                    refused += 1;
                }
            }
        }
    }
    println!("loose files: {right} read right, {refused} refused by name, of 28");
    // Nothing is healed yet: everything out by more than the resolution
    // is refused. The count read may not fall.
    assert!(right >= 11, "{right} read, where 11 were before");
}

#[test]
fn damaged_shells_are_refused() {
    // A face turned inside out, a face given twice, and a face left out:
    // none is a solid, and none may be read as one.
    for (what, text) in [
        (
            "a face turned inside out",
            with(
                "#40=ADVANCED_FACE('plate:side(base:l0)',(#34),#39,.T.);",
                "#40=ADVANCED_FACE('plate:side(base:l0)',(#34),#39,.F.);",
            ),
        ),
        (
            "a face given twice",
            with(
                "#227=CLOSED_SHELL('',(#40,#71,#102,#124,#158,#192,#209,#226));",
                "#227=CLOSED_SHELL('',(#40,#40,#71,#102,#124,#158,#192,#209,#226));",
            ),
        ),
        (
            "a face left out",
            with(
                "#227=CLOSED_SHELL('',(#40,#71,#102,#124,#158,#192,#209,#226));",
                "#227=CLOSED_SHELL('',(#71,#102,#124,#158,#192,#209,#226));",
            ),
        ),
    ] {
        match read(&text) {
            Ok(got) => panic!("{what}: read as a solid of {got}"),
            Err(why) => println!("{what}: {why}"),
        }
    }
}
