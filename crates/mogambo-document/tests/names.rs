//! Names through rebuilds: one of the problems solid modellers struggle
//! with (the hard-problems section of `docs/parity.md`).
//!
//! A plate of generated size, and a feature that refers to one of its
//! faces or edges by name. Then the document is edited the ways documents
//! are, and built again. After every edit the name must mean the same
//! thing, which the volume shows, since each side of the plate has its own
//! length; or, where the edit took the thing away, the build must fail
//! saying which name is gone. It must never quietly mean something else.

use mogambo_document::build;
use mogambo_testkit::Rng;

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n";

/// The plate's sketch: corners a, b, c, d anticlockwise from the origin,
/// and its sides l1 (along x at y = 0), l2 (x = w), l3 (y = d), l4 (x = 0).
/// `order` shuffles the statements; `rename` gives one side another name;
/// `split` breaks one side in two at its middle.
fn plate(
    w: f64,
    d: f64,
    h: f64,
    order: u64,
    rename: Option<usize>,
    split: Option<usize>,
) -> String {
    let corners = [("a", 0.0, 0.0), ("b", w, 0.0), ("c", w, d), ("d", 0.0, d)];
    let mut points: Vec<String> = corners
        .iter()
        .map(|(n, x, y)| format!("  point {n} at ({x}, {y})\n"))
        .collect();
    let mut lines = Vec::new();
    for k in 0..4 {
        let (from, to) = (corners[k], corners[(k + 1) % 4]);
        let name = if rename == Some(k) {
            format!("m{}", k + 1)
        } else {
            format!("l{}", k + 1)
        };
        if split == Some(k) {
            points.push(format!(
                "  point mid at ({}, {})\n",
                (from.1 + to.1) / 2.0,
                (from.2 + to.2) / 2.0
            ));
            lines.push(format!("  line {name}a from {} to mid\n", from.0));
            lines.push(format!("  line {name}b from mid to {}\n", to.0));
        } else {
            lines.push(format!("  line {name} from {} to {}\n", from.0, to.0));
        }
    }
    // Any order of the points, then any order of the lines.
    let mut rng = Rng::new(order);
    for list in [&mut points, &mut lines] {
        for i in (1..list.len()).rev() {
            list.swap(i, rng.index(i + 1));
        }
    }
    format!(
        "sketch base on xy {{\n{}{}}}\n\nextrude plate {{\n  sketch = base\n  distance = {h}\n}}\n\n",
        points.concat(),
        lines.concat()
    )
}

/// What a build came to: the plate's volume, or why it failed.
fn volume_of(text: &str) -> Result<f64, String> {
    let report = build(&format!(
        "{HEAD}{text}expect volume(plate) = 1 within 100000000 %\n"
    ));
    match report.error {
        Some(e) => Err(e.message),
        None => Ok(report.expectations[0].actual.expect("measured")),
    }
}

#[test]
fn a_name_means_the_same_thing_after_every_edit() {
    let pi = std::f64::consts::PI;
    let mut rng = Rng::new(0x004E_414D);
    let (mut right, mut refused) = (0, Vec::new());
    let mut gone_by_name = 0;
    for case in 0..60 {
        // Sides of different lengths, so that which side a name means
        // shows in the volume.
        let w = 20.0 + rng.index(20) as f64;
        let d = 45.0 + rng.index(20) as f64;
        let h = 4.0 + rng.index(6) as f64;
        let side = rng.index(4);
        let push = 1.0 + rng.index(4) as f64;
        let long = [w, d, w, d][side];
        let name = format!("l{}", side + 1);
        let pushed =
            format!("push out {{\n  face = side(plate, {name})\n  distance = {push}\n}}\n\n");
        let order = rng.next_u64();
        // A hole through the middle, well clear of every side.
        let hole = format!(
            "sketch spot on xy {{\n  point o at ({}, {})\n  circle c centre o radius 3\n}}\n\nextrude bore {{\n  sketch = spot\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w / 2.0,
            d / 2.0
        );
        // Another side pushed first: the one after `side`, going round.
        let other = (side + 1) % 4;
        let first = 2.0 + rng.index(3) as f64;
        let before = format!(
            "push first {{\n  face = side(plate, l{})\n  distance = {first}\n}}\n\n",
            other + 1
        );
        let plain = w * d * h;
        // What each edit should come to, by hand; or the name that must
        // be said to be gone.
        let edits: [(&str, String, Result<f64, String>); 7] = [
            (
                "as written",
                format!("{}{pushed}", plate(w, d, h, 0, None, None)),
                Ok(plain + long * h * push),
            ),
            (
                "the sketch's statements in another order",
                format!("{}{pushed}", plate(w, d, h, order, None, None)),
                Ok(plain + long * h * push),
            ),
            (
                "a hole cut before it",
                format!("{}{hole}{pushed}", plate(w, d, h, order, None, None)),
                Ok(plain - 9.0 * pi * h + long * h * push),
            ),
            (
                // The side after it pushed out first, which lengthens
                // this one by that much.
                "a neighbouring side pushed first",
                format!("{}{before}{pushed}", plate(w, d, h, order, None, None)),
                Ok(plain + [d, w, d, w][side] * h * first + (long + first) * h * push),
            ),
            (
                "another side's curve renamed",
                format!("{}{pushed}", plate(w, d, h, order, Some(other), None)),
                Ok(plain + long * h * push),
            ),
            (
                "its own curve renamed",
                format!("{}{pushed}", plate(w, d, h, order, Some(side), None)),
                Err(name.clone()),
            ),
            (
                "its own curve split in two",
                format!("{}{pushed}", plate(w, d, h, order, None, Some(side))),
                Err(name.clone()),
            ),
        ];
        for (what, text, want) in edits {
            let got = volume_of(&text);
            match (got, want) {
                (Ok(got), Ok(want)) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "{case}, {what}: {got} where {name} should give {want}\n{text}"
                    );
                    right += 1;
                }
                (Err(why), Ok(_)) => refused.push(format!("{case}, {what}: {why}")),
                (Ok(got), Err(gone)) => {
                    panic!("{case}, {what}: built to {got} though {gone} is gone\n{text}")
                }
                (Err(why), Err(gone)) => {
                    assert!(
                        why.contains(&gone),
                        "{case}, {what}: failed without naming {gone}: {why}"
                    );
                    gone_by_name += 1;
                }
            }
        }
    }
    println!(
        "names through rebuilds: {right} right, {gone_by_name} gone and said so by name, {} refused",
        refused.len()
    );
    for r in refused.iter().take(8) {
        println!("  refused: {r}");
    }
    assert_eq!(gone_by_name, 120);
    // The count answered may not fall.
    assert!(right >= 300, "{right} right, where 300 were before");
}

#[test]
fn names_of_faces_that_were_cut_joined_to_or_moved() {
    let pi = std::f64::consts::PI;
    let mut rng = Rng::new(0x0046_4143);
    let (mut right, mut refused) = (0, Vec::new());
    for case in 0..40 {
        let w = 30.0 + rng.index(20) as f64;
        let d = 60.0 + rng.index(20) as f64;
        let h = 5.0 + rng.index(5) as f64;
        let push = 1.0 + rng.index(3) as f64;
        let base = plate(w, d, h, rng.next_u64(), None, None);
        let plain = w * d * h;
        let hole = format!(
            "sketch spot on xy {{\n  point o at ({}, {})\n  circle c centre o radius 3\n}}\n\nextrude bore {{\n  sketch = spot\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w / 2.0,
            d / 2.0
        );
        // A notch 4 wide and 2 deep, the plate's whole height, cut into
        // the middle of the side at x = w: that side is then two pieces.
        let notch = format!(
            "sketch nick on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude notch {{\n  sketch = nick\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w - 2.0,
            d / 2.0 - 2.0,
            w + 1.0,
            d / 2.0 - 2.0,
            w + 1.0,
            d / 2.0 + 2.0,
            w - 2.0,
            d / 2.0 + 2.0
        );
        let round = 2.0;
        let cases: [(&str, String, f64); 5] = [
            (
                // Both pieces of the side move out; the notch between
                // them is as wide, and deeper by as much.
                "a side cut in two by a notch, then pushed by name",
                format!(
                    "{base}{notch}push out {{\n  face = side(plate, l2)\n  distance = {push}\n}}\n\n"
                ),
                (w + push) * d * h - 4.0 * (2.0 + push) * h,
            ),
            (
                // The corner between two sides, rounded, after a hole was
                // cut and a third side pushed: a square of the radius
                // less a quarter circle of it, the plate's height.
                "an edge named by its two faces, after a hole and a push",
                format!(
                    "{base}{hole}push out {{\n  face = side(plate, l3)\n  distance = {push}\n}}\n\nfillet soft {{\n  body = plate\n  edges = edge(side(plate, l1), side(plate, l2))\n  radius = {round}\n}}\n\n"
                ),
                w * (d + push) * h - 9.0 * pi * h - (1.0 - pi / 4.0) * round * round * h,
            ),
            (
                // A boss on the plate's end after the end gained a hole:
                // a circle of radius 2 in the profile's own coordinates.
                "a sketch on a face that gained a hole",
                format!(
                    "{base}{hole}sketch up on end(plate) {{\n  point o at (8, 8)\n  circle c centre o radius 2\n}}\n\nextrude boss {{\n  sketch = up\n  distance = 3\n  operation = join\n  body = plate\n}}\n\n"
                ),
                plain - 9.0 * pi * h + 4.0 * pi * 3.0,
            ),
            (
                // The hole's wall named and the hole taken away, after two
                // sides moved: the plate as pushed, with no hole.
                "a hole's wall, after sides were pushed",
                format!(
                    "{base}{hole}push a {{\n  face = side(plate, l2)\n  distance = {push}\n}}\n\npush b {{\n  face = side(plate, l4)\n  distance = {push}\n}}\n\ndelete gone {{\n  face = side(bore, c)\n}}\n\n"
                ),
                (w + 2.0 * push) * d * h,
            ),
            (
                // The plate's end pushed up after a boss was joined to it.
                // A push moves the face named and nothing else: the end
                // is what is left of it round the boss, the boss's top
                // stays where it was, and so the boss stands that much
                // less above it, down to nothing when the push is its
                // whole height. (First written here as the boss rising
                // with the end, which is not what a push is.)
                "an end with a boss on it, pushed by name",
                format!(
                    "{base}sketch up on end(plate) {{\n  point o at (8, 8)\n  circle c centre o radius 2\n}}\n\nextrude boss {{\n  sketch = up\n  distance = 3\n  operation = join\n  body = plate\n}}\n\npush lift {{\n  face = end(plate)\n  distance = {push}\n}}\n\n"
                ),
                w * d * (h + push) + 4.0 * pi * (3.0 - push),
            ),
        ];
        for (what, text, want) in cases {
            match volume_of(&text) {
                Ok(got) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "{case}, {what}: {got}, not {want}\n{text}"
                    );
                    right += 1;
                }
                Err(why) => refused.push(format!("{what}: {why}")),
            }
        }
    }
    println!(
        "names of changed faces: {right} right, {} refused, of 200",
        refused.len()
    );
    refused.sort();
    refused.dedup();
    for r in &refused {
        println!("  refused: {r}");
    }
    // What is refused says why: a face a notch cut in two answers to its
    // name as two faces, and a push takes one. The count answered may
    // not fall.
    assert!(
        refused.iter().all(|r| r.contains("several faces of body")),
        "{refused:?}"
    );
    assert!(right >= 160, "{right} right, where 160 were before");
}
