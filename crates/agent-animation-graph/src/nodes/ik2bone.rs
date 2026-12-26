//! Two-bone IK: put the end of a limb where a target says it is.

use agent_usd::JointPose;
use glam::{Mat3, Quat, Vec3};

use crate::anchor::{Anchor, Pole};
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::nodes::pin::orientation_basis;
use crate::solve::{parent_world, same_offset, swing, turn, two_bone, usd, vec3};
use crate::nodes::Orientation;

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
/// after this node is what authors that orientation.
///
/// The one roll the two bone directions leave the middle joint free is
/// [`Ik2Bone::orientation`]: the joint's world basis turns about the bone that
/// leads to the end until it faces that orientation as closely as it can. An
/// orientation of a target bone (`{ "joint": "Target" }`) is how an author
/// says which way the limb faces there, and it carries the end joint with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ik2Bone {
    pub root: usize,
    pub middle: usize,
    pub end: usize,
    pub target: Anchor,
    pub pole: Pole,
    /// Which way the middle joint faces, as far as the solved bones leave its
    /// roll free: the basis the middle joint's world transform is turned as
    /// close to as the two bone directions allow. A target bone's own world
    /// orientation is `Orientation::Joint`.
    pub orientation: Option<Orientation>,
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
            // The roll the two directions leave the middle joint free: turn
            // it about the bone that leads to the end, as far as the
            // orientation asks, so the limb faces it without moving the end
            // off its mark.
            let middle_rotation = match &self.orientation {
                None => middle_rotation,
                Some(orientation) => {
                    let turned = JointPose {
                        rotation: usd(middle_rotation),
                        ..middle_local
                    };
                    let current = Mat3::from_mat4(root_world * turned.matrix());
                    let wanted = orientation_basis(orientation, self.middle, &input, &pose, time)?;
                    let angle = best_roll(current, wanted, limb.lower);
                    if angle.abs() <= 1.0e-7 {
                        middle_rotation
                    } else {
                        turn(
                            rig,
                            self.middle,
                            turned,
                            root_world,
                            Quat::from_axis_angle(limb.lower, angle),
                        )?
                    }
                }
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

/// The roll about `axis` that turns `current` closest to `wanted`: the turn
/// that maximises the sum, over the three columns, of the turned column's dot
/// with the wanted one. A turn about `axis` leaves each column's component
/// along the axis alone, so only the spin in the plane across it is in play
/// and the best angle is one `atan2`.
fn best_roll(current: Mat3, wanted: Mat3, axis: Vec3) -> f32 {
    let axis = axis.normalize_or_zero();
    if axis.length_squared() < 0.5 {
        return 0.0;
    }
    let (mut spin, mut along) = (0.0_f32, 0.0_f32);
    for (column, goal) in current
        .to_cols_array_2d()
        .iter()
        .zip(wanted.to_cols_array_2d().iter())
    {
        let column = Vec3::from_array(*column);
        let goal = Vec3::from_array(*goal);
        along += column.dot(goal) - axis.dot(column) * axis.dot(goal);
        spin += axis.cross(column).dot(goal);
    }
    spin.atan2(along)
}

#[cfg(test)]
mod tests {
    use super::best_roll;
    use glam::{Mat3, Quat, Vec3};

    #[test]
    fn best_roll_turns_a_basis_onto_the_one_it_matches() {
        let current = Mat3::IDENTITY;
        let axis = Vec3::Z;
        let angle = 0.7_f32;
        let wanted = Mat3::from_quat(Quat::from_axis_angle(axis, angle)) * current;
        assert!((best_roll(current, wanted, axis) - angle).abs() < 1.0e-5);
    }

    #[test]
    fn best_roll_is_nothing_when_no_turn_about_the_axis_would_help() {
        // A wanted basis tilted about X: no turn about Z brings the two any
        // closer, so the roll stays where it is.
        let current = Mat3::IDENTITY;
        let wanted = Mat3::from_quat(Quat::from_axis_angle(Vec3::X, 0.7));
        assert!(best_roll(current, wanted, Vec3::Z).abs() < 1.0e-5);
    }
}
