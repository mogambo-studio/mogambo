//! Mass properties checked against closed-form values.

use mogambo_math::{Frame3, Point3, Tolerance, Transform3, Vec3, scalar::PI};
use mogambo_modeling::{MassProperties, extrude, mass_properties};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;

/// A `w` by `h` rectangle from the origin, with an optional hole of radius
/// `r` centred at `(cx, cy)`.
fn plate(w: f64, h: f64, hole: Option<(f64, f64, f64)>) -> Sketch {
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
    if let Some((cx, cy, r)) = hole {
        sk.add_point("o", cx, cy).unwrap();
        sk.add_circle("hole", "o", r).unwrap();
    }
    sk
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * (1.0 + b.abs())
}

fn assert_close(what: &str, a: f64, b: f64) {
    assert!(close(a, b, 1e-11), "{what}: got {a}, expected {b}");
}

#[test]
fn a_box_has_exact_properties() {
    let (w, h, d) = (40.0, 20.0, 10.0);
    let body = extrude("b", "s", &plate(w, h, None), Frame3::WORLD, d).unwrap();
    let m = mass_properties(&body).unwrap();
    let v = w * h * d;
    assert_close("volume", m.volume, v);
    assert_close("area", m.area, 2.0 * (w * h + w * d + h * d));
    assert!(m.centroid.distance(Point3::new(w / 2.0, h / 2.0, d / 2.0)) < 1e-12);
    assert_close("Ixx", m.inertia[0][0], v * (h * h + d * d) / 12.0);
    assert_close("Iyy", m.inertia[1][1], v * (w * w + d * d) / 12.0);
    assert_close("Izz", m.inertia[2][2], v * (w * w + h * h) / 12.0);
    for (i, j) in [(0, 1), (1, 2), (0, 2)] {
        assert!(m.inertia[i][j].abs() < 1e-9 * v * w * w, "I{i}{j}");
    }
}

#[test]
fn a_plate_with_a_centred_hole() {
    let (w, h, d, r) = (40.0, 20.0, 10.0, 3.25);
    let body = extrude(
        "b",
        "s",
        &plate(w, h, Some((w / 2.0, h / 2.0, r))),
        Frame3::WORLD,
        d,
    )
    .unwrap();
    let m = mass_properties(&body).unwrap();
    let (vb, vc) = (w * h * d, PI * r * r * d);
    assert_close("volume", m.volume, vb - vc);
    assert_close(
        "area",
        m.area,
        2.0 * (w * h - PI * r * r) + 2.0 * (w + h) * d + 2.0 * PI * r * d,
    );
    assert!(m.centroid.distance(Point3::new(w / 2.0, h / 2.0, d / 2.0)) < 1e-11);
    assert_close(
        "Ixx",
        m.inertia[0][0],
        vb * (h * h + d * d) / 12.0 - vc * (3.0 * r * r + d * d) / 12.0,
    );
    assert_close(
        "Izz",
        m.inertia[2][2],
        vb * (w * w + h * h) / 12.0 - vc * r * r / 2.0,
    );
}

#[test]
fn a_slot_has_the_area_of_its_profile_times_its_depth() {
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
    let body = extrude("slot", "s", &sk, Frame3::WORLD, -3.0).unwrap();
    let m = mass_properties(&body).unwrap();
    assert_close("volume", m.volume, (40.0 + 4.0 * PI) * 3.0);
    assert!(m.centroid.distance(Point3::new(5.0, 0.0, -1.5)) < 1e-11);
}

/// Moving a body moves its centroid and turns its inertia, and nothing else.
#[test]
fn properties_follow_rigid_motions() {
    let sk = plate(12.0, 7.0, Some((4.0, 3.0, 1.5)));
    let here = mass_properties(&extrude("b", "s", &sk, Frame3::WORLD, 8.0).unwrap()).unwrap();
    let motion = Transform3::rotation(
        Point3::new(3.0, -2.0, 1.0),
        Vec3::new(1.0, 2.0, 2.0) * (1.0 / 3.0),
        37.0,
    )
    .then(&Transform3::translation(Vec3::new(1200.0, -40000.0, 250.0)));
    let plane = Frame3::WORLD.transformed(&motion);
    let there = mass_properties(&extrude("b", "s", &sk, plane, 8.0).unwrap()).unwrap();
    assert_close("volume", there.volume, here.volume);
    assert_close("area", there.area, here.area);
    assert!(
        there.centroid.distance(motion.apply_point(here.centroid)) < 1e-9,
        "{:?} vs {:?}",
        there.centroid,
        motion.apply_point(here.centroid)
    );
    // The trace of the inertia tensor does not depend on the axes.
    let trace = |m: &MassProperties| m.inertia[0][0] + m.inertia[1][1] + m.inertia[2][2];
    assert!(close(trace(&there), trace(&here), 1e-10));
}

#[test]
fn random_plates_match_the_closed_form() {
    let mut rng = Rng::new(77);
    for _ in 0..100 {
        let (w, h) = (rng.uniform(0.5, 400.0), rng.uniform(0.5, 400.0));
        let r = rng.uniform(0.05, 0.45) * w.min(h);
        let (cx, cy) = (
            rng.uniform(r * 1.05, w - r * 1.05),
            rng.uniform(r * 1.05, h - r * 1.05),
        );
        let d = rng.uniform(0.1, 200.0)
            * if rng.uniform(0.0, 1.0) < 0.5 {
                -1.0
            } else {
                1.0
            };
        let body = extrude("f", "k", &plate(w, h, Some((cx, cy, r))), Frame3::WORLD, d).unwrap();
        let m = mass_properties(&body).unwrap();
        let area = w * h - PI * r * r;
        assert!(
            close(m.volume, area * d.abs(), 1e-11),
            "{w} x {h}, hole {r} at ({cx}, {cy}), depth {d}: {} vs {}",
            m.volume,
            area * d.abs()
        );
        let cx_expected = (w * h * w / 2.0 - PI * r * r * cx) / area;
        assert!((m.centroid.x - cx_expected).abs() < 1e-10 * w, "centroid");
    }
}

/// A cylinder of radius `r` and height `h` whose two round edges are
/// rational B-splines, four quarter arcs each, as another system might
/// write them, in place of circles.
fn cylinder_with_b_spline_edges(r: f64, h: f64) -> mogambo_topology::Body {
    use mogambo_geometry::{Curve, NurbsCurve, Surface, arc_weight};
    use mogambo_topology::{BodyBuilder, BodyKind, Sense};
    let tol = Tolerance::default();
    let mut b = BodyBuilder::new(BodyKind::Solid, tol);
    let top = b.names().generated("f", "top", &[]).unwrap();
    let bottom = b.names().generated("f", "bottom", &[]).unwrap();
    let side = b.names().generated("f", "side", &[]).unwrap();
    let seam = b.names().generated("f", "seam", &[]).unwrap();
    let w = arc_weight(PI / 2.0);
    let round = |z: f64| {
        // On the circle at 0, 90, 180, 270 degrees and at 0 again, with
        // the corners of the square round it between.
        let at = [
            (1.0, 0.0),
            (1.0, 1.0),
            (0.0, 1.0),
            (-1.0, 1.0),
            (-1.0, 0.0),
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (1.0, 0.0),
        ];
        let knots = vec![
            0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
        ];
        let curve = NurbsCurve::new(
            &tol,
            2,
            knots,
            at.iter()
                .map(|&(x, y)| Point3::new(r * x, r * y, z))
                .collect(),
            (0..9).map(|k| if k % 2 == 1 { w } else { 1.0 }).collect(),
        )
        .unwrap();
        Curve::Nurbs(std::sync::Arc::new(curve))
    };
    let (low, high) = (Point3::new(r, 0.0, 0.0), Point3::new(r, 0.0, h));
    let v_low = {
        let name = b.names().vertex(&[side, bottom]).unwrap();
        b.add_vertex(low, name)
    };
    let v_high = {
        let name = b.names().vertex(&[side, top]).unwrap();
        b.add_vertex(high, name)
    };
    let c_low = b.add_curve(round(0.0));
    let c_high = b.add_curve(round(h));
    let c_seam = b.add_curve(Curve::line(&tol, low, Vec3::Z).unwrap());
    let e_low = {
        let name = b.names().edge(bottom, side).unwrap();
        b.add_edge(c_low, [0.0, 1.0], v_low, v_low, name)
    };
    let e_high = {
        let name = b.names().edge(top, side).unwrap();
        b.add_edge(c_high, [0.0, 1.0], v_high, v_high, name)
    };
    let e_seam = b.add_edge(c_seam, [0.0, h], v_low, v_high, seam);
    let up = Frame3::new(Point3::new(0.0, 0.0, h), Vec3::Z, Vec3::X).unwrap();
    let down = Frame3::new(Point3::ORIGIN, -Vec3::Z, Vec3::X).unwrap();
    let s_top = b.add_surface(Surface::plane(&tol, up).unwrap());
    let s_bottom = b.add_surface(Surface::plane(&tol, down).unwrap());
    let s_side = b.add_surface(Surface::cylinder(&tol, Frame3::WORLD, r).unwrap());
    let f_top = b.add_face(s_top, Sense::Same, top);
    b.add_loop(f_top, &[(e_high, Sense::Same)]);
    let f_bottom = b.add_face(s_bottom, Sense::Same, bottom);
    b.add_loop(f_bottom, &[(e_low, Sense::Reversed)]);
    let f_side = b.add_face(s_side, Sense::Same, side);
    b.add_loop(
        f_side,
        &[
            (e_low, Sense::Same),
            (e_seam, Sense::Same),
            (e_high, Sense::Reversed),
            (e_seam, Sense::Reversed),
        ],
    );
    let shell = b.add_shell(&[f_top, f_bottom, f_side]);
    b.add_lump(&[shell]);
    b.finish().unwrap()
}

#[test]
fn rational_edges_on_flat_and_round_faces_are_settled() {
    // pi r^2 h and 2 pi r (r + h), whatever its edges are written as. A
    // rational edge is no polynomial, so one rule to a span does not sum
    // along it exactly; the sum is settled as a freeform face's is, and
    // whatever is left in doubt covers what the measure is out by.
    let (r, h) = (7.0, 3.0);
    let mp = mass_properties(&cylinder_with_b_spline_edges(r, h)).unwrap();
    let (volume, area) = (PI * r * r * h, 2.0 * PI * r * (r + h));
    assert!(
        (mp.volume - volume).abs() <= mp.volume_error + 1e-14 * volume,
        "volume {} vs {volume}, in doubt {}",
        mp.volume,
        mp.volume_error
    );
    assert!(
        (mp.area - area).abs() <= mp.area_error + 1e-14 * area,
        "area {} vs {area}, in doubt {}",
        mp.area,
        mp.area_error
    );
    assert!(
        (mp.volume - volume).abs() <= 1e-13 * volume,
        "{}",
        mp.volume
    );
    assert!((mp.area - area).abs() <= 1e-13 * area, "{}", mp.area);
}
