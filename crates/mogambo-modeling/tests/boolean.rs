//! Booleans of boxes and cylinders, checked against closed forms and the
//! algebraic laws of record 0012.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{BooleanError, BooleanOp, boolean, extrude, mass_properties};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;
use mogambo_topology::Body;

fn at(z: f64) -> Frame3 {
    Frame3::new(Point3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap()
}

/// A box from `lo` to `hi`, made by the feature `id`.
fn cuboid(id: &str, lo: [f64; 3], hi: [f64; 3]) -> Body {
    cuboid_in(id, Frame3::WORLD, lo, hi)
}

/// A box from `lo` to `hi` in the coordinates of `frame`.
fn cuboid_in(id: &str, frame: Frame3, lo: [f64; 3], hi: [f64; 3]) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("p1", lo[0], lo[1]),
        ("p2", hi[0], lo[1]),
        ("p3", hi[0], hi[1]),
        ("p4", lo[0], hi[1]),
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
    let plane = Frame3::new(frame.to_world(0.0, 0.0, lo[2]), frame.z(), frame.x()).unwrap();
    extrude(id, "s", &sk, plane, hi[2] - lo[2]).unwrap()
}

/// A cylinder about the vertical line through `(x, y)`.
fn rod(id: &str, x: f64, y: f64, r: f64, z0: f64, z1: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", x, y).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    extrude(id, "s", &sk, at(z0), z1 - z0).unwrap()
}

fn volume(b: &Option<Body>) -> f64 {
    b.as_ref()
        .map_or(0.0, |b| mass_properties(b).unwrap().volume)
}

fn run(a: &Body, b: &Body, op: BooleanOp) -> Option<Body> {
    boolean(a, b, op).unwrap_or_else(|e| panic!("{op:?}: {e}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + b.abs())
}

#[test]
fn overlapping_boxes() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let b = cuboid("b", [5.0, 5.0, 5.0], [15.0, 15.0, 15.0]);
    let u = run(&a, &b, BooleanOp::Union);
    let s = run(&a, &b, BooleanOp::Subtract);
    let i = run(&a, &b, BooleanOp::Intersect);
    assert!(close(volume(&u), 2000.0 - 125.0), "union {}", volume(&u));
    assert!(close(volume(&s), 1000.0 - 125.0), "subtract {}", volume(&s));
    assert!(close(volume(&i), 125.0), "intersect {}", volume(&i));
    // The corner cut out of `a` is bounded by three faces of `b`.
    let s = s.unwrap();
    assert_eq!(s.face_ids().len(), 9);
    assert!(s.face_named("b:cap.start").is_some());
}

#[test]
fn a_hole_through_a_plate() {
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [40.0, 20.0, 5.0]);
    let tool = rod("hole", 20.0, 10.0, 3.0, -1.0, 6.0);
    let s = run(&plate, &tool, BooleanOp::Subtract).unwrap();
    let expected = 40.0 * 20.0 * 5.0 - PI * 9.0 * 5.0;
    assert!(
        close(volume(&Some(s.clone())), expected),
        "{}",
        volume(&Some(s.clone()))
    );
    assert_eq!(s.face_ids().len(), 7);
    // The wall of the hole is the tool's side, facing into the hole.
    assert!(s.face_named("hole:side(s:c)").is_some());
    assert!(s.face_named("plate:cap.end").is_some());
}

#[test]
fn a_blind_hole_and_a_flush_hole() {
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [40.0, 20.0, 5.0]);
    // Ends inside the plate.
    let blind = rod("blind", 10.0, 10.0, 2.0, 2.0, 8.0);
    let s = run(&plate, &blind, BooleanOp::Subtract);
    assert!(close(volume(&s), 4000.0 - PI * 4.0 * 3.0), "{}", volume(&s));
    // Exactly as deep as the plate: its ends lie on the plate's faces.
    let flush = rod("flush", 30.0, 10.0, 2.0, 0.0, 5.0);
    let s = run(&plate, &flush, BooleanOp::Subtract);
    assert!(close(volume(&s), 4000.0 - PI * 4.0 * 5.0), "{}", volume(&s));
}

#[test]
fn a_boss_on_a_plate() {
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [40.0, 20.0, 5.0]);
    let boss = rod("boss", 20.0, 10.0, 4.0, 5.0, 15.0);
    let u = run(&plate, &boss, BooleanOp::Union).unwrap();
    assert!(close(volume(&Some(u.clone())), 4000.0 + PI * 16.0 * 10.0));
    // The plate's top keeps its name and gains the boss's footprint as a
    // boundary; the boss's bottom is gone.
    assert!(u.face_named("plate:cap.end").is_some());
    assert!(u.face_named("boss:cap.start").is_none());
    assert_eq!(u.face_ids().len(), 8);
}

#[test]
fn boxes_sharing_a_face() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let b = cuboid("b", [10.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let u = run(&a, &b, BooleanOp::Union);
    assert!(close(volume(&u), 2000.0));
    assert!(run(&a, &b, BooleanOp::Intersect).is_none());
    let s = run(&a, &b, BooleanOp::Subtract);
    assert!(close(volume(&s), 1000.0));
}

#[test]
fn a_body_minus_itself_is_empty() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [10.0, 7.0, 3.0]);
    assert!(run(&a, &a, BooleanOp::Subtract).is_none());
    assert!(close(volume(&run(&a, &a, BooleanOp::Union)), 210.0));
    assert!(close(volume(&run(&a, &a, BooleanOp::Intersect)), 210.0));
}

#[test]
fn disjoint_bodies() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = cuboid("b", [5.0, 5.0, 5.0], [6.0, 6.0, 6.0]);
    let u = run(&a, &b, BooleanOp::Union).unwrap();
    assert_eq!(u.lump_ids().len(), 2);
    assert!(close(volume(&Some(u)), 2.0));
    assert!(run(&a, &b, BooleanOp::Intersect).is_none());
    assert!(close(volume(&run(&a, &b, BooleanOp::Subtract)), 1.0));
}

#[test]
fn a_hollow_is_a_void_in_the_solid() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let b = cuboid("b", [4.0, 4.0, 4.0], [6.0, 6.0, 6.0]);
    let hollow = boolean(&a, &b, BooleanOp::Subtract).unwrap().unwrap();
    let lumps: Vec<_> = hollow.lump_ids().collect();
    assert_eq!(lumps.len(), 1);
    assert_eq!(hollow.lump(lumps[0]).shells().len(), 2);
    let v = mass_properties(&hollow).unwrap().volume;
    assert!((v - 992.0).abs() < 1e-9, "{v}");
    // Filling the void again leaves one shell.
    let full = boolean(&hollow, &b, BooleanOp::Union).unwrap().unwrap();
    let lumps: Vec<_> = full.lump_ids().collect();
    assert_eq!(full.lump(lumps[0]).shells().len(), 1);
    // Two solids, each with a void of its own, keep their voids apart.
    let c = cuboid("c", [20.0, 0.0, 0.0], [30.0, 10.0, 10.0]);
    let d = cuboid("d", [24.0, 4.0, 4.0], [26.0, 6.0, 6.0]);
    let two = boolean(
        &hollow,
        &boolean(&c, &d, BooleanOp::Subtract).unwrap().unwrap(),
        BooleanOp::Union,
    )
    .unwrap()
    .unwrap();
    let shells: Vec<usize> = two.lump_ids().map(|l| two.lump(l).shells().len()).collect();
    assert_eq!(shells, vec![2, 2]);
}

/// `vol(A ∪ B) = vol(A) + vol(B) − vol(A ∩ B)` and `vol(A − B) = vol(A) −
/// vol(A ∩ B)`, with the intersection known in closed form.
#[test]
fn random_boxes_obey_the_volume_laws() {
    let mut rng = Rng::new(13);
    for case in 0..150 {
        let corner = |rng: &mut Rng| {
            let lo = [
                rng.uniform(-10.0, 10.0),
                rng.uniform(-10.0, 10.0),
                rng.uniform(-10.0, 10.0),
            ];
            let hi = [
                lo[0] + rng.uniform(0.5, 12.0),
                lo[1] + rng.uniform(0.5, 12.0),
                lo[2] + rng.uniform(0.5, 12.0),
            ];
            (lo, hi)
        };
        let (alo, ahi) = corner(&mut rng);
        let (blo, bhi) = corner(&mut rng);
        let (a, b) = (cuboid("a", alo, ahi), cuboid("b", blo, bhi));
        let va: f64 = (0..3).map(|k| ahi[k] - alo[k]).product();
        let vb: f64 = (0..3).map(|k| bhi[k] - blo[k]).product();
        let vi: f64 = (0..3)
            .map(|k| (ahi[k].min(bhi[k]) - alo[k].max(blo[k])).max(0.0))
            .product();
        let what = format!("case {case}: {alo:?}-{ahi:?} and {blo:?}-{bhi:?}");
        let u = boolean(&a, &b, BooleanOp::Union).unwrap_or_else(|e| panic!("{what}: union: {e}"));
        let s = boolean(&a, &b, BooleanOp::Subtract);
        let i = boolean(&a, &b, BooleanOp::Intersect)
            .unwrap_or_else(|e| panic!("{what}: intersect: {e}"));
        assert!(
            close(volume(&u), va + vb - vi),
            "{what}: union {} vs {}",
            volume(&u),
            va + vb - vi
        );
        assert!(
            close(volume(&i), vi),
            "{what}: intersect {} vs {vi}",
            volume(&i)
        );
        match s {
            Ok(s) => assert!(
                close(volume(&s), va - vi),
                "{what}: subtract {} vs {}",
                volume(&s),
                va - vi
            ),
            // B strictly inside A leaves a hollow.
            Err(BooleanError::Voids) => assert!((0..3).all(|k| blo[k] > alo[k] && bhi[k] < ahi[k])),
            Err(e) => panic!("{what}: subtract: {e}"),
        }
    }
}

/// Plates drilled with random holes keep their volume law, and moving both
/// bodies together changes nothing.
#[test]
fn random_holes_in_tilted_plates() {
    let mut rng = Rng::new(21);
    for case in 0..60 {
        let (w, h, t) = (
            rng.uniform(5.0, 80.0),
            rng.uniform(5.0, 80.0),
            rng.uniform(0.5, 10.0),
        );
        let r = rng.uniform(0.05, 0.45) * w.min(h);
        let (x, y) = (
            rng.uniform(r * 1.1, w - r * 1.1),
            rng.uniform(r * 1.1, h - r * 1.1),
        );
        let plate = cuboid("plate", [0.0, 0.0, 0.0], [w, h, t]);
        let tool = rod("hole", x, y, r, -1.0, t + 1.0);
        let s = boolean(&plate, &tool, BooleanOp::Subtract)
            .unwrap_or_else(|e| panic!("case {case}: {e}"));
        let expected = w * h * t - PI * r * r * t;
        assert!(
            close(volume(&s), expected),
            "case {case}: {} vs {expected}",
            volume(&s)
        );
    }
}

fn box_laws(frame: Frame3, seed: u64, cases: usize, grid: Option<f64>) {
    let mut refused = 0;
    let mut coincident = 0;
    let mut rng = Rng::new(seed);
    for case in 0..cases {
        let corner = |rng: &mut Rng| {
            let pick = |rng: &mut Rng, lo: f64, hi: f64| match grid {
                Some(g) => (rng.uniform(lo / g, hi / g)).floor() * g,
                None => rng.uniform(lo, hi),
            };
            let lo = [
                pick(rng, 0.0, 4.0),
                pick(rng, 0.0, 4.0),
                pick(rng, 0.0, 4.0),
            ];
            let hi = [
                lo[0] + pick(rng, 1.0, 4.0).max(grid.unwrap_or(0.5)),
                lo[1] + pick(rng, 1.0, 4.0).max(grid.unwrap_or(0.5)),
                lo[2] + pick(rng, 1.0, 4.0).max(grid.unwrap_or(0.5)),
            ];
            (lo, hi)
        };
        let (alo, ahi) = corner(&mut rng);
        let (blo, bhi) = corner(&mut rng);
        let (a, b) = (
            cuboid_in("a", frame, alo, ahi),
            cuboid_in("b", frame, blo, bhi),
        );
        let va: f64 = (0..3).map(|k| ahi[k] - alo[k]).product();
        let vb: f64 = (0..3).map(|k| bhi[k] - blo[k]).product();
        let overlap: Vec<f64> = (0..3)
            .map(|k| ahi[k].min(bhi[k]) - alo[k].max(blo[k]))
            .collect();
        let vi: f64 = overlap.iter().map(|o| o.max(0.0)).product();
        // Boxes touching along an edge or at a corner make non-manifold
        // unions, which are refused.
        let touching = overlap.iter().filter(|&&o| o.abs() < 1e-9).count();
        let touches_badly = overlap.iter().all(|&o| o > -1e-9) && touching >= 2;
        let what = format!("case {case}: {alo:?}-{ahi:?} and {blo:?}-{bhi:?}");
        if (0..3).any(|k| {
            (alo[k] - blo[k]).abs() < 1e-9
                || (ahi[k] - bhi[k]).abs() < 1e-9
                || (ahi[k] - blo[k]).abs() < 1e-9
                || (alo[k] - bhi[k]).abs() < 1e-9
        }) {
            coincident += 1;
        }
        for (op, expected) in [
            (BooleanOp::Union, va + vb - vi),
            (BooleanOp::Subtract, va - vi),
            (BooleanOp::Intersect, vi),
        ] {
            match boolean(&a, &b, op) {
                Ok(r) => assert!(
                    close(volume(&r), expected),
                    "{what}: {op:?} {} vs {expected}",
                    volume(&r)
                ),
                Err(BooleanError::NonManifold(_)) if touches_badly => refused += 1,
                Err(BooleanError::Voids)
                    if op == BooleanOp::Subtract
                        && (0..3).all(|k| blo[k] > alo[k] && bhi[k] < ahi[k]) =>
                {
                    refused += 1
                }
                Err(e) => panic!("{what}: {op:?}: {e}"),
            }
        }
    }
    // The generator must actually produce the hard cases, and most of them
    // must be answered rather than refused.
    if grid.is_some() {
        assert!(
            coincident * 2 > cases,
            "only {coincident} of {cases} cases share a plane"
        );
    }
    assert!(
        refused * 10 < cases * 3,
        "{refused} of {} answers refused",
        cases * 3
    );
    eprintln!("{cases} cases, {coincident} sharing a plane, {refused} answers refused");
}

/// Boxes on a coarse grid share planes, edges and corners all the time.
#[test]
fn boxes_on_a_grid_obey_the_volume_laws() {
    box_laws(Frame3::WORLD, 3, 300, Some(1.0));
}

/// The same, turned to an awkward angle and moved far from the origin.
#[test]
fn tilted_boxes_obey_the_volume_laws() {
    let frame = Frame3::new(
        Point3::new(1234.5, -987.25, 333.0),
        Vec3::new(0.3, -0.5, 0.81),
        Vec3::new(1.0, 0.2, 0.0),
    )
    .unwrap();
    box_laws(frame, 4, 150, None);
    box_laws(frame, 5, 150, Some(1.0));
}

/// Faces that end up on one surface become one face, and edges that
/// continue one another become one edge, so the result is as simple as the
/// shape.
#[test]
fn coplanar_pieces_are_joined() {
    let a = cuboid("a", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let b = cuboid("b", [10.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let u = run(&a, &b, BooleanOp::Union).unwrap();
    assert_eq!(
        (u.face_ids().len(), u.edge_ids().len(), u.vertex_ids().len()),
        (6, 12, 8)
    );
    assert!(u.face_named("merge(a:cap.end; b:cap.end)").is_some());

    // An L: a base with an upright standing on its front edge.
    let base = cuboid("base", [0.0, 0.0, 0.0], [60.0, 40.0, 6.0]);
    let upright = cuboid("up", [0.0, 0.0, 0.0], [60.0, 6.0, 50.0]);
    let l = run(&base, &upright, BooleanOp::Union).unwrap();
    assert_eq!(
        (l.face_ids().len(), l.edge_ids().len(), l.vertex_ids().len()),
        (8, 18, 12)
    );
    let v = volume(&Some(l));
    assert!(close(v, 60.0 * 40.0 * 6.0 + 60.0 * 6.0 * 44.0), "{v}");
}
