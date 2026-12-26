//! The transforms a node needs: where a joint's parent is, how to swing, turn,
//! place and un-place a joint, and the two-bone solve.
//!
//! Everything here is exact for a rig that mirrors a side or scales a chain
//! uniformly, because the joints are moved through the matrices their chain
//! really composes to and never through a rotation read back out of one. A
//! chain that is not uniformly scaled cannot turn a joint in the world at all —
//! a pure local rotation cannot produce a world rotation through a shear — and
//! the operations that need one say so instead of writing a key that is not a
//! rotation.

use agent_editor::DataEnum;
use agent_editor::isometry::rotation_from_to;
use agent_usd::JointPose;
use glam::{Mat3, Mat4, Quat, Vec3};

use crate::animation::Pose;
use crate::node::GraphError;
use crate::rig::Rig;

/// USD's `(w, x, y, z)` quaternion as a glam one.
pub fn quat(rotation: [f64; 4]) -> Quat {
    Quat::from_xyzw(
        rotation[1] as f32,
        rotation[2] as f32,
        rotation[3] as f32,
        rotation[0] as f32,
    )
    .normalize()
}

/// The vector of a rotation: the axis it turns about, scaled by the angle it
/// turns by. The turn a joint is in from its rest pose is measured in this.
pub fn rotation_vector(rotation: Quat) -> Vec3 {
    let vector = rotation.xyz();
    let length = vector.length();
    if length <= 1.0e-8 {
        return Vec3::ZERO;
    }
    let angle = 2.0 * length.atan2(rotation.w.abs());
    let signed = if rotation.w < 0.0 { -1.0 } else { 1.0 };
    vector * (signed * angle / length)
}

/// A rotation split into the twist about an axis and the swing off it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwingTwist {
    /// The angle the swing turns by, in radians: how far the rotation is from
    /// the axis.
    pub swing: f32,
    /// The angle the twist turns about the axis, in radians, signed.
    pub twist: f32,
}

/// The swing and the twist of a rotation about an axis: the twist is the turn
/// about the axis, the swing the turn off it.
///
/// The split is the one the editor's SO3 gizmo draws — the same rotation, the
/// same axis, the same two numbers. A rotation that is nothing but a twist has
/// no swing, and one that is nothing but a swing has no twist.
pub fn swing_twist(rotation: Quat, axis: Vec3) -> SwingTwist {
    let rotation = rotation.normalize();
    let axis = axis.normalize_or_zero();
    if axis == Vec3::ZERO {
        return SwingTwist {
            swing: 0.0,
            twist: 0.0,
        };
    }
    let twist = wrap_angle(2.0 * rotation.xyz().dot(axis).atan2(rotation.w));
    let twist = Quat::from_axis_angle(axis, twist);
    let swing = (rotation * twist.conjugate()).normalize();
    SwingTwist {
        swing: 2.0 * swing.xyz().length().clamp(0.0, 1.0).asin(),
        twist: 2.0 * twist.xyz().dot(axis).atan2(twist.w),
    }
}

/// An angle in `(-π, π]`.
fn wrap_angle(angle: f32) -> f32 {
    let turn = std::f32::consts::PI * 2.0;
    let mut wrapped = angle % turn;
    if wrapped > std::f32::consts::PI {
        wrapped -= turn;
    }
    if wrapped <= -std::f32::consts::PI {
        wrapped += turn;
    }
    wrapped
}

/// A glam quaternion in USD's `(w, x, y, z)` order.
pub(crate) fn usd(rotation: Quat) -> [f64; 4] {
    let [x, y, z, w] = rotation.to_array();
    [w as f64, x as f64, y as f64, z as f64]
}

pub(crate) fn vec3(translation: [f64; 3]) -> Vec3 {
    Vec3::from_array(translation.map(|value| value as f32))
}

/// The world transform of a joint's parent — the skeleton's own, for a root.
pub(crate) fn parent_world(rig: &Rig, pose: &Pose, joint: usize) -> Mat4 {
    match usize::try_from(rig.skeleton().parents[joint]) {
        Ok(parent) if parent < joint => pose.world[parent],
        _ => rig.skeleton().to_world,
    }
}

/// The parent's linear map and its inverse.
fn linear(rig: &Rig, joint: usize, parent_world: Mat4) -> Result<(Mat3, Mat3), GraphError> {
    let linear = Mat3::from_mat4(parent_world);
    let inverse = linear.inverse();
    if !inverse.is_finite() {
        return Err(GraphError::Singular(rig.name(joint).to_owned()));
    }
    Ok((linear, inverse))
}

/// The local rotation that swings `bone` — a vector in the joint's own frame,
/// after its scale — onto `direction` in the world, as far as `weight` asks.
///
/// The swing is taken in the parent's frame, where it is always a rotation:
/// the joint's world linear is `parent · R · scale`, so `R` has to carry the
/// parent's inverse of the wanted direction. No matrix is decomposed, so a
/// mirrored or scaled chain is no special case.
pub(crate) fn swing(
    rig: &Rig,
    joint: usize,
    local: JointPose,
    parent_world: Mat4,
    bone: Vec3,
    direction: Vec3,
    weight: f32,
) -> Result<Quat, GraphError> {
    let (_, inverse) = linear(rig, joint, parent_world)?;
    let rotation = quat(local.rotation);
    let now = Mat3::from_quat(rotation) * (Mat3::from_diagonal(vec3(local.scale)) * bone);
    let wanted = inverse * direction;
    if now.length_squared() < 1.0e-12 || wanted.length_squared() < 1.0e-12 {
        return Ok(rotation);
    }
    let arc = rotation_from_to(now, wanted);
    Ok((Quat::IDENTITY.slerp(arc, weight.clamp(0.0, 1.0)) * rotation).normalize())
}

/// The local rotation that turns the joint's world orientation by `delta`.
pub(crate) fn turn(
    rig: &Rig,
    joint: usize,
    local: JointPose,
    parent_world: Mat4,
    delta: Quat,
) -> Result<Quat, GraphError> {
    let (linear, inverse) = linear(rig, joint, parent_world)?;
    let scale = Mat3::from_diagonal(vec3(local.scale));
    let rotation = quat(local.rotation);
    let turned = (Quat::from_mat3(&(inverse * Mat3::from_quat(delta) * linear)).normalize()
        * rotation)
        .normalize();
    let wanted = Mat3::from_quat(delta) * linear * Mat3::from_quat(rotation) * scale;
    let got = linear * Mat3::from_quat(turned) * scale;
    if !close(got, wanted) {
        return Err(GraphError::NotUniform(rig.name(joint).to_owned()));
    }
    Ok(turned)
}

/// The local rotation that gives the joint the world basis `basis`.
pub(crate) fn orient(
    rig: &Rig,
    joint: usize,
    local: JointPose,
    parent_world: Mat4,
    basis: Mat3,
) -> Result<Quat, GraphError> {
    let (linear, inverse) = linear(rig, joint, parent_world)?;
    let scale = Mat3::from_diagonal(vec3(local.scale));
    let rotation = Quat::from_mat3(&(inverse * basis * scale.inverse())).normalize();
    if !close(linear * Mat3::from_quat(rotation) * scale, basis) {
        return Err(GraphError::NotUniform(rig.name(joint).to_owned()));
    }
    Ok(rotation)
}

/// The local translation that puts the joint at `position` in the world.
pub(crate) fn place(
    rig: &Rig,
    joint: usize,
    parent_world: Mat4,
    position: Vec3,
) -> Result<[f64; 3], GraphError> {
    let local = parent_world.inverse() * position.extend(1.0);
    if !local.is_finite() {
        return Err(GraphError::Singular(rig.name(joint).to_owned()));
    }
    Ok(local.truncate().to_array().map(f64::from))
}

/// The local pose of a joint whose world transform is `world`. The joint's own
/// scale is kept: only the translation and the rotation are read back.
pub(crate) fn unplace(
    rig: &Rig,
    joint: usize,
    local: JointPose,
    parent_world: Mat4,
    world: Mat4,
) -> Result<JointPose, GraphError> {
    let matrix = parent_world.inverse() * world;
    if !matrix.is_finite() {
        return Err(GraphError::Singular(rig.name(joint).to_owned()));
    }
    let pose = JointPose {
        scale: local.scale,
        ..JointPose::from_matrix(matrix)
    };
    if !close4(parent_world * pose.matrix(), world) {
        return Err(GraphError::NotUniform(rig.name(joint).to_owned()));
    }
    Ok(pose)
}

/// The joint's stick — the axis its SO3 controller swings and twists about —
/// in its own frame.
pub(crate) fn stick(rig: &Rig, joint: usize, local: JointPose, parent_world: Mat4) -> Vec3 {
    rig.controllers(joint, local, parent_world)
        .iter()
        .find_map(|controller| match controller.data {
            DataEnum::SO3 { context, .. } => Some(context.axis),
            DataEnum::R3 { .. } | DataEnum::R1 { .. } => None,
        })
        .unwrap_or(Vec3::Z)
}

/// Whether two local offsets are the same to within a millionth of the larger.
pub(crate) fn same_offset(left: [f64; 3], right: [f64; 3]) -> bool {
    let largest = left
        .iter()
        .chain(&right)
        .fold(1.0f64, |largest, value| largest.max(value.abs()));
    left.iter()
        .zip(right)
        .all(|(left, right)| (left - right).abs() <= 1.0e-6 * largest)
}

/// Whether two linear maps agree to within a ten-thousandth of the larger.
fn close(left: Mat3, right: Mat3) -> bool {
    let (left, right) = (left.to_cols_array(), right.to_cols_array());
    let largest = right
        .iter()
        .fold(1.0f32, |largest, value| largest.max(value.abs()));
    left.iter()
        .zip(right)
        .all(|(left, right)| (left - right).abs() <= 1.0e-4 * largest)
}

/// Whether two transforms agree to within a ten-thousandth of the larger.
fn close4(left: Mat4, right: Mat4) -> bool {
    let (left, right) = (left.to_cols_array(), right.to_cols_array());
    let largest = right
        .iter()
        .fold(1.0f32, |largest, value| largest.max(value.abs()));
    left.iter()
        .zip(right)
        .all(|(left, right)| (left - right).abs() <= 1.0e-4 * largest)
}

/// Where the two bones of a limb go.
pub(crate) struct Limb {
    /// The direction of the upper bone, from the root.
    pub upper: Vec3,
    /// The direction of the lower bone, from the middle joint.
    pub lower: Vec3,
}

/// Where the middle joint of a two-bone limb goes when its root is at `root`,
/// its end is asked to be at `target`, the bones are `upper` and `lower` long
/// and the middle joint is pushed toward `pole`. A target out of reach leaves
/// the limb straight, pointing at it.
pub(crate) fn two_bone(
    root: Vec3,
    target: Vec3,
    upper: f32,
    lower: f32,
    pole: Vec3,
    fallback: Vec3,
) -> Result<Limb, GraphError> {
    if !(upper > 1.0e-6 && lower > 1.0e-6) {
        return Err(GraphError::Limb);
    }
    let to_target = target - root;
    let distance = to_target.length();
    let direction = if distance > 1.0e-4 {
        to_target / distance
    } else {
        -Vec3::Z
    };
    let nearest = (upper - lower).abs() + 1.0e-3;
    let reach = distance.clamp(nearest, (upper + lower - 1.0e-3).max(nearest));
    let mut bend = pole - direction * pole.dot(direction);
    if bend.length_squared() < 1.0e-8 {
        bend = fallback - direction * fallback.dot(direction);
    }
    let bend = if bend.length_squared() < 1.0e-8 {
        direction.any_orthonormal_vector()
    } else {
        bend.normalize()
    };
    let cosine =
        ((upper * upper + reach * reach - lower * lower) / (2.0 * upper * reach)).clamp(-1.0, 1.0);
    let middle = root + upper * (direction * cosine + bend * (1.0 - cosine * cosine).sqrt());
    let end = root + direction * reach;
    Ok(Limb {
        upper: (middle - root).normalize(),
        lower: (end - middle).normalize(),
    })
}
