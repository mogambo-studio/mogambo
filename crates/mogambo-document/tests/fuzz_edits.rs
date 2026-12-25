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

    /// Whether two features of one kind are one in the body: pockets or
    /// bosses that overlap or touch, whose floors or tops are then one
    /// face, and a hole with another drawn in the same place or wholly
    /// inside it.
    fn one_with(&self, other: &Feature) -> bool {
        if self.kind != other.kind {
            return false;
        }
        let (dx, dy) = ((self.x - other.x).abs(), (self.y - other.y).abs());
        match self.kind {
            // The same hole, or one that lies wholly inside this one and
            // so is no hole of its own.
            Kind::Hole => (dx * dx + dy * dy).sqrt() + other.a <= self.a,
            Kind::Boss => (dx * dx + dy * dy).sqrt() <= self.a + other.a,
            _ => dx <= self.a + other.a && dy <= self.b + other.b,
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
    /// the features `without`, and with the hole `narrowed` by that much.
    fn text(
        &self,
        wider: f64,
        taller: f64,
        without: &[usize],
        narrowed: Option<(usize, f64)>,
    ) -> String {
        let (w, d, h) = (self.w + wider, self.d, self.h + taller);
        let mut out = format!(
            "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at ({w}, 0)\n  point c at ({w}, {d})\n  point d at (0, {d})\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude plate {{\n  sketch = base\n  distance = {h}\n}}\n\n"
        );
        let top = format!("plane(origin: (0, 0, {h}), normal: (0, 0, 1), x: (1, 0, 0))");
        for (i, f) in self.features.iter().enumerate() {
            if without.contains(&i) {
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

/// What an edit's result is held to: a figure, or, where the plate built
/// another way is not what the edit means, bounds it cannot be outside.
enum Hold {
    To(f64),
    Between(f64, f64),
}

/// A build's volume, or why it was refused. A build that has not come
/// back in a minute fails the test: these plates build in a hundredth of
/// a second.
fn volume(text: &str) -> Result<f64, String> {
    let document = format!("{text}expect volume(plate) = 1 within 100000000 %\n");
    let said = document.clone();
    mogambo_testkit::in_time(&said, 60, move || {
        let report = build(&document);
        match report.error {
            Some(e) => Err(e.message),
            None => Ok(report.expectations[0].actual.expect("measured")),
        }
    })
}

#[test]
fn direct_edits_on_generated_plates_are_right_or_refused() {
    let cases: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let mut rng = Rng::new(0x0045_4449);
    // For each kind of edit: how many were right to a figure, how many
    // within bounds where there is no figure, and how many refused.
    let mut tally: std::collections::BTreeMap<&str, [usize; 3]> = std::collections::BTreeMap::new();
    // `MOGAMBO_FUZZ_KEEP` names a folder to keep a sample of the edited
    // documents in.
    let keep = std::env::var("MOGAMBO_FUZZ_KEEP").ok();
    // Seven of each kind of edit, so that the sample has them all.
    let mut kept = 0usize;
    let mut kept_of: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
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
        let doc = plate.text(0.0, 0.0, &[], None);
        // Features that only touch can make a plate that is refused
        // as it is built, before any edit: that is no case here.
        let Ok(whole) = volume(&doc) else {
            unbuilt += 1;
            continue;
        };
        // Each edit: what it is called, the statement, and what its
        // result is held to.
        let mut edits: Vec<(&str, String, Hold)> = Vec::new();
        let rebuilt = |text: String| match volume(&text) {
            Ok(v) => Hold::To(v),
            // The other build was refused: nothing to hold to but that
            // the edit leaves a body.
            Err(_) => Hold::Between(0.0, f64::INFINITY),
        };
        let alone = |i: usize| {
            (0..plate.features.len()).all(|j| j == i || !plate.features[i].near(&plate.features[j]))
        };
        // A deletion takes away the pocket, the boss or the hole as the
        // body has it. Pockets that overlap or touch are one pocket
        // there, with one floor, and bosses one boss, and holes drawn
        // twice in one place one hole: deleting it takes them all. So a
        // deletion is held to the document without every feature that
        // is one with the one named, through any number of them.
        let group = |i: usize| -> Vec<usize> {
            let mut all = vec![i];
            let mut next = 0;
            while next < all.len() {
                let k = all[next];
                next += 1;
                for j in 0..plate.features.len() {
                    if !all.contains(&j) && plate.features[k].one_with(&plate.features[j]) {
                        all.push(j);
                    }
                }
            }
            all
        };
        let area = plate.w * plate.d;
        for (i, f) in plate.features.iter().enumerate() {
            let without = || rebuilt(plate.text(0.0, 0.0, &group(i), None));
            match f.kind {
                Kind::Hole => {
                    edits.push((
                        "a hole deleted",
                        format!("delete gone {{\n  face = side(f{i}, c)\n}}\n\n"),
                        without(),
                    ));
                    for by in [0.5, -0.5] {
                        // The ring between the wall and where it goes,
                        // the plate's whole depth: what a push of the
                        // wall can add or take at most.
                        let ring = PI * ((f.a - by) * (f.a - by) - f.a * f.a).abs() * h;
                        edits.push((
                            "a hole's wall pushed",
                            format!(
                                "push wall {{\n  face = side(f{i}, c)\n  distance = {by}\n}}\n\n"
                            ),
                            // Held to the hole drawn narrower or wider
                            // where it stands clear. A hole that opens
                            // in a pocket's floor has a wall only below
                            // it, and moving that wall is not drawing
                            // the hole another size: there it may add or
                            // take no more than the ring, and something.
                            if alone(i) {
                                rebuilt(plate.text(0.0, 0.0, &[], Some((i, by))))
                            } else if by > 0.0 {
                                Hold::Between(whole, whole + ring)
                            } else {
                                Hold::Between(whole - ring, whole)
                            },
                        ));
                    }
                    // By Pappus, for a round of radius 0.5: a quarter
                    // unit square less a quarter circle, their middles
                    // rho + 0.25 and rho + 0.5 - 2 / (3 pi) from the
                    // axis. That where the rim is the hole's own; and no
                    // more than that anywhere.
                    let rim = 2.0
                        * PI
                        * (0.25 * (f.a + 0.25) - (PI / 16.0) * (f.a + 0.5 - 2.0 / (3.0 * PI)));
                    edits.push((
                        "a hole's rim rounded",
                        format!("fillet soft {{\n  body = plate\n  edges = edge(side(f{i}, c), end(plate))\n  radius = 0.5\n}}\n\n"),
                        if alone(i) {
                            Hold::To(whole - rim)
                        } else {
                            Hold::Between(whole - rim, whole)
                        },
                    ));
                }
                Kind::Boss => {
                    edits.push((
                        "a boss deleted by its wall",
                        format!("delete gone {{\n  face = side(f{i}, c)\n}}\n\n"),
                        without(),
                    ));
                    edits.push((
                        "a boss deleted by its top",
                        format!("delete gone {{\n  face = end(f{i})\n}}\n\n"),
                        without(),
                    ));
                }
                Kind::Pocket => edits.push((
                    "a pocket deleted by its floor",
                    format!("delete gone {{\n  face = end(f{i})\n}}\n\n"),
                    without(),
                )),
                Kind::Slot => {}
            }
        }
        let p = 1.0 + rng.index(2) as f64;
        edits.push((
            "a side pushed out",
            format!("push out {{\n  face = side(plate, l2)\n  distance = {p}\n}}\n\n"),
            rebuilt(plate.text(p, 0.0, &[], None)),
        ));
        // A boss on the top with anything under or beside it stands on
        // more than the top, and the plate drawn thicker is then another
        // plate: the top's rise is held to it where bosses stand clear,
        // and elsewhere to adding something, and no more than a layer
        // over the whole plate.
        let clear =
            (0..plate.features.len()).all(|i| plate.features[i].kind != Kind::Boss || alone(i));
        edits.push((
            "the top pushed up",
            "push up {\n  face = end(plate)\n  distance = 1\n}\n\n".to_owned(),
            if clear {
                rebuilt(plate.text(0.0, 1.0, &[], None))
            } else {
                Hold::Between(whole, whole + area)
            },
        ));
        edits.push((
            "a corner rounded",
            "fillet corner {\n  body = plate\n  edges = edge(side(plate, l1), side(plate, l2))\n  radius = 1\n}\n\n".to_owned(),
            Hold::To(whole - (1.0 - PI / 4.0) * h),
        ));
        for (what, edit, hold) in edits {
            let entry = tally.entry(what).or_default();
            match volume(&format!("{doc}{edit}")) {
                Ok(got) => {
                    match hold {
                        Hold::To(want) => {
                            assert!(
                                (got - want).abs() <= 1e-9 * want,
                                "case {case}, {what}: {got}, not {want}\n{doc}{edit}"
                            );
                            entry[0] += 1;
                        }
                        Hold::Between(low, high) => {
                            let slack = 1e-9 * whole;
                            assert!(
                                low - slack <= got && got <= high + slack,
                                "case {case}, {what}: {got}, not between {low} and {high}\n{doc}{edit}"
                            );
                            entry[1] += 1;
                        }
                    }
                    // Kept, where asked, for another kernel to read: the
                    // document with what it measures.
                    let of_kind = kept_of.entry(what).or_insert(0usize);
                    if let Some(dir) = &keep
                        && *of_kind < 7
                    {
                        *of_kind += 1;
                        kept += 1;
                        let text = format!(
                            "{doc}{edit}expect volume(plate) = {got} within 0.0001 %\nexpect area(plate) = 1 within 100000000 %\n"
                        );
                        std::fs::write(format!("{dir}/edit-{kept:02}.mogprt"), text)
                            .unwrap_or_else(|e| panic!("cannot keep a document in {dir}: {e}"));
                    }
                }
                Err(why) => {
                    entry[2] += 1;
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
    let (mut right, mut within, mut refused) = (0, 0, 0);
    for (what, [r, b, f]) in &tally {
        println!("  {what}: {r} right, {b} within bounds, {f} refused");
        right += r;
        within += b;
        refused += f;
    }
    mogambo_testkit::refused_no_more(
        "direct edits",
        cases,
        refused,
        &[(40, 7), (200, 138), (400, 347)],
    );
    mogambo_testkit::refused_no_more(
        "plates as built",
        cases,
        unbuilt,
        &[(40, 1), (200, 10), (400, 15)],
    );
    println!(
        "direct edits on {} generated plates: {right} right, {within} more within bounds, {refused} refused, none wrong; {unbuilt} more plates were refused as built",
        cases - unbuilt
    );
    for (why, n) in &reasons {
        println!("  {n} refused: {why}");
    }
}

/// Pushes beside walls that lean. The plates above have every wall
/// square to every face, and a push there never has a leaning face to
/// carry on: a seeded fault that carried one on the wrong way went
/// through that fuzz unseen. So, bars with a section of four straight
/// sides, the two flanks leaning by their own amounts: `wide` along the
/// foot, `high` to the top, the left flank going in by `a` for each unit
/// up and the right by `b`, `long` along the bar. The section's area is
/// wide high - (a + b) high^2 / 2.
///
/// Pushed up by h, the top goes to high + h along the same flanks.
/// Pushed down by h, the foot goes to -h, where the bar is wider by
/// (a + b) h: the area gains wide h + (a + b) h^2 / 2. A flank pushed out
/// by t moves sideways by t sqrt(1 + a^2), at every height: the area
/// gains that times high. An end pushed by e makes the bar e longer.
#[test]
fn pushes_beside_leaning_walls_are_right() {
    let cases: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let mut rng = Rng::new(0x4C45_414E);
    let leans = [-0.5, -0.25, 0.0, 0.25, 0.5, 1.0];
    let steps = [-2.0, -1.0, -0.5, 0.5, 1.0, 2.0];
    let (mut right, mut refused) = (0usize, 0usize);
    for case in 0..cases {
        let wide = 20.0 + 5.0 * rng.index(5) as f64;
        let high = 5.0 + rng.index(6) as f64;
        let long = 10.0 + 10.0 * rng.index(2) as f64;
        let (a, b) = (leans[rng.index(6)], leans[rng.index(6)]);
        let by = steps[rng.index(6)];
        // Wide enough, at every height a push here can take the foot or
        // the top to, for a flank to be pushed in as well.
        let width = |v: f64| wide - (a + b) * v;
        if width(-2.0).min(width(high + 2.0)) < 4.0 {
            continue;
        }
        let area = |h: f64| wide * h - (a + b) * h * h / 2.0;
        let bar = format!(
            "{HEAD}sketch base on xy {{\n  point p at (0, 0)\n  point q at ({wide}, 0)\n  point r at ({}, {high})\n  point s at ({}, {high})\n  line foot from p to q\n  line flank from q to r\n  line top from r to s\n  line other from s to p\n}}\n\nextrude plate {{\n  sketch = base\n  distance = {long}\n}}\n\n",
            wide - b * high,
            a * high
        );
        let whole =
            volume(&bar).unwrap_or_else(|e| panic!("case {case}: the bar was refused: {e}\n{bar}"));
        let want = area(high) * long;
        assert!(
            (whole - want).abs() <= 1e-9 * want,
            "case {case}: the bar is {whole}, not {want}\n{bar}"
        );
        let slant = (1.0 + b * b).sqrt();
        let edits = [
            ("top", area(high + by) * long),
            (
                "foot",
                (area(high) + wide * by + (a + b) * by * by / 2.0) * long,
            ),
            ("flank", (area(high) + by * slant * high) * long),
        ];
        for (side, want) in edits {
            let text = format!(
                "{bar}push moved {{\n  face = side(plate, {side})\n  distance = {by}\n}}\n\n"
            );
            match volume(&text) {
                Ok(got) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "case {case}, the {side} pushed {by}: {got}, not {want}\n{text}"
                    );
                    right += 1;
                }
                Err(why) => {
                    assert!(
                        why.trim_end().len() > 40,
                        "case {case}: refused without a reason: {why:?}\n{text}"
                    );
                    refused += 1;
                }
            }
        }
        let text = format!("{bar}push moved {{\n  face = end(plate)\n  distance = {by}\n}}\n\n");
        let (got, want) = (
            volume(&text).unwrap_or_else(|e| panic!("case {case}: {e}\n{text}")),
            area(high) * (long + by),
        );
        assert!(
            (got - want).abs() <= 1e-9 * want,
            "case {case}, the end pushed {by}: {got}, not {want}\n{text}"
        );
        right += 1;
    }
    println!(
        "pushes beside leaning walls, {cases} bars tried: {right} right, {refused} refused, none wrong"
    );
    // A leaning flank or foot is never a reason to refuse: all of these
    // are flat faces, carried on in their planes.
    assert_eq!(refused, 0, "a push beside a leaning flat wall was refused");
}
