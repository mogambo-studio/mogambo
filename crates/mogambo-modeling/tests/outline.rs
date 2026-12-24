//! Faces drawn in their surfaces' own parameters: what meshing and sewing
//! will work from (record 0020), checked on every face of bodies whose
//! drawings can be worked out by hand.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{EdgeInFace, FaceOutline, OnFace, extrude, face_outline, revolve};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, FaceId};

fn close(what: &str, got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-9 * (1.0 + want.abs()),
        "{what}: {got} vs {want}"
    );
}

/// Draws every face of a body and checks what must hold of any drawing:
/// each drawn point of each edge is the edge's own point, seen through the
/// surface; each edge begins where the one before it ended; each loop
/// comes back to where it began; and a point asked for between the drawn
/// ones lies on the edge too.
fn drawn(body: &Body) -> Vec<(FaceId, FaceOutline)> {
    let res = body.tolerance().resolution();
    let mut all = Vec::new();
    for face in body.face_ids() {
        let name = body.names().text(body.face(face).name()).to_owned();
        let outline = face_outline(body, face).unwrap_or_else(|e| panic!("{name}: {e}"));
        let surface = body.surface(body.face(face).surface());
        assert_eq!(outline.loops().len(), body.face(face).loops().len());
        for edges in outline.loops() {
            let ends = |e: &EdgeInFace| (e.uv[0], e.uv[e.uv.len() - 1]);
            for (k, edge) in edges.iter().enumerate() {
                let before = &edges[(k + edges.len() - 1) % edges.len()];
                let (from, _) = ends(edge);
                let (_, to) = ends(before);
                assert!(
                    (from[0] - to[0]).abs() <= 1e-9 && (from[1] - to[1]).abs() <= 1e-9,
                    "{name}: an edge begins at {from:?}, the one before ended at {to:?}"
                );
                let Some(coedge) = edge.coedge else {
                    continue;
                };
                let curve = body.curve(body.edge(body.coedge(coedge).edge()).curve());
                assert_eq!(edge.t.len(), edge.uv.len());
                for (&t, uv) in edge.t.iter().zip(&edge.uv) {
                    let gap = surface.point(uv[0], uv[1]).distance(curve.point(t));
                    assert!(gap <= res, "{name}: a drawn point is {gap} from its edge");
                }
                let t = 0.37 * edge.t[0] + 0.63 * edge.t[edge.t.len() - 1];
                let uv = outline.at(body, edge, t).expect("an edge");
                let gap = surface.point(uv[0], uv[1]).distance(curve.point(t));
                assert!(
                    gap <= res,
                    "{name}: a point asked for is {gap} from its edge"
                );
            }
        }
        all.push((face, outline));
    }
    all
}

fn named<'a>(all: &'a [(FaceId, FaceOutline)], body: &Body, name: &str) -> &'a FaceOutline {
    &all.iter()
        .find(|(f, _)| body.names().text(body.face(*f).name()) == name)
        .unwrap_or_else(|| panic!("no face {name}"))
        .1
}

/// How far the drawing reaches in `u` and in `v`.
fn extent(outline: &FaceOutline) -> [f64; 2] {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for uv in outline.loops().iter().flatten().flat_map(|e| &e.uv) {
        for k in 0..2 {
            lo[k] = lo[k].min(uv[k]);
            hi[k] = hi[k].max(uv[k]);
        }
    }
    [hi[0] - lo[0], hi[1] - lo[1]]
}

#[test]
fn a_plate_with_a_hole() {
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", 0.0, 0.0),
        ("b", 40.0, 0.0),
        ("c", 40.0, 30.0),
        ("d", 0.0, 30.0),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, p, q) in [
        ("ab", "a", "b"),
        ("bc", "b", "c"),
        ("cd", "c", "d"),
        ("da", "d", "a"),
    ] {
        sk.add_line(l, p, q).unwrap();
    }
    sk.add_point("o", 10.0, 12.0).unwrap();
    sk.add_circle("hole", "o", 3.0).unwrap();
    let body = extrude("f", "s", &sk, Frame3::WORLD, 10.0).unwrap();
    let all = drawn(&body);
    // The top: its outline 40 by 30 one way round, its hole the other.
    let top = named(&all, &body, "f:cap.end");
    let mut areas = top.unrolled_areas();
    areas.sort_by(f64::total_cmp);
    close("hole", areas[0], -9.0 * PI);
    close("outline", areas[1], 1200.0);
    // The hole's wall unrolled: once round, 10 high, and its seam drawn
    // twice, a turn apart.
    let wall = named(&all, &body, "f:side(s:hole)");
    close(
        "wall",
        wall.unrolled_areas()[0].abs(),
        2.0 * PI * 3.0 * 10.0,
    );
    let [du, dv] = extent(wall);
    close("round", du, 2.0 * PI);
    close("high", dv, 10.0);
    let seams: Vec<&EdgeInFace> = wall.loops()[0]
        .iter()
        .filter(|e| e.uv.len() == 2 && (e.uv[0][1] - e.uv[1][1]).abs() > 1.0)
        .collect();
    assert_eq!(seams.len(), 2);
    close(
        "a turn apart",
        (seams[0].uv[0][0] - seams[1].uv[0][0]).abs(),
        2.0 * PI,
    );
    // Points of the top: in the plate, in the hole, on its rim, beyond.
    for (at, want) in [
        ((30.0, 20.0), OnFace::Inside),
        ((10.0, 12.0), OnFace::Outside),
        ((13.0, 12.0), OnFace::Edge),
        ((50.0, 20.0), OnFace::Outside),
    ] {
        assert_eq!(
            top.place(&body, Point3::new(at.0, at.1, 10.0)),
            want,
            "{at:?}"
        );
    }
}

fn turned(sk: &Sketch, degrees: f64) -> Body {
    revolve("r", "s", sk, Frame3::WORLD, [0.0, 0.0], [0.0, 1.0], degrees).unwrap()
}

#[test]
fn a_ring_a_dome_and_a_cone() {
    // A ring of radius 6 with a tube of 1.5: unrolled at its outer rim it
    // is a turn of 7.5 by a turn of 1.5.
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 6.0, 2.0).unwrap();
    sk.add_circle("c", "o", 1.5).unwrap();
    let ring = turned(&sk, 360.0);
    let all = drawn(&ring);
    assert_eq!(all.len(), 1);
    close(
        "ring",
        all[0].1.unrolled_areas()[0].abs(),
        2.0 * PI * 7.5 * 2.0 * PI * 1.5,
    );
    let [du, dv] = extent(&all[0].1);
    close("round the axis", du, 2.0 * PI);
    close("round the tube", dv, 2.0 * PI);

    // A dome of radius 2.5: a quarter disc turned all the way. Its round
    // face runs from its rim to its pole, where the loop is drawn along
    // the pole's line, which is no edge: a turn of 2.5 by a quarter turn
    // of 2.5.
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [("o", 0.0, 0.0), ("e", 2.5, 0.0), ("n", 0.0, 2.5)] {
        sk.add_point(p, x, y).unwrap();
    }
    sk.add_line("base", "o", "e").unwrap();
    sk.add_arc("round", "o", "e", "n").unwrap();
    sk.add_line("axis", "n", "o").unwrap();
    let dome = turned(&sk, 360.0);
    let all = drawn(&dome);
    let round = named(&all, &dome, "r:side(s:round)");
    assert_eq!(
        round.loops()[0]
            .iter()
            .filter(|e| e.coedge.is_none())
            .count(),
        1
    );
    close(
        "dome",
        round.unrolled_areas()[0].abs(),
        2.0 * PI * 2.5 * PI / 2.0 * 2.5,
    );

    // A cone to its tip: every face is drawn, the slanting one through
    // its pole.
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [("o", 0.0, 0.0), ("e", 3.0, 0.0), ("n", 0.0, 4.0)] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, p, q) in [("base", "o", "e"), ("slant", "e", "n"), ("axis", "n", "o")] {
        sk.add_line(l, p, q).unwrap();
    }
    let cone = turned(&sk, 360.0);
    let all = drawn(&cone);
    let slant = named(&all, &cone, "r:side(s:slant)");
    assert!(slant.loops()[0].iter().any(|e| e.coedge.is_none()));
    close("round the cone", extent(slant)[0], 2.0 * PI);
}

#[test]
fn a_freeform_face() {
    // A block under an arch, extruded: the arch's face is a NURBS, drawn
    // in its own parameters from 0 to 1 each way.
    let mut sk = Sketch::new(Tolerance::default());
    for (p, x, y) in [
        ("a", -8.0, -3.0),
        ("b", 8.0, -3.0),
        ("c", 8.0, 0.0),
        ("d", -8.0, 0.0),
        ("top", 0.0, 6.0),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, p, q) in [("base", "a", "b"), ("right", "b", "c"), ("left", "d", "a")] {
        sk.add_line(l, p, q).unwrap();
    }
    sk.add_spline("roof", &["d", "top", "c"], false).unwrap();
    let plane = Frame3::new(Point3::ORIGIN, Vec3::Z, Vec3::X).unwrap();
    let body = extrude("f", "s", &sk, plane, 4.0).unwrap();
    let all = drawn(&body);
    let roof = named(&all, &body, "f:side(s:roof)");
    let [du, dv] = extent(roof);
    close("along the arch", du, 1.0);
    close("up", dv, 1.0);
    // The ends, flat, with the arch for one of their edges. The outline
    // worked by hand is 48 + 1.25 * 8 * 6 = 108; the drawing takes the
    // arch along chords, which lie inside it, so it holds a little less,
    // and runs the way an outer loop runs.
    let end = named(&all, &body, "f:cap.end").unrolled_areas()[0].abs();
    assert!(end < 108.0 && end > 107.9, "{end}");
}
