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
    let (mut answered, mut refused) = (0usize, 0usize);
    // `MOGAMBO_FUZZ_FROM` starts at a later pair, to look at one again.
    let from: usize = std::env::var("MOGAMBO_FUZZ_FROM")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    for case in 0..iterations(150) {
        HAIR.with(|h| h.set(false));
        let ((a, a_is), (b, b_is)) = (any("a", &mut rng), any("b", &mut rng));
        let hair = HAIR.with(std::cell::Cell::get);
        if case < from {
            continue;
        }
        let ((va, area_a), (vb, area_b)) = (sound("a", &a), sound("b", &b));
        let run = |op: BooleanOp| match boolean(&a, &b, op) {
            Ok(Some(body)) => Some(sound(&format!("case {case} {op:?}"), &body).0),
            Ok(None) => Some(0.0),
            Err(_) => None,
        };
        let (joined, common, cut) = (
            run(BooleanOp::Union),
            run(BooleanOp::Intersect),
            run(BooleanOp::Subtract),
        );
        for v in [joined, common, cut] {
            if v.is_some() {
                answered += 1;
            } else {
                refused += 1;
            }
        }
        // What the laws are held to. An edge where two curved faces
        // cross has no closed form and is traced to a fraction of the
        // resolution (record 0017), which a volume out to it shows as
        // about a part in ten million. And two bodies placed a hair apart
        // may each be read a hair either way over as much as their whole
        // area, faces within ten resolutions being one face (record
        // 0013); that is allowed only to pairs that were so placed. A
        // piece missing or doubled is far outside either.
        let traced = 1e-7 * (va + vb);
        let slack = if hair {
            traced + 10.0 * a.tolerance().resolution() * (area_a + area_b)
        } else {
            traced
        };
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
    println!("generated bodies: {answered} operations answered, {refused} refused, none panicked");
}
