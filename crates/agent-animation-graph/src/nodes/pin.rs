//! Hold a joint where something else says it is.

use glam::Mat3;

use crate::anchor::{Anchor, controller_basis};
use crate::animation::Pose;
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::solve::{orient, parent_world, place, usd};

/// Which way a pinned joint faces.
#[derive(Clone, Debug, PartialEq)]
pub enum Orientation {
    /// The basis a controller a previous node handed on stands for.
    Controller(String),
    /// A joint's own world orientation at this time, in the animation the node
    /// reads: the way that bone's animation turns, so a pinned joint follows
    /// whatever curve the layers before wrote on it.
    Joint(usize),
    /// The joint's own world orientation at the first time the graph samples.
    Reference,
    /// A world linear map, the same at every time: the joint's world transform
    /// is to have exactly this orientation, whatever its parents do. A foot
    /// planted flat is pinned this way. On a chain that mirrors a side this is
    /// a reflection rather than a rotation, which is what the chain can carry.
    World(Mat3),
}

/// Hold a joint's world position, its world orientation, or both, whatever the
/// layers below do to its parents: a foot stays planted while the leg above it
/// is solved, toes stay flat while the foot lifts its heel.
///
/// The position comes from an [`Anchor`], the orientation from an
/// [`Orientation`]; either may be left out, and a component that is left out
/// is not keyed. A pinned position places the joint rather than stretching it:
/// its bone keeps the length the animation gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub joint: usize,
    pub position: Option<Anchor>,
    pub orientation: Option<Orientation>,
    pub emit: Option<String>,
}

impl Node for Pin {
    fn kind(&self) -> &'static str {
        "pin"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let rig = input.rig;
        if input.times.is_empty() {
            return Ok(Output::default());
        }
        // What the reference orientation is is settled once, before any layer
        // of this node's own keys exists: the clip's first sampled pose, which
        // is the first of `times` whenever the whole clock is composed.
        let first = input.first;
        let source = match &self.orientation {
            None => None,
            Some(Orientation::Controller(name)) => Some(Source::Controller(name.as_str())),
            Some(Orientation::Joint(joint)) => Some(Source::Joint(*joint)),
            Some(Orientation::Reference) => Some(Source::Basis(Mat3::from_mat4(
                input.animation.pose(rig, first).world[self.joint],
            ))),
            Some(Orientation::World(basis)) => Some(Source::Basis(*basis)),
        };
        let mut output = Output::default();
        for &time in input.times {
            let pose = input.animation.pose(rig, time);
            let parent = parent_world(rig, &pose, self.joint);
            let mut local = pose.local[self.joint];
            if let Some(anchor) = &self.position {
                let position = anchor.resolve(&input, &pose, time)?;
                local.translation = place(rig, self.joint, parent, position)?;
                output.delta.place(self.joint, time, local.translation);
            }
            if let Some(source) = &source {
                let basis = match source {
                    Source::Controller(name) => controller_basis(&input, name, time)?,
                    Source::Joint(joint) => Mat3::from_mat4(pose.world[*joint]),
                    Source::Basis(basis) => *basis,
                };
                local.rotation = usd(orient(rig, self.joint, local, parent, basis)?);
                output.delta.key_rotation(self.joint, time, local.rotation);
            }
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

/// Where a pinned joint's orientation comes from, settled for the whole pass.
enum Source<'a> {
    Controller(&'a str),
    Joint(usize),
    Basis(Mat3),
}

/// The world basis an orientation names at `time`, read for `joint` — the
/// joint whose facing it decides (`Reference` is that joint's own world basis
/// at the clip's first sampled time). A target bone's own orientation is
/// `Orientation::Joint`.
pub(crate) fn orientation_basis(
    orientation: &Orientation,
    joint: usize,
    input: &Input<'_>,
    pose: &Pose,
    time: f64,
) -> Result<Mat3, GraphError> {
    match orientation {
        Orientation::Controller(name) => controller_basis(input, name, time),
        Orientation::Joint(source) => pose
            .world
            .get(*source)
            .map(|world| Mat3::from_mat4(*world))
            .ok_or_else(|| GraphError::UnknownJoint(format!("#{source}"))),
        Orientation::Reference => Ok(Mat3::from_mat4(
            input.animation.pose(input.rig, input.first).world[joint],
        )),
        Orientation::World(basis) => Ok(*basis),
    }
}
