//! The nodes a graph is built from.

mod aim;
mod blendshape;
mod freeze;
mod ik2bone;
mod ikgeneral;
mod pin;
mod pivot;
mod r#move;
mod turn;

pub use aim::Aim;
pub use blendshape::Blendshape;
pub use freeze::Freeze;
pub use ik2bone::Ik2Bone;
pub use ikgeneral::{
    DEFAULT_SOFT_LIMIT_WEIGHT, IkComponent, IkConstraint, IkGeneral, IkLimit, IkLimits, IkParameter,
    IkTarget,
};
pub use pin::{Orientation, Pin};
pub use pivot::Pivot;
pub use r#move::Move;
pub use turn::Turn;

use agent_usd::JointPose;
use glam::Mat4;

use crate::node::Output;
use crate::rig::Rig;

/// Hand on the joint's own controllers, under `name`, as the node leaves it at
/// `time`.
pub(crate) fn emit(
    output: &mut Output,
    name: &Option<String>,
    rig: &Rig,
    joint: usize,
    time: f64,
    local: JointPose,
    parent_world: Mat4,
) {
    if let Some(name) = name {
        output
            .controllers
            .insert(name.clone(), time, rig.controllers(joint, local, parent_world));
    }
}
