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

use mogambo_exchange::step_read::{from_step, from_step_within};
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

/// The four ways the plate is loosened, by `off`.
fn loose(off: f64) -> [(&'static str, String); 4] {
    [
        (
            "a vertex off its edges",
            with(
                "#3=CARTESIAN_POINT('',(40.0,0.0,0.0));",
                &format!("#3=CARTESIAN_POINT('',(40.0,0.0,{off:?}));"),
            ),
        ),
        (
            "a line off its face",
            with(
                "#13=CARTESIAN_POINT('',(40.0,0.0,0.0));",
                &format!("#13=CARTESIAN_POINT('',(40.0,{off:?},0.0));"),
            ),
        ),
        (
            "a plane off its edges",
            with(
                "#35=CARTESIAN_POINT('',(0.0,0.0,0.0));",
                &format!("#35=CARTESIAN_POINT('',(0.0,{off:?},0.0));"),
            ),
        ),
        (
            "a circle off its cylinder",
            with(
                "#137=CIRCLE('',#136,2.0);",
                &format!("#137=CIRCLE('',#136,{:?});", 2.0 + off),
            ),
        ),
    ]
}

#[test]
fn loose_files_are_healed_within_what_is_allowed() {
    let (volume, area) = by_hand();
    let tol = Tolerance::default();
    let within = 0.02;
    let mut healed_files = 0;
    for off in [1e-7, 1e-6, 1e-5, 1e-4, 1e-3, 1e-2] {
        for (k, (what, text)) in loose(off).into_iter().enumerate() {
            let (bodies, healing) = from_step_within(&text, "part", &tol, Some(within))
                .unwrap_or_else(|e| panic!("{what} by {off}: {e}"));
            let got = mass_properties(&bodies[0]).unwrap().volume;
            // The surfaces are the truth. Three of the four leave every
            // surface where it was, so healed they are the plate exactly.
            // The plane moved in by `off` is a plate that much narrower:
            // 40 by 10 of it, less nothing of the holes, which are clear.
            let want = if k == 2 { volume - 400.0 * off } else { volume };
            // Healed, it is that to the last digits. Within the resolution
            // it is left as written, and is the plate only to within its
            // looseness over the plate's area.
            let allowed = if off <= 1e-5 { off * area } else { 1e-9 * want };
            assert!(
                (got - want).abs() <= allowed,
                "{what} by {off}: read as {got}, not {want}"
            );
            // Within the resolution nothing is touched; beyond it,
            // something is, and no further than the file was out.
            let touched = healing.vertices + healing.edges;
            // (Out by the resolution itself, a rounding decides which.)
            if off < 1e-5 {
                assert_eq!(touched, 0, "{what} by {off}: {healing:?}");
            } else if off > 1e-5 {
                assert!(touched > 0, "{what} by {off}: nothing healed");
                assert!(
                    healing.furthest <= off * 1.000_001,
                    "{what} by {off}: {healing:?}"
                );
                healed_files += 1;
            }
        }
    }
    assert_eq!(healed_files, 12);
    // What each needs, by hand: the vertex alone; the line alone; the
    // plane's four vertices and its four edges; the circle alone.
    let counts: Vec<(usize, usize)> = loose(1e-3)
        .into_iter()
        .map(|(_, text)| {
            let h = from_step_within(&text, "part", &tol, Some(within))
                .unwrap()
                .1;
            (h.vertices, h.edges)
        })
        .collect();
    assert_eq!(counts, [(1, 0), (0, 1), (4, 4), (0, 1)]);
    // Out by more than is allowed: refused, saying what and how far.
    for (what, text) in loose(0.1) {
        let why = from_step_within(&text, "part", &tol, Some(within))
            .expect_err(what)
            .to_string();
        assert!(why.contains("healed only within 0.02"), "{what}: {why}");
        let said = why
            .split(|c: char| c.is_whitespace() || c == ';')
            .filter_map(|w| w.parse::<f64>().ok())
            .any(|d| (d - 0.1).abs() <= 1e-6);
        assert!(said, "{what}, the distance not said: {why}");
    }
    // A file is healed within what it says of itself when nothing else is
    // asked: this one says a hundred-thousandth, and is refused as before;
    // saying a hundredth, it is healed.
    let text = &loose(1e-3)[0].1;
    assert!(from_step(text, "part", &tol).is_err());
    let stated = "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5)";
    assert_eq!(text.matches(stated).count(), 1);
    let looser = text.replace(stated, "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.01)");
    let got = mass_properties(&from_step(&looser, "part", &tol).unwrap()[0])
        .unwrap()
        .volume;
    assert!((got - volume).abs() <= 1e-9 * volume, "{got}");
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
