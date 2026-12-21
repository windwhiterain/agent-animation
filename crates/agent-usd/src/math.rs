//! The matrix math the importer needs, over `glam`.

#[cfg(test)]
use glam::DQuat;
use glam::{Mat4, Quat, Vec3};

use crate::JointPose;

/// Convert an `openusd` matrix into `glam`'s convention.
///
/// `openusd`'s `gf::Matrix4d` stores a row-major matrix applied to *row*
/// vectors (`v' = v * M`), keeping the translation in the last row. `glam::Mat4`
/// is column-major and applies to *column* vectors (`v' = M * v`), so the two
/// spellings are transposes of each other. The translation happens to sit at
/// the same flat indices (`12..15`) in both, so the flattened array carries
/// over unchanged.
pub fn from_gf(matrix: openusd::gf::Matrix4d) -> Mat4 {
    Mat4::from_cols_array(&matrix.0.map(|value| value as f32))
}

/// The UsdSkel joint-local order: translate, then rotate, then scale.
pub fn pose_matrix(pose: &JointPose) -> Mat4 {
    Mat4::from_translation(Vec3::from_array(pose.translation.map(|value| value as f32)))
        * Mat4::from_quat(quat(pose.rotation))
        * Mat4::from_scale(Vec3::from_array(pose.scale.map(|value| value as f32)))
}

/// A joint pose for an arbitrary transform, keeping scale — the joint-local
/// pose a `T * R * S` matrix stands for.
///
/// A mirrored joint (a rig's right side is `scale = (-1, -1, -1)`) is the trap
/// here: `to_scale_rotation_translation` cannot return a reflection, so it hands
/// the mirror to both halves — the rotation comes back as `R` times a half turn
/// about X, and the X scale carries the sign. The rig put the mirror in the
/// scale and only there, so put it back: `rotation` stays the rotation the rig
/// means, and the scale is the one the asset shipped. Reading it the other way
/// makes a rest-pose joint's rotation disagree with a clip-driven one by half a
/// turn, and every consumer downstream (`Frames`, the stick frame, the SO3
/// writeback) is written for one of the two.
pub fn pose_from_matrix(matrix: Mat4) -> JointPose {
    let (mut scale, mut rotation, translation) = matrix.to_scale_rotation_translation();
    if matrix.determinant() < 0.0 {
        rotation *= HALF_TURN_X;
        scale.y = -scale.y;
        scale.z = -scale.z;
    }
    let [x, y, z, w] = rotation.to_array();
    JointPose {
        translation: translation.to_array().map(f64::from),
        rotation: [w as f64, x as f64, y as f64, z as f64],
        scale: scale.to_array().map(f64::from),
    }
}

/// The half turn `to_scale_rotation_translation` folds a reflection into.
const HALF_TURN_X: Quat = Quat::from_xyzw(1.0, 0.0, 0.0, 0.0);

/// USD's `(w, x, y, z)` quaternion order into a unit `glam` quaternion.
pub fn quat(rotation: [f64; 4]) -> Quat {
    let [w, x, y, z] = rotation;
    let quat = Quat::from_xyzw(x as f32, y as f32, z as f32, w as f32);
    if quat.length_squared() > f64::EPSILON as f32 {
        quat.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// `matrix.inverse()`, falling back to the identity where it is singular — the
/// fallback Pixar's reference implementation uses for singular bind transforms.
pub fn inverse_or_identity(matrix: Mat4) -> Mat4 {
    if matrix.determinant().abs() <= 1.0e-12 {
        return Mat4::IDENTITY;
    }
    let inverse = matrix.inverse();
    if inverse.is_finite() {
        inverse
    } else {
        Mat4::IDENTITY
    }
}

/// Compose joint-local matrices into skeleton space, parents before children.
pub fn compose_chain(local: &[Mat4], parents: &[i32]) -> Vec<Mat4> {
    let mut chain = vec![Mat4::IDENTITY; local.len()];
    for joint in 0..local.len() {
        let local_matrix = local[joint];
        chain[joint] = match usize::try_from(parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * local_matrix,
            _ => local_matrix,
        };
    }
    chain
}

/// Interpolate two joint poses: linear on translation and scale, slerp on
/// rotation. No longer how a clip is evaluated — every joint is on the spline
/// — but still the rule the spline is checked against on two keys.
#[cfg(test)]
pub fn blend(from: &JointPose, to: &JointPose, amount: f64) -> JointPose {
    let mix = |start: f64, end: f64| start + (end - start) * amount;
    let start = dquat(from.rotation);
    let end = dquat(to.rotation);
    let [x, y, z, w] = start.slerp(end, amount).to_array();
    JointPose {
        translation: [
            mix(from.translation[0], to.translation[0]),
            mix(from.translation[1], to.translation[1]),
            mix(from.translation[2], to.translation[2]),
        ],
        rotation: [w, x, y, z],
        scale: [
            mix(from.scale[0], to.scale[0]),
            mix(from.scale[1], to.scale[1]),
            mix(from.scale[2], to.scale[2]),
        ],
    }
}

#[cfg(test)]
fn dquat(rotation: [f64; 4]) -> DQuat {
    let [w, x, y, z] = rotation;
    let quat = DQuat::from_xyzw(x, y, z, w);
    if quat.length_squared() > 0.0 {
        quat.normalize()
    } else {
        DQuat::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gf_conversion_keeps_translation() {
        // Row-vector convention, translation in the last row.
        let mut matrix = openusd::gf::Matrix4d::IDENTITY;
        matrix.0[12] = 1.0;
        matrix.0[13] = 2.0;
        matrix.0[14] = 3.0;
        let converted = from_gf(matrix);
        assert_eq!(converted.w_axis.truncate().to_array(), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn gf_conversion_rotates_points_identically() {
        // 90 degrees about +Z, authored in the row-vector convention.
        let mut matrix = openusd::gf::Matrix4d::IDENTITY;
        matrix.0[0] = 0.0;
        matrix.0[1] = 1.0;
        matrix.0[4] = -1.0;
        matrix.0[5] = 0.0;
        let converted = from_gf(matrix);
        let original = matrix.transform_point(openusd::gf::Vec3f {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        });
        let ours = converted.transform_point3(Vec3::X);
        assert!((original.x - ours.x).abs() < 1.0e-6);
        assert!((original.y - ours.y).abs() < 1.0e-6);
        assert!((original.z - ours.z).abs() < 1.0e-6);
    }

    #[test]
    fn pose_matrix_applies_translation_then_rotation_then_scale() {
        let pose = JointPose {
            translation: [1.0, 0.0, 0.0],
            rotation: [0.5f64.sqrt(), 0.0, 0.0, 0.5f64.sqrt()],
            scale: [2.0, 2.0, 2.0],
        };
        let matrix = pose_matrix(&pose);
        // Scale applies to the point before the rotation, which is about +Z,
        // and the translation is added last.
        let point = matrix.transform_point3(Vec3::Y);
        assert!((point - Vec3::new(-1.0, 0.0, 0.0)).length() < 1.0e-5);
    }

    #[test]
    fn blend_midpoint_matches_slerp() {
        let from = JointPose {
            translation: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
        };
        let to = JointPose {
            translation: [2.0, 0.0, 0.0],
            rotation: [0.5f64.sqrt(), 0.0, 0.0, 0.5f64.sqrt()],
            scale: [3.0; 3],
        };
        let middle = blend(&from, &to, 0.5);
        assert!((middle.translation[0] - 1.0).abs() < 1.0e-9);
        assert!((middle.scale[0] - 2.0).abs() < 1.0e-9);
        // A quarter turn about +Z: `cos(pi/8)` in w.
        assert!((middle.rotation[0] - (std::f64::consts::PI / 8.0).cos()).abs() < 1.0e-9);
        assert!((middle.rotation[3] - (std::f64::consts::PI / 8.0).sin()).abs() < 1.0e-9);
    }
}
