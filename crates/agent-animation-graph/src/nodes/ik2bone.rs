//! Two-bone IK: put the end of a limb where a target says it is.

use agent_usd::JointPose;
use glam::Quat;

use crate::anchor::{Anchor, Pole};
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{parent_world, same_offset, swing, turn, two_bone, usd, vec3};
use crate::track::Track;

/// Solve a limb — `root`, `middle`, `end` — so that its end sits at `target`
/// and its middle joint is pushed toward `pole`. A target the limb cannot
/// reach leaves it straight, pointing at it.
///
/// The limb keeps the bones the animation gave it: the middle and end joints
/// go back to the offsets they have with every placement left out, so a node
/// before this one that placed the end of the limb says where the limb is to
/// reach, not how long its bones are.
///
/// Two bones, two rotations: the root's and the middle's, each the smallest
/// arc that swings its bone onto the direction the limb goes, which keeps the
/// twist its parent gives it so a knee stays a hinge. The end joint is a point
/// the solve aims at and not a joint it turns — what a hand there faces is
/// whatever the animation already had on it, and a [`Pin`](crate::nodes::Pin)
/// after this node is what authors that orientation. `twist` is the one roll
/// the solve offers, because it is a direction the target does not see: the
/// middle joint about the bone that leads to the end.
#[derive(Clone, Debug, PartialEq)]
pub struct Ik2Bone {
    pub root: usize,
    pub middle: usize,
    pub end: usize,
    pub target: Anchor,
    pub pole: Pole,
    /// How far the middle joint is rolled about the bone from the middle
    /// joint to the end, in radians, right-handed about that direction.
    /// Nothing the target asked for moves: the end rides round the bone.
    pub twist: Option<Track<f32>>,
    pub emit: Option<String>,
}

impl Node for Ik2Bone {
    fn kind(&self) -> &'static str {
        "ik_2bone"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        let mut output = Output::default();
        for &time in input.times {
            let pose = input.animation.pose(rig, time);
            let root_parent = parent_world(rig, &pose, self.root);
            let root_local = pose.local[self.root];
            // The bones the animation gave the limb, whatever a layer before
            // this one asked the joints' offsets to be.
            let middle_bone = input.unplaced.local(rig, self.middle, time);
            let end_bone = input.unplaced.local(rig, self.end, time);
            let upper = vec3(middle_bone.translation);
            let lower = vec3(end_bone.translation);
            let middle_local = JointPose {
                translation: middle_bone.translation,
                ..pose.local[self.middle]
            };
            let end_local = JointPose {
                translation: end_bone.translation,
                ..pose.local[self.end]
            };
            let root_position = pose.world[self.root].w_axis.truncate();
            let middle_position = pose.world[self.middle].w_axis.truncate();
            let end_position = pose.world[self.end].w_axis.truncate();

            let target = self.target.resolve(&input, &pose, time)?;
            // Where the limb bends now, and where it is asked to bend.
            let to_end = (end_position - root_position).normalize_or_zero();
            let hanging = middle_position - root_position;
            let hanging = (hanging - to_end * hanging.dot(to_end)).normalize_or_zero();
            let pole = match &self.pole {
                Pole::Direction(direction) => direction.normalize_or_zero(),
                Pole::Toward(anchor) => {
                    (anchor.resolve(&input, &pose, time)? - root_position).normalize_or_zero()
                }
            };
            let limb = two_bone(
                root_position,
                target,
                upper.length(),
                lower.length(),
                pole,
                hanging,
            )?;

            // The root swings its bone onto the upper bone, and the middle
            // joint — under the root as it now is — swings its own onto the
            // lower one. Each swing keeps the twist its parent gives it, so a
            // knee stays a hinge.
            let root_rotation = swing(
                rig,
                self.root,
                root_local,
                root_parent,
                upper,
                limb.upper,
                1.0,
            )?;
            let root_world = root_parent
                * JointPose {
                    rotation: usd(root_rotation),
                    ..root_local
                }
                .matrix();
            let middle_rotation = swing(
                rig,
                self.middle,
                middle_local,
                root_world,
                lower,
                limb.lower,
                1.0,
            )?;
            // The roll about the bone, when asked for: a turn of the middle
            // joint about the direction it now points, which carries the end
            // joint round the bone without moving it off the target.
            let middle_rotation = match &self.twist {
                Some(twist) => {
                    let angle = twist.at(time);
                    if angle == 0.0 {
                        middle_rotation
                    } else {
                        let turned = JointPose {
                            rotation: usd(middle_rotation),
                            ..middle_local
                        };
                        turn(
                            rig,
                            self.middle,
                            turned,
                            root_world,
                            Quat::from_axis_angle(limb.lower, angle),
                        )?
                    }
                }
                None => middle_rotation,
            };
            let middle_world = root_world
                * JointPose {
                    rotation: usd(middle_rotation),
                    ..middle_local
                }
                .matrix();

            output
                .delta
                .key_rotation(self.root, time, usd(root_rotation));
            output
                .delta
                .key_rotation(self.middle, time, usd(middle_rotation));
            for (joint, bone, now) in [
                (self.middle, middle_bone, pose.local[self.middle]),
                (self.end, end_bone, pose.local[self.end]),
            ] {
                if !same_offset(bone.translation, now.translation) {
                    output.delta.key_translation(joint, time, bone.translation);
                }
            }
            emit(
                &mut output,
                &self.emit,
                rig,
                self.end,
                time,
                end_local,
                middle_world,
            );
        }
        Ok(output)
    }
}
