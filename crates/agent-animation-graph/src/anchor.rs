//! Where a node's target, pivot or pin is, which way it points, and what it
//! turns about.

use glam::{Mat3, Vec3};

use crate::animation::Pose;
use crate::controllers::{world_basis, world_position};
use crate::node::{GraphError, Input};
use crate::track::Track;

/// A place in the world a node anchors on.
#[derive(Clone, Debug, PartialEq)]
pub enum Anchor {
    /// A fixed world position.
    Point(Vec3),
    /// A world position over time.
    Path(Track<[f32; 3]>),
    /// Where a joint of the animation the node reads is, at this time.
    Joint(usize),
    /// A point in a joint's own frame, carried by that joint's world transform
    /// at this time: the place a foot keeps in the pelvis frame while the body
    /// turns.
    Frame { joint: usize, offset: Vec3 },
    /// Where a controller a previous node handed on is.
    Controller(String),
}

impl Anchor {
    pub(crate) fn resolve(
        &self,
        input: &Input<'_>,
        pose: &Pose,
        time: f64,
    ) -> Result<Vec3, GraphError> {
        match self {
            Self::Point(point) => Ok(*point),
            Self::Path(path) => Ok(Vec3::from_array(path.at(time))),
            Self::Joint(joint) => pose
                .world
                .get(*joint)
                .map(|world| world.w_axis.truncate())
                .ok_or_else(|| GraphError::UnknownJoint(format!("#{joint}"))),
            Self::Frame { joint, offset } => pose
                .world
                .get(*joint)
                .map(|world| (world * offset.extend(1.0)).truncate())
                .ok_or_else(|| GraphError::UnknownJoint(format!("#{joint}"))),
            Self::Controller(name) => {
                let controllers = input
                    .controllers
                    .at(name, time)
                    .ok_or_else(|| GraphError::MissingController(name.clone()))?;
                world_position(controllers).ok_or_else(|| GraphError::NotAPosition(name.clone()))
            }
        }
    }
}

/// Which way the middle joint of a two-bone limb is pushed.
#[derive(Clone, Debug, PartialEq)]
pub enum Pole {
    /// A world direction.
    Direction(Vec3),
    /// Toward a place in the world, from the limb's root.
    Toward(Anchor),
}

/// The axis a node turns about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    /// A world direction, the same at every pose.
    World(Vec3),
    /// A direction in the joint's own frame, which turns with it.
    Local(Vec3),
}

/// The world basis a controller a previous node handed on stands for.
pub(crate) fn controller_basis(
    input: &Input<'_>,
    name: &str,
    time: f64,
) -> Result<Mat3, GraphError> {
    let controllers = input
        .controllers
        .at(name, time)
        .ok_or_else(|| GraphError::MissingController(name.to_owned()))?;
    world_basis(controllers).ok_or_else(|| GraphError::NotAnOrientation(name.to_owned()))
}
