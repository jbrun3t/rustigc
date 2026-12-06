// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! WebAssembly bindings for rustigc.
//!
//! Values are exchanged as plain data, with the `snake_case` field names of the core library. The
//! method names have the same style.
//!
//! No map is exchanged. `serde_wasm_bindgen` converts a map to a `Map`, which `JSON.stringify`
//! prints as `{}`. Read the headers one key at a time with `header`.

use rustigc::{Flight, TrackLine};
use wasm_bindgen::prelude::*;

/// Types for the generated `.d.ts`. Each field is the same as in the serde derives of the core
/// library.
#[wasm_bindgen]
extern "C" {
    /// `Flight` argument. An extern type keeps it optional in the `.d.ts`.
    #[wasm_bindgen(typescript_type = "Flight")]
    pub type FlightArg;

    /// `Score` argument, for the same reason.
    #[wasm_bindgen(typescript_type = "Score")]
    pub type ScoreArg;
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &'static str = r#"
/** One position fix. */
export interface Fix {
    /** Milliseconds from the instant that `Log.datetime` gives. */
    timestamp: number;
    /** Latitude in decimal degrees, positive to the north. */
    lat: number;
    /** Longitude in decimal degrees, positive to the east. */
    lon: number;
    /** Pressure altitude in meters. */
    baro_alt: number;
    /** GNSS altitude in meters. */
    gnss_alt: number;
}

/** One flight section, as fix indices into the track where it was detected. */
export interface Flight {
    /** Takeoff: index of the first fix in flight. */
    start: number;
    /**
     * Landing: index of the first fix on the ground after the flight. If the track ends in
     * flight, it is the index of the last fix.
     */
    stop: number;
}

/** One header value and its source. */
export interface Header {
    /** Value as written, without its key. */
    text: string;
    /** Source of the header. */
    origin: "flightrecorder" | "observer" | "pilot" | "unknown";
}

/**
 * Result of the best rule. Each fix is an index into the track that was scored.
 */
export interface Score {
    /** Name of the ruleset, for example `"xcontest"`. */
    ruleset: string;
    /** Name of the variant that scored, for example `"closed fai triangle"`. */
    description: string;
    /** Scored distance in meters, after the penalty, rounded to the millimeter. */
    distance_m: number;
    /** Length of the closing leg of a circuit, in meters. 0 for an open task. */
    gap_m: number;
    /** Largest gap that the variant accepts, in meters. 0 for an open task. */
    threshold_m: number;
    /** Scored distance in kilometers, after the penalty. */
    distance_km: number;
    /** Score, in the points of the ruleset. */
    score: number;
    /** Distance that the rule subtracts for the gap, in kilometers. */
    penalty: number;
    /** Multiplier of the variant. */
    multiplier: number;
    /** First fix of the scored window. */
    takeoff: number;
    /** Fix where the task starts. */
    entry: number;
    /** Turnpoints of the task, in flight order. */
    turnpoints: number[];
    /** Fix where the task ends. */
    exit: number;
    /** Last fix of the scored window. */
    landing: number;
    /** `true` if the task is a circuit. */
    circuit: boolean;
}
"#;

/// Parsed IGC log.
#[wasm_bindgen]
pub struct Log {
    /// Log of the core library.
    inner: rustigc::Log,
}

#[wasm_bindgen]
impl Log {
    /// Parses the content of an IGC file. Throws if the bytes are not usable IGC.
    #[wasm_bindgen(constructor)]
    pub fn new(content: &[u8]) -> Result<Log, JsError> {
        let inner = rustigc::Log::new(content)
            .map_err(|e| JsError::new(&format!("Failed to parse IGC file: {e}")))?;

        Ok(Log { inner })
    }

    /// Number of fixes in the track.
    #[wasm_bindgen(getter)]
    pub fn fix_count(&self) -> usize {
        self.inner.track.len()
    }

    /// 3-letter codes of the headers of this log.
    #[wasm_bindgen(getter)]
    pub fn header_keys(&self) -> Vec<String> {
        self.inner.headers.keys().cloned().collect()
    }

    /// Returns one header, or `undefined` if the log has no such key.
    ///
    /// `key` is a 3-letter code: `"PLT"` for the pilot, `"GTY"` for the glider, `"DTE"` for the
    /// date, ... `header_keys` gives the codes of this log.
    #[wasm_bindgen(unchecked_return_type = "Header | undefined")]
    pub fn header(&self, key: &str) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.inner.headers.get(key))?)
    }

    /// Full track, one object per fix.
    #[wasm_bindgen(getter, unchecked_return_type = "Fix[]")]
    pub fn track(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.inner.track)?)
    }

    /// Same track as raw `#[repr(C)] Fix` bytes: 32 bytes per fix, little-endian.
    ///
    /// It is about 10x faster than `track`, with the decoding included. `rustigc-wasm-utils` has a
    /// decoder, and the README gives the layout.
    #[wasm_bindgen(getter)]
    pub fn track_bytes(&self) -> Vec<u8> {
        let track = &self.inner.track;
        // SAFETY: `Fix` is `repr(C)`, and `to_vec` copies the slice during the borrow.
        unsafe {
            std::slice::from_raw_parts(
                track.as_ptr() as *const u8,
                std::mem::size_of_val(&track[..]),
            )
        }
        .to_vec()
    }

    /// Returns the instant from which the fix timestamps of this log count, as an ISO 8601 string.
    /// Returns `undefined` if there is no usable `HFDTE` header.
    pub fn datetime(&self) -> Option<String> {
        self.inner.datetime()
    }

    /// Returns the offset from UTC to local time in hours, as the recorder declares it in `TZN`.
    /// Returns `undefined` if the header is missing or its value is not a plausible offset.
    pub fn tzn(&self) -> Option<f64> {
        self.inner.tzn()
    }

    /// Returns one fix. Throws if `index` is not in the track.
    #[wasm_bindgen(unchecked_return_type = "Fix")]
    pub fn fix(&self, index: usize) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(self.get(index)?)?)
    }

    /// Returns the flight sections detected in the track. The array is empty if no flight is found.
    #[wasm_bindgen(unchecked_return_type = "Flight[]")]
    pub fn flights(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.inner.flights())?)
    }

    /// Returns the detected flight with the most fixes, or `undefined` if there is none.
    #[wasm_bindgen(unchecked_return_type = "Flight | undefined")]
    pub fn longest_flight(&self) -> Result<JsValue, JsError> {
        let flights = self.inner.flights();
        Ok(serde_wasm_bindgen::to_value(&Flight::longest(&flights))?)
    }

    /// Scores `window` against each rule of `ruleset` and returns the best result.
    ///
    /// `window` defaults to the longest detected flight. Returns `undefined` if no rule scores.
    /// Throws if the window is not in this track, or if no window is given and no flight is
    /// detected.
    #[wasm_bindgen(unchecked_return_type = "Score | undefined")]
    pub fn score(
        &self,
        ruleset: &Ruleset,
        window: Option<FlightArg>,
    ) -> Result<JsValue, JsError> {
        let given: Option<rustigc::Flight> = match window {
            Some(value) => serde_wasm_bindgen::from_value(value.into())?,
            None => None,
        };

        let window = given
            .or_else(|| Flight::longest(&self.inner.flights()).copied())
            .ok_or_else(|| JsError::new("no flight detected, pass an explicit window"))?;

        let scored = self
            .inner
            .score(&ruleset.inner, window.start, window.stop)?;

        Ok(serde_wasm_bindgen::to_value(&scored)?)
    }

    /// Returns the GeoJSON of the log. It draws `window` and `scored` if they are given, and the
    /// track line unless `track` is `false`. Each feature has a `role`: `track`, `marker`, `leg`,
    /// `closing`, `score` or `metadata`.
    ///
    /// Throws if a layer does not have the expected fields, or uses a fix index that is not in the
    /// track.
    pub fn export(
        &self,
        window: Option<FlightArg>,
        scored: Option<ScoreArg>,
        track: Option<bool>,
    ) -> Result<String, JsError> {
        let window: Option<rustigc::Flight> = match window {
            Some(value) => serde_wasm_bindgen::from_value(value.into())?,
            None => None,
        };
        let scored: Option<rustigc::ScoringResult> = match scored {
            Some(value) => serde_wasm_bindgen::from_value(value.into())?,
            None => None,
        };

        let line = match track.unwrap_or(true) {
            true => TrackLine::Draw,
            false => TrackLine::Skip,
        };

        let collection = self.inner.export(window, scored.as_ref(), line)?;

        Ok(serde_json::to_string(&collection)?)
    }

    /// Returns the GeoJSON of the track, its longest detected flight, and the score of that flight
    /// with `ruleset`. Use `export` if you already have the flight and the score.
    pub fn describe(&self, ruleset: &Ruleset) -> Result<String, JsError> {
        Ok(serde_json::to_string(
            &self.inner.describe(&ruleset.inner)?,
        )?)
    }
}

impl Log {
    /// Returns the fix `index`, or an error if it is not in the track.
    fn get(&self, index: usize) -> Result<&rustigc::Fix, JsError> {
        self.inner.track.get(index).ok_or_else(|| {
            JsError::new(&format!(
                "fix {index} is out of range, the track holds {}",
                self.inner.track.len()
            ))
        })
    }
}

/// Scoring window on a table of coordinates. It needs no `Log`.
#[wasm_bindgen]
pub struct Scorer {
    /// Scorer of the core library.
    inner: rustigc::Scorer,
}

#[wasm_bindgen]
impl Scorer {
    /// Prepares `coords`: latitude and longitude values in alternation, in decimal degrees and in
    /// flight order.
    ///
    /// Throws if `coords` does not hold two full pairs or more, or if a coordinate is out of range.
    #[wasm_bindgen(constructor)]
    pub fn new(coords: Box<[f64]>) -> Result<Scorer, JsError> {
        if !coords.len().is_multiple_of(2) {
            return Err(JsError::new(&format!(
                "{} coordinates is not a whole number of latitude, longitude pairs",
                coords.len()
            )));
        }

        let points = coords.len() / 2;
        // SAFETY: a `Box<[f64]>` of even length and a `Box<[[f64; 2]]>` of half that length have
        // the same size and alignment. The allocation is therefore dropped with its own layout.
        let table = unsafe {
            let ptr = Box::into_raw(coords) as *mut [f64; 2];
            Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, points))
        };

        let inner = rustigc::Scorer::from_vec(table.into_vec())?;

        Ok(Scorer { inner })
    }

    /// Scores the table against each rule of `ruleset` and returns the best result.
    ///
    /// Each fix of the result is an index into the table. Returns `undefined` if no rule scores.
    #[wasm_bindgen(unchecked_return_type = "Score | undefined")]
    pub fn solve(&self, ruleset: &Ruleset) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(
            &self.inner.solve(&ruleset.inner),
        )?)
    }
}

/// Set of rules to score against: a preset, or one from the caller in the JSON format of the
/// presets.
#[wasm_bindgen]
pub struct Ruleset {
    /// Ruleset of the core library.
    inner: rustigc::Ruleset,
}

#[wasm_bindgen]
impl Ruleset {
    /// Returns the preset `id`, one of `preset_names()`. Throws if there is no such preset.
    pub fn preset(id: &str) -> Result<Ruleset, JsError> {
        Ok(Ruleset {
            inner: rustigc::Ruleset::preset(id)?,
        })
    }

    /// Returns a ruleset from text in the JSON format of the presets. Throws, with the line and the
    /// column, if the text is not a valid ruleset.
    pub fn from_json(text: &str) -> Result<Ruleset, JsError> {
        Ok(Ruleset {
            inner: rustigc::Ruleset::from_json(text)?,
        })
    }

    /// Name that each result of this ruleset reports.
    #[wasm_bindgen(getter)]
    pub fn name(&self) -> String {
        self.inner.name().to_string()
    }
}

/// Returns the preset ids that `Ruleset.preset` accepts.
#[wasm_bindgen]
pub fn preset_names() -> Vec<String> {
    rustigc::preset_names().map(String::from).collect()
}
