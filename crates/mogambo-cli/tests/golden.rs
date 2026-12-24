//! Golden tests: each `tests/golden/NAME.json` script is run through the real
//! `mogambo` binary and its output compared, byte for byte, with
//! `NAME.expected.json`.
//!
//! The expected files are committed, and this test runs on every supported
//! platform, so passing everywhere proves the output is identical everywhere.
//!
//! Exported files go to a scratch directory; their checksums are in the
//! reports, so the reports cover them too.
//!
//! To regenerate the expected files after an intended change, run the tests
//! with `MOGAMBO_BLESS=1` and review the diff. The figures in them are
//! checked against sums done by hand in `tools/check_goldens.py`: work a
//! new part's out there first.

use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn golden_scripts_produce_expected_reports() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let bless = std::env::var_os("MOGAMBO_BLESS").is_some();

    let mut scripts: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            name.ends_with(".json") && !name.ends_with(".expected.json")
        })
        .collect();
    scripts.sort();
    assert!(!scripts.is_empty(), "no golden scripts found in {dir:?}");

    let files = Path::new(env!("CARGO_TARGET_TMPDIR")).join("golden-files");
    std::fs::create_dir_all(&files).unwrap();
    let mut failures = Vec::new();
    for script in scripts {
        let expected_path = script.with_extension("expected.json");
        let output = Command::new(env!("CARGO_BIN_EXE_mogambo"))
            .arg("run")
            .arg(&script)
            .arg("--files")
            .arg(&files)
            .output()
            .unwrap();
        assert!(
            output.status.code().is_some_and(|code| code < 2),
            "{script:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if bless {
            std::fs::write(&expected_path, &output.stdout).unwrap();
            continue;
        }
        let expected = std::fs::read(&expected_path)
            .unwrap_or_else(|e| panic!("cannot read {expected_path:?}: {e}"));
        if output.stdout != expected {
            failures.push(format!(
                "{}\n--- expected\n{}\n--- actual\n{}",
                script.display(),
                String::from_utf8_lossy(&expected),
                String::from_utf8_lossy(&output.stdout)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
