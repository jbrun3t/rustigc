// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

#![allow(clippy::useless_conversion)]

use std::sync::Mutex;

use ::rustigc;
use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyList, PyTuple};

/// Parsed IGC log, as Rust holds it.
///
/// This is the raw binding behind `rustigc_py.Log`. Use `rustigc_py.Log`.
#[pyclass(name = "RustLog")]
struct PyLog {
    /// Log of the core library.
    inner: rustigc::Log,
}

#[pymethods]
impl PyLog {
    /// Parse IGC content. Raise ValueError if the content is not usable.
    #[staticmethod]
    #[pyo3(text_signature = "(content)")]
    fn from_bytes(py: Python<'_>, content: &[u8]) -> PyResult<Self> {
        let inner = py.detach(|| rustigc::Log::new(content)).map_err(|e| {
            PyValueError::new_err(format!("Failed to parse IGC file: {e}"))
        })?;

        Ok(PyLog { inner })
    }

    /// Track as raw bytes in the `FIX_DTYPE` layout: 32 bytes per fix, padding included.
    #[getter]
    fn track_bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        // SAFETY: `Fix` is `repr(C)`. The pointer is valid for this borrow, and `PyBytes::new`
        // copies the bytes before the borrow ends.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                self.inner.track.as_ptr() as *const u8,
                self.inner.track.len() * std::mem::size_of::<rustigc::Fix>(),
            )
        };
        PyBytes::new(py, bytes)
    }

    /// Return a new log with `data` as its track, in the `FIX_DTYPE` layout. The recorder, the
    /// headers and the task come from this log. `data` can hold any number of fixes.
    ///
    /// Raise ValueError if `data` is not a whole number of fixes, or if the timestamps are not
    /// strictly increasing.
    #[pyo3(text_signature = "($self, data)")]
    fn with_track_bytes(&self, py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        let stride = std::mem::size_of::<rustigc::Fix>();
        if !data.len().is_multiple_of(stride) {
            return Err(PyValueError::new_err(format!(
                "track of {} bytes is not a whole number of {stride}-byte fixes",
                data.len()
            )));
        }

        let count = data.len() / stride;
        let track: Vec<rustigc::Fix> = py.detach(|| {
            let mut track = Vec::<rustigc::Fix>::with_capacity(count);
            // SAFETY: `Fix` is `repr(C)`. `count * stride` is exactly `data.len()`. The new
            // allocation is aligned for `Fix`, large enough, and separate from `data`.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr(),
                    track.as_mut_ptr() as *mut u8,
                    data.len(),
                );
                track.set_len(count);
            }
            track
        });

        if let Some(w) = track.windows(2).find(|w| w[1].timestamp <= w[0].timestamp) {
            return Err(PyValueError::new_err(format!(
                "timestamps must be strictly increasing, got {} then {}",
                w[0].timestamp, w[1].timestamp
            )));
        }

        // Build the log field by field, so the old track is not copied.
        Ok(PyLog {
            inner: rustigc::Log {
                recorder: self.inner.recorder.clone(),
                headers: self.inner.headers.clone(),
                track,
                task: self.inner.task.clone(),
            },
        })
    }

    /// Return one header as `(text, origin)`, or `None` if the log has no such key.
    ///
    /// `key` is a 3-letter code: `"PLT"`, `"GTY"`, `"DTE"`, ... `origin` is the source of the
    /// header: `"Flight Recorder"`, `"Observer"`, `"Pilot"` or `"Unknown"`.
    #[pyo3(text_signature = "($self, key)")]
    fn get_header(&self, key: &str) -> Option<(String, String)> {
        if key.len() != 3 {
            return None;
        }
        self.inner
            .headers
            .get(key)
            .map(|data| (data.text.clone(), data.origin.as_str().to_string()))
    }

    /// Return the instant from which the fix timestamps of this log count, or `None` if there is no
    /// usable `HFDTE` header.
    ///
    /// The value is UTC midnight of the flight date in ISO 8601, for example
    /// `2022-08-05T00:00:00.000Z`.
    #[pyo3(text_signature = "($self)")]
    fn datetime(&self) -> Option<String> {
        self.inner.datetime()
    }

    /// Return the offset from UTC to local time in hours, as the `TZN` header declares it, or
    /// `None`.
    #[pyo3(text_signature = "($self)")]
    fn tzn(&self) -> Option<f64> {
        self.inner.tzn()
    }

    /// Return the detected flight sections as a JSON array. The array is empty if no flight is
    /// found.
    #[pyo3(text_signature = "($self)")]
    fn flights(&self, py: Python<'_>) -> PyResult<String> {
        let flights = py.detach(|| self.inner.flights());

        serde_json::to_string(&flights).map_err(|e| {
            PyValueError::new_err(format!("Failed to serialize flights: {e}"))
        })
    }

    /// Score the fixes in `[start, stop]` against each rule of `ruleset` and return the best result
    /// as JSON.
    ///
    /// Return `None` if no rule scores the window. Raise ValueError if the window is not in the
    /// track of this log.
    #[pyo3(text_signature = "($self, ruleset, start, stop)")]
    fn score(
        &self,
        py: Python<'_>,
        ruleset: &PyRuleset,
        start: usize,
        stop: usize,
    ) -> PyResult<Option<String>> {
        let ruleset = &ruleset.inner;
        let result = py
            .detach(|| self.inner.score(ruleset, start, stop))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;

        result
            .map(|scored| serde_json::to_string(&scored))
            .transpose()
            .map_err(|e| PyValueError::new_err(format!("Failed to serialize score: {e}")))
    }

    /// Return the GeoJSON of the track, its longest detected flight, and the score of that flight
    /// with `ruleset`.
    #[pyo3(text_signature = "($self, ruleset)")]
    fn describe(&self, py: Python<'_>, ruleset: &PyRuleset) -> PyResult<String> {
        let ruleset = &ruleset.inner;
        py.detach(|| {
            let collection = self.inner.describe(ruleset).map_err(|e| e.to_string())?;

            serde_json::to_string(&collection)
                .map_err(|e| format!("Failed to serialize geojson: {e}"))
        })
        .map_err(PyValueError::new_err)
    }

    /// Return the GeoJSON of the log. Draw `flight` and `score` if they are given, and the track
    /// line if `track` is true. `flight` and `score` are the JSON that their Python wrappers hold.
    ///
    /// Raise ValueError for JSON that is not a flight or a score, or for a fix index that is not
    /// in the track. The indices are not checked against the track that they come from.
    #[pyo3(
        signature = (flight = None, score = None, track = true),
        text_signature = "($self, flight=None, score=None, track=True)"
    )]
    fn export(
        &self,
        py: Python<'_>,
        flight: Option<&str>,
        score: Option<&str>,
        track: bool,
    ) -> PyResult<String> {
        let flight: Option<rustigc::Flight> = flight
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| PyValueError::new_err(format!("Not a flight: {e}")))?;

        let score: Option<rustigc::ScoringResult> = score
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| PyValueError::new_err(format!("Not a score: {e}")))?;

        let line = if track {
            rustigc::TrackLine::Draw
        } else {
            rustigc::TrackLine::Skip
        };

        py.detach(|| {
            let collection = self
                .inner
                .export(flight, score.as_ref(), line)
                .map_err(|e| e.to_string())?;

            serde_json::to_string(&collection)
                .map_err(|e| format!("Failed to serialize geojson: {e}"))
        })
        .map_err(PyValueError::new_err)
    }

    fn __repr__(&self) -> String {
        let pilot = self.get_header("PLT").map(|(text, _)| text);
        format!("Log(fixes={}, pilot={:?})", self.inner.track.len(), pilot)
    }
}

/// Scoring window on a table of coordinates. It needs no log.
///
/// This is the raw binding behind `rustigc_py.Scorer`. Use `rustigc_py.Scorer`.
#[pyclass(name = "RustScorer")]
struct PyScorer {
    /// Scorer of the core library. It is not `Sync`, so a mutex guards it.
    inner: Mutex<rustigc::Scorer>,
}

#[pymethods]
impl PyScorer {
    /// Prepare an `(N, 2)` float64 array of `[latitude, longitude]`, in degrees and in flight
    /// order.
    ///
    /// Raise ValueError if the array is not C-contiguous, does not have two columns, has less than
    /// two points, or has a coordinate out of range.
    #[new]
    #[pyo3(text_signature = "(points)")]
    fn new(points: PyReadonlyArray2<f64>) -> PyResult<Self> {
        // Check the shape: an (N, 3) array can also be split into pairs.
        let &[_, 2] = points.shape() else {
            return Err(PyValueError::new_err(format!(
                "points must be an (N, 2) array of [latitude, longitude], got {:?}",
                points.shape()
            )));
        };

        let flat = points.as_slice().map_err(|_| {
            PyValueError::new_err(
                "points must be C-contiguous; try numpy.ascontiguousarray",
            )
        })?;

        // The only copy: into the `Scorer`.
        let (table, _) = flat.as_chunks::<2>();

        let inner = rustigc::Scorer::from_vec(table.to_vec())
            .map_err(|e| PyValueError::new_err(e.to_string()))?;

        Ok(Self {
            inner: Mutex::new(inner),
        })
    }

    /// Score the table against each rule of `ruleset` and return the best result as JSON. Each fix
    /// of the result is an index into the table.
    ///
    /// Return `None` if no rule scores the table.
    #[pyo3(text_signature = "($self, ruleset)")]
    fn score(&self, py: Python<'_>, ruleset: &PyRuleset) -> PyResult<Option<String>> {
        let ruleset = &ruleset.inner;
        py.detach(|| {
            let scorer = self.inner.lock().unwrap();
            scorer.solve(ruleset)
        })
        .map(|scored| serde_json::to_string(&scored))
        .transpose()
        .map_err(|e| PyValueError::new_err(format!("Failed to serialize score: {e}")))
    }
}

/// Set of rules to score against, from a preset or from JSON.
///
/// This is the raw binding behind `rustigc_py.Ruleset`. Use `rustigc_py.Ruleset`.
#[pyclass(name = "RustRuleset", frozen)]
struct PyRuleset {
    /// Ruleset of the core library.
    inner: rustigc::Ruleset,
}

#[pymethods]
impl PyRuleset {
    /// Return the preset `id`, one of `preset_names()`. Raise ValueError if there is no such
    /// preset.
    #[staticmethod]
    #[pyo3(text_signature = "(id)")]
    fn preset(id: &str) -> PyResult<Self> {
        let inner = rustigc::Ruleset::preset(id)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Return a ruleset from text in the JSON format of the presets. Raise ValueError, with the
    /// line and the column, if the text is not a valid ruleset.
    #[staticmethod]
    #[pyo3(text_signature = "(text)")]
    fn from_json(text: &str) -> PyResult<Self> {
        let inner = rustigc::Ruleset::from_json(text)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Name that each result of this ruleset reports.
    #[getter]
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn __repr__(&self) -> String {
        format!("Ruleset({:?})", self.inner.name())
    }
}

/// Return the preset ids that `RustRuleset.preset` accepts.
#[pyfunction]
#[pyo3(text_signature = "()")]
fn preset_names() -> Vec<&'static str> {
    rustigc::preset_names().collect()
}

/// Raw bindings to the rustigc library.
///
/// Do not use this module directly: `rustigc_py` wraps it with numpy tracks and Python objects. It
/// holds `RustLog`, `RustScorer`, `RustRuleset`, `preset_names` and `FIX_DTYPE`. Flights and scores
/// are exchanged as JSON.
#[pymodule]
#[pyo3(name = "_bindings")]
fn rustigc_py_bindings(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<PyLog>()?;
    m.add_class::<PyScorer>()?;
    m.add_class::<PyRuleset>()?;
    m.add_function(wrap_pyfunction!(preset_names, m)?)?;

    Python::attach(|py| {
        let numpy = py.import("numpy")?;

        // `repr(C)` layout of `rustigc::Fix`, padding included.
        let dtype_spec = PyList::new(
            py,
            &[
                PyTuple::new(py, ["timestamp", "u4"])?,
                PyTuple::new(py, ["_pad", "u4"])?,
                PyTuple::new(py, ["latitude", "f8"])?,
                PyTuple::new(py, ["longitude", "f8"])?,
                PyTuple::new(py, ["baro_altitude", "i4"])?,
                PyTuple::new(py, ["gnss_altitude", "i4"])?,
            ],
        )?;

        let dtype = numpy.getattr("dtype")?.call1((dtype_spec,))?;
        m.add("FIX_DTYPE", dtype)?;

        Ok::<(), PyErr>(())
    })?;

    Ok(())
}
