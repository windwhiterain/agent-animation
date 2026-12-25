//! The clip a graph reads and writes: every joint's three components, each
//! keyed on its own times.

use agent_usd::{CharacterScene, Components, JointPose, JointTrack, Keys, spline};
use glam::Mat4;

use crate::delta::Delta;
use crate::rig::Rig;

/// How far a key's time may sit from the time asked for and still be that key.
pub(crate) const TIME_EPSILON: f64 = 1.0e-9;

/// One evaluated moment of an animation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    /// The joint-local poses this moment was built from.
    pub local: Vec<JointPose>,
    /// World-space joint transforms: the local chain lifted by the skeleton's
    /// own world transform, applied once.
    pub world: Vec<Mat4>,
}

/// A clip in a rig's own joint order: `tracks[j]` belongs to the rig's joint
/// `j`, and `channels[c]` to its blend shape channel `c`, in the clip's own
/// channel order. A joint with no keys stays at its rest pose; a channel with
/// no keys keeps the weight the clip's rest sample carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Animation {
    tracks: Vec<JointTrack>,
    channels: Vec<Keys<f32>>,
    range: Option<(f64, f64)>,
}

impl Animation {
    /// The keys the scene's clip holds for `skeleton`, in the skeleton's joint
    /// order. A joint the clip does not animate has no keys; a skeleton without
    /// a clip is all rest.
    pub fn of(scene: &CharacterScene, skeleton: usize) -> Self {
        let Some(definition) = scene.skeletons.get(skeleton) else {
            return Self::default();
        };
        let map = scene.clip_maps.get(skeleton).and_then(|map| map.as_ref());
        let clip = map.and_then(|map| scene.clips.get(map.clip));
        let tracks = definition
            .joints
            .iter()
            .enumerate()
            .map(|(joint, _)| {
                map.and_then(|map| map.joints.get(joint).copied().flatten())
                    .and_then(|slot| clip.and_then(|clip| clip.tracks.get(slot)).cloned())
                    .unwrap_or_default()
            })
            .collect();
        let channels = clip.map(|clip| clip.channel_weights.clone()).unwrap_or_default();
        Self {
            tracks,
            channels,
            range: clip.and_then(|clip| clip.playback_range()),
        }
    }

    /// An animation from tracks, channels and a playback range, without
    /// re-reading a scene: how `merge` keeps the exact union range of its
    /// inputs.
    pub(crate) fn from_parts(
        tracks: Vec<JointTrack>,
        channels: Vec<Keys<f32>>,
        range: Option<(f64, f64)>,
    ) -> Self {
        Self {
            tracks,
            channels,
            range,
        }
    }

    /// The keys, one track per joint of the rig the animation was built for.
    pub fn tracks(&self) -> &[JointTrack] {
        &self.tracks
    }

    /// The blend shape weights, one track per channel of the rig's clip.
    pub fn channel_tracks(&self) -> &[Keys<f32>] {
        &self.channels
    }

    /// One channel's weight at `time`: what the clip keys it at, or the
    /// expression its sample carries where the clip does not key it.
    pub fn channel(&self, channel: usize, time: f64) -> f32 {
        self.channels
            .get(channel)
            .and_then(|keys| spline::weight(keys, time))
            .unwrap_or(0.0)
    }

    /// The stretch that plays: what the clip said, widened by every key a
    /// delta put outside it.
    pub fn range(&self) -> Option<(f64, f64)> {
        self.range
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

    /// One joint's local pose at `time`: the curve through its keys where it
    /// has any, its rest pose where it has none.
    pub fn local(&self, rig: &Rig, joint: usize, time: f64) -> JointPose {
        self.tracks
            .get(joint)
            .and_then(|track| spline::pose(track, time))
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

    /// Apply a delta: every key it holds replaces the key at that time, or
    /// becomes one. The stretch that plays widens to hold the keys outside it.
    pub fn apply(&mut self, delta: &Delta) {
        self.write(delta, true);
    }

    /// Apply the edits of a delta and leave its placements out: the animation
    /// as the layers would have left it had no node asked a joint to be
    /// somewhere.
    pub fn apply_edits(&mut self, delta: &Delta) {
        self.write(delta, false);
    }

    fn write(&mut self, delta: &Delta, placements: bool) {
        for (channel, keys) in delta.channels() {
            let Some(track) = self.channels.get_mut(channel) else {
                continue;
            };
            for (time, value) in keys.times.iter().zip(&keys.values) {
                track.insert(*time, *value);
            }
        }
        for (joint, keys) in delta.joints() {
            let Some(track) = self.tracks.get_mut(joint) else {
                continue;
            };
            if placements {
                for (time, value) in keys.placement().times.iter().zip(&keys.placement().values)
                {
                    track.translations.insert(*time, *value);
                }
            }
            for (time, value) in keys.translation().times.iter().zip(&keys.translation().values)
            {
                track.translations.insert(*time, *value);
            }
            for (time, value) in keys.rotation().times.iter().zip(&keys.rotation().values) {
                track.rotations.insert(*time, *value);
            }
            for (time, value) in keys.scale().times.iter().zip(&keys.scale().values) {
                track.scales.insert(*time, *value);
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

/// Whether `times` — ascending — holds a key at `time`.
fn has_key(times: &[f64], time: f64) -> bool {
    let index = times.partition_point(|sample| *sample < time - TIME_EPSILON);
    times
        .get(index)
        .is_some_and(|sample| (*sample - time).abs() <= TIME_EPSILON)
}
