//! Fillets pushed to where they stop being easy: one of the problems
//! solid modellers struggle with (the hard-problems section of
//! `docs/parity.md`).
//!
//! A radius swept up to the size of the face beside it, where the face is
//! used up, and past it, where no fillet exists; three edges meeting at a
//! corner; inside and outside corners together; the rim of a hole up to
//! the depth of the hole. Every figure is a closed form. A fillet that
//! cannot exist must be refused; one that can must be right.

use mogambo_document::build;

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n";
const PI: f64 = std::f64::consts::PI;

/// What a square corner of side `r` loses to a round of radius `r`.
fn corner(r: f64) -> f64 {
    (1.0 - PI / 4.0) * r * r
}

/// A block `w` by `d` by `h` with corners a, b, c, d and sides l1 (y = 0),
/// l2 (x = w), l3 (y = d), l4 (x = 0).
fn block(w: f64, d: f64, h: f64) -> String {
    format!(
        "sketch base on xy {{\n  point a at (0, 0)\n  point b at ({w}, 0)\n  point c at ({w}, {d})\n  point d at (0, {d})\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude part {{\n  sketch = base\n  distance = {h}\n}}\n\n"
    )
}

fn volume_of(text: &str) -> Result<f64, String> {
    let report = build(&format!(
        "{HEAD}{text}expect volume(part) = 1 within 100000000 %\n"
    ));
    match report.error {
        Some(e) => Err(e.message),
        None => Ok(report.expectations[0].actual.expect("measured")),
    }
}

/// How a set came out.
#[derive(Default)]
struct Tally {
    right: usize,
    refused: Vec<String>,
    refused_rightly: usize,
}

impl Tally {
    /// A fillet that exists: right, or refused.
    fn can(&mut self, what: &str, text: &str, want: f64) {
        match volume_of(text) {
            Ok(got) => {
                assert!(
                    (got - want).abs() <= 1e-9 * want,
                    "{what}: {got}, not {want}"
                );
                self.right += 1;
            }
            Err(why) => self.refused.push(format!("{what}: {why}")),
        }
    }

    /// A fillet that cannot exist: it must be refused.
    fn cannot(&mut self, what: &str, text: &str) {
        match volume_of(text) {
            Ok(got) => panic!("{what}: built to {got}, though no such fillet exists"),
            Err(_) => self.refused_rightly += 1,
        }
    }

    fn settle(&self, set: &str, at_least: usize) {
        println!(
            "{set}: {} right, {} refused that could be made, {} refused that could not",
            self.right,
            self.refused.len(),
            self.refused_rightly
        );
        for r in &self.refused {
            println!("  refused: {r}");
        }
        assert!(
            self.right >= at_least,
            "{set}: {} right, where {at_least} were before",
            self.right
        );
    }
}

#[test]
fn a_radius_up_to_the_face_beside_it_and_past_it() {
    let mut tally = Tally::default();
    let (w, d, h) = (20.0, 30.0, 8.0);
    let plain = w * d * h;
    // One upright edge, between the 20 side and the 30 side. The round
    // takes up to the whole of the 20 side, at a radius of 20, where that
    // side is gone; past it there is no such round.
    for r in [0.001, 0.1, 1.0, 5.0, 10.0, 19.0, 19.999, 20.0] {
        let text = format!(
            "{}fillet soft {{\n  body = part\n  edges = edge(side(part, l1), side(part, l2))\n  radius = {r}\n}}\n\n",
            block(w, d, h)
        );
        tally.can(
            &format!("one edge rounded at {r}"),
            &text,
            plain - corner(r) * h,
        );
    }
    for r in [20.001, 25.0, 100.0] {
        let text = format!(
            "{}fillet soft {{\n  body = part\n  edges = edge(side(part, l1), side(part, l2))\n  radius = {r}\n}}\n\n",
            block(w, d, h)
        );
        tally.cannot(
            &format!("one edge rounded at {r}, wider than the side beside it"),
            &text,
        );
    }
    // All four upright edges. At a radius of 10 the two 20 sides are used
    // up between their rounds and the block's ends are half cylinders;
    // past it the rounds would overlap.
    let four = "all(edge(side(part, l1), side(part, l2)), edge(side(part, l2), side(part, l3)), edge(side(part, l3), side(part, l4)), edge(side(part, l4), side(part, l1)))";
    for r in [0.5, 3.0, 9.0, 9.999, 10.0] {
        let text = format!(
            "{}fillet soft {{\n  body = part\n  edges = {four}\n  radius = {r}\n}}\n\n",
            block(w, d, h)
        );
        tally.can(
            &format!("four edges rounded at {r}"),
            &text,
            plain - 4.0 * corner(r) * h,
        );
    }
    for r in [10.001, 12.0] {
        let text = format!(
            "{}fillet soft {{\n  body = part\n  edges = {four}\n  radius = {r}\n}}\n\n",
            block(w, d, h)
        );
        tally.cannot(
            &format!("four edges rounded at {r}, more than half the side between"),
            &text,
        );
    }
    tally.settle("a radius up to the face beside it", 13);
}

#[test]
fn three_edges_at_a_corner_and_inside_corners() {
    let mut tally = Tally::default();
    let (w, d, h) = (20.0, 30.0, 8.0);
    let plain = w * d * h;
    // The three edges that meet at the corner over point b, rounded alike:
    // each loses a square corner less a quarter circle along its length
    // short of the corner, and the corner itself is a cube of the radius
    // less an eighth of a ball. Up to the block's height, 8, where the
    // upright edge is all corner.
    let three = "all(edge(side(part, l1), side(part, l2)), edge(side(part, l1), end(part)), edge(side(part, l2), end(part)))";
    for r in [0.5, 2.0, 5.0, 7.999, 8.0] {
        let text = format!(
            "{}fillet soft {{\n  body = part\n  edges = {three}\n  radius = {r}\n}}\n\n",
            block(w, d, h)
        );
        let want = plain - corner(r) * (w + d + h - 3.0 * r) - (1.0 - PI / 6.0) * r * r * r;
        tally.can(
            &format!("three edges at a corner rounded at {r}"),
            &text,
            want,
        );
    }
    // An L: a 30 by 30 block with a 15 by 15 corner cut out of it, 8
    // high. Its inside upright edge rounded gains what an outside one
    // loses; and with the outside edge across from it rounded too.
    let ell = "sketch base on xy {\n  point a at (0, 0)\n  point b at (30, 0)\n  point c at (30, 15)\n  point d at (15, 15)\n  point e at (15, 30)\n  point f at (0, 30)\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to e\n  line l5 from e to f\n  line l6 from f to a\n}\n\nextrude part {\n  sketch = base\n  distance = 8\n}\n\n";
    let ell_plain = (900.0 - 225.0) * 8.0;
    for r in [0.5, 3.0, 10.0, 14.999, 15.0] {
        let text = format!(
            "{ell}fillet soft {{\n  body = part\n  edges = edge(side(part, l3), side(part, l4))\n  radius = {r}\n}}\n\n"
        );
        tally.can(
            &format!("an inside edge rounded at {r}"),
            &text,
            ell_plain + corner(r) * 8.0,
        );
        let text = format!(
            "{ell}fillet soft {{\n  body = part\n  edges = all(edge(side(part, l3), side(part, l4)), edge(side(part, l6), side(part, l1)))\n  radius = {r}\n}}\n\n"
        );
        tally.can(
            &format!("an inside and an outside edge rounded at {r}"),
            &text,
            ell_plain,
        );
    }
    tally.cannot(
        "an inside edge rounded at 16, wider than the faces beside it",
        &format!("{ell}fillet soft {{\n  body = part\n  edges = edge(side(part, l3), side(part, l4))\n  radius = 16\n}}\n\n"),
    );
    tally.settle("corners", 15);
}

#[test]
fn the_rim_of_a_hole() {
    let mut tally = Tally::default();
    // A plate 40 by 40 by 10 with a hole of radius 6 through its middle,
    // and the hole's rim on the plate's end rounded. By Pappus: the
    // corner's area, a square of the radius less a quarter circle, times
    // the path of its centre round the hole. That centre lies
    // r (5/6 - pi/4) / (1 - pi/4) out from the hole's wall.
    let plate = format!(
        "{}sketch spot on xy {{\n  point o at (20, 20)\n  circle c centre o radius 6\n}}\n\nextrude bore {{\n  sketch = spot\n  distance = 10\n  operation = cut\n  body = part\n}}\n\n",
        block(40.0, 40.0, 10.0)
    );
    let plain = 16000.0 - 36.0 * PI * 10.0;
    for r in [0.1, 1.0, 5.0, 9.999, 10.0] {
        let out = r * (5.0 / 6.0 - PI / 4.0) / (1.0 - PI / 4.0);
        let text = format!(
            "{plate}fillet soft {{\n  body = part\n  edges = edge(side(bore, c), end(part))\n  radius = {r}\n}}\n\n"
        );
        tally.can(
            &format!("a hole's rim rounded at {r}"),
            &text,
            plain - 2.0 * PI * (6.0 + out) * corner(r),
        );
    }
    tally.cannot(
        "a hole's rim rounded at 10.5, deeper than the hole",
        &format!("{plate}fillet soft {{\n  body = part\n  edges = edge(side(bore, c), end(part))\n  radius = 10.5\n}}\n\n"),
    );
    tally.settle("the rim of a hole", 5);
}
