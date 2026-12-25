//! The curves a clip's keys are joined with between the times they are
//! authored at.
//!
//! A clip stores the three components of a joint-local transform as three
//! arrays, each with its own `timeSamples`, so each component has its own keys
//! and its own curve. The translation is a Catmull-Rom spline through its
//! keys, the rotation the algebraic Hermite quaternion curve of Kim, Kim & Shin
//! through its own, and the scale is linear. A component that is one value for
//! the whole clip has no times at all and evaluates to that value everywhere.
//!
//! # Catmull-Rom on the translation
//!
//! Each segment is a cubic Hermite curve. The tangent at a key is the slope of
//! the straight line through its two neighbours,
//! `(P[i+1] - P[i-1]) / (t[i+1] - t[i-1])`, which is what makes the segments on
//! either side of a key meet with one slope. The first and last key have one
//! neighbour and take its slope, so two keys leave the line between them
//! alone.
//!
//! # Catmull-Rom on the rotation
//!
//! The Euclidean spline does not lift to SO(3) by swapping linear
//! interpolation for slerp. Kim, Kim & Shin, *A General Construction Scheme
//! for Unit Quaternion Curves with Simple High Order Derivatives* (SIGGRAPH
//! 1995), show why: the recursive (de Casteljau) construction of a cubic
//! B-spline loses its C² continuity on the sphere, and leaves no closed form to
//! differentiate. They lift the algebraic form instead — the same curve written
//! as a weighted sum of control points — by writing a quaternion curve as a
//! product of primitive curves
//!
//! ```text
//! Q(u) = Q0 · exp(ω1 β1(u)) · exp(ω2 β2(u)) · exp(ω3 β3(u))
//! ```
//!
//! Each `exp(ω β(u))` turns one fixed axis by an angle a scalar basis function
//! prescribes, so the smoothness of the scalar functions carries over to the
//! sphere, and differentiating the product is the product rule. For the cubic
//! Bézier curve the basis functions are the cumulative Bernstein polynomials,
//!
//! ```text
//! β1(u) = 1 - (1 - u)³     β2(u) = 3u² - 2u³     β3(u) = u³
//! ```
//!
//! and `ωk = log(Q(k-1)⁻¹ · Qk)` is the rotation from one control quaternion
//! to the next. A Hermite segment is the cubic Bézier curve whose control
//! quaternions are
//!
//! ```text
//! Q0 = q0     Q1 = exp(v0 h / 3) · q0     Q2 = exp(-v1 h / 3) · q1     Q3 = q1
//! ```
//!
//! with `h` the segment's duration and `v0`, `v1` the end tangents written as
//! the pure quaternion with `Q' = v · Q`. The derivative then comes out as
//! `Q'(0) = v0 · q0` and `Q'(1) = v1 · q1` whatever branch `ω2`'s logarithm
//! takes, so neighbouring segments join with one velocity: the curve is C¹
//! through every key, as the Euclidean Catmull-Rom spline is.
//!
//! The Catmull-Rom tangent on SO(3) is the Euclidean one lifted: the angular
//! velocity of the geodesic through a key's two neighbours,
//! `v = q[i-1] · log(q[i-1]⁻¹ · q[i+1]) · q[i-1]⁻¹ / (t[i+1] - t[i-1])`. That
//! geodesic does not pass through the key itself, as the line through two
//! neighbours does in R³, but it is the same construction — the velocity of
//! the simplest curve through the neighbours, taken at the key's time.

use glam::{DQuat, DVec3};

use crate::{JointPose, JointTrack, Keys};

/// How fast one joint's pose is changing at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JointRate {
    /// `dT/dt`, in scene units per time code.
    pub translation: [f64; 3],
    /// The angular velocity of the rotation, in radians per time code, in the
    /// frame the joint's local rotation lives in — its parent's.
    pub angular: [f64; 3],
}

/// One joint's pose at `time`: each component on the curve through its own
/// keys. `None` unless every component has a value.
///
/// Before a component's first key and from its last key on, that component is
/// held at the key.
pub fn pose(track: &JointTrack, time: f64) -> Option<JointPose> {
    pose_at(track, time, time, time)
}

/// One joint's pose with each component read at a time of its own.
///
/// A time remap moves a joint's translation and rotation along their curves
/// independently, so its pose is no longer one time on one curve: this is
/// [`pose`] with a time per component. Each component is held outside its own
/// keys exactly as [`pose`] holds it, so a time that is not a number reads as
/// that component's first key. `None` unless every component has a value.
pub fn pose_at(
    track: &JointTrack,
    translation_time: f64,
    rotation_time: f64,
    scale_time: f64,
) -> Option<JointPose> {
    Some(JointPose {
        translation: translation(&track.translations, translation_time)?,
        rotation: rotation(&track.rotations, rotation_time)?,
        scale: scale(&track.scales, scale_time)?,
    })
}

/// How fast the pose [`pose`] returns for the same arguments is changing at
/// `time`. Zero where a component is held: before its first key, on that key,
/// and from its last key on.
pub fn rate(track: &JointTrack, time: f64) -> Option<JointRate> {
    Some(JointRate {
        translation: vec3(&track.translations, time)?.1,
        angular: quat(&track.rotations, time)?.1,
    })
}

/// The translation at `time`, on the Catmull-Rom spline through its keys.
pub fn translation(keys: &Keys<[f64; 3]>, time: f64) -> Option<[f64; 3]> {
    vec3(keys, time).map(|(value, _)| value)
}

/// The rotation at `time`, on the quaternion spline through its keys, in USD's
/// `(w, x, y, z)` order.
pub fn rotation(keys: &Keys<[f64; 4]>, time: f64) -> Option<[f64; 4]> {
    quat(keys, time).map(|(value, _)| value)
}

/// A blend shape channel's weight at `time`: linear between its keys, held at
/// the nearest key outside them, as USD interpolates `blendShapeWeights`. A
/// channel the clip does not key is one value for the whole clip.
pub fn weight(keys: &Keys<f32>, time: f64) -> Option<f32> {
    let (lower, between) = locate(keys, time)?;
    let from = *keys.values.get(lower)?;
    let Some((upper, amount)) = between else {
        return Some(from);
    };
    let to = *keys.values.get(upper)?;
    Some(from + (to - from) * amount as f32)
}

/// The scale at `time`. Not a spline: linear between its keys.
pub fn scale(keys: &Keys<[f64; 3]>, time: f64) -> Option<[f64; 3]> {
    let (lower, between) = locate(keys, time)?;
    let from = keys.values.get(lower)?;
    let Some((upper, amount)) = between else {
        return Some(*from);
    };
    let to = keys.values.get(upper)?;
    let mix = |from: f64, to: f64| from + (to - from) * amount;
    Some([
        mix(from[0], to[0]),
        mix(from[1], to[1]),
        mix(from[2], to[2]),
    ])
}

/// The translation `value` at `time` and its derivative, in scene units per
/// time code.
fn vec3(keys: &Keys<[f64; 3]>, time: f64) -> Option<([f64; 3], [f64; 3])> {
    let (lower, between) = locate(keys, time)?;
    let from = keys.values.get(lower)?;
    let Some((upper, amount)) = between else {
        return Some((*from, [0.0; 3]));
    };
    let span = keys.times[upper] - keys.times[lower];
    let scaled = |slope: [f64; 3]| slope.map(|value| value * span);
    let segment = TranslationSegment {
        from: *from,
        to: *keys.values.get(upper)?,
        from_slope: scaled(tangent(keys, lower)),
        to_slope: scaled(tangent(keys, upper)),
    };
    let (value, slope) = segment.at(amount);
    Some((value, slope.map(|value| value / span)))
}

/// The rotation `value` at `time`, in `(w, x, y, z)` order, and its angular
/// velocity in radians per time code.
fn quat(keys: &Keys<[f64; 4]>, time: f64) -> Option<([f64; 4], [f64; 3])> {
    let (lower, between) = locate(keys, time)?;
    let value = unit(*keys.values.get(lower)?);
    let Some((upper, amount)) = between else {
        return Some((wxyz(value), [0.0; 3]));
    };
    let span = keys.times[upper] - keys.times[lower];
    // The curve is continuous as a quaternion, not only as a rotation: a key
    // stored with the opposite sign from its predecessor is turned back, so
    // the segment before this one ends where this one begins.
    let start = match lower.checked_sub(1) {
        Some(previous) => nearest(unit(*keys.values.get(previous)?), value),
        None => value,
    };
    let end = nearest(start, unit(*keys.values.get(upper)?));
    let segment = RotationSegment::new(
        start,
        end,
        rotation_tangent(keys, lower),
        rotation_tangent(keys, upper),
        span,
    );
    let (value, derivative) = segment.at(amount);
    // `Q' · Q⁻¹` is pure for a unit quaternion — its real part is
    // `d|Q|²/dt / 2` — and is half the angular velocity.
    let half = derivative * value.conjugate();
    let angular = DVec3::new(half.x, half.y, half.z) * (2.0 / span);
    Some((wxyz(value), angular.to_array()))
}

/// Where `time` falls in a component's keys: the key it is at or nearest to,
/// and — when it lies strictly between two — the upper one and how far along
/// the way it is.
///
/// `None` for a component with no values; a component with values and no
/// times is one value for the whole clip, answered as `(0, None)`.
fn locate<V>(keys: &Keys<V>, time: f64) -> Option<(usize, Option<(usize, f64)>)> {
    if keys.values.is_empty() {
        return None;
    }
    if keys.times.len() != keys.values.len() {
        // One value, or keys whose times went missing: the first value holds.
        return Some((0, None));
    }
    let upper = keys.times.partition_point(|sample| *sample <= time);
    // `upper == 0` is a time before the first key — and a NaN time, which no
    // key is `<=`.
    if upper == 0 {
        return Some((0, None));
    }
    if upper == keys.times.len() {
        return Some((upper - 1, None));
    }
    // On the first key the component is held, as it is before it, so its rate
    // there is zero and not the slope of the segment that starts there.
    if time <= keys.times[0] {
        return Some((0, None));
    }
    let lower = upper - 1;
    // A time on a key is the start of the segment after it: `amount` is 0.
    let span = keys.times[upper] - keys.times[lower];
    if span <= 0.0 {
        // Two keys share a time: there is no way between them.
        return Some((lower, None));
    }
    Some((lower, Some((upper, (time - keys.times[lower]) / span))))
}

/// The two keys whose difference is the Catmull-Rom tangent at `index`: its
/// neighbours on both sides, or the one it has at an end of the component.
fn tangent_keys<V>(keys: &Keys<V>, index: usize) -> Option<(usize, usize)> {
    let before = index.checked_sub(1);
    let after = (index + 1 < keys.values.len()).then_some(index + 1);
    match (before, after) {
        (Some(before), Some(after)) => Some((before, after)),
        (None, Some(after)) => Some((index, after)),
        (Some(before), None) => Some((before, index)),
        (None, None) => None,
    }
}

/// The Catmull-Rom tangent of a vector component at `index`: the slope of the
/// line through its two neighbours, per time code.
fn tangent<const N: usize>(keys: &Keys<[f64; N]>, index: usize) -> [f64; N] {
    let Some((before, after)) = tangent_keys(keys, index) else {
        return [0.0; N];
    };
    let span = keys.times[after] - keys.times[before];
    if span <= 0.0 {
        return [0.0; N];
    }
    let mut slope = [0.0; N];
    for axis in 0..N {
        slope[axis] = (keys.values[after][axis] - keys.values[before][axis]) / span;
    }
    slope
}

/// The Catmull-Rom tangent of the rotation at `index`: the angular velocity of
/// the geodesic through its two neighbours, as the pure quaternion `v` with
/// `Q' = v · Q` — half a rotation vector per time code.
fn rotation_tangent(keys: &Keys<[f64; 4]>, index: usize) -> DVec3 {
    let Some((before, after)) = tangent_keys(keys, index) else {
        return DVec3::ZERO;
    };
    let span = keys.times[after] - keys.times[before];
    if span <= 0.0 {
        return DVec3::ZERO;
    }
    let from = unit(keys.values[before]);
    spin(from, chord(from, unit(keys.values[after]))) / span
}

/// A cubic Hermite segment in R³. The basis functions run over `0..1`, so the
/// slopes are per time code and the segment's duration multiplies them.
struct TranslationSegment {
    from: [f64; 3],
    to: [f64; 3],
    from_slope: [f64; 3],
    to_slope: [f64; 3],
}

impl TranslationSegment {
    /// The translation `amount` of the way through, and its derivative with
    /// respect to `amount`.
    fn at(&self, amount: f64) -> ([f64; 3], [f64; 3]) {
        let u = amount;
        // The four Hermite basis functions and their derivatives, in factored
        // form: no cancellation at either end of the segment.
        let h00 = (1.0 - u) * (1.0 - u) * (1.0 + 2.0 * u);
        let h10 = u * (1.0 - u) * (1.0 - u);
        let h01 = u * u * (3.0 - 2.0 * u);
        let h11 = u * u * (u - 1.0);
        let d00 = -6.0 * u * (1.0 - u);
        let d10 = (1.0 - u) * (1.0 - 3.0 * u);
        let d01 = 6.0 * u * (1.0 - u);
        let d11 = u * (3.0 * u - 2.0);
        let mut value = [0.0; 3];
        let mut slope = [0.0; 3];
        for axis in 0..3 {
            value[axis] = h00 * self.from[axis]
                + h10 * self.from_slope[axis]
                + h01 * self.to[axis]
                + h11 * self.to_slope[axis];
            slope[axis] = d00 * self.from[axis]
                + d10 * self.from_slope[axis]
                + d01 * self.to[axis]
                + d11 * self.to_slope[axis];
        }
        (value, slope)
    }
}

/// One segment of the rotation curve, in the form the paper's construction
/// leaves it: three primitive curves multiplied onto the segment's first
/// Bézier control quaternion.
struct RotationSegment {
    start: DQuat,
    /// `ωk = log(Q(k-1)⁻¹ · Qk)`, the rotation from one control quaternion to
    /// the next.
    omegas: [DVec3; 3],
}

impl RotationSegment {
    /// The Hermite segment from `start` to `end`, with `Q' = v · Q` at each
    /// end and `span` time codes between them.
    fn new(start: DQuat, end: DQuat, from_tangent: DVec3, to_tangent: DVec3, span: f64) -> Self {
        // The cubic Bézier control quaternions a Hermite segment is equivalent
        // to. `ω1` and `ω3` follow from the tangents alone; only `ω2`, the
        // rotation between the two inner control quaternions, is a logarithm
        // that could go the long way round.
        let second = exp(from_tangent * (span / 3.0)) * start;
        let third = exp(-to_tangent * (span / 3.0)) * end;
        Self {
            start,
            omegas: [
                log(start.conjugate() * second),
                log(second.conjugate() * third),
                log(third.conjugate() * end),
            ],
        }
    }

    /// The unit quaternion `amount` of the way through, and its derivative with
    /// respect to `amount`.
    fn at(&self, amount: f64) -> (DQuat, DQuat) {
        let u = amount;
        // The cumulative Bernstein polynomials, and their derivatives.
        let basis = [
            u * (3.0 - u * (3.0 - u)),
            u * u * (3.0 - 2.0 * u),
            u * u * u,
        ];
        let slope = [
            3.0 * (1.0 - u) * (1.0 - u),
            6.0 * u * (1.0 - u),
            3.0 * u * u,
        ];
        let mut value = self.start;
        // The first control quaternion is the one constant factor of the
        // product, so the running derivative starts at zero and not at one.
        let mut derivative = DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0);
        for index in 0..3 {
            let primitive = exp(self.omegas[index] * basis[index]);
            // The product rule. A primitive's own derivative is
            // `ωk βk' · exp(ωk βk)`: the axis commutes with its exponential.
            derivative = derivative * primitive
                + value * pure(self.omegas[index] * slope[index]) * primitive;
            value *= primitive;
        }
        (value, derivative)
    }
}

/// A unit quaternion from USD's `(w, x, y, z)` order. A zero or non-finite
/// quaternion — a corrupt key — becomes the identity.
fn unit(rotation: [f64; 4]) -> DQuat {
    let [w, x, y, z] = rotation;
    let quat = DQuat::from_xyzw(x, y, z, w);
    if quat.is_finite() && quat.length_squared() > 0.0 {
        quat.normalize()
    } else {
        DQuat::IDENTITY
    }
}

/// A unit quaternion in USD's `(w, x, y, z)` order.
fn wxyz(quat: DQuat) -> [f64; 4] {
    let quat = quat.normalize();
    [quat.w, quat.x, quat.y, quat.z]
}

/// The pure quaternion `(0, vector)`.
fn pure(vector: DVec3) -> DQuat {
    DQuat::from_xyzw(vector.x, vector.y, vector.z, 0.0)
}

/// `exp` of a pure quaternion: the rotation through twice `omega`'s length
/// about its direction.
fn exp(omega: DVec3) -> DQuat {
    let theta = omega.length();
    // `sin θ / θ` is 1 to the last bit for a small θ, so only θ = 0 needs care.
    let sinc = if theta > 0.0 {
        theta.sin() / theta
    } else {
        1.0
    };
    DQuat::from_xyzw(omega.x * sinc, omega.y * sinc, omega.z * sinc, theta.cos())
}

/// The principal `log`: the pure quaternion `omega` with `exp(omega) == quat`
/// on the shorter arc, so its length is at most π/2.
fn log(quat: DQuat) -> DVec3 {
    let quat = if quat.w < 0.0 { -quat } else { quat };
    let vector = DVec3::new(quat.x, quat.y, quat.z);
    let sine = vector.length();
    if sine > 0.0 {
        vector * (sine.atan2(quat.w) / sine)
    } else {
        DVec3::ZERO
    }
}

/// `to` on the side of `from` that is nearer: `q` and `-q` are the same
/// rotation, and the one with a non-negative dot product turns the shorter way.
fn nearest(from: DQuat, to: DQuat) -> DQuat {
    if from.dot(to) < 0.0 { -to } else { to }
}

/// The rotation that takes `from` to `to` the short way, as the pure quaternion
/// `log` of their relative rotation: half a rotation vector, in `from`'s own
/// frame.
fn chord(from: DQuat, to: DQuat) -> DVec3 {
    log(from.conjugate() * nearest(from, to))
}

/// A half rotation vector carried from the frame of `quat` into its parent's —
/// the frame the joint's local rotation, and so its angular velocity, lives in.
fn spin(quat: DQuat, half: DVec3) -> DVec3 {
    let turned = quat * pure(half) * quat.conjugate();
    DVec3::new(turned.x, turned.y, turned.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;

    /// A key of a test track: a time, a translation, and a rotation given as
    /// an axis and an angle in degrees. Every component of the track is keyed
    /// at every one of these times.
    #[derive(Clone, Copy)]
    struct Key {
        time: f64,
        translation: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
        scale: [f64; 3],
    }

    fn key(time: f64, translation: [f64; 3], axis: [f64; 3], degrees: f64) -> Key {
        Key {
            time,
            translation,
            axis,
            degrees,
            scale: [1.0; 3],
        }
    }

    fn quat(axis: [f64; 3], degrees: f64) -> DQuat {
        DQuat::from_axis_angle(DVec3::from_array(axis).normalize(), degrees.to_radians())
    }

    fn track(keys: &[Key]) -> JointTrack {
        let times = keys.iter().map(|key| key.time).collect::<Vec<f64>>();
        JointTrack {
            translations: Keys {
                times: times.clone(),
                values: keys.iter().map(|key| key.translation).collect(),
            },
            rotations: Keys {
                times: times.clone(),
                values: keys
                    .iter()
                    .map(|key| wxyz(quat(key.axis, key.degrees)))
                    .collect(),
            },
            scales: Keys {
                times,
                values: keys.iter().map(|key| key.scale).collect(),
            },
        }
    }

    /// Five keys at uneven times, turning about three different axes: nothing
    /// commutes, and no two spans are equal.
    fn generic() -> JointTrack {
        track(&[
            key(0.0, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0),
            key(0.5, [1.0, 0.5, -0.25], [1.0, 0.0, 0.0], 35.0),
            key(2.0, [1.5, -1.0, 0.75], [0.0, 1.0, 1.0], -70.0),
            key(2.25, [0.25, -0.5, 2.0], [1.0, 1.0, 0.0], 120.0),
            key(5.0, [-1.0, 0.75, 0.5], [0.0, 0.0, 1.0], 20.0),
        ])
    }

    fn times(track: &JointTrack) -> Vec<f64> {
        track.translations.times.clone()
    }

    /// The pose a key itself stands for.
    fn pose_at_key(track: &JointTrack, index: usize) -> JointPose {
        JointPose {
            translation: track.translations.values[index],
            rotation: track.rotations.values[index],
            scale: track.scales.values[index],
        }
    }

    fn close(left: [f64; 3], right: [f64; 3], tolerance: f64) -> bool {
        left.iter()
            .zip(right)
            .all(|(left, right)| (left - right).abs() <= tolerance)
    }

    /// The same rotation, whichever sign the quaternion carries.
    fn same_rotation(left: [f64; 4], right: [f64; 4], tolerance: f64) -> bool {
        let dot: f64 = left.iter().zip(right).map(|(a, b)| a * b).sum();
        (dot.abs() - 1.0).abs() <= tolerance
    }

    /// `(to - from) / span` per axis.
    fn difference(from: [f64; 3], to: [f64; 3], span: f64) -> [f64; 3] {
        [
            (to[0] - from[0]) / span,
            (to[1] - from[1]) / span,
            (to[2] - from[2]) / span,
        ]
    }

    /// The Catmull-Rom spline of a scalar through `(time, value)` keys, written
    /// against this module as little as possible: the Bézier form of the cubic
    /// Hermite segment, with the control points `P0`, `P0 + m0 h / 3`,
    /// `P1 - m1 h / 3`, `P1`.
    fn scalar_spline(times: &[f64], values: &[f64], time: f64) -> f64 {
        let tangent = |index: usize| {
            let before = if index > 0 { index - 1 } else { index };
            let after = if index + 1 < values.len() {
                index + 1
            } else {
                index
            };
            (values[after] - values[before]) / (times[after] - times[before])
        };
        let last = times.len() - 1;
        if time <= times[0] {
            return values[0];
        }
        if time >= times[last] {
            return values[last];
        }
        let upper = times.partition_point(|sample| *sample <= time);
        let (lower, upper) = (upper - 1, upper);
        let span = times[upper] - times[lower];
        let u = (time - times[lower]) / span;
        let control = [
            values[lower],
            values[lower] + tangent(lower) * span / 3.0,
            values[upper] - tangent(upper) * span / 3.0,
            values[upper],
        ];
        control[0] * (1.0 - u).powi(3)
            + control[1] * 3.0 * u * (1.0 - u).powi(2)
            + control[2] * 3.0 * u * u * (1.0 - u)
            + control[3] * u.powi(3)
    }

    /// Whether a central difference of half-width `half` around `time` would
    /// straddle a key. The spline is C¹ but not C², so such a difference
    /// measures a corner rather than a slope.
    fn near_key(times: &[f64], time: f64, half: f64) -> bool {
        times.iter().any(|key| (key - time).abs() <= half)
    }

    /// The paper's construction spelled out against `glam` instead of this
    /// module's helpers: the Bézier control quaternions of the Hermite segment
    /// between two keys, then the product of primitive curves over the
    /// cumulative Bernstein basis.
    fn bezier_product(track: &JointTrack, lower: usize, upper: usize, amount: f64) -> DQuat {
        let exp = |omega: DVec3| {
            let length = omega.length();
            if length > 0.0 {
                DQuat::from_axis_angle(omega / length, 2.0 * length)
            } else {
                DQuat::IDENTITY
            }
        };
        let log = |quat: DQuat| {
            let quat = if quat.w < 0.0 { -quat } else { quat };
            let (axis, angle) = quat.to_axis_angle();
            axis * (angle / 2.0)
        };
        let keys = &track.rotations;
        let tangent = |index: usize| {
            let before = if index > 0 { index - 1 } else { index };
            let after = if index + 1 < keys.values.len() {
                index + 1
            } else {
                index
            };
            let from = unit(keys.values[before]);
            let mut to = unit(keys.values[after]);
            if from.dot(to) < 0.0 {
                to = -to;
            }
            // Half a rotation vector, carried from the frame of the earlier
            // key into the parent frame.
            let half = log(from.conjugate() * to);
            let turned = from * DQuat::from_xyzw(half.x, half.y, half.z, 0.0) * from.conjugate();
            DVec3::new(turned.x, turned.y, turned.z) / (keys.times[after] - keys.times[before])
        };
        let span = keys.times[upper] - keys.times[lower];
        let first = unit(keys.values[lower]);
        let mut last = unit(keys.values[upper]);
        if first.dot(last) < 0.0 {
            last = -last;
        }
        let control = [
            first,
            exp(tangent(lower) * span / 3.0) * first,
            exp(-tangent(upper) * span / 3.0) * last,
            last,
        ];
        let u = amount;
        let basis = [
            1.0 - (1.0 - u).powi(3),
            3.0 * u * u - 2.0 * u.powi(3),
            u.powi(3),
        ];
        let mut value = control[0];
        for index in 0..3 {
            let omega = log(control[index].conjugate() * control[index + 1]);
            value *= exp(omega * basis[index]);
        }
        value
    }

    #[test]
    fn passes_through_every_key() {
        let track = generic();
        for index in 0..track.translations.times.len() {
            let time = track.translations.times[index];
            let pose = pose(&track, time).expect("a pose");
            assert_eq!(pose.translation, track.translations.values[index]);
            assert_eq!(pose.scale, track.scales.values[index]);
            assert!(
                same_rotation(pose.rotation, track.rotations.values[index], 1.0e-12),
                "at {time}: {:?} against {:?}",
                pose.rotation,
                track.rotations.values[index]
            );
        }
    }

    #[test]
    fn each_component_keeps_its_own_times() {
        // Translations keyed three times, rotations twice, scale never: each
        // component is its own curve.
        let track = JointTrack {
            translations: Keys {
                times: vec![0.0, 1.0, 2.0],
                values: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]],
            },
            rotations: Keys {
                times: vec![0.0, 2.0],
                values: vec![wxyz(DQuat::IDENTITY), wxyz(quat([0.0, 0.0, 1.0], 90.0))],
            },
            scales: Keys::constant([2.0, 2.0, 2.0]),
        };
        // At t = 1 the translation is at its own key, the rotation half way
        // along a geodesic of two keys: 45°.
        let pose = pose(&track, 1.0).expect("a pose");
        assert!((pose.translation[2] - 1.0).abs() < 1.0e-12, "{pose:?}");
        assert!(
            same_rotation(pose.rotation, wxyz(quat([0.0, 0.0, 1.0], 45.0)), 1.0e-12),
            "{pose:?}"
        );
        assert_eq!(pose.scale, [2.0, 2.0, 2.0]);
    }

    #[test]
    fn a_component_without_times_is_one_value() {
        let track = JointTrack {
            translations: Keys::constant([1.0, 2.0, 3.0]),
            rotations: Keys::constant(wxyz(quat([0.0, 1.0, 0.0], 30.0))),
            scales: Keys::constant([1.0, 1.0, 1.0]),
        };
        for step in 0..=10 {
            let time = step as f64 * 0.5;
            let pose = pose(&track, time).expect("a pose");
            assert_eq!(pose.translation, [1.0, 2.0, 3.0]);
            assert!(same_rotation(
                pose.rotation,
                track.rotations.values[0],
                1.0e-12
            ));
            assert_eq!(rate(&track, time), Some(JointRate::default()));
        }
    }

    #[test]
    fn two_keys_reduce_to_the_linear_curve() {
        // With one neighbour each, both tangents are the chord's own slope: the
        // Hermite cubic is the line, and the quaternion curve the geodesic.
        let track = track(&[
            key(0.0, [0.0, 1.0, -2.0], [1.0, 2.0, -1.0], 0.0),
            key(10.0, [3.0, -1.0, 0.5], [-1.0, 0.5, 2.0], 150.0),
        ]);
        let (from, to) = (pose_at_key(&track, 0), pose_at_key(&track, 1));
        let slope = difference(from.translation, to.translation, 10.0);
        let turn = spin(
            unit(from.rotation),
            chord(unit(from.rotation), unit(to.rotation)),
        ) * (2.0 / 10.0);
        for step in 1..20 {
            let time = step as f64 * 0.5;
            let linear = math::blend(&from, &to, time / 10.0);
            let spline = pose(&track, time).expect("a pose");
            assert!(
                close(linear.translation, spline.translation, 1.0e-12),
                "t = {time}: {:?} against {:?}",
                linear.translation,
                spline.translation
            );
            assert!(
                same_rotation(linear.rotation, spline.rotation, 1.0e-12),
                "t = {time}: {:?} against {:?}",
                linear.rotation,
                spline.rotation
            );
            // And it moves at the chord's own rate: a line, and a geodesic
            // turning about one axis.
            let rate = rate(&track, time).expect("a rate");
            assert!(close(rate.translation, slope, 1.0e-12));
            assert!(close(rate.angular, turn.to_array(), 1.0e-12));
        }
    }

    #[test]
    fn translation_matches_the_bezier_form_of_the_hermite_cubic() {
        let track = generic();
        let times = times(&track);
        for axis in 0..3 {
            let values = track
                .translations
                .values
                .iter()
                .map(|value| value[axis])
                .collect::<Vec<f64>>();
            for step in 0..=100 {
                let time = step as f64 * 0.05;
                let pose = pose(&track, time).expect("a pose");
                let expected = scalar_spline(&times, &values, time);
                assert!(
                    (pose.translation[axis] - expected).abs() < 1.0e-12,
                    "axis {axis} at {time}: {} against {expected}",
                    pose.translation[axis]
                );
            }
        }
    }

    #[test]
    fn rotation_about_one_axis_follows_the_euclidean_spline() {
        // About a fixed axis every rotation commutes, so the quaternion curve
        // must be the Euclidean spline of the angle: the lift is the identity
        // on one-parameter subgroups.
        let axis = [1.0, -2.0, 0.5];
        let keys = [
            (0.0, 0.0),
            (0.5, 40.0),
            (2.0, -25.0),
            (2.25, 70.0),
            (5.0, 10.0),
        ];
        let track = track(
            &keys
                .iter()
                .map(|(time, degrees)| key(*time, [0.0; 3], axis, *degrees))
                .collect::<Vec<Key>>(),
        );
        let times = times(&track);
        let angles = keys
            .iter()
            .map(|(_, degrees)| degrees.to_radians())
            .collect::<Vec<f64>>();
        for step in 0..=100 {
            let time = step as f64 * 0.05;
            let pose = pose(&track, time).expect("a pose");
            let expected = quat(axis, scalar_spline(&times, &angles, time).to_degrees());
            assert!(
                same_rotation(pose.rotation, wxyz(expected), 1.0e-12),
                "t = {time}: {:?} against {:?}",
                pose.rotation,
                wxyz(expected)
            );
            let half = 1.0e-5;
            if near_key(&times, time, 2.0 * half) {
                continue;
            }
            let rate = rate(&track, time).expect("a rate");
            let slope = (scalar_spline(&times, &angles, time + half)
                - scalar_spline(&times, &angles, time - half))
                / (2.0 * half);
            let expected = DVec3::from_array(axis).normalize() * slope;
            assert!(
                close(rate.angular, expected.to_array(), 1.0e-7),
                "t = {time}: {:?} against {expected:?}",
                rate.angular
            );
        }
    }

    #[test]
    fn rotation_matches_the_bezier_product_form() {
        let track = generic();
        let count = track.rotations.times.len();
        for lower in 0..count - 1 {
            for step in 0..=10 {
                let amount = step as f64 / 10.0;
                let time = track.rotations.times[lower]
                    + amount * (track.rotations.times[lower + 1] - track.rotations.times[lower]);
                let pose = pose(&track, time).expect("a pose");
                let expected = bezier_product(&track, lower, lower + 1, amount);
                assert!(
                    same_rotation(pose.rotation, wxyz(expected), 1.0e-12),
                    "segment {lower} at {amount}: {:?} against {:?}",
                    pose.rotation,
                    wxyz(expected)
                );
            }
        }
    }

    #[test]
    fn the_curve_stays_on_the_unit_sphere() {
        let track = generic();
        for step in 0..=500 {
            let time = step as f64 * 0.01;
            let pose = pose(&track, time).expect("a pose");
            let norm = pose.rotation.iter().map(|value| value * value).sum::<f64>();
            assert!((norm - 1.0).abs() < 1.0e-12, "t = {time}: norm {norm}");
        }
    }

    #[test]
    fn velocity_is_continuous_across_every_key() {
        let track = generic();
        let times = times(&track);
        // `1e-9` away from a key the two segments' rates differ by the
        // acceleration times `2e-9`; the rates are well under `1e3`.
        let step = 1.0e-9;
        for index in 1..times.len() - 1 {
            let time = times[index];
            let before = rate(&track, time - step).expect("a rate");
            let after = rate(&track, time + step).expect("a rate");
            assert!(
                close(before.translation, after.translation, 1.0e-5),
                "key {index}: {:?} against {:?}",
                before.translation,
                after.translation
            );
            assert!(
                close(before.angular, after.angular, 1.0e-5),
                "key {index}: {:?} against {:?}",
                before.angular,
                after.angular
            );
        }
    }

    #[test]
    fn the_analytic_rate_is_the_rate_of_the_pose() {
        let track = generic();
        let times = times(&track);
        // A central difference of the pose. The quaternion difference is taken
        // as `Q(t + h) - Q(t - h)` only because the curve is continuous as a
        // quaternion — which is what the sign handling in `quat` buys.
        let half = 1.0e-5;
        for step in 1..500 {
            let time = step as f64 * 0.01;
            if near_key(&times, time, 2.0 * half) {
                continue;
            }
            let rate = rate(&track, time).expect("a rate");
            let before = pose(&track, time - half).expect("a pose");
            let after = pose(&track, time + half).expect("a pose");
            let now = pose(&track, time).expect("a pose");
            let slope =
                |axis: usize| (after.translation[axis] - before.translation[axis]) / (2.0 * half);
            let measured = [slope(0), slope(1), slope(2)];
            assert!(
                close(rate.translation, measured, 1.0e-7),
                "at {time}: {:?} against {measured:?}",
                rate.translation
            );
            let difference =
                |a: [f64; 4], b: [f64; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
            let delta = difference(after.rotation, before.rotation);
            let spin = DQuat::from_xyzw(delta[1], delta[2], delta[3], delta[0]) / (2.0 * half)
                * unit(now.rotation).conjugate();
            let measured = (DVec3::new(spin.x, spin.y, spin.z) * 2.0).to_array();
            assert!(
                close(rate.angular, measured, 1.0e-6),
                "at {time}: {:?} against {measured:?}",
                rate.angular
            );
        }
    }

    #[test]
    fn the_tangent_at_a_key_is_the_chord_through_its_neighbours() {
        let track = generic();
        let times = times(&track);
        let tangent = |index: usize| {
            let span = times[index + 1] - times[index - 1];
            let from = unit(track.rotations.values[index - 1]);
            let mut to = unit(track.rotations.values[index + 1]);
            if from.dot(to) < 0.0 {
                to = -to;
            }
            let relative = from.conjugate() * to;
            let (axis, angle) = relative.to_axis_angle();
            // `to_axis_angle` takes the angle in `0..2π`; `to` is on the near
            // side, so it is at most half a turn.
            assert!(relative.w >= 0.0);
            let half = axis * (angle / 2.0);
            (
                difference(
                    track.translations.values[index - 1],
                    track.translations.values[index + 1],
                    span,
                ),
                (spin(from, half) * (2.0 / span)).to_array(),
            )
        };
        for index in 1..times.len() - 1 {
            let rate = rate(&track, times[index]).expect("a rate");
            let (translation, angular) = tangent(index);
            assert!(
                close(rate.translation, translation, 1.0e-12),
                "key {index}: {:?} against {translation:?}",
                rate.translation
            );
            assert!(
                close(rate.angular, angular, 1.0e-12),
                "key {index}: {:?} against {angular:?}",
                rate.angular
            );
        }
        // The first and last key take the slope of the one segment they have.
        // The rate is read just inside the clip: at either end the component is
        // held, so its rate there is zero.
        let inside = 1.0e-9;
        for (index, other) in [(0, 1), (times.len() - 1, times.len() - 2)] {
            let time = times[index] + (times[other] - times[index]).signum() * inside;
            let rate = rate(&track, time).expect("a rate");
            // The geodesic between the end key and its only neighbour, read
            // from the earlier key to the later one. A geodesic turns at one
            // rate in the parent frame whichever way it is traversed, and so
            // does the line in R³.
            let (from, to) = if index < other {
                (index, other)
            } else {
                (other, index)
            };
            let span = times[to] - times[from];
            let translation = difference(
                track.translations.values[from],
                track.translations.values[to],
                span,
            );
            assert!(
                close(rate.translation, translation, 1.0e-6),
                "key {index}: {:?} against {translation:?}",
                rate.translation
            );
            let from = unit(track.rotations.values[from]);
            let expected = (spin(from, chord(from, unit(track.rotations.values[to])))
                * (2.0 / span))
                .to_array();
            assert!(
                close(rate.angular, expected, 1.0e-6),
                "key {index}: {:?} against {expected:?}",
                rate.angular
            );
        }
    }

    #[test]
    fn a_flipped_key_sign_does_not_change_the_rotation() {
        // `q` and `-q` are the same rotation, and a clip is free to store
        // either. The curve must not take the long way round for it.
        let track = generic();
        let mut flipped = track.clone();
        for (index, value) in flipped.rotations.values.iter_mut().enumerate() {
            if index % 2 == 1 {
                *value = value.map(|value| -value);
            }
        }
        for step in 0..=200 {
            let time = step as f64 * 0.025;
            let expected = pose(&track, time).expect("a pose");
            let pose = pose(&flipped, time).expect("a pose");
            assert!(
                same_rotation(pose.rotation, expected.rotation, 1.0e-12),
                "t = {time}: {:?} against {:?}",
                pose.rotation,
                expected.rotation
            );
            assert!(close(pose.translation, expected.translation, 1.0e-12));
            let flipped_rate = rate(&flipped, time).expect("a rate");
            let expected_rate = rate(&track, time).expect("a rate");
            assert!(close(flipped_rate.angular, expected_rate.angular, 1.0e-12));
        }
    }

    #[test]
    fn the_quaternion_curve_is_continuous_across_a_flipped_key() {
        // The rotation is the same whichever sign a key carries; the quaternion
        // itself is continuous too, so `Q(t + h) - Q(t - h)` is a difference of
        // neighbours rather than of antipodes.
        let track = generic();
        let mut flipped = track.clone();
        flipped.rotations.values[2] = flipped.rotations.values[2].map(|value| -value);
        let half = 1.0e-6;
        let time = flipped.rotations.times[2];
        let before = pose(&flipped, time - half).expect("a pose");
        let after = pose(&flipped, time + half).expect("a pose");
        let gap: f64 = before
            .rotation
            .iter()
            .zip(after.rotation)
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        assert!(gap.sqrt() < 1.0e-3, "the quaternion jumps by {gap}");
    }

    #[test]
    fn outside_the_keys_the_pose_is_held() {
        let track = generic();
        let first = pose_at_key(&track, 0);
        let last = pose_at_key(&track, track.translations.times.len() - 1);
        for time in [-1.0e9, -1.0, 0.0] {
            assert_eq!(pose(&track, time), Some(first), "at {time}");
            assert_eq!(rate(&track, time), Some(JointRate::default()));
        }
        for time in [5.0, 6.0, 1.0e9] {
            assert_eq!(pose(&track, time), Some(last), "at {time}");
            assert_eq!(rate(&track, time), Some(JointRate::default()));
        }
    }

    #[test]
    fn scale_is_linear() {
        let mut keys = [
            key(0.0, [0.0; 3], [0.0, 0.0, 1.0], 0.0),
            key(1.0, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 30.0),
            key(3.0, [2.0, 0.0, 0.0], [0.0, 0.0, 1.0], 60.0),
        ];
        keys[0].scale = [1.0, 2.0, 3.0];
        keys[1].scale = [2.0, 2.0, 1.0];
        keys[2].scale = [-1.0, 0.5, 4.0];
        let track = track(&keys);
        for step in 0..=30 {
            let time = step as f64 * 0.1;
            let pose = pose(&track, time).expect("a pose");
            // Piecewise linear: 1 → 2 over the first second, 2 → -1 after.
            let amount = if time <= 1.0 {
                time
            } else {
                (time - 1.0) / 2.0
            };
            let (from, to) = if time <= 1.0 {
                (keys[0].scale, keys[1].scale)
            } else {
                (keys[1].scale, keys[2].scale)
            };
            for axis in 0..3 {
                let expected = from[axis] + (to[axis] - from[axis]) * amount;
                assert!(
                    (pose.scale[axis] - expected).abs() < 1.0e-12,
                    "at {time}: {} against {expected}",
                    pose.scale[axis]
                );
            }
        }
    }

    #[test]
    fn a_component_without_keys_has_no_pose() {
        let empty = JointTrack::default();
        assert_eq!(pose(&empty, 1.0), None);
        assert_eq!(rate(&empty, 1.0), None);
        // A NaN time is no time at all: the pose is the first key's.
        let track = generic();
        assert_eq!(pose(&track, f64::NAN), Some(pose_at_key(&track, 0)));
    }

    #[test]
    fn keys_sharing_a_time_do_not_divide_by_zero() {
        let track = track(&[
            key(0.0, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0),
            key(0.5, [1.0, 0.5, -0.25], [1.0, 0.0, 0.0], 35.0),
            key(0.5, [1.0, 0.5, -0.25], [1.0, 0.0, 0.0], 35.0),
            key(2.0, [1.5, -1.0, 0.75], [0.0, 1.0, 1.0], -70.0),
        ]);
        let shared = pose(&track, 0.5).expect("a pose");
        assert!(close(shared.translation, [1.0, 0.5, -0.25], 1.0e-12));
        assert!(same_rotation(
            shared.rotation,
            track.rotations.values[1],
            1.0e-12
        ));
        for step in 0..=20 {
            let time = step as f64 * 0.25;
            let pose = pose(&track, time).expect("a pose");
            assert!(
                pose.translation.iter().all(|value| value.is_finite())
                    && pose.rotation.iter().all(|value| value.is_finite()),
                "at {time}: {pose:?}"
            );
        }
    }

    #[test]
    fn a_corrupt_key_rotation_does_not_poison_the_curve() {
        let mut track = generic();
        track.rotations.values[2] = [0.0; 4];
        let pose = pose(&track, 1.0).expect("a pose");
        assert!(pose.rotation.iter().all(|value| value.is_finite()));
        assert!((pose.rotation.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1.0e-12);
    }

    #[test]
    fn a_constant_track_stays_put() {
        let keys = [
            key(0.0, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 45.0),
            key(1.0, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 45.0),
            key(4.0, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 45.0),
        ];
        let track = track(&keys);
        for step in 0..=40 {
            let time = step as f64 * 0.1;
            let pose = pose(&track, time).expect("a pose");
            assert!(close(pose.translation, [1.0, 2.0, 3.0], 1.0e-12));
            assert!(same_rotation(
                pose.rotation,
                track.rotations.values[0],
                1.0e-12
            ));
            let rate = rate(&track, time).expect("a rate");
            assert!(close(rate.translation, [0.0; 3], 1.0e-12));
            assert!(close(rate.angular, [0.0; 3], 1.0e-12));
        }
    }

    #[test]
    fn exp_and_log_round_trip() {
        for omega in [
            DVec3::ZERO,
            DVec3::new(1.0e-12, -2.0e-12, 3.0e-13),
            DVec3::new(0.3, -0.2, 0.7),
            DVec3::new(1.0, 1.0, 1.0) * 0.8,
            DVec3::new(-1.0, 0.2, 0.1) * 1.5,
        ] {
            let back = log(exp(omega));
            assert!(
                (back - omega).length() < 1.0e-12,
                "{omega:?} came back as {back:?}"
            );
        }
        // A quaternion and its negative are one rotation, and log to the same
        // axis and angle.
        let quat = DQuat::from_axis_angle(DVec3::new(0.0, 1.0, 0.0), 3.0);
        assert!((log(quat) - DVec3::new(0.0, 1.5, 0.0)).length() < 1.0e-12);
        assert!((log(-quat) - DVec3::new(0.0, 1.5, 0.0)).length() < 1.0e-12);
    }
}
