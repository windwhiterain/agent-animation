//! Swing a joint's stick toward a direction in the world.

use agent_usd::JointPose;
use glam::Vec3;

use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{parent_world, stick, swing, usd};
use crate::track::Track;

/// Swing a joint's stick — the bone the axis rules say it drives — toward the
/// direction the track has at each time, as far as the weight asks. The twist
/// the parent gives it is kept: an arm hangs by its own weight without rolling.
#[derive(Clone, Debug, PartialEq)]
pub struct Aim {
    pub joint: usize,
    pub direction: Track<[f32; 3]>,
    pub weight: Track<f32>,
    pub emit: Option<String>,
}

impl Node for Aim {
    fn kind(&self) -> &'static str {
        "aim"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        let mut output = Output::default();
        for &time in input.times {
            let weight = self.weight.at(time);
            if weight <= 0.0 {
                continue;
            }
            let pose = input.animation.pose(rig, time);
            let local = pose.local[self.joint];
            let parent = parent_world(rig, &pose, self.joint);
            let axis = stick(rig, self.joint, local, parent);
            let direction = Vec3::from_array(self.direction.at(time));
            let rotation = usd(swing(rig, self.joint, local, parent, axis, direction, weight)?);
            output.delta.key_rotation(self.joint, time, rotation);
            let aimed = JointPose { rotation, ..local };
            emit(&mut output, &self.emit, rig, self.joint, time, aimed, parent);
        }
        Ok(output)
    }
}
