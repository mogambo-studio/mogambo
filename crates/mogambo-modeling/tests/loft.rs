//! Lofts, checked against closed forms, and the kernel's handling of the
//! NURBS faces they make: meshing, mass, STEP and booleans.

use mogambo_geometry::Surface;
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{
    BooleanOp, MeshOptions, boolean, extrude, loft, mass_properties, tessellate,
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
        1e-9,
    );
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
    let b = loft(
        "pyramid",
        ("bottom", &square(10.0), at(0.0)),
        ("top", &square(5.0), at(10.0)),
    )
    .unwrap();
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
    // The slice between z = 4 and 6 of the frustum: side 20 − z.
    let slice: f64 = 2.0 * (4.0f64..6.0).step_by_volume();
    close("slice", volume(&inside), slice, 1e-6);
    meshed(&inside);
}

trait Slice {
    fn step_by_volume(self) -> f64;
}

impl Slice for core::ops::Range<f64> {
    /// The integral of the square frustum's area (20 − z)² over the range,
    /// halved since the caller doubles it.
    fn step_by_volume(self) -> f64 {
        let f = |z: f64| -(20.0 - z) * (20.0 - z) * (20.0 - z) / 3.0;
        (f(self.end) - f(self.start)) / 2.0
    }
}
