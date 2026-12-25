//! Shells of generated plates, each held to a figure worked out from the
//! plate's own numbers (record 0023).
//!
//! A plate with holes, slots, pockets and bosses, hollowed to a wall of
//! one thickness, closed or open at its bottom. Where the features stand
//! clear of one another and of the plate's sides, what is hollowed out
//! is known without hollowing: the plate's own inside, a wall in from
//! every side; less a wall's width round each hole and slot, the whole
//! of its height; less each pocket grown by a wall all round, its own
//! depth, under its floor; and the inside of each boss, a wall in from
//! its side. The shell is the plate less that.
//!
//! Where features overlap or touch there is no such figure, and the
//! shell is held to what any shell must keep: it is something, it is
//! less than the plate, and a thicker wall leaves more of it.
//!
//! Right, or refused with a reason; and back within a minute. Set
//! `MOGAMBO_FUZZ` for a longer run.

use mogambo_document::build;
use mogambo_testkit::{Rng, in_time};

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n\n";
const PI: f64 = std::f64::consts::PI;
/// How high a boss stands and how deep a pocket goes.
const BOSS: f64 = 4.0;
const POCKET: f64 = 3.0;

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

fn document(w: f64, d: f64, h: f64, features: &[Feature]) -> String {
    let mut out = format!(
        "{HEAD}sketch base on xy {{\n  point a at (0, 0)\n  point b at ({w}, 0)\n  point c at ({w}, {d})\n  point d at (0, {d})\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude plate {{\n  sketch = base\n  distance = {h}\n}}\n\n"
    );
    let top = format!("plane(origin: (0, 0, {h}), normal: (0, 0, 1), x: (1, 0, 0))");
    for (i, f) in features.iter().enumerate() {
        let round = format!(
            "  point o at ({}, {})\n  circle c centre o radius {}\n",
            f.x, f.y, f.a
        );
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
            Kind::Hole => ("xy".to_owned(), round, h, "cut"),
            Kind::Slot => ("xy".to_owned(), square, h, "cut"),
            Kind::Pocket => (top.clone(), square, -POCKET, "cut"),
            Kind::Boss => (top.clone(), round, BOSS, "join"),
        };
        out += &format!(
            "sketch s{i} on {on} {{\n{shape}}}\n\nextrude f{i} {{\n  sketch = s{i}\n  distance = {distance}\n  operation = {operation}\n  body = plate\n}}\n\n"
        );
    }
    out
}

fn volume(text: String) -> Result<f64, String> {
    let document = format!("{text}expect volume(plate) = 1 within 100000000 %\n");
    let said = document.clone();
    in_time(&said, 60, move || {
        let report = build(&document);
        match report.error {
            Some(e) => Err(e.message),
            None => Ok(report.expectations[0].actual.expect("measured")),
        }
    })
}

#[test]
fn shells_of_generated_plates_are_right_or_refused() {
    let cases: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let mut rng = Rng::new(0x5348_454C);
    let (w, d) = (60.0, 50.0);
    // Right to a figure, within what any shell keeps, and refused.
    let mut tally = [0usize; 3];
    let mut reasons: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for case in 0..cases {
        let h = 8.0 + 2.0 * rng.index(2) as f64;
        // Every other plate has its features in cells of a grid, one to
        // a cell and small enough to stand clear of one another by more
        // than two walls; the rest have them anywhere.
        let clear = case % 2 == 0;
        let mut cells: Vec<(f64, f64)> = (0..4)
            .flat_map(|i| (0..3).map(move |j| (12.0 + 12.0 * i as f64, 13.0 + 12.0 * j as f64)))
            .collect();
        let mut features = Vec::new();
        for _ in 0..1 + rng.index(4) {
            let kind = [Kind::Hole, Kind::Slot, Kind::Pocket, Kind::Boss][rng.index(4)];
            let (a, b) = match kind {
                Kind::Hole => (1.0 + rng.index(2) as f64, 0.0),
                Kind::Boss => (2.0 + rng.index(2) as f64, 0.0),
                _ => (1.0 + rng.index(2) as f64, 2.0 + rng.index(2) as f64),
            };
            let (x, y) = if clear {
                cells.swap_remove(rng.index(cells.len()))
            } else {
                (
                    14.0 + 2.0 * rng.index(17) as f64,
                    14.0 + 2.0 * rng.index(12) as f64,
                )
            };
            features.push(Feature { kind, x, y, a, b });
        }
        let plate = document(w, d, h, &features);
        let Ok(whole) = volume(plate.clone()) else {
            // Features that only touch can make a plate that is refused
            // as it is built: no case here.
            continue;
        };
        let mut solid = w * d * h;
        for f in &features {
            solid += match f.kind {
                Kind::Hole => -PI * f.a * f.a * h,
                Kind::Slot => -4.0 * f.a * f.b * h,
                Kind::Pocket => -4.0 * f.a * f.b * POCKET,
                Kind::Boss => PI * f.a * f.a * BOSS,
            };
        }
        if clear {
            assert!(
                (whole - solid).abs() <= 1e-9 * solid,
                "case {case}: the plate is {whole}, not {solid}\n{plate}"
            );
        }
        for open_bottom in [false, true] {
            let mut last: Option<f64> = None;
            for t in [1.0, 1.5] {
                // The inside: as high as the plate less a wall at the
                // top, and at the bottom too if that is closed.
                let high = h - t - if open_bottom { 0.0 } else { t };
                let mut inside = (w - 2.0 * t) * (d - 2.0 * t) * high;
                for f in &features {
                    inside += match f.kind {
                        Kind::Hole => -PI * (f.a + t) * (f.a + t) * high,
                        Kind::Slot => -4.0 * (f.a + t) * (f.b + t) * high,
                        Kind::Pocket => -4.0 * (f.a + t) * (f.b + t) * POCKET,
                        Kind::Boss => PI * (f.a - t) * (f.a - t) * BOSS,
                    };
                }
                let shell = format!(
                    "{plate}shell hollow {{\n  body = plate\n  thickness = {t}\n  open = {}\n}}\n\n",
                    if open_bottom { "start(plate)" } else { "none" }
                );
                match volume(shell.clone()) {
                    Ok(got) => {
                        if clear {
                            let want = solid - inside;
                            assert!(
                                (got - want).abs() <= 1e-9 * want,
                                "case {case}, a wall of {t}: {got}, not {want}\n{shell}"
                            );
                            tally[0] += 1;
                        } else {
                            let slack = 1e-9 * whole;
                            assert!(
                                got > 0.0
                                    && got < whole + slack
                                    && last.is_none_or(|thinner| got > thinner - slack),
                                "case {case}, a wall of {t}: {got}, of a plate of {whole}, a thinner wall leaving {last:?}\n{shell}"
                            );
                            tally[1] += 1;
                        }
                        last = Some(got);
                    }
                    Err(why) => {
                        // A refusal says why: one that names nothing, as
                        // one once did, is a fault of its own.
                        assert!(
                            why.trim_end().len() > 40 && !why.trim_end().ends_with("the name"),
                            "case {case}: refused without a reason: {why:?}\n{shell}"
                        );
                        tally[2] += 1;
                        let from = why.len().saturating_sub(70);
                        let kind: String = why
                            .char_indices()
                            .filter(|&(k, _)| k >= from)
                            .map(|(_, c)| c)
                            .collect();
                        *reasons.entry(kind).or_default() += 1;
                    }
                }
            }
        }
    }
    mogambo_testkit::refused_no_more(
        "shells of generated plates",
        cases,
        tally[2],
        &[(30, 0), (300, 22), (600, 62)],
    );
    println!(
        "shells of {cases} generated plates: {} right to a figure, {} more within what any shell keeps, {} refused, none wrong",
        tally[0], tally[1], tally[2]
    );
    for (why, n) in &reasons {
        println!("  {n} refused: {why}");
    }
}
