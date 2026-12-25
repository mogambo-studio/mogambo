//! Shells whose walls are made thicker until there is no room left: one
//! of the problems solid modellers struggle with (the hard-problems
//! section of `docs/parity.md`).
//!
//! Hollowing a body offsets its faces inward by the wall's thickness. As
//! the wall thickens the inside shrinks, and at half the narrowest width
//! it is gone; past that the offset faces have passed through one
//! another, and a modeller that does not notice makes a body that passes
//! through itself. Every figure is a closed form: the body less its
//! inside. A wall with no room for an inside must be refused.

use mogambo_document::build;

const HEAD: &str = "mogambo 0\nunits mm\nkernel 1\n";
const PI: f64 = std::f64::consts::PI;

fn volume_of(text: &str) -> Result<f64, String> {
    let report = build(&format!(
        "{HEAD}{text}expect volume(part) = 1 within 100000000 %\n"
    ));
    match report.error {
        Some(e) => Err(e.message),
        None => Ok(report.expectations[0].actual.expect("measured")),
    }
}

#[derive(Default)]
struct Tally {
    right: usize,
    refused: Vec<String>,
    refused_rightly: usize,
}

impl Tally {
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

    fn cannot(&mut self, what: &str, text: &str) {
        match volume_of(text) {
            Ok(got) => panic!("{what}: built to {got}, though there is no room for an inside"),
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
        let mut reasons = self.refused.clone();
        reasons.truncate(12);
        for r in &reasons {
            println!("  refused: {r}");
        }
        assert!(
            self.right >= at_least,
            "{set}: {} right, where {at_least} were before",
            self.right
        );
    }
}

/// The outline of a part and its extrusion, 12 high.
fn part(outline: &str) -> String {
    format!(
        "sketch base on xy {{\n{outline}}}\n\nextrude part {{\n  sketch = base\n  distance = 12\n}}\n\n"
    )
}

const BOX: &str = "  point a at (0, 0)\n  point b at (30, 0)\n  point c at (30, 20)\n  point d at (0, 20)\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n";
const ROD: &str = "  point o at (0, 0)\n  circle c centre o radius 10\n";
const ELL: &str = "  point a at (0, 0)\n  point b at (30, 0)\n  point c at (30, 15)\n  point d at (15, 15)\n  point e at (15, 30)\n  point f at (0, 30)\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to e\n  line l5 from e to f\n  line l6 from f to a\n";

#[test]
fn walls_thickened_until_there_is_no_inside() {
    let mut tally = Tally::default();
    // A box 30 by 20 by 12. Open at its end the inside is 30 - 2t by
    // 20 - 2t by 12 - t; closed all round, by 12 - 2t. The inside is gone
    // when t reaches half the least of them: 10 across when open, and 6,
    // half the height, when closed.
    for (open, room, limit) in [("end", 1.0, 10.0), ("none", 2.0, 6.0)] {
        for t in [0.01, 0.5, 2.0, 5.0, limit - 0.001] {
            let text = format!(
                "{}shell hollow {{\n  feature = part\n  thickness = {t}\n  open = {open}\n}}\n\n",
                part(BOX)
            );
            let inside = (30.0 - 2.0 * t) * (20.0 - 2.0 * t) * (12.0 - room * t);
            tally.can(
                &format!("a box, open {open}, walls {t}"),
                &text,
                7200.0 - inside,
            );
        }
        for t in [limit, limit + 0.001, limit + 3.0, 40.0] {
            let text = format!(
                "{}shell hollow {{\n  feature = part\n  thickness = {t}\n  open = {open}\n}}\n\n",
                part(BOX)
            );
            tally.cannot(&format!("a box, open {open}, walls {t}"), &text);
        }
    }
    // A rod of radius 10, 12 high, open at its end: the inside is a rod of
    // radius 10 - t, 12 - t high, gone when t is the radius.
    for t in [0.01, 1.0, 5.0, 9.999] {
        let text = format!(
            "{}shell hollow {{\n  feature = part\n  thickness = {t}\n}}\n\n",
            part(ROD)
        );
        let inside = PI * (10.0 - t) * (10.0 - t) * (12.0 - t);
        tally.can(&format!("a rod, walls {t}"), &text, PI * 1200.0 - inside);
    }
    for t in [10.0, 10.001, 11.0] {
        let text = format!(
            "{}shell hollow {{\n  feature = part\n  thickness = {t}\n}}\n\n",
            part(ROD)
        );
        tally.cannot(&format!("a rod, walls {t}"), &text);
    }
    // An L, two arms 15 wide, open at its end. Its outline is 675 in area
    // and 120 round; moved in by t with square corners, each of its five
    // outside corners gives back a square of t that two strips both took,
    // and its one inside corner takes one more: 675 - 120 t + 4 t^2. The
    // arms are used up at half their width, 7.5.
    for t in [0.01, 1.0, 4.0, 7.499] {
        let text = format!(
            "{}shell hollow {{\n  feature = part\n  thickness = {t}\n}}\n\n",
            part(ELL)
        );
        let inside = (675.0 - 120.0 * t + 4.0 * t * t) * (12.0 - t);
        tally.can(&format!("an L, walls {t}"), &text, 675.0 * 12.0 - inside);
    }
    for t in [7.5, 7.501, 9.0] {
        let text = format!(
            "{}shell hollow {{\n  feature = part\n  thickness = {t}\n}}\n\n",
            part(ELL)
        );
        tally.cannot(&format!("an L, walls {t}"), &text);
    }
    tally.settle("walls thickened", 18);
}

#[test]
fn shells_of_a_body_as_it_stands() {
    let mut tally = Tally::default();
    // The same box and L, hollowed as bodies, whatever made them, open at
    // the same face: the same figures and the same limits.
    for t in [0.5, 2.0, 5.0, 9.999] {
        let text = format!(
            "{}shell hollow {{\n  body = part\n  thickness = {t}\n  open = end(part)\n}}\n\n",
            part(BOX)
        );
        let inside = (30.0 - 2.0 * t) * (20.0 - 2.0 * t) * (12.0 - t);
        tally.can(
            &format!("a box as it stands, walls {t}"),
            &text,
            7200.0 - inside,
        );
    }
    for t in [10.0, 10.5, 30.0] {
        let text = format!(
            "{}shell hollow {{\n  body = part\n  thickness = {t}\n  open = end(part)\n}}\n\n",
            part(BOX)
        );
        tally.cannot(&format!("a box as it stands, walls {t}"), &text);
    }
    for t in [1.0, 4.0, 7.499] {
        let text = format!(
            "{}shell hollow {{\n  body = part\n  thickness = {t}\n  open = end(part)\n}}\n\n",
            part(ELL)
        );
        let inside = (675.0 - 120.0 * t + 4.0 * t * t) * (12.0 - t);
        tally.can(
            &format!("an L as it stands, walls {t}"),
            &text,
            675.0 * 12.0 - inside,
        );
    }
    for t in [7.5, 8.0] {
        let text = format!(
            "{}shell hollow {{\n  body = part\n  thickness = {t}\n  open = end(part)\n}}\n\n",
            part(ELL)
        );
        tally.cannot(&format!("an L as it stands, walls {t}"), &text);
    }
    tally.settle("shells of a body as it stands", 7);
}

/// Two holes near enough that the walls round them run into one another.
/// A plate 40 by 30 by 10 with holes of radius 2 through it, 5 apart,
/// hollowed to a wall of 1: round each hole the inside stops 3 from its
/// axis, and the two circles of radius 3 overlap by a lens. By hand, the
/// inside is the plate's own, 38 by 28 by 8, less the two circles
/// together, which is both less the lens once: two circles of radius r
/// with centres c apart share 2 r^2 acos(c / 2r) - (c / 2) sqrt(4 r^2 - c^2).
/// Then the holes further apart, 6, where the two circles just touch, and
/// 7, where they stand clear.
#[test]
fn walls_round_two_holes_that_run_together() {
    let mut tally = Tally::default();
    for apart in [5.0f64, 5.5, 6.0, 7.0] {
        let holes: String = [15.0, 15.0 + apart]
            .iter()
            .enumerate()
            .map(|(i, x)| {
                format!(
                    "sketch s{i} on xy {{\n  point o at ({x}, 15)\n  circle c centre o radius 2\n}}\n\nextrude f{i} {{\n  sketch = s{i}\n  distance = 10\n  operation = cut\n  body = part\n}}\n\n"
                )
            })
            .collect();
        let text = format!(
            "sketch base on xy {{\n  point a at (0, 0)\n  point b at (40, 0)\n  point c at (40, 30)\n  point d at (0, 30)\n  line l1 from a to b\n  line l2 from b to c\n  line l3 from c to d\n  line l4 from d to a\n}}\n\nextrude part {{\n  sketch = base\n  distance = 10\n}}\n\n{holes}shell hollow {{\n  body = part\n  thickness = 1\n  open = none\n}}\n\n"
        );
        let r = 3.0f64;
        let lens = if apart < 2.0 * r {
            2.0 * r * r * mogambo_math::scalar::acos(apart / (2.0 * r))
                - (apart / 2.0) * (4.0 * r * r - apart * apart).sqrt()
        } else {
            0.0
        };
        let inside = (38.0 * 28.0 - 2.0 * PI * r * r + lens) * 8.0;
        let solid = (40.0 * 30.0 - 2.0 * PI * 4.0) * 10.0;
        // Where the two circles just touch the inside pinches to a
        // line, which is no solid: refused there is right.
        if (apart - 2.0 * r).abs() < 1e-9 {
            tally.cannot(&format!("holes {apart} apart, walls just touching"), &text);
        } else {
            tally.can(&format!("holes {apart} apart"), &text, solid - inside);
        }
    }
    tally.settle("walls round two holes that run together", 2);
}
