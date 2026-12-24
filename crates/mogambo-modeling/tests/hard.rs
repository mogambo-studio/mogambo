//! The problems solid modellers are known to struggle with, worked through
//! on purpose (the hard-problems section of `docs/parity.md`).
//!
//! Every case has a figure worked out by hand, and one rule: the answer is
//! right, or the operation is refused with a reason. A wrong figure, or a
//! body that does not check, fails the test whatever else passes. How many
//! of a set are answered and how many refused is printed, and the count
//! answered may not fall.

use mogambo_math::{Frame3, Point3, Tolerance, Vec3, scalar, scalar::PI};
use mogambo_modeling::{BooleanOp, boolean, extrude, mass_properties};
use mogambo_sketch::Sketch;
use mogambo_testkit::Rng;
use mogambo_topology::Body;

/// A box from `lo` to `hi`, made by the feature `id`.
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

/// A cylinder of radius `r` along `axis` from `from`, `length` long.
fn rod(id: &str, from: Point3, axis: Vec3, r: f64, length: f64) -> Body {
    let mut sk = Sketch::new(Tolerance::default());
    sk.add_point("o", 0.0, 0.0).unwrap();
    sk.add_circle("c", "o", r).unwrap();
    let x = if axis.cross(Vec3::X).norm() > 0.5 {
        Vec3::X
    } else {
        Vec3::Y
    };
    extrude(id, "s", &sk, Frame3::new(from, axis, x).unwrap(), length).unwrap()
}

/// How a set of cases came out.
#[derive(Default)]
struct Tally {
    right: usize,
    refused: Vec<String>,
    wrong: Vec<String>,
}

impl Tally {
    /// One boolean whose result should enclose `want`, or any of `also`,
    /// figures that are as right within the model's resolution.
    fn boolean(&mut self, what: &str, a: &Body, b: &Body, op: BooleanOp, want: f64, also: &[f64]) {
        match boolean(a, b, op) {
            Err(e) => self.refused.push(format!("{what}: {e}")),
            Ok(body) => {
                let got = match &body {
                    None => 0.0,
                    Some(body) => match mass_properties(body) {
                        Ok(mp) => mp.volume,
                        Err(e) => {
                            self.wrong
                                .push(format!("{what}: made a body that cannot be measured: {e}"));
                            return;
                        }
                    },
                };
                // A part in a thousand million of the figure itself, however
                // small it is, and a rounding's worth beside the bodies'
                // own size for a figure that should be nothing.
                let near = |w: f64| (got - w).abs() <= 1e-9 * w.abs() + 1e-11;
                if near(want) || also.iter().any(|&w| near(w)) {
                    self.right += 1;
                } else {
                    self.wrong.push(format!("{what}: {got} and not {want}"));
                }
            }
        }
    }

    /// Prints the tally, and fails on any wrong answer or on fewer right
    /// than `at_least`.
    fn settle(&self, set: &str, at_least: usize) {
        let total = self.right + self.refused.len() + self.wrong.len();
        println!(
            "{set}: {} of {total} right, {} refused, {} wrong",
            self.right,
            self.refused.len(),
            self.wrong.len()
        );
        let mut reasons: Vec<&str> = self
            .refused
            .iter()
            .map(|r| r.split_once(": ").map_or(r.as_str(), |x| x.1))
            .collect();
        reasons.sort_unstable();
        reasons.dedup();
        for r in reasons.iter().take(12) {
            println!("  refused: {r}");
        }
        for r in self
            .refused
            .iter()
            .take(if std::env::var_os("MOGAMBO_HARD_ALL").is_some() {
                usize::MAX
            } else {
                6
            })
        {
            println!("  e.g. {r}");
        }
        assert!(
            self.wrong.is_empty(),
            "{set}: wrong answers:\n{}",
            self.wrong.join("\n")
        );
        assert!(
            self.right >= at_least,
            "{set}: {} right, where {at_least} were before",
            self.right
        );
    }
}

/// Boxes with corners on a coarse grid, so that pair after pair share
/// faces, parts of faces, edges and corners: the coincident and
/// overlapping faces a modeller must not trip on. Volumes are by the
/// overlap of the boxes, side by side.
#[test]
fn coincident_and_overlapping_faces() {
    let mut rng = Rng::new(0x00C0_1DCE);
    let mut tally = Tally::default();
    let corner = |rng: &mut Rng| -> ([f64; 3], [f64; 3]) {
        let mut lo = [0.0; 3];
        let mut hi = [0.0; 3];
        for k in 0..3 {
            let a = rng.index(5) as f64;
            let b = a + 1.0 + rng.index(3) as f64;
            lo[k] = a;
            hi[k] = b;
        }
        (lo, hi)
    };
    for case in 0..120 {
        let (alo, ahi) = corner(&mut rng);
        let (blo, bhi) = corner(&mut rng);
        let size = |lo: [f64; 3], hi: [f64; 3]| (0..3).map(|k| hi[k] - lo[k]).product::<f64>();
        let shared: f64 = (0..3)
            .map(|k| (ahi[k].min(bhi[k]) - alo[k].max(blo[k])).max(0.0))
            .product();
        let (va, vb) = (size(alo, ahi), size(blo, bhi));
        let (a, b) = (cuboid("a", alo, ahi), cuboid("b", blo, bhi));
        let what = format!("{case}: {alo:?}-{ahi:?} with {blo:?}-{bhi:?}");
        tally.boolean(
            &format!("{what} joined"),
            &a,
            &b,
            BooleanOp::Union,
            va + vb - shared,
            &[],
        );
        tally.boolean(
            &format!("{what} cut"),
            &a,
            &b,
            BooleanOp::Subtract,
            va - shared,
            &[],
        );
        tally.boolean(
            &format!("{what} common"),
            &a,
            &b,
            BooleanOp::Intersect,
            shared,
            &[],
        );
    }
    tally.settle("coincident and overlapping faces", 351);
}

/// The area of the piece of a circle of radius `r` cut off by a line
/// `depth` in from its edge: half of `r^2 (x - sin x)`, `x` the angle the
/// piece spans at the centre.
///
/// The form usually written, `r^2 acos(d / r) - d sqrt(r^2 - d^2)` with
/// `d = r - depth`, is a difference of two nearly equal numbers when the
/// piece is shallow, and for a dip of 0.0002 in a radius of 5 it is out
/// by three parts in a thousand million. (Found by this very test, which
/// called the modeller wrong; worked to fifty digits, the modeller was
/// right to two parts in a million million.) So the angle is taken from
/// the half-chord, and `x - sin x` from its series while `x` is small.
fn segment(r: f64, depth: f64) -> f64 {
    if depth <= 0.0 {
        return 0.0;
    }
    let x = 4.0 * scalar::asin(scalar::sqrt(depth / (2.0 * r)));
    let lens = if x < 0.5 {
        // x^3/3! - x^5/5! + x^7/7! - ...
        let mut term = x * x * x / 6.0;
        let mut sum = 0.0;
        for k in 1..8 {
            sum += term;
            term *= -x * x / (f64::from(2 * k + 2) * f64::from(2 * k + 3));
        }
        sum
    } else {
        x - scalar::sin(x)
    };
    r * r * lens / 2.0
}

/// A cylinder dipping into a block's flat side by less and less, down to
/// touching and to clear of it: what is common is a sliver of circle, of
/// a known area, times the block's height.
#[test]
fn tangent_and_nearly_tangent_cuts() {
    let mut tally = Tally::default();
    let block = cuboid("a", [-10.0, -10.0, 0.0], [10.0, 0.0, 4.0]);
    let (r, tall) = (5.0, 6.0);
    for depth in [
        1.0, 1e-1, 1e-2, 1e-3, 1e-4, 3e-5, 1e-5, 3e-6, 0.0, -1e-6, -1e-5, -1e-4, -1e-2,
    ] {
        let pin = rod("b", Point3::new(0.0, r - depth, -1.0), Vec3::Z, r, tall);
        let common = segment(r, depth) * 4.0;
        // Within the resolution of the model, touching and just not
        // touching are the same thing.
        let also: &[f64] = if depth.abs() <= 1e-4 { &[0.0] } else { &[] };
        let add = |v: f64| also.iter().map(|w| w + v).collect::<Vec<_>>();
        let what = format!("in by {depth}");
        tally.boolean(
            &format!("{what} common"),
            &block,
            &pin,
            BooleanOp::Intersect,
            common,
            also,
        );
        tally.boolean(
            &format!("{what} cut"),
            &block,
            &pin,
            BooleanOp::Subtract,
            800.0 - common,
            &add(800.0),
        );
        let both = 800.0 + PI * r * r * tall;
        tally.boolean(
            &format!("{what} joined"),
            &block,
            &pin,
            BooleanOp::Union,
            both - common,
            &add(both),
        );
    }
    // Two cylinders of one radius crossing square: their walls touch at
    // two points, and what is common is Steinmetz's solid, 16 r^3 / 3.
    let (r, half) = (3.0, 10.0);
    let up = rod("a", Point3::new(0.0, 0.0, -half), Vec3::Z, r, 2.0 * half);
    let along = rod("b", Point3::new(-half, 0.0, 0.0), Vec3::X, r, 2.0 * half);
    let common = 16.0 * r * r * r / 3.0;
    let each = PI * r * r * 2.0 * half;
    tally.boolean(
        "equal cylinders common",
        &up,
        &along,
        BooleanOp::Intersect,
        common,
        &[],
    );
    tally.boolean(
        "equal cylinders joined",
        &up,
        &along,
        BooleanOp::Union,
        2.0 * each - common,
        &[],
    );
    tally.boolean(
        "equal cylinders cut",
        &up,
        &along,
        BooleanOp::Subtract,
        each - common,
        &[],
    );
    tally.settle("tangent and nearly tangent", 34);
}

/// Cuts that leave less and less: a slab down to the model's resolution
/// and under it, and a cup with walls as thin.
#[test]
fn slivers() {
    let mut tally = Tally::default();
    let block = cuboid("a", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    for t in [1.0, 1e-1, 1e-2, 1e-3, 1e-4, 3e-5, 1e-5, 3e-6, 1e-6] {
        // Below the resolution a slab that thin is nothing.
        let also: &[f64] = if t <= 1e-4 { &[0.0] } else { &[] };
        let tool = cuboid("b", [t, -1.0, -1.0], [11.0, 11.0, 11.0]);
        tally.boolean(
            &format!("slab {t} thick"),
            &block,
            &tool,
            BooleanOp::Subtract,
            100.0 * t,
            also,
        );
        let tool = cuboid("b", [t, t, t], [10.0 - t, 10.0 - t, 11.0]);
        let inside = (10.0 - 2.0 * t) * (10.0 - 2.0 * t) * (10.0 - t);
        tally.boolean(
            &format!("cup with walls {t} thick"),
            &block,
            &tool,
            BooleanOp::Subtract,
            1000.0 - inside,
            also,
        );
        // A sliver of a face: a step that low across the top.
        let tool = cuboid("b", [5.0, -1.0, 10.0 - t], [11.0, 11.0, 11.0]);
        tally.boolean(
            &format!("step {t} high"),
            &block,
            &tool,
            BooleanOp::Subtract,
            1000.0 - 50.0 * t,
            &[1000.0][..usize::from(t <= 1e-4)],
        );
    }
    tally.settle("slivers", 27);
}

/// A box from `lo` to `hi` in the coordinates of `frame`, in `tol`.
fn cuboid_in(id: &str, tol: Tolerance, frame: Frame3, lo: [f64; 3], hi: [f64; 3]) -> Body {
    let mut sk = Sketch::new(tol);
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

/// What counts as touching is ten times the resolution, and the
/// resolution is a length, 10 nm, the same in every document: only the
/// number that stands for it changes with the unit. So the cylinder
/// dipping into the block is answered, or taken to be touching, at the
/// same real depths whether the part is written in millimetres or in
/// micrometres, where every number is a thousand times larger.
#[test]
fn what_counts_as_touching_is_a_length_not_a_number() {
    use mogambo_math::LengthUnit;
    let mut tally = Tally::default();
    for (unit, per_mm) in [
        (LengthUnit::Millimetre, 1.0),
        (LengthUnit::Micrometre, 1000.0),
    ] {
        let tol = Tolerance::for_unit(unit);
        let s = per_mm;
        let block = cuboid_in(
            "a",
            tol,
            Frame3::WORLD,
            [-10.0 * s, -10.0 * s, 0.0],
            [10.0 * s, 0.0, 4.0 * s],
        );
        let r = 5.0 * s;
        // In millimetres: 0.0002 is answered, being twenty times the
        // resolution; 0.00005 is within ten times and is touching.
        for (depth_mm, answered) in [(2e-4, true), (5e-5, false)] {
            let depth = depth_mm * s;
            let mut sk = Sketch::new(tol);
            sk.add_point("o", 0.0, r - depth).unwrap();
            sk.add_circle("c", "o", r).unwrap();
            let from = Frame3::new(Point3::new(0.0, 0.0, -s), Vec3::Z, Vec3::X).unwrap();
            let pin = extrude("b", "s", &sk, from, 6.0 * s).unwrap();
            let common = segment(r, depth) * 4.0 * s;
            let want = if answered { common } else { 0.0 };
            tally.boolean(
                &format!("{unit:?} in by {depth_mm} mm"),
                &block,
                &pin,
                BooleanOp::Intersect,
                want,
                &[],
            );
        }
    }
    tally.settle("touching is a length", 4);
}

/// A face that is nowhere quite on another, and nowhere clear of it: two
/// flat sides back to back, one leaning from the other by a hundred
/// thousandth of a turn's worth, so that they are within what counts as
/// touching except at their far corners. No point of either says whether
/// it is inside or outside the other body, and the boolean says so; it
/// does not guess.
#[test]
fn a_face_neither_on_another_nor_clear_of_it_is_refused() {
    let tol = Tolerance::default();
    let block = cuboid("a", [-10.0, -10.0, 0.0], [10.0, 0.0, 4.0]);
    let lean = 1.01e-5;
    let (sin, cos) = scalar::sin_cos(lean);
    let leaning = Frame3::new(Point3::ORIGIN, Vec3::Z, Vec3::new(cos, sin, 0.0)).unwrap();
    let other = cuboid_in("b", tol, leaning, [-10.0, 0.0, 0.0], [10.0, 10.0, 4.0]);
    for op in [BooleanOp::Union, BooleanOp::Intersect, BooleanOp::Subtract] {
        let refusal = boolean(&block, &other, op)
            .expect_err("no point of the face says which side it is on")
            .to_string();
        assert_eq!(
            refusal,
            "the boolean could not find a point of a piece of face a:side(s:l3) clear of the other body's faces"
        );
    }
}
