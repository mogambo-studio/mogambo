//! Fuzzing the reader: mutated documents must never crash it, and whatever
//! it accepts must survive writing and reading back unchanged.
//!
//! Seeds are the JSONTestSuite files and `tests/corpus`. Any input that
//! once broke the reader is added to `tests/corpus` and stays there.
//!
//! The default run is short; set `MOGAMBO_FUZZ` to the number of mutations
//! for a long one, as CI does in release builds.

use std::path::Path;

use mogambo_json::{Value, parse};
use mogambo_testkit::Rng;

fn iterations(default: usize) -> usize {
    std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn seeds() -> Vec<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut seeds = Vec::new();
    for dir in ["suite", "corpus"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        for p in paths {
            seeds.push(std::fs::read(p).unwrap());
        }
    }
    seeds
}

const TOKENS: &[&[u8]] = &[
    b"{",
    b"}",
    b"[",
    b"]",
    b",",
    b":",
    b"\"",
    b"\\",
    b"\\u",
    b"\\ud83d",
    b"\\ude00",
    b"0",
    b"-",
    b"1e",
    b"E+",
    b".5",
    b"-0",
    b"1e400",
    b"true",
    b"null",
    b" ",
    b"\n",
    b"\x00",
    b"\xc3\xa9",
    b"\xf0\x9f\x98\x80",
    b"9223372036854775808",
];

fn mutate(rng: &mut Rng, seed: &[u8]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + rng.index(4) {
        let at = if b.is_empty() {
            0
        } else {
            rng.index(b.len() + 1)
        };
        match rng.index(5) {
            0 if !b.is_empty() => {
                let end = (at + 1 + rng.index(4)).min(b.len());
                b.drain(at.min(b.len() - 1)..end);
            }
            1 => {
                let t = TOKENS[rng.index(TOKENS.len())];
                b.splice(at..at, t.iter().copied());
            }
            2 if !b.is_empty() => {
                let i = at.min(b.len() - 1);
                b[i] = rng.index(256) as u8;
            }
            3 if b.len() > 1 => {
                // Repeat a slice, which builds nesting and long strings.
                let i = rng.index(b.len());
                let j = (i + 1 + rng.index(8)).min(b.len());
                let piece = b[i..j].to_vec();
                b.splice(i..i, piece);
            }
            _ => {}
        }
    }
    b
}

#[test]
fn mutated_documents_never_break_the_reader() {
    let seeds = seeds();
    let mut rng = Rng::new(0x15_0a);
    let mut accepted = 0;
    for _ in 0..iterations(20_000) {
        let seed = &seeds[rng.index(seeds.len())];
        let input = mutate(&mut rng, seed);
        let Ok(text) = std::str::from_utf8(&input) else {
            continue;
        };
        let Ok(v) = parse(text) else { continue };
        accepted += 1;
        for written in [v.to_compact(), v.to_pretty()] {
            let back = parse(&written).unwrap_or_else(|e| {
                panic!("own output rejected ({e}): {written:?}, from {text:?}")
            });
            assert!(same(&back, &v), "round trip changed {text:?}");
        }
    }
    assert!(accepted > 0);
}

/// Equality that tells `0.0` from `-0.0` and treats NaN as impossible.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|((k, v), (l, w))| k == l && same(v, w))
        }
        _ => a == b,
    }
}
