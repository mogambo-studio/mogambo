//! Documents: building, expectations, units, errors and canonical form.

use std::path::Path;

use mogambo_document::{build, format, parse, to_text};

fn examples() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format/examples");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "mogprt"))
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

/// A plate with one hole, and `pattern` statements after it.
fn plate_with(patterns: &str) -> String {
    format!(
        "{HEAD}sketch outline on xy {{
  point a at (0, 0)
  point b at (100, 0)
  point c at (100, 40)
  point d at (0, 40)
  line s1 from a to b
  line s2 from b to c
  line s3 from c to d
  line s4 from d to a
}}

extrude plate {{
  sketch = outline
  distance = 5
}}

sketch spot on xy {{
  point o at (10, 20)
  circle h centre o diameter 6
}}

extrude hole {{
  sketch = spot
  distance = 5
  operation = cut
  body = plate
}}
{patterns}"
    )
}

#[test]
fn patterns_repeat_a_feature_in_a_row_and_around_an_axis() {
    let pi = core::f64::consts::PI;
    let hole = pi * 9.0 * 5.0;
    let row = plate_with(
        "pattern row {\n  feature = hole\n  along = x\n  spacing = 25\n  count = 4\n}\n",
    );
    let r = build(&row);
    assert!(r.error.is_none(), "{:?}", r.error);
    let doc = r.document.unwrap();
    let plate = &doc.bodies["plate"];
    // Four holes: six faces of the block and one wall per hole.
    assert_eq!(plate.faces, 10);

    // Each copy's faces carry the copy's name.
    let names = mogambo_document::build_then(&row, &|bodies| {
        vec![mogambo_engine::Command::ExportView {
            bodies: bodies.to_vec(),
            file: String::from("v.mview"),
            chord: None,
        }]
    });
    let view = &names.files["v.mview"];
    let text = String::from_utf8_lossy(view);
    for k in 1..=3 {
        assert!(
            text.contains(&format!("row.{k}:side(spot:h)")),
            "copy {k} unnamed"
        );
    }

    // Half a turn about a vertical axis through the plate's middle puts
    // the one copy at the far end.
    let turn = plate_with(&format!(
        "pattern turn {{\n  feature = hole\n  around = axis(50, 20, 0, 0, 0, 1)\n  count = 2\n  angle = 180 deg\n}}\n\nexpect volume(plate) = {}\n",
        100.0 * 40.0 * 5.0 - 2.0 * hole
    ));
    let r = build(&turn);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn pattern_mistakes_are_explained() {
    for (patterns, needle) in [
        (
            "pattern p {\n  feature = plate\n  along = x\n  spacing = 10\n  count = 2\n}\n",
            "new body",
        ),
        (
            "pattern p {\n  feature = hole\n  along = x\n  count = 2\n}\n",
            "needs `spacing",
        ),
        (
            "pattern p {\n  feature = hole\n  along = x\n  spacing = 10\n  count = 1\n}\n",
            "from 2 to 1000",
        ),
        (
            "pattern p {\n  feature = hole\n  around = z\n  along = x\n  count = 2\n}\n",
            "one of the two",
        ),
        (
            "pattern p {\n  feature = nothing\n  along = x\n  spacing = 10\n  count = 2\n}\n",
            "nothing",
        ),
    ] {
        let report = build(&plate_with(patterns));
        let e = report
            .error
            .unwrap_or_else(|| panic!("no error for {patterns}"));
        assert!(
            e.message.contains(needle),
            "{} does not mention {needle}",
            e.message
        );
    }
}

#[test]
fn blend_mistakes_are_explained() {
    let base = plate_with("");
    for (statement, needle) in [
        (
            "fillet r {\n  body = plate\n  edges = edge(end(plate), side(plate, nowhere))\n  radius = 1\n}\n",
            "no edge lies between",
        ),
        (
            "chamfer c {\n  body = plate\n  edges = edge(end(plate))\n  distance = 1\n}\n",
            "an edge selection is",
        ),
        (
            "fillet r {\n  body = plate\n  edges = edges(end(spot))\n  radius = 1\n}\n",
            "no face matches",
        ),
        (
            "fillet r {\n  body = plate\n  edges = edge(end(plate), side(plate, s1))\n}\n",
            "needs `radius",
        ),
    ] {
        let report = build(&format!("{base}\n{statement}"));
        let e = report
            .error
            .unwrap_or_else(|| panic!("no error for {statement}"));
        assert!(
            e.message.contains(needle),
            "{} does not mention {needle}",
            e.message
        );
    }
}

#[test]
fn a_mirror_reflects_a_feature_and_follows_it() {
    // An off-centre hole mirrored across the plate's middle, x = 50.
    let pi = core::f64::consts::PI;
    let text = plate_with(&format!(
        "mirror other {{\n  feature = hole\n  across = plane(50, 0, 0, 1, 0, 0)\n}}\n\nexpect volume(plate) = {}\nexpect faces(plate) = 8\n",
        100.0 * 40.0 * 5.0 - 2.0 * pi * 9.0 * 5.0
    ));
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // Mirroring onto the original would leave the solid unchanged... a
    // mirror of something that makes a body is refused.
    let bad = plate_with("mirror m {\n  feature = plate\n  across = yz\n}\n");
    let e = build(&bad).error.unwrap();
    assert!(e.message.contains("new body"), "{}", e.message);
}

#[test]
fn a_mirrored_profile_keeps_its_arcs() {
    // A D-shaped boss on the plate, its round side facing +x, mirrored to
    // face -x across x = 50.
    let pi = core::f64::consts::PI;
    let text = plate_with(&format!(
        "sketch d on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point c at (25, 20)
  point a at (25, 15)
  point b at (25, 25)
  point m at (22, 20)
  arc round centre c from a to b
  line upper from b to m
  line lower from m to a
}}

extrude boss {{
  sketch = d
  distance = 3
  operation = join
  body = plate
}}

mirror twin {{
  feature = boss
  across = plane(50, 0, 0, 1, 0, 0)
}}

expect volume(plate) = {}
",
        100.0 * 40.0 * 5.0 - pi * 9.0 * 5.0 + 2.0 * ((pi * 25.0 / 2.0 + 15.0) * 3.0)
    ));
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn a_pipe_swept_along_lines_and_an_arc() {
    let pi = core::f64::consts::PI;
    let length = 20.0 + pi / 2.0 * 10.0 + 20.0;
    let text = format!(
        "{HEAD}sketch section on plane(origin: (0, 0, 0), normal: (1, 0, 0), x: (0, 1, 0)) {{
  point o at (0, 0)
  circle bore centre o radius 2
}}

sketch route on xy {{
  point a at (0, 0)
  point b at (20, 0)
  point c at (20, 10)
  point d at (30, 10)
  point e at (30, 30)
  line run from a to b
  arc bend centre c from b to d
  line rise from d to e
}}

sweep pipe {{
  sketch = section
  path = route
}}

expect volume(pipe) = {}
",
        pi * 4.0 * length
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // A sharp corner is refused with a reason.
    let sharp = text.replace("arc bend centre c from b to d", "line bend from b to d");
    let e = build(&sharp).error.unwrap();
    assert!(e.message.contains("sharply"), "{}", e.message);
}

#[test]
fn a_lofted_transition_with_a_bore() {
    let pi = core::f64::consts::PI;
    let frustum = pi * 30.0 / 3.0 * (400.0 + 200.0 + 100.0);
    let text = format!(
        "{HEAD}sketch inlet on xy {{
  point o at (0, 0)
  circle rim centre o radius 20
}}

sketch outlet on plane(origin: (0, 0, 30), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point o at (0, 0)
  circle rim centre o radius 10
}}

loft nozzle {{
  sketch = inlet
  to = outlet
}}

sketch hole on xy {{
  point o at (0, 0)
  circle bore centre o radius 4
}}

extrude bore {{
  sketch = hole
  distance = 30
  operation = cut
  body = nozzle
}}

expect volume(nozzle) = {}
",
        frustum - pi * 16.0 * 30.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // Profiles with different numbers of curves are refused with a reason.
    let square = text.replace(
        "  point o at (0, 0)\n  circle rim centre o radius 10",
        "  point a at (-5, -5)\n  point b at (5, -5)\n  point c at (5, 5)\n  line ab from a to b\n  line bc from b to c\n  line ca from c to a",
    );
    let e = build(&square).error.unwrap();
    assert!(e.message.contains("as many curves"), "{}", e.message);
}

#[test]
fn a_barrel_lofted_through_a_wider_middle() {
    // Radii 10, 15 and 10 at heights 0, 10 and 20: every section is a
    // circle of radius 10 + 20v(1 − v) at height 20v, so the volume is
    // 3600π.
    let pi = core::f64::consts::PI;
    let ring = |name: &str, z: f64, r: f64| {
        format!(
            "sketch {name} on plane(origin: (0, 0, {z}), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (0, 0)\n  circle rim centre o radius {r}\n}}\n\n"
        )
    };
    let text = format!(
        "{HEAD}{}{}{}{}loft barrel {{\n  sketch = bottom\n  through = middle\n  to = top\n}}\n\nexpect volume(barrel) = {}\n",
        ring("bottom", 0.0, 10.0),
        ring("middle", 10.0, 15.0),
        ring("top", 20.0, 10.0),
        "",
        3600.0 * pi
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // Several sections in between are listed with all(...).
    let two = text
        .replace("through = middle", "through = all(middle, upper)")
        .replace(
            "loft barrel",
            &format!("{}loft barrel", ring("upper", 15.0, 13.0)),
        );
    let r = build(&two);
    assert!(r.error.is_none(), "{:?}", r.error);
    let e = build(&text.replace("through = middle", "through = 3"))
        .error
        .unwrap();
    assert!(e.message.contains("through"), "{}", e.message);
}

#[test]
fn shells_hollow_boxes_and_cups() {
    let pi = core::f64::consts::PI;
    let boxed = format!(
        "{HEAD}sketch outline on xy {{
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 40)
  point d at (0, 40)
  line front from a to b
  line right from b to c
  line back from c to d
  line left from d to a
}}

extrude tray {{
  sketch = outline
  distance = 20
}}

shell hollow {{
  feature = tray
  thickness = 2
}}

expect volume(tray) = {}
expect faces(tray) = 11
",
        60.0 * 40.0 * 20.0 - 56.0 * 36.0 * 18.0
    );
    let r = build(&boxed);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let cup = format!(
        "{HEAD}sketch disc on xy {{
  point o at (0, 0)
  circle rim centre o radius 10
}}

extrude cup {{
  sketch = disc
  distance = 15
}}

shell hollow {{
  feature = cup
  thickness = 1
  open = start
}}

expect volume(cup) = {}
",
        pi * (100.0 * 15.0 - 81.0 * 14.0)
    );
    let r = build(&cup);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn a_shell_follows_arcs_in_the_profile() {
    // An obround: two straight sides joined by half circles.
    let pi = core::f64::consts::PI;
    let (l, r, h, t) = (30.0, 10.0, 20.0, 2.0);
    let area = |r: f64| 2.0 * r * l + pi * r * r;
    let text = format!(
        "{HEAD}sketch slot on xy {{
  point a at (0, -10)
  point b at (30, -10)
  point c at (30, 10)
  point d at (0, 10)
  point e at (30, 0)
  point f at (0, 0)
  line low from a to b
  arc east centre e from b to c
  line high from c to d
  arc west centre f from d to a
}}

extrude box {{
  sketch = slot
  distance = 20
}}

shell hollow {{
  feature = box
  thickness = 2
}}

expect volume(box) = {}
",
        area(r) * h - area(r - t) * (h - t)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn a_revolved_cup_shelled_open_at_the_top() {
    // A rectangle 20 wide and 30 high beside the y axis, turned about it:
    // a solid cylinder. Shelled 2 thick and opened at its top, it is a cup
    // of volume π·20²·30 − π·18²·28.
    let pi = core::f64::consts::PI;
    let text = format!(
        "{HEAD}sketch section on xy {{
  point a at (0, 0)
  point b at (20, 0)
  point c at (20, 30)
  point d at (0, 30)
  line bottom from a to b
  line wall from b to c
  line top from c to d
  line axis from d to a
}}

revolve cup {{
  sketch = section
  axis = y
}}

shell hollow {{
  feature = cup
  thickness = 2
  open = top
}}

expect volume(cup) = {}
",
        pi * (400.0 * 30.0 - 324.0 * 28.0)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // Closed all round, the hollow is a cylinder 18 by 26 inside, a void.
    let closed = text.replace("open = top", "open = none").replace(
        &format!("{}", pi * (400.0 * 30.0 - 324.0 * 28.0)),
        &format!("{}", pi * (400.0 * 30.0 - 324.0 * 26.0)),
    );
    let r = build(&closed);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // The curve on the axis makes no face to open.
    let e = build(&text.replace("open = top", "open = axis"))
        .error
        .unwrap();
    assert!(e.message.contains("axis"), "{}", e.message);
}

#[test]
fn a_duct_bent_along_a_guide() {
    // A 10 square at z = 0 and z = 20, its corner (−5, −5) led along an arc
    // in the plane y = −5: moved, not turned, every level section is the
    // same square, so the volume is 2000.
    let square = |name: &str, z: f64| {
        format!(
            "sketch {name} on plane(origin: (0, 0, {z}), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point a at (-5, -5)
  point b at (5, -5)
  point c at (5, 5)
  point d at (-5, 5)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

"
        )
    };
    let text = format!(
        "{HEAD}{}{}sketch path on plane(origin: (0, -5, 0), normal: (0, -1, 0), x: (1, 0, 0)) {{
  point o at (5, 10)
  point top at (-5, 20)
  point bottom at (-5, 0)
  arc bend centre o from top to bottom
}}

loft duct {{
  sketch = low
  to = high
  guides = path
}}

expect volume(duct) = 2000 within 0.001
",
        square("low", 0.0),
        square("high", 20.0)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn a_quarter_cup_shelled_with_walls_at_its_caps() {
    // The cup's section turned a quarter turn: shelled 2 thick and open at
    // its top, it keeps walls 2 thick at both caps. Its volume, from the
    // closed form in the modelling tests, is 3000π less 28 times the area of
    // the quarter disc of radius 18 at 2 or more from both caps.
    let text = format!(
        "{HEAD}sketch section on xy {{
  point a at (0, 0)
  point b at (20, 0)
  point c at (20, 30)
  point d at (0, 30)
  line bottom from a to b
  line wall from b to c
  line top from c to d
  line axis from d to a
}}

revolve cup {{
  sketch = section
  axis = y
  angle = 90 deg
}}

shell hollow {{
  feature = cup
  thickness = 2
  open = top
}}

expect volume(cup) = 4199.4899584488585 within 0.000001
"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn extrusion_end_conditions() {
    let rect = |name: &str, w: f64, h: f64| {
        format!(
            "sketch {name} on xy {{
  point a at (0, 0)
  point b at ({w}, 0)
  point c at ({w}, {h})
  point d at (0, {h})
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

"
        )
    };
    let check = |text: String| {
        let r = build(&text);
        assert!(r.error.is_none(), "{:?}\n{text}", r.error);
        assert!(r.is_ok(), "{:?}", r.expectations);
    };
    // Mid-plane: 6 in all, 3 each side, so a cut from z = 2 up removes 1.
    check(format!(
        "{HEAD}{}extrude block {{\n  sketch = s\n  distance = 6\n  extent = mid_plane\n}}\n\nexpect volume(block) = 1200\n",
        rect("s", 10.0, 20.0)
    ));
    // Through all: a hole through a plate 10 thick, from a sketch on its
    // bottom face, whatever the plate's thickness.
    check(format!(
        "{HEAD}{}extrude plate {{\n  sketch = s\n  distance = 10\n}}\n\nsketch hole on xy {{\n  point o at (30, 15)\n  circle c centre o radius 5\n}}\n\nextrude bore {{\n  sketch = hole\n  extent = through_all\n  operation = cut\n  body = plate\n}}\n\nexpect volume(plate) = 17214.601836602553\n",
        rect("s", 60.0, 30.0)
    ));
    // Up to a face: a boss sketched 30 up, down to the plate's top at 10.
    check(format!(
        "{HEAD}{}extrude plate {{\n  sketch = s\n  distance = 10\n}}\n\nsketch boss_at on plane(origin: (0, 0, 30), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (30, 15)\n  point a at (25, 10)\n  point b at (35, 10)\n  point c at (35, 20)\n  point d at (25, 20)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude boss {{\n  sketch = boss_at\n  up_to = end(plate)\n  operation = join\n  body = plate\n}}\n\nexpect volume(plate) = 20000\n",
        rect("s", 60.0, 30.0)
    ));
    // Draft: a square 20 on a side, 10 high, its sides drafted 10 degrees
    // inward: a frustum with a top of side 20 − 2·10·tan 10°.
    check(format!(
        "{HEAD}{}extrude frustum {{\n  sketch = s\n  distance = 10\n  draft = 10 deg\n}}\n\nexpect volume(frustum) = 3336.1470160004915 within 0.000001\n",
        rect("s", 20.0, 20.0)
    ));
    // A drafted circle is a cone.
    check(format!(
        "{HEAD}sketch s on xy {{\n  point o at (0, 0)\n  circle c centre o radius 8\n}}\n\nextrude cone {{\n  sketch = s\n  distance = 10\n  draft = 10 deg\n}}\n\nexpect volume(cone) = 1600.0198933430142 within 0.000001\n"
    ));
}

#[test]
fn holes_plain_counterbored_countersunk_and_tapped() {
    // A plate 60 by 30 by 10, and two holes from a sketch on its top face.
    let plate = "sketch base on xy {
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 30)
  point d at (0, 30)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}

extrude plate {
  sketch = base
  distance = 10
}

sketch spots on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {
  point p1 at (12, 15)
  point p2 at (48, 15)
}

";
    let check = |hole: &str, volume: f64| {
        let text = format!(
            "{HEAD}{plate}hole h {{\n  sketch = spots\n  body = plate\n{hole}}}\n\nexpect volume(plate) = {volume} within 0.000001\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{:?}\n{text}", r.error);
        assert!(r.is_ok(), "{:?}\n{text}", r.expectations);
    };
    // M6 clearance (6.6) through the plate.
    check("  size = M6\n", 17315.761120048144);
    // Counterbored for a socket head: 11 across, 6.4 deep.
    check(
        "  size = M6\n  counterbore_diameter = 11\n  counterbore_depth = 6.4\n",
        16537.249327747362,
    );
    // Countersunk at 90 degrees to 13.44 across.
    check(
        "  size = M6\n  countersink_diameter = 13.44\n  countersink_angle = 90 deg\n",
        16989.462640144728,
    );
    // Tapped M6: the 5 mm tap drill, 8 deep.
    check(
        "  size = M6\n  fit = tapped\n  depth = 8\n",
        17685.84073464102,
    );
}

#[test]
fn sketches_on_faces() {
    // A plate 60 by 30 by 10; its top face holds a boss's sketch, in the
    // plate's own coordinates, and then the points of two holes.
    let plate = "sketch base on xy {
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 30)
  point d at (0, 30)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}

extrude plate {
  sketch = base
  distance = 10
}

";
    let boss = format!(
        "{HEAD}{plate}sketch top on end(plate) {{\n  point o at (30, 15)\n  circle rim centre o radius 5\n}}\n\nextrude boss {{\n  sketch = top\n  distance = 5\n  operation = join\n  body = plate\n}}\n\nexpect volume(plate) = 18392.699081698724 within 0.000001\n"
    );
    let r = build(&boss);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let holes = format!(
        "{HEAD}{plate}sketch spots on end(plate) {{\n  point p1 at (12, 15)\n  point p2 at (48, 15)\n}}\n\nhole h {{\n  sketch = spots\n  body = plate\n  size = M6\n}}\n\nexpect volume(plate) = 17315.761120048144 within 0.000001\n"
    );
    let r = build(&holes);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // The document writes the face back as it was given.
    let written = mogambo_document::format(&holes).unwrap();
    assert!(
        written.contains("sketch spots on end(plate) {"),
        "{written}"
    );
}

#[test]
fn reference_planes() {
    // A plate 10 thick; a plane 5 above its top holds a disc that is
    // extruded back down to the top: a boss 5 high.
    let text = format!(
        "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 30)
  point d at (0, 30)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude plate {{
  sketch = base
  distance = 10
}}

plane above = offset(end(plate), 5)
plane higher = offset(above, 2.5)

sketch disc on above {{
  point o at (30, 15)
  circle rim centre o radius 5
}}

extrude boss {{
  sketch = disc
  up_to = end(plate)
  operation = join
  body = plate
}}

expect volume(plate) = {} within 0.000001
",
        18000.0 + core::f64::consts::PI * 25.0 * 5.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let written = mogambo_document::format(&text).unwrap();
    assert!(
        written.contains("plane above = offset(end(plate), 5)"),
        "{written}"
    );
    // A plane must be defined before it is used, and only once.
    let e = build(&text.replace("on above", "on missing"))
        .error
        .unwrap();
    assert!(e.message.contains("not a plane"), "{}", e.message);
    let e = build(&text.replace("plane higher", "plane above"))
        .error
        .unwrap();
    assert!(e.message.contains("defined already"), "{}", e.message);
}

#[test]
fn merged_faces_are_named_by_their_parts() {
    // A plate and a wall joined flush along the plate's back: the two back
    // faces merge into one, which a fillet names by both.
    let text = format!(
        "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 30)
  point d at (0, 30)
  line front from a to b
  line right from b to c
  line back from c to d
  line left from d to a
}}

extrude plate {{
  sketch = base
  distance = 10
}}

sketch strip on end(plate) {{
  point a at (0, 20)
  point b at (60, 20)
  point c at (60, 30)
  point d at (0, 30)
  line front from a to b
  line right from b to c
  line back from c to d
  line left from d to a
}}

extrude wall {{
  sketch = strip
  distance = 20
  operation = join
  body = plate
}}

fillet round {{
  body = plate
  edges = edge(merged(side(plate, back), side(wall, back)), end(wall))
  radius = 2
}}

expect volume(plate) = {} within 0.000001
",
        18000.0 + 12000.0 - (4.0 - core::f64::consts::PI) * 60.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn every_example_builds_and_meets_its_expectations() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format/examples");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "mogprt"))
        .collect();
    names.sort();
    assert!(names.len() >= 6, "{names:?}");
    for path in names {
        let text = std::fs::read_to_string(&path).unwrap();
        let r = build(&text);
        assert!(r.error.is_none(), "{}: {:?}", path.display(), r.error);
        assert!(r.is_ok(), "{}: {:?}", path.display(), r.expectations);
        // Examples are kept in canonical form.
        assert_eq!(
            mogambo_document::format(&text).unwrap(),
            text,
            "{} is not formatted",
            path.display()
        );
    }
}

#[test]
fn driven_dimensions_measure_the_solved_sketch() {
    // A right triangle with legs 30 and 40 set by dimensions: its
    // hypotenuse is driven, 50, and sets how far the triangle is extruded.
    let text = format!(
        "{HEAD}sketch tri on xy {{
  point a at (0, 0)
  point b at (28, 1)
  point c at (1, 38)
  line base from a to b
  line upright from a to c
  line slope from b to c
  fixed a at (0, 0)
  horizontal base
  vertical upright
  distance a b = 30
  distance a c = 40
  driven hyp: distance b c
  driven corner: angle base upright
  driven drop: point_line_distance a slope
}}

extrude wedge {{
  sketch = tri
  distance = hyp / 10
}}

expect volume(wedge) = 3000
"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // Its other measures: a right angle, and the height on the hypotenuse.
    let more = text.replace("distance = hyp / 10", "distance = corner / 90 deg * drop");
    let r = build(&more.replace("= 3000", "= 14400"));
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let written = mogambo_document::format(&text).unwrap();
    assert!(
        written.contains("  driven hyp: distance b c\n"),
        "{written}"
    );
    // A name is taken once, and what is measured must exist.
    let e = build(&text.replace("driven corner", "driven hyp"))
        .error
        .unwrap();
    assert!(e.message.contains("defined already"), "{}", e.message);
    let e = build(&text.replace("distance b c", "radius base"))
        .error
        .unwrap();
    assert!(e.message.contains("does not have"), "{}", e.message);
}

#[test]
fn interference_between_bodies_is_measured() {
    // A 20 cube and a 10 cube: apart, touching, and overlapping by a slab
    // 10 by 10 by 4.
    let cube = |name: &str, x: f64, side: f64| {
        format!(
            "sketch {name}_s on xy {{\n  point a at ({x}, 0)\n  point b at ({}, 0)\n  point c at ({}, {side})\n  point d at ({x}, {side})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = {side}\n}}\n\n",
            x + side,
            x + side
        )
    };
    for (x, overlap) in [(30.0, 0.0), (20.0, 0.0), (16.0, 400.0)] {
        let text = format!(
            "{HEAD}{}{}expect interference(big, small) = {overlap}\n",
            cube("big", 0.0, 20.0),
            cube("small", x, 10.0)
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{x}: {:?}", r.error);
        assert!(r.is_ok(), "{x}: {:?}", r.expectations);
        let written = mogambo_document::format(&text).unwrap();
        assert!(
            written.contains("expect interference(big, small) = "),
            "{written}"
        );
    }
    // A clash is caught: these overlap, so expecting none fails.
    let text = format!(
        "{HEAD}{}{}expect interference(big, small) = 0\n",
        cube("big", 0.0, 20.0),
        cube("small", 16.0, 10.0)
    );
    let r = build(&text);
    assert!(r.error.is_none() && !r.is_ok());
    let e = build(&text.replace("interference(big, small)", "interference(big)"))
        .error
        .unwrap();
    assert!(e.message.contains("two bodies"), "{}", e.message);
}

#[test]
fn holes_go_into_the_body_from_either_side() {
    // A plate 60 by 30 by 10 on the origin planes: holes placed on the
    // plane under it go up into it, as holes placed on its top go down.
    let plate = "sketch base on xy {
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 30)
  point d at (0, 30)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}

extrude plate {
  sketch = base
  distance = 10
}

";
    let pi = std::f64::consts::PI;
    for on in [
        "xy",
        "plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0))",
    ] {
        for (depth, removed) in [("", pi * 9.0 * 10.0), ("  depth = 4\n", pi * 9.0 * 4.0)] {
            let text = format!(
                "{HEAD}{plate}sketch spots on {on} {{\n  point p at (30, 15)\n}}\n\nhole h {{\n  sketch = spots\n  body = plate\n  diameter = 6\n{depth}}}\n\nexpect volume(plate) = {} within 0.000001\n",
                18000.0 - removed
            );
            let r = build(&text);
            assert!(r.error.is_none(), "{:?}\n{text}", r.error);
            assert!(r.is_ok(), "{:?}\n{text}", r.expectations);
        }
    }
}

#[test]
fn bodies_combine() {
    // A 20 by 20 by 10 block and a 10 cube that overlaps it by 5 by 10 by 10.
    let block = |name: &str, x: f64, side: f64| {
        format!(
            "sketch {name}_s on xy {{\n  point a at ({x}, 0)\n  point b at ({}, 0)\n  point c at ({}, {side})\n  point d at ({x}, {side})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = 10\n}}\n\n",
            x + side,
            x + side
        )
    };
    let parts = format!(
        "{HEAD}{}{}",
        block("base", 0.0, 20.0),
        block("boss", 15.0, 10.0)
    );
    for (operation, volume) in [("join", 4500.0), ("cut", 3500.0), ("intersect", 500.0)] {
        let text = format!(
            "{parts}combine both {{\n  body = base\n  with = boss\n  operation = {operation}\n}}\n\nexpect volume(base) = {volume}\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{operation}: {:?}", r.error);
        assert!(r.is_ok(), "{operation}: {:?}", r.expectations);
        let written = mogambo_document::format(&text).unwrap();
        let block = format!(
            "combine both {{\n  body = base\n  with = boss\n  operation = {operation}\n}}\n"
        );
        assert!(written.contains(&block), "{written}");
        // The other body is gone, unless it is kept.
        let gone = build(&format!("{text}expect volume(boss) = 1000\n"));
        assert!(!gone.is_ok(), "{operation}");
        let kept = text.replace("operation = ", "keep = yes\n  operation = ");
        let r = build(&format!("{kept}expect volume(boss) = 1000\n"));
        assert!(
            r.error.is_none() && r.is_ok(),
            "{operation}: {:?} {:?}",
            r.error,
            r.expectations
        );
    }
    let e = build(&format!(
        "{parts}combine both {{\n  body = base\n  with = base\n  operation = join\n}}\n"
    ))
    .error
    .unwrap();
    assert!(e.message.contains("itself"), "{}", e.message);
    let e = build(&format!(
        "{parts}combine both {{\n  body = base\n  with = boss\n}}\n"
    ))
    .error
    .unwrap();
    assert!(e.message.contains("operation"), "{}", e.message);
}

#[test]
fn bodies_move() {
    // A 20 by 20 by 10 block and a 10 cube clear of it; the cube slid 10
    // back overlaps the block by 5 by 10 by 10, and turned a quarter turn
    // about z from there lands wholly outside it again.
    let block = |name: &str, x: f64, side: f64| {
        format!(
            "sketch {name}_s on xy {{\n  point a at ({x}, 0)\n  point b at ({}, 0)\n  point c at ({}, {side})\n  point d at ({x}, {side})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = 10\n}}\n\n",
            x + side,
            x + side
        )
    };
    let parts = format!(
        "{HEAD}{}{}",
        block("base", 0.0, 20.0),
        block("cube", 25.0, 10.0)
    );
    let slide = "move slide {\n  body = cube\n  along = vector(-2, 0, 0)\n  distance = 10\n}\n\n";
    let turn = "move turn {\n  body = cube\n  around = z\n  angle = 90 deg\n}\n\n";
    for (moves, overlap) in [("", 0.0), (slide, 500.0), (&format!("{slide}{turn}"), 0.0)] {
        let text = format!(
            "{parts}{moves}expect interference(base, cube) = {overlap}\nexpect volume(cube) = 1000\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{moves}: {:?}", r.error);
        assert!(r.is_ok(), "{moves}: {:?}", r.expectations);
    }
    let written = mogambo_document::format(&format!("{parts}{slide}{turn}")).unwrap();
    assert!(
        written.contains(slide) && written.contains(turn.trim_end()),
        "{written}"
    );
    let e = build(&format!("{parts}move m {{\n  body = cube\n}}\n"))
        .error
        .unwrap();
    assert!(e.message.contains("one of the two"), "{}", e.message);
}

#[test]
fn bodies_copy() {
    // A 20 by 20 by 10 block, copied, the copy slid 30 along x and a 4 by 4
    // pocket 3 deep cut into the copy's top, named as the copy's face.
    let text = format!(
        "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (20, 0)
  point c at (20, 20)
  point d at (0, 20)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude block {{
  sketch = base
  distance = 10
}}

copy twin {{
  body = block
}}

move apart {{
  body = twin
  along = x
  distance = 30
}}

sketch pocket on of(twin, end(block)) {{
  point a at (2, 2)
  point b at (6, 2)
  point c at (6, 6)
  point d at (2, 6)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude cut {{
  sketch = pocket
  distance = -3
  operation = cut
  body = twin
}}

expect volume(block) = 4000
expect volume(twin) = 4000 - 4 * 4 * 3
expect interference(block, twin) = 0
"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(
        mogambo_document::format(&text)
            .unwrap()
            .replace("kernel 1\n\n", "kernel 1\n"),
        text
    );
}

#[test]
fn bodies_split() {
    // A 20 by 20 by 10 block cut 4 up: 6 above and 4 below; and cut on a
    // slant through its middle, into equal halves.
    let block = format!(
        "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (20, 0)
  point c at (20, 20)
  point d at (0, 20)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude block {{
  sketch = base
  distance = 10
}}

"
    );
    for (at, ahead, behind) in [
        ("plane(0, 0, 4, 0, 0, 1)", 2400.0, 1600.0),
        ("plane(10, 10, 5, 1, 0, 1)", 2000.0, 2000.0),
    ] {
        let text = format!(
            "{block}split top {{\n  body = block\n  at = {at}\n}}\n\nexpect volume(top) = {ahead}\nexpect volume(block) = {behind}\nexpect interference(top, block) = 0\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{at}: {:?}", r.error);
        assert!(r.is_ok(), "{at}: {:?}", r.expectations);
    }
    // Both cut faces can be written: a quarter round of radius 3 about the
    // block's corner, 3 deep, is cut into each part from the face the
    // split left on it.
    let pocket = |name: &str, face: &str, body: &str| {
        format!(
            "sketch {name}_s on {face} {{\n  point o at (0, 0)\n  circle c centre o radius 3\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = -3\n  operation = cut\n  body = {body}\n}}\n\n"
        )
    };
    let quarter = "3.141592653589793 * 9 / 4 * 3";
    let text = format!(
        "{block}split top {{\n  body = block\n  at = plane(0, 0, 4, 0, 0, 1)\n}}\n\n{}{}expect volume(top) = 2400 - {quarter}\nexpect volume(block) = 1600 - {quarter}\n",
        pocket("up", "start(top)", "top"),
        pocket("down", "rest(top)", "block")
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // A plane that misses the body cuts nothing.
    let e = build(&format!(
        "{block}split top {{\n  body = block\n  at = plane(0, 0, 40, 0, 0, 1)\n}}\n"
    ))
    .error
    .unwrap();
    assert!(e.message.contains("does not pass through"), "{}", e.message);
}

#[test]
fn fillet_corners_where_edges_meet_at_other_angles() {
    // A prism on an equilateral triangle of side 40, 10 high, its upright
    // edges and the rim of its top rounded to radius 2: the top corners,
    // where edges meet at 60 and 90 degrees, are a ball's. By hand: the
    // triangle moved in by the radius, grown back round, below the round's
    // height; above it, grown by less and less, as a quarter circle.
    let text = format!(
        "{HEAD}param side = 40 mm
param height = 10 mm
param round = 2 mm
param root3 = 1.7320508075688772
param pi = 3.141592653589793
param inner = side - 2 * root3 * round

sketch base on xy {{
  point a at (0, 0)
  point b at (side, 0)
  point c at (side / 2, side * root3 / 2)
  line ab from a to b
  line bc from b to c
  line ca from c to a
}}

extrude prism {{
  sketch = base
  distance = height
}}

fillet rounds {{
  body = prism
  edges = all(edges(end(prism)), edge(side(prism, ab), side(prism, bc)), edge(side(prism, bc), side(prism, ca)), edge(side(prism, ca), side(prism, ab)))
  radius = round
}}

expect volume(prism) = (height - round) * (root3 / 4 * inner * inner + 3 * inner * round + pi * round * round) + root3 / 4 * inner * inner * round + 3 * inner * pi * round * round / 4 + pi * 2 * round * round * round / 3 within 0.000001 %
expect faces(prism) = 14
"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn fillet_corners_on_a_hexagonal_prism() {
    // A prism on a regular hexagon of side 20, 12 high, rounded to radius 3
    // on its upright edges and both rims: twelve corners, each where edges
    // meet at 120 and 90 degrees. By hand, as for the triangle: the hexagon
    // moved in by the radius has sides shorter by 2 r / root 3.
    let text = format!(
        "{HEAD}param side = 20 mm
param height = 12 mm
param round = 3 mm
param root3 = 1.7320508075688772
param pi = 3.141592653589793
param inner = side - 2 * round / root3
param core = 3 * root3 / 2 * inner * inner

sketch base on xy {{
  point p1 at (side, 0)
  point p2 at (side / 2, side * root3 / 2)
  point p3 at (-side / 2, side * root3 / 2)
  point p4 at (-side, 0)
  point p5 at (-side / 2, -side * root3 / 2)
  point p6 at (side / 2, -side * root3 / 2)
  line s1 from p1 to p2
  line s2 from p2 to p3
  line s3 from p3 to p4
  line s4 from p4 to p5
  line s5 from p5 to p6
  line s6 from p6 to p1
}}

extrude prism {{
  sketch = base
  distance = height
}}

fillet rounds {{
  body = prism
  edges = all(edges(end(prism)), edges(start(prism)), edge(side(prism, s1), side(prism, s2)), edge(side(prism, s2), side(prism, s3)), edge(side(prism, s3), side(prism, s4)), edge(side(prism, s4), side(prism, s5)), edge(side(prism, s5), side(prism, s6)), edge(side(prism, s6), side(prism, s1)))
  radius = round
}}

expect volume(prism) = (height - 2 * round) * (core + 6 * inner * round + pi * round * round) + 2 * (core * round + 6 * inner * pi * round * round / 4 + pi * 2 * round * round * round / 3) within 0.000001 %
expect faces(prism) = 38
"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn shells_of_bodies_changed_by_later_features() {
    // A 40 by 30 by 20 box with a 10 square boss 5 high on its top, or a
    // 10 square pocket 5 deep in it, hollowed to walls of 2. By hand: the
    // hollow of the box is 36 by 26 by 16; the boss adds a 6 square core 5
    // high to it; the pocket's walls and floor take a 14 square block 5
    // high from it. Opening the bottom carries the hollow 2 further down.
    let rect = |name: &str, plane: &str, x: f64, y: f64, w: f64, d: f64| {
        format!(
            "sketch {name} on {plane} {{\n  point a at ({x}, {y})\n  point b at ({}, {y})\n  point c at ({}, {})\n  point d at ({x}, {})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\n",
            x + w,
            x + w,
            y + d,
            y + d
        )
    };
    let top = "plane(origin: (0, 0, 20), normal: (0, 0, 1), x: (1, 0, 0))";
    let base = format!(
        "{HEAD}{}extrude box {{\n  sketch = base\n  distance = 20\n}}\n\n{}",
        rect("base", "xy", 0.0, 0.0, 40.0, 30.0),
        rect("mark", top, 15.0, 10.0, 10.0, 10.0)
    );
    let boss =
        "extrude boss {\n  sketch = mark\n  distance = 5\n  operation = join\n  body = box\n}\n\n";
    let pocket = "extrude pocket {\n  sketch = mark\n  distance = -5\n  operation = cut\n  body = box\n}\n\n";
    for (feature, open, outer, inner) in [
        ("", "", 24000.0, 36.0 * 26.0 * 16.0),
        (boss, "", 24500.0, 36.0 * 26.0 * 16.0 + 36.0 * 5.0),
        (pocket, "", 23500.0, 36.0 * 26.0 * 16.0 - 14.0 * 14.0 * 5.0),
        (
            boss,
            "  open = start(box)\n",
            24500.0,
            36.0 * 26.0 * 18.0 + 36.0 * 5.0,
        ),
    ] {
        let text = format!(
            "{base}{feature}shell hollow {{\n  body = box\n  thickness = 2\n{open}}}\n\nexpect volume(box) = {}\n",
            outer - inner
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{feature}{open}: {:?}", r.error);
        assert!(r.is_ok(), "{feature}{open}: {:?}", r.expectations);
    }
}

#[test]
fn shells_of_prisms_with_slanted_walls_and_what_is_refused() {
    // Prisms on an equilateral triangle of side 40 and on a regular hexagon
    // of side 20, 12 high, hollowed to walls of 2: the hollow is the
    // outline moved in by 2, 8 high. Walls meet at 60 and at 120 degrees.
    let root3 = 3.0_f64.sqrt();
    let h = 20.0 * root3 / 2.0;
    let triangle = format!(
        "  point p1 at (0, 0)\n  point p2 at (40, 0)\n  point p3 at (20, {})\n  line s1 from p1 to p2\n  line s2 from p2 to p3\n  line s3 from p3 to p1\n",
        20.0 * root3
    );
    let hexagon = format!(
        "  point p1 at (20, 0)\n  point p2 at (10, {h})\n  point p3 at (-10, {h})\n  point p4 at (-20, 0)\n  point p5 at (-10, -{h})\n  point p6 at (10, -{h})\n  line s1 from p1 to p2\n  line s2 from p2 to p3\n  line s3 from p3 to p4\n  line s4 from p4 to p5\n  line s5 from p5 to p6\n  line s6 from p6 to p1\n"
    );
    let tri_in = 40.0 - 2.0 * root3 * 2.0;
    let hex_in = 20.0 - 2.0 * 2.0 / root3;
    for (outline, outer, inner) in [
        (
            &triangle,
            root3 / 4.0 * 1600.0,
            root3 / 4.0 * tri_in * tri_in,
        ),
        (
            &hexagon,
            3.0 * root3 / 2.0 * 400.0,
            3.0 * root3 / 2.0 * hex_in * hex_in,
        ),
    ] {
        let text = format!(
            "{HEAD}sketch base on xy {{\n{outline}}}\n\nextrude prism {{\n  sketch = base\n  distance = 12\n}}\n\nshell hollow {{\n  body = prism\n  thickness = 2\n}}\n\nexpect volume(prism) = {} within 0.0000001 %\n",
            outer * 12.0 - inner * 8.0
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{:?}", r.error);
        assert!(r.is_ok(), "{:?}", r.expectations);
    }
    // A box with one upright edge rounded no more than the wall is thick
    // is refused, with the reason.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude box {{\n  sketch = base\n  distance = 20\n}}\n\nfillet round {{\n  body = box\n  edges = edge(side(box, ab), side(box, bc))\n  radius = 1.5\n}}\n\nshell hollow {{\n  body = box\n  thickness = 2\n}}\n"
    );
    let e = build(&text).error.unwrap();
    assert!(
        e.message.contains("bodies are hollowed so far when"),
        "{}",
        e.message
    );
    // Walls thicker than half the body leave nothing to hollow.
    let text = format!(
        "{HEAD}sketch base on xy {{\n{triangle}}}\n\nextrude prism {{\n  sketch = base\n  distance = 3\n}}\n\nshell hollow {{\n  body = prism\n  thickness = 2\n}}\n"
    );
    let e = build(&text).error.unwrap();
    assert!(
        e.message.contains("nothing left to hollow"),
        "{}",
        e.message
    );
}

#[test]
fn a_shell_s_inner_faces_can_be_written() {
    // A 40 by 30 by 20 box hollowed to walls of 2. A sketch on the inside
    // of its floor, `of(hollow, start(box))`, has its origin under a
    // corner of the box, so of a circle of radius 6 about it three
    // quarters lie outside the box and one over it, whichever way the
    // axes run. A post that shape, 3 high, is joined from the floor's
    // level: it adds the three quarters outside, and of the quarter over
    // the box what is in the hollow, where both coordinates pass 2: by
    // hand, the area under the arc from 2 to root 32, less a 2 high strip.
    // This sum was corrected after a first one, which forgot the part
    // outside the box, disagreed with what was built. It was then checked
    // two other ways: strip by strip with Simpson's rule, 93.549494, and by
    // counting the cells of a fine grid, 93.5503, against 93.549498 here.
    let (r, a, b) = (6.0_f64, 2.0_f64, 32.0_f64.sqrt());
    let under =
        |x: f64| 0.5 * (x * (r * r - x * x).sqrt() + r * r * mogambo_math::scalar::asin(x / r));
    let area = 0.75 * std::f64::consts::PI * r * r + under(b) - under(a) - 2.0 * (b - a);
    let text = format!(
        "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (40, 0)
  point c at (40, 30)
  point d at (0, 30)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude box {{
  sketch = base
  distance = 20
}}

shell hollow {{
  body = box
  thickness = 2
}}

sketch mark on of(hollow, start(box)) {{
  point o at (0, 0)
  circle c centre o radius 6
}}

extrude post {{
  sketch = mark
  distance = 3
  operation = join
  body = box
}}

expect volume(box) = {} within 0.000001 %
",
        24000.0 - 36.0 * 26.0 * 16.0 + 3.0 * area
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn shells_of_bodies_with_round_holes_and_bosses() {
    // A 40 by 30 by 20 box, hollowed to walls of 2 after a round feature
    // of radius 5 is made at its middle. By hand, from the box's hollow of
    // 36 by 26 by 16: a hole through it leaves a tube of radius 7 standing
    // in the hollow; a hole 6 deep leaves a plug of radius 7 hanging 6 into
    // it; a boss 8 high adds a core of radius 3, 8 high. And a rod of
    // radius 10, 12 long, is hollow to radius 8 over 8 of its length.
    let pi = std::f64::consts::PI;
    let box_hollow = 36.0 * 26.0 * 16.0;
    let boxed = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude box {\n  sketch = base\n  distance = 20\n}\n\nsketch mark on plane(origin: (0, 0, 20), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point o at (20, 15)\n  circle c centre o radius 5\n}\n\n";
    let round = |distance: &str, operation: &str| {
        format!(
            "extrude round {{\n  sketch = mark\n  distance = {distance}\n  operation = {operation}\n  body = box\n}}\n\n"
        )
    };
    for (what, feature, outer, hollow) in [
        (
            "through",
            round("-20", "cut"),
            24000.0 - pi * 25.0 * 20.0,
            box_hollow - pi * 49.0 * 16.0,
        ),
        (
            "blind",
            round("-6", "cut"),
            24000.0 - pi * 25.0 * 6.0,
            box_hollow - pi * 49.0 * 6.0,
        ),
        (
            "boss",
            round("8", "join"),
            24000.0 + pi * 25.0 * 8.0,
            box_hollow + pi * 9.0 * 8.0,
        ),
    ] {
        let text = format!(
            "{HEAD}{boxed}{feature}shell hollow {{\n  body = box\n  thickness = 2\n}}\n\nexpect volume(box) = {} within 0.0000001 %\n",
            outer - hollow
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\nshell hollow {{\n  body = rod\n  thickness = 2\n}}\n\nexpect volume(rod) = {} within 0.0000001 %\n",
        pi * 100.0 * 12.0 - pi * 64.0 * 8.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "rod: {:?}", r.error);
    assert!(r.is_ok(), "rod: {:?}", r.expectations);
}

#[test]
fn shells_of_bodies_with_rounds_and_ball_corners() {
    // A 40 by 30 by 20 box with rounds of radius 5, hollowed to walls of
    // 2. By hand: the hollow is the box moved in by the wall, its rounds
    // smaller by it.
    let pi = std::f64::consts::PI;
    let boxed = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude box {\n  sketch = base\n  distance = 20\n}\n\n";
    // One upright edge rounded, open above and below: a frame whose
    // section is the outline less the outline moved in.
    let outline = |l: f64, w: f64, r: f64| l * w - (1.0 - pi / 4.0) * r * r;
    let text = format!(
        "{HEAD}{boxed}fillet round {{\n  body = box\n  edges = edge(side(box, ab), side(box, bc))\n  radius = 5\n}}\n\nshell hollow {{\n  body = box\n  thickness = 2\n  open = all(end(box), start(box))\n}}\n\nexpect volume(box) = {} within 0.0000001 %\n",
        (outline(40.0, 30.0, 5.0) - outline(36.0, 26.0, 3.0)) * 20.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "one round: {:?}", r.error);
    assert!(r.is_ok(), "one round: {:?}", r.expectations);
    // All four upright edges and the rim of the floor rounded, with a
    // ball at each lower corner, open above: a tray. A box so rounded,
    // l by w by h with radius r: above the round's height its outline
    // with four rounded corners; below, the floor's rim rounded too.
    let tray = |l: f64, w: f64, h: f64, r: f64| {
        (h - r) * (l * w - (4.0 - pi) * r * r)
            + (l - 2.0 * r) * (w - 2.0 * r) * r
            + (l + w - 4.0 * r) * pi * r * r / 2.0
            + 2.0 * pi * r * r * r / 3.0
    };
    let text = format!(
        "{HEAD}{boxed}fillet rounds {{\n  body = box\n  edges = all(edges(start(box)), edge(side(box, ab), side(box, bc)), edge(side(box, bc), side(box, cd)), edge(side(box, cd), side(box, da)), edge(side(box, da), side(box, ab)))\n  radius = 5\n}}\n\nshell hollow {{\n  body = box\n  thickness = 2\n  open = end(box)\n}}\n\nexpect volume(box) = {} within 0.0000001 %\n",
        tray(40.0, 30.0, 20.0, 5.0) - tray(36.0, 26.0, 18.0, 3.0)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "tray: {:?}", r.error);
    assert!(r.is_ok(), "tray: {:?}", r.expectations);
    // The reference enclosure's shape, made the other way about: rounded
    // first, radius 3, then hollowed as it stands to walls of 2, so that
    // the inside is rounded too; then four holes of 3.4 through the floor
    // and one of 9 through an end wall.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at (100, 0)\n  point c at (100, 60)\n  point d at (0, 60)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude box {{\n  sketch = base\n  distance = 30\n}}\n\nfillet rounds {{\n  body = box\n  edges = all(edges(start(box)), edge(side(box, ab), side(box, bc)), edge(side(box, bc), side(box, cd)), edge(side(box, cd), side(box, da)), edge(side(box, da), side(box, ab)))\n  radius = 3\n}}\n\nshell hollow {{\n  body = box\n  thickness = 2\n  open = end(box)\n}}\n\nsketch mounts on xy {{\n  point m1 at (8, 8)\n  point m2 at (92, 8)\n  point m3 at (92, 52)\n  point m4 at (8, 52)\n}}\n\nhole mounting {{\n  sketch = mounts\n  body = box\n  size = M3\n  depth = 3\n}}\n\nsketch entry on side(box, bc) {{\n  point o at (30, 15)\n  circle rim centre o diameter 9\n}}\n\nextrude cable {{\n  sketch = entry\n  distance = -3\n  operation = cut\n  body = box\n}}\n\nexpect volume(box) = {} within 0.0000001 %\n",
        tray(100.0, 60.0, 30.0, 3.0)
            - tray(96.0, 56.0, 28.0, 1.0)
            - 4.0 * pi * 1.7 * 1.7 * 2.0
            - pi * 4.5 * 4.5 * 2.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "enclosure: {:?}", r.error);
    assert!(r.is_ok(), "enclosure: {:?}", r.expectations);
}

#[test]
fn shells_of_bodies_whose_flat_faces_have_arcs_in_their_outlines() {
    // A 40 by 30 by 20 box with upright edges rounded to radius 5 and
    // hollowed to walls of 2: its top and floor have outlines of straight
    // edges and arcs. By hand, the outline's area times the height, less
    // the outline moved in by the wall, as high as the hollow.
    let pi = std::f64::consts::PI;
    let boxed = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude box {\n  sketch = base\n  distance = 20\n}\n\n";
    let outline = |l: f64, w: f64, r: f64, corners: f64| l * w - corners * (1.0 - pi / 4.0) * r * r;
    let one = "edge(side(box, ab), side(box, bc))";
    let four = "all(edge(side(box, ab), side(box, bc)), edge(side(box, bc), side(box, cd)), edge(side(box, cd), side(box, da)), edge(side(box, da), side(box, ab)))";
    for (edges, corners, open, hollow_height) in [
        (one, 1.0, "", 16.0),
        (four, 4.0, "", 16.0),
        (one, 1.0, "  open = end(box)\n", 18.0),
    ] {
        let text = format!(
            "{HEAD}{boxed}fillet round {{\n  body = box\n  edges = {edges}\n  radius = 5\n}}\n\nshell hollow {{\n  body = box\n  thickness = 2\n{open}}}\n\nexpect volume(box) = {} within 0.0000001 %\n",
            outline(40.0, 30.0, 5.0, corners) * 20.0
                - outline(36.0, 26.0, 3.0, corners) * hollow_height
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{corners} {open}: {:?}", r.error);
        assert!(r.is_ok(), "{corners} {open}: {:?}", r.expectations);
    }
}

#[test]
fn shells_of_bodies_with_cones() {
    let pi = std::f64::consts::PI;
    let frustum = |a: f64, b: f64, h: f64| pi * h / 3.0 * (a * a + a * b + b * b);
    // A cone from radius 20 to radius 10 over 30, hollowed to walls of 2.
    // By hand: the cone's side moves in along its normal, so at any height
    // the hollow's radius is less by 2 over the cosine of the cone's
    // slope, root 1000 over 30; and it runs from 2 up to 28.
    let less = 2.0 * 1000.0_f64.sqrt() / 30.0;
    let at = |z: f64| 20.0 - z / 3.0 - less;
    let text = format!(
        "{HEAD}sketch wide on xy {{\n  point o at (0, 0)\n  circle rim centre o radius 20\n}}\n\nsketch narrow on plane(origin: (0, 0, 30), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (0, 0)\n  circle rim centre o radius 10\n}}\n\nloft cone {{\n  sketch = wide\n  to = narrow\n}}\n\nshell hollow {{\n  body = cone\n  thickness = 2\n}}\n\nexpect volume(cone) = {} within 0.0000001 %\n",
        frustum(20.0, 10.0, 30.0) - frustum(at(2.0), at(28.0), 26.0)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "cone: {:?}", r.error);
    assert!(r.is_ok(), "cone: {:?}", r.expectations);
    // A rod of radius 10, 12 long, its top rim chamfered by 2, hollowed to
    // walls of 2. By hand: the hollow is a cylinder of radius 8 from 2 up
    // to where the chamfer's inside meets it, 12 less 2 root 2, then a
    // cone in to radius 10 less 2 root 2 at height 10.
    let step = 2.0 * 2.0_f64.sqrt();
    let outer = pi * 100.0 * 10.0 + frustum(10.0, 8.0, 2.0);
    let inner = pi * 64.0 * (12.0 - step - 2.0) + frustum(8.0, 10.0 - step, step - 2.0);
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\nchamfer bevel {{\n  body = rod\n  edges = edges(end(rod))\n  distance = 2\n}}\n\nshell hollow {{\n  body = rod\n  thickness = 2\n}}\n\nexpect volume(rod) = {} within 0.0000001 %\n",
        outer - inner
    );
    let r = build(&text);
    assert!(r.error.is_none(), "chamfered rod: {:?}", r.error);
    assert!(r.is_ok(), "chamfered rod: {:?}", r.expectations);
}

#[test]
fn shells_of_bodies_with_countersunk_holes() {
    // A 40 by 30 by 10 plate with a hole of radius 3 through its middle,
    // countersunk to radius 6 at 45 degrees, hollowed to walls of 1.5. By
    // hand: the plate's hollow is 37 by 27 by 7, from 1.5 up to 8.5, less
    // the plug left round the hole: a cylinder of radius 4.5 up to where
    // the countersink's inside meets it, 8.5 less 1.5 root 2, then a cone
    // out to radius 4.5 and 1.5 root 2 at the hollow's ceiling.
    let pi = std::f64::consts::PI;
    let frustum = |a: f64, b: f64, h: f64| pi * h / 3.0 * (a * a + a * b + b * b);
    let step = 1.5 * 2.0_f64.sqrt();
    let outer = 40.0 * 30.0 * 10.0 - pi * 9.0 * 7.0 - frustum(3.0, 6.0, 3.0);
    let plug = pi * 4.5 * 4.5 * (8.5 - step - 1.5) + frustum(4.5, 4.5 + step, step);
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude plate {{\n  sketch = base\n  distance = 10\n}}\n\nsketch spot on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (20, 15)\n}}\n\nhole sunk {{\n  sketch = spot\n  body = plate\n  diameter = 6\n  countersink_diameter = 12\n  countersink_angle = 90 deg\n}}\n\nshell hollow {{\n  body = plate\n  thickness = 1.5\n}}\n\nexpect volume(plate) = {} within 0.0000001 %\n",
        outer - (37.0 * 27.0 * 7.0 - plug)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn patterns_at_the_points_of_a_sketch() {
    // A 60 by 40 by 5 plate with a 4 square peg 3 high, repeated at three
    // more points of a sketch: four pegs of 48 each. A fifth point that a
    // line uses takes no copy. Moving a point with a parameter moves its
    // peg: half off the plate's edge it still adds the whole of itself.
    // This sum was corrected after a first one, which added more for the
    // overhang, disagreed with what was built. Checked again slice by
    // slice: the plate up to 5, then four 4 square pegs that do not
    // overlap, 3 high, wherever they stand.
    let text = |x: f64| {
        format!(
            "{HEAD}param x = {x}

sketch base on xy {{
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 40)
  point d at (0, 40)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude plate {{
  sketch = base
  distance = 5
}}

sketch foot on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point a at (5, 5)
  point b at (9, 5)
  point c at (9, 9)
  point d at (5, 9)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude peg {{
  sketch = foot
  distance = 3
  operation = join
  body = plate
}}

sketch spots on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point first at (7, 7)
  point second at (30, 7)
  point third at (x, 30)
  point fourth at (15, 30)
  point e1 at (40, 20)
  point e2 at (45, 20)
  line mark from e1 to e2
}}

pattern pegs {{
  feature = peg
  at = spots
  from = first
}}

expect volume(plate) = {}
",
            12000.0 + 4.0 * 48.0
        )
    };
    for x in [50.0, 60.0] {
        let r = build(&text(x));
        assert!(r.error.is_none(), "{x}: {:?}", r.error);
        assert!(r.is_ok(), "{x}: {:?}", r.expectations);
    }
    let written = mogambo_document::format(&text(50.0)).unwrap();
    assert!(
        written.contains("pattern pegs {\n  feature = peg\n  at = spots\n  from = first\n}\n"),
        "{written}"
    );
    let e = build(&text(50.0).replace("from = first", "from = e1"))
        .error
        .unwrap();
    assert!(e.message.contains("stands free"), "{}", e.message);
    let e = build(&text(50.0).replace("  from = first\n", ""))
        .error
        .unwrap();
    assert!(e.message.contains("from"), "{}", e.message);
}

#[test]
fn patterns_of_bodies() {
    // A 10 cube repeated four times in a row. 12 apart the copies stand
    // clear: one body of four lumps, 4000 in all and 24 faces. 8 apart
    // each overlaps the next by 2: by hand, a bar 34 long, 3400, whose
    // top, bottom and long sides each run on as one flat, 6 faces.
    let cube = "sketch base on xy {\n  point a at (0, 0)\n  point b at (10, 0)\n  point c at (10, 10)\n  point d at (0, 10)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude cube {\n  sketch = base\n  distance = 10\n}\n\n";
    for (spacing, volume) in [(12.0, 4000.0), (8.0, 3400.0)] {
        let text = format!(
            "{HEAD}{cube}pattern row {{\n  body = cube\n  count = 4\n  along = x\n  spacing = {spacing}\n}}\n\nexpect volume(cube) = {volume}\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{spacing}: {:?}", r.error);
        assert!(r.is_ok(), "{spacing}: {:?}", r.expectations);
    }
    // A copy's face can be written: a sketch on the top of the third cube
    // has its origin at a corner of it, so a circle of radius 1.5 there
    // cuts a quarter of itself, 1 deep.
    let text = format!(
        "{HEAD}{cube}pattern row {{\n  body = cube\n  count = 4\n  along = x\n  spacing = 12\n}}\n\nsketch mark on of(row, 3, end(cube)) {{\n  point o at (0, 0)\n  circle c centre o radius 1.5\n}}\n\nextrude dent {{\n  sketch = mark\n  distance = -1\n  operation = cut\n  body = cube\n}}\n\nexpect volume(cube) = 4000 - 3.141592653589793 * 1.5 * 1.5 / 4\n"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn patterns_along_a_path() {
    // A 60 by 40 by 5 plate with a ridge 3 high along its far end, from
    // x = 56, and a 4 square peg 3 high about (7, 7). A path on the plate
    // runs 40 along x from the peg, then a quarter turn of radius 10 up to
    // (57, 17): 40 and 5 pi long. By hand:
    // five places 10 apart stand on the straight, clear of the ridge and
    // of one another: five pegs of 48;
    // three places spread over the whole path put the last peg at the
    // path's end, over x from 55 to 59, where all but a 1 by 4 strip of it
    // is already ridge: 48, 48 and 12.
    let text = |count: u32, spacing: &str| {
        format!(
            "{HEAD}sketch base on xy {{
  point a at (0, 0)
  point b at (60, 0)
  point c at (60, 40)
  point d at (0, 40)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude plate {{
  sketch = base
  distance = 5
}}

sketch strip on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point a at (56, 0)
  point b at (60, 0)
  point c at (60, 40)
  point d at (56, 40)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude ridge {{
  sketch = strip
  distance = 3
  operation = join
  body = plate
}}

sketch foot on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point a at (5, 5)
  point b at (9, 5)
  point c at (9, 9)
  point d at (5, 9)
  line ab from a to b
  line bc from b to c
  line cd from c to d
  line da from d to a
}}

extrude peg {{
  sketch = foot
  distance = 3
  operation = join
  body = plate
}}

sketch track on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{
  point s at (7, 7)
  point m at (47, 7)
  point o at (47, 17)
  point e at (57, 17)
  line run from s to m
  arc bend centre o from m to e
}}

pattern pegs {{
  feature = peg
  count = {count}
  along = track
  from = s
{spacing}}}

"
        )
    };
    let base = 60.0 * 40.0 * 5.0 + 4.0 * 40.0 * 3.0;
    for (count, spacing, pegs) in [
        (5, "  spacing = 10\n", 5.0 * 48.0),
        (3, "", 48.0 + 48.0 + 12.0),
    ] {
        let r = build(&format!(
            "{}expect volume(plate) = {}\n",
            text(count, spacing),
            base + pegs
        ));
        assert!(r.error.is_none(), "{count}: {:?}", r.error);
        assert!(r.is_ok(), "{count}: {:?}", r.expectations);
    }
    let e = build(&text(5, "  spacing = 20\n")).error.unwrap();
    assert!(e.message.contains("too short"), "{}", e.message);
    let e = build(&text(3, "").replace("from = s", "from = o"))
        .error
        .unwrap();
    assert!(e.message.contains("not at an end"), "{}", e.message);
}

#[test]
fn faces_pushed_out_and_in() {
    // A 40 by 30 by 20 box, with a 10 square boss 5 high on its top.
    let pi = std::f64::consts::PI;
    let boxed = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude box {\n  sketch = base\n  distance = 20\n}\n\n";
    let boss = "sketch pad on plane(origin: (0, 0, 20), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point a at (15, 10)\n  point b at (25, 10)\n  point c at (25, 20)\n  point d at (15, 20)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude boss {\n  sketch = pad\n  distance = 5\n  operation = join\n  body = box\n}\n\n";
    let push = |face: &str, distance: f64| {
        format!("push moved {{\n  face = {face}\n  distance = {distance}\n}}\n\n")
    };
    // By hand, each as the body's volume and the face's area times how far:
    for (what, features, volume, faces) in [
        // the box's top out by 5 and in by 5: a box 25 and 15 high;
        (
            "top out",
            format!("{boxed}{}", push("end(box)", 5.0)),
            40.0 * 30.0 * 25.0,
            6.0,
        ),
        (
            "top in",
            format!("{boxed}{}", push("end(box)", -5.0)),
            40.0 * 30.0 * 15.0,
            6.0,
        ),
        // a side out by 3: a box 43 long;
        (
            "side out",
            format!("{boxed}{}", push("side(box, bc)", 3.0)),
            43.0 * 30.0 * 20.0,
            6.0,
        ),
        // the boss's top out by 3: a boss 8 high;
        (
            "boss out",
            format!("{boxed}{boss}{}", push("end(boss)", 3.0)),
            24000.0 + 800.0,
            11.0,
        ),
        // the box's top, which has the boss standing in it, out by 2 and
        // in by 2: the top's 1100 times 2 more or less, the boss's foot
        // staying where it was.
        (
            "round boss out",
            format!("{boxed}{boss}{}", push("end(box)", 2.0)),
            24500.0 + 2200.0,
            11.0,
        ),
        (
            "round boss in",
            format!("{boxed}{boss}{}", push("end(box)", -2.0)),
            24500.0 - 2200.0,
            11.0,
        ),
    ] {
        let text =
            format!("{HEAD}{features}expect volume(box) = {volume}\nexpect faces(box) = {faces}\n");
        let r = build(&text);
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    // A rod's end in by 4, and the face where it now is can be written.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\n{}sketch mark on end(moved) {{\n  point o at (0, 0)\n  circle c centre o radius 3\n}}\n\nexpect volume(rod) = {}\n",
        push("end(rod)", -4.0),
        pi * 100.0 * 8.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "rod: {:?}", r.error);
    assert!(r.is_ok(), "rod: {:?}", r.expectations);
    // Out by 4, its round wall carries on: by hand, a rod 16 long.
    let out = text.replace("distance = -4", "distance = 4").replace(
        &format!("{}", pi * 100.0 * 8.0),
        &format!("{}", pi * 100.0 * 16.0),
    );
    let r = build(&out);
    assert!(r.error.is_none(), "rod out: {:?}", r.error);
    assert!(r.is_ok(), "rod out: {:?}", r.expectations);
    // A wedge on a triangle 40 wide and 30 high, 10 long: its foot pushed
    // out by 2 is a triangle 32 high, larger as the square of 32 over 30.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (20, 30)\n  line ab from a to b\n  line bc from b to c\n  line ca from c to a\n}}\n\nextrude wedge {{\n  sketch = base\n  distance = 10\n}}\n\n{}expect volume(wedge) = {} within 0.0000001 %\n",
        push("side(wedge, ab)", 2.0),
        600.0 * (32.0 / 30.0) * (32.0 / 30.0) * 10.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "wedge: {:?}", r.error);
    assert!(r.is_ok(), "wedge: {:?}", r.expectations);
    // A rod's round wall pushed out by 2: by hand a rod of radius 12,
    // still 12 long, with its three faces.
    let pi = std::f64::consts::PI;
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\n{}expect volume(rod) = {} within 0.0000001 %\nexpect area(rod) = {} within 0.0000001 %\nexpect faces(rod) = 3\n",
        push("side(rod, c)", 2.0),
        pi * 144.0 * 12.0,
        2.0 * pi * 144.0 + 2.0 * pi * 12.0 * 12.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "rod: {:?}", r.error);
    assert!(r.is_ok(), "rod: {:?}", r.expectations);
}

#[test]
fn faces_pushed_between_leaning_neighbours() {
    // A bar 10 long whose section is a trapezium: 40 wide at the foot, 20
    // wide 20 up, so each sloping side comes in 1 for every 2 up. Pushing
    // the top or the foot carries the sloping sides on. By hand, the
    // section's area, half the sum of foot and top times the height, times
    // the length:
    let bar = "sketch section on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (30, 20)\n  point d at (10, 20)\n  line foot from a to b\n  line right from b to c\n  line top from c to d\n  line left from d to a\n}\n\nextrude bar {\n  sketch = section\n  distance = 10\n}\n\n";
    for (what, face, distance, area) in [
        // the top out by 5 is 15 wide, 25 up;
        ("top out", "side(bar, top)", 5.0, (40.0 + 15.0) / 2.0 * 25.0),
        // in by 5, 25 wide, 15 up;
        ("top in", "side(bar, top)", -5.0, (40.0 + 25.0) / 2.0 * 15.0),
        // the foot out by 4 is 44 wide, 24 below the top;
        (
            "foot out",
            "side(bar, foot)",
            4.0,
            (44.0 + 20.0) / 2.0 * 24.0,
        ),
        // and in by 4, 36 wide, 16 below it.
        (
            "foot in",
            "side(bar, foot)",
            -4.0,
            (36.0 + 20.0) / 2.0 * 16.0,
        ),
    ] {
        let text = format!(
            "{HEAD}{bar}push moved {{\n  face = {face}\n  distance = {distance}\n}}\n\nexpect volume(bar) = {} within 0.0000001 %\nexpect faces(bar) = 6\n",
            area * 10.0
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    // Pushed out by 20 the sloping sides meet along a ridge and the top is
    // gone: by hand a bar whose section is a triangle 40 wide and 40 high,
    // with five faces, its sloping sides each the root of 20^2 + 40^2 long.
    let text = format!(
        "{HEAD}{bar}push moved {{\n  face = side(bar, top)\n  distance = 20\n}}\n\nexpect volume(bar) = 8000 within 0.0000001 %\nexpect area(bar) = {} within 0.0000001 %\nexpect faces(bar) = 5\n",
        2.0 * 800.0 + 400.0 + 2.0 * 10.0 * 2000.0_f64.sqrt()
    );
    let r = build(&text);
    assert!(r.error.is_none(), "to the ridge: {:?}", r.error);
    assert!(r.is_ok(), "to the ridge: {:?}", r.expectations);
    // Further than that it cannot go, and says where the sides meet.
    let text = format!("{HEAD}{bar}push moved {{\n  face = side(bar, top)\n  distance = 25\n}}\n");
    let e = build(&text).error.unwrap();
    assert!(e.message.contains("meet 20"), "{}", e.message);
}

#[test]
fn a_pushed_face_loses_an_edge() {
    // A block that tapers, every side leaning in at 45 degrees. Its foot
    // is a trapezium, 40 wide in front, 8 wide 30 behind; at a height h
    // every side has come in by h, so the front is at y = h, the back at
    // y = 30 - h, and the slanting sides, which run 16 across for 30 back
    // and so are 34 long, are at x = (16 y + 34 h) / 30 and its mirror
    // in x = 20. The back edge is then 8 - 1.2 h wide and is gone at
    // h = 20/3, above which the section is a triangle.
    //   Up to 20/3 the section is (24 - 34 h / 15)(30 - 2 h), whose sum
    // from 0 to a is 720 a - 58 a^2 + 68 a^3 / 45. Above, with
    // w = 40 - 10 h / 3 the width in front, the triangle is 15 w^2 / 32,
    // whose sum from a to b is (w(a)^3 - w(b)^3) 3 / 64.
    //   The block is made 3 high, and its top pushed out by 5, to 8, past
    // where the back edge goes: its top is then a triangle, and it has
    // six faces, the back one now a triangle ending at a point.
    let below = |a: f64| 720.0 * a - 58.0 * a * a + 68.0 * a * a * a / 45.0;
    let front = |h: f64| 40.0 - 10.0 * h / 3.0;
    let cube = |w: f64| w * w * w;
    let above = |a: f64, b: f64| (cube(front(a)) - cube(front(b))) * 3.0 / 64.0;
    let block = "sketch foot on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (24, 30)\n  point d at (16, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nsketch head on plane(origin: (0, 0, 3), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point a at (5, 3)\n  point b at (35, 3)\n  point c at (22.2, 27)\n  point d at (17.8, 27)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nloft taper {\n  sketch = foot\n  to = head\n}\n\n";
    let made = format!(
        "{HEAD}{block}expect volume(taper) = {} within 0.0000001 %\nexpect faces(taper) = 6\n",
        below(3.0)
    );
    let r = build(&made);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let pushed = format!(
        "{HEAD}{block}push higher {{\n  face = at(taper, 20, 10, 3)\n  distance = 5\n}}\n\nexpect volume(taper) = {} within 0.0000001 %\nexpect faces(taper) = 6\n",
        below(20.0 / 3.0) + above(20.0 / 3.0, 8.0)
    );
    let r = build(&pushed);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // A 40 by 30 by 10 block with one edge chamfered by 2: the chamfer
    // is root 2 in from the edge it took away, and pushed out by that it
    // comes to the edge again: by hand the block as it was.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude plate {{\n  sketch = base\n  distance = 10\n}}\n\nchamfer cut {{\n  body = plate\n  edges = edge(end(plate), side(plate, ab))\n  distance = 2\n}}\n\npush back {{\n  face = at(plate, 20, 1, 9)\n  distance = {}\n}}\n\nexpect volume(plate) = 12000 within 0.0000001 %\nexpect area(plate) = 3800 within 0.0000001 %\nexpect faces(plate) = 6\n",
        2.0_f64.sqrt()
    );
    let r = build(&text);
    assert!(r.error.is_none(), "chamfer: {:?}", r.error);
    assert!(r.is_ok(), "chamfer: {:?}", r.expectations);
}

#[test]
fn a_join_does_not_depend_on_where_a_round_face_s_seam_falls() {
    // A rod of radius 10, 12 long, and 4 more of the same rod joined on
    // its end from a sketch whose axes are turned any way about the rod's
    // axis: by hand, a rod 16 long each time, and a rod has three faces,
    // its two ends and one wall, wherever the seams of the two pieces fell.
    let pi = std::f64::consts::PI;
    for (x, faces) in [
        ("(1, 0, 0)", 3),
        ("(0.6, 0.8, 0)", 3),
        ("(0, 1, 0)", 3),
        ("(-1, 0, 0)", 3),
        ("(0.28, -0.96, 0)", 3),
    ] {
        let text = format!(
            "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\nsketch top on plane(origin: (0, 0, 12), normal: (0, 0, 1), x: {x}) {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude more {{\n  sketch = top\n  distance = 4\n  operation = join\n  body = rod\n}}\n\nexpect volume(rod) = {} within 0.0000001 %\nexpect area(rod) = {} within 0.0000001 %\nexpect faces(rod) = {faces}\n",
            pi * 100.0 * 16.0,
            2.0 * pi * 100.0 + 2.0 * pi * 10.0 * 16.0
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{x}: {:?}", r.error);
        assert!(r.is_ok(), "{x}: {:?}", r.expectations);
    }
}

#[test]
fn joins_of_cones_balls_and_rings_do_not_depend_on_their_seams() {
    // Each is two pieces of one round surface, joined where they meet, the
    // second drawn on a plane turned about the axis so that its seam falls
    // elsewhere. By hand: a cone from radius 20 to 10 over 30; a ball of
    // radius 10; a ring of radius 20 and section radius 5.
    let pi = std::f64::consts::PI;
    let through = |x: &str, n: &str| format!("plane(origin: (0, 0, 0), normal: {n}, x: {x})");
    // Planes through the z axis, their y along it: one as drawn, one turned.
    let planes = [
        through("(1, 0, 0)", "(0, -1, 0)"),
        through("(0.6, 0.8, 0)", "(0.8, -0.6, 0)"),
        through("(0, 1, 0)", "(1, 0, 0)"),
    ];
    for second in &planes {
        let first = &planes[0];
        let ball = format!(
            "{HEAD}sketch upper on {first} {{\n  point o at (0, 0)\n  point a at (10, 0)\n  point b at (0, 10)\n  line oa from o to a\n  arc top centre o from a to b\n  line bo from b to o\n}}\n\nrevolve ball {{\n  sketch = upper\n  axis = y\n}}\n\nsketch lower on {second} {{\n  point o at (0, 0)\n  point a at (10, 0)\n  point c at (0, -10)\n  line oc from o to c\n  arc under centre o from c to a\n  line ao from a to o\n}}\n\nrevolve rest {{\n  sketch = lower\n  axis = y\n  operation = join\n  body = ball\n}}\n\nexpect volume(ball) = {} within 0.0000001 %\nexpect area(ball) = {} within 0.0000001 %\n",
            4.0 / 3.0 * pi * 1000.0,
            4.0 * pi * 100.0
        );
        let ring = format!(
            "{HEAD}sketch upper on {first} {{\n  point c at (20, 0)\n  point p at (25, 0)\n  point q at (15, 0)\n  arc over centre c from p to q\n  line qp from q to p\n}}\n\nrevolve ring {{\n  sketch = upper\n  axis = y\n}}\n\nsketch lower on {second} {{\n  point c at (20, 0)\n  point p at (25, 0)\n  point q at (15, 0)\n  arc under centre c from q to p\n  line pq from p to q\n}}\n\nrevolve rest {{\n  sketch = lower\n  axis = y\n  operation = join\n  body = ring\n}}\n\nexpect volume(ring) = {} within 0.0000001 %\nexpect area(ring) = {} within 0.0000001 %\n",
            2.0 * pi * pi * 20.0 * 25.0,
            4.0 * pi * pi * 20.0 * 5.0
        );
        for (what, text) in [("ball", &ball), ("ring", &ring)] {
            let r = build(text);
            assert!(r.error.is_none(), "{what} on {second}: {:?}", r.error);
            assert!(r.is_ok(), "{what} on {second}: {:?}", r.expectations);
        }
    }
    for x in ["(1, 0, 0)", "(0.6, 0.8, 0)", "(0, 1, 0)", "(-1, 0, 0)"] {
        let cone = format!(
            "{HEAD}sketch wide on xy {{\n  point o at (0, 0)\n  circle rim centre o radius 20\n}}\n\nsketch middle on plane(origin: (0, 0, 15), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (0, 0)\n  circle rim centre o radius 15\n}}\n\nloft cone {{\n  sketch = wide\n  to = middle\n}}\n\nsketch again on plane(origin: (0, 0, 15), normal: (0, 0, 1), x: {x}) {{\n  point o at (0, 0)\n  circle rim centre o radius 15\n}}\n\nsketch narrow on plane(origin: (0, 0, 30), normal: (0, 0, 1), x: {x}) {{\n  point o at (0, 0)\n  circle rim centre o radius 10\n}}\n\nloft rest {{\n  sketch = again\n  to = narrow\n  operation = join\n  body = cone\n}}\n\nexpect volume(cone) = {} within 0.0000001 %\nexpect area(cone) = {} within 0.0000001 %\nexpect faces(cone) = 3\n",
            pi * 30.0 / 3.0 * (400.0 + 200.0 + 100.0),
            // Its two ends, and its side: pi (R + r) times the slant.
            pi * (400.0 + 100.0) + pi * 30.0 * (900.0_f64 + 100.0).sqrt()
        );
        let r = build(&cone);
        assert!(r.error.is_none(), "cone turned to {x}: {:?}", r.error);
        assert!(r.is_ok(), "cone turned to {x}: {:?}", r.expectations);
    }
}

/// A folder of its own under the system's temporary one, emptied first.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mogambo-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A 10 mm cube as another system might write it, in metres.
const CUBE: &str = include_str!("../../mogambo-exchange/tests/data/cube-metres.step");

#[test]
fn a_document_imports_a_solid_and_names_its_faces() {
    use mogambo_document::{Files, build_in};
    let dir = scratch("import");
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::write(dir.join("parts/cube.step"), CUBE).unwrap();
    let files = Files::in_folder(&dir);
    // The cube is 10 mm a side, whatever unit its file was written in: by
    // hand, 1000, with six faces of 100. Any of its faces pushed out by 5
    // adds 500.
    let text = format!(
        "{HEAD}import cube from \"parts/cube.step\"\n\nexpect volume(cube) = 1000\nexpect area(cube) = 600\nexpect faces(cube) = 6\n"
    );
    let r = build_in(&text, &files, &|_| Vec::new());
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(
        mogambo_document::format(&text)
            .unwrap()
            .replace("kernel 1\n\n", "kernel 1\n"),
        text
    );
    for n in 1..=6 {
        let pushed = format!(
            "{HEAD}import cube from \"parts/cube.step\"\n\npush out {{\n  face = face(cube, {n})\n  distance = 5\n}}\n\nexpect volume(cube) = 1500\n"
        );
        let r = build_in(&pushed, &files, &|_| Vec::new());
        assert!(r.error.is_none(), "face {n}: {:?}", r.error);
        assert!(r.is_ok(), "face {n}: {:?}", r.expectations);
    }
    // There is no seventh face, and a document built with no folder reads
    // no file.
    let e = build_in(
        &format!("{HEAD}import cube from \"parts/cube.step\"\n\npush out {{\n  face = face(cube, 7)\n  distance = 5\n}}\n"),
        &files,
        &|_| Vec::new(),
    )
    .error
    .unwrap();
    assert!(e.message.contains("no face"), "{}", e.message);
    let e = build(&text).error.unwrap();
    assert!(e.message.contains("no folder"), "{}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_document_reads_no_file_outside_its_folder() {
    use mogambo_document::{Files, build_in};
    // A folder for the document, and beside it a file it must not reach,
    // which is a perfectly good STEP file: only where it lies is wrong.
    let root = scratch("confined");
    let folder = root.join("project");
    std::fs::create_dir_all(folder.join("parts")).unwrap();
    std::fs::write(folder.join("parts/cube.step"), CUBE).unwrap();
    std::fs::write(root.join("secret.step"), CUBE).unwrap();
    std::fs::write(folder.join("notes.txt"), "not a part").unwrap();
    let files = Files::in_folder(&folder);
    let outside = root.join("secret.step");
    let import = |name: &str| {
        build_in(
            &format!("{HEAD}import part from \"{name}\"\n"),
            &files,
            &|_| Vec::new(),
        )
    };
    assert!(import("parts/cube.step").error.is_none());
    assert!(import("./parts/cube.step").error.is_none());
    let absolute = outside.to_string_lossy().replace('\\', "/");
    for (name, why) in [
        (absolute.as_str(), "not"),
        ("../secret.step", "not inside"),
        ("parts/../../secret.step", "not inside"),
        ("parts/../../../../../../etc/passwd", "not"),
        ("..\\secret.step", "not a plain path"),
        ("C:/Windows/win.step", "not a plain path"),
        ("file:///etc/passwd.step", "not a plain path"),
        ("~/.ssh/id_rsa", "not"),
        ("~/secret.step", "not inside"),
        ("notes.txt", "not a kind of file"),
        ("parts", "not a kind of file"),
        ("parts/cube.step/", "not a kind of file"),
        ("missing.step", "no file"),
        ("", "needs a name"),
    ] {
        let e = import(name)
            .error
            .unwrap_or_else(|| panic!("{name:?} was read"));
        assert_eq!(e.code, "file", "{name:?}: {}", e.message);
        assert!(e.message.contains(why), "{name:?}: {}", e.message);
    }
    // A link inside the folder that leads out of it is not followed out,
    // though its name is plain and ends as a STEP file's does; one that
    // stays inside is read.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside, folder.join("looks-innocent.step")).unwrap();
        symlink(&root, folder.join("up")).unwrap();
        symlink(folder.join("parts/cube.step"), folder.join("alias.step")).unwrap();
        for name in ["looks-innocent.step", "up/secret.step"] {
            let e = import(name)
                .error
                .unwrap_or_else(|| panic!("{name:?} was read"));
            assert!(
                e.message.contains("leads outside"),
                "{name:?}: {}",
                e.message
            );
        }
        assert!(import("alias.step").error.is_none());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn several_solids_in_one_file_are_bodies_that_can_be_written() {
    use mogambo_document::{Files, build_exporting, build_in};
    use mogambo_engine::Command;
    // Two blocks written to one STEP file: 20 by 20 by 10, and a 10 cube
    // standing clear of it.
    let block = |name: &str, x: f64, side: f64| {
        format!(
            "sketch {name}_s on xy {{\n  point a at ({x}, 0)\n  point b at ({}, 0)\n  point c at ({}, {side})\n  point d at ({x}, {side})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = 10\n}}\n\n",
            x + side,
            x + side
        )
    };
    let made = build_exporting(
        &format!(
            "{HEAD}{}{}",
            block("base", 0.0, 20.0),
            block("cube", 30.0, 10.0)
        ),
        &[Command::ExportStep {
            bodies: vec![String::from("base"), String::from("cube")],
            file: String::from("pair.step"),
        }],
    );
    assert!(made.error.is_none(), "{:?}", made.error);
    let dir = scratch("pair");
    std::fs::write(dir.join("pair.step"), &made.files["pair.step"]).unwrap();
    // Imported as `pair`, they are the bodies pair.1 and pair.2, in the
    // file's order, and each can be measured, moved and joined by name.
    // By hand: 4000 and 1000, apart; and with the cube slid 15 back, where
    // it overlaps the block by 5 by 10 by 10, and joined to it, 4000 +
    // 1000 - 500. Expectations are checked when the whole document is
    // built, so the two states are two documents.
    let files = Files::in_folder(&dir);
    let apart = format!(
        "{HEAD}import pair from \"pair.step\"\n\nexpect volume(pair.1) = 4000\nexpect volume(pair.2) = 1000\nexpect interference(pair.1, pair.2) = 0\n"
    );
    let joined = format!(
        "{HEAD}import pair from \"pair.step\"\n\nmove nearer {{\n  body = pair.2\n  along = x\n  distance = -15\n}}\n\ncombine both {{\n  body = pair.1\n  with = pair.2\n  operation = join\n}}\n\nexpect volume(pair.1) = 4500\n"
    );
    for text in [&apart, &joined] {
        let r = build_in(text, &files, &|_| Vec::new());
        assert!(r.error.is_none(), "{:?}", r.error);
        assert!(r.is_ok(), "{:?}", r.expectations);
        let written = mogambo_document::format(text).unwrap();
        assert_eq!(written.replace("kernel 1\n\n", "kernel 1\n"), **text);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn faces_are_named_by_a_point_on_them() {
    use mogambo_document::{Files, build_in};
    let pi = std::f64::consts::PI;
    let dir = scratch("at");
    std::fs::write(dir.join("cube.step"), CUBE).unwrap();
    let files = Files::in_folder(&dir);
    let cube = format!("{HEAD}import cube from \"cube.step\"\n\n");
    let push = |name: &str, at: &str, by: f64| {
        format!("push {name} {{\n  face = at(cube, {at})\n  distance = {by}\n}}\n\n")
    };
    // The imported cube is 10 a side, from the origin. Its top is found by
    // a point on it, wherever the file lists it, and pushed out by 5; the
    // top is then at 15, and found there: by hand, 1500 and 2000.
    for (what, features, volume) in [
        ("once", push("up", "5, 5, 10", 5.0), 1500.0),
        (
            "twice",
            format!(
                "{}{}",
                push("up", "5, 5, 10", 5.0),
                push("more", "5, 5, 15", 5.0)
            ),
            2000.0,
        ),
        // A side, by a point on it, in by 2: 8 by 10 by 10.
        ("side", push("thin", "10, 3, 7", -2.0), 800.0),
    ] {
        let r = build_in(
            &format!("{cube}{features}expect volume(cube) = {volume}\n"),
            &files,
            &|_| Vec::new(),
        );
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    // A point is caught within a hundredth of a face and given to the
    // nearest, measured exactly: a thousandth in from an edge it is on its
    // face, and five thousandths above the top it is still the top's; two
    // hundredths off it finds none, and on an edge it lies on two.
    let above = format!(
        "{cube}{}expect volume(cube) = 1500\n",
        push("up", "5, 5, 10.005", 5.0)
    );
    let r = build_in(&above, &files, &|_| Vec::new());
    assert!(
        r.error.is_none() && r.is_ok(),
        "{:?} {:?}",
        r.error,
        r.expectations
    );
    let near_edge = format!(
        "{cube}{}expect volume(cube) = 1500\n",
        push("up", "9.999, 5, 10", 5.0)
    );
    let r = build_in(&near_edge, &files, &|_| Vec::new());
    assert!(
        r.error.is_none() && r.is_ok(),
        "{:?} {:?}",
        r.error,
        r.expectations
    );
    for (at, why) in [
        ("5, 5, 12", "no face"),
        ("5, 5, 5", "no face"),
        ("5, 5, 10.02", "no face"),
        ("10, 5, 10", "meet"),
    ] {
        let e = build_in(&format!("{cube}{}", push("up", at, 5.0)), &files, &|_| {
            Vec::new()
        })
        .error
        .unwrap_or_else(|| panic!("{at} found a face"));
        assert!(e.message.contains(why), "{at}: {}", e.message);
    }
    // On a body made here too, and on a round face: a rod of radius 10, 12
    // long, hollowed to walls of 2 and opened at the end found at its
    // middle; and its round wall, found by a point on it.
    let rod = format!(
        "{HEAD}sketch base on xy {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude rod {{\n  sketch = base\n  distance = 12\n}}\n\n"
    );
    let r = build(&format!(
        "{rod}shell hollow {{\n  body = rod\n  thickness = 2\n  open = at(rod, 0, 0, 12)\n}}\n\nexpect volume(rod) = {} within 0.0000001 %\n",
        pi * 100.0 * 12.0 - pi * 64.0 * 10.0
    ));
    assert!(r.error.is_none(), "rod: {:?}", r.error);
    assert!(r.is_ok(), "rod: {:?}", r.expectations);
    // Its round wall is found by a point on it, on its seam or off it,
    // or written to two places only: pushed out by 1 it is, by hand, a
    // rod of radius 11, which pushing either end would not give.
    for at in ["10, 0, 6", "0, 10, 6", "-6, 8, 3", "7.07, 7.07, 6"] {
        let text = format!(
            "{rod}push out {{\n  face = at(rod, {at})\n  distance = 1\n}}\n\nexpect volume(rod) = {} within 0.0000001 %\n",
            pi * 121.0 * 12.0
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{at}: {:?}", r.error);
        assert!(r.is_ok(), "{at}: {:?}", r.expectations);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_point_finds_a_face_of_a_freeform_body() {
    // The barrel: radii 10, 15 and 10 at heights 0, 10 and 20, 3600 pi.
    // Its top is found by a point on it, and a boss of radius 2, 3 high,
    // is joined there: by hand, 12 pi more. Its freeform side is found by
    // points on its widest ring, written exactly or to three places.
    let pi = core::f64::consts::PI;
    let ring = |name: &str, z: f64, r: f64| {
        format!(
            "sketch {name} on plane(origin: (0, 0, {z}), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (0, 0)\n  circle rim centre o radius {r}\n}}\n\n"
        )
    };
    let barrel = format!(
        "{HEAD}{}{}{}loft barrel {{\n  sketch = bottom\n  through = middle\n  to = top\n}}\n\n",
        ring("bottom", 0.0, 10.0),
        ring("middle", 10.0, 15.0),
        ring("top", 20.0, 10.0)
    );
    let text = format!(
        "{barrel}sketch foot on at(barrel, 3, -4, 20) {{\n  point o at (0, 0)\n  circle c centre o radius 2\n}}\n\nextrude boss {{\n  sketch = foot\n  distance = 3\n  operation = join\n  body = barrel\n}}\n\nexpect volume(barrel) = {} within 0.000001 %\n",
        3600.0 * pi + 12.0 * pi
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    for at in ["0, 15, 10", "0, -15, 10", "10.607, 10.607, 10"] {
        let e = build(&format!(
            "{barrel}push out {{\n  face = at(barrel, {at})\n  distance = 1\n}}\n"
        ))
        .error
        .unwrap();
        assert!(
            e.message.contains("barrel:") && e.message.contains("is neither flat nor"),
            "{at}: {}",
            e.message
        );
    }
    // The side is two faces, meeting along the barrel where y is nothing:
    // a point there is on their edge, and is told so.
    let e = build(&format!(
        "{barrel}push out {{\n  face = at(barrel, 15, 0, 10)\n  distance = 1\n}}\n"
    ))
    .error
    .unwrap();
    assert!(e.message.contains("meet"), "{}", e.message);
    // Off the barrel there is no face, and it says which is nearest.
    let e = build(&format!(
        "{barrel}push out {{\n  face = at(barrel, 16, 0, 10)\n  distance = 1\n}}\n"
    ))
    .error
    .unwrap();
    assert!(
        e.message.contains("no face") && e.message.contains("away"),
        "{}",
        e.message
    );
}

#[test]
fn deleting_a_round_hole_or_boss() {
    // A 40 by 30 by 10 plate with something round at its middle, taken
    // away again by any one of its faces: by hand the plate as it was,
    // 12 000, with its six faces.
    let plate = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude plate {\n  sketch = base\n  distance = 10\n}\n\nsketch spot on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point o at (20, 15)\n  circle c centre o radius 3\n}\n\n";
    let round = |distance: &str, operation: &str| {
        format!(
            "extrude round {{\n  sketch = spot\n  distance = {distance}\n  operation = {operation}\n  body = plate\n}}\n\n"
        )
    };
    let sunk = "sketch mark on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point o at (20, 15)\n}\n\nhole round {\n  sketch = mark\n  body = plate\n  diameter = 6\n  countersink_diameter = 12\n  countersink_angle = 90 deg\n}\n\n";
    for (what, feature, face) in [
        ("a hole through", round("-10", "cut"), "side(round, c)"),
        ("a blind hole", round("-6", "cut"), "side(round, c)"),
        (
            "a blind hole, by a point on its wall",
            round("-6", "cut"),
            "at(plate, 20, 18, 7)",
        ),
        ("a boss", round("8", "join"), "side(round, c)"),
        (
            "a boss, by a point on it",
            round("8", "join"),
            "at(plate, 20, 18, 14)",
        ),
        (
            "a countersunk hole, by its bore",
            sunk.to_owned(),
            "at(plate, 20, 18, 3)",
        ),
        (
            "a countersunk hole, by its cone",
            sunk.to_owned(),
            "at(plate, 20, 19.5, 8.5)",
        ),
    ] {
        let text = format!(
            "{HEAD}{plate}{feature}delete gone {{\n  face = {face}\n}}\n\nexpect volume(plate) = 12000\nexpect area(plate) = 2 * (40 * 30 + 40 * 10 + 30 * 10)\nexpect faces(plate) = 6\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    // The plate's own top is not the top of a boss, for it stands on
    // nothing, and says so.
    let e = build(&format!(
        "{HEAD}{plate}delete gone {{\n  face = end(plate)\n}}\n"
    ))
    .error
    .unwrap();
    assert!(
        e.message.contains("floor of a pocket or the top of a boss"),
        "{}",
        e.message
    );
}

#[test]
fn deleting_pockets_bosses_and_rounds() {
    // A 40 by 30 by 10 plate with a 10 square pocket 4 deep, or a 10
    // square boss 5 high, or one upright edge rounded to radius 5: each
    // taken away again by its floor, its top, or a point on the round.
    // By hand, the plate as it was: 12 000, area 3 800, six faces.
    let plate = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude plate {\n  sketch = base\n  distance = 10\n}\n\nsketch mark on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point a at (15, 10)\n  point b at (25, 10)\n  point c at (25, 20)\n  point d at (15, 20)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\n";
    let square = |distance: &str, operation: &str| {
        format!(
            "extrude made {{\n  sketch = mark\n  distance = {distance}\n  operation = {operation}\n  body = plate\n}}\n\n"
        )
    };
    let round = "fillet made {\n  body = plate\n  edges = edge(side(plate, ab), side(plate, bc))\n  radius = 5\n}\n\n";
    for (what, feature, face) in [
        (
            "a pocket, by its floor",
            square("-4", "cut"),
            "at(plate, 20, 15, 6)",
        ),
        (
            "a pocket, by its floor's name",
            square("-4", "cut"),
            "end(made)",
        ),
        ("a boss, by its top", square("5", "join"), "end(made)"),
        (
            "a boss, by a point on its top",
            square("5", "join"),
            "at(plate, 20, 15, 15)",
        ),
        (
            "a round, by a point on it",
            round.to_owned(),
            "at(plate, 38.5355, 1.4645, 5)",
        ),
    ] {
        let text = format!(
            "{HEAD}{plate}{feature}delete gone {{\n  face = {face}\n}}\n\nexpect volume(plate) = 12000\nexpect area(plate) = 3800\nexpect faces(plate) = 6\n"
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{what}: {:?}", r.error);
        assert!(r.is_ok(), "{what}: {:?}", r.expectations);
    }
    // A wall of the pocket is neither its floor nor a boss's top, and the
    // plate's own top, with the pocket's mouth in it, has two outlines:
    // each is refused with the reason.
    for face in ["at(plate, 15, 15, 8)", "end(plate)"] {
        let e = build(&format!(
            "{HEAD}{plate}{}delete gone {{\n  face = {face}\n}}\n",
            square("-4", "cut")
        ))
        .error
        .unwrap();
        assert!(
            e.message.contains("floor of a pocket or the top of a boss"),
            "{face}: {}",
            e.message
        );
    }
}

#[test]
fn pieces_of_one_round_wall_are_one_face() {
    // A rod of radius 10 made of three pieces, 12, 4 and 6 long, each
    // drawn on axes turned differently about the rod's axis, so that
    // their three seams fall at three places: by hand a rod 22 long, with
    // three faces. And the same with a hole of radius 2 drilled across the
    // first piece before the others are joined on, which is then a wall
    // with holes in it and not a plain band: the faces are the rod's
    // three and the hole's one, and the volume less the hole's, which is
    // not worked out here.
    let pi = std::f64::consts::PI;
    let piece = |name: &str, at: f64, x: &str, long: f64| {
        format!(
            "sketch on_{name} on plane(origin: (0, 0, {at}), normal: (0, 0, 1), x: {x}) {{\n  point o at (0, 0)\n  circle c centre o radius 10\n}}\n\nextrude {name} {{\n  sketch = on_{name}\n  distance = {long}\n  operation = join\n  body = rod\n}}\n\n"
        )
    };
    let rod = "sketch base on xy {\n  point o at (0, 0)\n  circle c centre o radius 10\n}\n\nextrude rod {\n  sketch = base\n  distance = 12\n}\n\n";
    let cross = "sketch side on plane(origin: (0, -15, 6), normal: (0, 1, 0), x: (1, 0, 0)) {\n  point o at (0, 0)\n  circle c centre o radius 2\n}\n\nextrude drill {\n  sketch = side\n  distance = 30\n  operation = cut\n  body = rod\n}\n\n";
    let more = format!(
        "{}{}",
        piece("second", 12.0, "(0.6, 0.8, 0)", 4.0),
        piece("third", 16.0, "(-0.28, 0.96, 0)", 6.0)
    );
    let plain = format!(
        "{HEAD}{rod}{more}expect volume(rod) = {} within 0.0000001 %\nexpect area(rod) = {} within 0.0000001 %\nexpect faces(rod) = 3\n",
        pi * 100.0 * 22.0,
        2.0 * pi * 100.0 + 2.0 * pi * 10.0 * 22.0
    );
    let r = build(&plain);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let drilled = format!("{HEAD}{rod}{cross}{more}expect faces(rod) = 4\n");
    let r = build(&drilled);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn pushing_the_wall_of_a_round_hole_or_boss() {
    // A 40 by 30 by 10 plate, 12 000 and 3 800, with at its middle a hole
    // of radius 3 through it, or a hole of radius 3 that is 6 deep, or a
    // boss of radius 3 that is 8 high; its wall pushed out of the body by
    // 1 or in by 1. A hole's wall faces its axis, so out narrows it to 2
    // and in widens it to 4; a boss grows to 4 or shrinks to 2. By hand,
    // with r the new radius: through, 12 000 - 10 pi r^2 and
    // 3 800 - 2 pi r^2 + 20 pi r; blind, 12 000 - 6 pi r^2 and
    // 3 800 + 12 pi r; boss, 12 000 + 8 pi r^2 and 3 800 + 16 pi r.
    let pi = std::f64::consts::PI;
    let plate = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude plate {\n  sketch = base\n  distance = 10\n}\n\nsketch spot on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point o at (20, 15)\n  circle c centre o radius 3\n}\n\n";
    let round = |distance: &str, operation: &str| {
        format!(
            "extrude round {{\n  sketch = spot\n  distance = {distance}\n  operation = {operation}\n  body = plate\n}}\n\n"
        )
    };
    type Sum = fn(f64) -> f64;
    let cases: [(&str, String, &str, bool, Sum, Sum, u32); 3] = [
        (
            "a hole through",
            round("-10", "cut"),
            "side(round, c)",
            true,
            |r| 12000.0 - 10.0 * PI * r * r,
            |r| 3800.0 - 2.0 * PI * r * r + 20.0 * PI * r,
            7,
        ),
        (
            "a blind hole",
            round("-6", "cut"),
            "at(plate, 20, 18, 7)",
            true,
            |r| 12000.0 - 6.0 * PI * r * r,
            |r| 3800.0 + 12.0 * PI * r,
            8,
        ),
        (
            "a boss",
            round("8", "join"),
            "at(plate, 20, 18, 14)",
            false,
            |r| 12000.0 + 8.0 * PI * r * r,
            |r| 3800.0 + 16.0 * PI * r,
            8,
        ),
    ];
    const PI: f64 = std::f64::consts::PI;
    assert_eq!(pi, PI);
    for (what, feature, face, hole, volume, area, faces) in cases {
        for distance in [1.0, -1.0] {
            let r = if hole { 3.0 - distance } else { 3.0 + distance };
            let text = format!(
                "{HEAD}{plate}{feature}push moved {{\n  face = {face}\n  distance = {distance}\n}}\n\nexpect volume(plate) = {} within 0.0000001 %\nexpect area(plate) = {} within 0.0000001 %\nexpect faces(plate) = {faces}\n",
                volume(r),
                area(r)
            );
            let built = build(&text);
            assert!(
                built.error.is_none(),
                "{what} by {distance}: {:?}",
                built.error
            );
            assert!(
                built.is_ok(),
                "{what} by {distance}: {:?}",
                built.expectations
            );
        }
    }
    // Pushed out by its whole radius a hole would close, and says so.
    let e = build(&format!(
        "{HEAD}{plate}{}push moved {{\n  face = side(round, c)\n  distance = 3\n}}\n",
        round("-10", "cut")
    ))
    .error
    .unwrap();
    assert!(e.message.contains("would close up"), "{}", e.message);
}

#[test]
fn faces_are_found_by_kind_size_and_nearness() {
    // A 40 by 30 by 10 plate with two holes through it, of radius 3 at
    // (10, 10) and of radius 2 at (30, 6). The point (20, 8, 5) is the
    // root of 104 from both axes, about 10.2, so 7.2 from the wider
    // hole's wall and 8.2 from the narrower's: the nearest cylinder is
    // the wider, and the nearest of radius 2 the narrower. Deleting the
    // one found leaves, by hand, the plate less the other hole.
    let pi = std::f64::consts::PI;
    let plate = "sketch base on xy {\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude plate {\n  sketch = base\n  distance = 10\n}\n\nsketch spots on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {\n  point o at (10, 10)\n  circle wide centre o radius 3\n  point q at (30, 6)\n  circle narrow centre q radius 2\n}\n\nextrude holes {\n  sketch = spots\n  distance = -10\n  operation = cut\n  body = plate\n}\n\n";
    let text = format!(
        "{HEAD}{plate}expect volume(plate) = {} within 0.0000001 %\n",
        12000.0 - 130.0 * pi
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    for (face, left) in [
        ("near(plate, 20, 8, 5, cylinder)", 40.0),
        ("near(plate, 20, 8, 5, cylinder, 2)", 90.0),
        ("near(plate, 20, 8, 5, cylinder, 3)", 40.0),
        // Written a little off, the radius still finds its hole.
        ("near(plate, 20, 8, 5, cylinder, 2.004)", 90.0),
        // From inside a hole, and from far outside the plate.
        ("near(plate, 30, 6, 5, cylinder)", 90.0),
        ("near(plate, -50, 10, 5, cylinder)", 40.0),
    ] {
        let text = format!(
            "{HEAD}{plate}delete gone {{\n  face = {face}\n}}\n\nexpect volume(plate) = {} within 0.0000001 %\nexpect faces(plate) = 7\n",
            12000.0 - left * pi
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{face}: {:?}", r.error);
        assert!(r.is_ok(), "{face}: {:?}", r.expectations);
    }
    // The flat face nearest a point 40 over the middle is the top, 40
    // away, the sides' nearest edges being further: pushed out by 1 it
    // adds, by hand, a slab of 1200 less the two holes through it.
    let text = format!(
        "{HEAD}{plate}push up {{\n  face = near(plate, 20, 15, 50, flat)\n  distance = 1\n}}\n\nexpect volume(plate) = {} within 0.0000001 %\n",
        (12000.0 - 130.0 * pi) * 1.1
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    for (face, why) in [
        (
            "near(plate, 20, 8, 5, cylinder, 5)",
            "has 2 cylinder faces but none of radius 5",
        ),
        ("near(plate, 20, 8, 5, ball)", "has no ball face"),
        ("near(plate, 20, 8, 5, round)", "is not a kind of face"),
        ("near(plate, 20, 8, 5, flat, 3)", "has no size to go by"),
        // The middle of the plate is as near its top as its bottom.
        ("near(plate, 20, 15, 5, flat)", "are as near"),
    ] {
        let e = build(&format!(
            "{HEAD}{plate}delete gone {{\n  face = {face}\n}}\n"
        ))
        .error
        .unwrap_or_else(|| panic!("{face} found a face"));
        assert!(e.message.contains(why), "{face}: {}", e.message);
    }
}

const PLATE_TWO_HOLES: &str =
    include_str!("../../mogambo-exchange/tests/data/plate-two-holes.step");

#[test]
fn faces_of_an_imported_part_are_found_by_kind_size_and_nearness() {
    use mogambo_document::{Files, build_in};
    let dir = scratch("near");
    std::fs::write(dir.join("cube.step"), CUBE).unwrap();
    std::fs::write(dir.join("plate.step"), PLATE_TWO_HOLES).unwrap();
    let files = Files::in_folder(&dir);
    let pi = std::f64::consts::PI;
    // The file is the 40 by 30 by 10 plate with holes through it of radius
    // 3 at (10, 10) and radius 2 at (30, 6), written out and read back: by
    // hand 12 000 - 130 pi, with eight faces. From (20, 8, 5) the wider
    // hole's wall is nearer; the hole found is deleted, leaving the other.
    let plate = format!("{HEAD}import plate from \"plate.step\"\n\n");
    let text = format!(
        "{plate}expect volume(plate) = {} within 0.0000001 %\nexpect faces(plate) = 8\n",
        12000.0 - 130.0 * pi
    );
    let r = build_in(&text, &files, &|_| Vec::new());
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    for (face, left) in [
        ("near(plate, 20, 8, 5, cylinder)", 40.0),
        ("near(plate, 20, 8, 5, cylinder, 2)", 90.0),
        ("near(plate, 20, 8, 5, cylinder, 3)", 40.0),
        ("near(plate, 31, 7, 2, cylinder)", 90.0),
    ] {
        let text = format!(
            "{plate}delete gone {{\n  face = {face}\n}}\n\nexpect volume(plate) = {} within 0.0000001 %\nexpect faces(plate) = 7\n",
            12000.0 - left * pi
        );
        let r = build_in(&text, &files, &|_| Vec::new());
        assert!(r.error.is_none(), "{face}: {:?}", r.error);
        assert!(r.is_ok(), "{face}: {:?}", r.expectations);
    }
    let e = build_in(
        &format!("{plate}delete gone {{\n  face = near(plate, 20, 8, 5, cylinder, 5)\n}}\n"),
        &files,
        &|_| Vec::new(),
    )
    .error
    .unwrap();
    assert!(e.message.contains("none of radius 5"), "{}", e.message);
    // The cube written in metres, 10 mm a side: the flat face nearest a
    // point far out along x, off the middle so that no edge is as near, is
    // one face, and pushed out by 5 it adds 500.
    let text = format!(
        "{HEAD}import cube from \"cube.step\"\n\npush out {{\n  face = near(cube, 1000, 1, 2, flat)\n  distance = 5\n}}\n\nexpect volume(cube) = 1500\n"
    );
    let r = build_in(&text, &files, &|_| Vec::new());
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The length round an ellipse of radii `a` and `b`, by the Gauss-Kummer
/// series: pi (a + b) times the sum of c_n h^n, where h is
/// ((a - b) / (a + b))^2, c_0 is 1 and c_n is c_(n-1) ((2n - 3) / 2n)^2.
fn round_an_ellipse(a: f64, b: f64) -> f64 {
    let h = ((a - b) / (a + b)) * ((a - b) / (a + b));
    let (mut sum, mut term) = (1.0, 1.0);
    for n in 1..60 {
        let ratio = (2.0 * n as f64 - 3.0) / (2.0 * n as f64);
        term *= ratio * ratio * h;
        sum += term;
    }
    std::f64::consts::PI * (a + b) * sum
}

#[test]
fn ellipses_are_drawn_and_extruded() {
    let pi = std::f64::consts::PI;
    // An ellipse of radii 20 and 10 extruded by 5: by hand, pi a b h in
    // volume; in area its two ends and the length round it times 5. The
    // same turned 30 degrees, and extruded the other way.
    for (angle, distance) in [("", "5"), (" angle 30 deg", "5"), (" angle 30 deg", "-5")] {
        let text = format!(
            "{HEAD}sketch base on xy {{\n  point o at (3, 4)\n  ellipse e centre o radii (20, 10){angle}\n}}\n\nextrude egg {{\n  sketch = base\n  distance = {distance}\n}}\n\nexpect volume(egg) = {} within 0.0000001 %\nexpect area(egg) = {} within 0.0000000001 %\nexpect faces(egg) = 4\n",
            pi * 200.0 * 5.0,
            2.0 * pi * 200.0 + 5.0 * round_an_ellipse(20.0, 10.0)
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{angle} {distance}: {:?}", r.error);
        assert!(r.is_ok(), "{angle} {distance}: {:?}", r.expectations);
        assert_eq!(
            mogambo_document::format(&text)
                .unwrap()
                .replace("kernel 1\n\n", "kernel 1\n"),
            text
        );
    }
    // A bar 10 wide, 30 long and 10 high, with a hole through it that is
    // an ellipse of radii 12 and 3 turned a quarter turn, its length
    // along the bar's: by hand the bar less pi 12 3 10. Were it not
    // turned it would reach past the bar's sides and take less.
    let bar = "sketch base on xy {\n  point a at (15, 0)\n  point b at (25, 0)\n  point c at (25, 30)\n  point d at (15, 30)\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}\n\nextrude bar {\n  sketch = base\n  distance = 10\n}\n\n";
    let text = format!(
        "{HEAD}{bar}sketch slot on plane(origin: (0, 0, 10), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point o at (20, 15)\n  ellipse e centre o radii (12, 3) angle 90 deg\n}}\n\nextrude hole {{\n  sketch = slot\n  distance = -10\n  operation = cut\n  body = bar\n}}\n\nexpect volume(bar) = {} within 0.0000001 %\nexpect area(bar) = {} within 0.0000000001 %\nexpect faces(bar) = 8\n",
        3000.0 - 360.0 * pi,
        2.0 * (300.0 + 100.0 + 300.0) - 2.0 * 36.0 * pi + 10.0 * round_an_ellipse(12.0, 3.0)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // What an ellipse cannot do yet is said.
    for (sketch, feature, why) in [
        (
            "  point o at (0, 0)\n  ellipse e centre o radii (10, 20)\n",
            "extrude f {\n  sketch = s\n  distance = 5\n}\n",
            "major radius is its larger",
        ),
        (
            "  point o at (8, 0)\n  ellipse e centre o radii (10, 5)\n",
            "revolve f {\n  sketch = s\n  axis = y\n}\n",
            "far side of the axis",
        ),
        (
            "  point o at (0, 0)\n  ellipse e centre o radii (10, 5)\n",
            "sweep f {\n  sketch = s\n  path = s\n}\n",
            "an ellipse cannot be a path",
        ),
    ] {
        let e = build(&format!("{HEAD}sketch s on xy {{\n{sketch}}}\n\n{feature}"))
            .error
            .unwrap_or_else(|| panic!("{why}: built"));
        assert!(e.message.contains(why), "{why}: {}", e.message);
    }
}

#[test]
fn an_expectation_fails_on_a_measure_that_did_not_settle() {
    // The ellipse of radii 20 and 10 extruded by 5, pi a b h, with its
    // volume expected to a part in a hundred thousand. Measured as usual
    // it is met and nothing is in doubt.
    let text = format!(
        "{HEAD}sketch base on xy {{\n  point o at (3, 4)\n  ellipse e centre o radii (20, 10)\n}}\n\nextrude egg {{\n  sketch = base\n  distance = 5\n}}\n\nexpect volume(egg) = {} within 0.001 %\n",
        std::f64::consts::PI * 200.0 * 5.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(r.expectations[0].uncertain, 0.0);
    // Allowed no work to settle its freeform walls, the same body is
    // measured by one rule to a stretch, which is still near enough to be
    // within what is allowed; but the measure cannot say so, what it may
    // be out by is more than is allowed, and the expectation is not met.
    let usual = mogambo_modeling::set_measuring_work(0, 0);
    let r = build(&text);
    mogambo_modeling::set_measuring_work(usual.0, usual.1);
    assert!(r.error.is_none(), "{:?}", r.error);
    let e = &r.expectations[0];
    let off = (e.actual.unwrap() - e.expected).abs();
    assert!(off <= e.allowed, "{off} {}", e.allowed);
    assert!(e.uncertain > e.allowed, "{} {}", e.uncertain, e.allowed);
    assert!(!e.met && !r.is_ok());
    let written = r.to_json().to_compact();
    assert!(written.contains("\"uncertain\""), "{written}");
}

/// Simpson's rule on 0 to 1.
fn simpson(f: impl Fn(f64) -> f64) -> f64 {
    let n = 20_000;
    let h = 1.0 / n as f64;
    let mut sum = f(0.0) + f(1.0);
    for k in 1..n {
        sum += if k % 2 == 1 { 4.0 } else { 2.0 } * f(k as f64 * h);
    }
    sum * h / 3.0
}

#[test]
fn splines_are_drawn_extruded_cut_and_lofted() {
    // Worked by hand, with f(u) = 1.5u - 0.5u^3 (see the modelling
    // crate's spline tests for the working).
    //
    // The closed spline through the corners of a square 10 out from its
    // centre runs, a quarter at a time, through (10 f(1-t), 10 f(t)), and
    // encloses 61 r^2 / 20 = 305. Extruded by 5: 1525, and in area its
    // two ends and the length round it, summed here from that formula,
    // times 5.
    let round = 4.0
        * simpson(|t| {
            let (u, v) = (1.0 - (1.0 - t) * (1.0 - t), 1.0 - t * t);
            15.0 * (u * u + v * v).sqrt()
        });
    let pebble = format!(
        "{HEAD}sketch base on xy {{\n  point e at (13, 4)\n  point n at (3, 14)\n  point w at (-7, 4)\n  point s at (3, -6)\n  spline c through e n w s closed\n}}\n\nextrude pebble {{\n  sketch = base\n  distance = 5\n}}\n\nexpect volume(pebble) = 1525 within 0.0000001 %\nexpect area(pebble) = {} within 0.000000001 %\nexpect faces(pebble) = 4\n",
        2.0 * 305.0 + 5.0 * round
    );
    let r = build(&pebble);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(
        mogambo_document::format(&pebble)
            .unwrap()
            .replace("kernel 1\n\n", "kernel 1\n"),
        pebble
    );

    // A block 16 wide and 3 high under an arch: the open spline through
    // (-8, 0), (0, 6) and (8, 0) is (-8 + 8t, 6 f(t)) and its mirror, with
    // 1.25 * 8 * 6 = 60 between it and its ends. So 108 in outline; by 4,
    // 432, and in area the two ends and 4 times the way round: the base,
    // two sides and the arch's length.
    let arch = 2.0
        * simpson(|t| {
            let rise = 9.0 * (1.0 - t * t);
            (64.0 + rise * rise).sqrt()
        });
    let side = "sketch side on xy {\n  point a at (-8, -3)\n  point b at (8, -3)\n  point c at (8, 0)\n  point d at (-8, 0)\n  point top at (0, 6)\n  line base from a to b\n  line right from b to c\n  spline roof through d top c\n  line left from d to a\n}\n\n";
    let block = "extrude block {\n  sketch = side\n  distance = 4\n}\n\n";
    let text = format!(
        "{HEAD}{side}{block}expect volume(block) = 432 within 0.0000001 %\nexpect area(block) = {} within 0.000000001 %\nexpect faces(block) = 6\n",
        2.0 * 108.0 + 4.0 * (16.0 + 3.0 + 3.0 + arch)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(
        mogambo_document::format(&text)
            .unwrap()
            .replace("kernel 1\n\n", "kernel 1\n"),
        text
    );

    // Everything past x = 4 cut away, through the arch. What is left is
    // 12 by 3 below, the arch's rising half, 30, and its falling half as
    // far as x = 4: 48 times the integral of f from a half to one, which
    // is 0.625 - (0.1875 - 0.0078125), so 21.375. In all 87.375, by 4.
    // The cut's edge on the arch is traced, so it is held less closely.
    let text = format!(
        "{HEAD}{side}{block}sketch off on xy {{\n  point p at (4, -5)\n  point q at (10, -5)\n  point r at (10, 10)\n  point t at (4, 10)\n  line pq from p to q\n  line qr from q to r\n  line rt from r to t\n  line tp from t to p\n}}\n\nextrude trim {{\n  sketch = off\n  distance = 4\n  operation = cut\n  body = block\n}}\n\nexpect volume(block) = 349.5 within 0.00001 %\nexpect faces(block) = 6\n"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);

    // Lofted to a block with a flat top 2 higher, 5 up. A share of the
    // way along, the arch and the flat top are at the same x, so each
    // section between is the block under a blend of the two: its area
    // runs straight from 48 + 60 to 48 + 32, and the volume is the mean,
    // 94, times 5.
    let text = format!(
        "{HEAD}{side}sketch above on plane(origin: (0, 0, 5), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point a at (-8, -3)\n  point b at (8, -3)\n  point c at (8, 2)\n  point d at (-8, 2)\n  line base from a to b\n  line right from b to c\n  line roof from c to d\n  line left from d to a\n}}\n\nloft hood {{\n  sketch = side\n  to = above\n}}\n\nexpect volume(hood) = 470 within 0.0000001 %\nexpect faces(hood) = 6\n"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);

    // What a spline cannot do yet is said, and what it is not.
    for (sketch, feature, why) in [
        (
            "  point a at (0, 0)\n  point b at (20, 0)\n  spline s through a b closed\n",
            "extrude f {\n  sketch = s\n  distance = 5\n}\n",
            "needs 3 points or more",
        ),
        (
            "  point a at (0, 0)\n  point b at (10, 10)\n  point c at (10, 0)\n  point d at (0, 10)\n  spline s through a b c d closed\n",
            "extrude f {\n  sketch = s\n  distance = 5\n}\n",
            "crosses itself",
        ),
    ] {
        let e = build(&format!("{HEAD}sketch s on xy {{\n{sketch}}}\n\n{feature}"))
            .error
            .unwrap_or_else(|| panic!("{why}: built"));
        assert!(e.message.contains(why), "{why}: {}", e.message);
    }
}

#[test]
fn splines_and_ellipses_extrude_with_holes() {
    let pi = std::f64::consts::PI;
    // An ellipse of radii 10 and 5 with a round hole of radius 2 through
    // it, by 5: the ellipse less the hole, and in area the two ends, the
    // length round the ellipse and round the hole, each times 5.
    let text = format!(
        "{HEAD}sketch s on xy {{\n  point o at (0, 0)\n  ellipse e centre o radii (10, 5)\n  point q at (0, 0.5)\n  circle c centre q radius 2\n}}\n\nextrude f {{\n  sketch = s\n  distance = 5\n}}\n\nexpect volume(f) = {} within 0.0000001 %\nexpect area(f) = {} within 0.000000001 %\nexpect faces(f) = 5\n",
        (50.0 - 4.0) * pi * 5.0,
        2.0 * 46.0 * pi + 5.0 * (round_an_ellipse(10.0, 5.0) + 4.0 * pi)
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // The closed spline through the corners of a square 10 out, 305 in
    // outline, with a hole of radius 2 through its middle, by 5.
    let text = format!(
        "{HEAD}sketch s on xy {{\n  point e at (10, 0)\n  point n at (0, 10)\n  point w at (-10, 0)\n  point s at (0, -10)\n  spline c through e n w s closed\n  point o at (0, 0)\n  circle h centre o radius 2\n}}\n\nextrude f {{\n  sketch = s\n  distance = 5\n}}\n\nexpect volume(f) = {} within 0.0000001 %\nexpect faces(f) = 5\n",
        (305.0 - 4.0 * pi) * 5.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn splines_and_ellipses_revolve() {
    let pi = std::f64::consts::PI;
    // A wall bulging 10 out from a straight side 10 long and 20 from the
    // axis: the spline through (20, 0), (30, 5) and (20, 10), which is
    // x = 20 + 10 f(t) at y = 5t and its mirror, f(u) = 1.5u - 0.5u^3.
    // Turned about the y axis, a slice is a ring from 20 out to
    // 20 + 10f, so the volume is 10 pi times the integral of
    // 400 f + 100 f^2: with 5/8 for f and 17/35 for f^2, 250 + 340/7.
    // In area, the bore and what the spline sweeps: 2 pi times its
    // distance from the axis summed along its length.
    let swept = 2.0
        * pi
        * 2.0
        * simpson(|t| {
            let f = 1.5 * t - 0.5 * t * t * t;
            let out = 15.0 * (1.0 - t * t);
            (20.0 + 10.0 * f) * (25.0 + out * out).sqrt()
        });
    let wall = "sketch s on xy {\n  point a at (20, 0)\n  point b at (30, 5)\n  point c at (20, 10)\n  line ca from c to a\n  spline bulge through a b c\n}\n\n";
    let (volume, area) = (
        10.0 * pi * (250.0 + 340.0 / 7.0),
        2.0 * pi * 20.0 * 10.0 + swept,
    );
    let text = format!(
        "{HEAD}{wall}revolve bead {{\n  sketch = s\n  axis = y\n}}\n\nexpect volume(bead) = {volume} within 0.0000001 %\nexpect area(bead) = {area} within 0.000000001 %\nexpect faces(bead) = 3\n"
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // A third of the turn: a third of each, and two ends, each the
    // outline: 1.25 * 5 * 10 = 62.5.
    let text = format!(
        "{HEAD}{wall}revolve bead {{\n  sketch = s\n  axis = y\n  angle = 120 deg\n}}\n\nexpect volume(bead) = {} within 0.0000001 %\nexpect area(bead) = {} within 0.000000001 %\nexpect faces(bead) = 4\n",
        volume / 3.0,
        area / 3.0 + 2.0 * 62.5
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);

    // A spline that ends on the axis comes to a point there. The spline
    // through (0,0), (5,5) and (0,10) about the line joining its ends is
    // a spindle whose slices are discs of radius 5f: pi times 2 * 5 * 25
    // times 17/35, 850 pi / 7, its skin in two halves.
    let text = format!(
        "{HEAD}sketch s on xy {{\n  point a at (0, 0)\n  point b at (5, 5)\n  point c at (0, 10)\n  line ca from c to a\n  spline bulge through a b c\n}}\n\nrevolve spindle {{\n  sketch = s\n  axis = y\n}}\n\nexpect volume(spindle) = {} within 0.0000001 %\nexpect faces(spindle) = 2\n",
        850.0 * pi / 7.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);

    // Rings, by Pappus: the area times the path of its centre, and the
    // length round it times the same. An ellipse of radii 10 and 5 with
    // its centre 30 out, a whole turn and a quarter of one.
    for (angle, share, ends) in [("", 1.0, 0.0), ("  angle = -90 deg\n", 0.25, 2.0)] {
        let text = format!(
            "{HEAD}sketch s on xy {{\n  point o at (30, 0)\n  ellipse e centre o radii (10, 5) angle 20 deg\n}}\n\nrevolve ring {{\n  sketch = s\n  axis = y\n{angle}}}\n\nexpect volume(ring) = {} within 0.0000001 %\nexpect area(ring) = {} within 0.000000001 %\nexpect faces(ring) = 4\n",
            share * 2.0 * pi * 30.0 * 50.0 * pi,
            share * 2.0 * pi * 30.0 * round_an_ellipse(10.0, 5.0) + ends * 50.0 * pi
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{angle}: {:?}", r.error);
        assert!(r.is_ok(), "{angle}: {:?}", r.expectations);
    }
    // The closed spline through the corners of a square 10 out, 305 in
    // outline, its centre 30 out.
    let ring = "sketch s on xy {\n  point e at (40, 0)\n  point n at (30, 10)\n  point w at (20, 0)\n  point s at (30, -10)\n  spline c through e n w s closed\n}\n\n";
    let text = format!(
        "{HEAD}{ring}revolve ring {{\n  sketch = s\n  axis = y\n}}\n\nexpect volume(ring) = {} within 0.0000001 %\nexpect faces(ring) = 4\n",
        2.0 * pi * 30.0 * 305.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    // The same ring cut out of a block that holds the half of it on one
    // side of the axis: 60 by 40 by 120, less half the ring. The block's
    // face through the axis cuts the ring's faces, so the cut's edges are
    // traced and the volume is held less closely.
    let text = format!(
        "{HEAD}sketch base on plane(origin: (0, 0, -60), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point p at (0, -20)\n  point q at (60, -20)\n  point r at (60, 20)\n  point t at (0, 20)\n  line pq from p to q\n  line qr from q to r\n  line rt from r to t\n  line tp from t to p\n}}\n\nextrude block {{\n  sketch = base\n  distance = 120\n}}\n\n{ring}revolve groove {{\n  sketch = s\n  axis = y\n  operation = cut\n  body = block\n}}\n\nexpect volume(block) = {} within 0.00001 %\n",
        60.0 * 40.0 * 120.0 - pi * 30.0 * 305.0
    );
    let r = build(&text);
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
}

#[test]
fn a_spline_s_ends_are_given_directions() {
    // Two points 12 apart, the curve leaving the first straight up and
    // arriving at the second heading down at 45 degrees. With both ends
    // given it is one cubic, whose shaping points are a third of 12 along
    // each direction: (0, 4) and (12 - 12p, 12q), p = q = sqrt(2)/6. From
    // those, with the 12 taken out,
    //   y = t + (3q - 2) t^2 + (1 - 3q) t^3
    //   dx/dt = 6(1 - p) t + (9p - 6) t^2
    // and the area between the curve and the line joining its ends is
    // 144 times the integral of their product, term by term. (With
    // p = 0, q = 1/3 the same working gives 1/5, and with p = 1/3, q = 0
    // it gives 1/12, as those two curves give worked on their own.)
    let (p, q) = (2.0_f64.sqrt() / 6.0, 2.0_f64.sqrt() / 6.0);
    let (a, b) = (6.0 * (1.0 - p), 9.0 * p - 6.0);
    let (c2, c3) = (3.0 * q - 2.0, 1.0 - 3.0 * q);
    let outline = 144.0 * (a / 3.0 + b / 4.0 + c2 * (a / 4.0 + b / 5.0) + c3 * (a / 5.0 + b / 6.0));
    // Its length, summed from the same two polynomials.
    let length = 12.0
        * simpson(|t| {
            let dx = a * t + b * t * t;
            let dy = 1.0 + 2.0 * c2 * t + 3.0 * c3 * t * t;
            (dx * dx + dy * dy).sqrt()
        });
    // Above the plane and below it: below, the sketch is turned over and
    // the directions with it.
    for distance in ["3", "-3"] {
        let text = format!(
            "{HEAD}sketch s on xy {{\n  point a at (0, 0)\n  point b at (12, 0)\n  spline arch through a b start 90 deg end -45 deg\n  line ba from b to a\n}}\n\nextrude lump {{\n  sketch = s\n  distance = {distance}\n}}\n\nexpect volume(lump) = {} within 0.0000001 %\nexpect area(lump) = {} within 0.000000001 %\nexpect faces(lump) = 4\n",
            3.0 * outline,
            2.0 * outline + 3.0 * (12.0 + length)
        );
        let r = build(&text);
        assert!(r.error.is_none(), "{distance}: {:?}", r.error);
        assert!(r.is_ok(), "{distance}: {:?}", r.expectations);
        assert_eq!(
            mogambo_document::format(&text)
                .unwrap()
                .replace("kernel 1\n\n", "kernel 1\n"),
            text
        );
    }
    // A closed spline has no ends.
    let e = build(&format!(
        "{HEAD}sketch s on xy {{\n  point a at (0, 0)\n  point b at (20, 0)\n  point c at (10, 20)\n  spline r through a b c closed start 90 deg\n}}\n\nextrude f {{\n  sketch = s\n  distance = 5\n}}\n"
    ))
    .error
    .expect("built");
    assert!(
        e.message.contains("no ends to give a direction"),
        "{}",
        e.message
    );
}

#[test]
fn a_loose_file_is_healed_within_what_the_document_says() {
    use mogambo_document::{Files, build_in};
    let dir = scratch("loose");
    // The plate with two holes, one flat side of it written a thousandth
    // inside its own edges.
    let line = "#35=CARTESIAN_POINT('',(0.0,0.0,0.0));";
    assert_eq!(PLATE_TWO_HOLES.matches(line).count(), 1);
    let loose = PLATE_TWO_HOLES.replace(line, "#35=CARTESIAN_POINT('',(0.0,0.001,0.0));");
    std::fs::write(dir.join("plate.step"), loose).unwrap();
    let files = Files::in_folder(&dir);
    let pi = std::f64::consts::PI;
    // As the file says of itself, a hundred-thousandth, it is refused.
    let r = build_in(
        &format!("{HEAD}import plate from \"plate.step\"\n"),
        &files,
        &|_| Vec::new(),
    );
    let e = r.error.expect("a loose file read as it stands");
    assert!(
        e.message.contains("0.001 from the surface"),
        "{}",
        e.message
    );
    // Healed within a hundredth, the surfaces are the truth: the plate is
    // a thousandth narrower along its 40 by 10 side, the holes untouched.
    // The side's four corners and four edges moved, a thousandth each.
    let text = format!(
        "{HEAD}import plate from \"plate.step\" within 0.01 mm\n\nexpect volume(plate) = {} within 0.0000001 %\nexpect faces(plate) = 8\n",
        12000.0 - 0.4 - 130.0 * pi
    );
    let r = build_in(&text, &files, &|_| Vec::new());
    assert!(r.error.is_none(), "{:?}", r.error);
    assert!(r.is_ok(), "{:?}", r.expectations);
    assert_eq!(
        mogambo_document::format(&text)
            .unwrap()
            .replace("kernel 1\n\n", "kernel 1\n"),
        text
    );
    let [healed] = &r.healed[..] else {
        panic!("{:?}", r.healed);
    };
    assert_eq!(healed.name, "plate");
    assert_eq!((healed.healed.vertices, healed.healed.edges), (4, 4));
    assert!((healed.healed.furthest - 0.001).abs() < 1e-12);
    assert_eq!(healed.healed.moved.len(), 8);
    assert!(healed.healed.moved.iter().all(|(what, by)| {
        (what.starts_with("vertex #") || what.starts_with("edge #")) && (by - 0.001).abs() < 1e-12
    }));
    let json = r.to_json().to_compact();
    assert!(json.contains("\"healed\""), "{json}");
    assert!(json.contains("\"import\":\"plate\""), "{json}");
    // Within less than it is out by, it is refused, with both distances.
    let r = build_in(
        &format!("{HEAD}import plate from \"plate.step\" within 0.0005 mm\n"),
        &files,
        &|_| Vec::new(),
    );
    let e = r.error.expect("out by more than allowed");
    assert!(
        e.message.contains("healed only within 0.0005"),
        "{}",
        e.message
    );
    // A file that is not loose reports nothing healed.
    std::fs::write(dir.join("plate.step"), PLATE_TWO_HOLES).unwrap();
    let r = build_in(
        &format!("{HEAD}import plate from \"plate.step\" within 0.01 mm\n"),
        &files,
        &|_| Vec::new(),
    );
    assert!(r.error.is_none() && r.healed.is_empty());
    assert!(!r.to_json().to_compact().contains("healed"));
}
