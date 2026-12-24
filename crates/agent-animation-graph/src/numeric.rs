//! The solver's own arithmetic, in `f64`.
//!
//! Everything a node does to the *authoring* side of an animation is `f32`: the
//! stage is `f32`, the poses the clip evaluates to are `f32`, the controllers
//! are `f32`. That is the right precision for what the solver is handed.
//!
//! It is the wrong precision for what the solver does with it. `ik_general`
//! presses a constraint at a weight that climbs to `1e8` and once took its
//! Jacobians by differences across a step of `1e-3`. In `f32` a coordinate of
//! a few tens of scene units carries a rounding error of about `1e-6`, which
//! the difference divides by `2e-3` and hands back as a Jacobian entry a
//! thousandth off — and the constraint's weight multiplies that. The rows
//! stay in `f64` and their derivatives are closed-form in `f64`.
//!
//! So the solver keeps its own `f64` copies of the handful of geometric
//! operations it needs, and converts at the boundary. The functions here are
//! the `f64` images of the `f32` ones in [`crate::solve`] and of
//! `agent_usd`'s `pose_matrix`: same definitions, same conventions, same
//! branch behaviour — only the precision differs.

use agent_usd::JointPose;
use glam::{DMat3, DMat4, DQuat, DVec3, Mat4};

/// USD's `(w, x, y, z)` quaternion as a unit `f64` one.
pub fn dquat(rotation: [f64; 4]) -> DQuat {
    let [w, x, y, z] = rotation;
    let quat = DQuat::from_xyzw(x, y, z, w);
    if quat.length_squared() > 0.0 {
        quat.normalize()
    } else {
        DQuat::IDENTITY
    }
}

/// A `f64` quaternion in USD's `(w, x, y, z)` order.
pub fn dusd(rotation: DQuat) -> [f64; 4] {
    let [x, y, z, w] = rotation.to_array();
    [w, x, y, z]
}

/// The vector of a rotation: the axis it turns about, scaled by the angle it
/// turns by. The `f64` image of [`crate::solve::rotation_vector`].
pub fn drotation_vector(rotation: DQuat) -> DVec3 {
    let vector = rotation.xyz();
    let length = vector.length();
    if length <= 1.0e-12 {
        return DVec3::ZERO;
    }
    let angle = 2.0 * length.atan2(rotation.w.abs());
    let signed = if rotation.w < 0.0 { -1.0 } else { 1.0 };
    vector * (signed * angle / length)
}

/// An angle in `(-π, π]`.
pub fn dwrap_angle(angle: f64) -> f64 {
    let turn = std::f64::consts::PI * 2.0;
    let mut wrapped = angle % turn;
    if wrapped > std::f64::consts::PI {
        wrapped -= turn;
    }
    if wrapped <= -std::f64::consts::PI {
        wrapped += turn;
    }
    wrapped
}

/// A rotation split into the twist about an axis and the swing off it, in
/// radians. The `f64` image of [`crate::solve::swing_twist`]: the same split
/// the editor's SO3 gizmo draws.
pub fn dswing_twist(rotation: DQuat, axis: DVec3) -> (f64, f64) {
    let rotation = rotation.normalize();
    let axis = axis.normalize_or_zero();
    if axis == DVec3::ZERO {
        return (0.0, 0.0);
    }
    let twist = dwrap_angle(2.0 * rotation.xyz().dot(axis).atan2(rotation.w));
    let twist = DQuat::from_axis_angle(axis, twist);
    let swing = (rotation * twist.conjugate()).normalize();
    (
        2.0 * swing.xyz().length().clamp(0.0, 1.0).asin(),
        2.0 * twist.xyz().dot(axis).atan2(twist.w),
    )
}

/// The exponential map: the rotation of a rotation vector.
pub fn dexponential(theta: DVec3) -> DQuat {
    let angle = theta.length();
    if angle <= 1.0e-12 {
        return DQuat::IDENTITY;
    }
    DQuat::from_axis_angle(theta / angle, angle)
}

/// `T * R * S`, the joint-local matrix UsdSkel composes — the `f64` image of
/// `agent_usd`'s `pose_matrix`.
pub fn dpose_matrix(pose: &JointPose) -> DMat4 {
    // `T * R * S` directly: scaling on the right scales the columns of `R`,
    // and translation fills the last column — no 4×4 products needed.
    let scale = DVec3::from_array(pose.scale);
    let rotation = DMat3::from_quat(dquat(pose.rotation));
    DMat4::from_cols(
        (rotation.x_axis * scale.x).extend(0.0),
        (rotation.y_axis * scale.y).extend(0.0),
        (rotation.z_axis * scale.z).extend(0.0),
        DVec3::from_array(pose.translation).extend(1.0),
    )
}

/// The `f64` image of a `glam` `Mat4`.
pub fn dmat4(matrix: Mat4) -> DMat4 {
    DMat4::from_cols_array(&matrix.to_cols_array().map(f64::from))
}

/// Compose joint-local poses into world transforms in `f64`: the `f64` image
/// of [`crate::solve`]'s composition, parents before children, with the
/// skeleton's own world transform applied once. Fails on a non-finite one.
pub fn dcompose(
    parents: &[i32],
    to_world: DMat4,
    local: &[JointPose],
) -> Result<Vec<DMat4>, ()> {
    let mut chain = vec![DMat4::IDENTITY; local.len()];
    for joint in 0..local.len() {
        let matrix = dpose_matrix(&local[joint]);
        chain[joint] = match usize::try_from(parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * matrix,
            _ => matrix,
        };
    }
    let world = chain
        .iter()
        .map(|matrix| to_world * *matrix)
        .collect::<Vec<_>>();
    if world.iter().any(|matrix| !matrix.is_finite()) {
        return Err(());
    }
    Ok(world)
}

/// The derivative of a descendant joint's world position with respect to a
/// joint's rotation vector.
///
/// A joint's rotation variable is `θ`, and the joint's local rotation is
/// `R(θ) = exp(θ)·R_base`. Writing the point's world position as
/// `L_parent·(offset + R(θ)·S·offset_below)`, the inner factor differentiates
/// by the definition of the left Jacobian,
/// `d/dθ[exp(θ)·v]·δ = (J_l(θ)·δ) × (exp(θ)·v)`:
///
/// ```text
/// ∂p/∂θ = −L_parent · [R(θ)·S·offset_below]× · J_l(θ)
/// ```
///
/// The lever is the **solved** local vector — the one `R(θ)` itself has
/// produced, in the joint's own frame. Taking the base rotation's lever, or the
/// world-space lever, is the natural mistake and each is wrong by a factor the
/// test below pins down: the base lever is wrong at every `θ` but zero, and the
/// world lever is wrong by the parent's scale even there.
///
/// `parent_linear` is the parent's world linear map and `local_lever` the
/// vector `R(θ)·S·offset_below`, in the joint's own frame.
#[allow(dead_code)] // also used by numeric unit tests
pub fn position_rotation_jacobian(
    parent_linear: DMat3,
    local_lever: DVec3,
    theta: DVec3,
) -> DMat3 {
    -parent_linear * skew(local_lever) * left_jacobian(theta)
}

/// The derivative of a descendant joint's world linear map with respect to a
/// joint's rotation vector, one `3×3` block per axis of `θ`.
///
/// A descendant's world linear map is `L_parent·M`, where `M` is everything
/// from the joint's own rotation down to the joint being differentiated —
/// `R(θ)·R_base·S·(the linear part of the chain below)`. Turning `θ` by `δ`
/// turns `M` on its left by `J_l(θ)·δ`, which as a matrix on `δ` is the three
/// blocks `[J_l·e_i]×·M`:
///
/// ```text
/// ∂L/∂θ_i = L_parent · [J_l(θ)·e_i]× · M
/// ```
///
/// This is what the nine rows of an orientation target differentiate to; `M`
/// is `L_parent⁻¹·L`, so a caller holding the world transforms has it without
/// walking the chain again.
#[allow(dead_code)] // also used by numeric unit tests
pub fn linear_rotation_jacobian(
    parent_linear: DMat3,
    m: DMat3,
    theta: DVec3,
) -> [DMat3; 3] {
    let jacobian = left_jacobian(theta);
    [
        parent_linear * skew(jacobian.x_axis) * m,
        parent_linear * skew(jacobian.y_axis) * m,
        parent_linear * skew(jacobian.z_axis) * m,
    ]
}

/// The cross-product matrix `[v]×`: the linear map that turns `x` into
/// `v × x`.
///
/// The derivative of a point rigidly attached to a joint, under a small turn
/// `δ` of that joint, is `δ × r` for the lever `r` from the joint to the
/// point. Written as a matrix on `δ` that is `-[r]×`, and this is that matrix.
pub fn skew(v: DVec3) -> DMat3 {
    DMat3::from_cols(
        DVec3::new(0.0, v.z, -v.y),
        DVec3::new(-v.z, 0.0, v.x),
        DVec3::new(v.y, -v.x, 0.0),
    )
}

/// The left Jacobian of SO(3) at `theta`: how a small change in the rotation
/// vector `θ` moves the rotation on its left,
/// `exp(θ + δ) ≈ exp(J_l(θ)·δ)·exp(θ)`.
///
/// A joint's rotation variable is a rotation vector, so what a row's
/// derivative needs is not `∂exp(θ)/∂θ` itself but how the *world* turn of the
/// joint changes — and that is this, composed with the lever arm.
pub fn left_jacobian(theta: DVec3) -> DMat3 {
    let angle = theta.length();
    let matrix = skew(theta);
    if angle <= 1.0e-8 {
        // The series: I + ½[θ]× + ⅙[θ]×² + …
        return DMat3::IDENTITY + 0.5 * matrix + (1.0 / 6.0) * (matrix * matrix);
    }
    let squared = angle * angle;
    let first = (1.0 - angle.cos()) / squared;
    let second = (angle - angle.sin()) / (squared * angle);
    DMat3::IDENTITY + first * matrix + second * (matrix * matrix)
}

/// The inverse of [`left_jacobian`]: how a small turn on the left of the
/// rotation moves the rotation vector that produced it,
/// `log(exp(δ)·exp(θ)) ≈ θ + J_l⁻¹(θ)·δ`.
///
/// The regularizer and the temporal prior are residuals on a rotation vector,
/// so their derivative needs this rather than [`left_jacobian`].
pub fn left_jacobian_inverse(theta: DVec3) -> DMat3 {
    let angle = theta.length();
    let matrix = skew(theta);
    if angle <= 1.0e-8 {
        return DMat3::IDENTITY - 0.5 * matrix + (1.0 / 12.0) * (matrix * matrix);
    }
    let squared = angle * angle;
    // The coefficient is 1/θ² − (1 + cos θ)/(2θ sin θ).
    let coefficient = 1.0 / squared - (1.0 + angle.cos()) / (2.0 * angle * angle.sin());
    DMat3::IDENTITY - 0.5 * matrix + coefficient * (matrix * matrix)
}

/// The derivative of the temporal prior's rotation residual with respect to
/// the rotation variable `θ`, for a prior at `θ_w`.
///
/// The residual is `φ = log(exp(θ)·exp(θ_w)⁻¹)` — the shortest rotation from
/// the previous time's delta to this one. Turning `θ` by `δ` turns the product
/// on its left by `J_l(θ)·δ`, and a rotation vector moves under a left turn by
/// `J_l⁻¹` of itself:
///
/// ```text
/// ∂φ/∂θ = J_l⁻¹(φ) · J_l(θ)
/// ```
///
/// `φ` is carried in rather than recomputed: the row's own value is already
/// it, and the caller has it.
#[allow(dead_code)] // also used by numeric unit tests
pub fn prior_rotation_jacobian(phi: DVec3, theta: DVec3) -> DMat3 {
    left_jacobian_inverse(phi) * left_jacobian(theta)
}

/// The derivative of the regularizer's rotation residual with respect to the
/// rotation variable `θ`.
///
/// The residual is `rotation_vector(after·before⁻¹)` with
/// `after = exp(θ)·before`, so the product is `exp(θ)` itself and its rotation
/// vector is `θ` — the derivative is the identity, exactly, away from the cut
/// at `π` where the rotation vector wraps.
#[cfg(test)]
pub fn regularization_rotation_jacobian() -> DMat3 {
    DMat3::IDENTITY
}

/// The derivative of the rotation-vector limit's measure with respect to the
/// rotation variable `θ`.
///
/// A rotation limit bounds an axis of `φ = rotation_vector(rest⁻¹·local)`, the
/// joint's turn from its rest pose. Turning `θ` by `δ` turns the joint's own
/// rotation on its left by `J_l(θ)·δ`, and the rest pose conjugates that turn
/// into the frame `φ` is measured in:
///
/// ```text
/// ∂φ/∂θ = J_l⁻¹(φ) · R_rest⁻¹ · J_l(θ)
/// ```
///
/// The conjugation is the whole difference from [`prior_rotation_jacobian`],
/// which measures the same kind of residual against another delta rather than
/// against the joint's rest pose.
#[allow(dead_code)] // also used by numeric unit tests
pub fn limit_rotation_jacobian(phi: DVec3, rest: DQuat, theta: DVec3) -> DMat3 {
    left_jacobian_inverse(phi) * DMat3::from_quat(rest).transpose() * left_jacobian(theta)
}

/// The derivative of the swing-twist split's two angles with respect to the
/// rotation's own rotation vector `φ`: `(∂swing/∂φ, ∂twist/∂φ)`.
///
/// Both angles are differentiated through a left turn `δ` of `q = exp(φ)`,
/// which moves the quaternion's `(w, v)` by
/// `dw = −(δ·v)/2`, `dv = (w·δ + δ×v)/2`, and `δ` itself is `J_l(φ)·dφ`.
///
/// The twist is `2·atan2(v·a, w)` with `p = v·a`, so the quotient rule gives
/// it directly. The swing is the angle between the axis `a` and its image
/// `b = q·a·q⁻¹` — the split is `q = swing·twist` with the twist fixing `a`, so
/// `swing·a = b` — and `db = δ×b` under a left turn, which makes
/// `∂s/∂δ = (a×b)/sin s`.
///
/// At the identity, and wherever the swing vanishes, the split is not
/// differentiable in `φ`: every direction of `φ` is a swing and none is a
/// twist. Both derivatives are zero there, which is also where the hinge is
/// inactive and the row does not need one.
pub fn swing_twist_jacobian(phi: DVec3, axis: DVec3) -> (DVec3, DVec3) {
    let axis = axis.normalize_or_zero();
    if phi.length() <= 1.0e-12 || axis == DVec3::ZERO {
        return (DVec3::ZERO, DVec3::ZERO);
    }
    let q = dexponential(phi);
    let (w, v) = (q.w, q.xyz());
    let p = v.dot(axis);
    let denominator = p * p + w * w;
    let left = left_jacobian(phi);

    // `∂twist/∂δ = (w²·a + w·(v×a) + p·v) / (p² + w²)`.
    let twist_turn = if denominator > 1.0e-24 {
        (w * w * axis + w * v.cross(axis) + p * v) / denominator
    } else {
        DVec3::ZERO
    };
    let twist = left.transpose() * twist_turn;

    // `∂swing/∂δ = (a×b)/sin s` with `b = q·a·q⁻¹`.
    let image = q.mul_vec3(axis).normalize_or_zero();
    let sine = axis.cross(image).length();
    let swing_turn = if sine > 1.0e-12 {
        axis.cross(image) / sine
    } else {
        DVec3::ZERO
    };
    let swing = left.transpose() * swing_turn;

    (swing, twist)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::{quat, rotation_vector, swing_twist};

    /// The `f64` operations are the `f32` ones at a higher precision: on the
    /// same input they agree to within what `f32` itself resolves.
    #[test]
    fn the_f64_operations_agree_with_the_f32_ones() {
        let rotation = dquat([0.6, 0.4, -0.3, 0.5]);
        let narrow = quat([0.6, 0.4, -0.3, 0.5]);
        assert!(
            (drotation_vector(rotation) - rotation_vector(narrow).as_dvec3()).length()
                < 1.0e-5
        );
        for axis in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::new(1.0, 2.0, 3.0)] {
            let (swing, twist) = dswing_twist(rotation, axis);
            let split = swing_twist(narrow, axis.as_vec3());
            assert!((swing - f64::from(split.swing)).abs() < 1.0e-5);
            assert!((twist - f64::from(split.twist)).abs() < 1.0e-5);
        }
    }

    /// `T * R * S` in `f64`: scale applies first, then the rotation, then the
    /// translation.
    #[test]
    fn the_f64_pose_matrix_is_translate_then_rotate_then_scale() {
        let pose = JointPose {
            translation: [1.0, 0.0, 0.0],
            rotation: [0.5f64.sqrt(), 0.0, 0.0, 0.5f64.sqrt()],
            scale: [2.0, 2.0, 2.0],
        };
        let point = dpose_matrix(&pose).transform_point3(DVec3::Y);
        assert!((point - DVec3::new(-1.0, 0.0, 0.0)).length() < 1.0e-12);
    }

    /// The exponential map and the rotation vector are inverses of each other
    /// away from the cut at `π`.
    #[test]
    fn the_exponential_map_and_the_rotation_vector_round_trip() {
        for theta in [
            DVec3::ZERO,
            DVec3::new(0.1, 0.0, 0.0),
            DVec3::new(0.0, -0.7, 0.2),
            DVec3::new(1.0, 1.0, 1.0),
        ] {
            let back = drotation_vector(dexponential(theta));
            assert!((back - theta).length() < 1.0e-12);
        }
    }

    /// `[v]× x = v × x`, which is the only property the lever-arm derivatives
    /// rely on.
    #[test]
    fn the_skew_matrix_is_the_cross_product() {
        let v = DVec3::new(0.3, -1.2, 2.5);
        let x = DVec3::new(-0.7, 0.4, 1.1);
        assert!((skew(v) * x - v.cross(x)).length() < 1.0e-12);
    }

    /// The left Jacobian's defining property, checked against the exponential
    /// map itself: `exp(θ + δ) ≈ exp(J_l(θ)·δ)·exp(θ)` to first order in `δ`.
    #[test]
    fn the_left_jacobian_moves_the_rotation_on_its_left() {
        for theta in [
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.2, -0.4, 0.8),
            DVec3::new(0.0, 0.0, 2.0),
        ] {
            let delta = DVec3::new(1.0e-7, -2.0e-7, 1.5e-7);
            let stepped = dexponential(theta + delta);
            let predicted =
                dexponential(left_jacobian(theta) * delta) * dexponential(theta);
            // The two agree to `O(δ²)`: the difference is the term the
            // linearization leaves out.
            let difference = (stepped.xyz() - predicted.xyz()).length();
            assert!(difference < 1.0e-12, "{difference} at {theta:?}");
        }
    }

    /// The inverse is the inverse: `J_l⁻¹(θ)·J_l(θ) = I`, including at the
    /// small angles where both are taken from their series.
    #[test]
    fn the_left_jacobian_and_its_inverse_cancel() {
        for theta in [
            DVec3::ZERO,
            DVec3::new(1.0e-10, 0.0, 0.0),
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.2, -0.4, 0.8),
        ] {
            let product = left_jacobian_inverse(theta) * left_jacobian(theta);
            let error = (product - DMat3::IDENTITY).to_cols_array();
            let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
            assert!(worst < 1.0e-12, "{worst} at {theta:?}");
        }
    }

    /// The inverse's own defining property, the one the rotation-vector
    /// residuals need: `log(exp(δ)·exp(θ)) ≈ θ + J_l⁻¹(θ)·δ`.
    #[test]
    fn the_inverse_left_jacobian_moves_the_rotation_vector() {
        for theta in [
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.2, -0.4, 0.8),
        ] {
            let delta = DVec3::new(1.0e-7, -2.0e-7, 1.5e-7);
            let stepped = drotation_vector(dexponential(delta) * dexponential(theta));
            let predicted = theta + left_jacobian_inverse(theta) * delta;
            assert!(
                (stepped - predicted).length() < 1.0e-12,
                "{:?} at {theta:?}",
                stepped - predicted
            );
        }
    }

    /// A small chain — a parent, a rotating joint, a child below it — composed
    /// the way the solver composes one, so the derivative formulas can be
    /// checked against a numerical difference of the very same composition.
    struct Chain {
        parent: DMat4,
        offset: DVec3,
        base: DQuat,
        scale: DVec3,
        child_offset: DVec3,
    }

    impl Chain {
        /// The child's world position when the joint's rotation vector is
        /// `theta`.
        fn child(&self, theta: DVec3) -> DVec3 {
            let joint = self.parent
                * DMat4::from_translation(self.offset)
                * DMat4::from_quat(dexponential(theta) * self.base)
                * DMat4::from_scale(self.scale);
            (joint * DMat4::from_translation(self.child_offset))
                .w_axis
                .truncate()
        }

        /// The child's world linear map when the joint's rotation vector is
        /// `theta`.
        fn child_linear(&self, theta: DVec3) -> DMat3 {
            DMat3::from_mat4(
                self.parent
                    * DMat4::from_translation(self.offset)
                    * DMat4::from_quat(dexponential(theta) * self.base)
                    * DMat4::from_scale(self.scale)
                    * DMat4::from_translation(self.child_offset),
            )
        }

    }

    fn chain() -> Chain {
        Chain {
            // A parent that is itself turned and scaled, so the world linear
            // map is not the identity and a wrong sign cannot hide.
            parent: DMat4::from_translation(DVec3::new(3.0, -2.0, 5.0))
                * DMat4::from_quat(DQuat::from_axis_angle(
                    DVec3::new(0.3, -0.5, 0.8).normalize(),
                    0.7,
                ))
                * DMat4::from_scale(DVec3::new(1.5, 1.5, 1.5)),
            offset: DVec3::new(0.0, 0.0, 4.0),
            base: DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 0.0), 0.4),
            // A scale that is not uniform, so a derivative that takes the
            // wrong axis is wrong.
            scale: DVec3::new(0.8, 1.3, 1.1),
            child_offset: DVec3::new(0.5, -0.7, 3.0),
        }
    }

    /// The closed-form derivative of the child's world position against a
    /// central difference of the composition it is a derivative of. This is
    /// what says the formula — and its sign — is right, and it is the only
    /// thing that did: the first version took the world-space lever and was
    /// wrong by the parent's scale, and the second took the base rotation's
    /// lever and was right only at `θ = 0`.
    #[test]
    fn the_position_derivative_of_a_rotation_agrees_with_a_difference() {
        let chain = chain();
        let parent_linear = DMat3::from_mat4(chain.parent);
        for theta in [
            DVec3::ZERO,
            DVec3::new(0.2, -0.1, 0.3),
            DVec3::new(1.0, 0.8, -0.6),
        ] {
            // The lever is what the solved rotation has produced, in the
            // joint's own frame: `R(θ)·S·offset_below`.
            let local_lever = DMat3::from_quat(dexponential(theta) * chain.base)
                * DMat3::from_diagonal(chain.scale)
                * chain.child_offset;
            let analytic = position_rotation_jacobian(parent_linear, local_lever, theta);
            let step = 1.0e-6;
            let numeric = DMat3::from_cols(
                (chain.child(theta + DVec3::X * step) - chain.child(theta - DVec3::X * step))
                    / (2.0 * step),
                (chain.child(theta + DVec3::Y * step) - chain.child(theta - DVec3::Y * step))
                    / (2.0 * step),
                (chain.child(theta + DVec3::Z * step) - chain.child(theta - DVec3::Z * step))
                    / (2.0 * step),
            );
            let error = (analytic - numeric).to_cols_array();
            let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
            assert!(worst < 1.0e-7, "{worst} at {theta:?}");
        }
    }

    /// The world linear map's derivative against a difference of the linear
    /// map itself — the nine rows of an orientation target.
    #[test]
    fn the_linear_derivative_of_a_rotation_agrees_with_a_difference() {
        let chain = chain();
        let parent_linear = DMat3::from_mat4(chain.parent);
        for theta in [
            DVec3::ZERO,
            DVec3::new(0.2, -0.1, 0.3),
            DVec3::new(1.0, 0.8, -0.6),
        ] {
            // Everything from the joint's own rotation down to the child:
            // `R(θ)·R_base·S·(the chain below)`.
            let m = DMat3::from_quat(dexponential(theta) * chain.base)
                * DMat3::from_diagonal(chain.scale);
            let analytic = linear_rotation_jacobian(parent_linear, m, theta);
            let step = 1.0e-6;
            let axes = [DVec3::X, DVec3::Y, DVec3::Z];
            for axis in 0..3 {
                let numeric = (chain.child_linear(theta + axes[axis] * step)
                    - chain.child_linear(theta - axes[axis] * step))
                    / (2.0 * step);
                let error = (analytic[axis] - numeric).to_cols_array();
                let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
                assert!(worst < 1.0e-7, "axis {axis}: {worst} at {theta:?}");
            }
        }
    }

    /// The temporal prior's derivative against a difference of the residual
    /// itself.
    #[test]
    fn the_prior_derivative_agrees_with_a_difference() {
        let warm = DVec3::new(0.3, -0.5, 0.2);
        for theta in [
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.1, -0.4, 0.7),
            DVec3::new(-0.6, 0.9, 0.2),
        ] {
            let residual = |theta: DVec3| {
                drotation_vector(dexponential(theta) * dexponential(warm).conjugate())
            };
            let analytic = prior_rotation_jacobian(residual(theta), theta);
            let step = 1.0e-6;
            let axes = [DVec3::X, DVec3::Y, DVec3::Z];
            let numeric = DMat3::from_cols(
                (residual(theta + axes[0] * step) - residual(theta - axes[0] * step))
                    / (2.0 * step),
                (residual(theta + axes[1] * step) - residual(theta - axes[1] * step))
                    / (2.0 * step),
                (residual(theta + axes[2] * step) - residual(theta - axes[2] * step))
                    / (2.0 * step),
            );
            let error = (analytic - numeric).to_cols_array();
            let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
            assert!(worst < 1.0e-7, "{worst} at {theta:?}");
        }
    }

    /// The regularizer's residual is `θ` itself, so its derivative is the
    /// identity — checked against the difference of the row as the solver
    /// writes it, `rotation_vector(after·before⁻¹)`.
    #[test]
    fn the_regularization_derivative_is_the_identity() {
        let base = DQuat::from_axis_angle(DVec3::new(0.3, -0.5, 0.8).normalize(), 0.7);
        for theta in [
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.1, -0.4, 0.7),
        ] {
            let residual = |theta: DVec3| {
                drotation_vector(dexponential(theta) * base * base.conjugate())
            };
            assert!((residual(theta) - theta).length() < 1.0e-12);
            let analytic = regularization_rotation_jacobian();
            let step = 1.0e-6;
            let axes = [DVec3::X, DVec3::Y, DVec3::Z];
            let numeric = DMat3::from_cols(
                (residual(theta + axes[0] * step) - residual(theta - axes[0] * step))
                    / (2.0 * step),
                (residual(theta + axes[1] * step) - residual(theta - axes[1] * step))
                    / (2.0 * step),
                (residual(theta + axes[2] * step) - residual(theta - axes[2] * step))
                    / (2.0 * step),
            );
            let error = (analytic - numeric).to_cols_array();
            let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
            assert!(worst < 1.0e-7, "{worst} at {theta:?}");
        }
    }

    /// The rotation limit's derivative against a difference of the measure the
    /// limit bounds, `rotation_vector(rest⁻¹·local)`.
    #[test]
    fn the_limit_derivative_agrees_with_a_difference() {
        let rest = DQuat::from_axis_angle(DVec3::new(0.3, -0.5, 0.8).normalize(), 0.7);
        let base = DQuat::from_axis_angle(DVec3::new(1.0, 0.2, -0.3).normalize(), 0.5);
        for theta in [
            DVec3::new(0.1, 0.2, -0.3),
            DVec3::new(1.1, -0.4, 0.7),
            DVec3::new(-0.6, 0.9, 0.2),
        ] {
            let measure =
                |theta: DVec3| drotation_vector(rest.conjugate() * dexponential(theta) * base);
            let analytic = limit_rotation_jacobian(measure(theta), rest, theta);
            let step = 1.0e-6;
            let axes = [DVec3::X, DVec3::Y, DVec3::Z];
            let numeric = DMat3::from_cols(
                (measure(theta + axes[0] * step) - measure(theta - axes[0] * step)) / (2.0 * step),
                (measure(theta + axes[1] * step) - measure(theta - axes[1] * step)) / (2.0 * step),
                (measure(theta + axes[2] * step) - measure(theta - axes[2] * step)) / (2.0 * step),
            );
            let error = (analytic - numeric).to_cols_array();
            let worst = error.iter().fold(0.0_f64, |worst, value| worst.max(value.abs()));
            assert!(worst < 1.0e-7, "{worst} at {theta:?}");
        }
    }

    /// The swing-twist split's derivative against a difference of the split
    /// itself, away from the points where it is not differentiable.
    #[test]
    fn the_swing_twist_derivative_agrees_with_a_difference() {
        for axis in [
            DVec3::X,
            DVec3::Y,
            DVec3::new(1.0, 2.0, -0.5).normalize(),
        ] {
            for phi in [
                DVec3::new(0.3, -0.4, 0.5),
                DVec3::new(1.0, 0.8, -0.6),
                DVec3::new(-0.2, 1.4, 0.3),
                // A pure twist about the axis: the swing vanishes, and the
                // split's derivative is the one that has to survive it.
                axis * 0.9,
            ] {
                let (swing, twist) = swing_twist_jacobian(phi, axis);
                let step = 1.0e-6;
                let axes = [DVec3::X, DVec3::Y, DVec3::Z];
                let numeric_swing = DVec3::new(
                    (dswing_twist(dexponential(phi + axes[0] * step), axis).0
                        - dswing_twist(dexponential(phi - axes[0] * step), axis).0)
                        / (2.0 * step),
                    (dswing_twist(dexponential(phi + axes[1] * step), axis).0
                        - dswing_twist(dexponential(phi - axes[1] * step), axis).0)
                        / (2.0 * step),
                    (dswing_twist(dexponential(phi + axes[2] * step), axis).0
                        - dswing_twist(dexponential(phi - axes[2] * step), axis).0)
                        / (2.0 * step),
                );
                let numeric_twist = DVec3::new(
                    (dswing_twist(dexponential(phi + axes[0] * step), axis).1
                        - dswing_twist(dexponential(phi - axes[0] * step), axis).1)
                        / (2.0 * step),
                    (dswing_twist(dexponential(phi + axes[1] * step), axis).1
                        - dswing_twist(dexponential(phi - axes[1] * step), axis).1)
                        / (2.0 * step),
                    (dswing_twist(dexponential(phi + axes[2] * step), axis).1
                        - dswing_twist(dexponential(phi - axes[2] * step), axis).1)
                        / (2.0 * step),
                );
                assert!(
                    (swing - numeric_swing).length() < 1.0e-6,
                    "swing: {} vs {numeric_swing} at {phi:?} about {axis:?}",
                    swing
                );
                assert!(
                    (twist - numeric_twist).length() < 1.0e-6,
                    "twist: {} vs {numeric_twist} at {phi:?} about {axis:?}",
                    twist
                );
            }
        }
    }

}
