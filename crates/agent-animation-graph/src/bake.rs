//! Write a composed animation into the USD clip it came from.

use std::collections::BTreeMap;

use agent_usd::{CharacterScene, Components, ImportError, Stage};

use crate::animation::Animation;
use crate::rig::Rig;

/// What a bake wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakeReport {
    /// How many times were keyed.
    pub times: usize,
    /// How many joint keys were authored: one component of one joint at one
    /// time is one key.
    pub keys: usize,
    /// How many blend shape channel keys were authored: one channel's weight
    /// at one time is one key.
    pub channel_keys: usize,
    /// Joints the animation keys but the clip does not list, and so could not
    /// be written.
    pub skipped: Vec<String>,
    /// Blend shape channels the animation keys but the clip does not speak,
    /// and so could not be written.
    pub skipped_channels: Vec<String>,
}

/// Author every key the animation holds into the clip `skeleton` is bound to.
///
/// At each key time, every component a joint has a key at is authored there
/// with the value the animation has — through
/// [`CharacterScene::set_key_components`], which writes the key whether or not
/// the clip's curve already passes through that value. A key is a point the
/// curve is made to pass through: leaving one out because the value is the
/// same would let the curve interpolate across a still stretch from the keys
/// that move on either side of it. A joint the clip does not list cannot be
/// keyed; it is reported, not written.
pub fn bake(
    scene: &mut CharacterScene,
    stage: &Stage,
    skeleton: usize,
    rig: &Rig,
    animation: &Animation,
) -> Result<BakeReport, ImportError> {
    let definition = scene
        .skeletons
        .get(skeleton)
        .ok_or(ImportError::SkeletonIndex(skeleton))?
        .clone();
    let names = definition.joints.clone();
    let animated = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .map(|map| {
            (0..names.len())
                .map(|joint| map.joints.get(joint).is_some_and(Option::is_some))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut report = BakeReport::default();
    // A time keyed by both a joint and a channel is one time.
    let mut times: Vec<f64> = Vec::new();
    for time in animation.key_times() {
        let mut updates = BTreeMap::new();
        let mut keyed = Vec::new();
        for joint in animation.keyed_joints(time) {
            // The animation may belong to a merged rig with more joints than
            // the target skeleton (or in another order). Match by name where
            // the index does not line up, and report joints the target
            // skeleton or its clip does not have rather than panicking.
            let target_joint = match names.get(joint) {
                Some(name) if rig.skeleton().joints.get(joint) == Some(name) => joint,
                _ => {
                    let rig_name = rig.name(joint);
                    match definition.joint_index(rig_name) {
                        Some(target) if animated.get(target).copied().unwrap_or(false) => {
                            let Some(name) = names.get(target) else {
                                continue;
                            };
                            keyed.push(animation.keyed_components(joint, time));
                            updates.insert(name.clone(), animation.local(rig, joint, time));
                            continue;
                        }
                        _ => {
                            report.skipped.push(rig_name.to_owned());
                            continue;
                        }
                    }
                }
            };
            if !animated.get(target_joint).copied().unwrap_or(false) {
                report.skipped.push(rig.name(joint).to_owned());
                continue;
            }
            let Some(name) = names.get(target_joint) else {
                continue;
            };
            keyed.push(animation.keyed_components(joint, time));
            updates.insert(name.clone(), animation.local(rig, joint, time));
        }
        if updates.is_empty() {
            continue;
        }
        let mut authored = false;
        for components in [
            Components::TRANSLATION,
            Components::ROTATION,
            Components::SCALE,
        ] {
            let count = keyed
                .iter()
                .filter(|keyed| shares(**keyed, components))
                .count();
            if count == 0 {
                continue;
            }
            scene.set_key_components(stage, skeleton, time, &updates, components)?;
            report.keys += count;
            authored = true;
        }
        if authored {
            note_time(&mut times, time);
        }
    }
    // Blend shape weights. A clip stores every channel's weight in one array,
    // so a key at a time is the whole array: each time some channel is keyed
    // there is one write, with those channels at the values the animation has.
    // A channel the target clip does not speak cannot be keyed; it is
    // reported, not written.
    let clip_channels: Vec<String> = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .and_then(|map| scene.clips.get(map.clip))
        .map(|clip| clip.channels.clone())
        .unwrap_or_default();
    for time in animation.key_times() {
        let mut updates = BTreeMap::new();
        for (channel, keys) in animation.channel_tracks().iter().enumerate() {
            if !keys
                .times
                .iter()
                .any(|sample| (*sample - time).abs() <= 1.0e-9)
            {
                continue;
            }
            let name = rig.channel_name(channel);
            if !clip_channels.iter().any(|channel| channel == name) {
                report.skipped_channels.push(name.to_owned());
                continue;
            }
            updates.insert(name.to_owned(), animation.channel(channel, time));
        }
        if updates.is_empty() {
            continue;
        }
        report.channel_keys += updates.len();
        scene.set_channel_weights(stage, skeleton, time, &updates)?;
        note_time(&mut times, time);
    }
    report.times = times.len();
    report.skipped.sort();
    report.skipped.dedup();
    report.skipped_channels.sort();
    report.skipped_channels.dedup();
    Ok(report)
}

/// Add a time to a list of distinct keyed times: the same time keyed by a
/// joint and by a channel is one time.
fn note_time(times: &mut Vec<f64>, time: f64) {
    if !times.iter().any(|seen| (*seen - time).abs() <= 1.0e-9) {
        times.push(time);
    }
}

/// Whether a joint's keyed components include one of the components a write
/// names.
fn shares(keyed: Components, components: Components) -> bool {
    (components.translation && keyed.translation)
        || (components.rotation && keyed.rotation)
        || (components.scale && keyed.scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Animation;
    use crate::delta::Delta;
    use crate::rig::Rig;
    use agent_animation::MainAxes;
    use agent_usd::CharacterScene;

    fn fixture() -> (std::path::PathBuf, CharacterScene, agent_usd::Stage) {
        let directory =
            std::env::temp_dir().join(format!("agent-animation-graph-bake-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("skin_character.usda");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        std::fs::copy(&source, &target).expect("copy the asset");
        let stage = agent_usd::Stage::open(&target).expect("open the copy");
        let scene = CharacterScene::import(&stage).expect("import the copy");
        (directory, scene, stage)
    }

    /// The clip keys `Root/Bone`'s rotation at 0 and 10. A graph that holds
    /// the joint still from 10 on keys 12 and 14 with the value it already has
    /// at 10: every one of those keys is written, and nothing else is — the
    /// translation, which the graph did not key there, keeps its two keys.
    #[test]
    fn a_bake_writes_every_key_the_animation_holds_across_a_still_stretch() {
        let (directory, mut scene, stage) = fixture();
        let rig = Rig::new(scene.skeletons[0].clone(), MainAxes::default());
        let mut animation = Animation::of(&scene, 0);
        let turn = [0.5f64.sqrt(), 0.0, 0.0, 0.5f64.sqrt()];
        let mut delta = Delta::new();
        for time in [10.0, 12.0, 14.0] {
            delta.key_rotation(1, time, turn);
        }
        animation.apply(&delta);
        assert_eq!(animation.key_times(), vec![0.0, 10.0, 12.0, 14.0]);

        let report = bake(&mut scene, &stage, 0, &rig, &animation).expect("bake");
        // Translation keys: both joints at 0 and 10, four. Rotation keys:
        // both joints at 0 and 10, the one joint at 12 and 14, six. Scale has
        // no keys and writes none.
        assert_eq!(report.times, 4);
        assert_eq!(report.keys, 4 + 6);
        assert!(report.skipped.is_empty());
        let track = &scene.clips[0].tracks[1];
        assert_eq!(track.rotations.times, vec![0.0, 10.0, 12.0, 14.0]);
        assert_eq!(track.translations.times, vec![0.0, 10.0]);
        for value in &track.rotations.values[1..] {
            assert!(
                (value[0] - turn[0]).abs() < 1.0e-9 && value[3] == turn[3],
                "{value:?}"
            );
        }
        scene.save(&stage).expect("save");

        // Re-opened, the file holds the same keys.
        let stage = agent_usd::Stage::open(stage.source()).expect("reopen");
        let scene = CharacterScene::import(&stage).expect("re-import");
        let track = &scene.clips[0].tracks[1];
        assert_eq!(track.rotations.times, vec![0.0, 10.0, 12.0, 14.0]);
        assert_eq!(track.translations.times, vec![0.0, 10.0]);
        let reopened = Animation::of(&scene, 0);
        for time in [10.0, 12.0, 14.0] {
            let rotation = reopened.local(&rig, 1, time).rotation;
            assert!(
                (rotation[0] - turn[0]).abs() < 1.0e-5 && rotation[3] == turn[3],
                "at {time}: {rotation:?}"
            );
        }
        // Between the keys the file plays the curve the animation plays — the
        // spline through the same keys, overshoot and all — where a clip
        // without the key at 14 would have held the key at 12 and curved
        // differently into it.
        for time in [0.0, 5.0, 10.0, 11.0, 12.0, 13.0, 14.0] {
            let (left, right) = (
                reopened.local(&rig, 1, time).rotation,
                animation.local(&rig, 1, time).rotation,
            );
            assert!(
                left.iter()
                    .zip(right)
                    .all(|(left, right)| (left - right).abs() < 1.0e-5),
                "at {time}: {left:?} against {right:?}"
            );
        }

        std::fs::remove_dir_all(&directory).ok();
    }
}
