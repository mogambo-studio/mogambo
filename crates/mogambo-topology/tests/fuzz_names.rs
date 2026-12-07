//! Fuzzing the persistent-name parser: mutated names must never crash it,
//! and any name it accepts must read back the same from its canonical text.
//! Set `MOGAMBO_FUZZ` for a longer run.

use mogambo_testkit::Rng;
use mogambo_topology::NameTable;

const SEEDS: [&str; 6] = [
    "boss:side(base:hole)",
    "edge(boss:cap.end; boss:side(base:hole))",
    "vertex(a:cap.start; a:side(s:l1); a:side(s:l2))",
    "split(boss:cap.end; cut:side(sk:a1))",
    "merge(a:cap.end; b:cap.end)",
    "pattern[2,3](boss:side(base:hole))#2",
];

const PIECES: [&str; 14] = [
    "(",
    ")",
    ";",
    ":",
    ",",
    "[",
    "]",
    "#",
    " ",
    "edge(",
    "split(",
    "merge(",
    "9999999999",
    "\u{e9}",
];

#[test]
fn mutated_names_never_break_the_parser() {
    let n: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000);
    let mut rng = Rng::new(0x0a3e);
    let mut accepted = 0;
    for _ in 0..n {
        let mut text: Vec<char> = SEEDS[rng.index(SEEDS.len())].chars().collect();
        for _ in 0..1 + rng.index(3) {
            let at = rng.index(text.len() + 1);
            match rng.index(3) {
                0 if !text.is_empty() => {
                    text.remove(at.min(text.len() - 1));
                }
                1 => {
                    let piece = PIECES[rng.index(PIECES.len())];
                    for (k, c) in piece.chars().enumerate() {
                        text.insert(at + k, c);
                    }
                }
                _ => {
                    // Deep nesting.
                    for _ in 0..rng.index(300) {
                        text.insert(at, '(');
                    }
                }
            }
        }
        let text: String = text.into_iter().collect();
        let mut table = NameTable::new();
        if let Ok(id) = table.parse(&text) {
            accepted += 1;
            let canonical = table.text(id).to_owned();
            let again = table.parse(&canonical).expect("canonical text parses");
            assert_eq!(again, id, "{text:?} -> {canonical:?}");
        }
    }
    assert!(accepted > 0);
}
