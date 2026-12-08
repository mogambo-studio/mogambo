//! The solver on real sketches: what it solves, what it keeps, what it
//! reports and what it refuses.

use mogambo_math::Tolerance;
use mogambo_sketch::{Constraint, FailureKind, Sketch, SolveReport};
use mogambo_testkit::Rng;

fn s(x: &str) -> String {
    x.to_owned()
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

/// A rough quadrilateral, to be constrained into a rectangle.
fn quad(sk: &mut Sketch, jitter: [f64; 8]) {
    let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
    for (i, (x, y)) in corners.iter().enumerate() {
        sk.add_point(
            &format!("p{}", i + 1),
            x + jitter[2 * i],
            y + jitter[2 * i + 1],
        )
        .unwrap();
    }
    for (name, a, b) in [
        ("bottom", "p1", "p2"),
        ("right", "p2", "p3"),
        ("top", "p3", "p4"),
        ("left", "p4", "p1"),
    ] {
        sk.add_line(name, a, b).unwrap();
    }
}

fn rectangle(width: f64, height: Option<f64>, jitter: [f64; 8]) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    quad(&mut sk, jitter);
    let c = |sk: &mut Sketch, id: &str, c: Constraint| sk.constrain(id, c).unwrap();
    c(
        &mut sk,
        "fix",
        Constraint::Fixed {
            point: s("p1"),
            at: [0.0, 0.0],
        },
    );
    c(&mut sk, "h1", Constraint::Horizontal { line: s("bottom") });
    c(&mut sk, "h2", Constraint::Horizontal { line: s("top") });
    c(&mut sk, "v1", Constraint::Vertical { line: s("left") });
    c(&mut sk, "v2", Constraint::Vertical { line: s("right") });
    c(
        &mut sk,
        "width",
        Constraint::Distance {
            a: s("p1"),
            b: s("p2"),
            value: width,
        },
    );
    if let Some(h) = height {
        c(
            &mut sk,
            "height",
            Constraint::Distance {
                a: s("p2"),
                b: s("p3"),
                value: h,
            },
        );
    }
    sk
}

fn free(report: &SolveReport, id: &str) -> usize {
    report.entities.iter().find(|e| e.id == id).unwrap().free
}

#[test]
fn a_rectangle_is_fully_defined() {
    let mut sk = rectangle(
        40.0,
        Some(20.0),
        [0.3, -0.2, 0.5, 0.4, -0.1, 0.2, 0.3, -0.4],
    );
    let report = sk.solve().unwrap();
    assert!(report.is_fully_defined(), "{report:#?}");
    assert!(report.redundant.is_empty());
    assert!(close(sk.point("p2").unwrap(), [40.0, 0.0]));
    assert!(close(sk.point("p3").unwrap(), [40.0, 20.0]));
    assert!(close(sk.point("p4").unwrap(), [0.0, 20.0]));
}

#[test]
fn missing_dimensions_leave_named_freedom() {
    let mut sk = rectangle(40.0, None, [0.0; 8]);
    let report = sk.solve().unwrap();
    assert_eq!(report.degrees_of_freedom, 1);
    assert_eq!(free(&report, "p1"), 0);
    assert_eq!(free(&report, "p2"), 0);
    assert_eq!(free(&report, "bottom"), 0);
    assert_eq!(free(&report, "p3"), 1);
    assert_eq!(free(&report, "top"), 1);
    // Free geometry stays where it was drawn.
    assert!((sk.point("p3").unwrap()[1] - 5.0).abs() < 1e-9);
}

#[test]
fn redundant_constraints_are_reported_and_tolerated() {
    let mut sk = rectangle(40.0, Some(20.0), [0.0; 8]);
    sk.constrain(
        "par",
        Constraint::Parallel {
            a: s("top"),
            b: s("bottom"),
        },
    )
    .unwrap();
    let report = sk.solve().unwrap();
    assert!(report.is_fully_defined());
    assert!(!report.redundant.is_empty(), "{report:#?}");
}

#[test]
fn conflicting_constraints_are_named_and_change_nothing() {
    let mut sk = rectangle(40.0, Some(20.0), [0.0; 8]);
    sk.solve().unwrap();
    let before = sk.point("p3").unwrap();
    sk.constrain(
        "diag",
        Constraint::Distance {
            a: s("p1"),
            b: s("p3"),
            value: 1.0,
        },
    )
    .unwrap();
    let failure = sk.solve().unwrap_err();
    assert_eq!(failure.kind, FailureKind::Conflict, "{failure}");
    assert!(failure.constraints.contains(&s("diag")), "{failure}");
    assert_eq!(sk.point("p3").unwrap(), before);
}

fn triangle(base: f64, left: f64, right: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("a", 0.0, 0.0).unwrap();
    sk.add_point("b", base, 0.0).unwrap();
    sk.add_point("c", base / 2.0, 0.8 * left).unwrap();
    sk.add_line("ab", "a", "b").unwrap();
    sk.add_line("bc", "b", "c").unwrap();
    sk.add_line("ca", "c", "a").unwrap();
    sk.constrain(
        "fix",
        Constraint::Fixed {
            point: s("a"),
            at: [0.0, 0.0],
        },
    )
    .unwrap();
    sk.constrain("flat", Constraint::Horizontal { line: s("ab") })
        .unwrap();
    sk.constrain(
        "base",
        Constraint::Distance {
            a: s("a"),
            b: s("b"),
            value: base,
        },
    )
    .unwrap();
    sk.constrain(
        "left",
        Constraint::Distance {
            a: s("a"),
            b: s("c"),
            value: left,
        },
    )
    .unwrap();
    sk.constrain(
        "right",
        Constraint::Distance {
            a: s("b"),
            b: s("c"),
            value: right,
        },
    )
    .unwrap();
    sk
}

/// The apex of a triangle has two solutions, above and below the base. A
/// large change to a dimension must not flip it.
#[test]
fn large_dimension_changes_keep_the_shape_on_its_branch() {
    let mut sk = triangle(10.0, 20.0, 20.0);
    sk.solve().unwrap();
    assert!(sk.point("c").unwrap()[1] > 0.0);
    sk.set_dimension("base", 38.0).unwrap();
    let report = sk.solve().unwrap();
    assert!(report.steps > 1, "{report:#?}");
    let [x, y] = sk.point("c").unwrap();
    assert!(y > 0.0, "the apex flipped to {y}");
    assert!((x - 19.0).abs() < 1e-9);
}

#[test]
fn impossible_dimensions_fail_without_changing_the_sketch() {
    let mut sk = triangle(10.0, 6.0, 6.0);
    sk.solve().unwrap();
    let before = sk.point("c").unwrap();
    sk.set_dimension("left", 2.0).unwrap();
    sk.set_dimension("right", 2.0).unwrap();
    let failure = sk.solve().unwrap_err();
    assert_eq!(failure.kind, FailureKind::Unreachable, "{failure}");
    assert_eq!(sk.point("c").unwrap(), before);
}

/// A circle tangent to a line can sit on either side. It stays on the side
/// it was drawn on.
#[test]
fn tangency_keeps_the_side_it_was_drawn_on() {
    for side in [1.0, -1.0] {
        let mut sk = Sketch::new(Tolerance::default());
        sk.add_point("a", -10.0, 0.0).unwrap();
        sk.add_point("b", 10.0, 0.0).unwrap();
        sk.add_point("o", 1.0, 4.0 * side).unwrap();
        sk.add_line("ground", "a", "b").unwrap();
        sk.add_circle("wheel", "o", 3.0).unwrap();
        sk.constrain(
            "fa",
            Constraint::Fixed {
                point: s("a"),
                at: [-10.0, 0.0],
            },
        )
        .unwrap();
        sk.constrain(
            "fb",
            Constraint::Fixed {
                point: s("b"),
                at: [10.0, 0.0],
            },
        )
        .unwrap();
        sk.constrain(
            "t",
            Constraint::Tangent {
                line: s("ground"),
                curve: s("wheel"),
            },
        )
        .unwrap();
        sk.constrain(
            "r",
            Constraint::Radius {
                curve: s("wheel"),
                value: 5.0,
            },
        )
        .unwrap();
        sk.solve().unwrap();
        let [_, y] = sk.point("o").unwrap();
        assert!((y - 5.0 * side).abs() < 1e-9, "side {side}: centre at {y}");
    }
}

#[test]
fn arcs_keep_equal_radii_and_follow_constraints() {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_point("s", 5.0, 0.0).unwrap();
    sk.add_point("e", 0.5, 4.0).unwrap();
    sk.add_point("q", 0.0, -3.0).unwrap();
    sk.add_point("w", 0.0, 3.0).unwrap();
    sk.add_arc("arc", "o", "s", "e").unwrap();
    sk.add_line("axis", "q", "w").unwrap();
    for (id, p, at) in [
        ("fo", "o", [0.0, 0.0]),
        ("fs", "s", [5.0, 0.0]),
        ("fq", "q", [0.0, -3.0]),
        ("fw", "w", [0.0, 3.0]),
    ] {
        sk.constrain(id, Constraint::Fixed { point: s(p), at })
            .unwrap();
    }
    sk.constrain(
        "on",
        Constraint::PointOnLine {
            point: s("e"),
            line: s("axis"),
        },
    )
    .unwrap();
    let report = sk.solve().unwrap();
    assert!(report.is_fully_defined(), "{report:#?}");
    assert!(close(sk.point("e").unwrap(), [0.0, 5.0]));
    assert!((sk.radius("arc").unwrap() - 5.0).abs() < 1e-12);
}

#[test]
fn angles_symmetry_and_midpoints() {
    let mut sk = Sketch::new(Tolerance::default());
    for (id, x, y) in [
        ("o", 0.0, 0.0),
        ("x", 10.0, 0.0),
        ("t", 8.0, 6.0),
        ("m", 1.0, 1.0),
        ("u", 3.0, 2.0),
        ("v", 2.0, -3.0),
    ] {
        sk.add_point(id, x, y).unwrap();
    }
    sk.add_line("base", "o", "x").unwrap();
    sk.add_line("arm", "o", "t").unwrap();
    sk.constrain(
        "fo",
        Constraint::Fixed {
            point: s("o"),
            at: [0.0, 0.0],
        },
    )
    .unwrap();
    sk.constrain(
        "fx",
        Constraint::Fixed {
            point: s("x"),
            at: [10.0, 0.0],
        },
    )
    .unwrap();
    sk.constrain(
        "ang",
        Constraint::Angle {
            a: s("base"),
            b: s("arm"),
            degrees: 30.0,
        },
    )
    .unwrap();
    sk.constrain(
        "len",
        Constraint::Distance {
            a: s("o"),
            b: s("t"),
            value: 10.0,
        },
    )
    .unwrap();
    sk.constrain(
        "mid",
        Constraint::Midpoint {
            point: s("m"),
            line: s("arm"),
        },
    )
    .unwrap();
    sk.constrain(
        "sym",
        Constraint::Symmetric {
            a: s("u"),
            b: s("v"),
            about: s("base"),
        },
    )
    .unwrap();
    sk.constrain(
        "ux",
        Constraint::Fixed {
            point: s("u"),
            at: [3.0, 2.0],
        },
    )
    .unwrap();
    let report = sk.solve().unwrap();
    assert!(report.is_fully_defined(), "{report:#?}");
    let half = 3f64.sqrt() / 2.0;
    assert!(close(sk.point("t").unwrap(), [10.0 * half, 5.0]));
    assert!(close(sk.point("m").unwrap(), [5.0 * half, 2.5]));
    assert!(close(sk.point("v").unwrap(), [3.0, -2.0]));
}

/// Building the same sketch in a different order gives the same bits.
#[test]
fn results_do_not_depend_on_construction_order() {
    let jitter = [0.3, -0.2, 0.5, 0.4, -0.1, 0.2, 0.3, -0.4];
    let mut forward = rectangle(33.3, Some(12.7), jitter);
    let mut backward = Sketch::new(Tolerance::default());
    quad(&mut backward, jitter);
    let mut constraints: Vec<_> = forward
        .constraints()
        .map(|(id, c)| (id.to_owned(), c.clone()))
        .collect();
    constraints.reverse();
    for (id, c) in constraints {
        backward.constrain(&id, c).unwrap();
    }
    forward.solve().unwrap();
    backward.solve().unwrap();
    for p in ["p1", "p2", "p3", "p4"] {
        let (a, b) = (forward.point(p).unwrap(), backward.point(p).unwrap());
        assert_eq!(a[0].to_bits(), b[0].to_bits());
        assert_eq!(a[1].to_bits(), b[1].to_bits());
    }
}

#[test]
fn random_rectangles_solve_exactly() {
    let mut rng = Rng::new(21);
    for _ in 0..300 {
        let (w, h) = (rng.uniform(0.01, 500.0), rng.uniform(0.01, 500.0));
        let jitter = std::array::from_fn(|_| rng.uniform(-0.2, 0.2) * w.min(h).min(5.0));
        let mut sk = rectangle(w, Some(h), jitter);
        sk.solve().unwrap_or_else(|f| panic!("{w} x {h}: {f}"));
        assert!(
            close(sk.point("p3").unwrap(), [w, h]),
            "{w} x {h}: {:?}",
            sk.point("p3")
        );
    }
}

/// A long chain decomposes into many small blocks and stays fast.
#[test]
fn a_long_chain_solves_block_by_block() {
    let mut sk = Sketch::new(Tolerance::default());
    let n = 200;
    for i in 0..=n {
        sk.add_point(&format!("p{i:03}"), i as f64 * 1.1, (i % 3) as f64 * 0.1)
            .unwrap();
    }
    sk.constrain(
        "fix",
        Constraint::Fixed {
            point: s("p000"),
            at: [0.0, 0.0],
        },
    )
    .unwrap();
    for i in 0..n {
        let (a, b, l) = (
            format!("p{i:03}"),
            format!("p{:03}", i + 1),
            format!("l{i:03}"),
        );
        sk.add_line(&l, &a, &b).unwrap();
        sk.constrain(
            &format!("h{i:03}"),
            Constraint::Horizontal { line: l.clone() },
        )
        .unwrap();
        sk.constrain(
            &format!("d{i:03}"),
            Constraint::Distance { a, b, value: 1.0 },
        )
        .unwrap();
    }
    let started = std::time::Instant::now();
    let report = sk.solve().unwrap();
    assert!(report.is_fully_defined());
    assert!(close(sk.point("p200").unwrap(), [200.0, 0.0]));
    assert!(started.elapsed().as_secs_f64() < 30.0);
}

#[test]
fn edits_are_validated() {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("a", 0.0, 0.0).unwrap();
    assert!(sk.add_point("a", 1.0, 1.0).is_err());
    assert!(sk.add_line("l", "a", "missing").is_err());
    assert!(sk.add_line("l", "a", "a").is_err());
    assert!(sk.add_circle("c", "a", 0.0).is_err());
    assert!(
        sk.constrain("h", Constraint::Horizontal { line: s("a") })
            .is_err()
    );
    assert!(sk.add_point("bad id", 0.0, 0.0).is_err());
    assert!(sk.add_point("far", 1e9, 0.0).is_err());
    sk.add_point("b", 1.0, 0.0).unwrap();
    assert!(
        sk.constrain(
            "d",
            Constraint::Distance {
                a: s("a"),
                b: s("b"),
                value: -1.0
            }
        )
        .is_err()
    );
}

/// Separate profiles are diagnosed apart, and each keeps its own report:
/// a fixed, dimensioned hole is fully defined, a loose one has three
/// degrees of freedom, and a repeated dimension on a third is redundant.
#[test]
fn separate_profiles_are_diagnosed_apart() {
    let c = |sk: &mut Sketch, id: &str, k: Constraint| sk.constrain(id, k).unwrap();
    let mut sk = Sketch::new(Tolerance::default());
    for (i, x) in [(0, 0.0), (1, 10.0), (2, 20.0)] {
        sk.add_point(&format!("o{i}"), x, 0.0).unwrap();
        sk.add_circle(&format!("c{i}"), &format!("o{i}"), 1.0)
            .unwrap();
    }
    for i in [0, 2] {
        c(
            &mut sk,
            &format!("f{i}"),
            Constraint::Fixed {
                point: format!("o{i}"),
                at: [f64::from(i) * 10.0, 0.0],
            },
        );
        c(
            &mut sk,
            &format!("r{i}"),
            Constraint::Radius {
                curve: format!("c{i}"),
                value: 2.0,
            },
        );
    }
    c(
        &mut sk,
        "again",
        Constraint::Diameter {
            curve: s("c2"),
            value: 4.0,
        },
    );
    let report = sk.solve().unwrap();
    assert_eq!(report.degrees_of_freedom, 3, "{report:#?}");
    assert_eq!(free(&report, "c0"), 0);
    assert_eq!(free(&report, "c1"), 3);
    assert_eq!(free(&report, "o1"), 2);
    assert_eq!(free(&report, "c2"), 0);
    assert!(
        report
            .redundant
            .iter()
            .any(|r| r.contains("again") || r.contains("r2")),
        "{report:#?}"
    );
    assert!(
        !report
            .redundant
            .iter()
            .any(|r| r.contains("r0") || r.contains("f0")),
        "{report:#?}"
    );
}
