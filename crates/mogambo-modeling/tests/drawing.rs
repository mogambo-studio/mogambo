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
/// that point: over a grid of each spline face of the cups, and along
/// each of its edges, which lie on it exactly. The search over the whole
/// surface is what a point is placed by when there is nothing to go on
/// from, as at the start of a loop.
#[test]
fn the_nearest_point_of_a_surface_to_a_point_on_it_is_that_point() {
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
            for &l in body.face(f).loops() {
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
