//! Direct edits on generated plates, each held to the same plate built
//! another way (record 0023).
//!
//! A plate with holes, slots, pockets and bosses on a grid, so that they
//! often overlap; then one direct edit. What the edit should leave is
//! known without it: deleting a hole, a pocket or a boss leaves the
//! plate that the document without that feature builds; pushing a side
//! out leaves the plate drawn that much wider; pushing the top up leaves
//! the plate that much thicker, its holes as deep as it is, its pockets'
//! floors and its bosses' tops where they were; pushing a hole's wall
//! leaves the hole drawn that much narrower or wider; and a round along
//! a corner or round a rim takes what a formula says. Those builds use
//! sketches, extrusions and booleans alone, none of the code an edit
//! runs.
//!
//! The rule is the one the hard problems are held to: right, or refused
//! with a reason. An edit that builds a body of another volume fails the
//! test whatever else passes. Set `MOGAMBO_FUZZ` for a longer run.

use mogambo_document::build;
use mogambo_testkit::Rng;

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n\n";
const PI: f64 = std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Hole,
    Slot,
    Pocket,
    Boss,
}

#[derive(Clone, Copy)]
struct Feature {
    kind: Kind,
    x: f64,
    y: f64,
    /// A radius, or half a rectangle's width.
    a: f64,
    /// Half a rectangle's length.
    b: f64,
}

impl Feature {
    /// Its footprint, and whether that comes within a unit of another's.
    fn reach(&self) -> [f64; 2] {
        match self.kind {
            Kind::Hole | Kind::Boss => [self.a, self.a],
            _ => [self.a, self.b],
        }
    }

    fn near(&self, other: &Feature) -> bool {
        let (p, q) = (self.reach(), other.reach());
        (self.x - other.x).abs() <= p[0] + q[0] + 1.0
            && (self.y - other.y).abs() <= p[1] + q[1] + 1.0
    }
}

struct Plate {
    w: f64,
    d: f64,
    h: f64,
    features: Vec<Feature>,
}

impl Plate {
    /// The document: the plate `wider` and `taller` than it is, without
    /// feature `without`, and with the hole `narrowed` by that much.
    fn text(
        &self,
        wider: f64,
        taller: f64,
        without: Option<usize>,
        narrowed: Option<(usize, f64)>,
    ) -> String {
        let (w, d, h) = (self.w + wider, self.d, self.h + taller);
        let mut out = format!(
            "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at ({w}, 0)\n  point c at ({w}, {d})\n  point d at (0, {d})\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude plate {{\n  sketch = base\n  distance = {h}\n}}\n\n"
        );
        let top = format!("plane(origin: (0, 0, {h}), normal: (0, 0, 1), x: (1, 0, 0))");
        for (i, f) in self.features.iter().enumerate() {
            if without == Some(i) {
                continue;
            }
            let round = |r: f64| {
                format!(
                    "  point o at ({}, {})\n  circle c centre o radius {r}\n",
                    f.x, f.y
                )
            };
            let square = format!(
                "  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n",
                f.x - f.a,
                f.y - f.b,
                f.x + f.a,
                f.y - f.b,
                f.x + f.a,
                f.y + f.b,
                f.x - f.a,
                f.y + f.b
            );
            let (on, shape, distance, operation) = match f.kind {
                Kind::Hole => {
                    let r = match narrowed {
                        Some((k, by)) if k == i => f.a - by,
                        _ => f.a,
                    };
                    ("xy".to_owned(), round(r), h, "cut")
                }
                Kind::Slot => ("xy".to_owned(), square, h, "cut"),
                // Half the plate deep as drawn, its floor staying where
                // it is when the top rises.
                Kind::Pocket => (top.clone(), square, -(self.h / 2.0 + taller), "cut"),
                // 4 high as drawn, its top staying where it is.
                Kind::Boss => (top.clone(), round(f.a), 4.0 - taller, "join"),
            };
            out += &format!(
                "sketch s{i} on {on} {{\n{shape}}}\n\nextrude f{i} {{\n  sketch = s{i}\n  distance = {distance}\n  operation = {operation}\n  body = plate\n}}\n\n"
            );
        }
        out
    }
}

fn volume(text: &str) -> Result<f64, String> {
    let report = build(&format!(
        "{text}expect volume(plate) = 1 within 100000000 %\n"
    ));
    match report.error {
        Some(e) => Err(e.message),
        None => Ok(report.expectations[0].actual.expect("measured")),
    }
}

#[test]
fn direct_edits_on_generated_plates_are_right_or_refused() {
    let cases: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let mut rng = Rng::new(0x0045_4449);
    let mut tally: std::collections::BTreeMap<&str, (usize, usize)> =
        std::collections::BTreeMap::new();
    let mut reasons: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut unbuilt = 0;
    for case in 0..cases {
        let h = 6.0 + 2.0 * rng.index(2) as f64;
        let mut plate = Plate {
            w: 60.0,
            d: 50.0,
            h,
            features: Vec::new(),
        };
        for _ in 0..1 + rng.index(4) {
            let kind = [Kind::Hole, Kind::Hole, Kind::Slot, Kind::Pocket, Kind::Boss][rng.index(5)];
            let (a, b) = match kind {
                Kind::Hole | Kind::Boss => (2.0 + rng.index(2) as f64, 0.0),
                _ => (1.0 + rng.index(3) as f64, 3.0 + rng.index(4) as f64),
            };
            plate.features.push(Feature {
                kind,
                // Clear of the plate's sides by more than any edit reaches.
                x: 14.0 + 2.0 * rng.index(17) as f64,
                y: 14.0 + 2.0 * rng.index(12) as f64,
                a,
                b,
            });
        }
        let doc = plate.text(0.0, 0.0, None, None);
        // Features that only touch can make a plate that is refused
        // as it is built, before any edit: that is no case here.
        let Ok(whole) = volume(&doc) else {
            unbuilt += 1;
            continue;
        };
        // Each edit: what it is called, the statement, and what it
        // should leave, or nothing if that is not known for this plate.
        let mut edits: Vec<(&str, String, Option<f64>)> = Vec::new();
        let rebuilt = |text: String| volume(&text).ok();
        let alone = |i: usize| {
            (0..plate.features.len()).all(|j| j == i || !plate.features[i].near(&plate.features[j]))
        };
        // A deletion takes away the pocket or the boss as the body has
        // it. Two pockets that overlap are one pocket there, with one
        // floor, and two bosses one boss: deleting it takes both, where
        // the document without one of them keeps the other. So those
        // are held to nothing.
        let its_own = |i: usize| {
            (0..plate.features.len()).all(|j| {
                j == i
                    || plate.features[j].kind != plate.features[i].kind
                    || !plate.features[i].near(&plate.features[j])
            })
        };
        for (i, f) in plate.features.iter().enumerate() {
            let without = rebuilt(plate.text(0.0, 0.0, Some(i), None));
            let without_its_own = its_own(i).then_some(without).flatten();
            match f.kind {
                Kind::Hole => {
                    edits.push((
                        "a hole deleted",
                        format!("delete gone {{\n  face = side(f{i}, c)\n}}\n\n"),
                        without_its_own,
                    ));
                    for by in [0.5, -0.5] {
                        edits.push((
                            "a hole's wall pushed",
                            format!(
                                "push wall {{\n  face = side(f{i}, c)\n  distance = {by}\n}}\n\n"
                            ),
                            // Held to the hole drawn narrower or wider
                            // only where it stands clear: a hole that
                            // opens in a pocket's floor has a wall only
                            // below it, and moving that wall is not the
                            // same part as drawing the hole another size.
                            alone(i)
                                .then(|| rebuilt(plate.text(0.0, 0.0, None, Some((i, by)))))
                                .flatten(),
                        ));
                    }
                    // By Pappus, for a round of radius 0.5: a quarter
                    // unit square less a quarter circle, their middles
                    // rho + 0.25 and rho + 0.5 - 2 / (3 pi) from the
                    // axis. Known only where the rim is the hole's own.
                    let rim = 2.0
                        * PI
                        * (0.25 * (f.a + 0.25) - (PI / 16.0) * (f.a + 0.5 - 2.0 / (3.0 * PI)));
                    edits.push((
                        "a hole's rim rounded",
                        format!("fillet soft {{\n  body = plate\n  edges = edge(side(f{i}, c), end(plate))\n  radius = 0.5\n}}\n\n"),
                        alone(i).then_some(whole - rim),
                    ));
                }
                Kind::Boss => {
                    edits.push((
                        "a boss deleted by its wall",
                        format!("delete gone {{\n  face = side(f{i}, c)\n}}\n\n"),
                        without_its_own,
                    ));
                    edits.push((
                        "a boss deleted by its top",
                        format!("delete gone {{\n  face = end(f{i})\n}}\n\n"),
                        without_its_own,
                    ));
                }
                Kind::Pocket => edits.push((
                    "a pocket deleted by its floor",
                    format!("delete gone {{\n  face = end(f{i})\n}}\n\n"),
                    without_its_own,
                )),
                Kind::Slot => {}
            }
        }
        let p = 1.0 + rng.index(2) as f64;
        edits.push((
            "a side pushed out",
            format!("push out {{\n  face = side(plate, l2)\n  distance = {p}\n}}\n\n"),
            rebuilt(plate.text(p, 0.0, None, None)),
        ));
        // A boss on the top with anything under or beside it stands on
        // more than the top, and the plate drawn thicker is then another
        // plate: the top's rise is held to it only where bosses stand
        // clear.
        let clear =
            (0..plate.features.len()).all(|i| plate.features[i].kind != Kind::Boss || alone(i));
        edits.push((
            "the top pushed up",
            "push up {\n  face = end(plate)\n  distance = 1\n}\n\n".to_owned(),
            clear
                .then(|| rebuilt(plate.text(0.0, 1.0, None, None)))
                .flatten(),
        ));
        edits.push((
            "a corner rounded",
            "fillet corner {\n  body = plate\n  edges = edge(side(plate, l1), side(plate, l2))\n  radius = 1\n}\n\n".to_owned(),
            Some(whole - (1.0 - PI / 4.0) * h),
        ));
        for (what, edit, want) in edits {
            let entry = tally.entry(what).or_default();
            match (volume(&format!("{doc}{edit}")), want) {
                (Ok(got), Some(want)) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "case {case}, {what}: {got}, not {want}\n{doc}{edit}"
                    );
                    entry.0 += 1;
                }
                // Built, with nothing to hold it to: not counted right.
                (Ok(_), None) => {}
                (Err(why), _) => {
                    entry.1 += 1;
                    // The end of the reason, which says what kind
                    // it is without the names it is about.
                    let from = why.len().saturating_sub(64);
                    let kind = why
                        .char_indices()
                        .filter(|&(k, _)| k >= from)
                        .map(|(_, c)| c)
                        .collect::<String>();
                    *reasons.entry(kind).or_default() += 1;
                }
            }
        }
    }
    let (mut right, mut refused) = (0, 0);
    for (what, (r, f)) in &tally {
        println!("  {what}: {r} right, {f} refused");
        right += r;
        refused += f;
    }
    println!(
        "direct edits on {} generated plates: {right} right, {refused} refused, none wrong; {unbuilt} more plates were refused as built",
        cases - unbuilt
    );
    for (why, n) in &reasons {
        println!("  {n} refused: {why}");
    }
}
