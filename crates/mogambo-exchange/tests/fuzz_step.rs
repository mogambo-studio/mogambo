//! STEP files damaged at random, and two damaged on purpose.
//!
//! Whatever a file holds, reading it ends, with solids or with a reason
//! it could not be read: it may not panic, run out of stack, or go on
//! without end. A plate with two holes, as Mogambo writes it, has a
//! little of it changed, many times over, each change of a kind a file
//! may really have: a number, a reference, a keyword, a bracket, a
//! stretch cut out or said twice. Each is read on a thread of its own
//! and must come back within a minute. Set `MOGAMBO_FUZZ` for a longer
//! run.

use mogambo_exchange::step_read::from_step;
use mogambo_math::Tolerance;
use mogambo_testkit::{Rng, in_time};

const PLATE: &str = include_str!("data/plate-two-holes.step");

fn read(text: String) -> Result<usize, String> {
    in_time("a damaged STEP file", 60, move || {
        from_step(&text, "part", &Tolerance::default())
            .map(|bodies| bodies.len())
            .map_err(|e| e.to_string())
    })
}

/// Lists nested deeper than any file nests them are refused, saying so,
/// and not followed down until the stack gives out.
#[test]
fn lists_nested_without_end_are_refused() {
    let deep = format!(
        "#99999=CARTESIAN_POINT('',{}0.0{});\nENDSEC;",
        "(".repeat(200_000),
        ")".repeat(200_000)
    );
    let text = PLATE.replacen("ENDSEC;\nEND-ISO", &format!("{deep}\nEND-ISO"), 1);
    assert_ne!(
        text, PLATE,
        "the file's end was not where it was looked for"
    );
    let why = read(text).expect_err("nested 200000 deep");
    assert!(why.contains("nested more than"), "{why}");
}

/// A curve that is only another curve's name, which names the first, is
/// refused and not followed round.
#[test]
fn curves_that_name_one_another_in_a_ring_are_refused() {
    // The first edge's line, #8, becomes a surface curve naming #8.
    let text = PLATE.replacen(
        "#8=LINE('',#5,#7);",
        "#8=SURFACE_CURVE('',#8,(),.CURVE_3D.);",
        1,
    );
    assert_ne!(text, PLATE, "the line was not where it was looked for");
    let why = read(text).expect_err("a curve naming itself");
    assert!(why.contains("names another curve"), "{why}");
}

#[test]
fn damaged_files_are_read_or_refused_and_always_come_back() {
    let cases: usize = std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(400);
    let mut rng = Rng::new(0x5354_4550);
    let lines: Vec<&str> = PLATE.lines().collect();
    let (mut read_right, mut refused) = (0, 0);
    for _ in 0..cases {
        let mut text: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
        for _ in 0..1 + rng.index(3) {
            let k = 7 + rng.index(text.len() - 9);
            let line = text[k].clone();
            let bytes = line.as_bytes();
            text[k] = match rng.index(11) {
                // A reference to another instance, to itself, or to none.
                0 | 1 => {
                    let to = match rng.index(3) {
                        0 => rng.index(lines.len()),
                        1 => k.saturating_sub(6),
                        _ => 900_000 + rng.index(9),
                    };
                    match line.match_indices('#').nth(1 + rng.index(2)) {
                        Some((at, _)) => {
                            let end = at
                                + 1
                                + bytes[at + 1..]
                                    .iter()
                                    .take_while(|b| b.is_ascii_digit())
                                    .count();
                            format!("{}#{to}{}", &line[..at], &line[end..])
                        }
                        None => line,
                    }
                }
                // A number made huge, tiny, nothing, or not a number.
                2 | 3 => {
                    let with = [
                        "1E308", "-1E308", "1E-320", "0.0", "-0.0", "NAN", "1E999", "",
                    ][rng.index(8)];
                    match line
                        .find("(0.")
                        .or_else(|| line.find(",1."))
                        .or_else(|| line.find(",0."))
                    {
                        Some(at) => {
                            let end = at
                                + 1
                                + bytes[at + 1..]
                                    .iter()
                                    .take_while(|b| {
                                        b.is_ascii_digit() || matches!(b, b'.' | b'E' | b'-' | b'+')
                                    })
                                    .count();
                            format!("{}{with}{}", &line[..=at], &line[end..])
                        }
                        None => line,
                    }
                }
                // Its keyword changed for another.
                4 => {
                    let other = [
                        "LINE",
                        "CIRCLE",
                        "PLANE",
                        "SURFACE_CURVE",
                        "EDGE_LOOP",
                        "VERTEX_POINT",
                        "ADVANCED_FACE",
                        "FOO",
                    ][rng.index(8)];
                    match (line.find('='), line.find('(')) {
                        (Some(a), Some(b)) if a < b => {
                            format!("{}{other}{}", &line[..=a], &line[b..])
                        }
                        _ => line,
                    }
                }
                // A bracket more or less, or a stretch of brackets.
                5 => line.replacen('(', &"(".repeat(1 + rng.index(3) * 40), 1),
                6 => line.replacen(')', "", 1),
                // Brackets far deeper than the stack is, and a curve
                // that is only its own name: the two a reader once
                // followed until it fell over or never came back, which
                // lighter damage than this does not find.
                8 => line.replacen('(', &"(".repeat(50_000 + rng.index(3) * 100_000), 1),
                9 => match line.find('=') {
                    Some(at) => format!(
                        "{}SURFACE_CURVE('',{},(),.CURVE_3D.);",
                        &line[..=at],
                        &line[..at]
                    ),
                    None => line,
                },
                // The line cut short, or said twice.
                7 => line[..rng.index(line.len().max(1))].to_owned(),
                _ => format!("{line}\n{line}"),
            };
        }
        match read(text.join("\n")) {
            Ok(_) => read_right += 1,
            Err(_) => refused += 1,
        }
    }
    // Damage that leaves a file readable has to leave it read: a reader
    // that refused every file would come back every time too.
    mogambo_testkit::refused_no_more(
        "damaged STEP files",
        cases,
        refused,
        &[(400, 333), (200_000, 158_921)],
    );
    println!("{cases} damaged files: {read_right} read, {refused} refused, all came back");
}
