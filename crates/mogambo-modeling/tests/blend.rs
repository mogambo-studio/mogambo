//! Chamfers and fillets, checked against closed forms.

use mogambo_geometry::Curve;
use mogambo_math::{Frame3, Point3, Tolerance, scalar::PI};
use mogambo_modeling::{
    Blend, BooleanOp, MeshOptions, blend, boolean, extrude, mass_properties, tessellate,
};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, EdgeId};

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("p1", x0, y0),
        ("p2", x1, y0),
        ("p3", x1, y1),
        ("p4", x0, y1),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, a, b) in [
        ("l1", "p1", "p2"),
        ("l2", "p2", "p3"),
        ("l3", "p3", "p4"),
        ("l4", "p4", "p1"),
    ] {
        sk.add_line(l, a, b).unwrap();
    }
    sk
}

/// A 40 × 20 × 10 block with its corner at the origin.
fn block() -> Body {
    extrude(
        "block",
        "s",
        &rectangle(0.0, 0.0, 40.0, 20.0),
        Frame3::WORLD,
        10.0,
    )
    .unwrap()
}

fn volume(b: &Body) -> f64 {
    mass_properties(b).unwrap().volume
}

/// The edge whose middle is nearest `p`.
fn edge_at(b: &Body, p: Point3) -> EdgeId {
    b.edge_ids()
        .min_by(|&x, &y| {
            let m = |e: EdgeId| {
                let ed = b.edge(e);
                let [t0, t1] = ed.interval();
                b.curve(ed.curve()).point(0.5 * (t0 + t1)).distance(p)
            };
            m(x).total_cmp(&m(y))
        })
        .unwrap()
}

/// The result must be valid (blend checks it) and mesh to a closed shell.
fn checked(b: Body) -> Body {
    let mesh = tessellate(&b, &MeshOptions::for_tolerance(b.tolerance())).unwrap();
    assert!(mesh.is_closed());
    b
}

fn close(what: &str, got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-8 * want.abs(),
        "{what}: {got} vs {want}"
    );
}

#[test]
fn a_convex_edge_filleted_and_chamfered() {
    let b = block();
    let v = volume(&b);
    // The vertical edge at (40, 20).
    let e = edge_at(&b, Point3::new(40.0, 20.0, 5.0));
    let r = 3.0;
    let f = checked(blend("round", &b, &[e], Blend::Fillet(r)).unwrap());
    close("fillet", volume(&f), v - (1.0 - PI / 4.0) * r * r * 10.0);
    // The top front edge, along X.
    let e = edge_at(&b, Point3::new(20.0, 0.0, 10.0));
    let d = 2.0;
    let c = checked(blend("bevel", &b, &[e], Blend::Chamfer(d)).unwrap());
    close("chamfer", volume(&c), v - d * d / 2.0 * 40.0);
}

#[test]
fn a_concave_edge_gains_material() {
    // An L: the block with a step cut from its top, leaving a concave edge
    // along X at (y = 10, z = 5).
    let b = block();
    let step = extrude(
        "step",
        "t",
        &rectangle(-1.0, 10.0, 41.0, 21.0),
        Frame3::new(
            Point3::new(0.0, 0.0, 5.0),
            mogambo_math::Vec3::Z,
            mogambo_math::Vec3::X,
        )
        .unwrap(),
        6.0,
    )
    .unwrap();
    let l = boolean(&b, &step, BooleanOp::Subtract).unwrap().unwrap();
    let v = volume(&l);
    let e = edge_at(&l, Point3::new(20.0, 10.0, 5.0));
    let r = 2.0;
    let f = checked(blend("round", &l, &[e], Blend::Fillet(r)).unwrap());
    close(
        "concave fillet",
        volume(&f),
        v + (1.0 - PI / 4.0) * r * r * 40.0,
    );
    let c = checked(blend("bevel", &l, &[e], Blend::Chamfer(r)).unwrap());
    close("concave chamfer", volume(&c), v + r * r / 2.0 * 40.0);
}

#[test]
fn a_hole_rim_rounded_and_countersunk() {
    let b = block();
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 20.0, 10.0).unwrap();
    sk.add_circle("h", "o", 4.0).unwrap();
    let hole = extrude("hole", "c", &sk, Frame3::WORLD, 10.0).unwrap();
    let plate = boolean(&b, &hole, BooleanOp::Subtract).unwrap().unwrap();
    let v = volume(&plate);
    let rim = plate
        .edge_ids()
        .find(|&e| {
            let ed = plate.edge(e);
            matches!(plate.curve(ed.curve()), Curve::Circle(_))
                && plate.vertex(ed.start()).point().z > 9.0
        })
        .unwrap();
    let (big, r) = (4.0, 1.5);
    let f = checked(blend("round", &plate, &[rim], Blend::Fillet(r)).unwrap());
    // Pappus: the corner's area times the path of its centroid.
    let area = (1.0 - PI / 4.0) * r * r;
    let centroid = big + r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    close("rim fillet", volume(&f), v - 2.0 * PI * centroid * area);
    let c = checked(blend("sink", &plate, &[rim], Blend::Chamfer(r)).unwrap());
    let area = r * r / 2.0;
    let centroid = big + r / 3.0;
    close("rim chamfer", volume(&c), v - 2.0 * PI * centroid * area);
}

#[test]
fn chamfers_meet_at_a_corner() {
    // Three chamfered edges meeting at one corner of the block.
    let b = block();
    let edges = [
        edge_at(&b, Point3::new(20.0, 0.0, 10.0)),
        edge_at(&b, Point3::new(0.0, 10.0, 10.0)),
        edge_at(&b, Point3::new(0.0, 0.0, 5.0)),
    ];
    let c = checked(blend("bevel", &b, &edges, Blend::Chamfer(1.0)).unwrap());
    assert!(volume(&c) < volume(&b));
}

/// A D: an arc and a line meeting at two points, so the same two faces
/// meet along two edges. Extruded or revolved, the edges and vertices are
/// told apart by the sketch points they come from (record 0007), and the
/// names survive a change of size.
#[test]
fn faces_meeting_twice_have_distinct_named_edges() {
    let d = |r: f64| {
        let mut sk = Sketch::new(Tolerance::default());
        sk.add_point("c", 20.0, 0.0).unwrap();
        sk.add_point("a", 20.0, -r).unwrap();
        sk.add_point("b", 20.0, r).unwrap();
        sk.add_arc("round", "c", "a", "b").unwrap();
        sk.add_line("flat", "b", "a").unwrap();
        sk
    };
    let names = |body: &Body| {
        let mut v: Vec<String> = body
            .edge_ids()
            .map(|e| body.names().text(body.edge(e).name()).to_owned())
            .collect();
        v.extend(
            body.vertex_ids()
                .map(|x| body.names().text(body.vertex(x).name()).to_owned()),
        );
        v.sort();
        v
    };
    let small = extrude("boss", "d", &d(5.0), Frame3::WORLD, 3.0).unwrap();
    let large = extrude("boss", "d", &d(7.0), Frame3::WORLD, 3.0).unwrap();
    assert_eq!(names(&small), names(&large));
    assert!(names(&small).iter().any(|n| n.ends_with("#1")));
    let turned = mogambo_modeling::revolve(
        "ring",
        "d",
        &d(5.0),
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap();
    let pi = PI;
    // Pappus: the half disc's area about the Y axis, its centroid at
    // 20 + 4r/3π.
    let r = 5.0_f64;
    let want = 2.0 * pi * (20.0 + 4.0 * r / (3.0 * pi)) * (pi * r * r / 2.0);
    close("revolved D", volume(&turned), want);
}

#[test]
fn a_box_filleted_all_round_has_spherical_corners() {
    let b = block();
    let all: Vec<EdgeId> = b.edge_ids().collect();
    for r in [2.0, 4.0] {
        let rounded = blend("f", &b, &all, Blend::Fillet(r)).unwrap();
        // A box of the inner size grown by r: the inner box, slabs on its
        // faces, quarter cylinders on its edges and a ball over its corners.
        let (x, y, z) = (40.0 - 2.0 * r, 20.0 - 2.0 * r, 10.0 - 2.0 * r);
        let want = x * y * z
            + 2.0 * r * (x * y + y * z + x * z)
            + PI * r * r * (x + y + z)
            + 4.0 / 3.0 * PI * r * r * r;
        let got = mass_properties(&rounded).unwrap().volume;
        assert!(
            (got - want).abs() <= 1e-9 * want,
            "r = {r}: {got} vs {want}"
        );
        let spheres = rounded
            .face_ids()
            .filter(|&f| {
                matches!(
                    rounded.surface(rounded.face(f).surface()),
                    mogambo_geometry::Surface::Sphere(_)
                )
            })
            .count();
        assert_eq!(spheres, 8, "r = {r}");
        let o = MeshOptions::for_tolerance(rounded.tolerance());
        let m = tessellate(&rounded, &o).unwrap();
        assert!(m.is_closed(), "r = {r}: the mesh is open");
    }
    // Three edges at one corner alone: the corner is still a ball's.
    let corner: Vec<EdgeId> = {
        let v = b.vertex_ids().next().unwrap();
        b.edge_ids()
            .filter(|&e| b.edge(e).start() == v || b.edge(e).end() == v)
            .collect()
    };
    assert_eq!(corner.len(), 3);
    let one = blend("f", &b, &corner, Blend::Fillet(2.0)).unwrap();
    let removed =
        (4.0 - PI) * 4.0 / 4.0 * (40.0 + 20.0 + 10.0 - 3.0 * 2.0) + (8.0 - PI * 8.0 / 6.0);
    let got = mass_properties(&one).unwrap().volume;
    assert!((got - (8000.0 - removed)).abs() <= 1e-9 * 8000.0, "{got}");
}
