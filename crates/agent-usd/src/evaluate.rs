//! Per-frame evaluation. Reads no USD: everything comes from the imported data.

use glam::Mat4;

use crate::math;
use crate::spline;
use crate::{CharacterScene, ComponentTimes, JointPose, SkeletonDef, SkeletonPose};

pub(crate) fn evaluate(scene: &CharacterScene, skeleton: usize, time: f64) -> SkeletonPose {
    evaluate_with(scene, skeleton, time, &|_, time| ComponentTimes::same(time))
}

/// The blend shape weights of the clip `skeleton` is bound to, at `time`, in
/// the clip's own channel order: what a renderer applies to the meshes, each
/// channel on the linear track through its keys. Empty for a skeleton whose
/// clip has no channels.
pub(crate) fn channel_weights(scene: &CharacterScene, skeleton: usize, time: f64) -> Vec<f32> {
    let time = if time.is_finite() { time } else { 0.0 };
    let Some(clip) = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .and_then(|map| scene.clips.get(map.clip))
    else {
        return Vec::new();
    };
    clip.channel_weights
        .iter()
        .map(|keys| spline::weight(keys, time).unwrap_or(0.0))
        .collect()
}

/// [`evaluate`] with every joint's components read at the times `remap` gives
/// for that joint: `remap(joint, time)`. A remap that answers
/// [`ComponentTimes::same`] for every joint is [`evaluate`], bit for bit.
pub(crate) fn evaluate_with<F>(
    scene: &CharacterScene,
    skeleton: usize,
    time: f64,
    remap: &F,
) -> SkeletonPose
where
    F: Fn(usize, f64) -> ComponentTimes + ?Sized,
{
    let Some(definition) = scene.skeletons.get(skeleton) else {
        return SkeletonPose::default();
    };
    let time = if time.is_finite() { time } else { 0.0 };
    let local = local_poses(scene, skeleton, time, remap);
    skin_pose(definition, &local)
}

/// Lift joint-local poses into one frame: the chain composed down the skeleton
/// with its own world transform multiplied in once, and every joint's
/// `world * inverse(bind)` — what the renderer uploads. The steps [`evaluate`]
/// takes after it has read the clip's curves, for a caller that has the poses
/// already.
pub fn skin_pose(definition: &SkeletonDef, local: &[JointPose]) -> SkeletonPose {
    let count = definition.joints.len();
    let local: Vec<JointPose> = (0..count)
        .map(|joint| local.get(joint).copied().unwrap_or(JointPose::IDENTITY))
        .collect();

    // Compose joint-local transforms down the hierarchy. Parents precede their
    // children in UsdSkel's canonical order, so one forward pass is enough.
    let mut chain = vec![Mat4::IDENTITY; count];
    for joint in 0..count {
        let local_matrix = local[joint].matrix();
        chain[joint] = match usize::try_from(definition.parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * local_matrix,
            _ => local_matrix,
        };
    }

    // The skeleton's own world transform multiplies in exactly once, here.
    let world = chain
        .iter()
        .map(|matrix| definition.to_world * *matrix)
        .collect::<Vec<Mat4>>();
    let skinning = (0..count)
        .map(|joint| {
            let bind = definition
                .bind
                .get(joint)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            world[joint] * math::inverse_or_identity(bind)
        })
        .collect::<Vec<Mat4>>();

    SkeletonPose {
        world,
        skinning,
        local,
    }
}

/// The joint-local poses at `time`: the clip's samples where it animates a
/// joint, joined by the spline, and the rest pose everywhere else.
fn local_poses<F>(scene: &CharacterScene, skeleton: usize, time: f64, remap: &F) -> Vec<JointPose>
where
    F: Fn(usize, f64) -> ComponentTimes + ?Sized,
{
    let count = scene.skeletons[skeleton].joints.len();
    (0..count)
        .map(|joint| local_pose(scene, skeleton, joint, time, remap))
        .collect()
}

/// One joint's local pose at `time`: the clip's sample on the spline through
/// its keys where the clip animates the joint, its rest pose everywhere else.
fn local_pose<F>(
    scene: &CharacterScene,
    skeleton: usize,
    joint: usize,
    time: f64,
    remap: &F,
) -> JointPose
where
    F: Fn(usize, f64) -> ComponentTimes + ?Sized,
{
    let definition = &scene.skeletons[skeleton];
    let Some(rest) = definition.rest_local.get(joint) else {
        return JointPose::IDENTITY;
    };
    let rest = math::pose_from_matrix(*rest);
    let Some(map) = scene.clip_maps.get(skeleton).and_then(|map| map.as_ref()) else {
        return rest;
    };
    let Some(slot) = map.joints.get(joint).copied().flatten() else {
        return rest;
    };
    let Some(track) = scene
        .clips
        .get(map.clip)
        .and_then(|clip| clip.tracks.get(slot))
    else {
        return rest;
    };
    let times = remap(joint, time);
    spline::pose_at(track, times.translation, times.rotation, times.scale).unwrap_or(rest)
}

/// The world transform of one joint at `time`: the chain from the skeleton's
/// root down to that joint, lifted by the skeleton's own world transform.
///
/// The matrix `evaluate(skeleton, time).world[joint]` holds, bit for bit — it
/// is composed in the same order — without the joints that are not its
/// ancestors. Sampling one joint's curve along a whole clip asks for this and
/// nothing else.
pub(crate) fn joint_world(
    scene: &CharacterScene,
    skeleton: usize,
    joint: usize,
    time: f64,
) -> Option<Mat4> {
    let definition = scene.skeletons.get(skeleton)?;
    if joint >= definition.joints.len() {
        return None;
    }
    let time = if time.is_finite() { time } else { 0.0 };
    // Up the hierarchy to a root. Parents precede their children, so every
    // step lands on a lower index and the walk ends.
    let mut chain = Vec::new();
    let mut index = joint;
    loop {
        chain.push(index);
        match usize::try_from(definition.parents[index]) {
            Ok(parent) if parent < index => index = parent,
            _ => break,
        }
    }
    let mut chain = chain.into_iter().rev();
    let mut local_to_root = local_pose(scene, skeleton, chain.next()?, time, &SAME).matrix();
    for index in chain {
        local_to_root *= local_pose(scene, skeleton, index, time, &SAME).matrix();
    }
    Some(definition.to_world * local_to_root)
}

/// The remap that reads every component at the clip's own time.
const SAME: fn(usize, f64) -> ComponentTimes = |_, time| ComponentTimes::same(time);

#[cfg(test)]
mod tests {
    use glam::{Mat4, Quat, Vec3};

    use super::*;
    use crate::{ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};

    /// A track whose three components are keyed at the same times: one pose per
    /// time. A clip is free to key each component on its own times; this
    /// fixture keeps them together.
    fn track(times: &[f64], poses: &[JointPose]) -> JointTrack {
        let times = times.to_vec();
        JointTrack {
            translations: Keys {
                times: times.clone(),
                values: poses.iter().map(|pose| pose.translation).collect(),
            },
            rotations: Keys {
                times: times.clone(),
                values: poses.iter().map(|pose| pose.rotation).collect(),
            },
            scales: Keys {
                times,
                values: poses.iter().map(|pose| pose.scale).collect(),
            },
        }
    }

    /// Three joints in a chain, each one unit along +X from its parent, with a
    /// non-identity skeleton world transform.
    fn chain_scene(to_world: Mat4, clip_maps: Vec<Option<ClipJointMap>>) -> CharacterScene {
        CharacterScene {
            skeletons: vec![SkeletonDef {
                path: "/Rig".into(),
                joints: vec!["A".into(), "A/B".into(), "A/B/C".into()],
                parents: vec![-1, 0, 1],
                bind: vec![Mat4::IDENTITY; 3],
                rest_local: vec![
                    Mat4::IDENTITY,
                    Mat4::from_translation(Vec3::X),
                    Mat4::from_translation(Vec3::X),
                ],
                to_world,
                clip: None,
            }],
            clips: Vec::new(),
            meshes: Vec::new(),
            diagnostics: Vec::new(),
            clip_maps,
            authored_layers: Default::default(),
        }
    }

    #[test]
    fn world_transform_applies_once() {
        let pose = Quat::from_axis_angle(Vec3::Z, 8.0f32.to_radians());
        let to_world = Mat4::from_rotation_translation(pose, Vec3::new(-2.37, 12.14, -1.56));
        let scene = chain_scene(to_world, vec![None]);
        let evaluated = scene.evaluate(0, 0.0);

        // Bone lengths survive the ancestor transform.
        let first = evaluated.world[0].w_axis.truncate();
        let second = evaluated.world[1].w_axis.truncate();
        let third = evaluated.world[2].w_axis.truncate();
        assert!((first.distance(second) - 1.0).abs() < 1.0e-5);
        assert!((second.distance(third) - 1.0).abs() < 1.0e-5);

        // And the composition is `to_world * chain`, not `to_world` per level.
        let expected = to_world * Mat4::from_translation(Vec3::X * 2.0);
        let difference = (third - expected.w_axis.truncate()).length();
        assert!(difference < 1.0e-5, "{difference}");
        let double_applied = to_world * (to_world * Mat4::from_translation(Vec3::X * 2.0));
        let wrong = (third - double_applied.w_axis.truncate()).length();
        assert!(
            wrong > 1.0e-3,
            "the old per-level multiply would give {wrong}"
        );
    }

    #[test]
    fn clip_samples_are_interpolated() {
        let mut scene = chain_scene(
            Mat4::IDENTITY,
            vec![Some(ClipJointMap {
                clip: 0,
                joints: vec![None, Some(0), None],
            })],
        );
        let rest = JointPose::IDENTITY;
        let lifted = JointPose {
            translation: [1.0, 0.0, 2.0],
            ..JointPose::IDENTITY
        };
        scene.clips.push(ClipDef {
            path: "/Anim".into(),
            joints: vec!["A/B".into()],
            tracks: vec![track(&[0.0, 10.0], &[rest, lifted])],
            channels: Vec::new(),
            channel_weights: Vec::new(),
            stage_range: None,
        });

        let start = scene.evaluate(0, 0.0);
        assert!((start.world[1].w_axis.truncate() - Vec3::ZERO).length() < 1.0e-5);
        let middle = scene.evaluate(0, 5.0);
        assert!((middle.world[1].w_axis.truncate() - Vec3::new(0.5, 0.0, 1.0)).length() < 1.0e-5);
        let end = scene.evaluate(0, 10.0);
        assert!((end.world[1].w_axis.truncate() - Vec3::new(1.0, 0.0, 2.0)).length() < 1.0e-5);
        // The unanimated joint keeps its rest pose.
        assert!(scene.evaluate(0, 10.0).local[2].translation == [1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_clip_is_joined_by_the_spline() {
        let mut scene = chain_scene(
            Mat4::IDENTITY,
            vec![Some(ClipJointMap {
                clip: 0,
                joints: vec![None, Some(0), None],
            })],
        );
        let quarter = std::f64::consts::FRAC_1_SQRT_2;
        let keys = [
            JointPose::IDENTITY,
            JointPose {
                translation: [1.0, 0.0, 0.0],
                rotation: [quarter, 0.0, 0.0, quarter],
                ..JointPose::IDENTITY
            },
            JointPose {
                translation: [1.0, 2.0, 0.0],
                rotation: [quarter, quarter, 0.0, 0.0],
                ..JointPose::IDENTITY
            },
        ];
        scene.clips.push(ClipDef {
            path: "/Anim".into(),
            joints: vec!["A/B".into()],
            tracks: vec![track(&[0.0, 1.0, 4.0], &keys)],
            channels: Vec::new(),
            channel_weights: Vec::new(),
            stage_range: None,
        });
        let track = &scene.clips[0].tracks[0];
        let times = scene.clips[0].sample_times();

        // `evaluate` joins the keys with the spline. The tangent at the middle
        // key is the slope of the line through the two outer keys,
        // `(1, 2, 0) / 4`, and at the last key the slope of the one segment it
        // has, `(0, 2, 0) / 3`. The segment is three time codes long, so at
        // its midpoint the Hermite cubic is
        // `0.5 · P1 + 0.125 · 3 · m1 + 0.5 · P2 - 0.125 · 3 · m2`.
        let spline = scene.evaluate(0, 2.5);
        let translation = spline.local[1].translation;
        assert!((translation[0] - 1.09375).abs() < 1.0e-9, "{translation:?}");
        assert!((translation[1] - 0.9375).abs() < 1.0e-9, "{translation:?}");
        assert!((translation[2] - 0.0).abs() < 1.0e-9, "{translation:?}");
        let expected = spline::pose(track, 2.5).expect("a pose");
        assert_eq!(spline.local[1].rotation, expected.rotation);
        // The rotation takes the spline too, and not the slerp midpoint.
        let midpoint = math::blend(&keys[1], &keys[2], 0.5);
        let dot: f64 = spline.local[1]
            .rotation
            .iter()
            .zip(midpoint.rotation)
            .map(|(spline, midpoint)| spline * midpoint)
            .sum();
        assert!(
            dot.abs() < 0.999,
            "the spline rotation is the slerp midpoint: {:?}",
            spline.local[1].rotation
        );

        // It goes through the keys themselves.
        for (index, time) in times.iter().enumerate() {
            let pose = scene.evaluate(0, *time);
            assert_eq!(pose.local[1].translation, keys[index].translation);
        }

        // And the chain is composed from whatever the curve gave: `A/B/C` sits
        // one unit along the rotated +X of `A/B`.
        let child = spline.local[1].matrix() * Mat4::from_translation(Vec3::X);
        assert!(
            (spline.world[2] - child)
                .to_cols_array()
                .iter()
                .all(|value| value.abs() < 1.0e-5)
        );
    }

    #[test]
    fn each_component_can_be_read_at_a_time_of_its_own() {
        let mut scene = chain_scene(
            Mat4::IDENTITY,
            vec![Some(ClipJointMap {
                clip: 0,
                joints: vec![None, Some(0), None],
            })],
        );
        let quarter = std::f64::consts::FRAC_1_SQRT_2;
        let keys = [
            JointPose::IDENTITY,
            JointPose {
                translation: [2.0, 0.0, 0.0],
                rotation: [quarter, 0.0, 0.0, quarter],
                ..JointPose::IDENTITY
            },
            JointPose {
                translation: [4.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                ..JointPose::IDENTITY
            },
        ];
        scene.clips.push(ClipDef {
            path: "/Anim".into(),
            joints: vec!["A/B".into()],
            tracks: vec![track(&[0.0, 2.0, 4.0], &keys)],
            channels: Vec::new(),
            channel_weights: Vec::new(),
            stage_range: None,
        });
        let track = &scene.clips[0].tracks[0];

        // The middle joint's rotation is read twice as far along its curve as
        // its translation; nobody else is remapped.
        let remap = |joint: usize, time: f64| {
            if joint == 1 {
                ComponentTimes {
                    translation: time,
                    rotation: time * 2.0,
                    scale: time,
                }
            } else {
                ComponentTimes::same(time)
            }
        };
        let remapped = scene.evaluate_with(0, 1.0, &remap);
        assert_eq!(
            remapped.local[1].translation,
            spline::translation(&track.translations, 1.0).expect("a translation")
        );
        assert_eq!(
            remapped.local[1].rotation,
            spline::rotation(&track.rotations, 2.0).expect("a rotation")
        );
        assert_eq!(remapped.local[1].scale, [1.0, 1.0, 1.0]);
        // The chain below it follows the pose it was given: the child sits one
        // unit along the remapped joint's +X, which by now points along +Y.
        assert_eq!(
            remapped.world[2],
            remapped.world[1] * Mat4::from_translation(Vec3::X)
        );
        // Its own matrix is the two components at their own times: the
        // translation from one, the rotation from two.
        let expected = JointPose {
            translation: spline::translation(&track.translations, 1.0).expect("a translation"),
            rotation: spline::rotation(&track.rotations, 2.0).expect("a rotation"),
            scale: [1.0, 1.0, 1.0],
        }
        .matrix();
        assert!(
            (remapped.world[1] - expected)
                .to_cols_array()
                .iter()
                .all(|value| value.abs() < 1.0e-5)
        );

        // A remap that leaves every time alone is `evaluate`, bit for bit.
        for time in [0.0, 1.0, 2.5, 4.0, 9.0, f64::NAN] {
            assert_eq!(
                scene.evaluate_with(0, time, &|_, time| ComponentTimes::same(time)),
                scene.evaluate(0, time),
                "at {time}"
            );
        }
    }

    #[test]
    fn out_of_range_skeleton_yields_an_empty_pose() {
        let scene = chain_scene(Mat4::IDENTITY, vec![None]);
        let pose = scene.evaluate(7, 0.0);
        assert!(pose.world.is_empty());
        assert!(pose.skinning.is_empty());
    }
}
