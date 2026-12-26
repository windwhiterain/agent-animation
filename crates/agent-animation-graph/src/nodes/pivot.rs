//! Turn a joint about a point that is not its own origin.

use glam::{Mat4, Quat, Vec3};

use crate::anchor::Anchor;
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{parent_world, unplace};
use crate::track::Track;

/// Turn a joint's whole world transform about `about` — a heel about the ball
/// of the foot, a hand about the point it holds — by the angle the track has at
/// each time. The joint's rotation is keyed and the joint is placed where
/// turning about a point elsewhere leaves it; its bone keeps the length the
/// animation gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pivot {
    pub joint: usize,
    pub about: Anchor,
    pub axis: Vec3,
    pub angle: Track<f32>,
    pub emit: Option<String>,
}

impl Node for Pivot {
    fn kind(&self) -> &'static str {
        "pivot"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        let mut output = Output::default();
        for &time in input.times {
            let pose = input.animation.pose(rig, time);
            let local = pose.local[self.joint];
            let parent = parent_world(rig, &pose, self.joint);
            let pivot = self.about.resolve(&input, &pose, time)?;
            let axis = self.axis.normalize_or_zero();
            let world = if axis == Vec3::ZERO {
                pose.world[self.joint]
            } else {
                Mat4::from_translation(pivot)
                    * Mat4::from_quat(Quat::from_axis_angle(axis, self.angle.at(time)))
                    * Mat4::from_translation(-pivot)
                    * pose.world[self.joint]
            };
            let turned = unplace(rig, self.joint, local, parent, world)?;
            output.delta.place(self.joint, time, turned.translation);
            output.delta.key_rotation(self.joint, time, turned.rotation);
            emit(
                &mut output,
                &self.emit,
                rig,
                self.joint,
                time,
                turned,
                parent,
            );
        }
        Ok(output)
    }
}
