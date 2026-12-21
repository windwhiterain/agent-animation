//! Hold the animation at the pose of one time.

use crate::node::{GraphError, Input, Node, Output};

/// Key every joint, at every time the graph samples, with the pose the
/// animation has at `at`. What a motion is built on when it starts from a
/// stand or a rest rather than from the clip's own movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Freeze {
    pub at: f64,
}

impl Node for Freeze {
    fn kind(&self) -> &'static str {
        "freeze"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let frozen = input.animation.pose(input.rig, self.at);
        let mut output = Output::default();
        for &time in input.times {
            for (joint, pose) in frozen.local.iter().enumerate() {
                output.delta.key_pose(joint, time, *pose);
            }
        }
        Ok(output)
    }
}
