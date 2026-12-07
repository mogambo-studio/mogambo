//! Extrusion of real sketches into valid, named solids.

use std::collections::BTreeSet;

use mogambo_geometry::Surface;
use mogambo_math::{Frame3, Point3, Tolerance, Vec3};
use mogambo_modeling::{ExtrudeError, ProfileError, extrude};
use mogambo_sketch::{Constraint, Sketch};
use mogambo_testkit::Rng;
use mogambo_topology::{Body, Sense};

fn s(x: &str) -> String {
    x.to_owned()
}

/// A fully constrained plate: `width` by `height` with a hole of `diameter`
/// at its centre.
fn plate(width: f64, height: f64, diameter: Option<f64>) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    let pts = [
        ("p1", 0.0, 0.0),
        ("p2", 9.0, 0.5),
        ("p3", 9.5, 4.0),
        ("p4", -0.5, 5.0),
    ];
    for (id, x, y) in pts {
        sk.add_point(id, x, y).unwrap();
    }
    for (id, a, b) in [
        ("bottom", "p1", "p2"),
        ("right", "p2", "p3"),
        ("top", "p3", "p4"),
        ("left", "p4", "p1"),
    ] {
        sk.add_line(id, a, b).unwrap();
    }
    let mut c = |id: &str, k: Constraint| sk.constrain(id, k).unwrap();
    c(
        "fix",
        Constraint::Fixed {
            point: s("p1"),
            at: [0.0, 0.0],
        },
    );
    c("h1", Constraint::Horizontal { line: s("bottom") });
    c("h2", Constraint::Horizontal { line: s("top") });
    c("v1", Constraint::Vertical { line: s("left") });
    c("v2", Constraint::Vertical { line: s("right") });
    c(
        "width",
        Constraint::Distance {
            a: s("p1"),
            b: s("p2"),
            value: width,
        },
    );
    c(
        "height",
        Constraint::Distance {
            a: s("p2"),
            b: s("p3"),
            value: height,
        },
    );
    if let Some(d) = diameter {
        sk.add_point("o", 4.0, 2.0).unwrap();
        sk.add_circle("hole", "o", 1.0).unwrap();
        sk.add_line("diag", "p1", "p3").unwrap_or(());
        sk.constrain(
            "centred",
            Constraint::Midpoint {
                point: s("o"),
                line: s("diag"),
            },
        )
        .unwrap();
        sk.constrain(
            "size",
            Constraint::Diameter {
                curve: s("hole"),
                value: d,
            },
        )
        .unwrap();
    }
    sk.solve().unwrap();
    // The construction diagonal is not part of the outline.
    sk
}

/// The plate's outline with the hole, without the construction diagonal.
fn plate_profile(width: f64, height: f64, diameter: Option<f64>) -> Sketch {
    let solved = plate(width, height, diameter);
    let mut sk = Sketch::new(Tolerance::default());
    for id in ["p1", "p2", "p3", "p4"] {
        let [x, y] = solved.point(id).unwrap();
        sk.add_point(id, x, y).unwrap();
    }
    for (id, a, b) in [
        ("bottom", "p1", "p2"),
        ("right", "p2", "p3"),
        ("top", "p3", "p4"),
        ("left", "p4", "p1"),
    ] {
        sk.add_line(id, a, b).unwrap();
    }
    if diameter.is_some() {
        let [x, y] = solved.point("o").unwrap();
        sk.add_point("o", x, y).unwrap();
        sk.add_circle("hole", "o", solved.radius("hole").unwrap())
            .unwrap();
    }
    sk
}

fn names(body: &Body) -> BTreeSet<String> {
    let n = body.names();
    body.face_ids()
        .map(|f| n.text(body.face(f).name()).to_owned())
        .chain(
            body.edge_ids()
                .map(|e| n.text(body.edge(e).name()).to_owned()),
        )
        .chain(
            body.vertex_ids()
                .map(|v| n.text(body.vertex(v).name()).to_owned()),
        )
        .collect()
}

#[test]
fn a_plate_with_a_hole_is_a_valid_named_solid() {
    let sk = plate_profile(40.0, 20.0, Some(6.5));
    let body = extrude("boss", "base", &sk, Frame3::WORLD, 10.0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body.face_ids().len(), 7);
    assert_eq!(body.edge_ids().len(), 15);
    assert_eq!(body.vertex_ids().len(), 10);
    for name in [
        "boss:cap.start",
        "boss:cap.end",
        "boss:side(base:bottom)",
        "boss:side(base:hole)",
    ] {
        assert!(body.face_named(name).is_some(), "missing face {name}");
    }
    for name in [
        "boss:seam(base:hole)",
        "edge(boss:cap.end; boss:side(base:hole))",
        "edge(boss:side(base:bottom); boss:side(base:right))",
    ] {
        assert!(body.edge_named(name).is_some(), "missing edge {name}");
    }
    let corner = body
        .vertex_named("vertex(boss:cap.end; boss:side(base:right); boss:side(base:top))")
        .unwrap();
    let p = body.vertex(corner).point();
    assert!(p.distance(Point3::new(40.0, 20.0, 10.0)) < 1e-9, "{p:?}");

    // The hole's wall faces into the hole, against the cylinder's normal.
    let wall = body.face(body.face_named("boss:side(base:hole)").unwrap());
    assert!(matches!(body.surface(wall.surface()), Surface::Cylinder(_)));
    assert_eq!(wall.sense(), Sense::Reversed);
}

#[test]
fn names_survive_dimension_changes() {
    let small = extrude(
        "boss",
        "base",
        &plate_profile(40.0, 20.0, Some(6.5)),
        Frame3::WORLD,
        10.0,
    )
    .unwrap();
    let large = extrude(
        "boss",
        "base",
        &plate_profile(55.0, 31.0, Some(9.0)),
        Frame3::WORLD,
        4.0,
    )
    .unwrap();
    assert_eq!(names(&small), names(&large));
}

#[test]
fn negative_distances_extrude_below_the_plane() {
    let body = extrude(
        "cut",
        "base",
        &plate_profile(10.0, 5.0, None),
        Frame3::WORLD,
        -3.0,
    )
    .unwrap();
    let end = body.face(body.face_named("cut:cap.end").unwrap());
    let Surface::Plane(plane) = body.surface(end.surface()) else {
        panic!()
    };
    assert_eq!(plane.frame().origin().z, -3.0);
    assert_eq!(plane.frame().z(), -Vec3::Z);
}

#[test]
fn tilted_planes_work() {
    let plane = Frame3::new(
        Point3::new(100.0, -50.0, 25.0),
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(-1.0, 0.0, 0.3),
    )
    .unwrap();
    extrude(
        "boss",
        "base",
        &plate_profile(12.0, 7.0, Some(3.0)),
        plane,
        8.0,
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

/// A slot: two straight sides joined by half-circle ends.
#[test]
fn a_slot_with_arcs_is_valid() {
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [
        ("a", 0.0, -2.0),
        ("b", 10.0, -2.0),
        ("c", 10.0, 2.0),
        ("d", 0.0, 2.0),
        ("o1", 10.0, 0.0),
        ("o2", 0.0, 0.0),
    ] {
        sk.add_point(id, x, y).unwrap();
    }
    sk.add_line("lower", "a", "b").unwrap();
    sk.add_arc("right_end", "o1", "b", "c").unwrap();
    sk.add_line("upper", "c", "d").unwrap();
    sk.add_arc("left_end", "o2", "d", "a").unwrap();
    let body = extrude("slot", "s", &sk, Frame3::WORLD, 3.0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body.face_ids().len(), 6);
    let end = body.face(body.face_named("slot:side(s:right_end)").unwrap());
    assert_eq!(end.sense(), Sense::Same);
}

#[test]
fn bad_profiles_are_explained() {
    let tol = Tolerance::default();
    let mut open = Sketch::new(tol);
    open.add_point("a", 0.0, 0.0).unwrap();
    open.add_point("b", 1.0, 0.0).unwrap();
    open.add_line("l", "a", "b").unwrap();
    assert_eq!(
        extrude("f", "k", &open, Frame3::WORLD, 1.0).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Open(s("a")))
    );

    let empty = Sketch::new(tol);
    assert_eq!(
        extrude("f", "k", &empty, Frame3::WORLD, 1.0).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Empty)
    );
    assert!(matches!(
        extrude(
            "f",
            "k",
            &plate_profile(5.0, 5.0, None),
            Frame3::WORLD,
            1e-7
        )
        .unwrap_err(),
        ExtrudeError::BadDistance(_)
    ));
}

/// Plates of random size with holes at random places inside them.
#[test]
fn random_plates_with_holes_are_valid() {
    let mut rng = Rng::new(31);
    for _ in 0..200 {
        let (w, h) = (rng.uniform(1.0, 300.0), rng.uniform(1.0, 300.0));
        let r = rng.uniform(0.05, 0.45) * w.min(h);
        let (cx, cy) = (
            rng.uniform(r * 1.05, w - r * 1.05),
            rng.uniform(r * 1.05, h - r * 1.05),
        );
        let mut sk = Sketch::new(Tolerance::default());
        for (id, x, y) in [
            ("p1", 0.0, 0.0),
            ("p2", w, 0.0),
            ("p3", w, h),
            ("p4", 0.0, h),
            ("o", cx, cy),
        ] {
            sk.add_point(id, x, y).unwrap();
        }
        for (id, a, b) in [
            ("l1", "p1", "p2"),
            ("l2", "p2", "p3"),
            ("l3", "p3", "p4"),
            ("l4", "p4", "p1"),
        ] {
            sk.add_line(id, a, b).unwrap();
        }
        sk.add_circle("hole", "o", r).unwrap();
        let depth = rng.uniform(-100.0, 100.0);
        if depth.abs() < 0.01 {
            continue;
        }
        extrude("f", "k", &sk, Frame3::WORLD, depth)
            .unwrap_or_else(|e| panic!("{w} x {h}, hole {r} at ({cx}, {cy}), depth {depth}: {e}"));
    }
}

#[test]
fn crossing_and_touching_curves_are_found() {
    let crossing = |hole: (f64, f64, f64)| {
        let mut sk = plate_profile(20.0, 10.0, None);
        sk.add_point("c", hole.0, hole.1).unwrap();
        sk.add_circle("h", "c", hole.2).unwrap();
        extrude("f", "k", &sk, Frame3::WORLD, 1.0)
    };
    // Cuts the right edge.
    assert!(matches!(
        crossing((18.0, 5.0, 3.0)).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Crossing(..))
    ));
    // Touches the top edge.
    assert!(matches!(
        crossing((10.0, 7.0, 3.0)).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Crossing(..))
    ));
    // Clear of every edge.
    crossing((10.0, 5.0, 2.9)).unwrap();
    // Encloses the whole plate: a disc with a rectangular hole.
    crossing((10.0, 5.0, 12.0)).unwrap();

    // A bow tie crosses itself.
    let mut bow = Sketch::new(Tolerance::default());
    for (id, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 4.0, 4.0),
        ("c", 4.0, 0.0),
        ("d", 0.0, 4.0),
    ] {
        bow.add_point(id, x, y).unwrap();
    }
    for (id, p, q) in [
        ("ab", "a", "b"),
        ("bc", "b", "c"),
        ("cd", "c", "d"),
        ("da", "d", "a"),
    ] {
        bow.add_line(id, p, q).unwrap();
    }
    assert_eq!(
        extrude("f", "k", &bow, Frame3::WORLD, 1.0).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Crossing(s("ab"), s("cd")))
    );

    // Two holes that overlap each other.
    let mut two = plate_profile(20.0, 10.0, None);
    for (id, c, x) in [("h1", "c1", 8.0), ("h2", "c2", 11.0)] {
        two.add_point(c, x, 5.0).unwrap();
        two.add_circle(id, c, 2.0).unwrap();
    }
    assert!(matches!(
        extrude("f", "k", &two, Frame3::WORLD, 1.0).unwrap_err(),
        ExtrudeError::Profile(ProfileError::Crossing(..))
    ));
}

/// Separate regions, and islands inside holes, each become a lump.
#[test]
fn several_regions_make_several_lumps() {
    let tol = Tolerance::default();
    let mut two = Sketch::new(tol);
    for (i, ox) in [0.0, 20.0].iter().enumerate() {
        let o = format!("o{i}");
        two.add_point(&o, *ox, 0.0).unwrap();
        two.add_circle(&format!("c{i}"), &o, 3.0).unwrap();
    }
    let body = extrude("f", "k", &two, Frame3::WORLD, 1.0).unwrap();
    assert_eq!(body.lump_ids().len(), 2);
    assert!(body.face_named("f:cap.end(k:c0)").is_some());
    assert!(body.face_named("f:cap.start(k:c1)").is_some());

    let mut island = Sketch::new(tol);
    island.add_point("o", 0.0, 0.0).unwrap();
    for (id, r) in [("outer", 10.0), ("hole", 5.0), ("island", 2.0)] {
        island.add_circle(id, "o", r).unwrap();
    }
    let body = extrude("f", "k", &island, Frame3::WORLD, 1.0).unwrap();
    assert_eq!(body.lump_ids().len(), 2);
    let v = mogambo_modeling::mass_properties(&body).unwrap().volume;
    let expected = mogambo_math::scalar::PI * (100.0 - 25.0 + 4.0);
    assert!((v - expected).abs() < 1e-9 * expected, "{v} vs {expected}");
}
