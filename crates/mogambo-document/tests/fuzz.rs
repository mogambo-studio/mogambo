//! Fuzzing the document reader: mutated documents must never crash the
//! parser or the build, and every document the parser accepts must format
//! to text that reads back the same and formats to itself.
//! Set `MOGAMBO_FUZZ` for a longer run.

use std::path::Path;

use mogambo_document::{build, format, parse};
use mogambo_testkit::Rng;

const PIECES: [&str; 18] = [
    "{",
    "}",
    "(",
    ")",
    "=",
    ":",
    ",",
    "\n",
    "#",
    " mm",
    " deg",
    "-",
    "*",
    "/",
    "1e999",
    "0",
    "param x = 1\n",
    "\u{e9}",
];

#[test]
fn mutated_documents_never_break_the_reader() {
    let n: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format/examples");
    let mut seeds: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    seeds.sort();
    let mut rng = Rng::new(0xd0c);
    let mut parsed = 0;
    for _ in 0..n {
        let mut text: Vec<char> = seeds[rng.index(seeds.len())].chars().collect();
        for _ in 0..1 + rng.index(3) {
            let at = rng.index(text.len() + 1);
            match rng.index(3) {
                0 if !text.is_empty() => {
                    let end = (at + 1 + rng.index(6)).min(text.len());
                    text.drain(at.min(text.len() - 1)..end);
                }
                1 => {
                    for (k, c) in PIECES[rng.index(PIECES.len())].chars().enumerate() {
                        text.insert(at + k, c);
                    }
                }
                _ if text.len() > 1 => {
                    let i = rng.index(text.len());
                    let j = rng.index(text.len());
                    text.swap(i, j);
                }
                _ => {}
            }
        }
        let text: String = text.into_iter().collect();
        if let Ok(doc) = parse(&text) {
            parsed += 1;
            let canonical = format(&text).unwrap();
            assert_eq!(
                parse(&canonical).unwrap().without_positions(),
                doc.without_positions(),
                "formatting changed:\n{text}"
            );
            assert_eq!(format(&canonical).unwrap(), canonical);
        }
        // Building must report, never crash.
        let _ = build(&text).to_json().to_pretty();
    }
    assert!(parsed > 0);
}
