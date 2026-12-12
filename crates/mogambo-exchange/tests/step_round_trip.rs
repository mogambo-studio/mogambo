//! STEP written by Mogambo reads back as the same solid: same volume, area
//! and face names, including traced intersection edges. Files in other
//! units, with unnamed entities, read too.

use mogambo_exchange::step::to_step;
use mogambo_exchange::step_read::from_step;
use mogambo_math::{Frame3, Point3, Tolerance, Vec3};
use mogambo_modeling::{BooleanOp, boolean, extrude, loft, mass_properties, revolve};
use mogambo_sketch::Sketch;
use mogambo_topology::Body;

fn rod(id: &str, frame: Frame3, r: f64, len: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    extrude(id, "s", &sk, frame, len).unwrap()
}

fn round_trip(b: &Body) {
    let text = String::from_utf8(to_step("part", &[("part", b)], 1.0).unwrap()).unwrap();
    let back = from_step(&text, "part", &Tolerance::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.len(), 1);
    let (m0, m1) = (
        mass_properties(b).unwrap(),
        mass_properties(&back[0]).unwrap(),
    );
    assert!(
        (m0.volume - m1.volume).abs() <= 1e-9 * m0.volume,
        "{} vs {}",
        m0.volume,
        m1.volume
    );
    assert!(
        (m0.area - m1.area).abs() <= 1e-9 * m0.area,
        "{} vs {}",
        m0.area,
        m1.area
    );
    let names = |x: &Body| {
        let mut v: Vec<String> = x
            .face_ids()
            .map(|f| x.names().text(x.face(f).name()).to_owned())
            .collect();
        v.sort();
        v
    };
    assert_eq!(names(b), names(&back[0]));
}

#[test]
fn lofted_nurbs_faces_read_back() {
    let at = |z: f64| Frame3::new(Point3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap();
    let mut circle = Sketch::new(Tolerance::default());
    circle.add_point("o", 0.0, 0.0).unwrap();
    circle.add_circle("c", "o", 10.0).unwrap();
    let mut square = Sketch::new(Tolerance::default());
    for (n, x, y) in [
        ("a", -6.0, -6.0),
        ("b", 6.0, -6.0),
        ("c", 6.0, 6.0),
        ("d", -6.0, 6.0),
    ] {
        square.add_point(n, x, y).unwrap();
    }
    for (n, p, q) in [
        ("ab", "a", "b"),
        ("bc", "b", "c"),
        ("cd", "c", "d"),
        ("da", "d", "a"),
    ] {
        square.add_line(n, p, q).unwrap();
    }
    let mut small = Sketch::new(Tolerance::default());
    small.add_point("o", 0.0, 0.0).unwrap();
    small.add_circle("c", "o", 4.0).unwrap();
    // Rational faces between circles, and polynomial ones between squares.
    round_trip(
        &loft(
            "cone",
            ("bottom", &circle, at(0.0)),
            ("top", &small, at(15.0)),
        )
        .unwrap(),
    );
    let twisted = Frame3::new(
        Point3::new(0.0, 0.0, 20.0),
        Vec3::Z,
        Vec3::new(1.0, 1.0, 0.0),
    )
    .unwrap();
    round_trip(
        &loft(
            "duct",
            ("bottom", &square, at(0.0)),
            ("top", &square, twisted),
        )
        .unwrap(),
    );
}

#[test]
fn a_tee_with_traced_edges_reads_back() {
    let run = rod("run", Frame3::WORLD, 12.0, 80.0);
    let across = Frame3::new(Point3::new(0.0, 0.0, 40.0), Vec3::X, Vec3::Y).unwrap();
    let branch = rod("branch", across, 8.0, 30.0);
    let tee = boolean(&run, &branch, BooleanOp::Union).unwrap().unwrap();
    round_trip(&tee);
}

#[test]
fn a_turned_part_with_cone_and_sphere_reads_back() {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 10.0, 0.0),
        ("c", 10.0, 20.0),
        ("d", 6.0, 26.0),
        ("o", 0.0, 26.0),
        ("e", 0.0, 32.0),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_line("base", "a", "b").unwrap();
    sk.add_line("wall", "b", "c").unwrap();
    sk.add_line("taper", "c", "d").unwrap();
    sk.add_arc("dome", "o", "d", "e").unwrap();
    sk.add_line("axis", "e", "a").unwrap();
    let part = revolve(
        "shaft",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap();
    round_trip(&part);
}

#[test]
fn a_torus_reads_back() {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 10.0, 0.0).unwrap();
    sk.add_circle("c", "o", 3.0).unwrap();
    let ring = revolve(
        "ring",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap();
    round_trip(&ring);
}

#[test]
fn files_in_other_units_and_without_names_read() {
    // A 10 mm cube in metres, unnamed, some edges running against their
    // lines, as other systems write.
    let text = include_str!("data/cube-metres.step");
    let back = from_step(text, "cube", &Tolerance::default()).unwrap_or_else(|e| panic!("{e}"));
    let m = mass_properties(&back[0]).unwrap();
    assert!((m.volume - 1000.0).abs() < 1e-9, "{}", m.volume);
    assert!((m.area - 600.0).abs() < 1e-9, "{}", m.area);
}

#[test]
fn unreadable_files_say_why() {
    let tol = Tolerance::default();
    assert!(
        from_step("ISO-10303-21;\nHEADER;\nENDSEC;\n", "x", &tol)
            .unwrap_err()
            .0
            .contains("DATA")
    );
    let spline = include_str!("data/cube-metres.step").replacen(
        "PLANE(''",
        "B_SPLINE_SURFACE_WITH_KNOTS(''",
        1,
    );
    let e = from_step(&spline, "x", &tol).unwrap_err();
    assert!(e.0.contains("too few parameters"), "{e}");
}

#[test]
fn a_solid_with_a_void_reads_back() {
    // A 20 cube with a 10 cube hollowed out of its middle: one solid of two
    // shells, the inner facing into the void.
    let cube = |half: f64, z: f64, id: &str| {
        let mut sk = Sketch::new(Tolerance::default());
        for (n, x, y) in [
            ("a", -half, -half),
            ("b", half, -half),
            ("c", half, half),
            ("d", -half, half),
        ] {
            sk.add_point(n, x, y).unwrap();
        }
        for (n, p, q) in [
            ("ab", "a", "b"),
            ("bc", "b", "c"),
            ("cd", "c", "d"),
            ("da", "d", "a"),
        ] {
            sk.add_line(n, p, q).unwrap();
        }
        let frame = Frame3::new(Point3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap();
        extrude(id, "s", &sk, frame, 2.0 * half).unwrap()
    };
    let outer = cube(10.0, -10.0, "outer");
    let inner = cube(5.0, -5.0, "inner");
    let hollow = boolean(&outer, &inner, BooleanOp::Subtract)
        .unwrap()
        .unwrap();
    let lumps: Vec<_> = hollow.lump_ids().collect();
    assert_eq!(lumps.len(), 1);
    assert_eq!(hollow.lump(lumps[0]).shells().len(), 2);
    let v = mass_properties(&hollow).unwrap().volume;
    assert!((v - 7000.0).abs() <= 1e-9 * 7000.0, "{v}");
    let text = String::from_utf8(to_step("part", &[("part", &hollow)], 1.0).unwrap()).unwrap();
    assert!(text.contains("BREP_WITH_VOIDS"), "{text}");
    round_trip(&hollow);
}

#[test]
fn a_sphere_with_no_boundary_reads_as_a_whole_sphere() {
    // Other systems write a whole sphere's face with no edges at all, or
    // only its poles; it reads with the seam a revolved sphere has.
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_point("s", 0.0, -15.0).unwrap();
    sk.add_point("n", 0.0, 15.0).unwrap();
    sk.add_arc("rim", "o", "n", "s").unwrap();
    sk.add_line("axis", "s", "n").unwrap();
    let ball = revolve(
        "ball",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap();
    let want = 4.0 / 3.0 * core::f64::consts::PI * 15.0 * 15.0 * 15.0;
    let text = String::from_utf8(to_step("part", &[("part", &ball)], 1.0).unwrap()).unwrap();
    // The sphere's face, with its bounds taken away, then with only a pole.
    let line = text
        .lines()
        .find(|l| l.contains("ADVANCED_FACE"))
        .expect("a face")
        .to_owned();
    let open = line.find(",(").unwrap() + 2;
    let close = open + line[open..].find(')').unwrap();
    let vertex = text
        .lines()
        .find(|l| l.contains("VERTEX_POINT"))
        .and_then(|l| l.split('=').next())
        .unwrap()
        .trim()
        .to_owned();
    for bounds in [String::new(), String::from("#99001")] {
        let face = format!("{}{bounds}{}", &line[..open], &line[close..]);
        let mut edited = text.replace(&line, &face);
        edited = edited.replace(
            "ENDSEC;\nEND-ISO",
            &format!("#99000=VERTEX_LOOP('',{vertex});\n#99001=FACE_BOUND('',#99000,.T.);\nENDSEC;\nEND-ISO"),
        );
        let back = from_step(&edited, "part", &Tolerance::default())
            .unwrap_or_else(|e| panic!("{e}\n{face}"));
        let v = mass_properties(&back[0]).unwrap().volume;
        assert!((v - want).abs() <= 1e-9 * want, "{v} vs {want}");
    }
}
