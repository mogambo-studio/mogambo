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
    round_trip_to(b, 1e-9);
}

/// As `round_trip`, the volume and area held to `part` of themselves.
fn round_trip_to(b: &Body, part: f64) {
    let text = String::from_utf8(to_step("part", &[("part", b)], 1.0).unwrap()).unwrap();
    let back = from_step(&text, "part", &Tolerance::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.len(), 1);
    let (m0, m1) = (
        mass_properties(b).unwrap(),
        mass_properties(&back[0]).unwrap(),
    );
    assert!(
        (m0.volume - m1.volume).abs() <= part * m0.volume,
        "{} vs {}",
        m0.volume,
        m1.volume
    );
    assert!(
        (m0.area - m1.area).abs() <= part * m0.area,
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

/// Bodies that come to a point, where a face's boundary has a vertex and
/// no edge: a cone to its tip, a ball, a dome, and two from splines that
/// end on the axis, one at both ends and one behind a flat base. Each
/// reads back as the same solid, and a cut through each does too, whose
/// cap keeps the point and whose rest has lost it.
#[test]
fn bodies_that_come_to_a_point_read_back() {
    type Draw = fn(&mut Sketch);
    let profiles: [(&str, Draw); 5] = [
        ("cone", |sk| {
            for (p, x, y) in [("a", 0.0, 0.0), ("b", 3.0, 0.0), ("c", 0.0, 4.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            for (l, p, q) in [("l1", "a", "b"), ("l2", "b", "c"), ("l3", "c", "a")] {
                sk.add_line(l, p, q).unwrap();
            }
        }),
        ("ball", |sk| {
            for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -3.0), ("n", 0.0, 3.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_arc("round", "o", "s", "n").unwrap();
            sk.add_line("axis", "n", "s").unwrap();
        }),
        ("dome", |sk| {
            for (p, x, y) in [("o", 0.0, 0.0), ("e", 3.0, 0.0), ("n", 0.0, 3.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_line("base", "o", "e").unwrap();
            sk.add_arc("round", "o", "e", "n").unwrap();
            sk.add_line("axis", "n", "o").unwrap();
        }),
        ("spindle", |sk| {
            for (p, x, y) in [("a", 0.0, 0.0), ("b", 3.0, 3.0), ("c", 0.0, 6.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_spline("s", &["a", "b", "c"], false).unwrap();
            sk.add_line("l", "c", "a").unwrap();
        }),
        ("bullet", |sk| {
            for (p, x, y) in [
                ("a", 0.0, 0.0),
                ("b", 3.0, 0.0),
                ("c", 2.0, 5.0),
                ("d", 0.0, 8.0),
            ] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_line("base", "a", "b").unwrap();
            sk.add_spline("s", &["b", "c", "d"], false).unwrap();
            sk.add_line("l", "d", "a").unwrap();
        }),
    ];
    for (what, draw) in profiles {
        let mut sk = Sketch::new(Tolerance::default());
        draw(&mut sk);
        let frame = Frame3::new(Point3::new(1.0, 2.0, 3.0), Vec3::Z, Vec3::X).unwrap();
        let body = revolve("part", "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        round_trip(&body);
        for op in [BooleanOp::Intersect, BooleanOp::Subtract] {
            let top = match what {
                "ball" | "dome" => 3.0,
                "cone" => 4.0,
                "spindle" => 6.0,
                _ => 8.0,
            };
            // The sketch's y runs along the world's y here: a box over
            // everything above a level one below the point.
            let mut sq = Sketch::new(Tolerance::default());
            for (p, x, y) in [
                ("p1", -9.0, -9.0),
                ("p2", 9.0, -9.0),
                ("p3", 9.0, 9.0),
                ("p4", -9.0, 9.0),
            ] {
                sq.add_point(p, x, y).unwrap();
            }
            for (l, p, q) in [
                ("l1", "p1", "p2"),
                ("l2", "p2", "p3"),
                ("l3", "p3", "p4"),
                ("l4", "p4", "p1"),
            ] {
                sq.add_line(l, p, q).unwrap();
            }
            let level =
                Frame3::new(Point3::new(1.0, 2.0 + top - 1.0, 3.0), Vec3::Y, Vec3::X).unwrap();
            let slab = extrude("slab", "q", &sq, level, 5.0).unwrap();
            let piece = boolean(&body, &slab, op)
                .unwrap_or_else(|e| panic!("{what} {op:?}: {e}"))
                .unwrap_or_else(|| panic!("{what} {op:?}: nothing"));
            // Cut from a spline's surface the edge is traced, which
            // leaves a volume good to a part in ten million (record
            // 0017), as built and as read back alike; from a cone or a
            // ball it is a circle, and exact.
            let traced = matches!(what, "spindle" | "bullet");
            round_trip_to(&piece, if traced { 1e-7 } else { 1e-9 });
            if what == "spindle" && op == BooleanOp::Intersect {
                // By hand: the spline's last third of a half is
                // x = 3 f(t) at y = 6 - 3t, t from 0 to 1/3, with
                // f = 1.5 t - 0.5 t^3; the cap is pi times 9 times 3
                // times the integral of f^2, which is
                // 0.75 t^3 - 0.3 t^5 + t^7 / 28.
                let t: f64 = 1.0 / 3.0;
                let (t3, t5) = (t * t * t, t * t * t * t * t);
                let by_hand =
                    27.0 * std::f64::consts::PI * (0.75 * t3 - 0.3 * t5 + t5 * t * t / 28.0);
                let got = mass_properties(&piece).unwrap().volume;
                assert!(
                    (got - by_hand).abs() <= 1e-7 * by_hand,
                    "the spindle's cap: {got} and not {by_hand}"
                );
            }
        }
    }
}

/// A measure says how far out it may be, and that must cover how far out
/// it is. The cap cut from a spline spindle a level under its point has
/// an edge traced where a plane crosses the spline's surface, which lies
/// on the plane and only within the tracing's reach of the surface; the
/// cap's volume and area are a little out for it, by more than rounding,
/// and the measure once said they were out by nothing.
///
/// By hand: the spline's last third of a half is x = 3 f(t) at
/// y = 6 - 3t, t from 0 to 1/3, with f = 1.5 t - 0.5 t^3 and slope
/// 1.5 (1 - t^2). The cap's volume is pi times 27 times the integral of
/// f^2, which is 0.75 t^3 - 0.3 t^5 + t^7 / 28; its area is 2 pi times
/// the integral of 3 f sqrt(9 + 9 f'^2), by Simpson's rule, and the disc
/// under it, pi (3 f(1/3))^2.
#[test]
fn a_measure_s_stated_error_covers_an_edge_off_its_face() {
    let pi = std::f64::consts::PI;
    let f = |t: f64| 1.5 * t - 0.5 * t * t * t;
    let df = |t: f64| 1.5 * (1.0 - t * t);
    let t: f64 = 1.0 / 3.0;
    let (t3, t5) = (t * t * t, t * t * t * t * t);
    let volume = 27.0 * pi * (0.75 * t3 - 0.3 * t5 + t5 * t * t / 28.0);
    let n = 2000;
    let h = t / f64::from(n);
    let g = |t: f64| 3.0 * f(t) * (9.0 + 9.0 * df(t) * df(t)).sqrt();
    let mut sum = g(0.0) + g(t);
    for k in 1..n {
        sum += g(f64::from(k) * h) * if k % 2 == 1 { 4.0 } else { 2.0 };
    }
    let area = 2.0 * pi * sum * h / 3.0 + pi * 9.0 * f(t) * f(t);

    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [("a", 0.0, 0.0), ("b", 3.0, 3.0), ("c", 0.0, 6.0)] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_spline("s", &["a", "b", "c"], false).unwrap();
    sk.add_line("l", "c", "a").unwrap();
    let origin = Point3::new(1.0, 2.0, 3.0);
    let frame = Frame3::new(origin, Vec3::Z, Vec3::X).unwrap();
    let body = revolve("part", "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap();
    let mut sq = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("p1", -9.0, -9.0),
        ("p2", 9.0, -9.0),
        ("p3", 9.0, 9.0),
        ("p4", -9.0, 9.0),
    ] {
        sq.add_point(p, x, y).unwrap();
    }
    for (l, p, q) in [
        ("l1", "p1", "p2"),
        ("l2", "p2", "p3"),
        ("l3", "p3", "p4"),
        ("l4", "p4", "p1"),
    ] {
        sq.add_line(l, p, q).unwrap();
    }
    let level = Frame3::new(origin + Vec3::Y * 5.0, Vec3::Y, Vec3::X).unwrap();
    let slab = extrude("slab", "q", &sq, level, 5.0).unwrap();
    let cap = boolean(&body, &slab, BooleanOp::Intersect)
        .unwrap()
        .unwrap();
    let text = String::from_utf8(to_step("part", &[("part", &cap)], 1.0).unwrap()).unwrap();
    let back = from_step(&text, "part", &Tolerance::default()).unwrap();
    for (which, b) in [("as built", &cap), ("as read back", &back[0])] {
        let m = mass_properties(b).unwrap();
        let (dv, da) = ((m.volume - volume).abs(), (m.area - area).abs());
        // The case is only a case while the figure is out by more than
        // rounding.
        assert!(dv > 1e-12 * volume, "{which}: the volume is no longer out");
        assert!(
            dv <= m.volume_error,
            "{which}: volume {} is {dv:e} from {volume}, and says it may be {:e} out",
            m.volume,
            m.volume_error
        );
        assert!(
            da <= m.area_error + 1e-12 * area,
            "{which}: area {} is {da:e} from {area}, and says it may be {:e} out",
            m.area,
            m.area_error
        );
        // And what it says is not so wide as to say nothing.
        assert!(
            m.volume_error <= 1e-6 * volume && m.area_error <= 1e-6 * area,
            "{which}: {:e} and {:e}",
            m.volume_error,
            m.area_error
        );
    }
}
