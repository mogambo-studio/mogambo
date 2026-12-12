//! Lofts, checked against closed forms, and the kernel's handling of the
//! NURBS faces they make: meshing, mass, STEP and booleans.

use mogambo_geometry::Surface;
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar, scalar::PI};
use mogambo_modeling::{
    BooleanOp, MeshOptions, boolean, extrude, loft, loft_guided, loft_through, mass_properties,
    tessellate,
};
use mogambo_sketch::Sketch;
use mogambo_topology::Body;

fn square(half: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("p1", -half, -half),
        ("p2", half, -half),
        ("p3", half, half),
        ("p4", -half, half),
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

fn disc(r: f64) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    sk
}

fn at(z: f64) -> Frame3 {
    Frame3::new(Point3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap()
}

fn volume(b: &Body) -> f64 {
    mass_properties(b).unwrap().volume
}

fn close(what: &str, got: f64, want: f64, rel: f64) {
    assert!(
        (got - want).abs() <= rel * want.abs(),
        "{what}: {got} vs {want}"
    );
}

/// Valid, and meshes to a closed shell enclosing about the same volume.
fn meshed(b: &Body) {
    let o = MeshOptions::for_tolerance(b.tolerance());
    let m = tessellate(b, &o).unwrap();
    assert!(m.is_closed(), "the mesh is open");
    let mp = mass_properties(b).unwrap();
    assert!(
        (m.volume() - mp.volume).abs() <= 2.0 * o.chord * mp.area,
        "mesh {} vs {}",
        m.volume(),
        mp.volume
    );
}

#[test]
fn a_cone_frustum_from_two_circles() {
    let b = loft(
        "cone",
        ("bottom", &disc(10.0), at(0.0)),
        ("top", &disc(5.0), at(20.0)),
    )
    .unwrap();
    close(
        "volume",
        volume(&b),
        PI * 20.0 * (100.0 + 50.0 + 25.0) / 3.0,
        1e-9,
    );
    meshed(&b);
}

/// The kinds of the body's side faces, by the first letters of their names.
fn side_kinds(b: &Body) -> Vec<&'static str> {
    b.face_ids()
        .map(|f| b.face(f))
        .filter(|f| !matches!(b.surface(f.surface()), Surface::Plane(_)))
        .map(|f| match b.surface(f.surface()) {
            Surface::Cone(_) => "cone",
            Surface::Cylinder(_) => "cylinder",
            Surface::Nurbs(_) => "nurbs",
            _ => "other",
        })
        .collect()
}

#[test]
fn coaxial_circles_loft_to_cones_and_cylinders() {
    // Narrowing and widening cones, and a cylinder: one face each, exact,
    // and cut like any other, here by a slab from z = 4 to 6.
    let slab = extrude(
        "slab",
        "s",
        &square(30.0),
        Frame3::new(Point3::new(0.0, 0.0, 4.0), Vec3::Z, Vec3::X).unwrap(),
        2.0,
    )
    .unwrap();
    for (r0, r1) in [(10.0, 5.0), (5.0, 10.0), (8.0, 8.0)] {
        let b = loft(
            "c",
            ("bottom", &disc(r0), at(0.0)),
            ("top", &disc(r1), at(20.0)),
        )
        .unwrap();
        let want = if r0 == r1 { "cylinder" } else { "cone" };
        assert_eq!(side_kinds(&b), vec![want], "{r0} to {r1}");
        assert!(b.face_named("c:side(bottom:c)").is_some());
        let frustum = |h: f64, a: f64, b: f64| PI * h * (a * a + a * b + b * b) / 3.0;
        close("volume", volume(&b), frustum(20.0, r0, r1), 1e-12);
        meshed(&b);
        let r = |z: f64| r0 + (r1 - r0) * z / 20.0;
        let inside = boolean(&b, &slab, BooleanOp::Intersect).unwrap().unwrap();
        close("slice", volume(&inside), frustum(2.0, r(4.0), r(6.0)), 1e-9);
        meshed(&inside);
    }
    // Where a circle starts means nothing: a top turned a quarter is the
    // same cone.
    let turned = Frame3::new(Point3::new(0.0, 0.0, 20.0), Vec3::Z, Vec3::Y).unwrap();
    let t = loft(
        "t",
        ("bottom", &disc(10.0), at(0.0)),
        ("top", &disc(5.0), turned),
    )
    .unwrap();
    assert_eq!(side_kinds(&t), vec!["cone"]);
    // A top circle off the axis makes an oblique cone, which is ruled
    // NURBS, in two halves.
    let aside = Frame3::new(Point3::new(3.0, 0.0, 20.0), Vec3::Z, Vec3::X).unwrap();
    let o = loft(
        "o",
        ("bottom", &disc(10.0), at(0.0)),
        ("top", &disc(5.0), aside),
    )
    .unwrap();
    assert_eq!(side_kinds(&o), vec!["nurbs", "nurbs"]);
    close("oblique", volume(&o), frustum_volume(20.0, 10.0, 5.0), 1e-9);
    meshed(&o);
}

/// A frustum's volume, which shearing it along its axis does not change.
fn frustum_volume(h: f64, a: f64, b: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.0
}

#[test]
fn a_square_frustum_and_a_twist() {
    let b = loft(
        "pyramid",
        ("bottom", &square(10.0), at(0.0)),
        ("top", &square(5.0), at(10.0)),
    )
    .unwrap();
    let (a1, a2) = (400.0, 100.0);
    close(
        "volume",
        volume(&b),
        10.0 / 3.0 * (a1 + a2 + f64::sqrt(a1 * a2)),
        1e-12,
    );
    // Flat sides are planes, not NURBS.
    assert!(side_kinds(&b).is_empty());
    meshed(&b);
    // A square to a square turned a little: ruled, warped faces.
    let turned = Frame3::new(
        Point3::new(0.0, 0.0, 10.0),
        Vec3::Z,
        Vec3::new(1.0, 0.3, 0.0),
    )
    .unwrap();
    let t = loft(
        "twist",
        ("bottom", &square(10.0), at(0.0)),
        ("top", &square(10.0), turned),
    )
    .unwrap();
    meshed(&t);
}

#[test]
fn nurbs_faces_go_through_booleans() {
    // A square to the same square turned: ruled, warped NURBS faces.
    let turn = scalar::atan2(0.3, 1.0);
    let turned = Frame3::new(
        Point3::new(0.0, 0.0, 10.0),
        Vec3::Z,
        Vec3::new(1.0, 0.3, 0.0),
    )
    .unwrap();
    let b = loft(
        "twist",
        ("bottom", &square(10.0), at(0.0)),
        ("top", &square(10.0), turned),
    )
    .unwrap();
    assert_eq!(side_kinds(&b), vec!["nurbs"; 4]);
    // Each section blends the square with its turned copy, which gives a
    // square scaled by |1 − t + t·e^{iθ}|: area 400 (1 − 2t(1 − t)(1 − cos θ)).
    let c = 1.0 - scalar::cos(turn);
    let integral = |z: f64| {
        let t = z / 10.0;
        // ∫ 400 (1 − 2c (t − t²)) dz with dz = 10 dt.
        4000.0 * (t - 2.0 * c * (t * t / 2.0 - t * t * t / 3.0))
    };
    close("volume", volume(&b), integral(10.0), 1e-9);
    // A slab across the middle: plane against ruled NURBS faces.
    let cut = extrude(
        "slab",
        "s",
        &square(30.0),
        Frame3::new(Point3::new(0.0, 0.0, 4.0), Vec3::Z, Vec3::X).unwrap(),
        2.0,
    )
    .unwrap();
    let inside = boolean(&b, &cut, BooleanOp::Intersect).unwrap().unwrap();
    let outside = boolean(&b, &cut, BooleanOp::Subtract).unwrap().unwrap();
    close(
        "split",
        volume(&inside) + volume(&outside),
        volume(&b),
        1e-7,
    );
    close(
        "slice",
        volume(&inside),
        integral(6.0) - integral(4.0),
        1e-6,
    );
    meshed(&inside);
}

#[test]
fn a_barrel_through_three_circles() {
    // Radii 10, 15 and 10 at heights 0, 10 and 20. Interpolated in
    // homogeneous coordinates, every section is a circle, its radius the
    // parabola 10 + 20v(1 − v) at height 20v: the volume is
    // 20π ∫ (10 + 20v − 20v²)² dv = 3600π.
    let (a, b, c) = (disc(10.0), disc(15.0), disc(10.0));
    let barrel = loft_through(
        "barrel",
        &[("a", &a, at(0.0)), ("b", &b, at(10.0)), ("c", &c, at(20.0))],
    )
    .unwrap();
    assert_eq!(side_kinds(&barrel), vec!["nurbs", "nurbs"]);
    close("volume", volume(&barrel), 3600.0 * PI, 1e-9);
    meshed(&barrel);
    // The middle section is where the barrel is widest: a slab there cuts
    // it like any other solid.
    let slab = extrude(
        "slab",
        "s",
        &square(30.0),
        Frame3::new(Point3::new(0.0, 0.0, 9.0), Vec3::Z, Vec3::X).unwrap(),
        2.0,
    )
    .unwrap();
    let inside = boolean(&barrel, &slab, BooleanOp::Intersect)
        .unwrap()
        .unwrap();
    // ∫ π r² dz from z = 9 to 11, with v = z / 20.
    let f = |v: f64| {
        let (a, b, c) = (10.0, 20.0, -20.0);
        a * a * v
            + a * b * v * v
            + (b * b + 2.0 * a * c) * v * v * v / 3.0
            + b * c * v * v * v * v / 2.0
            + c * c * v * v * v * v * v / 5.0
    };
    close(
        "slice",
        volume(&inside),
        20.0 * PI * (f(0.55) - f(0.45)),
        1e-6,
    );
    meshed(&inside);
    // Sections must match curve for curve.
    let err = loft_through(
        "bad",
        &[
            ("a", &a, at(0.0)),
            ("s", &square(5.0), at(10.0)),
            ("c", &c, at(20.0)),
        ],
    );
    assert!(err.is_err());
}

/// A sketch of one arc, anticlockwise about `c` from `a` to `b`.
fn arc_sketch(c: (f64, f64), a: (f64, f64), b: (f64, f64)) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("c", c.0, c.1).unwrap();
    sk.add_point("a", a.0, a.1).unwrap();
    sk.add_point("b", b.0, b.1).unwrap();
    sk.add_arc("g", "c", "a", "b").unwrap();
    sk
}

/// A sketch of one line.
fn line_sketch(a: (f64, f64), b: (f64, f64)) -> Sketch {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("a", a.0, a.1).unwrap();
    sk.add_point("b", b.0, b.1).unwrap();
    sk.add_line("g", "a", "b").unwrap();
    sk
}

#[test]
fn one_guide_moves_the_sections_along_it() {
    // A 10 square at z = 0 and z = 20, its corner (−5, −5) led along an arc
    // bulging out to x = −9.14 in the plane y = −5. Moved, not turned, every
    // level section is the same square, so the volume is 10 · 10 · 20.
    let plane = Frame3::new(Point3::new(0.0, -5.0, 0.0), -Vec3::Y, Vec3::X).unwrap();
    let guide = arc_sketch((5.0, 10.0), (-5.0, 20.0), (-5.0, 0.0));
    let (a, b) = (square(5.0), square(5.0));
    let bent = loft_guided(
        "bent",
        &[("a", &a, at(0.0)), ("b", &b, at(20.0))],
        &[("guide", &guide, plane)],
    )
    .unwrap();
    assert_eq!(side_kinds(&bent), vec!["nurbs"; 4]);
    close("volume", volume(&bent), 2000.0, 1e-6);
    meshed(&bent);
}

#[test]
fn two_guides_turn_and_scale_the_sections() {
    // A square of half 5 to one of half 10, 20 up, with its corners
    // (−5, −5) and (5, 5) led along straight lines to (−10, −10) and
    // (10, 10): the guides make the frustum a ruled loft would.
    let diagonal = Frame3::new(
        Point3::ORIGIN,
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
    )
    .unwrap();
    // In the diagonal plane: x along (1, 1)/√2, y up.
    let s2 = f64::sqrt(2.0);
    let g1 = line_sketch((-5.0 * s2, 0.0), (-10.0 * s2, 20.0));
    let g2 = line_sketch((5.0 * s2, 0.0), (10.0 * s2, 20.0));
    let (a, b) = (square(5.0), square(10.0));
    let frustum = loft_guided(
        "f",
        &[("a", &a, at(0.0)), ("b", &b, at(20.0))],
        &[("g1", &g1, diagonal), ("g2", &g2, diagonal)],
    )
    .unwrap();
    let (a1, a2) = (100.0, 400.0);
    close(
        "volume",
        volume(&frustum),
        20.0 / 3.0 * (a1 + a2 + f64::sqrt(a1 * a2)),
        1e-6,
    );
    meshed(&frustum);
    // A guide that misses a profile's corner is refused.
    let off = line_sketch((-4.0 * s2, 0.0), (-10.0 * s2, 20.0));
    let err = loft_guided(
        "f",
        &[("a", &a, at(0.0)), ("b", &b, at(20.0))],
        &[("g", &off, diagonal)],
    );
    assert!(err.is_err());
}
