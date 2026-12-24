//! What each direct edit takes for granted about the body it is given,
//! tested one by one (record 0023).
//!
//! A push, a deletion and a blend each make a tool from the faces round
//! the one they act on, and the tool is right only if those faces are
//! what it takes them to be: flat, square, level, whole. Where they are
//! not, the edit must refuse and say so; a body of the wrong shape, built
//! without a word, is the fault these tests are against. Each case here
//! is a body that breaks one such assumption, beside one that keeps it,
//! with its figure by hand.

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar::PI};
use mogambo_modeling::{
    Blend, BlendError, BooleanOp, HollowError, blend, boolean, extrude, mass_properties, push_face,
    remove_face, revolve,
};
use mogambo_sketch::Sketch;
use mogambo_topology::{Body, FaceId};

fn cuboid(id: &str, lo: [f64; 3], hi: [f64; 3]) -> Body {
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
    extrude(id, "s", &sk, plane, hi[2] - lo[2]).unwrap()
}

fn rod(id: &str, from: Point3, axis: Vec3, x: Vec3, r: f64, length: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    extrude(id, "s", &sk, Frame3::new(from, axis, x).unwrap(), length).unwrap()
}

/// Turned about the upright line through (`x`, `y`): a closed outline of
/// (radius, height) points.
fn turned(id: &str, x: f64, y: f64, outline: &[[f64; 2]]) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    for (k, p) in outline.iter().enumerate() {
        sk.add_point(&format!("q{k}"), p[0], p[1]).unwrap();
    }
    for k in 0..outline.len() {
        sk.add_line(
            &format!("s{k}"),
            &format!("q{k}"),
            &format!("q{}", (k + 1) % outline.len()),
        )
        .unwrap();
    }
    let frame = Frame3::new(Point3::new(x, y, 0.0), -Vec3::Y, Vec3::X).unwrap();
    revolve(id, "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap()
}

fn cut(a: &Body, b: &Body) -> Body {
    boolean(a, b, BooleanOp::Subtract).unwrap().unwrap()
}

fn face(body: &Body, name: &str) -> FaceId {
    body.face_ids()
        .find(|&f| body.names().text(body.face(f).name()) == name)
        .unwrap_or_else(|| {
            let all: Vec<_> = body
                .face_ids()
                .map(|f| body.names().text(body.face(f).name()).to_owned())
                .collect();
            panic!("no face {name} among {all:?}")
        })
}

fn volume(body: &Body) -> f64 {
    mass_properties(body).unwrap().volume
}

fn close(what: &str, got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-9 * want,
        "{what}: {got}, not {want}"
    );
}

fn refused(what: &str, result: Result<Body, HollowError>, reason: &str) {
    match result {
        Err(e) => assert!(e.to_string().contains(reason), "{what}: {e}"),
        Ok(b) => panic!("{what}: built, {}", volume(&b)),
    }
}

/// A push carries on the faces beside the one pushed. A flat one that
/// leans is carried on in its plane and a cone about the face's normal
/// along itself, both exactly. A round face that leans any other way has
/// nothing of the kind to be carried on in.
#[test]
fn a_push_carries_on_flats_and_cones_and_no_other_face_that_leans() {
    // A cone cut off: radius 4 at its foot and 2 at its top, 4 high.
    // Its top pushed up by 1, the cone runs on in to radius 1.5; pushed
    // down by 1, it is cut back out to radius 2.5.
    let frustum = |r0: f64, r1: f64, h: f64| PI * h * (r0 * r0 + r0 * r1 + r1 * r1) / 3.0;
    let stub = turned(
        "stub",
        10.0,
        10.0,
        &[[0.0, 0.0], [4.0, 0.0], [2.0, 4.0], [0.0, 4.0]],
    );
    close("a cone cut off", volume(&stub), frustum(4.0, 2.0, 4.0));
    let top = stub
        .face_ids()
        .find(|&f| {
            matches!(stub.surface(stub.face(f).surface()), Surface::Plane(p)
                if (p.frame().origin().z - 4.0).abs() < 1e-9)
        })
        .expect("a flat top");
    let up = push_face("up", &stub, top, 1.0).unwrap();
    close("its top pushed up", volume(&up), frustum(4.0, 1.5, 5.0));
    let down = push_face("down", &stub, top, -1.0).unwrap();
    close("its top pushed down", volume(&down), frustum(4.0, 2.5, 3.0));

    // A plate with a countersunk hole: its top has the cone at a hole in
    // its outline, and a tool between two outlines with holes in them is
    // not made yet. That is said, and nothing is built.
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [20.0, 20.0, 6.0]);
    let sink = turned(
        "sink",
        10.0,
        10.0,
        &[
            [0.0, -1.0],
            [2.0, -1.0],
            [2.0, 4.0],
            [4.0, 6.0],
            [4.0, 7.0],
            [0.0, 7.0],
        ],
    );
    let sunk = cut(&plate, &sink);
    close(
        "a countersunk plate",
        volume(&sunk),
        2400.0 - PI * 4.0 * 4.0 - frustum(2.0, 4.0, 2.0),
    );
    refused(
        "a countersunk plate's top, pushed up",
        push_face("up", &sunk, face(&sunk, "plate:cap.end"), 1.0),
        "a loft profile cannot have holes yet",
    );

    // A plate with a bowl in its top, part of a ball: the bowl's wall
    // leans by a different amount at every height, and is no cone.
    let ball = {
        let mut sk = Sketch::new(Tolerance::default());
        for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -5.0), ("n", 0.0, 5.0)] {
            sk.add_point(p, x, y).unwrap();
        }
        sk.add_arc("round", "o", "s", "n").unwrap();
        sk.add_line("axis", "n", "s").unwrap();
        let frame = Frame3::new(Point3::new(10.0, 10.0, 8.0), -Vec3::Y, Vec3::X).unwrap();
        revolve("ball", "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap()
    };
    let bowl = cut(&plate, &ball);
    refused(
        "a top with a bowl in it, pushed up",
        push_face("up", &bowl, face(&bowl, "plate:cap.end"), 1.0),
        "is round and does not stand square to",
    );
}

/// A pocket is deleted by its floor, filled to its mouth: one level,
/// which is the mouth only if the face the pocket opens in is flat and
/// level with the floor.
#[test]
fn a_pocket_is_filled_to_a_flat_mouth_and_no_other() {
    let pocket = cuboid("pocket", [7.0, 7.0, 6.0], [13.0, 13.0, 20.0]);
    let block = cuboid("block", [0.0, 0.0, 0.0], [20.0, 20.0, 12.0]);
    let flat = cut(&block, &pocket);
    close("a pocket in a flat top", volume(&flat), 4800.0 - 36.0 * 6.0);
    let filled = remove_face("gone", &flat, face(&flat, "pocket:cap.start")).unwrap();
    close("deleted by its floor", volume(&filled), 4800.0);

    // The same block with its top rounded over, a cylinder of radius 30
    // along y with its crest at 12, and the pocket in the crest: each
    // wall's corners are at one height, and the top rises between them.
    let tall = cuboid("block", [0.0, 0.0, 0.0], [20.0, 20.0, 14.0]);
    let over = rod(
        "over",
        Point3::new(10.0, -5.0, -18.0),
        Vec3::Y,
        Vec3::X,
        30.0,
        30.0,
    );
    let rounded = boolean(&tall, &over, BooleanOp::Intersect)
        .unwrap()
        .unwrap();
    let with = cut(&rounded, &pocket);
    refused(
        "a pocket in a rounded top, by its floor",
        remove_face("gone", &with, face(&with, "pocket:cap.start")),
        "is not the floor of a pocket or the top of a boss",
    );
}

/// A whole round hole or boss is deleted, and its wall pushed, level
/// with the faces it ends on: which must be flat and square to its axis.
#[test]
fn a_round_hole_or_boss_ends_on_flat_faces_square_to_it_or_is_left_alone() {
    // A boss of radius 1 on a plate: deleted, and its wall pushed out by
    // 0.5.
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [20.0, 20.0, 6.0]);
    let boss = rod(
        "boss",
        Point3::new(10.0, 10.0, 6.0),
        Vec3::Z,
        Vec3::X,
        1.0,
        3.0,
    );
    let on_plate = boolean(&plate, &boss, BooleanOp::Union).unwrap().unwrap();
    let wall = face(&on_plate, "boss:side(s:c)");
    close(
        "a boss on a plate, deleted",
        volume(&remove_face("gone", &on_plate, wall).unwrap()),
        2400.0,
    );
    close(
        "a boss on a plate, its wall pushed out",
        volume(&push_face("fatter", &on_plate, wall, 0.5).unwrap()),
        2400.0 + PI * 2.25 * 3.0,
    );

    // A hole of radius 1 through a ball of radius 5, along the ball's own
    // axis: it ends on the ball in a circle each way, and filling it
    // level with those circles would leave two flats on the ball.
    let ball = {
        let mut sk = Sketch::new(Tolerance::default());
        for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -5.0), ("n", 0.0, 5.0)] {
            sk.add_point(p, x, y).unwrap();
        }
        sk.add_arc("round", "o", "s", "n").unwrap();
        sk.add_line("axis", "n", "s").unwrap();
        let frame = Frame3::new(Point3::ORIGIN, -Vec3::Y, Vec3::X).unwrap();
        revolve("ball", "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap()
    };
    let bore = rod(
        "bore",
        Point3::new(0.0, 0.0, -7.0),
        Vec3::Z,
        Vec3::X,
        1.0,
        14.0,
    );
    let bead = cut(&ball, &bore);
    let wall = face(&bead, "bore:side(s:c)");
    refused(
        "a hole through a ball, deleted",
        remove_face("gone", &bead, wall),
        "which is not a flat face square to its axis",
    );
    refused(
        "a hole through a ball, its wall pushed",
        push_face("narrower", &bead, wall, 0.25),
        "which is not a flat face square to its axis",
    );
}

/// A round is run all the way round a rim, and the rim must go all the
/// way round.
#[test]
fn a_rim_is_rounded_only_where_it_is_whole() {
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [20.0, 20.0, 6.0]);
    let hole = rod(
        "bore",
        Point3::new(10.0, 10.0, 0.0),
        Vec3::Z,
        Vec3::X,
        3.0,
        6.0,
    );
    let bored = cut(&plate, &hole);
    let rims = |b: &Body| -> Vec<_> {
        b.edge_ids()
            .filter(|&e| {
                let edge = b.edge(e);
                let at_top = (b.vertex(edge.start()).point().z - 6.0).abs() < 1e-9;
                let round = matches!(b.curve(edge.curve()), Curve::Circle(_));
                let wall = edge.coedges().iter().any(|&c| {
                    let f = b.loop_(b.coedge(c).owner()).face();
                    matches!(b.surface(b.face(f).surface()), Surface::Cylinder(_))
                });
                at_top && round && wall
            })
            .collect()
    };
    // By Pappus: a quarter-unit square less a quarter circle of radius
    // 0.5, the square's middle 3.25 from the axis and the quarter
    // circle's 3.5 - 2 / (3 pi).
    let rim = 2.0 * PI * (0.25 * 3.25 - (PI / 16.0) * (3.5 - 2.0 / (3.0 * PI)));
    let whole = blend("soft", &bored, &rims(&bored), Blend::Fillet(0.5)).unwrap();
    close(
        "a whole rim rounded",
        volume(&whole),
        2400.0 - PI * 54.0 - rim,
    );

    // A slot through the hole takes two stretches of its rim away.
    let slit = cuboid("slit", [9.0, 5.0, 0.0], [11.0, 15.0, 6.0]);
    let slotted = cut(&bored, &slit);
    let part = rims(&slotted);
    assert!(!part.is_empty());
    match blend("soft", &slotted, &part[..1], Blend::Fillet(0.5)) {
        Err(BlendError::Part(_)) => {}
        Err(e) => panic!("a rim in pieces: {e}"),
        Ok(b) => panic!("a rim in pieces: built, {}", volume(&b)),
    }
}
