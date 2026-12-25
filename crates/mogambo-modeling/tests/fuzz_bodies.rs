//! Generated bodies put through the booleans, the measure and the mesher.
//!
//! Whatever two bodies are given, each operation must answer or refuse; it
//! may never panic, and a panic anywhere here fails the test. What is
//! answered must also keep the laws of sets, whatever the bodies: the
//! volume joined and the volume in common together are the two volumes;
//! and what is left of one after the other is cut away is the one less
//! what they have in common. A body answered must measure and mesh.
//!
//! The bodies are made to be awkward: boxes on a coarse grid, so that
//! faces and edges coincide, moved by nothing, by a hair, or by a clear
//! half; rods along each axis; and bodies with poles. Set `MOGAMBO_FUZZ`
//! for a longer run.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3};
use mogambo_modeling::{
    BooleanOp, MeshOptions, boolean, extrude, mass_properties, revolve, tessellate,
};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;
use mogambo_topology::Body;

fn iterations(default: usize) -> usize {
    std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

std::thread_local! {
    /// Whether a body made since this was last cleared was placed a hair
    /// off the grid.
    static HAIR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A coordinate on the grid, moved by nothing, a hair or a half.
fn place(rng: &mut Rng) -> f64 {
    let nudge: f64 = [0.0, 0.0, 0.0, 1e-6, -1e-5, 1e-4, -1e-3, 0.5][rng.index(8)];
    if nudge != 0.0 && nudge.abs() < 0.1 {
        HAIR.with(|h| h.set(true));
    }
    rng.index(5) as f64 * 2.0 + nudge
}

fn cuboid(id: &str, rng: &mut Rng) -> (Body, String) {
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for k in 0..3 {
        lo[k] = place(rng);
        hi[k] = lo[k] + 1.0 + rng.index(3) as f64 * 2.0;
    }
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
    let plane = Frame3::new(Point3::new(0.0, 0.0, lo[2]), Vec3::Z, Vec3::X).unwrap();
    (
        extrude(id, "s", &sk, plane, hi[2] - lo[2]).unwrap(),
        format!("a box from {lo:?} to {hi:?}"),
    )
}

fn rod(id: &str, rng: &mut Rng) -> (Body, String) {
    let (axis, x) = [(Vec3::Z, Vec3::X), (Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z)][rng.index(3)];
    let from = Point3::new(place(rng), place(rng), place(rng));
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    let radius = [1.0, 2.0, 2.5][rng.index(3)];
    sk.add_circle("c", "o", radius).unwrap();
    let length = 2.0 + rng.index(4) as f64 * 2.0;
    (
        extrude(id, "s", &sk, Frame3::new(from, axis, x).unwrap(), length).unwrap(),
        format!("a rod of radius {radius} from {from:?} along {axis:?} for {length}"),
    )
}

/// A cone to its tip, a ball, a dome, or a spindle from a spline, about
/// an upright axis through a place on the grid.
fn pointed(id: &str, rng: &mut Rng) -> (Body, String) {
    let mut sk = Sketch::new(Tolerance::default());
    let kind = rng.index(4);
    match kind {
        0 => {
            for (p, x, y) in [("a", 0.0, 0.0), ("b", 3.0, 0.0), ("c", 0.0, 4.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            for (l, p, q) in [("l1", "a", "b"), ("l2", "b", "c"), ("l3", "c", "a")] {
                sk.add_line(l, p, q).unwrap();
            }
        }
        1 => {
            for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -3.0), ("n", 0.0, 3.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_arc("round", "o", "s", "n").unwrap();
            sk.add_line("axis", "n", "s").unwrap();
        }
        2 => {
            for (p, x, y) in [("o", 0.0, 0.0), ("e", 3.0, 0.0), ("n", 0.0, 3.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_line("base", "o", "e").unwrap();
            sk.add_arc("round", "o", "e", "n").unwrap();
            sk.add_line("axis", "n", "o").unwrap();
        }
        _ => {
            for (p, x, y) in [("a", 0.0, 0.0), ("b", 3.0, 3.0), ("c", 0.0, 6.0)] {
                sk.add_point(p, x, y).unwrap();
            }
            sk.add_spline("s", &["a", "b", "c"], false).unwrap();
            sk.add_line("l", "c", "a").unwrap();
        }
    }
    let origin = Point3::new(place(rng), place(rng), place(rng));
    let frame = Frame3::new(origin, Vec3::Z, Vec3::X).unwrap();
    (
        revolve(id, "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap(),
        format!(
            "a {} about an upright axis in the plane at {origin:?}",
            ["cone", "ball", "dome", "spindle"][kind]
        ),
    )
}

fn any(id: &str, rng: &mut Rng) -> (Body, String) {
    match rng.index(5) {
        0 | 1 => cuboid(id, rng),
        2 | 3 => rod(id, rng),
        _ => pointed(id, rng),
    }
}

/// Two rods of one radius along two of the axes. Mostly their axes cross,
/// at a place on the grid, so that their walls touch at two points and
/// meet in two ellipses that cross each other there; one rod may stop at
/// the other's axis, as the branch of a tee does. Sometimes one axis is
/// moved a hair off the other, and the walls all but touch. The last
/// answer is whether the axes cross exactly.
fn crossing_rods(rng: &mut Rng) -> ((Body, String), (Body, String), bool) {
    let axes = [(Vec3::Z, Vec3::X), (Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z)];
    let first = rng.index(3);
    let second = (first + 1 + rng.index(2)) % 3;
    let radius = [1.0, 2.0, 2.5][rng.index(3)];
    let grid = |rng: &mut Rng| rng.index(5) as f64 * 2.0;
    let centre = Point3::new(grid(rng), grid(rng), grid(rng));
    let exact = rng.index(3) != 0;
    let make = |id: &str, k: usize, centre: Point3, rng: &mut Rng| {
        let (axis, x) = axes[k];
        let back = [0.0, 4.0, 6.0][rng.index(3)];
        let on = 4.0 + rng.index(3) as f64 * 2.0;
        let mut sk = Sketch::new(Tolerance::default());
        sk.add_point("o", 0.0, 0.0).unwrap();
        sk.add_circle("c", "o", radius).unwrap();
        let frame = Frame3::new(centre - axis * back, axis, x).unwrap();
        (
            extrude(id, "s", &sk, frame, back + on).unwrap(),
            format!(
                "a rod of radius {radius} through {centre:?} along {axis:?}, {back} back and {on} on"
            ),
        )
    };
    let a = make("a", first, centre, rng);
    let moved = if exact {
        centre
    } else {
        // Off along the direction square to both axes.
        HAIR.with(|h| h.set(true));
        let off = [1e-6, -1e-5, 1e-4, -1e-3][rng.index(4)];
        centre + axes[first].0.cross(axes[second].0) * off
    };
    let b = make("b", second, moved, rng);
    (a, b, exact)
}

/// A pair of bodies, and whether every edge they can meet in has a
/// closed form: boxes with boxes and with rods, all square to the axes,
/// meet in lines and circles, and equal rods whose axes cross in
/// ellipses. Any other pair may meet in a curve that is traced.
fn pair(rng: &mut Rng) -> ((Body, String), (Body, String), bool) {
    if rng.index(8) == 0 {
        return crossing_rods(rng);
    }
    let (a, b) = (any("a", rng), any("b", rng));
    let flat = |d: &str| d.starts_with("a box");
    let round = |d: &str| d.starts_with("a rod");
    let exact = (flat(&a.1) && (flat(&b.1) || round(&b.1))) || (round(&a.1) && flat(&b.1));
    (a, b, exact)
}

/// A body answered must measure and mesh; its volume and its area are
/// returned.
fn sound(what: &str, body: &Body) -> (f64, f64) {
    let mp = mass_properties(body).unwrap_or_else(|e| panic!("{what}: not measured: {e}"));
    assert!(
        mp.volume.is_finite() && mp.volume > 0.0,
        "{what}: volume {}",
        mp.volume
    );
    // The mesher may refuse; it may not panic or hang.
    let _ = tessellate(body, &MeshOptions::for_tolerance(body.tolerance()));
    (mp.volume, mp.area)
}

#[test]
fn generated_bodies_never_panic_and_keep_the_laws_of_sets() {
    let mut rng = Rng::new(0x00B0_D1E5);
    let (mut answered, mut refused, mut exact_pairs) = (0usize, 0usize, 0usize);
    // `MOGAMBO_FUZZ_FROM` starts at a later pair, to look at one again.
    let from: usize = std::env::var("MOGAMBO_FUZZ_FROM")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    for case in 0..iterations(150) {
        HAIR.with(|h| h.set(false));
        let ((a, a_is), (b, b_is), exact) = pair(&mut rng);
        let hair = HAIR.with(std::cell::Cell::get);
        if case < from {
            continue;
        }
        let resolution = a.tolerance().resolution();
        // The pair's measures and its three booleans, on a thread of
        // their own: a pair that has not come back in two minutes fails
        // the test, where the slowest of them takes a second or two.
        let ((va, area_a), (vb, area_b), [joined, common, cut]) =
            mogambo_testkit::in_time(&format!("case {case}\n{a_is}\n{b_is}"), 120, move || {
                let sizes = (sound("a", &a), sound("b", &b));
                let run = |op: BooleanOp| match boolean(&a, &b, op) {
                    Ok(Some(body)) => Some(sound(&format!("case {case} {op:?}"), &body).0),
                    Ok(None) => Some(0.0),
                    Err(_) => None,
                };
                (
                    sizes.0,
                    sizes.1,
                    [
                        run(BooleanOp::Union),
                        run(BooleanOp::Intersect),
                        run(BooleanOp::Subtract),
                    ],
                )
            });
        for v in [joined, common, cut] {
            if v.is_some() {
                answered += 1;
            } else {
                refused += 1;
            }
        }
        // What the laws are held to, in three parts. Where every edge
        // the two can meet in has a closed form, a part in a thousand
        // million of the two volumes. Where one may be traced, having
        // none, a part in ten million, which is what tracing to a
        // fraction of the resolution leaves a volume good to (record
        // 0017). And pairs placed a hair apart are allowed the resolution
        // over their areas besides: faces within ten resolutions are one
        // face (record 0013), and which side of the hair it is read on
        // is not theirs to say. A piece missing or doubled is far
        // outside all three.
        let own = if exact { 1e-9 } else { 1e-7 } * (va + vb);
        let slack = if hair {
            own + 10.0 * resolution * (area_a + area_b)
        } else {
            own
        };
        if exact {
            exact_pairs += 1;
        }
        if let (Some(joined), Some(common)) = (joined, common) {
            assert!(
                (joined + common - va - vb).abs() <= slack,
                "case {case}: joined {joined} and common {common} are not {va} and {vb}\n{a_is}\n{b_is}"
            );
        }
        if let (Some(cut), Some(common)) = (cut, common) {
            assert!(
                (cut + common - va).abs() <= slack,
                "case {case}: cut {cut} and common {common} are not {va}\n{a_is}\n{b_is}"
            );
        }
    }
    if from == 0 {
        mogambo_testkit::refused_no_more(
            "generated bodies",
            answered + refused,
            refused,
            &[(450, 25), (1800, 87)],
        );
    }
    println!(
        "generated bodies: {answered} operations answered, {refused} refused, none panicked; {exact_pairs} pairs held to a part in a thousand million"
    );
}
