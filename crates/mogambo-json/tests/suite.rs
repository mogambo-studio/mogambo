//! JSONTestSuite: every `y_` file accepted, every `n_` file rejected, and
//! the implementation-defined `i_` files handled as pinned here.

use std::path::Path;

/// Files the suite expects to be accepted that are rejected by design:
/// duplicate keys would make a command ambiguous, and RFC 8259 leaves
/// their meaning undefined.
const REJECTED_BY_DESIGN: [&str; 2] = [
    "y_object_duplicated_key.json",
    "y_object_duplicated_key_and_value.json",
];

/// The implementation-defined files that are accepted. Every other `i_`
/// file is rejected: numbers too large for a double, invalid UTF-8 and
/// lone surrogates, byte-order marks, and nesting beyond `MAX_DEPTH`.
const ACCEPTED_BY_CHOICE: [&str; 5] = [
    // Underflows to zero, as IEEE 754 rounding gives.
    "i_number_double_huge_neg_exp.json",
    "i_number_real_underflow.json",
    // Integers beyond 64 bits are read as the nearest double.
    "i_number_too_big_neg_int.json",
    "i_number_too_big_pos_int.json",
    "i_number_very_big_negative_int.json",
];

#[test]
fn json_test_suite() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/suite");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    assert!(names.len() > 300, "the suite is missing");
    let mut wrong = Vec::new();
    for name in &names {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        // Text that is not UTF-8 never reaches the parser, which takes a
        // `str`: it is rejected at the boundary.
        let accepted = std::str::from_utf8(&bytes)
            .map(|s| mogambo_json::parse(s).is_ok())
            .unwrap_or(false);
        let expected = if REJECTED_BY_DESIGN.contains(&name.as_str()) {
            false
        } else if name.starts_with("y_") {
            true
        } else if name.starts_with("n_") {
            false
        } else {
            ACCEPTED_BY_CHOICE.contains(&name.as_str())
        };
        if accepted != expected {
            wrong.push(format!("{name}: accepted {accepted}, expected {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
