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
        // The same notch a quarter of the way along the side, and three
        // quarters: the side is then three pieces.
        let notch_at = |name: &str, y: f64| {
            format!(
                "sketch {name}_s on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
                w - 2.0,
                y - 2.0,
                w + 1.0,
                y - 2.0,
                w + 1.0,
                y + 2.0,
                w - 2.0,
                y + 2.0
            )
        };
        let two_notches = format!(
            "{}{}",
            notch_at("first", d / 4.0),
            notch_at("second", 3.0 * d / 4.0)
        );
        // A boss 8 across and 3 high on the plate's end, and a slot 2
        // wide and 1 deep cut across its top, which is then two pieces.
        let slotted = format!(
            "sketch up on end(plate) {{\n  point o at (12, 12)\n  circle c centre o radius 4\n}}\n\nextrude boss {{\n  sketch = up\n  distance = 3\n  operation = join\n  body = plate\n}}\n\nsketch cut on plane(origin: (0, 0, {}), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point p at (11, 6)\n  point q at (13, 6)\n  point r at (13, 18)\n  point s at (11, 18)\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slot {{\n  sketch = cut\n  distance = 1\n  operation = cut\n  body = plate\n}}\n\n",
            h + 2.0
        );
        // A slot 2 wide and 10 long through the plate, across the hole,
        // whose wall is then two pieces, one each side of the slot.
        let across = format!(
            "sketch through on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slit {{\n  sketch = through\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w / 2.0 - 1.0,
            d / 2.0 - 5.0,
            w / 2.0 + 1.0,
            d / 2.0 - 5.0,
            w / 2.0 + 1.0,
            d / 2.0 + 5.0,
            w / 2.0 - 1.0,
            d / 2.0 + 5.0
        );
        let round = 2.0;
        let cases: [(&str, String, f64); 9] = [
            (
                // The hole goes and the slot stays.
                "a hole's wall cut in two by a slot, then deleted by name",
                format!("{base}{hole}{across}delete gone {{\n  face = side(bore, c)\n}}\n\n"),
                plain - 2.0 * 10.0 * h,
            ),
            (
                // All three pieces move out, and both notches are deeper
                // by as much.
                "a side cut in three by two notches, then pushed by name",
                format!(
                    "{base}{two_notches}push out {{\n  face = side(plate, l2)\n  distance = {push}\n}}\n\n"
                ),
                (w + push) * d * h - 2.0 * 4.0 * (2.0 + push) * h,
            ),
            (
                // Both pieces move in by 1, and the notch, 2 deep, is 1.
                "a side cut in two by a notch, then pushed in by name",
                format!(
                    "{base}{notch}push inwards {{\n  face = side(plate, l2)\n  distance = -1\n}}\n\n"
                ),
                (w - 1.0) * d * h - 4.0 * 1.0 * h,
            ),
            (
                // A boss is deleted by its top; its top is two pieces,
                // and the slot between them goes with the boss.
                "a boss's top cut in two by a slot, then deleted by name",
                format!("{base}{slotted}delete gone {{\n  face = end(boss)\n}}\n\n"),
                plain,
            ),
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
        "names of changed faces: {right} right, {} refused, of 360",
        refused.len()
    );
    refused.sort();
    refused.dedup();
    for r in &refused {
        println!("  refused: {r}");
    }
    // A push moves every piece of a face that was cut in pieces, and a
    // deletion takes every piece, what a cut has left of a hole or a
    // boss among them. The count answered may not fall.
    assert!(refused.is_empty(), "{refused:?}");
    assert!(right >= 360, "{right} right, where 360 were before");
}

/// A hole of radius `rho` through a plate `h` thick at (`x`, `y`), cut by
/// the feature `bore` from the sketch `spot`.
fn bore_at(x: f64, y: f64, rho: f64, h: f64) -> String {
    format!(
        "sketch spot on xy {{\n  point o at ({x}, {y})\n  circle c centre o radius {rho}\n}}\n\nextrude bore {{\n  sketch = spot\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n"
    )
}

/// A pin of radius 1 standing at each of `places`, the plate's height,
/// and what each shares with the plate. A pin in a hole shares nothing
/// with it; a pin where a hole was filled, or never was, is all inside.
/// So the answers say which holes are there, and not only how many.
fn pins(places: &[(f64, f64)], h: f64) -> String {
    let mut out = String::new();
    for (j, (x, y)) in places.iter().enumerate() {
        out += &format!(
            "sketch at{j} on xy {{\n  point o at ({x}, {y})\n  circle c centre o radius 1\n}}\n\nextrude pin{j} {{\n  sketch = at{j}\n  distance = {h}\n}}\n\n"
        );
    }
    out += "expect volume(plate) = 1 within 100000000 %\n";
    for j in 0..places.len() {
        out += &format!("expect interference(plate, pin{j}) = 1 within 100000000 %\n");
    }
    out
}

/// A build's measures in order, or why it failed.
fn measures_of(text: &str) -> Result<Vec<f64>, String> {
    let report = build(&format!("{HEAD}{text}"));
    match report.error {
        Some(e) => Err(e.message),
        None => Ok(report
            .expectations
            .iter()
            .map(|e| e.actual.expect("measured"))
            .collect()),
    }
}

/// Holes repeated in a row, round an axis and across a plane, and one of
/// them then named, by the place it has in the pattern or as the
/// mirror's, and taken away or rounded at its rim. The name must mean
/// that hole and no other, whatever else in the document has changed:
/// pins standing in every hole's place say which holes are left. Where a
/// pattern has been made too short to have the place, the build must say
/// the name is gone.
///
/// By hand: a hole is pi rho^2 h, a pin pi h. A rim rounded to radius 1
/// takes, by Pappus, the ring swept by a unit square less a quarter
/// circle: the square's middle is rho + 1/2 from the axis, the quarter
/// circle's rho + 1 - 4 / (3 pi), so 2 pi [(rho + 1/2) - (pi / 4)
/// (rho + 1 - 4 / (3 pi))].
#[test]
fn names_through_patterns_and_mirrors() {
    let pi = std::f64::consts::PI;
    let mut rng = Rng::new(0x5041_5454);
    let (mut right, mut gone, mut refused) = (0, 0, Vec::new());
    let mut check = |what: &str, text: &str, want: &[f64]| match measures_of(text) {
        Ok(got) => {
            assert_eq!(got.len(), want.len(), "{what}\n{text}");
            for (g, w) in got.iter().zip(want) {
                assert!(
                    (g - w).abs() <= 1e-9 * w.abs() + 1e-9,
                    "{what}: measured {got:?}, not {want:?}\n{text}"
                );
            }
            right += 1;
        }
        Err(why) => refused.push(format!("{what}: {why}")),
    };
    for _ in 0..12 {
        let h = 5.0 + rng.index(5) as f64;
        let rho = 2.0 + 0.5 * rng.index(3) as f64;
        let (hole, pin) = (pi * rho * rho * h, pi * h);
        let rim = 2.0 * pi * ((rho + 0.5) - (pi / 4.0) * (rho + 1.0 - 4.0 / (3.0 * pi)));

        // A row along x.
        let (w, d) = (90.0 + rng.index(20) as f64, 40.0 + rng.index(20) as f64);
        let n = 3 + rng.index(3);
        let s = 12.0 + rng.index(4) as f64;
        let (x0, y0) = (10.0, 12.0);
        let row = |count: usize| {
            format!(
                "{}pattern row {{\n  feature = bore\n  count = {count}\n  along = x\n  spacing = {s}\n}}\n\n",
                bore_at(x0, y0, rho, h)
            )
        };
        let spots: Vec<(f64, f64)> = (0..n).map(|j| (x0 + j as f64 * s, y0)).collect();
        // What else the document does, before the pattern and after it:
        // nothing; a corner cut off the far end first; a side pushed out
        // afterwards; a second row of other holes in between.
        let corner = format!(
            "sketch nick on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude notch {{\n  sketch = nick\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w - 4.0,
            d - 4.0,
            w + 1.0,
            d - 4.0,
            w + 1.0,
            d + 1.0,
            w - 4.0,
            d + 1.0
        );
        let pushed = "push out {\n  face = side(plate, l3)\n  distance = 2\n}\n\n";
        let other = format!(
            "sketch dot on xy {{\n  point o at (10, {})\n  circle c centre o radius 1.5\n}}\n\nextrude small {{\n  sketch = dot\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\npattern smalls {{\n  feature = small\n  count = 3\n  along = x\n  spacing = 9\n}}\n\n",
            d - 12.0
        );
        let around: [(&str, String, String, f64); 4] = [
            ("alone", String::new(), String::new(), w * d * h),
            (
                "after a corner was cut off",
                corner,
                String::new(),
                w * d * h - 16.0 * h,
            ),
            (
                "before a side was pushed",
                String::new(),
                pushed.to_owned(),
                w * (d + 2.0) * h,
            ),
            (
                "beside another row",
                String::new(),
                other,
                w * d * h - 3.0 * pi * 2.25 * h,
            ),
        ];
        for (with, before, after, block) in &around {
            let base = plate(w, d, h, rng.next_u64(), None, None);
            for k in 1..=n {
                let mut want = vec![block - (n - 1) as f64 * hole];
                want.extend((0..n).map(|j| if j + 1 == k { pin } else { 0.0 }));
                check(
                    &format!("place {k} of a row of {n}, {with}, taken away"),
                    &format!(
                        "{base}{before}{}{after}delete gone {{\n  face = of(row, {k}, side(bore, c))\n}}\n\n{}",
                        row(n),
                        pins(&spots, h)
                    ),
                    &want,
                );
            }
            // The row made longer by one: every place keeps its hole.
            let k = 1 + rng.index(n);
            let longer: Vec<(f64, f64)> = (0..=n).map(|j| (x0 + j as f64 * s, y0)).collect();
            let mut want = vec![block - n as f64 * hole];
            want.extend((0..=n).map(|j| if j + 1 == k { pin } else { 0.0 }));
            check(
                &format!("place {k} of a row made longer, {with}, taken away"),
                &format!(
                    "{base}{before}{}{after}delete gone {{\n  face = of(row, {k}, side(bore, c))\n}}\n\n{}",
                    row(n + 1),
                    pins(&longer, h)
                ),
                &want,
            );
            // Its rim rounded: every hole still there.
            let mut want = vec![block - n as f64 * hole - rim];
            want.extend((0..n).map(|_| 0.0));
            check(
                &format!("place {k} of a row of {n}, {with}, rounded at its rim"),
                &format!(
                    "{base}{before}{}{after}fillet soft {{\n  body = plate\n  edges = edge(of(row, {k}, side(bore, c)), end(plate))\n  radius = 1\n}}\n\n{}",
                    row(n),
                    pins(&spots, h)
                ),
                &want,
            );
        }
        // The row cut short of the place named: the name is gone, and the
        // build says so.
        let base = plate(w, d, h, rng.next_u64(), None, None);
        let text = format!(
            "{base}{}delete gone {{\n  face = of(row, {n}, side(bore, c))\n}}\n\n{}",
            row(n - 1),
            pins(&spots[..n - 1], h)
        );
        match measures_of(&text) {
            Err(why) if why.contains(&format!("`row` has {} places, and no place {n}", n - 1)) => {
                gone += 1;
            }
            other => panic!("a place past the end of its row: {other:?}\n{text}"),
        }

        // Round an axis through the plate's middle: place j is the first
        // turned (j - 1) / n of a turn, anticlockwise seen from above,
        // which is a positive turn about +z.
        let side = 70.0 + rng.index(10) as f64;
        let (cx, cy) = (side / 2.0, side / 2.0);
        let n = [3, 4, 6][rng.index(3)];
        let base = plate(side, side, h, rng.next_u64(), None, None);
        let ring = format!(
            "{}pattern ring {{\n  feature = bore\n  count = {n}\n  around = axis({cx}, {cy}, 0, 0, 0, 1)\n}}\n\n",
            bore_at(cx + 15.0, cy, rho, h)
        );
        let spots: Vec<(f64, f64)> = (0..n)
            .map(|j| {
                let (sin, cos) = mogambo_math::scalar::sin_cos(2.0 * pi * j as f64 / n as f64);
                (cx + 15.0 * cos, cy + 15.0 * sin)
            })
            .collect();
        for k in 1..=n {
            let mut want = vec![side * side * h - (n - 1) as f64 * hole];
            want.extend((0..n).map(|j| if j + 1 == k { pin } else { 0.0 }));
            check(
                &format!("place {k} of a ring of {n}, taken away"),
                &format!(
                    "{base}{ring}delete gone {{\n  face = of(ring, {k}, side(bore, c))\n}}\n\n{}",
                    pins(&spots, h)
                ),
                &want,
            );
        }

        // Across the plane y = d / 2: the mirror's hole is at d - y0.
        let base = plate(w, d, h, rng.next_u64(), None, None);
        let mirror = format!(
            "{}mirror other {{\n  feature = bore\n  across = plane(0, {}, 0, 0, 1, 0)\n}}\n\n",
            bore_at(x0, y0, rho, h),
            d / 2.0
        );
        let spots = [(x0, y0), (x0, d - y0)];
        let both = w * d * h - 2.0 * hole;
        check(
            "a mirror's hole, taken away",
            &format!(
                "{base}{mirror}delete gone {{\n  face = of(other, side(bore, c))\n}}\n\n{}",
                pins(&spots, h)
            ),
            &[both + hole, 0.0, pin],
        );
        check(
            "the hole a mirror repeats, taken away, the mirror's left",
            &format!(
                "{base}{mirror}delete gone {{\n  face = side(bore, c)\n}}\n\n{}",
                pins(&spots, h)
            ),
            &[both + hole, pin, 0.0],
        );
        check(
            "a mirror's hole, rounded at its rim, after a side was pushed",
            &format!(
                "{base}{mirror}push out {{\n  face = side(plate, l2)\n  distance = 2\n}}\n\nfillet soft {{\n  body = plate\n  edges = edge(of(other, side(bore, c)), end(plate))\n  radius = 1\n}}\n\n{}",
                pins(&spots, h)
            ),
            &[(w + 2.0) * d * h - 2.0 * hole - rim, 0.0, 0.0],
        );
    }
    println!(
        "names through patterns and mirrors: {right} right, {gone} gone and said so, {} refused, of {}",
        refused.len(),
        right + gone + refused.len()
    );
    refused.sort();
    refused.dedup();
    for r in refused.iter().take(12) {
        println!("  refused: {r}");
    }
    assert!(refused.is_empty(), "{refused:?}");
    assert!(
        right >= 379 && gone == 12,
        "{right} right and {gone} gone, where 379 and 12 were before"
    );
}

/// A box from (`x0`, `y0`, `z0`) to (`x1`, `y1`, `z1`) as a body of its
/// own called `name`, to see what stands in that place.
fn probe(name: &str, [x0, y0, z0]: [f64; 3], [x1, y1, z1]: [f64; 3]) -> String {
    format!(
        "sketch {name}_s on plane(origin: (0, 0, {z0}), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point a at ({x0}, {y0})\n  point b at ({x1}, {y0})\n  point c at ({x1}, {y1})\n  point d at ({x0}, {y1})\n  line ab from a to b\n  line bc from b to c\n  line cd from c to d\n  line da from d to a\n}}\n\nextrude {name} {{\n  sketch = {name}_s\n  distance = {}\n}}\n\n",
        z1 - z0
    )
}

/// A post repeated as a whole body, in a row and in a row of rows, and a
/// hole reflected and the reflection repeated; and a face of one copy
/// then named, by the place it has, and pushed, drilled into, or pushed
/// after a later cut split it in two. Every post of a row has the same
/// size, so the volume cannot say which was changed: a small body stands
/// where each post's change would be, and what it shares with the row
/// says which. Figures by hand: a post is a b h; a push adds the face's
/// area times how far; a notch 2 wide and 1 deep takes 2 h, and is deeper
/// by the push after it.
#[test]
fn names_through_patterns_of_bodies_and_of_mirrors() {
    let pi = std::f64::consts::PI;
    let mut rng = Rng::new(0x424F_4459);
    let (mut right, mut refused) = (0, Vec::new());
    let mut check = |what: &str, text: &str, want: &[f64]| match measures_of(text) {
        Ok(got) => {
            assert_eq!(got.len(), want.len(), "{what}\n{text}");
            for (g, w) in got.iter().zip(want) {
                assert!(
                    (g - w).abs() <= 1e-9 * w.abs() + 1e-9,
                    "{what}: measured {got:?}, not {want:?}\n{text}"
                );
            }
            right += 1;
        }
        Err(why) => refused.push(format!("{what}: {why}")),
    };
    for _ in 0..10 {
        let (a, b, h) = (
            8.0 + rng.index(4) as f64,
            6.0 + rng.index(3) as f64,
            4.0 + rng.index(3) as f64,
        );
        let n = 3 + rng.index(2);
        let s = a + 4.0 + rng.index(3) as f64;
        let p = 1.0 + rng.index(2) as f64;
        let post = format!(
            "sketch base on xy {{\n  point a at (0, 0)\n  point b at ({a}, 0)\n  point c at ({a}, {b})\n  point d at (0, {b})\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude post {{\n  sketch = base\n  distance = {h}\n}}\n\npattern row {{\n  body = post\n  count = {n}\n  along = x\n  spacing = {s}\n}}\n\n"
        );
        let one = a * b * h;
        let measures = |probes: usize| {
            let mut out = String::from("expect volume(post) = 1 within 100000000 %\n");
            for j in 0..probes {
                out += &format!("expect interference(post, see{j}) = 1 within 100000000 %\n");
            }
            out
        };
        // Over each post's top, beside each post's side at x = a, and
        // down each post's middle.
        let above: String = (0..n)
            .map(|j| {
                let x = j as f64 * s;
                probe(
                    &format!("see{j}"),
                    [x + 1.0, 1.0, h],
                    [x + 3.0, 3.0, h + 1.0],
                )
            })
            .collect();
        let beside: String = (0..n)
            .map(|j| {
                let x = j as f64 * s + a;
                probe(&format!("see{j}"), [x, 0.0, 0.0], [x + 1.0, 2.0, h])
            })
            .collect();
        let within: String = (0..n)
            .map(|j| {
                let x = j as f64 * s + a / 2.0;
                probe(
                    &format!("see{j}"),
                    [x - 0.5, b / 2.0 - 0.5, 0.0],
                    [x + 0.5, b / 2.0 + 0.5, h],
                )
            })
            .collect();
        for k in 1..=n {
            let at = |hit: f64, miss: f64| -> Vec<f64> {
                (0..n)
                    .map(|j| if j + 1 == k { hit } else { miss })
                    .collect()
            };
            let mut want = vec![n as f64 * one + a * b * p];
            want.extend(at(4.0, 0.0));
            check(
                &format!("the top of post {k} of {n}, pushed"),
                &format!(
                    "{post}push up {{\n  face = of(row, {k}, end(post))\n  distance = {p}\n}}\n\n{above}{}",
                    measures(n)
                ),
                &want,
            );
            let mut want = vec![n as f64 * one + b * h * p];
            want.extend(at(2.0 * h, 0.0));
            check(
                &format!("a side of post {k} of {n}, pushed"),
                &format!(
                    "{post}push out {{\n  face = of(row, {k}, side(post, l2))\n  distance = {p}\n}}\n\n{beside}{}",
                    measures(n)
                ),
                &want,
            );
            // A hole of radius 1 down the middle of the post, drawn on
            // its top in the top's own coordinates, which are the
            // profile's under it. The probe is a prism a unit square
            // across down the same middle: its corners are 0.71 from the
            // axis, so the hole holds all of it, and a post with no hole
            // holds all of it too.
            let mut want = vec![n as f64 * one - pi * h];
            want.extend(at(0.0, h));
            check(
                &format!("the top of post {k} of {n}, drilled into"),
                &format!(
                    "{post}sketch dot on of(row, {k}, end(post)) {{\n  point o at ({}, {})\n  circle c centre o radius 1\n}}\n\nextrude drill {{\n  sketch = dot\n  distance = -{h}\n  operation = cut\n  body = post\n}}\n\n{within}{}",
                    a / 2.0,
                    b / 2.0,
                    measures(n)
                ),
                &want,
            );
            // A notch 2 wide and 1 deep cut into the side of post k at
            // x = a, about its middle, and the side then pushed by name:
            // both pieces of it move, and the notch is deeper by as much.
            let x = (k - 1) as f64 * s + a;
            let notch = format!(
                "sketch nick on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude notch {{\n  sketch = nick\n  distance = {h}\n  operation = cut\n  body = post\n}}\n\n",
                x - 1.0,
                b / 2.0 - 1.0,
                x + 1.0,
                b / 2.0 - 1.0,
                x + 1.0,
                b / 2.0 + 1.0,
                x - 1.0,
                b / 2.0 + 1.0
            );
            let mut want = vec![n as f64 * one + b * h * p - 2.0 * (1.0 + p) * h];
            want.extend(at(2.0 * h, 0.0));
            check(
                &format!("a side of post {k} of {n}, cut in two by a notch and then pushed"),
                &format!(
                    "{post}{notch}push out {{\n  face = of(row, {k}, side(post, l2))\n  distance = {p}\n}}\n\n{beside}{}",
                    measures(n)
                ),
                &want,
            );
        }
        // A second row of the whole row, further along y, and the top of
        // one of its posts.
        let k = 1 + rng.index(n);
        let over: String = (0..n)
            .map(|j| {
                let x = j as f64 * s;
                probe(
                    &format!("see{j}"),
                    [x + 1.0, b + 4.0, h],
                    [x + 3.0, b + 6.0, h + 1.0],
                )
            })
            .collect();
        let mut want = vec![2.0 * n as f64 * one + a * b * p];
        want.extend((0..n).map(|j| if j + 1 == k { 4.0 } else { 0.0 }));
        check(
            &format!("the top of post {k} of the second row of rows, pushed"),
            &format!(
                "{post}pattern again {{\n  body = post\n  count = 2\n  along = y\n  spacing = {}\n}}\n\npush up {{\n  face = of(again, 2, of(row, {k}, end(post)))\n  distance = {p}\n}}\n\n{over}{}",
                b + 3.0,
                measures(n)
            ),
            &want,
        );

        // A hole reflected, and the reflection repeated in a row.
        let (w, d) = (90.0 + rng.index(20) as f64, 40.0 + rng.index(20) as f64);
        let rho = 2.0 + 0.5 * rng.index(3) as f64;
        let base = plate(w, d, h, rng.next_u64(), None, None);
        let mirrored = format!(
            "{}mirror other {{\n  feature = bore\n  across = plane(0, {}, 0, 0, 1, 0)\n}}\n\npattern row {{\n  feature = other\n  count = 3\n  along = x\n  spacing = {s}\n}}\n\n",
            bore_at(10.0, 12.0, rho, h),
            d / 2.0
        );
        let spots = [
            (10.0, 12.0),
            (10.0, d - 12.0),
            (10.0 + s, d - 12.0),
            (10.0 + 2.0 * s, d - 12.0),
        ];
        let (hole, pin) = (pi * rho * rho * h, pi * h);
        check(
            "a mirror's hole repeated in a row",
            &format!("{base}{mirrored}{}", pins(&spots, h)),
            &[w * d * h - 4.0 * hole, 0.0, 0.0, 0.0, 0.0],
        );
        for k in 1..=3 {
            let mut want = vec![w * d * h - 3.0 * hole];
            want.extend((0..4).map(|j| if j == k { pin } else { 0.0 }));
            check(
                &format!("place {k} of a row of a mirror's hole, taken away"),
                &format!(
                    "{base}{mirrored}delete gone {{\n  face = of(row, {k}, of(other, side(bore, c)))\n}}\n\n{}",
                    pins(&spots, h)
                ),
                &want,
            );
        }
    }
    println!(
        "names through patterns of bodies and of mirrors: {right} right, {} refused",
        refused.len()
    );
    refused.sort();
    refused.dedup();
    for r in refused.iter().take(12) {
        println!("  refused: {r}");
    }
    assert!(refused.is_empty(), "{refused:?}");
    assert!(right >= 182, "{right} right, where 182 were before");
}

/// What cannot be repeated says so. A pattern of a mirror once brought
/// the whole program down, and is now made; these are the ones that are
/// refused, each with its reason.
#[test]
fn what_cannot_be_repeated_is_refused_with_a_reason() {
    let base = plate(80.0, 40.0, 6.0, 1, None, None);
    let bore = bore_at(10.0, 10.0, 3.0, 6.0);
    let row = "pattern row {\n  feature = bore\n  count = 3\n  along = x\n  spacing = 15\n}\n\n";
    for (what, text, reason) in [
        (
            "a pattern of a push",
            format!(
                "{base}push out {{\n  face = side(plate, l2)\n  distance = 1\n}}\n\npattern more {{\n  feature = out\n  count = 2\n  along = y\n  spacing = 8\n}}\n\n"
            ),
            "is not drawn from a sketch and cannot be repeated",
        ),
        (
            "a pattern of a pattern of a feature",
            format!(
                "{base}{bore}{row}pattern more {{\n  feature = row\n  count = 2\n  along = y\n  spacing = 8\n}}\n\n"
            ),
            "is itself a pattern",
        ),
        (
            "a mirror of a pattern",
            format!(
                "{base}{bore}{row}mirror back {{\n  feature = row\n  across = plane(0, 20, 0, 0, 1, 0)\n}}\n\n"
            ),
            "is not an extrusion or revolution",
        ),
    ] {
        match volume_of(&text) {
            Err(why) => assert!(why.contains(reason), "{what}: {why}"),
            Ok(v) => panic!("{what}: built, {v}"),
        }
    }
}

/// Round holes and bosses that other features have cut into, deleted by
/// what is left of their walls or tops. Each goes as it would if the
/// faces that cut it ran on, so by hand what is left is the plate, less
/// whatever else was cut from it.
#[test]
fn holes_and_bosses_that_were_cut_into_are_deleted() {
    let mut rng = Rng::new(0x0043_5554);
    let (mut right, mut refused) = (0, Vec::new());
    for case in 0..10 {
        let w = 40.0 + rng.index(20) as f64;
        let d = 40.0 + rng.index(20) as f64;
        let h = 5.0 + rng.index(5) as f64;
        let base = plate(w, d, h, rng.next_u64(), None, None);
        let plain = w * d * h;
        let boss = "sketch up on end(plate) {\n  point o at (12, 12)\n  circle c centre o radius 4\n}\n\nextrude boss {\n  sketch = up\n  distance = 3\n  operation = join\n  body = plate\n}\n\n";
        // A box cut from the boss alone, from the plate's top up.
        let bite = |x0: f64, x1: f64| {
            format!(
                "sketch cut on plane(origin: (0, 0, {h}), normal: (0, 0, 1), x: (1, 0, 0)) {{\n  point p at ({x0}, 6)\n  point q at ({x1}, 6)\n  point r at ({x1}, 18)\n  point s at ({x0}, 18)\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slot {{\n  sketch = cut\n  distance = 3\n  operation = cut\n  body = plate\n}}\n\n"
            )
        };
        // A slot 2 wide across the hole in the middle, half the plate
        // deep from its top.
        let part_way = format!(
            "sketch cut on end(plate) {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slot {{\n  sketch = cut\n  distance = -{}\n  operation = cut\n  body = plate\n}}\n\n",
            w / 2.0 - 1.0,
            d / 2.0 - 5.0,
            w / 2.0 + 1.0,
            d / 2.0 - 5.0,
            w / 2.0 + 1.0,
            d / 2.0 + 5.0,
            w / 2.0 - 1.0,
            d / 2.0 + 5.0,
            h / 2.0
        );
        let gone = |face: &str| format!("delete gone {{\n  face = {face}\n}}\n\n");
        // Three holes in a row, 12 apart, and a slot 2 wide and 10 long
        // through the second.
        let row = format!(
            "{}pattern row {{\n  feature = bore\n  count = 3\n  along = x\n  spacing = 12\n}}\n\nsketch through on xy {{\n  point p at (21, 7)\n  point q at (23, 7)\n  point r at (23, 17)\n  point s at (21, 17)\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slit {{\n  sketch = through\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            bore_at(10.0, 12.0, 3.0, h)
        );
        // A second hole, of radius 2, overlapping the one in the middle.
        let second = format!(
            "sketch spot2 on xy {{\n  point o at ({}, {})\n  circle c centre o radius 2\n}}\n\nextrude bore2 {{\n  sketch = spot2\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            w / 2.0 + 4.0,
            d / 2.0
        );
        let cases: [(&str, String, Option<f64>); 9] = [
            (
                // What cuts the hole's wall here is round, and how a
                // round face would run on is not worked out.
                "a hole another hole has cut into",
                format!(
                    "{base}{}{second}{}",
                    bore_at(w / 2.0, d / 2.0, 3.0, h),
                    gone("side(bore, c)")
                ),
                None,
            ),
            (
                // The second hole goes; the first, the third and the
                // slot stay.
                "the second of a row of holes, cut in two by a slot, by its place",
                format!("{base}{row}{}", gone("of(row, 2, side(bore, c))")),
                Some(plain - 2.0 * 9.0 * std::f64::consts::PI * h - 20.0 * h),
            ),
            (
                "a half-round notch in the plate's side",
                format!(
                    "{base}{}{}",
                    bore_at(w, d / 2.0, 3.0, h),
                    gone("side(bore, c)")
                ),
                Some(plain),
            ),
            (
                "a quarter-round off the plate's corner",
                format!("{base}{}{}", bore_at(w, d, 3.0, h), gone("side(bore, c)")),
                Some(plain),
            ),
            (
                "a boss cut in two by a slot its whole height, by its wall",
                format!("{base}{boss}{}{}", bite(11.0, 13.0), gone("side(boss, c)")),
                Some(plain),
            ),
            (
                "a boss with a flat cut off it, by its wall",
                format!("{base}{boss}{}{}", bite(14.0, 20.0), gone("side(boss, c)")),
                Some(plain),
            ),
            (
                "a boss with a flat cut off it, by its top",
                format!("{base}{boss}{}{}", bite(14.0, 20.0), gone("end(boss)")),
                Some(plain),
            ),
            (
                "a boss cut in two by a slot its whole height, by its top",
                format!("{base}{boss}{}{}", bite(11.0, 13.0), gone("end(boss)")),
                Some(plain),
            ),
            (
                // The hole goes, under the slot too, and the slot stays:
                // 2 wide, 10 long and half the plate deep.
                "a hole with a slot across it part of the way down",
                format!(
                    "{base}{}{part_way}{}",
                    bore_at(w / 2.0, d / 2.0, 3.0, h),
                    gone("side(bore, c)")
                ),
                Some(plain - 20.0 * h / 2.0),
            ),
        ];
        for (what, text, want) in cases {
            match (volume_of(&text), want) {
                (Ok(got), Some(want)) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "{case}, {what}: {got}, not {want}\n{text}"
                    );
                    right += 1;
                }
                (Ok(got), None) => panic!("{case}, {what}: built, {got}\n{text}"),
                (Err(why), _) => refused.push(format!("{what}: {why}")),
            }
        }
    }
    println!(
        "holes and bosses cut into: {right} right, {} refused, of 90",
        refused.len()
    );
    // The ten refused are the hole that another hole cut into.
    assert_eq!((right, refused.len()), (80, 10), "{refused:?}");
    assert!(
        refused.iter().all(|r| {
            r.starts_with("a hole another hole has cut into")
                && r.contains("is not a piece of a round hole or boss cut by flat faces")
        }),
        "{refused:?}"
    );
}

/// A face in pieces that nothing tells apart: the pieces share a name
/// and are numbered, and each answers to the name, for every feature
/// that takes a face by name. Once only a deletion did not reach them
/// all; a push, a round and a sketch found none.
///
/// A plate with a hole of radius 3 through its middle and a slot 2 wide
/// and 10 long through the same middle: the slot's long sides are each
/// two pieces, one either side of the hole, named alike. By hand, what
/// is cut is the hole and the slot less what they share; a circle of
/// radius 3 has 9 acos(1/3) - sqrt 8 beyond a line 1 from its centre, so
/// hole and slot together are 20 and two of those. Each piece of a side
/// is 5 - sqrt 8 long.
#[test]
fn a_face_in_numbered_pieces_answers_to_its_name() {
    let pi = std::f64::consts::PI;
    let root8 = 8.0f64.sqrt();
    let beyond = 9.0 * mogambo_math::scalar::acos(1.0 / 3.0) - root8;
    let mut rng = Rng::new(0x004E_554D);
    let (mut right, mut refused) = (0, Vec::new());
    for case in 0..10 {
        let w = 40.0 + rng.index(20) as f64;
        let d = 40.0 + rng.index(20) as f64;
        let h = 5.0 + rng.index(5) as f64;
        let p = 0.5 + 0.5 * rng.index(3) as f64;
        let (cx, cy) = (w / 2.0, d / 2.0);
        let base = format!(
            "{}{}sketch through on xy {{\n  point p at ({}, {})\n  point q at ({}, {})\n  point r at ({}, {})\n  point s at ({}, {})\n  line pq from p to q\n  line qr from q to r\n  line rs from r to s\n  line sp from s to p\n}}\n\nextrude slit {{\n  sketch = through\n  distance = {h}\n  operation = cut\n  body = plate\n}}\n\n",
            plate(w, d, h, rng.next_u64(), None, None),
            bore_at(cx, cy, 3.0, h),
            cx - 1.0,
            cy - 5.0,
            cx + 1.0,
            cy - 5.0,
            cx + 1.0,
            cy + 5.0,
            cx - 1.0,
            cy + 5.0
        );
        let cut = w * d * h - (20.0 + 2.0 * beyond) * h;
        let piece = 5.0 - root8;
        // A round of radius 0.5 along the top of both pieces. Each runs
        // from the slot's end to the hole, whose wall it meets on a
        // slant: s out from the side, the plate starts where the hole's
        // circle is, sqrt(9 - (1 + s)^2) from the middle, and the round
        // takes 0.5 - sqrt(0.25 - (0.5 - s)^2) off the top there.
        let rho = 0.5;
        let n = 2000;
        let step = rho / f64::from(n);
        let off = |s: f64| {
            (5.0 - (9.0 - (1.0 + s) * (1.0 + s)).sqrt())
                * (rho - (rho * rho - (rho - s) * (rho - s)).max(0.0).sqrt())
        };
        let mut sum = off(0.0) + off(rho);
        for k in 1..n {
            sum += off(f64::from(k) * step) * if k % 2 == 1 { 4.0 } else { 2.0 };
        }
        let rounded = 2.0 * sum * step / 3.0;
        // A second plate, with a groove of radius 2 half round along
        // the whole of its top, down the middle: the top is two pieces,
        // named alike, and the groove's wall stands square to them where
        // they meet. The groove takes half a cylinder, 2 pi d.
        let grooved = format!(
            "{}sketch round on plane(origin: ({cx}, 0, {h}), normal: (0, 1, 0), x: (1, 0, 0)) {{\n  point o at (0, 0)\n  circle c centre o radius 2\n}}\n\nextrude groove {{\n  sketch = round\n  distance = {d}\n  operation = cut\n  body = plate\n}}\n\n",
            plate(w, d, h, rng.next_u64(), None, None)
        );
        let trough = w * d * h - 2.0 * pi * d;
        let cases: [(&str, String, Option<f64>); 7] = [
            (
                // Both pieces rise by p, and the groove's wall is
                // carried on as the cylinder it is, closing in over the
                // groove: between the top and p above it the circle of
                // radius 2 about a point of the top takes
                // p sqrt(4 - p^2) + 4 asin(p / 2), and the rest of the
                // plate's width is filled.
                "a top in two numbered pieces, pushed up",
                format!("{grooved}push up {{\n  face = end(plate)\n  distance = {p}\n}}\n\n"),
                Some(
                    trough
                        + d * (w * p
                            - p * (4.0 - p * p).sqrt()
                            - 4.0 * mogambo_math::scalar::asin(p / 2.0)),
                ),
            ),
            (
                // The long edge of each piece, where it meets the
                // plate's sides that run beside the groove.
                "a top in two numbered pieces, rounded along both its long edges",
                format!(
                    "{grooved}fillet soft {{\n  body = plate\n  edges = all(edge(end(plate), side(plate, l2)), edge(end(plate), side(plate, l4)))\n  radius = {rho}\n}}\n\n"
                ),
                Some(trough - 2.0 * (1.0 - pi / 4.0) * rho * rho * d),
            ),
            (
                // A boss of radius 1 and height 2 on one piece, drawn in
                // the top's own coordinates, which are the profile's.
                "a top in two numbered pieces, drawn on",
                format!(
                    "{grooved}sketch mark on end(plate) {{\n  point o at (3, {})\n  circle k centre o radius 1\n}}\n\nextrude peg {{\n  sketch = mark\n  distance = 2\n  operation = join\n  body = plate\n}}\n\n",
                    d / 2.0
                ),
                Some(trough + 2.0 * pi),
            ),
            (
                // Each piece ends at the groove's wall, which is round
                // and comes to it on a slant at the mouth.
                "a top in two numbered pieces, rounded along its short edges",
                format!(
                    "{grooved}fillet soft {{\n  body = plate\n  edges = edge(end(plate), side(plate, l1))\n  radius = {rho}\n}}\n\n"
                ),
                None,
            ),
            (
                // The hole's wall meets each piece of the slot's side on
                // a slant, and is carried on as the hole it is. Each
                // piece goes back by p, from the slot's end, 5 from the
                // middle, to the hole's circle: s out from the middle
                // line that is sqrt(9 - s^2), whose integral is half of
                // s sqrt(9 - s^2) + 9 asin(s / 3). Two pieces, the
                // plate's height, and all of it taken from the plate.
                "a slot's side in two numbered pieces beside a hole, pushed in",
                format!("{base}push wider {{\n  face = side(slit, qr)\n  distance = -{p}\n}}\n\n"),
                Some({
                    let f = |s: f64| {
                        s * (9.0 - s * s).sqrt() + 9.0 * mogambo_math::scalar::asin(s / 3.0)
                    };
                    cut - 2.0 * h * (5.0 * p - 0.5 * (f(1.0 + p) - f(1.0)))
                }),
            ),
            (
                // A peg of radius 0.5 standing 1 out of one piece, into
                // the slot. The side's own sketch has its origin at q, x
                // along the side and y down the plate: (1, h / 2) is 1
                // along from the slot's end and half way down, on the
                // piece that end of the hole.
                "a slot's side in two numbered pieces beside a hole, drawn on",
                format!(
                    "{base}sketch mark on side(slit, qr) {{\n  point o at (1, {})\n  circle k centre o radius 0.5\n}}\n\nextrude peg {{\n  sketch = mark\n  distance = 1\n  operation = join\n  body = plate\n}}\n\n",
                    h / 2.0
                ),
                Some(cut + pi * 0.25),
            ),
            (
                // Each piece's top edge ends at the hole's wall, which
                // is round: run on to it, the round would take what is
                // worked out above, and stopping square at the edge's
                // end it would leave a sliver. It is refused.
                "a slot's side in two numbered pieces beside a hole, rounded along its top",
                format!(
                    "{base}fillet soft {{\n  body = plate\n  edges = edge(side(slit, qr), end(plate))\n  radius = {rho}\n}}\n\n"
                ),
                None,
            ),
        ];
        let _ = (cut - rounded, piece);
        for (what, text, want) in cases {
            match (volume_of(&text), want) {
                (Ok(got), Some(want)) => {
                    assert!(
                        (got - want).abs() <= 1e-9 * want,
                        "{case}, {what}: {got}, not {want}\n{text}"
                    );
                    right += 1;
                }
                (Ok(got), None) => panic!("{case}, {what}: built, {got}\n{text}"),
                (Err(why), Some(_)) => panic!("{case}, {what}: refused: {why}\n{text}"),
                (Err(why), None) => refused.push(format!("{what}: {why}")),
            }
        }
    }
    println!(
        "a face in numbered pieces: {right} right, {} refused, of 70",
        refused.len()
    );
    refused.sort();
    refused.dedup();
    for r in &refused {
        println!("  refused: {r}");
    }
    assert_eq!((right, refused.len()), (50, 2), "{refused:?}");
    assert!(
        refused.iter().all(|r| {
            r.contains("which is not flat and square to it")
                || r.contains("is round and does not stand square to")
        }),
        "{refused:?}"
    );
}
