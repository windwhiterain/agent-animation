//! Write blend shape channel weights.

use crate::node::{GraphError, Input, Node, Output};
use crate::track::Track;

/// Key a blend shape channel's weight over time: the channel sits at `base` —
/// the weight it rests at — and each name that drives it adds `scale` times
/// its track there. Only the channels named are keyed; every other channel
/// keeps what the clip's rest sample carries.
///
/// A name is a channel of the rig's clip, or an alias of the asset's face
/// table — one name that drives one channel or several, each with its own
/// base and scale. Two names that share a channel add their weights on it, so
/// a blink and a squint on the same lid both count. The node asks for nothing
/// and solves nothing — a weight is a curve, not a target — so it leaves no
/// residual.
#[derive(Clone, Debug, PartialEq)]
pub struct Blendshape {
    /// Each channel the node keys: its index in the rig's channel list, the
    /// base it sits at when its tracks are 0, and the scales and tracks of
    /// the names that drive it.
    pub channels: Vec<(usize, f32, Vec<(f32, Track<f32>)>)>,
}

impl Node for Blendshape {
    fn kind(&self) -> &'static str {
        "blendshape"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let mut output = Output::default();
        for (channel, base, contributions) in &self.channels {
            for &time in input.times {
                let mut value = *base;
                for (scale, track) in contributions {
                    value += scale * track.at(time);
                }
                output.delta.key_channel(*channel, time, value);
            }
        }
        Ok(output)
    }
}
