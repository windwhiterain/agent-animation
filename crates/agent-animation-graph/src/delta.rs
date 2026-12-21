//! What a node changes: the keys it writes, and nothing else.

use std::collections::BTreeMap;

use agent_usd::{JointPose, Keys};

/// The keys one node writes, by joint. A joint it does not name, and a
/// component it does not key, are left as the animation had them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    joints: BTreeMap<usize, JointDelta>,
}

/// One joint's keys in a delta. A component with no keys is not written.
///
/// A translation is keyed either as an edit — the joint's bone is this long
/// now — or as a placement: a node asks the joint to be somewhere, and the
/// layers after it read the joint there. A placement is written to the
/// animation like any other key; what it does not do is change the joint's
/// bone, so a node that needs the bone the animation brought still finds it in
/// [`Input::unplaced`](crate::node::Input::unplaced).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JointDelta {
    translation: Keys<[f64; 3]>,
    placement: Keys<[f64; 3]>,
    rotation: Keys<[f64; 4]>,
    scale: Keys<[f64; 3]>,
}

impl Delta {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.joints.values().all(JointDelta::is_empty)
    }

    /// Every joint the delta names, with the keys it writes there.
    pub fn joints(&self) -> impl Iterator<Item = (usize, &JointDelta)> {
        self.joints.iter().map(|(joint, keys)| (*joint, keys))
    }

    /// Key a joint's translation: the joint's bone is this long, in its
    /// parent's frame, from now on.
    pub fn key_translation(&mut self, joint: usize, time: f64, value: [f64; 3]) {
        self.joints.entry(joint).or_default().translation.insert(time, value);
    }

    /// Key where a node asks a joint to be. The layers after this one read the
    /// joint there; the joint's own bone is left to the animation.
    pub fn place(&mut self, joint: usize, time: f64, value: [f64; 3]) {
        self.joints.entry(joint).or_default().placement.insert(time, value);
    }

    pub fn key_rotation(&mut self, joint: usize, time: f64, value: [f64; 4]) {
        self.joints.entry(joint).or_default().rotation.insert(time, value);
    }

    pub fn key_scale(&mut self, joint: usize, time: f64, value: [f64; 3]) {
        self.joints.entry(joint).or_default().scale.insert(time, value);
    }

    /// Key all three components of a joint's local pose at `time`.
    pub fn key_pose(&mut self, joint: usize, time: f64, pose: JointPose) {
        self.key_translation(joint, time, pose.translation);
        self.key_rotation(joint, time, pose.rotation);
        self.key_scale(joint, time, pose.scale);
    }

    /// How many keys the delta holds, over every joint and component.
    pub fn key_count(&self) -> usize {
        self.joints.values().map(JointDelta::key_count).sum()
    }

    /// The first and last time the delta keys anything.
    pub fn span(&self) -> Option<(f64, f64)> {
        let mut span: Option<(f64, f64)> = None;
        for keys in self.joints.values() {
            for times in [
                &keys.translation.times,
                &keys.placement.times,
                &keys.rotation.times,
                &keys.scale.times,
            ] {
                for time in times {
                    span = Some(match span {
                        Some((first, last)) => (first.min(*time), last.max(*time)),
                        None => (*time, *time),
                    });
                }
            }
        }
        span
    }
}

impl JointDelta {
    pub fn translation(&self) -> &Keys<[f64; 3]> {
        &self.translation
    }

    pub fn placement(&self) -> &Keys<[f64; 3]> {
        &self.placement
    }

    pub fn rotation(&self) -> &Keys<[f64; 4]> {
        &self.rotation
    }

    pub fn scale(&self) -> &Keys<[f64; 3]> {
        &self.scale
    }

    pub fn is_empty(&self) -> bool {
        self.key_count() == 0
    }

    pub fn key_count(&self) -> usize {
        self.translation.times.len()
            + self.placement.times.len()
            + self.rotation.times.len()
            + self.scale.times.len()
    }
}
