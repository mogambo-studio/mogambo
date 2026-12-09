//! Fuzzing the command reader and the engine behind it: scripts made by
//! mutating the golden scripts must always produce a report, never a crash,
//! and the report must be valid JSON.
//!
//! The mutations understand the structure: they change numbers to extreme
//! and degenerate values, swap identifiers, drop and duplicate fields and
//! commands. Exports are left out of the default run, because meshing a
//! surface hundreds of metres across to a hundredth of a millimetre is slow
//! (point placement is quadratic; see the mesh module).
//!
//! Set `MOGAMBO_FUZZ` for a longer run.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// The longest one script may take; past it the engine is stuck, and the
/// test names the script rather than running until the job is cancelled.
const SLOWEST: Duration = Duration::from_secs(60);

use mogambo_engine::run_script;
use mogambo_json::{Value, parse};
use mogambo_testkit::Rng;

fn iterations(default: usize) -> usize {
    std::env::var("MOGAMBO_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

const NUMBERS: [f64; 14] = [
    0.0, -0.0, 1.0, -1.0, 1e-12, -1e-9, 1e-5, 0.5, 360.0, 1e6, -5e5, 5.000001e5, 1e300, -1e308,
];

fn mutate_value(rng: &mut Rng, v: &mut Value, ids: &[String]) {
    match v {
        Value::Int(_) | Value::Float(_) if rng.index(60) == 0 => {
            *v = if rng.index(2) == 0 {
                Value::Float(NUMBERS[rng.index(NUMBERS.len())])
            } else {
                Value::Float(rng.uniform(-100.0, 100.0))
            };
        }
        Value::String(s) if rng.index(150) == 0 && !ids.is_empty() => {
            *s = ids[rng.index(ids.len())].clone();
        }
        Value::Array(items) => {
            if !items.is_empty() && rng.index(80) == 0 {
                items.remove(rng.index(items.len()));
            }
            if !items.is_empty() && rng.index(80) == 0 {
                let c = items[rng.index(items.len())].clone();
                items.push(c);
            }
            for item in items.iter_mut() {
                mutate_value(rng, item, ids);
            }
        }
        Value::Object(pairs) => {
            if !pairs.is_empty() && rng.index(150) == 0 {
                pairs.remove(rng.index(pairs.len()));
            }
            for (_, item) in pairs.iter_mut() {
                mutate_value(rng, item, ids);
            }
        }
        _ => {}
    }
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.iter().for_each(|(_, x)| strings(x, out)),
        _ => {}
    }
}

#[test]
fn mutated_scripts_always_get_a_report() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mogambo-cli/tests/golden");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            n.ends_with(".json") && !n.ends_with(".expected.json")
        })
        .collect();
    paths.sort();
    let mut scripts: Vec<Value> = Vec::new();
    for p in paths {
        let mut v = parse(&std::fs::read_to_string(p).unwrap()).unwrap();
        // Leave exports out; see the module comment.
        if let Some(Value::Array(commands)) = v.get("commands").cloned() {
            let kept: Vec<Value> = commands
                .into_iter()
                .filter(|c| {
                    !c.get("op")
                        .and_then(Value::as_str)
                        .is_some_and(|op| op.starts_with("export."))
                })
                .collect();
            v.set("commands", Value::Array(kept));
        }
        scripts.push(v);
    }
    let mut rng = Rng::new(0xf022);
    let mut failures = 0;
    let n = iterations(300);
    for _ in 0..n {
        let mut script = scripts[rng.index(scripts.len())].clone();
        let mut ids = Vec::new();
        strings(&script, &mut ids);
        mutate_value(&mut rng, &mut script, &ids);
        // Keep the protocol version, so the commands themselves are tested.
        script.set("mogambo", Value::Int(0));
        let text = script.to_compact();
        // On its own thread, so a script that never finishes is caught too.
        let (send, receive) = mpsc::channel();
        let script_text = text.clone();
        std::thread::spawn(move || {
            // The receiver is gone only once the test has already failed.
            let _ = send.send(run_script(&script_text));
        });
        let report = match receive.recv_timeout(SLOWEST) {
            Ok(report) => report,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("no report within {SLOWEST:?} for {text}")
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => panic!("the engine crashed on {text}"),
        };
        failures += usize::from(!report.is_ok());
        let json = report.to_json();
        parse(&json).unwrap_or_else(|e| panic!("report is not JSON ({e}) for {text}"));
    }
    // The mutations must reach the error paths, and not only them.
    assert!(failures > 0 && failures < n, "{failures} of {n} failed");
}
