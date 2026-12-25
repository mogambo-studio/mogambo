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

fn sq(x: f64) -> f64 {
    x * x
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

    // The same bowl half a ball deep, its middle level with the top: at
    // the rim its wall stands square to the top, and curves away from
    // there all the same. Nothing leans at the edge, and the push once
    // took that for a wall that stands square and carried it straight
    // up.
    let half = {
        let mut sk = Sketch::new(Tolerance::default());
        for (p, x, y) in [("o", 0.0, 0.0), ("s", 0.0, -5.0), ("n", 0.0, 5.0)] {
            sk.add_point(p, x, y).unwrap();
        }
        sk.add_arc("round", "o", "s", "n").unwrap();
        sk.add_line("axis", "n", "s").unwrap();
        let frame = Frame3::new(Point3::new(10.0, 10.0, 6.0), -Vec3::Y, Vec3::X).unwrap();
        revolve("ball", "s", &sk, frame, [0.0, 0.0], [0.0, 1.0], 360.0).unwrap()
    };
    let basin = cut(&plate, &half);
    // Half a ball of radius 5 out of a plate 20 by 20 by 6.
    close(
        "a top with half a ball out of it",
        volume(&basin),
        2400.0 - 2.0 * PI * 125.0 / 3.0,
    );
    refused(
        "a top with half a ball out of it, pushed up",
        push_face("up", &basin, face(&basin, "plate:cap.end"), 1.0),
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

/// How near another edge comes to the one blended is worked out, not
/// looked for at places along it. A plate 500 by 300, turned a little,
/// and a hole of radius 100 whose rim comes within 0.3 of the top edge
/// of one long side: nearer than a round of 0.5 reaches. Gone along at 33
/// places the rim is never seen nearer than 0.78, the nearest place
/// falling half way between two of them; and the three places along the
/// edge where the blend's width is tried are all well clear of it.
#[test]
fn a_blend_s_reach_is_worked_out_and_not_sampled() {
    // The plate is turned by 5.625 degrees, half of one of the 32 steps
    // round the hole's rim, so that the rim's nearest place to the side
    // is half way between two of them.
    let (sin, cos) = mogambo_math::scalar::sin_cos(PI / 32.0);
    let corner = |along: f64, across: f64| [along * cos - across * sin, along * sin + across * cos];
    let mut sk = Sketch::new(Tolerance::default());
    for (p, [x, y]) in [
        ("a", corner(0.0, 0.0)),
        ("b", corner(500.0, 0.0)),
        ("c", corner(500.0, 300.0)),
        ("d", corner(0.0, 300.0)),
    ] {
        sk.add_point(p, x, y).unwrap();
    }
    for (l, a, b) in [
        ("l1", "a", "b"),
        ("l2", "b", "c"),
        ("l3", "c", "d"),
        ("l4", "d", "a"),
    ] {
        sk.add_line(l, a, b).unwrap();
    }
    let plate = extrude("plate", "s", &sk, Frame3::WORLD, 10.0).unwrap();
    // The hole: 100.3 in from the side, four tenths of the way along it.
    let [x, y] = corner(200.0, 100.3);
    let centre = Point3::new(x, y, 0.0);
    let hole = rod("bore", centre, Vec3::Z, Vec3::X, 100.0, 10.0);
    let bored = cut(&plate, &hole);
    close(
        "the plate with its hole",
        volume(&bored),
        10.0 * (500.0 * 300.0 - PI * 1e4),
    );
    // What going along the rim at 33 places would find: the nearest of
    // them to the side, which is more than the round reaches.
    let seen = (0..=32)
        .map(|k| {
            let (s, c) = mogambo_math::scalar::sin_cos(2.0 * PI * f64::from(k) / 32.0);
            let p = [centre.x + 100.0 * c, centre.y + 100.0 * s];
            // How far a point is from the side's line.
            cos * p[1] - sin * p[0]
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        seen > 0.5,
        "the rim is seen {seen} from the side, which a round of 0.5 reaches"
    );
    let edge = bored
        .edge_ids()
        .find(|&e| {
            let mut names: Vec<_> = bored
                .edge(e)
                .coedges()
                .iter()
                .map(|&c| {
                    let f = bored.loop_(bored.coedge(c).owner()).face();
                    bored.names().text(bored.face(f).name()).to_owned()
                })
                .collect();
            names.sort();
            names == ["plate:cap.end", "plate:side(s:l1)"]
        })
        .expect("the side's top edge");
    match blend("soft", &bored, &[edge], Blend::Fillet(0.5)) {
        Err(BlendError::TooWide(_, face, _)) => assert_eq!(face, "plate:cap.end"),
        Err(e) => panic!("a round that reaches the hole: {e}"),
        Ok(b) => panic!("a round that reaches the hole: built, {}", volume(&b)),
    }
    // And a round that does not reach it, 0.25, is made: a quarter of a
    // square of that side less a quarter circle, along the side.
    let small = blend("soft", &bored, &[edge], Blend::Fillet(0.25)).unwrap();
    close(
        "a round that stops short of the hole",
        volume(&small),
        volume(&bored) - (1.0 - PI / 4.0) * 0.0625 * 500.0,
    );
}

/// A cup whose wall folds back at its rim: the spline through (0, 0), a
/// point far up, and (0, 6), turned about the line through its ends. Up
/// one side of the wall and down the other the surface runs beside
/// itself, and at the rim the two sides meet.
///
/// The measure of it once never ended: the length of an edge was halved
/// forty deep on every side, where it would not settle. And when it
/// ended it was out by 3.15 in 82.4, saying it was out by 0.13: each
/// point of an edge was placed on the face at the nearest point of the
/// whole face, which near the rim is on the other side of the fold, so a
/// band of the wall either side of the rim was never summed.
///
/// By hand: the spline is a natural cubic over the two chords, x and y
/// each a cubic of the distance along; what it encloses, turned, is pi
/// times the sum of x^2 dy round it, and its skin 2 pi times the sum of
/// x ds, both by Simpson's rule.
#[test]
fn a_cup_that_folds_back_at_its_rim_is_measured() {
    // The first two do not fold: their walls lean apart all the way.
    for top in [
        [3.0, 3.0],
        [3.0, 12.0],
        [3.0, 36.0],
        [3.0, 100.0],
        [3.0, 360.0],
        [30.0, 360.0],
        [3.0, -50.0],
    ] {
        let points = [[0.0, 0.0], top, [0.0, 6.0]];
        let chord = |a: [f64; 2], b: [f64; 2]| (sq(b[0] - a[0]) + sq(b[1] - a[1])).sqrt();
        let (h1, h2) = (chord(points[0], points[1]), chord(points[1], points[2]));
        // One coordinate of the spline and its slope, on each chord.
        let cubic = |c: usize| {
            let (p0, p1, p2) = (points[0][c], points[1][c], points[2][c]);
            let bend = 6.0 * ((p2 - p1) / h2 - (p1 - p0) / h1) / (2.0 * (h1 + h2));
            move |second: bool, t: f64| -> (f64, f64) {
                if second {
                    let r = h2 - t;
                    (
                        p1 * r / h2 + p2 * t / h2 + bend * r * r * r / (6.0 * h2)
                            - bend * h2 * r / 6.0,
                        (p2 - p1) / h2 - bend * r * r / (2.0 * h2) + bend * h2 / 6.0,
                    )
                } else {
                    (
                        p0 * (h1 - t) / h1 + p1 * t / h1 + bend * t * t * t / (6.0 * h1)
                            - bend * h1 * t / 6.0,
                        (p1 - p0) / h1 + bend * t * t / (2.0 * h1) - bend * h1 / 6.0,
                    )
                }
            }
        };
        let (x, y) = (cubic(0), cubic(1));
        let simpson = |f: &dyn Fn(f64) -> f64, to: f64| {
            let n = 40_000;
            let h = to / f64::from(n);
            let mut sum = f(0.0) + f(to);
            for k in 1..n {
                sum += f(f64::from(k) * h) * if k % 2 == 1 { 4.0 } else { 2.0 };
            }
            sum * h / 3.0
        };
        let mut enclosed = 0.0;
        let mut skin = 0.0;
        for (second, length) in [(false, h1), (true, h2)] {
            enclosed += simpson(&|t| sq(x(second, t).0) * y(second, t).1, length);
            skin += simpson(
                &|t| x(second, t).0.abs() * (sq(x(second, t).1) + sq(y(second, t).1)).sqrt(),
                length,
            );
        }
        let (by_hand, skin) = (PI * enclosed.abs(), 2.0 * PI * skin);

        let mut sk = Sketch::new(Tolerance::default());
        for (p, [px, py]) in [("a", points[0]), ("b", points[1]), ("c", points[2])] {
            sk.add_point(p, px, py).unwrap();
        }
        sk.add_line("ca", "c", "a").unwrap();
        sk.add_spline("bulge", &["a", "b", "c"], false).unwrap();
        let cup = revolve(
            "part",
            "s",
            &sk,
            Frame3::WORLD,
            [0.0, 0.0],
            [0.0, 1.0],
            360.0,
        )
        .unwrap();
        let m = mass_properties(&cup).unwrap();
        assert!(
            (m.volume - by_hand).abs() <= 1e-9 * by_hand,
            "through {top:?}: volume {}, not {by_hand}",
            m.volume
        );
        // The area is a sum of roots, which settles as far as it is
        // given work to; what it says it may be out by must cover what
        // it is out by.
        assert!(
            (m.area - skin).abs() <= m.area_error + 1e-9 * skin,
            "through {top:?}: area {} is {:e} from {skin} and says it may be {:e} out",
            m.area,
            (m.area - skin).abs(),
            m.area_error
        );
        // And what it says is no more than such a body warrants. Cups
        // that were right to their last figure once said they might be
        // out by several times their volume: the allowance for an edge
        // off its face had measured how far each edge was from the
        // other side of the fold.
        assert!(
            m.volume_error <= 1e-9 * by_hand && m.area_error <= 1e-2 * skin,
            "through {top:?}: said to be out by {:e} in {by_hand} and {:e} in {skin}",
            m.volume_error,
            m.area_error
        );
    }
}

/// The face of `body` that the point `p` lies within.
fn face_at(body: &Body, p: Point3) -> FaceId {
    body.face_ids()
        .find(|&f| {
            matches!(
                mogambo_modeling::point_on_face(body, f, p),
                Ok((away, mogambo_modeling::OnFace::Inside)) if away <= 1e-9
            )
        })
        .unwrap_or_else(|| panic!("no face at {p:?}"))
}

/// The area of a circle of radius `r` between two heights, `from` and
/// `to`, measured from a level that the circle's centre stands `high`
/// above: the integral of twice the half width, sqrt(r^2 - t^2), whose
/// antiderivative is t sqrt(r^2 - t^2) + r^2 asin(t / r).
fn band(r: f64, high: f64, from: f64, to: f64) -> f64 {
    let f =
        |t: f64| t * (r * r - t * t).max(0.0).sqrt() + r * r * mogambo_math::scalar::asin(t / r);
    f(to - high) - f(from - high)
}

/// A round wall that lies along a pushed face is carried on as the
/// cylinder it is. Each figure is the body before, more or less what the
/// face sweeps: its own width less the part of the circle on its side,
/// between the two heights, over the body's length.
#[test]
fn a_round_wall_along_a_pushed_face_is_carried_on_as_a_cylinder() {
    let plate = cuboid("plate", [0.0, 0.0, 0.0], [40.0, 20.0, 10.0]);
    let r = 3.0;
    // A groove across the top, along y at x = 20, its axis `high` above
    // the top: shallow, half a circle, and more than half.
    for high in [1.0, 0.0, -1.0] {
        let groove = rod(
            "groove",
            Point3::new(20.0, -1.0, 10.0 + high),
            Vec3::Y,
            Vec3::X,
            r,
            22.0,
        );
        let body = cut(&plate, &groove);
        let before = 8000.0 - 20.0 * band(r, high, -r + high, 0.0);
        close(
            &format!("a groove with its axis {high} above the top"),
            volume(&body),
            before,
        );
        let left = |b: &Body, z: f64| face_at(b, Point3::new(5.0, 10.0, z));
        let right = |b: &Body, z: f64| face_at(b, Point3::new(35.0, 10.0, z));
        // One side of the top pushed up, then the other: each sweeps its
        // 20 less half the circle between the heights.
        let h = 0.5 * (high + r);
        let side = 20.0 * (20.0 * h - 0.5 * band(r, high, 0.0, h));
        let one = push_face("up", &body, left(&body, 10.0), h).unwrap();
        close(
            &format!("{high}: one side up {h}"),
            volume(&one),
            before + side,
        );
        let both = push_face("up2", &one, right(&one, 10.0), h).unwrap();
        close(
            &format!("{high}: both sides up {h}"),
            volume(&both),
            before + 2.0 * side,
        );
        // And down, to half the groove's depth.
        let h = 0.5 * (r - high);
        let side = 20.0 * (20.0 * h - 0.5 * band(r, high, -h, 0.0));
        let one = push_face("down", &body, left(&body, 10.0), -h).unwrap();
        close(
            &format!("{high}: one side down {h}"),
            volume(&one),
            before - side,
        );
        // Past where the cylinder ends, up or down, there is no wall to
        // carry on.
        for too_far in [high + r + 0.5, -(r - high + 0.5)] {
            refused(
                &format!("{high}: one side pushed {too_far}"),
                push_face("far", &body, left(&body, 10.0), too_far),
                "is round, and does not go as far as",
            );
        }
    }

    // A bar of radius 5 along y with a flat on it, 3 above its axis.
    let bar = rod(
        "bar",
        Point3::new(0.0, 0.0, 0.0),
        Vec3::Y,
        Vec3::X,
        5.0,
        20.0,
    );
    let keep = cuboid("keep", [-6.0, -1.0, -6.0], [6.0, 21.0, 3.0]);
    let flat = boolean(&bar, &keep, BooleanOp::Intersect).unwrap().unwrap();
    let before = 20.0 * (PI * 25.0 - band(5.0, -3.0, 0.0, 2.0));
    close("a bar with a flat on it", volume(&flat), before);
    let top = |b: &Body, z: f64| face_at(b, Point3::new(0.0, 10.0, z));
    let out = push_face("out", &flat, top(&flat, 3.0), 1.0).unwrap();
    close(
        "the flat pushed out 1",
        volume(&out),
        before + 20.0 * band(5.0, -3.0, 0.0, 1.0),
    );
    let inn = push_face("in", &flat, top(&flat, 3.0), -1.0).unwrap();
    close(
        "the flat pushed in 1",
        volume(&inn),
        before - 20.0 * band(5.0, -3.0, -1.0, 0.0),
    );
    refused(
        "the flat pushed out past the bar",
        push_face("far", &flat, top(&flat, 3.0), 2.5),
        "is round, and does not go as far as",
    );

    // A groove that stops short, from y = 5 to 15: the top is one face
    // round it, and the flat ends of the groove are carried on with the
    // round wall between them. The whole top sweeps its 40 by 20 less
    // the circle between the heights over the groove's own length, 10.
    for high in [1.0, 0.0, -1.0] {
        let short = rod(
            "groove",
            Point3::new(20.0, 5.0, 10.0 + high),
            Vec3::Y,
            Vec3::X,
            r,
            10.0,
        );
        let body = cut(&plate, &short);
        let before = 8000.0 - 10.0 * band(r, high, -r + high, 0.0);
        close(
            &format!("a short groove, axis {high} above the top"),
            volume(&body),
            before,
        );
        let top = face_at(&body, Point3::new(5.0, 10.0, 10.0));
        let h = 0.5 * (high + r);
        let up = push_face("up", &body, top, h).unwrap();
        close(
            &format!("short groove {high}: the top up {h}"),
            volume(&up),
            before + 800.0 * h - 10.0 * band(r, high, 0.0, h),
        );
        let h = 0.5 * (r - high);
        let down = push_face("down", &body, top, -h).unwrap();
        close(
            &format!("short groove {high}: the top down {h}"),
            volume(&down),
            before - 800.0 * h + 10.0 * band(r, high, -h, 0.0),
        );
    }

    // A block 20 by 20 by 10 with one side rounded over: a bar of radius
    // 5 along that side, its axis 3 below the top, and all of it cut off
    // level with the top. The top is one face, flat from the far side
    // to 4 past the axis, with the round wall along one edge only: half
    // the circle's band goes with it, and nothing on the block's side of
    // the axis is touched.
    let block = cuboid("block", [0.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let side = rod(
        "side",
        Point3::new(20.0, 0.0, 7.0),
        Vec3::Y,
        Vec3::X,
        5.0,
        20.0,
    );
    let level = cuboid("level", [-1.0, -1.0, -1.0], [26.0, 21.0, 10.0]);
    let rounded = boolean(
        &boolean(&block, &side, BooleanOp::Union).unwrap().unwrap(),
        &level,
        BooleanOp::Intersect,
    )
    .unwrap()
    .unwrap();
    let before = 4000.0 + 20.0 * (12.5 * PI - 0.5 * band(5.0, -3.0, 0.0, 2.0));
    close("a block with a side rounded over", volume(&rounded), before);
    let top = face_at(&rounded, Point3::new(5.0, 10.0, 10.0));
    let up = push_face("up", &rounded, top, 1.0).unwrap();
    close(
        "its top pushed up 1",
        volume(&up),
        before + 20.0 * (20.0 + 0.5 * band(5.0, -3.0, 0.0, 1.0)),
    );
    let down = push_face("down", &rounded, top, -1.0).unwrap();
    close(
        "its top pushed down 1",
        volume(&down),
        before - 20.0 * (20.0 + 0.5 * band(5.0, -3.0, -1.0, 0.0)),
    );

    // A rod lying on a plate, sunk 2 into its top: the top beside it
    // pushed up runs on round the rod.
    let lying = rod(
        "rod",
        Point3::new(20.0, 0.0, 11.0),
        Vec3::Y,
        Vec3::X,
        r,
        20.0,
    );
    let body = boolean(&plate, &lying, BooleanOp::Union).unwrap().unwrap();
    let before = 8000.0 + 20.0 * band(r, 1.0, 0.0, 4.0);
    close("a rod lying in a plate's top", volume(&body), before);
    let up = push_face(
        "up",
        &body,
        face_at(&body, Point3::new(5.0, 10.0, 10.0)),
        1.5,
    )
    .unwrap();
    close(
        "the top beside the rod pushed up 1.5",
        volume(&up),
        before + 20.0 * (20.0 * 1.5 - 0.5 * band(r, 1.0, 0.0, 1.5)),
    );
    let down = push_face(
        "down",
        &body,
        face_at(&body, Point3::new(5.0, 10.0, 10.0)),
        -1.0,
    )
    .unwrap();
    close(
        "the top beside the rod pushed down 1",
        volume(&down),
        before - 20.0 * (20.0 * 1.0 - 0.5 * band(r, 1.0, -1.0, 0.0)),
    );
}
