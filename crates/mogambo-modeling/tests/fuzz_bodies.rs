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
    let (away, which) = stray(body);
    let mut worst = STRAY.lock().unwrap();
    if away > worst.0 {
        *worst = (away, format!("{what}: {which}"));
    }
    (mp.volume, mp.area)
}

/// The furthest any edge of `body` lies from the surface of a face it
/// bounds, at its ends and sixteen places between, and which edge.
static STRAY: std::sync::Mutex<(f64, String)> = std::sync::Mutex::new((0.0, String::new()));

/// The ends of every edge of face `f` and sixteen places between.
fn edge_points(body: &Body, f: mogambo_topology::FaceId) -> Vec<mogambo_math::Point3> {
    let mut points = Vec::new();
    for &l in body.face(f).loops() {
        for &c in body.loop_(l).coedges() {
            let edge = body.edge(body.coedge(c).edge());
            let curve = body.curve(edge.curve());
            let [t0, t1] = edge.interval();
            points
                .extend([body.coedge_start(c), body.coedge_end(c)].map(|v| body.vertex(v).point()));
            points.extend((0..=16).map(|k| curve.point(t0 + (t1 - t0) * f64::from(k) / 16.0)));
        }
    }
    points
}

/// The furthest any of `points` lies from `surface`.
fn off(surface: &mogambo_geometry::Surface, points: &[mogambo_math::Point3]) -> f64 {
    points
        .iter()
        .map(|&p| {
            let (u, v) = surface.closest_parameters(p);
            surface.point(u, v).distance(p)
        })
        .fold(0.0, f64::max)
}

fn stray(body: &Body) -> (f64, String) {
    let mut worst = (0.0, String::new());
    for f in body.face_ids() {
        let face = body.face(f);
        let away = off(body.surface(face.surface()), &edge_points(body, f));
        if away > worst.0 {
            worst = (
                away,
                format!("an edge of {}", body.names().text(face.name())),
            );
        }
    }
    worst
}

/// A face of `made` that lies off its own edges where a surface of one
/// of the bodies it was made from holds them exactly: the name of one, if
/// there is one.
///
/// Where two bodies are a hair apart, faces of theirs that lie on one
/// another become one face, and the one face has one of their surfaces.
/// Its edges come from both bodies, and may lie a hair off whichever it
/// is given; but where one of the surfaces holds every edge exactly, that
/// is the one (record 0013). A face given the other is a valid face of a
/// body with the right volume, a hair off its own boundary for nothing.
fn misfit(made: &Body, from: [&Body; 2]) -> Option<String> {
    let exactly = 1e-3 * made.tolerance().resolution();
    for f in made.face_ids() {
        let face = made.face(f);
        let own = made.surface(face.surface());
        let points = edge_points(made, f);
        let away = off(own, &points);
        if away <= exactly {
            continue;
        }
        for body in from {
            for g in body.face_ids() {
                let other = body.surface(body.face(g).surface());
                if core::mem::discriminant(other) == core::mem::discriminant(own)
                    && off(other, &points) <= exactly
                {
                    return Some(format!(
                        "{} lies {away:e} off its own edges, which the surface of {} holds exactly",
                        made.names().text(face.name()),
                        body.names().text(body.face(g).name())
                    ));
                }
            }
        }
    }
    None
}

#[test]
fn generated_bodies_never_panic_and_keep_the_laws_of_sets() {
    let mut rng = Rng::new(0x00B0_D1E5);
    let (mut answered, mut refused, mut exact_pairs) = (0usize, 0usize, 0usize);
    let mut strays: [(f64, String); 4] = Default::default();
    let mut which_refused: Vec<String> = Vec::new();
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
                    Ok(Some(body)) => {
                        if let Some(which) = misfit(&body, [&a, &b]) {
                            panic!("case {case} {op:?}: {which}");
                        }
                        Some(sound(&format!("case {case} {op:?}"), &body).0)
                    }
                    Ok(None) => Some(0.0),
                    Err(why) => {
                        if std::env::var_os("MOGAMBO_FUZZ_SAY").is_some() {
                            println!("  case {case} {op:?} refused: {why}");
                        }
                        None
                    }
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
        // Every edge lies on the faces it bounds, and every vertex with
        // it: to the last figure where edges have closed forms, to what
        // an edge is traced to where one may be, and for a pair a hair
        // apart to the resolution, which is what a body is let exist
        // with and is held by the check every body passes.
        {
            let mut worst = STRAY.lock().unwrap();
            let slot = usize::from(hair) + 2 * usize::from(!exact);
            if !hair {
                assert!(
                    worst.0 <= if exact { 1e-9 } else { 2e-7 },
                    "case {case}: {} lies {:e} from a face it bounds\n{a_is}\n{b_is}",
                    worst.1,
                    worst.0
                );
            }
            if worst.0 > strays[slot].0 {
                strays[slot] = (worst.0, format!("case {case}, {}", worst.1));
            }
            *worst = (0.0, String::new());
        }
        for (v, op) in [joined, common, cut]
            .into_iter()
            .zip(["joined", "common", "cut"])
        {
            if v.is_some() {
                answered += 1;
            } else {
                refused += 1;
                which_refused.push(format!("{case} {op}"));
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
    println!(
        "  edges from the faces they bound, at worst: {:.1e} with closed forms, {:.1e} traced, {:.1e} in pairs a hair apart",
        strays[0].0,
        strays[2].0,
        strays[1].0.max(strays[3].0)
    );
    // Which were refused, so that a count that has changed can be set
    // beside the one before it.
    println!("  refused: {}", which_refused.join(", "));
    if from == 0 {
        mogambo_testkit::refused_no_more(
            "generated bodies",
            answered + refused,
            refused,
            &[(450, 25), (1800, 86)],
        );
    }
    println!(
        "generated bodies: {answered} operations answered, {refused} refused, none panicked; {exact_pairs} pairs held to a part in a thousand million"
    );
}
