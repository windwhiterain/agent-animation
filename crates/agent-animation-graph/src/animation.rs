//! The clip a graph reads and writes: every joint's three components and
//! every blend shape channel is its own curve, each with its own time density
//! and its own `time -> parameter -> value` mapping.

use agent_animation::TimeCurve;
use agent_usd::{CharacterScene, Components, JointPose, JointTrack, Keys, spline};
use glam::Mat4;

use crate::delta::Delta;
use crate::rig::Rig;

/// How far a key's time may sit from the time asked for and still be that key.
pub(crate) const TIME_EPSILON: f64 = 1.0e-9;

/// Which component curve of a joint an operation addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveComponent {
    Translation,
    Rotation,
    Scale,
}

/// Where a component curve's keys came from. Authored curves are sparse,
/// non-uniform and carry an editable time remap; curves written by an
/// operation are sampled on the operation's time grid and read through an
/// identity time remap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CurveOrigin {
    #[default]
    Authored,
    Sampled,
}

/// How many component curves of an animation are authored (sparse,
/// non-uniform) and how many were sampled by an operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveSummary {
    pub authored: usize,
    pub sampled: usize,
}

/// One evaluated moment of an animation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    /// The joint-local poses this moment was built from.
    pub local: Vec<JointPose>,
    /// World-space joint transforms: the local chain lifted by the skeleton's
    /// own world transform, applied once.
    pub world: Vec<Mat4>,
}

/// The per-curve `time -> parameter` remaps and origin of one joint's curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct JointTimeCurves {
    pub translation: TimeCurve,
    pub rotation: TimeCurve,
    pub scale: TimeCurve,
}

/// Whether one joint's component curves are authored or sampled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct JointOrigins {
    pub translation: CurveOrigin,
    pub rotation: CurveOrigin,
    pub scale: CurveOrigin,
}

/// Curve-level metadata parallel to `Animation::tracks` and
/// `Animation::channels`, kept beside the value keys so a merged or sliced
/// flow carries its time remaps and curve origins along.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AnimationMeta {
    pub time_curves: Vec<JointTimeCurves>,
    pub origins: Vec<JointOrigins>,
    pub channel_time_curves: Vec<TimeCurve>,
    pub channel_origins: Vec<CurveOrigin>,
}

/// A clip in a rig's own joint order: `tracks[j]` belongs to the rig's joint
/// `j`, and `channels[c]` to its blend shape channel `c`, in the clip's own
/// channel order. A joint with no keys stays at its rest pose; a channel with
/// no keys keeps the weight the clip's rest sample carries.
///
/// Each component has its own curve (`Keys` are in parameter space) and its
/// own time curve (`time -> parameter`), so translation, rotation and scale
/// can have different key times and different time remaps. Authored curves
/// stay sparse and non-uniform; an operation layer materialises only the
/// components it writes as dense curves on its sample grid, leaving the other
/// components' curves and time axes untouched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Animation {
    tracks: Vec<JointTrack>,
    channels: Vec<Keys<f32>>,
    range: Option<(f64, f64)>,
    pub(crate) meta: AnimationMeta,
}

impl Animation {
    /// The keys the scene's clip holds for `skeleton`, in the skeleton's joint
    /// order. A joint the clip does not animate has no keys; a skeleton without
    /// a clip is all rest. Imported curves start authored, with an identity
    /// time curve.
    pub fn of(scene: &CharacterScene, skeleton: usize) -> Self {
        let Some(definition) = scene.skeletons.get(skeleton) else {
            return Self::default();
        };
        let map = scene.clip_maps.get(skeleton).and_then(|map| map.as_ref());
        let clip = map.and_then(|map| scene.clips.get(map.clip));
        let tracks: Vec<JointTrack> = definition
            .joints
            .iter()
            .enumerate()
            .map(|(joint, _)| {
                map.and_then(|map| map.joints.get(joint).copied().flatten())
                    .and_then(|slot| clip.and_then(|clip| clip.tracks.get(slot)).cloned())
                    .unwrap_or_default()
            })
            .collect();
        let channels = clip
            .map(|clip| clip.channel_weights.clone())
            .unwrap_or_default();
        let meta = AnimationMeta {
            time_curves: vec![JointTimeCurves::default(); tracks.len()],
            origins: vec![JointOrigins::default(); tracks.len()],
            channel_time_curves: vec![TimeCurve::identity(); channels.len()],
            channel_origins: vec![CurveOrigin::default(); channels.len()],
        };
        Self {
            tracks,
            channels,
            range: clip.and_then(|clip| clip.playback_range()),
            meta,
        }
    }

    /// An animation from tracks, channels and a playback range, without
    /// re-reading a scene: how `merge` and `part_animation` keep curve
    /// metadata and the exact union range of their inputs.
    pub(crate) fn from_parts(
        tracks: Vec<JointTrack>,
        channels: Vec<Keys<f32>>,
        range: Option<(f64, f64)>,
        mut meta: AnimationMeta,
    ) -> Self {
        meta.time_curves
            .resize(tracks.len(), JointTimeCurves::default());
        meta.origins.resize(tracks.len(), JointOrigins::default());
        meta.channel_time_curves
            .resize(channels.len(), TimeCurve::identity());
        meta.channel_origins
            .resize(channels.len(), CurveOrigin::default());
        Self {
            tracks,
            channels,
            range,
            meta,
        }
    }

    /// The keys, one track per joint of the rig the animation was built for.
    /// For an authored curve these are parameter-space keys; for a sampled
    /// curve they are its uniform time samples (whose time curve is identity).
    pub fn tracks(&self) -> &[JointTrack] {
        &self.tracks
    }

    /// The blend shape weights, one track per channel of the rig's clip.
    pub fn channel_tracks(&self) -> &[Keys<f32>] {
        &self.channels
    }

    /// The time curve (`time -> parameter`) of one joint component's curve.
    pub fn time_curve(&self, joint: usize, component: CurveComponent) -> Option<&TimeCurve> {
        let curves = self.meta.time_curves.get(joint)?;
        Some(match component {
            CurveComponent::Translation => &curves.translation,
            CurveComponent::Rotation => &curves.rotation,
            CurveComponent::Scale => &curves.scale,
        })
    }

    /// Set the time curve of an authored component curve. A sampled curve
    /// whose time curve is replaced becomes authored again.
    pub fn set_time_curve(&mut self, joint: usize, component: CurveComponent, curve: TimeCurve) {
        self.ensure_meta();
        if let Some(curves) = self.meta.time_curves.get_mut(joint) {
            match component {
                CurveComponent::Translation => {
                    curves.translation = curve;
                    self.meta.origins[joint].translation = CurveOrigin::Authored;
                }
                CurveComponent::Rotation => {
                    curves.rotation = curve;
                    self.meta.origins[joint].rotation = CurveOrigin::Authored;
                }
                CurveComponent::Scale => {
                    curves.scale = curve;
                    self.meta.origins[joint].scale = CurveOrigin::Authored;
                }
            }
        }
    }

    /// The time curve of a blend shape channel's weight curve.
    pub fn channel_time_curve(&self, channel: usize) -> Option<&TimeCurve> {
        self.meta.channel_time_curves.get(channel)
    }

    /// Set the time curve of an authored blend shape channel's curve.
    pub fn set_channel_time_curve(&mut self, channel: usize, curve: TimeCurve) {
        self.ensure_meta();
        if let Some(slot) = self.meta.channel_time_curves.get_mut(channel) {
            *slot = curve;
            self.meta.channel_origins[channel] = CurveOrigin::Authored;
        }
    }

    /// Whether a joint component's curve was authored (sparse, non-uniform)
    /// or produced by an operation (sampled on its time grid).
    pub fn origin(&self, joint: usize, component: CurveComponent) -> Option<CurveOrigin> {
        let origins = self.meta.origins.get(joint)?;
        Some(match component {
            CurveComponent::Translation => origins.translation,
            CurveComponent::Rotation => origins.rotation,
            CurveComponent::Scale => origins.scale,
        })
    }

    /// Whether a blend shape channel's curve was authored or sampled.
    pub fn channel_origin(&self, channel: usize) -> Option<CurveOrigin> {
        self.meta.channel_origins.get(channel).copied()
    }

    /// Count authored and operation-sampled curves across all joints and
    /// blend shape channels. `sparse` is per curve: a layer can sample one
    /// joint's translation while its rotation and its neighbour's curves
    /// stay authored.
    pub fn curve_summary(&self) -> CurveSummary {
        let mut summary = CurveSummary::default();
        for (joint, _) in self.tracks.iter().enumerate() {
            for component in [
                CurveComponent::Translation,
                CurveComponent::Rotation,
                CurveComponent::Scale,
            ] {
                match self.origin(joint, component) {
                    Some(CurveOrigin::Sampled) => summary.sampled += 1,
                    _ => summary.authored += 1,
                }
            }
        }
        for channel in 0..self.channels.len() {
            match self.channel_origin(channel) {
                Some(CurveOrigin::Sampled) => summary.sampled += 1,
                _ => summary.authored += 1,
            }
        }
        summary
    }

    /// One channel's weight at `time`, read through its `time -> parameter`
    /// curve into its value curve.
    pub fn channel(&self, channel: usize, time: f64) -> f32 {
        self.channels
            .get(channel)
            .and_then(|keys| {
                let parameter = self
                    .meta
                    .channel_time_curves
                    .get(channel)
                    .map_or(time, |curve| curve.at(time));
                spline::weight(keys, parameter)
            })
            .unwrap_or(0.0)
    }

    /// The stretch that plays: what the clip said, widened by every key a
    /// delta put outside it.
    pub fn range(&self) -> Option<(f64, f64)> {
        self.range
    }

    /// What the clip spans now: a node whose output is a whole clip of its own
    /// — `mix` — says how long the clip it cut together runs.
    pub(crate) fn set_range(&mut self, range: Option<(f64, f64)>) {
        self.range = range;
    }

    /// Every time any component of any joint is keyed at, ascending and
    /// without repeats.
    pub fn key_times(&self) -> Vec<f64> {
        self.key_times_in(None)
    }

    /// The key times inside `span`, or all of them where there is none: a
    /// joint component's key and a channel weight's key are both keys.
    pub fn key_times_in(&self, span: Option<(f64, f64)>) -> Vec<f64> {
        let mut times = Vec::new();
        let inside = |time: &f64| match span {
            Some((start, end)) => *time >= start - TIME_EPSILON && *time <= end + TIME_EPSILON,
            None => true,
        };
        for track in &self.tracks {
            for keys in [
                &track.translations.times,
                &track.rotations.times,
                &track.scales.times,
            ] {
                times.extend(keys.iter().copied().filter(inside));
            }
        }
        for keys in &self.channels {
            times.extend(keys.times.iter().copied().filter(inside));
        }
        times.sort_by(f64::total_cmp);
        times.dedup_by(|left, right| (*left - *right).abs() <= TIME_EPSILON);
        times
    }

    /// The joints with a key at `time` in any of their three components.
    pub fn keyed_joints(&self, time: f64) -> Vec<usize> {
        (0..self.tracks.len())
            .filter(|joint| self.keyed_components(*joint, time).is_any())
            .collect()
    }

    /// Which of a joint's three components have a key at `time`.
    pub fn keyed_components(&self, joint: usize, time: f64) -> Components {
        let Some(track) = self.tracks.get(joint) else {
            return Components::default();
        };
        Components {
            translation: has_key(&track.translations.times, time),
            rotation: has_key(&track.rotations.times, time),
            scale: has_key(&track.scales.times, time),
        }
    }

    /// One joint's local pose at `time`: each component's value curve read at
    /// the parameter its own time curve names for `time` (`t -> u -> value`).
    /// Falls back to the rest pose where a component has no value.
    pub fn local(&self, rig: &Rig, joint: usize, time: f64) -> JointPose {
        self.tracks
            .get(joint)
            .and_then(|track| {
                let default = JointTimeCurves::default();
                let curves = self.meta.time_curves.get(joint).unwrap_or(&default);
                spline::pose_at(
                    track,
                    curves.translation.at(time),
                    curves.rotation.at(time),
                    curves.scale.at(time),
                )
            })
            .unwrap_or_else(|| rig.rest(joint))
    }

    /// Every joint's local pose at `time` and the world transforms they compose
    /// to. Reads no USD: the keys are all there is.
    pub fn pose(&self, rig: &Rig, time: f64) -> Pose {
        let definition = rig.skeleton();
        let count = definition.joints.len();
        let local = (0..count)
            .map(|joint| self.local(rig, joint, time))
            .collect::<Vec<_>>();
        // Parents precede their children, so one forward pass composes the
        // chain; the skeleton's own world transform multiplies in once, here.
        let mut chain = vec![Mat4::IDENTITY; count];
        for joint in 0..count {
            let matrix = local[joint].matrix();
            chain[joint] = match usize::try_from(definition.parents[joint]) {
                Ok(parent) if parent < joint => chain[parent] * matrix,
                _ => matrix,
            };
        }
        let world = chain
            .iter()
            .map(|matrix| definition.to_world * *matrix)
            .collect();
        Pose { local, world }
    }

    /// The frame a renderer uploads for `time`: the same skinning evaluation a
    /// `Character` evaluates its clip into, lifted from this animation — every
    /// joint's world transform and `world * inverse(bind)`, and the blend shape
    /// weights in the rig's channel order. No USD is read or written: the
    /// animation is the clip.
    pub fn evaluation(&self, rig: &Rig, time: f64) -> agent_animation::Evaluation {
        let pose = self.pose(rig, time);
        let frame = agent_usd::skin_pose(rig.skeleton(), &pose.local);
        let weights = (0..self.channel_tracks().len())
            .map(|channel| self.channel(channel, time))
            .collect::<Vec<f32>>();
        agent_animation::Evaluation {
            skeletons: vec![frame],
            weights: vec![weights],
            time,
            diagnostics: Vec::new(),
        }
    }

    /// Author sparse keys directly into parameter-space curves: what manual
    /// authoring does. Existing keys at the same parameter time are replaced,
    /// new ones inserted, and each component keeps its time curve.
    pub fn apply(&mut self, delta: &Delta) {
        self.write(delta, true);
    }

    /// Manual key authoring that leaves placements out.
    pub fn apply_edits(&mut self, delta: &Delta) {
        self.write(delta, false);
    }

    /// Stack an operation node's output onto the animation in value space.
    ///
    /// Only the joint components and channels the delta writes are touched.
    /// Each of them is sampled on the operation's uniform grid (`step`) — never
    /// on a union with the base curve's sparse key times — with delta values
    /// where the delta keys a grid point and the previous curve's sampled value
    /// elsewhere, then stored as a dense `Sampled` curve with an identity time
    /// remap. Untouched curves keep their authored sparse non-uniform keys and
    /// time curves.
    pub(crate) fn apply_operation(
        &mut self,
        delta: &Delta,
        times: &[f64],
        step: Option<f64>,
        placements: bool,
    ) {
        self.ensure_meta();

        let mut t_updates = Vec::new();
        let mut r_updates = Vec::new();
        let mut s_updates = Vec::new();
        for (joint, jd) in delta.joints() {
            if joint >= self.tracks.len() {
                continue;
            }
            let mut t_delta = jd.translation().clone();
            if placements {
                for (time, value) in jd.placement().times.iter().zip(&jd.placement().values) {
                    t_delta.insert(*time, *value);
                }
            }
            if !t_delta.times.is_empty() {
                let grid = operation_grid(
                    &self.tracks[joint].translations.times,
                    self.range,
                    times,
                    &t_delta.times,
                    step,
                );
                let values = grid
                    .iter()
                    .map(|&g| {
                        key_at(&t_delta, g)
                            .or_else(|| self.translation_at(joint, g))
                            .unwrap_or([0.0; 3])
                    })
                    .collect();
                t_updates.push((
                    joint,
                    Keys {
                        times: grid,
                        values,
                    },
                ));
            }
            if !jd.rotation().times.is_empty() {
                let grid = operation_grid(
                    &self.tracks[joint].rotations.times,
                    self.range,
                    times,
                    &jd.rotation().times,
                    step,
                );
                let values = grid
                    .iter()
                    .map(|&g| {
                        key_at(jd.rotation(), g)
                            .or_else(|| self.rotation_at(joint, g))
                            .unwrap_or([1.0, 0.0, 0.0, 0.0])
                    })
                    .collect();
                r_updates.push((
                    joint,
                    Keys {
                        times: grid,
                        values,
                    },
                ));
            }
            if !jd.scale().times.is_empty() {
                let grid = operation_grid(
                    &self.tracks[joint].scales.times,
                    self.range,
                    times,
                    &jd.scale().times,
                    step,
                );
                let values = grid
                    .iter()
                    .map(|&g| {
                        key_at(jd.scale(), g)
                            .or_else(|| self.scale_at(joint, g))
                            .unwrap_or([1.0; 3])
                    })
                    .collect();
                s_updates.push((
                    joint,
                    Keys {
                        times: grid,
                        values,
                    },
                ));
            }
        }

        let mut channel_updates = Vec::new();
        for (channel, delta_keys) in delta.channels() {
            if channel >= self.channels.len() {
                continue;
            }
            let grid = operation_grid(
                &self.channels[channel].times,
                self.range,
                times,
                &delta_keys.times,
                step,
            );
            let values = grid
                .iter()
                .map(|&g| {
                    key_at(delta_keys, g)
                        .or_else(|| self.channel_at(channel, g))
                        .unwrap_or(0.0)
                })
                .collect();
            channel_updates.push((
                channel,
                Keys {
                    times: grid,
                    values,
                },
            ));
        }

        for (joint, keys) in t_updates {
            self.tracks[joint].translations = keys;
            self.meta.time_curves[joint].translation = TimeCurve::identity();
            self.meta.origins[joint].translation = CurveOrigin::Sampled;
        }
        for (joint, keys) in r_updates {
            self.tracks[joint].rotations = keys;
            self.meta.time_curves[joint].rotation = TimeCurve::identity();
            self.meta.origins[joint].rotation = CurveOrigin::Sampled;
        }
        for (joint, keys) in s_updates {
            self.tracks[joint].scales = keys;
            self.meta.time_curves[joint].scale = TimeCurve::identity();
            self.meta.origins[joint].scale = CurveOrigin::Sampled;
        }
        for (channel, keys) in channel_updates {
            self.channels[channel] = keys;
            self.meta.channel_time_curves[channel] = TimeCurve::identity();
            self.meta.channel_origins[channel] = CurveOrigin::Sampled;
        }

        if placements && let Some((first, last)) = delta.span() {
            self.range = Some(match self.range {
                Some((start, end)) => (start.min(first), end.max(last)),
                None => (first, last),
            });
        }
    }

    fn ensure_meta(&mut self) {
        self.meta
            .time_curves
            .resize(self.tracks.len(), JointTimeCurves::default());
        self.meta
            .origins
            .resize(self.tracks.len(), JointOrigins::default());
        self.meta
            .channel_time_curves
            .resize(self.channels.len(), TimeCurve::identity());
        self.meta
            .channel_origins
            .resize(self.channels.len(), CurveOrigin::default());
    }

    fn translation_at(&self, joint: usize, time: f64) -> Option<[f64; 3]> {
        let track = self.tracks.get(joint)?;
        let parameter = self
            .meta
            .time_curves
            .get(joint)
            .map_or(time, |curves| curves.translation.at(time));
        spline::translation(&track.translations, parameter)
    }

    fn rotation_at(&self, joint: usize, time: f64) -> Option<[f64; 4]> {
        let track = self.tracks.get(joint)?;
        let parameter = self
            .meta
            .time_curves
            .get(joint)
            .map_or(time, |curves| curves.rotation.at(time));
        spline::rotation(&track.rotations, parameter)
    }

    fn scale_at(&self, joint: usize, time: f64) -> Option<[f64; 3]> {
        let track = self.tracks.get(joint)?;
        let parameter = self
            .meta
            .time_curves
            .get(joint)
            .map_or(time, |curves| curves.scale.at(time));
        spline::scale(&track.scales, parameter)
    }

    fn channel_at(&self, channel: usize, time: f64) -> Option<f32> {
        let keys = self.channels.get(channel)?;
        let parameter = self
            .meta
            .channel_time_curves
            .get(channel)
            .map_or(time, |curve| curve.at(time));
        spline::weight(keys, parameter)
    }

    fn write(&mut self, delta: &Delta, placements: bool) {
        self.ensure_meta();
        for (channel, keys) in delta.channels() {
            let Some(track) = self.channels.get_mut(channel) else {
                continue;
            };
            for (time, value) in keys.times.iter().zip(&keys.values) {
                track.insert(*time, *value);
            }
            self.meta.channel_origins[channel] = CurveOrigin::Authored;
        }
        for (joint, keys) in delta.joints() {
            let Some(track) = self.tracks.get_mut(joint) else {
                continue;
            };
            if placements {
                for (time, value) in keys.placement().times.iter().zip(&keys.placement().values) {
                    track.translations.insert(*time, *value);
                }
                if !keys.placement().times.is_empty() {
                    self.meta.origins[joint].translation = CurveOrigin::Authored;
                }
            }
            for (time, value) in keys
                .translation()
                .times
                .iter()
                .zip(&keys.translation().values)
            {
                track.translations.insert(*time, *value);
            }
            for (time, value) in keys.rotation().times.iter().zip(&keys.rotation().values) {
                track.rotations.insert(*time, *value);
            }
            for (time, value) in keys.scale().times.iter().zip(&keys.scale().values) {
                track.scales.insert(*time, *value);
            }
            if !keys.translation().times.is_empty() {
                self.meta.origins[joint].translation = CurveOrigin::Authored;
            }
            if !keys.rotation().times.is_empty() {
                self.meta.origins[joint].rotation = CurveOrigin::Authored;
            }
            if !keys.scale().times.is_empty() {
                self.meta.origins[joint].scale = CurveOrigin::Authored;
            }
        }
        if !placements {
            return;
        }
        if let Some((first, last)) = delta.span() {
            self.range = Some(match self.range {
                Some((start, end)) => (start.min(first), end.max(last)),
                None => (first, last),
            });
        }
    }
}

/// The value a delta's `Keys` holds at exactly `time` (within key tolerance),
/// without interpolating between delta keys: non-keyed grid points come from
/// the previous curve instead.
fn key_at<V: Copy>(keys: &Keys<V>, time: f64) -> Option<V> {
    let upper = keys.times.partition_point(|sample| *sample < time);
    for index in [upper.checked_sub(1), Some(upper)].into_iter().flatten() {
        if let Some(sample) = keys.times.get(index)
            && (sample - time).abs() <= TIME_EPSILON
        {
            return keys.values.get(index).copied();
        }
    }
    None
}

/// The uniform grid an operation's component curve is materialised on.
///
/// With `step`, the grid spacing is `dt`, aligned to the operation's first
/// sample time and wide enough to cover both the operation span and the
/// component's playback/previous domain — so a windowed run keeps the rest of
/// the curve sampled rather than holding its endpoints. The base curve's
/// individual key times are deliberately *not* added to the grid. Without a
/// step, the operation's own sample times are used as given.
fn operation_grid(
    existing_times: &[f64],
    range: Option<(f64, f64)>,
    times: &[f64],
    delta_times: &[f64],
    step: Option<f64>,
) -> Vec<f64> {
    let op_first = times
        .first()
        .copied()
        .or_else(|| delta_times.first().copied());
    let op_last = times
        .last()
        .copied()
        .or_else(|| delta_times.last().copied());
    let Some(op_first) = op_first else {
        return existing_times.to_vec();
    };
    let op_last = op_last.unwrap_or(op_first);
    let first = delta_times
        .first()
        .copied()
        .unwrap_or(op_first)
        .min(op_first);
    let last = delta_times.last().copied().unwrap_or(op_last).max(op_last);

    if let Some(step) = step.filter(|step| step.is_finite() && *step > 0.0) {
        let previous = range.or_else(|| {
            let first = existing_times.first().copied()?;
            let last = existing_times.last().copied()?;
            Some((first, last))
        });
        let start = previous.map_or(first, |(a, _)| a.min(first));
        let end = previous.map_or(last, |(_, b)| b.max(last));
        let anchor = times.first().copied().unwrap_or(op_first);
        let k_min = ((start - anchor) / step).floor() as i64;
        let k_max = ((end - anchor + TIME_EPSILON) / step).floor() as i64;
        return (k_min..=k_max).map(|k| anchor + k as f64 * step).collect();
    }

    let mut grid: Vec<f64> = times.iter().chain(delta_times.iter()).copied().collect();
    grid.sort_by(f64::total_cmp);
    grid.dedup_by(|left, right| (*left - *right).abs() <= TIME_EPSILON);
    grid
}

fn has_key(times: &[f64], time: f64) -> bool {
    let index = times.partition_point(|sample| *sample < time - TIME_EPSILON);
    times
        .get(index)
        .is_some_and(|sample| (*sample - time).abs() <= TIME_EPSILON)
}

#[cfg(test)]
mod tests {
    use agent_animation::{MainAxes, TimeKey};
    use agent_usd::{ClipDef, ClipJointMap, SkeletonDef};

    use super::*;

    fn scene() -> CharacterScene {
        let definition = SkeletonDef {
            path: "/Skel".to_owned(),
            joints: vec!["J".to_owned()],
            parents: vec![-1],
            bind: vec![Mat4::IDENTITY],
            rest_local: vec![Mat4::IDENTITY],
            to_world: Mat4::IDENTITY,
            clip: Some("/Anim".to_owned()),
        };
        let track = JointTrack {
            translations: Keys {
                times: vec![0.0, 3.0, 10.0],
                values: vec![[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            },
            rotations: Keys {
                times: vec![0.0, 10.0],
                values: vec![[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
            },
            scales: Keys::constant([1.0, 1.0, 1.0]),
        };
        let clip = ClipDef {
            path: "/Anim".to_owned(),
            joints: vec!["J".to_owned()],
            tracks: vec![track],
            channels: vec!["w".to_owned()],
            channel_weights: vec![Keys {
                times: vec![0.0, 2.5, 10.0],
                values: vec![0.0, 0.25, 1.0],
            }],
            stage_range: Some((0.0, 10.0)),
        };
        CharacterScene {
            skeletons: vec![definition],
            clips: vec![clip],
            meshes: Vec::new(),
            diagnostics: Vec::new(),
            clip_maps: vec![Some(ClipJointMap {
                clip: 0,
                joints: vec![Some(0)],
            })],
            authored_layers: Default::default(),
        }
    }

    #[test]
    fn an_authored_curve_maps_time_to_parameter_then_value() {
        let scene = scene();
        let rig = Rig::new(scene.skeletons[0].clone(), MainAxes::default());
        let mut animation = Animation::of(&scene, 0);

        // One control point holds parameter 3 for every clip time.
        animation.set_time_curve(
            0,
            CurveComponent::Translation,
            TimeCurve {
                keys: vec![TimeKey {
                    time: 0.0,
                    parameter: 3.0,
                }],
            },
        );
        assert_eq!(
            animation.origin(0, CurveComponent::Translation),
            Some(CurveOrigin::Authored)
        );
        for &t in &[0.0, 2.5, 7.5, 10.0] {
            let translation = animation.local(&rig, 0, t).translation;
            assert!(
                (translation[0] - 9.0).abs() < 1.0e-9,
                "at {t}: {translation:?}"
            );
        }

        animation.set_channel_time_curve(
            0,
            TimeCurve {
                keys: vec![TimeKey {
                    time: 0.0,
                    parameter: 2.5,
                }],
            },
        );
        for &t in &[0.0, 4.0, 9.0] {
            assert!((animation.channel(0, t) - 0.25).abs() < 1.0e-6);
        }
    }

    #[test]
    fn an_operation_samples_uniformly_and_leaves_untouched_curves_authored() {
        let scene = scene();
        let mut animation = Animation::of(&scene, 0);
        let times: Vec<f64> = (0..=5).map(|k| k as f64 * 2.0).collect();

        // Touch only channel 0.
        let mut channel_delta = Delta::new();
        for &t in &times {
            channel_delta.key_channel(0, t, 0.5);
        }
        animation.apply_operation(&channel_delta, &times, Some(2.0), true);

        assert_eq!(animation.channel_origin(0), Some(CurveOrigin::Sampled));
        assert_eq!(
            animation.channel_tracks()[0].times,
            vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]
        );
        assert_eq!(
            animation.origin(0, CurveComponent::Translation),
            Some(CurveOrigin::Authored)
        );
        assert_eq!(
            animation.tracks()[0].translations.times,
            vec![0.0, 3.0, 10.0]
        );

        // Now touch T only at 0 and 10 on a step-2 grid: intermediate grid
        // points sample the old curve in value space, and old key 3 is not
        // merged into the sampled curve's timeline.
        let before: Vec<[f64; 3]> = times
            .iter()
            .map(|&t| spline::translation(&animation.tracks()[0].translations, t).unwrap())
            .collect();
        let mut t_delta = Delta::new();
        t_delta.key_translation(0, 0.0, [50.0, 0.0, 0.0]);
        t_delta.key_translation(0, 10.0, [50.0, 0.0, 0.0]);
        animation.apply_operation(&t_delta, &times, Some(2.0), true);

        assert_eq!(
            animation.origin(0, CurveComponent::Translation),
            Some(CurveOrigin::Sampled)
        );
        let t_keys = &animation.tracks()[0].translations;
        assert_eq!(t_keys.times, times);
        assert!(
            animation
                .time_curve(0, CurveComponent::Translation)
                .unwrap()
                .is_identity()
        );
        for (index, &value) in [
            50.0,
            before[1][0],
            before[2][0],
            before[3][0],
            before[4][0],
            50.0,
        ]
        .iter()
        .enumerate()
        {
            assert!((t_keys.values[index][0] - value).abs() < 1.0e-9);
        }
        // Rotation was not written by this delta and keeps its sparse keys.
        assert_eq!(animation.tracks()[0].rotations.times, vec![0.0, 10.0]);
        assert_eq!(
            animation.origin(0, CurveComponent::Rotation),
            Some(CurveOrigin::Authored)
        );
    }
}
