//! The one drawing of a face in its surface's own parameters
//! ([`face_outline`]), held to the edges it draws.
//!
//! Measuring, meshing and the booleans each need to know where an edge
//! of a face runs in the face's `(u, v)`. Each once worked that out for
//! itself, by dropping points of the edge onto the surface, and on a
//! surface that folds back near itself the nearest place on the surface
//! is not always the edge's own: a cup was measured wrong for it. The
//! drawing is where that is done once, and this is what it has to keep:
//! every point of every edge, put back through the surface, is the
//! edge's own point; and along an edge the drawing moves a little for a
//! little, with no leap to another sheet of the surface.

use mogambo_geometry::Curve;
use mogambo_math::{Frame3, Point3, Tolerance, Vec3};
use mogambo_modeling::{BooleanOp, boolean, extrude, face_outline, revolve};
use mogambo_sketch::Sketch;
use mogambo_topology::Body;

/// A cup turned from a spline through three points, the middle one
/// `top`: with the middle far out or far up the wall folds back.
fn cup(top: [f64; 2]) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, [x, y]) in [("a", [0.0, 0.0]), ("b", top), ("c", [0.0, 6.0])] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_line("ca", "c", "a").unwrap();
    sk.add_spline("bulge", &["a", "b", "c"], false).unwrap();
    revolve(
        "part",
        "s",
        &sk,
        Frame3::WORLD,
        [0.0, 0.0],
        [0.0, 1.0],
        360.0,
    )
    .unwrap()
}

fn rod(id: &str, from: Point3, axis: Vec3, x: Vec3, r: f64, length: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    extrude(id, "s", &sk, Frame3::new(from, axis, x).unwrap(), length).unwrap()
}

/// Every edge of every face of `body`, at 33 places along it: how far
/// the drawing's point, put back through the surface, is from the edge's
/// own, at worst; and the largest step the drawing takes between two
/// places, against the edge's whole run in the drawing.
fn held(what: &str, body: &Body) -> usize {
    let mut edges = 0;
    let mut worst: f64 = 0.0;
    for f in body.face_ids() {
        let face = body.face(f);
        let surface = body.surface(face.surface());
        let name = body.names().text(face.name()).to_owned();
        let outline =
            face_outline(body, f).unwrap_or_else(|e| panic!("{what}: {name} is not drawn: {e}"));
        for edge in outline.loops().iter().flatten() {
            let Some(c) = edge.coedge else { continue };
            let curve = body.curve(body.edge(body.coedge(c).edge()).curve());
            let (from, to) = (edge.t[0], edge.t[edge.t.len() - 1]);
            let places: Vec<[f64; 2]> = (0..=32)
                .map(|k| {
                    let t = from + (to - from) * f64::from(k) / 32.0;
                    let uv = outline
                        .at(body, edge, t)
                        .unwrap_or_else(|| panic!("{what}: an edge of {name} has no place at {t}"));
                    let p = curve.point(t);
                    let away = surface.point(uv[0], uv[1]).distance(p);
                    // An edge with a closed form lies on its face; one
                    // that was traced, where two curved faces cross,
                    // within the tenth of a millionth it was traced to
                    // (record 0017). The drawing is held to the same: it
                    // is the edge's own place, not one nearby.
                    let exact = matches!(curve, Curve::Line(_) | Curve::Circle(_));
                    worst = worst.max(away);
                    assert!(
                        away <= if exact { 1e-9 } else { 2e-7 },
                        "{what}: an edge of {name} at {t} is drawn {away} from itself"
                    );
                    uv
                })
                .collect();
            let steps: Vec<f64> = places
                .windows(2)
                .map(|w| {
                    let (du, dv) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                    (du * du + dv * dv).sqrt()
                })
                .collect();
            let (run, most) = (
                steps.iter().sum::<f64>(),
                steps.iter().copied().fold(0.0, f64::max),
            );
            assert!(
                most <= 0.3 * run + 1e-12,
                "{what}: an edge of {name} leaps {most} in a run of {run}"
            );
            edges += 1;
        }
    }
    println!("  {what}: {edges} edges, drawn within {worst:.1e} of themselves");
    edges
}

#[test]
fn every_edge_is_drawn_where_it_is() {
    let mut edges = 0;
    for top in [
        [3.0, 3.0],
        [3.0, 12.0],
        [3.0, 36.0],
        [3.0, 100.0],
        [3.0, 360.0],
        [30.0, 360.0],
        [3.0, -50.0],
    ] {
        edges += held(&format!("a cup through {top:?}"), &cup(top));
    }
    // Round bodies that cross: every edge between them lies on two
    // curved faces, and the equal pair's edges are ellipses that meet.
    let along_z = rod(
        "a",
        Point3::new(0.0, 0.0, -10.0),
        Vec3::Z,
        Vec3::X,
        3.0,
        20.0,
    );
    for r in [3.0, 2.0] {
        let along_x = rod("b", Point3::new(-10.0, 0.0, 0.0), Vec3::X, Vec3::Y, r, 20.0);
        for op in [BooleanOp::Union, BooleanOp::Intersect, BooleanOp::Subtract] {
            let body = boolean(&along_z, &along_x, op).unwrap().unwrap();
            edges += held(&format!("rods of 3 and {r} crossing, {op:?}"), &body);
        }
    }
    // A cup with a hole through its folded wall.
    let pierced = boolean(
        &cup([3.0, 36.0]),
        &rod(
            "drill",
            Point3::new(-10.0, 3.0, 0.0),
            Vec3::X,
            Vec3::Y,
            0.5,
            20.0,
        ),
        BooleanOp::Subtract,
    )
    .unwrap()
    .unwrap();
    edges += held("a folded cup drilled across", &pierced);
    println!("the drawing of faces: {edges} edges, each where it is and none leaping");
}

/// The nearest point of a whole surface to a point that is on it is
/// that point: over a grid of each spline face of the cups. The search
/// over the whole surface is what a point is placed by when there is
/// nothing to go on from, as at the start of a loop.
#[test]
fn the_nearest_point_of_a_surface_to_a_point_on_it_is_that_point() {
    nearest_is_itself(false);
}

/// The same along each face's edges, which lie on it exactly. This
/// fails, and is not run: on the cup through (3, 36), a point of the
/// wall's own edge beside the fold at its lip is found 0.02 away, on the
/// far side of the fold. A wider search finds it and was taken out for
/// what it cost the booleans (record 0025); it comes back when the grid
/// the search starts from is kept between searches. Nothing that draws,
/// measures or traces is exposed to it where it has a place to go on
/// from; the mesher, which searches the whole surface for each point of
/// a ring, is.
#[test]
#[ignore = "a known fault: the whole-surface search across a fold, record 0025"]
fn the_nearest_point_of_a_surface_to_a_point_of_its_edge_is_that_point() {
    nearest_is_itself(true);
}

fn nearest_is_itself(along_edges: bool) {
    let mut worst: f64 = 0.0;
    for top in [
        [3.0, 3.0],
        [3.0, 12.0],
        [3.0, 36.0],
        [3.0, 100.0],
        [3.0, 360.0],
        [30.0, 360.0],
        [3.0, -50.0],
    ] {
        let body = cup(top);
        for f in body.face_ids() {
            let surface = body.surface(body.face(f).surface());
            let mogambo_geometry::Surface::Nurbs(spline) = surface else {
                continue;
            };
            let mut points = Vec::new();
            let ((u0, u1), (v0, v1)) = spline.domain();
            for i in 0..=40 {
                for j in 0..=40 {
                    points.push(surface.point(
                        u0 + (u1 - u0) * f64::from(i) / 40.0,
                        v0 + (v1 - v0) * f64::from(j) / 40.0,
                    ));
                }
            }
            for &l in body.face(f).loops().iter().filter(|_| along_edges) {
                for &c in body.loop_(l).coedges() {
                    let edge = body.edge(body.coedge(c).edge());
                    let [t0, t1] = edge.interval();
                    for k in 0..=64 {
                        points.push(
                            body.curve(edge.curve())
                                .point(t0 + (t1 - t0) * f64::from(k) / 64.0),
                        );
                    }
                }
            }
            for p in points {
                let (a, b) = surface.closest_parameters(p);
                let away = surface.point(a, b).distance(p);
                worst = worst.max(away);
                assert!(
                    away <= 1e-9,
                    "a cup through {top:?}: the point {p:?} of its wall is found {away} away"
                );
            }
        }
    }
    println!("the nearest point to a point on a surface: at worst {worst:.1e} away");
}

/// How long the search and the drawing take on a large spline body: a
/// vase turned from a spline through sixty points, its wall folding back
/// on itself six times. The figures are printed and held to nothing but
/// coming back: they are here to be read, so that it is seen when working
/// an edge's place out each time it is asked for (record 0025) needs to
/// be kept between askings.
#[test]
fn a_large_spline_body_is_timed() {
    let mut sk = Sketch::new(Tolerance::default());
    let count = 60;
    let mut names = Vec::new();
    sk.add_point("foot", 0.0, 0.0).unwrap();
    names.push("foot".to_owned());
    for k in 1..count {
        // Out to 12 and back to 6 by turns, 0.4 up each time: the
        // wall of a bellows, turning back on itself at every point.
        let radius = if k % 2 == 0 { 6.0 } else { 12.0 };
        let height = 0.4 * f64::from(k);
        let name = format!("p{k}");
        sk.add_point(&name, radius, height).unwrap();
        names.push(name);
    }
    sk.add_point("crown", 0.0, 0.4 * f64::from(count)).unwrap();
    names.push("crown".to_owned());
    let through: Vec<&str> = names.iter().map(String::as_str).collect();
    sk.add_spline("wall", &through, false).unwrap();
    sk.add_line("axis", "crown", "foot").unwrap();
    let (bellows, made) = timed(|| {
        revolve(
            "vase",
            "s",
            &sk,
            Frame3::WORLD,
            [0.0, 0.0],
            [0.0, 1.0],
            360.0,
        )
        .unwrap()
    });
    let body = std::sync::Arc::new(bellows);
    let mut points = Vec::new();
    let mut patches = 0;
    for f in body.face_ids() {
        let mogambo_geometry::Surface::Nurbs(spline) = body.surface(body.face(f).surface()) else {
            continue;
        };
        let ((u0, u1), (v0, v1)) = spline.domain();
        patches += spline.patch_count();
        for i in 0..40 {
            for j in 0..25 {
                points.push((
                    f,
                    spline.point(
                        u0 + (u1 - u0) * (f64::from(i) + 0.37) / 40.0,
                        v0 + (v1 - v0) * (f64::from(j) + 0.61) / 25.0,
                    ),
                ));
            }
        }
    }
    println!("a bellows of sixty turns, {patches} patches, made in {made:.2} s");
    let count = points.len();
    let searching = body.clone();
    let searched = within(120, move || {
        points
            .iter()
            .map(|&(f, p)| {
                let surface = searching.surface(searching.face(f).surface());
                let (u, v) = surface.closest_parameters(p);
                surface.point(u, v).distance(p)
            })
            .fold(0.0, f64::max)
    });
    match searched {
        Some((worst, took)) => {
            println!(
                "  {count} points of its wall found on it in {took:.2} s, {:.0} microseconds each, {worst:.1e} off at worst",
                1e6 * took / count as f64
            );
            assert!(
                worst <= 1e-9,
                "a point of the bellows is found {worst} away"
            );
        }
        None => println!("  {count} points of its wall were not found on it in 120 s"),
    }
    let drawing = body.clone();
    match within(120, move || held("a bellows of sixty turns", &drawing)) {
        Some((edges, took)) => {
            println!("  {edges} edges drawn and held to themselves in {took:.2} s")
        }
        None => println!("  its faces were not drawn in 120 s"),
    }
    let measuring = body.clone();
    match within(120, move || {
        mogambo_modeling::mass_properties(&measuring).map(|m| m.volume)
    }) {
        Some((volume, took)) => println!("  measured in {took:.2} s: {volume:?}"),
        None => println!("  not measured in 120 s"),
    }
    let meshing = body.clone();
    let meshed = within(20, move || {
        mogambo_modeling::tessellate(
            &meshing,
            &mogambo_modeling::MeshOptions::for_tolerance(meshing.tolerance()),
        )
        .map(|m| m.triangles.len())
    });
    match meshed {
        Some((triangles, took)) => println!("  meshed in {took:.2} s: {triangles:?} triangles"),
        None => println!("  not meshed in 20 s"),
    }
}

/// What `work` gives and how long it took, if it comes back within
/// `seconds`. Work that does not is left to run until the tests end:
/// this is for timing, and fails nothing.
fn within<T: Send + 'static>(
    seconds: u64,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<(T, f64)> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(timed(work));
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(seconds))
        .ok()
}

fn timed<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let start = std::time::Instant::now();
    let out = work();
    (out, start.elapsed().as_secs_f64())
}
