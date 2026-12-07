//! Python bindings for the Mogambo engine.
//!
//! The extension module `mogambo._mogambo` is deliberately small: commands
//! and reports cross the boundary as JSON text, and the `mogambo` Python
//! package turns them into Python objects. Everything the engine can do is
//! therefore available from Python as soon as it exists as a command.

use std::collections::BTreeMap;

use mogambo_engine::{COMMAND_REFERENCE, Engine, run_batch, run_script};
use mogambo_math::LengthUnit;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

/// One document and the engine that changes it.
#[pyclass(module = "mogambo._mogambo")]
struct Document {
    engine: Engine,
}

#[pymethods]
impl Document {
    /// Creates an empty document whose lengths are in `units`.
    #[new]
    #[pyo3(signature = (units = "mm"))]
    fn new(units: &str) -> PyResult<Self> {
        let unit = LengthUnit::from_symbol(units).ok_or_else(|| {
            PyValueError::new_err(format!(
                "\"{units}\" is not a unit; use um, mm, cm, m, in or ft"
            ))
        })?;
        Ok(Self {
            engine: Engine::with_unit(unit),
        })
    }

    /// Runs a JSON array of commands, all or nothing, and returns the
    /// report as JSON.
    fn run_json(&mut self, commands: &str) -> PyResult<String> {
        let commands: Vec<serde_json::Value> = serde_json::from_str(commands)
            .map_err(|e| PyValueError::new_err(format!("commands are not a JSON array: {e}")))?;
        let report = run_batch(&mut self.engine, &commands);
        serde_json::to_string(&report).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// The document as JSON.
    fn snapshot_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.engine.snapshot())
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Files exported so far, by name.
    fn files<'py>(&self, py: Python<'py>) -> BTreeMap<String, Bound<'py, PyBytes>> {
        self.engine
            .files()
            .iter()
            .map(|(name, bytes)| (name.clone(), PyBytes::new(py, bytes)))
            .collect()
    }
}

/// Runs a whole script given as JSON text, and returns the report as JSON
/// and the exported files.
#[pyfunction]
fn run_script_json<'py>(
    py: Python<'py>,
    script: &str,
) -> PyResult<(String, BTreeMap<String, Bound<'py, PyBytes>>)> {
    let report = run_script(script);
    let files = report
        .files
        .iter()
        .map(|(name, bytes)| (name.clone(), PyBytes::new(py, bytes)))
        .collect();
    Ok((report.to_json(), files))
}

/// The command reference, as Markdown.
#[pyfunction]
fn reference() -> &'static str {
    COMMAND_REFERENCE
}

/// The extension module.
#[pymodule]
fn _mogambo(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Document>()?;
    m.add_function(wrap_pyfunction!(run_script_json, m)?)?;
    m.add_function(wrap_pyfunction!(reference, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
