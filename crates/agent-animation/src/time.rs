//! The time curve: a curve's layer of time remap.
//!
//! Every curve — where a joint is, which way its stick points — is a function
//! of a parameter: the time its keys were authored at. A time curve is a
//! curve from clip time into that parameter space, an R → R Catmull-Rom
//! spline through control points `(time, parameter)`. With no control points
//! it is the identity and the curve plays as authored; with them the curve is
//! read where the time curve says, so the clip can be slowed, held, run
//! backwards or skipped — per curve, each of a joint's curves with its own.
//!
//! The control points live on the curve itself: one sits at the position the
//! curve has at its parameter, and carries two controllers. R3 slides it along
//! the curve — the handle is free in the world while it is dragged, and its
//! projection onto the neighbourhood of the curve becomes the parameter. R1
//! says when in the clip it applies, and is kept between its neighbours'
//! times so the curve stays a function.
//!
//! The spline is the same non-uniform Catmull-Rom the clip's translation keys
//! are joined with (see `agent_usd::spline`): the tangent at a control point
//! is the slope of the line through its two neighbours, an end takes the slope
//! of the one neighbour it has, and outside the control points the parameter
//! is held.

use std::collections::BTreeMap;

use glam::Vec3;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Which of a joint's two curves a time curve rides on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeComponent {
    /// Where the joint is.
    Translation,
    /// Which way its stick points, and how far it twists about it.
    Rotation,
}

/// A joint's two time curves: each of the joint's curves has its own, so its
/// translation and its rotation can be retimed apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeCurves {
    /// The time curve of where the joint is.
    pub translation: TimeCurve,
    /// The time curve of which way its stick points.
    pub rotation: TimeCurve,
}

impl TimeCurves {
    /// The time curve of one of the joint's curves.
    pub fn get(&self, component: TimeComponent) -> &TimeCurve {
        match component {
            TimeComponent::Translation => &self.translation,
            TimeComponent::Rotation => &self.rotation,
        }
    }

    /// The time curve of one of the joint's curves, to edit.
    pub fn get_mut(&mut self, component: TimeComponent) -> &mut TimeCurve {
        match component {
            TimeComponent::Translation => &mut self.translation,
            TimeComponent::Rotation => &mut self.rotation,
        }
    }
}

/// One control point of a time curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeKey {
    /// When in the clip it applies.
    pub time: f64,
    /// Where the remapped curve is read at that time: a parameter of the
    /// original curve.
    pub parameter: f64,
}

/// A curve's time remap: a Catmull-Rom curve from clip time into the
/// parameter space of the curve it rides on.
///
/// Empty is the identity: the curve is read at the clip's own time. Once it
/// holds control points their number never changes, so a control point's id
/// names the same one for as long as the clip is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeCurve {
    /// Control points, rising in `time`.
    pub keys: Vec<TimeKey>,
}

impl TimeCurve {
    /// The curve that leaves time alone.
    pub fn identity() -> Self {
        Self::default()
    }

    /// The curve that leaves time alone and can be edited: one control point
    /// per parameter, each at its own time.
    pub fn seeded(parameters: &[f64]) -> Self {
        Self {
            keys: parameters
                .iter()
                .map(|parameter| TimeKey {
                    time: *parameter,
                    parameter: *parameter,
                })
                .collect(),
        }
    }

    /// Whether the curve is exactly the identity — every control point on the
    /// diagonal. A seeded curve is, and stays so until one is dragged.
    pub fn is_identity(&self) -> bool {
        self.keys.iter().all(|key| key.time == key.parameter)
    }

    /// Whether the control points are a function's: finite, and rising in
    /// time. Anything else reads as the identity, so a curve that went wrong
    /// can never put a NaN into a pose.
    pub fn is_well_formed(&self) -> bool {
        self.keys.iter().enumerate().all(|(index, key)| {
            key.time.is_finite()
                && key.parameter.is_finite()
                && (index == 0 || key.time > self.keys[index - 1].time)
        })
    }

    /// The parameter the remapped curve is read at when the clip is at
    /// `time`.
    ///
    /// Before the first control point and from the last one on, the parameter
    /// is held — as a clip's component is held outside its keys.
    pub fn at(&self, time: f64) -> f64 {
        if self.keys.is_empty() || !self.is_well_formed() {
            return time;
        }
        let keys = &self.keys;
        if !time.is_finite() || time <= keys[0].time {
            return keys[0].parameter;
        }
        let last = keys.len() - 1;
        if time >= keys[last].time {
            return keys[last].parameter;
        }
        let upper = keys.partition_point(|key| key.time <= time);
        let (from, to) = (keys[upper - 1], keys[upper]);
        let span = to.time - from.time;
        if span <= 0.0 {
            return from.parameter;
        }
        // The Hermite basis in factored form, as `agent_usd::spline` writes
        // it: no cancellation at either end of the segment.
        let u = (time - from.time) / span;
        let h00 = (1.0 - u) * (1.0 - u) * (1.0 + 2.0 * u);
        let h10 = u * (1.0 - u) * (1.0 - u);
        let h01 = u * u * (3.0 - 2.0 * u);
        let h11 = u * u * (u - 1.0);
        h00 * from.parameter
            + h10 * span * slope(keys, upper - 1)
            + h01 * to.parameter
            + h11 * span * slope(keys, upper)
    }
}

/// The Catmull-Rom tangent at a control point: the slope of the line through
/// its two neighbours, or through the one neighbour an end has.
fn slope(keys: &[TimeKey], index: usize) -> f64 {
    let (before, after) = match (
        index.checked_sub(1),
        (index + 1 < keys.len()).then_some(index + 1),
    ) {
        (Some(before), Some(after)) => (before, after),
        (None, Some(after)) => (index, after),
        (Some(before), None) => (before, index),
        (None, None) => return 0.0,
    };
    let span = keys[after].time - keys[before].time;
    if span <= 0.0 {
        return 0.0;
    }
    (keys[after].parameter - keys[before].parameter) / span
}

/// How far along a curve's parameters a dragged handle may look for its
/// projection: a tenth of the curve's whole parameter span on either side of
/// where the control point already is.
///
/// A neighbourhood, and not the whole curve, is what makes the handle slide
/// instead of jump: a walk's foot passes near where it was half a cycle ago,
/// and a swinging stick comes back along almost the same arc — the nearest
/// point of the whole curve would be on the other pass.
pub const NEIGHBOURHOOD: f64 = 0.1;

/// The parameter of the point on a sampled curve nearest to `position`,
/// looking only at the part of the curve within `window` of `around`.
///
/// `parameters` are the parameter of each sample in `points`, rising. The
/// answer is never outside `[around - window, around + window]`, nor outside
/// the parameters the curve is sampled at — a curve of one sample answers with
/// that sample — and `around` itself when there is nothing to project onto.
pub fn project(
    parameters: &[f64],
    points: &[Vec3],
    position: Vec3,
    around: f64,
    window: f64,
) -> f64 {
    let count = parameters.len().min(points.len());
    let usable = count > 0
        && around.is_finite()
        && window.is_finite()
        && position.is_finite()
        && parameters[..count]
            .iter()
            .all(|parameter| parameter.is_finite());
    if !usable {
        return around;
    }
    let (low, high) = (around - window.abs(), around + window.abs());
    // The samples inside the neighbourhood are a run: the parameters rise.
    let first = parameters[..count].partition_point(|parameter| *parameter < low);
    let end = parameters[..count].partition_point(|parameter| *parameter <= high);
    let mut best: Option<(f64, f64)> = None;
    // A segment that only partly lies in the neighbourhood is cut down to the
    // part that does, so the answer stays inside it.
    let mut consider = |from: usize, to: usize| {
        let (p0, p1) = (parameters[from], parameters[to]);
        let (a, b) = (points[from], points[to]);
        let along = b - a;
        let length = along.length_squared();
        let (mut start, mut stop) = (0.0, 1.0);
        if (p1 - p0).abs() > f64::EPSILON {
            start = ((low - p0) / (p1 - p0)).max(0.0);
            stop = ((high - p0) / (p1 - p0)).min(1.0);
        }
        if start > stop {
            return;
        }
        let amount = if length > f32::EPSILON {
            ((position - a).dot(along) / length).clamp(start as f32, stop as f32)
        } else {
            start as f32
        };
        let distance = crate::curve::squared_distance(a + along * amount, position);
        let parameter = p0 + (p1 - p0) * amount as f64;
        if best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, parameter));
        }
    };
    // The segments that touch the run: the one ending at its first sample,
    // those between its samples, and the one leaving its last.
    if first > 0 {
        consider(first - 1, first);
    }
    for index in first..end.saturating_sub(1) {
        consider(index, index + 1);
    }
    if end < count {
        consider(end - 1, end);
    }
    match best {
        Some((_, parameter)) => parameter,
        // No segment: a curve of one sample, or a neighbourhood narrower than
        // the samples. The nearest sample it has is the answer.
        None => {
            let index = parameters[..count]
                .iter()
                .enumerate()
                .min_by(|(_, left), (_, right)| {
                    (*left - around).abs().total_cmp(&(*right - around).abs())
                })
                .map_or(0, |(index, _)| index);
            parameters[index]
        }
    }
}

/// The time curves a sidecar names, by clip path and then joint path.
///
/// The sidecar is the asset's own configuration file — `name.axes.json`
/// beside it, where the axis rules live. New files keep one time table per
/// clip in the `time.clips` section:
///
/// ```json
/// { "version": 1,
///   "default": { "bone": "child" },
///   "joints": { "Hips/Torso": { "bone": "parent" } },
///   "time": { "clips": {
///     "/Character/Walk": {
///       "Hips/LLeg/LKnee/LFoot": {
///         "translation": [[101, 101], [102, 102.5], [103, 103]],
///         "rotation": [[101, 101], [102, 102]]
///       }
///     },
///     "/Character/Run": {
///       "Hips/LLeg/LKnee/LFoot": {
///         "translation": [[101, 101], [102, 101.5], [103, 103]]
///       }
///     }
///   } } }
/// ```
///
/// Every control point is `[time, parameter]`, and a curve the section leaves
/// out is the identity. The older, unpartitioned `time` table is still read;
/// it belongs to the clip that was selected when such a file was written.
/// `Err` for text that is not a sidecar, a version other than 1, or control
/// points that are not a function of time.
pub struct SavedTimeCurves {
    /// Time curves in the old sidecar shape, before clips had their own table.
    pub legacy: BTreeMap<String, TimeCurves>,
    /// Time curves in the current shape, keyed by clip path and joint path.
    pub clips: BTreeMap<String, BTreeMap<String, TimeCurves>>,
}

pub fn from_sidecar(text: &str) -> Result<SavedTimeCurves, String> {
    let file: Sidecar =
        serde_json::from_str(text).map_err(|error| format!("invalid time curves: {error}"))?;
    if let Some(version) = file.version
        && version != 1
    {
        return Err(format!("unsupported sidecar version {version}"));
    }

    let (legacy, clips) = match file.time {
        Value::Null => (BTreeMap::new(), BTreeMap::new()),
        Value::Object(mut time) if time.contains_key("clips") => {
            let clips = time
                .remove("clips")
                .expect("the clips section was just checked");
            if !time.is_empty() {
                return Err("the time section mixes clip tables with legacy joints".to_owned());
            }
            let raw =
                serde_json::from_value::<BTreeMap<String, BTreeMap<String, JointTime>>>(clips)
                    .map_err(|error| format!("invalid clip time curves: {error}"))?;
            let mut clips = BTreeMap::new();
            for (clip, joints) in raw {
                let joints = read_joints(joints, Some(&clip))?;
                if !joints.is_empty() {
                    clips.insert(clip, joints);
                }
            }
            (BTreeMap::new(), clips)
        }
        time => {
            let raw = serde_json::from_value::<BTreeMap<String, JointTime>>(time)
                .map_err(|error| format!("invalid time curves: {error}"))?;
            (read_joints(raw, None)?, BTreeMap::new())
        }
    };
    Ok(SavedTimeCurves { legacy, clips })
}

fn read_joints(
    raw: BTreeMap<String, JointTime>,
    clip: Option<&str>,
) -> Result<BTreeMap<String, TimeCurves>, String> {
    let mut joints = BTreeMap::new();
    for (name, joint) in raw {
        let curves = TimeCurves {
            translation: TimeCurve::from_pairs(joint.translation),
            rotation: TimeCurve::from_pairs(joint.rotation),
        };
        for (component, curve) in [
            (TimeComponent::Translation, &curves.translation),
            (TimeComponent::Rotation, &curves.rotation),
        ] {
            if !curve.keys.is_empty() && !curve.is_well_formed() {
                let context = clip.map_or_else(String::new, |clip| format!("{clip}: "));
                return Err(format!(
                    "{context}{name}: the {component:?} time curve's control points must be finite and rise in time"
                ));
            }
        }
        if !curves.translation.keys.is_empty() || !curves.rotation.keys.is_empty() {
            joints.insert(name, curves);
        }
    }
    Ok(joints)
}

/// Writes one clip's touched time curves into a sidecar's JSON, in place.
///
/// Only the joints named in `joints` are rewritten: a joint's curve that is
/// the identity takes its entry out, and every other joint and clip stays as
/// it is. The legacy table, if this is the first write to an old file, is
/// moved under `legacy_clip` before the new table is written.
pub fn write_into(
    sidecar: &mut Value,
    clip: &str,
    joints: &BTreeMap<String, TimeCurves>,
    legacy_clip: Option<&str>,
) {
    if joints.is_empty() {
        return;
    }
    if !sidecar.is_object() {
        *sidecar = Value::Object(Map::new());
    }
    let root = sidecar.as_object_mut().expect("an object");
    let time = root
        .entry("time")
        .or_insert_with(|| Value::Object(Map::new()));
    if !time.is_object() {
        *time = Value::Object(Map::new());
    }

    // Upgrade the old unpartitioned table without losing its entries. The
    // old format only represented the clip that was selected when it saved.
    if !time.get("clips").is_some_and(Value::is_object) {
        let legacy = std::mem::take(time);
        *time = Value::Object(Map::new());
        let mut clips = Map::new();
        if legacy.as_object().is_some_and(|table| !table.is_empty()) {
            clips.insert(legacy_clip.unwrap_or(clip).to_owned(), legacy);
        }
        time.as_object_mut()
            .expect("an object")
            .insert("clips".to_owned(), Value::Object(clips));
    }
    let time = time.as_object_mut().expect("an object");
    let clips = time
        .entry("clips")
        .or_insert_with(|| Value::Object(Map::new()));
    if !clips.is_object() {
        *clips = Value::Object(Map::new());
    }
    let clips = clips.as_object_mut().expect("an object");
    let table = clips
        .entry(clip.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if !table.is_object() {
        *table = Value::Object(Map::new());
    }
    write_joints(table.as_object_mut().expect("an object"), joints);
    if table.as_object().expect("an object").is_empty() {
        clips.remove(clip);
    }
    if clips.is_empty() {
        time.remove("clips");
    }
    if time.is_empty() {
        root.remove("time");
    }
}

fn write_joints(time: &mut Map<String, Value>, joints: &BTreeMap<String, TimeCurves>) {
    for (name, curves) in joints {
        let entry = time
            .entry(name.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        let entry = entry.as_object_mut().expect("an object");
        for (component, curve) in [
            ("translation", &curves.translation),
            ("rotation", &curves.rotation),
        ] {
            if curve.is_identity() {
                entry.remove(component);
            } else {
                entry.insert(
                    component.to_owned(),
                    Value::Array(
                        curve
                            .keys
                            .iter()
                            .map(|key| json!([key.time, key.parameter]))
                            .collect(),
                    ),
                );
            }
        }
        if entry.is_empty() {
            time.remove(name);
        }
    }
}

/// The shape of a sidecar this module reads: its version and its `time`
/// section. The axis rules beside them are `MainAxes`' to read.
#[derive(Deserialize)]
struct Sidecar {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    time: Value,
}

#[derive(Deserialize)]
struct JointTime {
    #[serde(default)]
    translation: Vec<[f64; 2]>,
    #[serde(default)]
    rotation: Vec<[f64; 2]>,
}

impl TimeCurve {
    /// The curve whose control points are `[time, parameter]` pairs, as a
    /// sidecar writes them.
    fn from_pairs(pairs: Vec<[f64; 2]>) -> Self {
        Self {
            keys: pairs
                .into_iter()
                .map(|[time, parameter]| TimeKey { time, parameter })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_usd::Keys;

    fn curve(keys: &[(f64, f64)]) -> TimeCurve {
        TimeCurve {
            keys: keys
                .iter()
                .map(|(time, parameter)| TimeKey {
                    time: *time,
                    parameter: *parameter,
                })
                .collect(),
        }
    }

    #[test]
    fn an_empty_time_curve_leaves_time_alone() {
        let identity = TimeCurve::identity();
        assert!(identity.is_identity());
        assert!(identity.is_well_formed());
        for time in [-3.0, 0.0, 1.5, 101.0, 1.0e9] {
            assert_eq!(identity.at(time), time);
        }
        // A NaN time is not a time; the identity has no key to hold, so it
        // answers with what it was given.
        assert!(identity.at(f64::NAN).is_nan());
    }

    #[test]
    fn a_seeded_time_curve_is_the_identity_between_its_ends() {
        let parameters = [101.0, 102.5, 104.0, 110.0];
        let seeded = TimeCurve::seeded(&parameters);
        assert!(
            seeded.is_identity(),
            "every control point is on the diagonal"
        );
        assert_eq!(seeded.keys.len(), parameters.len());
        for step in 0..=90 {
            let time = 101.0 + step as f64 * 0.1;
            assert!(
                (seeded.at(time) - time).abs() < 1.0e-9,
                "at {time}: {}",
                seeded.at(time)
            );
        }
        // Outside the control points the parameter is held, as a clip's
        // component is held outside its keys.
        assert_eq!(seeded.at(100.0), 101.0);
        assert_eq!(seeded.at(111.0), 110.0);
    }

    #[test]
    fn the_time_curve_is_the_catmull_rom_spline_through_its_control_points() {
        let keys = [(0.0, 0.0), (1.0, 2.0), (3.0, 1.0), (4.0, 4.0)];
        let time_curve = curve(&keys);
        // The same control points as a translation track's keys, the parameter
        // along X: the clip's own spline is the reference.
        let track = Keys {
            times: keys.iter().map(|(time, _)| *time).collect(),
            values: keys
                .iter()
                .map(|(_, parameter)| [*parameter, 0.0, 0.0])
                .collect(),
        };
        for step in 0..=40 {
            let time = step as f64 * 0.1;
            let expected = agent_usd::spline::translation(&track, time).expect("a value")[0];
            assert!(
                (time_curve.at(time) - expected).abs() < 1.0e-12,
                "at {time}: {} against {expected}",
                time_curve.at(time)
            );
        }
        // It goes through every control point.
        for (time, parameter) in keys {
            assert!((time_curve.at(time) - parameter).abs() < 1.0e-12);
        }
        assert!(!time_curve.is_identity());
        assert!(time_curve.is_well_formed());
    }

    #[test]
    fn a_time_curve_holds_outside_its_control_points() {
        let time_curve = curve(&[(2.0, 5.0), (4.0, 9.0)]);
        assert_eq!(time_curve.at(1.0), 5.0);
        assert_eq!(time_curve.at(2.0), 5.0);
        assert_eq!(time_curve.at(4.0), 9.0);
        assert_eq!(time_curve.at(5.0), 9.0);
        assert_eq!(
            time_curve.at(f64::NAN),
            5.0,
            "a NaN time reads as the start"
        );
        // One control point is a curve that is one parameter everywhere.
        let held = curve(&[(2.0, 5.0)]);
        assert_eq!(held.at(0.0), 5.0);
        assert_eq!(held.at(3.0), 5.0);
    }

    #[test]
    fn control_points_that_are_not_a_function_read_as_the_identity() {
        for keys in [
            vec![(0.0, 0.0), (0.0, 1.0)],
            vec![(1.0, 0.0), (0.0, 1.0)],
            vec![(0.0, f64::NAN)],
            vec![(f64::INFINITY, 0.0)],
        ] {
            let broken = curve(&keys);
            assert!(!broken.is_well_formed(), "{keys:?}");
            for time in [0.0, 0.5, 1.0] {
                assert_eq!(broken.at(time), time, "{keys:?} at {time}");
            }
        }
    }

    /// A curve that goes out along +X for parameters 0..=5 and comes back
    /// beside itself — a tenth of a unit off — for 5..=10.
    fn there_and_back() -> (Vec<f64>, Vec<Vec3>) {
        let parameters = (0..=50).map(|step| step as f64 * 0.2).collect::<Vec<_>>();
        let points = parameters
            .iter()
            .map(|parameter| {
                if *parameter <= 5.0 {
                    Vec3::new(*parameter as f32, 0.0, 0.0)
                } else {
                    Vec3::new((10.0 - *parameter) as f32, 0.1, 0.0)
                }
            })
            .collect();
        (parameters, points)
    }

    #[test]
    fn a_handle_projects_onto_the_curve_beside_where_it_is() {
        let (parameters, points) = there_and_back();
        // Straight onto a segment: between two samples, and on one.
        let on = project(&parameters, &points, Vec3::new(3.13, 0.0, 0.0), 3.0, 1.0);
        assert!((on - 3.13).abs() < 1.0e-5, "{on}");
        // Off to the side: the foot of the perpendicular.
        let beside = project(&parameters, &points, Vec3::new(3.0, 2.0, -1.0), 3.0, 1.0);
        assert!((beside - 3.0).abs() < 1.0e-5, "{beside}");
        // The other pass is nearer the handle — and is not chosen, because it
        // is not in the neighbourhood. Without one, it would be.
        let handle = Vec3::new(1.0, 0.09, 0.0);
        let near = project(&parameters, &points, handle, 1.0, 1.0);
        assert!((near - 1.0).abs() < 1.0e-5, "{near}");
        let whole = project(&parameters, &points, handle, 1.0, 20.0);
        assert!((whole - 9.0).abs() < 1.0e-5, "{whole}");
    }

    #[test]
    fn a_projection_stays_inside_its_neighbourhood_and_its_curve() {
        let (parameters, points) = there_and_back();
        // A handle far beyond the curve's end stops at the edge of the
        // neighbourhood, and at the curve's own end.
        let ahead = project(&parameters, &points, Vec3::new(50.0, 0.0, 0.0), 4.0, 1.0);
        assert!((ahead - 5.0).abs() < 1.0e-5, "{ahead}");
        let behind = project(&parameters, &points, Vec3::new(-50.0, 0.0, 0.0), 0.5, 1.0);
        assert_eq!(behind, 0.0, "the curve starts at zero");
        // An empty neighbourhood still answers with the control point it has.
        let nowhere = project(&parameters, &points, Vec3::new(3.0, 0.0, 0.0), 3.2, 0.0);
        assert!((nowhere - 3.2).abs() <= 0.2 + 1.0e-9, "{nowhere}");
    }

    #[test]
    fn there_is_nothing_to_project_onto_in_a_curve_that_is_not_one() {
        let (parameters, points) = there_and_back();
        assert_eq!(project(&[], &[], Vec3::ZERO, 2.0, 1.0), 2.0);
        assert_eq!(project(&[2.0], &[Vec3::ZERO], Vec3::X, 3.0, 1.0), 2.0);
        assert_eq!(
            project(
                &parameters,
                &points,
                Vec3::new(f32::NAN, 0.0, 0.0),
                2.0,
                1.0
            ),
            2.0
        );
        assert!(project(&parameters, &points, Vec3::ZERO, f64::NAN, 1.0).is_nan());
        assert_eq!(
            project(&parameters, &points, Vec3::ZERO, 2.0, f64::NAN),
            2.0
        );
        // Parameters that do not rise are not a curve: the samples are what
        // there is, and a run cannot be found in them.
        let flat = [1.0, 1.0, 1.0];
        let dots = [Vec3::ZERO, Vec3::X, Vec3::Y];
        assert_eq!(project(&flat, &dots, Vec3::X, 1.0, 0.5), 1.0);
    }

    #[test]
    fn a_sidecar_reads_the_time_curves_it_names() {
        let joints = from_sidecar(
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "joints": { "Hips/Torso": { "bone": "parent" } },
                "time": {
                    "Hips/LLeg/LKnee/LFoot": {
                        "translation": [[101, 101], [102, 102.5], [103, 103]],
                        "rotation": [[101, 101], [102, 102]]
                    },
                    "Hips": { "translation": [[101, 105]] }
                }
            }"#,
        )
        .expect("the sidecar parses")
        .legacy;
        assert_eq!(joints.len(), 2);
        let foot = &joints["Hips/LLeg/LKnee/LFoot"];
        assert_eq!(
            foot.translation.keys,
            vec![
                TimeKey {
                    time: 101.0,
                    parameter: 101.0
                },
                TimeKey {
                    time: 102.0,
                    parameter: 102.5
                },
                TimeKey {
                    time: 103.0,
                    parameter: 103.0
                }
            ]
        );
        assert_eq!(foot.rotation.keys.len(), 2);
        // A curve the entry leaves out is the identity.
        assert_eq!(joints["Hips"].translation.keys.len(), 1);
        assert!(joints["Hips"].rotation.keys.is_empty());
    }

    #[test]
    fn a_sidecar_without_time_curves_names_none() {
        for text in [
            "{}",
            r#"{"version": 1, "joints": {"a": {"bone": "child"}}}"#,
            r#"{"time": {"a": {}}}"#,
            r#"{"time": {"clips": {"/A": {"a": {}}}}}"#,
        ] {
            let saved = from_sidecar(text).expect("parses");
            assert!(saved.legacy.is_empty() && saved.clips.is_empty(), "{text}");
        }
    }

    #[test]
    fn a_sidecar_refuses_what_is_not_a_time_curve() {
        for text in [
            "not json",
            r#"{"version": 2, "time": {}}"#,
            // Two control points at one time, and two the wrong way round.
            r#"{"time": {"a": {"translation": [[1, 1], [1, 2]]}}}"#,
            r#"{"time": {"a": {"rotation": [[2, 1], [1, 2]]}}}"#,
            // A control point is a pair, and a curve is a list of them.
            r#"{"time": {"a": {"translation": [[1, 1, 1]]}}}"#,
            r#"{"time": {"a": {"translation": "none"}}}"#,
        ] {
            assert!(from_sidecar(text).is_err(), "accepted {text}");
        }
    }

    #[test]
    fn a_sidecar_reads_each_clips_time_curves_separately() {
        let saved = from_sidecar(
            r#"{
                "version": 1,
                "time": { "clips": {
                    "/Walk": { "Foot": { "translation": [[1, 1], [2, 3]] } },
                    "/Run": { "Foot": { "translation": [[1, 4], [2, 2]] } }
                } }
            }"#,
        )
        .expect("the sidecar parses");
        assert!(saved.legacy.is_empty());
        assert_eq!(saved.clips.len(), 2);
        assert_eq!(
            saved.clips["/Walk"]["Foot"].translation.keys[1].parameter,
            3.0
        );
        assert_eq!(
            saved.clips["/Run"]["Foot"].translation.keys[0].parameter,
            4.0
        );
    }

    #[test]
    fn writing_updates_one_clip_and_migrates_a_legacy_table_once() {
        let mut sidecar: Value = serde_json::from_str(
            r#"{"version": 1, "time": {
                "Old": { "translation": [[0, 0], [1, 2]] },
                "Kept": { "rotation": [[0, 0], [1, 1]] }
            }}"#,
        )
        .expect("a sidecar");
        let mut joints = BTreeMap::new();
        joints.insert(
            "New".to_owned(),
            TimeCurves {
                translation: curve(&[(0.0, 0.5)]),
                rotation: TimeCurve::default(),
            },
        );
        write_into(&mut sidecar, "/Other", &joints, Some("/Walk"));
        assert_eq!(
            sidecar["time"]["clips"]["/Walk"]["Old"]["translation"],
            json!([[0, 0], [1, 2]])
        );
        assert_eq!(
            sidecar["time"]["clips"]["/Other"]["New"]["translation"],
            json!([[0.0, 0.5]])
        );
        let before = sidecar.clone();
        write_into(&mut sidecar, "/Other", &joints, Some("/Walk"));
        assert_eq!(sidecar, before, "the legacy table is not wrapped twice");
    }

    #[test]
    fn writing_leaves_the_rest_of_the_sidecar_alone() {
        let mut sidecar: Value = serde_json::from_str(
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "joints": { "Hips/Torso": { "bone": "parent" } },
                "time": { "clips": {
                    "/A": {
                        "A": { "translation": [[0, 0], [1, 1]], "rotation": [[0, 0], [1, 1]] },
                        "B": { "translation": [[0, 0], [1, 2]] }
                    },
                    "/Other": {
                        "A": { "translation": [[0, 0], [1, 3]] }
                    }
                } }
            }"#,
        )
        .expect("a sidecar");
        let mut joints = BTreeMap::new();
        // A's translation is the identity: its entry goes. Its rotation moved.
        joints.insert(
            "A".to_owned(),
            TimeCurves {
                translation: TimeCurve::seeded(&[0.0, 1.0]),
                rotation: curve(&[(0.0, 0.0), (1.0, 1.5)]),
            },
        );
        // C is new, and has no rotation curve.
        joints.insert(
            "C".to_owned(),
            TimeCurves {
                translation: curve(&[(0.0, 0.5)]),
                rotation: TimeCurve::default(),
            },
        );
        write_into(&mut sidecar, "/A", &joints, None);

        // The axis rules are not this module's, and are as they were.
        assert_eq!(sidecar["version"], 1);
        assert_eq!(sidecar["default"]["bone"], "child");
        assert_eq!(sidecar["joints"]["Hips/Torso"]["bone"], "parent");
        assert!(
            sidecar["time"]["clips"]["/A"]["A"]
                .get("translation")
                .is_none()
        );
        assert_eq!(
            sidecar["time"]["clips"]["/A"]["A"]["rotation"],
            json!([[0.0, 0.0], [1.0, 1.5]])
        );
        assert_eq!(
            sidecar["time"]["clips"]["/A"]["B"]["translation"],
            json!([[0, 0], [1, 2]]),
            "B was not this session's, and is as the file wrote it"
        );
        assert_eq!(
            sidecar["time"]["clips"]["/A"]["C"]["translation"],
            json!([[0.0, 0.5]])
        );
        assert!(
            sidecar["time"]["clips"]["/A"]["C"]
                .get("rotation")
                .is_none()
        );
        assert_eq!(
            sidecar["time"]["clips"]["/Other"]["A"]["translation"],
            json!([[0, 0], [1, 3]]),
            "another clip is untouched"
        );

        // Every curve this session touched is the identity again: its entry
        // goes. B's stays, and so does everything that is not a time curve.
        let mut joints = BTreeMap::new();
        joints.insert("A".to_owned(), TimeCurves::default());
        joints.insert("C".to_owned(), TimeCurves::default());
        write_into(&mut sidecar, "/A", &joints, None);
        assert_eq!(
            sidecar["time"]["clips"]
                .as_object()
                .map(|clips| clips.len()),
            Some(2),
            "the untouched clip stays"
        );
        assert_eq!(
            sidecar["time"]["clips"]["/Other"]["A"]["translation"],
            json!([[0, 0], [1, 3]])
        );
        assert_eq!(sidecar["joints"]["Hips/Torso"]["bone"], "parent");
        let before = sidecar.clone();
        write_into(&mut sidecar, "/A", &BTreeMap::new(), None);
        assert_eq!(sidecar, before);
    }
}
