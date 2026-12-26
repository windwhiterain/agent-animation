//! Turn a joint about an axis.

use agent_usd::JointPose;
use glam::{Quat, Vec3};

use crate::anchor::Axis;
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{parent_world, quat, turn, usd};
use crate::track::Track;

/// Turn a joint by the angle the track has at each time, about an axis in the
/// world or in the joint's own frame. Only the joint's rotation is keyed.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub joint: usize,
    pub axis: Axis,
    pub angle: Track<f32>,
    pub emit: Option<String>,
}

impl Node for Turn {
    fn kind(&self) -> &'static str {
        "turn"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        let mut output = Output::default();
        for &time in input.times {
            let pose = input.animation.pose(rig, time);
            let local = pose.local[self.joint];
            let parent = parent_world(rig, &pose, self.joint);
            let angle = self.angle.at(time);
            let rotation = match self.axis {
                Axis::Local(axis) => {
                    let axis = axis.normalize_or_zero();
                    if axis == Vec3::ZERO {
                        local.rotation
                    } else {
                        usd(Quat::from_axis_angle(axis, angle) * quat(local.rotation))
                    }
                }
                Axis::World(axis) => {
                    let axis = axis.normalize_or_zero();
                    if axis == Vec3::ZERO {
                        local.rotation
                    } else {
                        usd(turn(
                            rig,
                            self.joint,
                            local,
                            parent,
                            Quat::from_axis_angle(axis, angle),
                        )?)
                    }
                }
            };
            output.delta.key_rotation(self.joint, time, rotation);
            let turned = JointPose { rotation, ..local };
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
