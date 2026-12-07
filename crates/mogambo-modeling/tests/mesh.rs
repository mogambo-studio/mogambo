//! Meshes of solids: closed, outward, and close to the exact volume.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{MeshOptions, extrude, mass_properties, tessellate};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;

fn plate(w: f64, h: f64, holes: &[(f64, f64, f64)]) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [
        ("p1", 0.0, 0.0),
        ("p2", w, 0.0),
        ("p3", w, h),
        ("p4", 0.0, h),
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
    for (k, &(x, y, r)) in holes.iter().enumerate() {
        let (o, c) = (format!("o{k}"), format!("h{k}"));
        sk.add_point(&o, x, y).unwrap();
        sk.add_circle(&c, &o, r).unwrap();
    }
    sk
}

/// The volume lost to chords: each hole's polygon is inscribed in its
/// circle, so the mesh is slightly larger than the exact solid.
fn check(sk: &Sketch, plane: Frame3, depth: f64) {
    let body = extrude("f", "k", sk, plane, depth).unwrap();
    let options = MeshOptions::for_tolerance(&Tolerance::default());
    let mesh = tessellate(&body, &options).unwrap_or_else(|e| panic!("{e}"));
    assert!(mesh.is_closed(), "mesh is not closed");
    let exact = mass_properties(&body).unwrap();
    let area = exact.area;
    // Each chord removes at most `chord` times its length of area, so the
    // volumes may differ by at most chord × area.
    let bound = options.chord * area;
    let diff = (mesh.volume() - exact.volume).abs();
    assert!(
        diff <= bound,
        "mesh volume {} vs exact {}: off by {diff}, bound {bound}",
        mesh.volume(),
        exact.volume
    );
    for t in &mesh.triangles {
        assert!(mesh.normal(*t) != Vec3::ZERO, "degenerate triangle {t:?}");
    }
}

#[test]
fn a_box_is_twelve_triangles() {
    let body = extrude("f", "k", &plate(4.0, 3.0, &[]), Frame3::WORLD, 2.0).unwrap();
    let mesh = tessellate(&body, &MeshOptions::for_tolerance(&Tolerance::default())).unwrap();
    assert_eq!(mesh.triangles.len(), 12);
    assert_eq!(mesh.positions.len(), 8);
    assert!(mesh.is_closed());
    assert!((mesh.volume() - 24.0).abs() < 1e-12);
}

#[test]
fn plates_with_holes_mesh_closed() {
    check(
        &plate(40.0, 20.0, &[(20.0, 10.0, 3.25)]),
        Frame3::WORLD,
        10.0,
    );
    check(
        &plate(
            60.0,
            30.0,
            &[(10.0, 15.0, 3.25), (50.0, 15.0, 3.25), (30.0, 22.0, 5.0)],
        ),
        Frame3::WORLD,
        -8.0,
    );
    let tilted = Frame3::new(
        Point3::new(100.0, -50.0, 25.0),
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(-1.0, 0.0, 0.3),
    )
    .unwrap();
    check(&plate(12.0, 7.0, &[(4.0, 3.0, 1.5)]), tilted, 8.0);
}

#[test]
fn a_slot_meshes_closed() {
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
    check(&sk, Frame3::WORLD, 3.0);
}

#[test]
fn a_disc_meshes_closed() {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 5.0, 5.0).unwrap();
    sk.add_circle("rim", "o", 50.0).unwrap();
    check(&sk, Frame3::WORLD, 2.0);
    let _ = PI;
}

#[test]
fn random_plates_mesh_closed() {
    let mut rng = Rng::new(5);
    for _ in 0..40 {
        let (w, h) = (rng.uniform(2.0, 200.0), rng.uniform(2.0, 200.0));
        let mut holes = Vec::new();
        // Up to four holes on a grid, so they never meet.
        let (nx, ny) = (2, 2);
        for i in 0..nx {
            for j in 0..ny {
                if rng.uniform(0.0, 1.0) < 0.6 {
                    let (cw, ch) = (w / nx as f64, h / ny as f64);
                    let r = rng.uniform(0.05, 0.4) * cw.min(ch);
                    let x = cw * i as f64 + rng.uniform(r * 1.1, cw - r * 1.1);
                    let y = ch * j as f64 + rng.uniform(r * 1.1, ch - r * 1.1);
                    holes.push((x, y, r));
                }
            }
        }
        check(&plate(w, h, &holes), Frame3::WORLD, rng.uniform(0.5, 50.0));
    }
}
