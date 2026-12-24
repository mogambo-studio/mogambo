//! Booleans on curved surfaces: oblique cuts through cylinders, which leave
//! ellipses, and cones, spheres and tori cut by planes and by each other,
//! checked against closed forms.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar, scalar::PI};
use mogambo_modeling::{
    BooleanError, BooleanOp, MeshOptions, boolean, extrude, mass_properties, revolve, tessellate,
};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;
use mogambo_topology::Body;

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

/// Everything on the positive side of the plane through `origin` with
/// normal `normal`, within a large box.
fn half_space(id: &str, origin: Point3, normal: Vec3) -> Body {
    let x = if normal.x.abs() < 0.6 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let frame = Frame3::new(origin, normal, x).unwrap();
    cuboid_in(id, frame, [-1000.0, -1000.0, 0.0], [1000.0, 1000.0, 1000.0])
}

/// A cylinder of radius `r` about the Z axis of `frame`, from `z0` to `z1`.
fn rod_in(id: &str, frame: Frame3, r: f64, z0: f64, z1: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    let base = Frame3::new(frame.to_world(0.0, 0.0, z0), frame.z(), frame.x()).unwrap();
    extrude(id, "s", &sk, base, z1 - z0).unwrap()
}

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

/// Revolves a sketch drawn in the XY plane of `frame` about that frame's Y
/// axis, a whole turn.
fn turn_in(id: &str, sk: &Sketch, frame: Frame3) -> Body {
    revolve(id, "s", sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap_or_else(|e| panic!("{e}"))
}

/// A ball of radius `r` centred at `c`, with its poles on a line parallel
/// to Y.
fn ball(id: &str, c: Point3, r: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -r), ("n", 0.0, r)] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_arc("half", "o", "s", "n").unwrap();
    sk.add_line("axis", "n", "s").unwrap();
    turn_in(id, &sk, Frame3::new(c, Vec3::Z, Vec3::X).unwrap())
}

fn volume(b: &Option<Body>) -> f64 {
    b.as_ref()
        .map_or(0.0, |b| mass_properties(b).unwrap().volume)
}

/// The boolean, which must succeed, with its result checked against its
/// mesh: the mesh must be closed and enclose the same volume, to within
/// the chord tolerance over the surface.
fn run(a: &Body, b: &Body, op: BooleanOp) -> Option<Body> {
    let out = boolean(a, b, op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
    if let Some(body) = &out {
        let options = MeshOptions::for_tolerance(body.tolerance());
        let mesh = tessellate(body, &options).unwrap_or_else(|e| panic!("{op:?} mesh: {e}"));
        assert!(mesh.is_closed(), "{op:?}: the mesh is open");
        let m = mass_properties(body).unwrap();
        assert!(
            (mesh.volume() - m.volume).abs() <= 2.0 * options.chord * m.area,
            "{op:?}: mesh {} vs {}",
            mesh.volume(),
            m.volume
        );
    }
    out
}

fn assert_close(what: &str, got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-8 * (1.0 + want.abs()),
        "{what}: {got} vs {want}"
    );
}

/// A cylinder cut by a plane through its axis at an angle: the cut face is
/// bounded by an ellipse, and the tilt does not change the volume below.
#[test]
fn an_oblique_cut_through_a_rod() {
    let (r, h, mid) = (3.0, 10.0, 5.0);
    let rod = rod_in("rod", Frame3::WORLD, r, 0.0, h);
    for degrees in [10.0, 30.0, 45.0, 55.0] {
        let a = degrees * PI / 180.0;
        let (s, c) = (mogambo_math::scalar::sin(a), mogambo_math::scalar::cos(a));
        let cut = half_space("cut", Point3::new(0.0, 0.0, mid), Vec3::new(-s, 0.0, c));
        let below = run(&rod, &cut, BooleanOp::Subtract);
        assert_close(
            &format!("below at {degrees}°"),
            volume(&below),
            PI * r * r * mid,
        );
        let above = run(&rod, &cut, BooleanOp::Intersect);
        assert_close(
            &format!("above at {degrees}°"),
            volume(&above),
            PI * r * r * (h - mid),
        );
        let below = below.unwrap();
        // Side, bottom and the slanted cut.
        assert_eq!(below.face_ids().len(), 3, "{degrees}°");
        let m = mass_properties(&below).unwrap();
        // The cut face is an ellipse with radii r / cos and r.
        let side = 2.0 * PI * r * mid;
        let want = side + PI * r * r + PI * r * r / c;
        assert_close(&format!("area at {degrees}°"), m.area, want);
    }
}

/// A hole drilled at an angle through a plate meets both faces of the
/// plate in ellipses.
#[test]
fn a_slanted_hole_through_a_plate() {
    let (t, r) = (5.0, 2.0);
    let plate = cuboid_in("plate", Frame3::WORLD, [-20.0, -20.0, 0.0], [20.0, 20.0, t]);
    for degrees in [15.0, 35.0, 50.0] {
        let a = degrees * PI / 180.0;
        let axis = Vec3::new(
            mogambo_math::scalar::sin(a),
            0.0,
            mogambo_math::scalar::cos(a),
        );
        let frame = Frame3::new(Point3::new(0.0, 0.0, t / 2.0), axis, Vec3::Y).unwrap();
        let drill = rod_in("drill", frame, r, -15.0, 15.0);
        let s = run(&plate, &drill, BooleanOp::Subtract);
        let want = 40.0 * 40.0 * t - PI * r * r * t / mogambo_math::scalar::cos(a);
        assert_close(&format!("{degrees}°"), volume(&s), want);
        assert_eq!(s.unwrap().face_ids().len(), 7);
    }
}

/// A sphere cut by planes across its axis and at angles to it leaves a
/// cap of the volume the closed form gives.
#[test]
fn caps_cut_from_a_ball() {
    let r = 4.0;
    let c = Point3::new(1.0, 2.0, 3.0);
    let b = ball("ball", c, r);
    let cap = |h: f64| PI * h * h * (3.0 * r - h) / 3.0;
    let whole = 4.0 / 3.0 * PI * r * r * r;
    for (normal, d) in [
        (Vec3::Y, 1.5),
        (Vec3::Y, -2.5),
        (Vec3::new(1.0, 2.0, -0.5), 0.7),
        (Vec3::Z, 0.0),
        (Vec3::X, 3.2),
    ] {
        let n = normal.normalized().unwrap();
        let cut = half_space("cut", c + n * d, n);
        let kept = run(&b, &cut, BooleanOp::Subtract);
        assert_close(
            &format!("{normal:?} {d}"),
            volume(&kept),
            whole - cap(r - d),
        );
        let removed = run(&b, &cut, BooleanOp::Intersect);
        assert_close(&format!("{normal:?} {d} cap"), volume(&removed), cap(r - d));
    }
}

/// A cone cut across its axis leaves a frustum.
#[test]
fn a_frustum_from_a_cone() {
    let (r, h) = (3.0, 6.0);
    let cone = turn_in(
        "cone",
        &polygon(&[[0.0, 0.0], [r, 0.0], [0.0, h]]),
        Frame3::WORLD,
    );
    for cut_at in [1.0, 3.0, 5.5] {
        let cut = half_space("cut", Point3::new(0.0, cut_at, 0.0), Vec3::Y);
        let top = r * (1.0 - cut_at / h);
        let frustum = PI / 3.0 * (r * r * h - top * top * (h - cut_at));
        let kept = run(&cone, &cut, BooleanOp::Subtract);
        assert_close(&format!("frustum at {cut_at}"), volume(&kept), frustum);
        let tip = run(&cone, &cut, BooleanOp::Intersect);
        assert_close(
            &format!("tip at {cut_at}"),
            volume(&tip),
            PI / 3.0 * r * r * h - frustum,
        );
    }
    // A plane through the axis halves it.
    let cut = half_space("cut", Point3::new(0.0, 0.0, 0.0), Vec3::X);
    let half = run(&cone, &cut, BooleanOp::Subtract);
    assert_close("half", volume(&half), PI * r * r * h / 6.0);
}

/// A rod with a conical point joined on: the cone and cylinder share an
/// axis and meet in a circle.
#[test]
fn a_cone_joined_to_a_rod() {
    let rod = turn_in(
        "rod",
        &polygon(&[[0.0, 0.0], [2.0, 0.0], [2.0, 11.0], [0.0, 11.0]]),
        Frame3::WORLD,
    );
    let cone = turn_in(
        "tip",
        &polygon(&[[0.0, 8.0], [4.0, 8.0], [0.0, 12.0]]),
        Frame3::WORLD,
    );
    // The cone's radius is 12 − y; it meets the rod at y = 10.
    let overlap = 8.0 * PI + 7.0 * PI / 3.0;
    let (vr, vc) = (PI * 4.0 * 11.0, PI * 16.0 * 4.0 / 3.0);
    let u = run(&rod, &cone, BooleanOp::Union);
    assert_close("union", volume(&u), vr + vc - overlap);
    let i = run(&rod, &cone, BooleanOp::Intersect);
    assert_close("intersect", volume(&i), overlap);
    let s = run(&rod, &cone, BooleanOp::Subtract);
    assert_close("subtract", volume(&s), vr - overlap);
}

/// A torus halved by a plane across its axis and by one through it.
#[test]
fn a_torus_halved() {
    let (big, small) = (5.0, 1.5);
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", big, 0.0).unwrap();
    sk.add_circle("c", "o", small).unwrap();
    let ring = turn_in("ring", &sk, Frame3::WORLD);
    let whole = 2.0 * PI * PI * big * small * small;
    for normal in [Vec3::Y, Vec3::X, Vec3::Z] {
        let cut = half_space("cut", Point3::new(0.0, 0.0, 0.0), normal);
        let half = run(&ring, &cut, BooleanOp::Subtract);
        assert_close(&format!("{normal:?}"), volume(&half), whole / 2.0);
    }
    // Across the axis but off the middle: the plane meets the tube in two
    // circles. The slab of the tube below height y has the area of a
    // circular segment, swept round the axis by Pappus.
    let y = 0.6;
    let cut = half_space("cut", Point3::new(0.0, y, 0.0), Vec3::Y);
    let theta = 2.0 * mogambo_math::scalar::acos(y / small);
    let segment = small * small / 2.0 * (theta - mogambo_math::scalar::sin(theta));
    let above = run(&ring, &cut, BooleanOp::Intersect);
    assert_close("above", volume(&above), 2.0 * PI * big * segment);
}

/// Two overlapping balls: the lens they share has a closed form.
#[test]
fn two_balls() {
    let r = 3.0;
    for d in [4.0, 1.0, 2.5] {
        let a = ball("a", Point3::new(0.0, 0.0, 0.0), r);
        let b = ball("b", Point3::new(d, 0.0, 0.0), r);
        let lens = PI * (4.0 * r + d) * (2.0 * r - d) * (2.0 * r - d) / 12.0;
        let whole = 4.0 / 3.0 * PI * r * r * r;
        assert_close(
            &format!("lens {d}"),
            volume(&run(&a, &b, BooleanOp::Intersect)),
            lens,
        );
        assert_close(
            &format!("union {d}"),
            volume(&run(&a, &b, BooleanOp::Union)),
            2.0 * whole - lens,
        );
        assert_close(
            &format!("bite {d}"),
            volume(&run(&a, &b, BooleanOp::Subtract)),
            whole - lens,
        );
    }
}

/// Random oblique cuts of random rods: the volume below a plane through
/// the axis at height `m` is `π r² m`, whatever the tilt, while the plane
/// stays within the rod's ends.
#[test]
fn random_oblique_cuts_obey_the_closed_form() {
    let mut rng = Rng::new(29);
    for case in 0..40 {
        let r = rng.uniform(0.5, 8.0);
        let h = rng.uniform(4.0, 30.0) * r;
        let tilt = rng.uniform(0.02, 1.2);
        let reach = r * mogambo_math::scalar::sin(tilt) / mogambo_math::scalar::cos(tilt);
        if 2.0 * reach >= h * 0.9 {
            continue;
        }
        let mid = rng.uniform(reach + 0.05 * h, h - reach - 0.05 * h);
        let spin = rng.uniform(0.0, 2.0 * PI);
        let (st, ct) = (
            mogambo_math::scalar::sin(tilt),
            mogambo_math::scalar::cos(tilt),
        );
        let (ss, cs) = (
            mogambo_math::scalar::sin(spin),
            mogambo_math::scalar::cos(spin),
        );
        let n = Vec3::new(st * cs, st * ss, ct);
        let rod = rod_in("rod", Frame3::WORLD, r, 0.0, h);
        let cut = half_space("cut", Point3::new(0.0, 0.0, mid), n);
        let below = run(&rod, &cut, BooleanOp::Subtract);
        assert_close(&format!("case {case}"), volume(&below), PI * r * r * mid);
    }
}

/// A unit vector in a random direction.
fn direction(rng: &mut Rng) -> Vec3 {
    loop {
        let v = Vec3::new(
            rng.uniform(-1.0, 1.0),
            rng.uniform(-1.0, 1.0),
            rng.uniform(-1.0, 1.0),
        );
        if v.norm() > 0.2 && v.norm() <= 1.0 {
            return v.normalized().unwrap();
        }
    }
}

/// Random balls cut by random planes: what is kept and what is removed
/// are a ball less a cap, and the cap.
#[test]
fn random_plane_cuts_of_balls() {
    let mut rng = Rng::new(41);
    for case in 0..40 {
        let r = rng.uniform(0.5, 20.0);
        let c = Point3::new(
            rng.uniform(-30.0, 30.0),
            rng.uniform(-30.0, 30.0),
            rng.uniform(-30.0, 30.0),
        );
        let n = direction(&mut rng);
        let d = rng.uniform(-0.95, 0.95) * r;
        let b = ball("ball", c, r);
        let cut = half_space("cut", c + n * d, n);
        let h = r - d;
        let cap = PI * h * h * (3.0 * r - h) / 3.0;
        let whole = 4.0 / 3.0 * PI * r * r * r;
        assert_close(
            &format!("case {case} kept"),
            volume(&run(&b, &cut, BooleanOp::Subtract)),
            whole - cap,
        );
        assert_close(
            &format!("case {case} cap"),
            volume(&run(&b, &cut, BooleanOp::Intersect)),
            cap,
        );
    }
}

/// Random cones, placed anywhere, cut across their axis.
#[test]
fn random_frustums() {
    let mut rng = Rng::new(43);
    for case in 0..40 {
        let (r, h) = (rng.uniform(0.5, 15.0), rng.uniform(0.5, 25.0));
        let origin = Point3::new(
            rng.uniform(-20.0, 20.0),
            rng.uniform(-20.0, 20.0),
            rng.uniform(-20.0, 20.0),
        );
        let z = direction(&mut rng);
        let x = z.cross(direction(&mut rng));
        let Some(frame) = Frame3::new(origin, z, x) else {
            continue;
        };
        let cone = turn_in("cone", &polygon(&[[0.0, 0.0], [r, 0.0], [0.0, h]]), frame);
        // The cone's axis is the sketch's Y axis.
        let axis = frame.y();
        let at = rng.uniform(0.05, 0.95) * h;
        let cut = half_space("cut", origin + axis * at, axis);
        let top = r * (1.0 - at / h);
        let frustum = PI / 3.0 * (r * r * h - top * top * (h - at));
        assert_close(
            &format!("case {case}"),
            volume(&run(&cone, &cut, BooleanOp::Subtract)),
            frustum,
        );
    }
}

/// A countersunk hole: a plate less one revolved tool, a cylinder that
/// widens into a 90° cone at the top face.
#[test]
fn a_countersunk_hole() {
    let (t, r, big) = (6.0, 2.0, 4.5);
    // The plate's thickness runs along Y, the tool's axis.
    let frame = Frame3::new(Point3::new(0.0, 0.0, 0.0), Vec3::Y, Vec3::Z).unwrap();
    let plate = cuboid_in("plate", frame, [-20.0, -20.0, 0.0], [20.0, 20.0, t]);
    let neck = t - (big - r);
    let tool = turn_in(
        "sink",
        &polygon(&[
            [0.0, -1.0],
            [r, -1.0],
            [r, neck],
            [big + 1.0, t + 1.0],
            [0.0, t + 1.0],
        ]),
        Frame3::WORLD,
    );
    let s = run(&plate, &tool, BooleanOp::Subtract).unwrap();
    let h = big - r;
    let removed = PI * r * r * neck + PI * h / 3.0 * (r * r + r * big + big * big);
    assert_close(
        "volume",
        volume(&Some(s.clone())),
        40.0 * 40.0 * t - removed,
    );
    // Six faces of the plate, the bore and the cone.
    assert_eq!(s.face_ids().len(), 8);
}

/// Coaxial cones and balls of random sizes obey
/// `vol(A ∪ B) + vol(A ∩ B) = vol(A) + vol(B)`.
#[test]
fn random_coaxial_solids_obey_the_volume_laws() {
    let mut rng = Rng::new(47);
    for case in 0..30 {
        let (r, h) = (rng.uniform(1.0, 10.0), rng.uniform(1.0, 10.0));
        let y0 = rng.uniform(-5.0, 5.0);
        let cone = turn_in(
            "cone",
            &polygon(&[[0.0, y0], [r, y0], [0.0, y0 + h]]),
            Frame3::WORLD,
        );
        let rb = rng.uniform(0.5, 8.0);
        let c = Point3::new(0.0, rng.uniform(y0 - rb, y0 + h + rb), 0.0);
        let b = ball("ball", c, rb);
        let (va, vb) = (PI * r * r * h / 3.0, 4.0 / 3.0 * PI * rb * rb * rb);
        let u = volume(&run(&cone, &b, BooleanOp::Union));
        let i = volume(&run(&cone, &b, BooleanOp::Intersect));
        assert_close(&format!("case {case} laws"), u + i, va + vb);
        // A ball wholly inside the cone would leave a hollow, which is
        // refused until bodies with voids exist.
        match boolean(&cone, &b, BooleanOp::Subtract) {
            Err(BooleanError::Voids) => {}
            s => {
                let s = volume(&s.unwrap_or_else(|e| panic!("case {case}: {e}")));
                assert_close(&format!("case {case} split"), s + i, va);
            }
        }
    }
}

/// The volume common to a rod of radius `big` about the Z axis and one of
/// radius `small` about a line parallel to X, offset by `e` along Y, both
/// long enough to pass through each other: the integral over the small
/// rod's section of the big rod's chord, computed with the substitution
/// `y = e + small·sin θ` that makes the integrand smooth.
fn crossing_volume(big: f64, small: f64, e: f64) -> f64 {
    let n = 20_000;
    let f = |th: f64| {
        let (s, c) = scalar::sin_cos(th);
        let y = e + small * s;
        4.0 * scalar::sqrt((big * big - y * y).max(0.0)) * small * c * small * c
    };
    // Simpson's rule on [-π/2, π/2].
    let h = PI / n as f64;
    let mut sum = f(-PI / 2.0) + f(PI / 2.0);
    for k in 1..n {
        let w = if k % 2 == 1 { 4.0 } else { 2.0 };
        sum += w * f(-PI / 2.0 + h * k as f64);
    }
    sum * h / 3.0
}

fn assert_traced(what: &str, got: f64, want: f64) {
    // Traced curves are held to a hundredth of the resolution, so volumes
    // agree to about that times the boundary's length and size.
    assert!(
        (got - want).abs() <= 2e-8 * (1.0 + want.abs()),
        "{what}: {got} vs {want}"
    );
}

#[test]
fn a_cross_drilled_shaft() {
    let (big, small, len) = (10.0, 4.0, 60.0);
    let shaft = rod_in("shaft", Frame3::WORLD, big, -len / 2.0, len / 2.0);
    let across = Frame3::new(Point3::ORIGIN, Vec3::X, Vec3::Y).unwrap();
    let pin = rod_in("pin", across, small, -20.0, 20.0);
    let common = crossing_volume(big, small, 0.0);
    let shaft_v = PI * big * big * len;
    let pin_v = PI * small * small * 40.0;
    let cut = run(&shaft, &pin, BooleanOp::Subtract);
    assert_traced("shaft − pin", volume(&cut), shaft_v - common);
    let both = run(&shaft, &pin, BooleanOp::Intersect);
    assert_traced("shaft ∩ pin", volume(&both), common);
    let joined = run(&shaft, &pin, BooleanOp::Union);
    assert_traced("shaft ∪ pin", volume(&joined), shaft_v + pin_v - common);
}

#[test]
fn an_offset_cross_hole_and_a_blind_one() {
    let (big, small, e) = (10.0, 3.0, 4.0);
    let shaft = rod_in("shaft", Frame3::WORLD, big, -30.0, 30.0);
    let across = Frame3::new(Point3::new(0.0, e, 5.0), Vec3::X, Vec3::Y).unwrap();
    let pin = rod_in("pin", across, small, -20.0, 20.0);
    let cut = run(&shaft, &pin, BooleanOp::Subtract);
    let shaft_v = PI * big * big * 60.0;
    assert_traced(
        "offset hole",
        volume(&cut),
        shaft_v - crossing_volume(big, small, e),
    );
    // A blind hole ending on the axis removes half as much.
    let blind = rod_in("blind", across, small, 0.0, 20.0);
    let cut = run(&shaft, &blind, BooleanOp::Subtract);
    assert_traced(
        "blind hole",
        volume(&cut),
        shaft_v - crossing_volume(big, small, e) / 2.0,
    );
}

#[test]
fn an_oblique_cut_through_a_cone_and_a_torus() {
    // No closed form here: the laws must hold and every result must mesh.
    let sk = polygon(&[[0.0, 0.0], [8.0, 0.0], [3.0, 12.0], [0.0, 12.0]]);
    let frustum = turn_in("frustum", &sk, Frame3::WORLD);
    let cut = half_space(
        "cut",
        Point3::new(0.0, 5.0, 0.0),
        Vec3::new(0.3, 1.0, 0.2).normalized().unwrap(),
    );
    let total = volume(&Some(frustum.clone()));
    let below = volume(&run(&frustum, &cut, BooleanOp::Subtract));
    let above = volume(&run(&frustum, &cut, BooleanOp::Intersect));
    assert_traced("frustum split", below + above, total);
    assert!(below > 0.0 && above > 0.0);

    let mut ring = Sketch::new(Tolerance::default());
    ring.add_point("o", 10.0, 0.0).unwrap();
    ring.add_circle("c", "o", 3.0).unwrap();
    let torus = turn_in("torus", &ring, Frame3::WORLD);
    let cut = half_space(
        "cut",
        Point3::new(2.0, 1.0, 0.0),
        Vec3::new(0.2, 1.0, 0.5).normalized().unwrap(),
    );
    let total = volume(&Some(torus.clone()));
    let below = volume(&run(&torus, &cut, BooleanOp::Subtract));
    let above = volume(&run(&torus, &cut, BooleanOp::Intersect));
    assert_traced("torus split", below + above, total);
}

/// Planes through a torus (its axis is Y here) that leave pieces crossing
/// its seams: through the axis, across it, and oblique, so that cut curves
/// run round the tube and round the axis.
#[test]
fn torus_pieces_keep_their_seams() {
    let mut ring = Sketch::new(Tolerance::default());
    ring.add_point("o", 10.0, 0.0).unwrap();
    ring.add_circle("c", "o", 3.0).unwrap();
    let torus = turn_in("torus", &ring, Frame3::WORLD);
    let total = volume(&Some(torus.clone()));
    for (o, n) in [
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.3]),
        ([0.0, 0.0, 0.0], [1.0, 0.4, 0.3]),
        ([0.0, 1.0, 0.0], [0.0, 1.0, 0.3]),
        ([0.0, 1.0, 0.0], [0.1, 1.0, 0.0]),
        ([10.0, 0.0, 0.0], [1.0, 0.3, 0.2]),
        ([12.0, 1.0, 0.0], [1.0, 0.5, 0.7]),
    ] {
        let cut = half_space(
            "cut",
            Point3::new(o[0], o[1], o[2]),
            Vec3::new(n[0], n[1], n[2]).normalized().unwrap(),
        );
        let below = volume(&run(&torus, &cut, BooleanOp::Subtract));
        let above = volume(&run(&torus, &cut, BooleanOp::Intersect));
        assert_traced(&format!("{o:?} {n:?}"), below + above, total);
    }
}

#[test]
fn equal_pipes_crossing_are_refused_with_a_reason() {
    // Two rods of one radius whose axes cross touch at two points, where
    // their intersection curves cross. Fillets reach such points only at
    // their boundaries; rods that run through them are not cut yet, and say
    // so rather than failing somewhere else.
    let a = rod_in("a", Frame3::WORLD, 5.0, -20.0, 20.0);
    let frame = Frame3::new(Point3::ORIGIN, Vec3::X, Vec3::Y).unwrap();
    let b = rod_in("b", frame, 5.0, -25.0, 25.0);
    let e = boolean(&a, &b, BooleanOp::Intersect).unwrap_err();
    assert!(
        matches!(&e, BooleanError::Unsupported { what, .. } if what.contains("equal cylinders")),
        "{e:?}"
    );
}
