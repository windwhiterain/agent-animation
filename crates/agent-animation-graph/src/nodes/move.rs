//! Put a joint somewhere in the world.

use agent_usd::JointPose;
use glam::Vec3;

use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{parent_world, place};
use crate::track::Track;

/// Move a joint to a world position — `to`, or where it already is — plus the
/// offset `by` has at each time. What hangs below the joint follows.
///
/// The joint is placed, not stretched: its own bone keeps the length the
/// animation gave it, so a limb solved after this node reaches for the joint
/// rather than growing a longer bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub joint: usize,
    pub to: Option<Vec3>,
    pub by: Option<Track<[f32; 3]>>,
    pub emit: Option<String>,
}

impl Node for Move {
    fn kind(&self) -> &'static str {
        "move"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        let mut output = Output::default();
        for &time in input.times {
            let pose = input.animation.pose(rig, time);
            let parent = parent_world(rig, &pose, self.joint);
            let mut position = self
                .to
                .unwrap_or_else(|| pose.world[self.joint].w_axis.truncate());
            if let Some(by) = &self.by {
                position += Vec3::from_array(by.at(time));
            }
            let translation = place(rig, self.joint, parent, position)?;
            output.delta.place(self.joint, time, translation);
            let local = JointPose {
                translation,
                ..pose.local[self.joint]
            };
            emit(
                &mut output,
                &self.emit,
                rig,
                self.joint,
                time,
                local,
                parent,
            );
        }
        Ok(output)
    }
}
