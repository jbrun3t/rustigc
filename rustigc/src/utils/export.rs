// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! GeoJSON output for a track, its detected flights and their scores.

use geojson::{Feature, FeatureCollection, Geometry, JsonObject, JsonValue};

use super::geometry::{
    AntimeridianCheck, BBox, Geodesic, PointCoords, PointDistance, SPoint,
};
use super::iter::pairs;
use crate::score::round_mm;
use crate::{Fix, Flight, Log, Ruleset, ScoreError, ScoringResult, TrackError};

/// Header codes that the `metadata` feature copies.
const LABELS: [&str; 1] = ["PLT"];

/// One layer of a flight, as GeoJSON.
///
/// [`Flight`] and [`ScoringResult`] implement it, and [`Log::export`] draws them. A layer holds
/// only fix indices, so draw it against the track that it comes from.
///
/// # Roles
///
/// Each feature has a `role`:
///
/// | `role` | geometry | content |
/// | --- | --- | --- |
/// | `track` | LineString, 3D | the full flown line and its `coordTimes` |
/// | `marker` | Point, 3D | `name`, `fix`, `timestamp` |
/// | `leg` | LineString | one scored leg: `name` (`leg0`…), `from`, `to`, `distance_m` |
/// | `closing` | LineString | one closing part of a circuit, with the name `entry`, `exit` or `gap` |
/// | `metadata` | none | `datetime`, `tzn`, `headers` |
/// | `score` | none | `rule`, `score`, `distance_km`, `distance_m`, `gap_m`, `threshold_m`, `penalty`, `multiplier`, `circuit` |
///
/// The marker names are `takeoff`, `landing`, `Entry`, `tp0`…`tp(n-1)` and `Exit`. The `from` and
/// `to` of a leg refer to these names.
///
/// An open task has only `leg` features: `leg0` starts at the entry, and the last leg ends at the
/// exit. For a circuit, the `leg` features close over the turnpoints, and three `closing` features
/// go with them: `entry`, `exit` and `gap`. The `distance_m` of a leg is its geodesic length.
///
/// `datetime` is ISO 8601. Each `timestamp` and each `coordTimes` entry is in milliseconds after
/// it. `tzn` is the offset to local time in hours, if the log declares one. `headers` holds the
/// pilot name.
///
/// Positions are `[lon, lat]`. Markers and the track add `gnss_alt` as a third value. Degrees are
/// rounded to eight decimals.
pub trait GeoJson: Sync {
    /// Returns the features of this layer. `track` gives the position of each fix index.
    ///
    /// # Errors
    ///
    /// [`TrackError::FixOutOfRange`] if a fix of this layer is not in `track`.
    fn features(&self, track: &[Fix]) -> Result<Vec<Feature>, TrackError>;
}

// --- Helpers ---

/// Creates properties with the given `role`.
fn props(role: &str) -> JsonObject {
    let mut props = JsonObject::new();
    props.insert("role".into(), role.into());
    props
}

/// Rounds to eight decimals, which is about one millimeter.
fn round_deg(degrees: f64) -> f64 {
    (degrees * 1e8).round() / 1e8
}

/// Returns `[lon, lat]` of a fix.
fn position(fix: &Fix) -> [f64; 2] {
    [round_deg(fix.lon), round_deg(fix.lat)]
}

/// Returns `[lon, lat, gnss_alt]` of a fix.
fn position3d(fix: &Fix) -> [f64; 3] {
    [round_deg(fix.lon), round_deg(fix.lat), fix.gnss_alt as f64]
}

/// Returns the timestamp of each fix, for `coordTimes`.
fn coord_times(track: &[Fix]) -> Vec<JsonValue> {
    track.iter().map(|fix| fix.timestamp.into()).collect()
}

// --- Geometries ---

/// Returns the fix `index` of `track`. An index out of range gives an error, where an index
/// expression would panic.
fn at(track: &[Fix], index: usize) -> Result<&Fix, TrackError> {
    track.get(index).ok_or(TrackError::FixOutOfRange {
        index,
        len: track.len(),
    })
}

/// Creates a `marker` feature on the fix `fix.0`, with the name `fix.1`.
fn marker(
    track: &[Fix],
    fix: &(usize, &str),
    symbol: &str,
    color: &str,
) -> Result<Feature, TrackError> {
    let f = at(track, fix.0)?;
    let mut props = props("marker");
    props.insert("name".into(), fix.1.into());
    props.insert("marker-symbol".into(), symbol.into());
    props.insert("marker-color".into(), color.into());
    props.insert("fix".into(), fix.0.into());
    props.insert("timestamp".into(), f.timestamp.into());

    Ok(Feature {
        geometry: Some(Geometry::new_point(position3d(f))),
        properties: Some(props),
        ..Default::default()
    })
}

/// Gives the `takeoff` and `landing` markers.
impl GeoJson for Flight {
    fn features(&self, track: &[Fix]) -> Result<Vec<Feature>, TrackError> {
        Ok(vec![
            marker(track, &(self.start, "takeoff"), "airport", "#333333")?,
            marker(track, &(self.stop, "landing"), "cancel", "#333333")?,
        ])
    }
}

/// Creates the `score` feature: the scalar values of the result, with no geometry.
fn score(result: &ScoringResult) -> Feature {
    let mut props = props("score");
    props.insert("rule".into(), result.description.clone().into());
    props.insert("score".into(), result.score.into());
    props.insert("distance_km".into(), result.distance_km.into());
    props.insert("distance_m".into(), result.distance_m.into());
    props.insert("gap_m".into(), result.gap_m.into());
    props.insert("threshold_m".into(), result.threshold_m.into());
    props.insert("penalty".into(), result.penalty.into());
    props.insert("multiplier".into(), result.multiplier.into());
    props.insert("circuit".into(), result.circuit.into());

    Feature {
        geometry: None,
        properties: Some(props),
        ..Default::default()
    }
}

/// Creates a straight line between two named fixes, with its geodesic length.
fn leg(
    track: &[Fix],
    from: &(usize, &str),
    to: &(usize, &str),
    role: &str,
    name: &str,
    color: &str,
    width: usize,
) -> Result<Feature, TrackError> {
    let (start, end) = (at(track, from.0)?, at(track, to.0)?);
    let mut props = props(role);
    props.insert("name".into(), name.into());
    props.insert("stroke".into(), color.into());
    props.insert("stroke-width".into(), width.into());
    props.insert("from".into(), from.1.into());
    props.insert("to".into(), to.1.into());
    props.insert(
        "distance_m".into(),
        round_mm(Geodesic::distance(start, end)).into(),
    );

    Ok(Feature {
        geometry: Some(Geometry::new_line_string([position(start), position(end)])),
        properties: Some(props),
        ..Default::default()
    })
}

/// Gives the score, the legs of the task, and a marker on each fix that the rule selected.
impl GeoJson for ScoringResult {
    fn features(&self, track: &[Fix]) -> Result<Vec<Feature>, TrackError> {
        let mut features = Vec::new();

        features.push(score(self));

        let tp_names: Vec<String> = (0..self.turnpoints.len())
            .map(|i| format!("tp{i}"))
            .collect();
        let mut chain: Vec<(usize, &str)> = self
            .turnpoints
            .iter()
            .zip(&tp_names)
            .map(|(&fix, name)| (fix, name.as_str()))
            .collect();

        for tp in chain.iter() {
            features.push(marker(track, tp, "marker", "#0000ff")?);
        }

        let entry = (self.entry, "Entry");
        let exit = (self.exit, "Exit");
        features.push(marker(track, &entry, "marker", "#00a000")?);
        features.push(marker(track, &exit, "marker", "#ff0000")?);

        if !self.circuit {
            // The legs of an open task go from the entry to the exit.
            chain.insert(0, entry);
            chain.push(exit);
        } else {
            features.push(leg(
                track, &entry, &chain[0], "closing", "entry", "#ff8000", 1,
            )?);
            features.push(leg(
                track,
                &chain[chain.len() - 1],
                &exit,
                "closing",
                "exit",
                "#ff8000",
                1,
            )?);

            features.push(leg(track, &exit, &entry, "closing", "gap", "#00a000", 2)?);
        }

        // An empty chain means a rule with a cardinality below 2.
        assert!(!chain.is_empty());

        let legs: Vec<Feature> = pairs(&chain, self.circuit)
            .enumerate()
            .map(|(n, (from, to))| {
                let name = format!("leg{n}");
                leg(track, from, to, "leg", &name, "#ffff00", 3)
            })
            .collect::<Result<_, _>>()?;

        features.extend(legs);

        Ok(features)
    }
}

/// Selects if the flown line of a log is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackLine {
    /// Include the `track` feature: the full line as flown.
    Draw,
    /// Do not include it. Only the metadata and the given layers remain.
    Skip,
}

impl Log {
    /// Creates the `metadata` feature.
    fn metadata_export(&self) -> Feature {
        let mut props = props("metadata");

        if let Some(origin) = self.datetime() {
            props.insert("datetime".into(), origin.into());
        }

        if let Some(tzn) = self.tzn() {
            props.insert("tzn".into(), tzn.into());
        }

        let headers: JsonObject = LABELS
            .into_iter()
            .filter_map(|code| {
                Some((code.into(), self.headers.get(code)?.text.clone().into()))
            })
            .collect();

        if !headers.is_empty() {
            props.insert("headers".into(), headers.into());
        }

        Feature {
            geometry: None,
            properties: Some(props),
            ..Default::default()
        }
    }

    /// Creates the `track` feature.
    fn trackline_export(&self) -> Feature {
        let mut props = props("track");
        props.insert("stroke".into(), "#ff0000".into());
        props.insert("stroke-width".into(), 2.into());

        props.insert("coordTimes".into(), coord_times(&self.track).into());

        Feature {
            geometry: Some(Geometry::new_line_string(self.track.iter().map(position3d))),
            properties: Some(props),
            ..Default::default()
        }
    }

    /// Draws `layers` on this log. `line` selects if the flown line is included.
    ///
    /// The `metadata` feature is always included. The collection has no `bbox` if the track crosses
    /// the antimeridian.
    ///
    /// # Errors
    ///
    /// [`TrackError::FixOutOfRange`] if a layer uses a fix that is not in the track of this log.
    pub fn export_with(
        &self,
        layers: &[&dyn GeoJson],
        line: TrackLine,
    ) -> Result<FeatureCollection, TrackError> {
        let mut features = Vec::new();

        features.push(self.metadata_export());

        if line == TrackLine::Draw {
            features.push(self.trackline_export());
        }

        for layer in layers {
            features.extend(layer.features(&self.track)?);
        }

        // GeoJSON requires west, south, east, north.
        // FIXME: no bbox for a track crossing the antimeridian
        let bbox = (!self.track.crosses_antimeridian())
            .then(|| BBox::<SPoint>::from_items(&self.track))
            .flatten()
            .map(|b| {
                [b.min.x(), b.min.y(), b.max.x(), b.max.y()]
                    .map(round_deg)
                    .to_vec()
            });

        Ok(FeatureCollection {
            bbox,
            features,
            foreign_members: None,
        })
    }

    /// Draws `window` and `scored`, the task found in that window, if they are given.
    ///
    /// # Errors
    ///
    /// [`TrackError::FixOutOfRange`] if one of them comes from a longer track.
    pub fn export(
        &self,
        window: Option<Flight>,
        scored: Option<&ScoringResult>,
        line: TrackLine,
    ) -> Result<FeatureCollection, TrackError> {
        let mut layers: Vec<&dyn GeoJson> = Vec::new();

        if let Some(window) = &window {
            layers.push(window);
        }

        if let Some(result) = scored {
            layers.push(result);
        }

        self.export_with(&layers, line)
    }

    /// Returns all that this log can tell about itself: the longest flight detected in it, and the
    /// score of that flight with `ruleset`.
    ///
    /// Use [`Log::export`] if you already have the flight and the score.
    ///
    /// # Errors
    ///
    /// [`ScoreError::Track`] only if the detected window is not in the track of this log, which is
    /// a bug in the detection.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use rustigc::{Log, Ruleset};
    ///
    /// let log = Log::new(&std::fs::read("flight.igc")?)?;
    /// let collection = log.describe(&Ruleset::preset("xcontest")?)?;
    ///
    /// println!("{collection}");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn describe(&self, ruleset: &Ruleset) -> Result<FeatureCollection, ScoreError> {
        let window = Flight::longest(&self.flights()).copied();
        let scored = window
            .map(|w| self.score(ruleset, w.start, w.stop))
            .transpose()?
            .flatten();

        // No value here comes from the caller. An index out of range is a bug in the detection or
        // in the scoring, not an error to report.
        Ok(self
            .export(window, scored.as_ref(), TrackLine::Draw)
            .expect("detection and scoring index this log's own track"))
    }
}
