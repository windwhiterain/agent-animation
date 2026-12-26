//! Merging two flows into one skeleton, one animation and one scene.

use agent_usd::{
    CharacterScene, ClipDef, ClipJointMap, JointPose, JointTrack, Keys, SkeletonDef, spline,
};
use glam::Mat4;

use crate::animation::Animation;
use crate::graph::Flow;
use crate::rig::Rig;

/// Merge two input flows: the first input's joints first, then the second's.
///
/// Invariants of the merged skeleton and animation:
/// - parents precede their children, so `parents` and `rest_local` compose in
///   one forward pass; the second input's roots get parent `-1`;
/// - the second input's `to_world` (relative to the first's, which the merged
///   skeleton keeps) is folded into its roots' local rest pose and animation
///   tracks, so every joint keeps its world transform;
/// - tracks are concatenated in joint order and the range is the union of the
///   two ranges.
pub(crate) fn merge(first: &Flow, second: &Flow) -> Flow {
    let a = first.rig.skeleton();
    let b = second.rig.skeleton();
    let offset = a.joints.len();
    // `a.to_world * local_a = world_a` and `a.to_world * (fold * local_b) =
    // b.to_world * local_b`, so folding `fold` into B's root locals preserves
    // world positions whatever the two skeletons' `to_world` are.
    let fold = a.to_world.inverse() * b.to_world;

    let mut joints = a.joints.clone();
    joints.extend(b.joints.iter().cloned());
    let mut parents = a.parents.clone();
    let mut rest_local = a.rest_local.clone();
    let mut bind = a.bind.clone();
    for joint in 0..b.joints.len() {
        let parent = b.parents.get(joint).copied().unwrap_or(-1);
        let rest = b.rest_local.get(joint).copied().unwrap_or(Mat4::IDENTITY);
        if parent < 0 {
            parents.push(-1);
            rest_local.push(fold * rest);
        } else {
            parents.push((offset as i32) + parent);
            rest_local.push(rest);
        }
        let bind_matrix = b.bind.get(joint).copied().unwrap_or(Mat4::IDENTITY);
        bind.push(fold * bind_matrix);
    }

    let (channels, channel_tracks, second_channel_sources) = merge_channels(first, second);
    let rig_channels = channels.clone();
    // The aliases of both assets: a name in both is one alias, and the first
    // input's row stands.
    let mut face = first.rig.face().clone();
    face.extend_from(second.rig.face());
    let (animation, range) = merge_animation(
        &first.animation,
        &second.animation,
        b,
        fold,
        channel_tracks.clone(),
        &second_channel_sources,
    );
    let (unplaced, _) = merge_animation(
        &first.unplaced,
        &second.unplaced,
        b,
        fold,
        channel_tracks,
        &second_channel_sources,
    );
    let mut controllers = first.controllers.clone();
    controllers.extend(&second.controllers);
    let mut parts = first.parts.clone();
    for part in &second.parts {
        parts.push(crate::part::Part {
            id: part.id.clone(),
            asset: part.asset.clone(),
            skeleton: part.skeleton.clone(),
            joint_offset: offset + part.joint_offset,
            joint_count: part.joint_count,
            fold: fold * part.fold,
            channels: part.channels.clone(),
        });
    }

    let clip_path = "/Merged/Anim".to_owned();
    let merged_def = SkeletonDef {
        path: format!("{}+{}", a.path, b.path),
        joints,
        parents,
        bind,
        rest_local,
        to_world: a.to_world,
        clip: Some(clip_path.clone()),
    };
    let count = merged_def.joints.len();
    let clip = ClipDef {
        path: clip_path,
        joints: merged_def.joints.clone(),
        tracks: animation.tracks().to_vec(),
        channels: channels.clone(),
        channel_weights: animation.channel_tracks().to_vec(),
        stage_range: range,
    };
    let mut diagnostics = first.scene.diagnostics.clone();
    diagnostics.extend(second.scene.diagnostics.iter().cloned());
    // The first input's meshes as they were, plus the second's meshes bound to
    // its selected skeleton, re-bound to the merged skeleton: their joint
    // indices shift by the second part's offset and their `geom_bind` folds
    // into the merged skeleton frame.
    let mut meshes = first.scene.meshes.clone();
    for mesh in &second.scene.meshes {
        if mesh.skin.skeleton != second.skeleton {
            continue;
        }
        let fits = mesh.skin.joint_indices.iter().all(|joint| {
            let shifted = *joint as usize + offset;
            shifted < count && shifted < agent_usd::MAX_JOINTS
        });
        if !fits {
            continue;
        }
        let mut copy = mesh.clone();
        copy.skin.skeleton = 0;
        copy.skin.geom_bind = fold * copy.skin.geom_bind;
        for joint in &mut copy.skin.joint_indices {
            *joint = (*joint as usize + offset) as u16;
        }
        meshes.push(copy);
    }
    let scene = CharacterScene {
        skeletons: vec![merged_def.clone()],
        clips: vec![clip],
        meshes,
        diagnostics,
        clip_maps: vec![Some(ClipJointMap {
            clip: 0,
            joints: (0..count).map(Some).collect(),
        })],
        authored_layers: Default::default(),
    };

    let rig = Rig::new(merged_def, first.rig.axes().clone())
        .with_channels(rig_channels)
        .with_face(face)
        .with_parts(&parts);
    Flow {
        scene: std::rc::Rc::new(scene),
        skeleton: 0,
        rig,
        animation,
        unplaced,
        controllers,
        parts,
        span: None,
    }
}

fn merge_animation(
    first: &Animation,
    second: &Animation,
    b: &SkeletonDef,
    fold: Mat4,
    channels: Vec<Keys<f32>>,
    second_channel_sources: &[usize],
) -> (Animation, Option<(f64, f64)>) {
    let mut tracks = first.tracks().to_vec();
    let mut meta = crate::animation::AnimationMeta::default();
    meta.time_curves
        .extend(first.meta.time_curves.iter().cloned());
    meta.origins.extend(first.meta.origins.iter().copied());
    for (local, track) in second.tracks().iter().enumerate() {
        let is_root = b.parents.get(local).copied().unwrap_or(-1) < 0;
        if is_root && fold != Mat4::IDENTITY {
            tracks.push(fold_track(track, fold));
        } else {
            tracks.push(track.clone());
        }
        meta.time_curves.push(
            second
                .meta
                .time_curves
                .get(local)
                .cloned()
                .unwrap_or_default(),
        );
        meta.origins
            .push(second.meta.origins.get(local).copied().unwrap_or_default());
    }
    meta.channel_time_curves
        .extend(first.meta.channel_time_curves.iter().cloned());
    meta.channel_origins
        .extend(first.meta.channel_origins.iter().copied());
    for &source in second_channel_sources {
        meta.channel_time_curves.push(
            second
                .meta
                .channel_time_curves
                .get(source)
                .cloned()
                .unwrap_or_default(),
        );
        meta.channel_origins.push(
            second
                .meta
                .channel_origins
                .get(source)
                .copied()
                .unwrap_or_default(),
        );
    }
    let range = union_range(first.range(), second.range());
    (Animation::from_parts(tracks, channels, range, meta), range)
}

/// The two inputs' blend shape channels in one list: the first's in order,
/// then whichever of the second's it does not already speak. Returns also the
/// second-flow channel indices appended after the first's.
fn merge_channels(first: &Flow, second: &Flow) -> (Vec<String>, Vec<Keys<f32>>, Vec<usize>) {
    let mut names: Vec<String> = first.rig.channels().to_vec();
    let mut tracks: Vec<Keys<f32>> = first.animation.channel_tracks().to_vec();
    let mut second_sources = Vec::new();
    tracks.resize(names.len(), Keys::constant(0.0));
    for (index, name) in second.rig.channels().iter().enumerate() {
        if names.iter().any(|channel| channel == name) {
            continue;
        }
        names.push(name.clone());
        tracks.push(
            second
                .animation
                .channel_tracks()
                .get(index)
                .cloned()
                .unwrap_or_else(|| Keys::constant(0.0)),
        );
        second_sources.push(index);
    }
    (names, tracks, second_sources)
}

/// Fold a left-multiplied world transform into a root joint's local track.
pub(crate) fn fold_track(track: &JointTrack, fold: Mat4) -> JointTrack {
    let mut times: Vec<f64> = Vec::new();
    times.extend_from_slice(&track.translations.times);
    times.extend_from_slice(&track.rotations.times);
    times.extend_from_slice(&track.scales.times);
    times.sort_by(f64::total_cmp);
    times.dedup_by(|left, right| (*left - *right).abs() <= 1.0e-9);
    let mut out = JointTrack::default();
    for time in times {
        let pose = spline::pose(track, time).unwrap_or(JointPose::IDENTITY);
        let folded = JointPose::from_matrix(fold * pose.matrix());
        out.translations.insert(time, folded.translation);
        out.rotations.insert(time, folded.rotation);
        out.scales.insert(time, folded.scale);
    }
    out
}

fn union_range(first: Option<(f64, f64)>, second: Option<(f64, f64)>) -> Option<(f64, f64)> {
    match (first, second) {
        (Some((a0, a1)), Some((b0, b1))) => Some((a0.min(b0), a1.max(b1))),
        (Some(range), None) | (None, Some(range)) => Some(range),
        (None, None) => None,
    }
}
