//! Revolved solids checked against closed forms.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{RevolveError, mass_properties, revolve};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;
use mogambo_topology::Body;

/// A closed polygon through `points`.
fn polygon(points: &[[f64; 2]]) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (i, p) in points.iter().enumerate() {
        sk.add_point(&format!("p{i}"), p[0], p[1]).unwrap();
    }
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        sk.add_line(&format!("l{i}"), &format!("p{i}"), &format!("p{j}"))
            .unwrap();
    }
    sk
}

/// Revolves about the sketch's Y axis.
fn turn(sk: &Sketch, degrees: f64) -> Result<Body, RevolveError> {
    revolve("r", "s", sk, Frame3::WORLD, [0.0, 0.0], [0.0, 1.0], degrees)
}

fn volume(b: &Body) -> f64 {
    mass_properties(b).unwrap().volume
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + b.abs())
}

#[test]
fn a_rectangle_on_the_axis_makes_a_cylinder() {
    let (r, h) = (3.0, 7.0);
    let body = turn(&polygon(&[[0.0, 0.0], [r, 0.0], [r, h], [0.0, h]]), 360.0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body.face_ids().len(), 3);
    assert!(close(volume(&body), PI * r * r * h), "{}", volume(&body));
    let m = mass_properties(&body).unwrap();
    assert!(close(m.area, 2.0 * PI * r * r + 2.0 * PI * r * h));
    assert!(m.centroid.distance(Point3::new(0.0, h / 2.0, 0.0)) < 1e-9);
    assert!(body.face_named("r:side(s:l1)").is_some());
}

#[test]
fn tubes_whole_and_in_part() {
    let (r1, r2, h) = (2.0, 5.0, 4.0);
    let sk = polygon(&[[r1, 0.0], [r2, 0.0], [r2, h], [r1, h]]);
    let whole = turn(&sk, 360.0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(whole.face_ids().len(), 4);
    let v = PI * (r2 * r2 - r1 * r1) * h;
    assert!(close(volume(&whole), v), "{}", volume(&whole));
    for degrees in [90.0, -90.0, 200.0, 359.0] {
        let part = turn(&sk, degrees).unwrap_or_else(|e| panic!("{degrees}: {e}"));
        assert_eq!(part.face_ids().len(), 6);
        assert!(part.face_named("r:cap.end").is_some());
        let expected = v * degrees.abs() / 360.0;
        assert!(
            close(volume(&part), expected),
            "{degrees}: {}",
            volume(&part)
        );
    }
}

#[test]
fn a_quarter_of_a_solid_cylinder() {
    let sk = polygon(&[[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]]);
    let part = turn(&sk, 90.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        close(volume(&part), PI * 9.0 * 2.0 / 4.0),
        "{}",
        volume(&part)
    );
}

#[test]
fn a_torus_from_a_circle() {
    let (big, small) = (6.0, 1.5);
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", big, 2.0).unwrap();
    sk.add_circle("c", "o", small).unwrap();
    let ring = turn(&sk, 360.0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ring.face_ids().len(), 1);
    let m = mass_properties(&ring).unwrap();
    assert!(
        close(m.volume, 2.0 * PI * PI * big * small * small),
        "{}",
        m.volume
    );
    assert!(close(m.area, 4.0 * PI * PI * big * small), "{}", m.area);
    let half = turn(&sk, 180.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(close(volume(&half), PI * PI * big * small * small));
}

#[test]
fn a_frustum() {
    let (r1, r2, h) = (5.0, 3.0, 4.0);
    let body = turn(&polygon(&[[0.0, 0.0], [r1, 0.0], [r2, h], [0.0, h]]), 360.0)
        .unwrap_or_else(|e| panic!("{e}"));
    let expected = PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
    assert!(
        close(volume(&body), expected),
        "{} vs {expected}",
        volume(&body)
    );
}

#[test]
fn a_band_of_a_sphere() {
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [
        ("a", 0.0, -3.0),
        ("b", 4.0, -3.0),
        ("c", 4.0, 3.0),
        ("d", 0.0, 3.0),
        ("o", 0.0, 0.0),
    ] {
        sk.add_point(id, x, y).unwrap();
    }
    sk.add_line("bottom", "a", "b").unwrap();
    sk.add_arc("bulge", "o", "b", "c").unwrap();
    sk.add_line("top", "c", "d").unwrap();
    sk.add_line("axis", "d", "a").unwrap();
    let body = turn(&sk, 360.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(close(volume(&body), 132.0 * PI), "{}", volume(&body));
}

#[test]
fn awkward_profiles_are_refused() {
    // Both sides of the axis.
    let across = polygon(&[[-1.0, 0.0], [3.0, 0.0], [3.0, 4.0], [-1.0, 4.0]]);
    assert!(matches!(
        turn(&across, 360.0),
        Err(RevolveError::CrossesAxis(_))
    ));
    // Bad angles.
    let sk = polygon(&[[1.0, 0.0], [3.0, 0.0], [3.0, 4.0], [1.0, 4.0]]);
    for a in [0.0, 400.0, f64::NAN] {
        assert!(matches!(turn(&sk, a), Err(RevolveError::BadAngle(_))));
    }
}

/// Random rings on random planes, about random axes, through random
/// angles: Pappus's theorem gives the volume.
#[test]
fn random_rings_obey_pappus() {
    let mut rng = Rng::new(9);
    for case in 0..100 {
        let (r1, w, h) = (
            rng.uniform(0.1, 20.0),
            rng.uniform(0.1, 20.0),
            rng.uniform(0.1, 20.0),
        );
        let y0 = rng.uniform(-10.0, 10.0);
        let sk = polygon(&[[r1, y0], [r1 + w, y0], [r1 + w, y0 + h], [r1, y0 + h]]);
        let plane = Frame3::new(
            Point3::new(
                rng.uniform(-50.0, 50.0),
                rng.uniform(-50.0, 50.0),
                rng.uniform(-50.0, 50.0),
            ),
            rng.unit_vector(),
            Vec3::new(
                rng.uniform(-1.0, 1.0),
                rng.uniform(-1.0, 1.0),
                rng.uniform(-1.0, 1.0),
            ),
        );
        let Some(plane) = plane else { continue };
        let degrees = if rng.uniform(0.0, 1.0) < 0.3 {
            360.0
        } else {
            rng.uniform(-359.0, 359.0)
        };
        if degrees.abs() < 1.0 {
            continue;
        }
        let body = revolve("r", "s", &sk, plane, [0.0, 0.0], [0.0, 1.0], degrees)
            .unwrap_or_else(|e| panic!("case {case}: {e}"));
        let centroid_r = r1 + w / 2.0;
        let expected = w * h * centroid_r * scalar_rad(degrees.abs());
        assert!(
            close(volume(&body), expected),
            "case {case}: {} vs {expected}",
            volume(&body)
        );
    }
}

fn scalar_rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// A quarter circle from the axis to the axis: a sphere's pole.
fn quarter_disc(r: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [("o", 0.0, 0.0), ("a", r, 0.0), ("b", 0.0, r)] {
        sk.add_point(id, x, y).unwrap();
    }
    sk.add_line("base", "o", "a").unwrap();
    sk.add_arc("dome", "o", "a", "b").unwrap();
    sk.add_line("axis", "b", "o").unwrap();
    sk
}

#[test]
fn cones_with_tips_and_spheres_with_poles() {
    let (r, h) = (3.0, 4.0);
    let cone = polygon(&[[0.0, 0.0], [r, 0.0], [0.0, h]]);
    for degrees in [360.0, 90.0, -270.0] {
        let body = turn(&cone, degrees).unwrap_or_else(|e| panic!("{degrees}: {e}"));
        let m = mass_properties(&body).unwrap();
        let share = degrees.abs() / 360.0;
        assert!(
            close(m.volume, PI * r * r * h / 3.0 * share),
            "{degrees}: {}",
            m.volume
        );
        if degrees == 360.0 {
            let slant = (r * r + h * h).sqrt();
            assert!(close(m.area, PI * r * r + PI * r * slant), "{}", m.area);
            assert!(body.vertex_named("r:pole(s:p2)").is_some());
        }
    }

    let rr = 2.5;
    let dome = turn(&quarter_disc(rr), 360.0).unwrap_or_else(|e| panic!("{e}"));
    let m = mass_properties(&dome).unwrap();
    assert!(
        close(m.volume, 2.0 / 3.0 * PI * rr * rr * rr),
        "{}",
        m.volume
    );
    assert!(close(m.area, 3.0 * PI * rr * rr), "{}", m.area);
    let wedge = turn(&quarter_disc(rr), 120.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        close(volume(&wedge), 2.0 / 9.0 * PI * rr * rr * rr),
        "{}",
        volume(&wedge)
    );

    // A whole sphere: a half disc against the axis, with two poles.
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [("o", 0.0, 1.0), ("s", 0.0, 1.0 - rr), ("n", 0.0, 1.0 + rr)] {
        sk.add_point(id, x, y).unwrap();
    }
    sk.add_arc("half", "o", "s", "n").unwrap();
    sk.add_line("axis", "n", "s").unwrap();
    for degrees in [360.0, 200.0, -45.0] {
        let ball = turn(&sk, degrees).unwrap_or_else(|e| panic!("{degrees}: {e}"));
        let m = mass_properties(&ball).unwrap();
        let share = degrees.abs() / 360.0;
        assert!(
            close(m.volume, 4.0 / 3.0 * PI * rr * rr * rr * share),
            "{degrees}: {}",
            m.volume
        );
        if degrees == 360.0 {
            assert!(close(m.area, 4.0 * PI * rr * rr), "{}", m.area);
            assert!(m.centroid.distance(Point3::new(0.0, 1.0, 0.0)) < 1e-9);
        }
    }
}

/// Random triangles against the axis make cones: Pappus again.
#[test]
fn random_cones_obey_pappus() {
    let mut rng = Rng::new(17);
    for case in 0..60 {
        let (r, h) = (rng.uniform(0.1, 30.0), rng.uniform(0.1, 30.0));
        let y0 = rng.uniform(-10.0, 10.0);
        let up = rng.uniform(0.0, 1.0) < 0.5;
        let tip = if up { y0 + h } else { y0 - h };
        let sk = if up {
            polygon(&[[0.0, y0], [r, y0], [0.0, tip]])
        } else {
            polygon(&[[0.0, y0], [0.0, tip], [r, y0]])
        };
        let degrees = if rng.uniform(0.0, 1.0) < 0.5 {
            360.0
        } else {
            rng.uniform(5.0, 355.0)
        };
        let body = turn(&sk, degrees).unwrap_or_else(|e| panic!("case {case}: {e}"));
        let expected = PI * r * r * h / 3.0 * degrees / 360.0;
        assert!(
            close(volume(&body), expected),
            "case {case}: {} vs {expected}",
            volume(&body)
        );
    }
}
