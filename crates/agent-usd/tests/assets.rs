//! Import and evaluation against the two example assets.
//!
//! `openusd`'s stage is `Rc`-backed and so is `!Send`, which rules out caching
//! one in a `static`. What gets cached here is the imported scene — plain data —
//! and the stage is dropped as soon as import returns, which is the property the
//! design asks for anyway: USD is read once.
//!
//! The figures quoted in assertions (`0.31`, `2.90`) come from the design
//! document, where they were written to two decimals; they are checked at
//! `1e-2`. The structural claims they stand for — a joint's distance to its
//! parent equals the length of its local translation, whatever the skeleton's
//! world transform is — are checked everywhere at `1e-3`.

use std::path::PathBuf;
use std::sync::OnceLock;

use agent_usd::spline;
use agent_usd::{
    CharacterScene, Components, Diagnostic, Interpolation, JointPose, MAX_INFLUENCES, SkinDef,
    SkinningMethod, Stage,
};
use glam::{Mat4, Vec3};

const SKIN_CHARACTER: &str = "skin_character.usda";
const HUMAN_FEMALE: &str = "HumanFemale.walk.usdc";

fn example(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn import(name: &str) -> CharacterScene {
    let stage = Stage::open(example(name)).unwrap_or_else(|error| panic!("open {name}: {error}"));
    CharacterScene::import(&stage).unwrap_or_else(|error| panic!("import {name}: {error}"))
}

fn skin_character() -> &'static CharacterScene {
    static ONCE: OnceLock<CharacterScene> = OnceLock::new();
    ONCE.get_or_init(|| import(SKIN_CHARACTER))
}

fn human_female() -> &'static CharacterScene {
    static ONCE: OnceLock<CharacterScene> = OnceLock::new();
    ONCE.get_or_init(|| import(HUMAN_FEMALE))
}

fn position(matrix: Mat4) -> Vec3 {
    matrix.w_axis.truncate()
}

fn mesh_with(scene: &CharacterScene, suffix: &str) -> usize {
    scene
        .meshes
        .iter()
        .position(|mesh| mesh.path.ends_with(suffix))
        .unwrap_or_else(|| panic!("no mesh ending with {suffix}"))
}

/// Every row's weights must sum to one, and every index must be a joint of the
/// skeleton the skin binds.
fn assert_skin_is_sane(skin: &SkinDef, joints: usize) {
    assert!(skin.influences <= MAX_INFLUENCES);
    assert_eq!(
        skin.joint_indices.len(),
        skin.rows() * skin.influences as usize,
        "index count does not fill its rows"
    );
    assert_eq!(skin.joint_indices.len(), skin.joint_weights.len());
    for (row, weights) in skin
        .joint_weights
        .chunks_exact(skin.influences as usize)
        .enumerate()
    {
        let sum: f32 = weights.iter().sum();
        assert!((sum - 1.0).abs() < 1.0e-5, "row {row} sums to {sum}");
    }
    for index in &skin.joint_indices {
        assert!(
            (*index as usize) < joints,
            "joint index {index} outside the {joints}-joint skeleton"
        );
    }
    assert!(matches!(
        skin.method,
        SkinningMethod::ClassicLinear | SkinningMethod::DualQuaternion
    ));
}

// --- examples/skin_character.usda -----------------------------------------

#[test]
fn skin_character_imports_one_skeleton_and_one_mesh() {
    let scene = skin_character();
    assert_eq!(scene.skeletons.len(), 1, "one skeleton");
    assert_eq!(scene.clips.len(), 1, "one clip");
    assert_eq!(scene.meshes.len(), 1, "one mesh");

    let skeleton = &scene.skeletons[0];
    assert_eq!(skeleton.path, "/Character/Rig");
    assert_eq!(skeleton.joints, vec!["Root", "Root/Bone"]);
    assert_eq!(skeleton.parents, vec![-1, 0]);
    assert_eq!(skeleton.joint_count(), 2);
    assert_eq!(skeleton.to_world, Mat4::IDENTITY, "no ancestor transform");

    let clip = &scene.clips[0];
    assert_eq!(clip.path, "/Character/Anim");
    assert_eq!(clip.sample_times(), vec![0.0, 10.0]);
    assert_eq!(clip.tracks.len(), 2);
    // `translations` and `rotations` are sampled twice; `scales` is one array
    // with no times at all.
    assert_eq!(clip.tracks[0].translations.times, vec![0.0, 10.0]);
    assert_eq!(clip.tracks[0].rotations.times, vec![0.0, 10.0]);
    assert!(clip.tracks[0].scales.times.is_empty());
    assert_eq!(clip.tracks[0].scales.values, vec![[1.0, 1.0, 1.0]]);

    let mesh = &scene.meshes[0];
    assert_eq!(mesh.path, "/Character/Body");
    assert_eq!(mesh.positions.len(), 8);
    // Six quads, fan-triangulated into twelve triangles.
    assert_eq!(mesh.indices.len(), 36);
    assert_eq!(mesh.skin.influences, 2);
    assert_eq!(mesh.skin.interpolation, Interpolation::Vertex);
    assert_eq!(mesh.skin.rows(), 8);
    assert_eq!(mesh.skin.geom_bind, Mat4::IDENTITY);
    assert_skin_is_sane(&mesh.skin, 2);
}

#[test]
fn skin_character_evaluates_the_authored_poses() {
    let scene = skin_character();
    let skeleton = &scene.skeletons[0];

    // t = 0: the clip's rotations are identity, `Root/Bone` is one unit up.
    let start = scene.evaluate(0, 0.0);
    assert_eq!(start.world.len(), 2);
    assert!((position(start.world[0]) - Vec3::ZERO).length() < 1.0e-6);
    assert!((position(start.world[1]) - Vec3::Z).length() < 1.0e-6);
    // The bind pose is the t = 0 pose, so the skinning transforms are identity.
    for skinning in &start.skinning {
        assert!(
            (*skinning - Mat4::IDENTITY)
                .to_cols_array()
                .iter()
                .all(|value| value.abs() < 1.0e-6)
        );
    }

    // t = 10: `quatf` (w=0, x=0, y=0.70710678, z=0.70710678) is a half turn
    // about (0, 1, 1)/sqrt(2); the translation stays (0, 0, 1).
    let end = scene.evaluate(0, 10.0);
    let bone = end.world[1];
    assert!((position(bone) - Vec3::Z).length() < 1.0e-5);
    assert!((bone.transform_vector3(Vec3::X) - Vec3::new(-1.0, 0.0, 0.0)).length() < 1.0e-5);
    assert!((bone.transform_vector3(Vec3::Y) - Vec3::Z).length() < 1.0e-5);
    assert!((bone.transform_vector3(Vec3::Z) - Vec3::Y).length() < 1.0e-5);
    // The root is untouched by the clip.
    assert!(
        (end.world[0] - Mat4::IDENTITY)
            .to_cols_array()
            .iter()
            .all(|value| value.abs() < 1.0e-6)
    );

    // The authored local pose is what the clip's samples say.
    let animated = end.local[1];
    assert!((animated.rotation[0] - 0.0).abs() < 1.0e-6);
    assert!((animated.rotation[1] - 0.0).abs() < 1.0e-6);
    assert!((animated.rotation[2] - 0.70710678f64).abs() < 1.0e-6);
    assert!((animated.rotation[3] - 0.70710678f64).abs() < 1.0e-6);
    assert_eq!(animated.translation, [0.0, 0.0, 1.0]);
    assert_eq!(animated.scale, [1.0, 1.0, 1.0]);
    let _ = skeleton;
}

#[test]
fn skin_character_reports_its_lossy_bits() {
    let scene = skin_character();
    // No normals authored, no geomBindTransform authored: both are visible.
    assert!(scene.diagnostics.contains(&Diagnostic::NormalsComputed {
        path: "/Character/Body".into()
    }));
    assert!(scene.diagnostics.contains(&Diagnostic::GeomBindMissing {
        path: "/Character/Body".into()
    }));
    assert_eq!(scene.diagnostics.len(), 2, "{:?}", scene.diagnostics);
}

// --- examples/HumanFemale.walk.usdc ---------------------------------------

#[test]
fn human_female_imports_the_whole_character() {
    let scene = human_female();
    assert_eq!(scene.skeletons.len(), 1, "one skeleton");
    assert_eq!(scene.skeletons[0].joint_count(), 66, "66 joints");
    assert_eq!(scene.clips.len(), 1, "one clip");
    assert_eq!(scene.clips[0].joints.len(), 109, "109 animated joints");
    assert_eq!(scene.meshes.len(), 89, "89 skinned meshes");
    // Every mesh ended up bound to the only skeleton, so none were dropped
    // for a missing binding.
    assert!(scene.meshes.iter().all(|mesh| mesh.skin.skeleton == 0));
    // The skeleton sits under a transformed group; that transform is kept.
    let to_world = scene.skeletons[0].to_world;
    assert!(
        (to_world.w_axis.truncate() - Vec3::new(-2.3703802, 12.143153, -1.5568557)).length()
            < 1.0e-4
    );
    assert!(
        (to_world - Mat4::IDENTITY)
            .to_cols_array()
            .iter()
            .any(|value| value.abs() > 1.0e-3),
        "the group transform is not the identity"
    );
}

#[test]
fn human_female_bone_lengths_survive_the_skeleton_transform() {
    let scene = human_female();
    let skeleton = &scene.skeletons[0];
    let pose = scene.evaluate(0, 0.0);
    assert_eq!(pose.world.len(), 66);
    assert_eq!(pose.skinning.len(), 66);

    // A joint's offset from its parent is `chain[parent] * localTranslation`, so
    // its length is the length of the local translation as long as the parent
    // chain is rigid. With the world transform applied once per hierarchy level
    // instead of once per pose, the parent chain accumulates extra rotations and
    // the bone lengths drift.
    let map = scene.clip_maps[0]
        .as_ref()
        .expect("the skeleton has a clip");
    let clip = &scene.clips[map.clip];
    let mut worst = 0.0f32;
    for joint in 0..skeleton.joint_count() {
        let parent = skeleton.parents[joint];
        if parent < 0 {
            continue;
        }
        let local = match map.joints[joint] {
            Some(slot) => JointPose {
                translation: clip.tracks[slot].translations.values[0],
                ..JointPose::IDENTITY
            },
            None => JointPose {
                translation: skeleton.rest_local[joint]
                    .w_axis
                    .truncate()
                    .as_dvec3()
                    .to_array(),
                ..JointPose::IDENTITY
            },
        };
        let expected = (local.translation[0].powi(2)
            + local.translation[1].powi(2)
            + local.translation[2].powi(2))
        .sqrt() as f32;
        let measured = position(pose.world[joint]).distance(position(pose.world[parent as usize]));
        let error = (measured - expected).abs();
        assert!(
            error < 1.0e-3,
            "{}: measured {measured} against {} ({error})",
            skeleton.joints[joint],
            expected
        );
        worst = worst.max(error);
    }
    assert!(worst < 1.0e-3);

    // The two lengths the design quotes, to the precision it quotes them.
    let torso = skeleton.joint_index("Torso").expect("Torso");
    let torso_parent = skeleton.parents[torso];
    let torso_length =
        position(pose.world[torso]).distance(position(pose.world[torso_parent as usize]));
    assert!(
        (torso_length - 0.31).abs() < 1.0e-2,
        "Torso is {torso_length}"
    );
    assert!(
        torso_length > 0.30 && torso_length < 0.32,
        "Torso is {torso_length}"
    );

    let finger = skeleton.joint_index("LIndexMid").expect("LIndexMid");
    let finger_parent = skeleton.parents[finger];
    let finger_length =
        position(pose.world[finger]).distance(position(pose.world[finger_parent as usize]));
    assert!(
        (finger_length - 2.90).abs() < 1.0e-2,
        "LIndexMid is {finger_length}"
    );
    assert!(
        finger_length > 2.89 && finger_length < 2.91,
        "LIndexMid is {finger_length}"
    );

    // And the old arithmetic would not produce these numbers: repeat the world
    // transform per level and watch a bone length drift by more than a unit.
    let mut naive = vec![Mat4::IDENTITY; skeleton.joint_count()];
    for joint in 0..skeleton.joint_count() {
        let parent = skeleton.parents[joint];
        let local = pose.local[joint].matrix();
        let composed = if parent < 0 {
            local
        } else {
            naive[parent as usize] * local
        };
        naive[joint] = skeleton.to_world * composed;
    }
    let mut worst_naive = 0.0f32;
    for joint in 0..skeleton.joint_count() {
        let parent = skeleton.parents[joint];
        if parent < 0 {
            continue;
        }
        let naive_length = position(naive[joint]).distance(position(naive[parent as usize]));
        worst_naive = worst_naive.max(
            (naive_length
                - position(pose.world[joint]).distance(position(pose.world[parent as usize])))
            .abs(),
        );
    }
    assert!(
        worst_naive > 1.0,
        "the repeated-transform bug would shift a bone by {worst_naive}"
    );
}

#[test]
fn human_female_keeps_ten_influences_per_vertex() {
    let scene = human_female();
    let joints = scene.skeletons[0].joint_count();
    let body = mesh_with(scene, "/Body_sbdv");
    let skin = &scene.meshes[body].skin;

    assert_eq!(
        skin.influences, 10,
        "the body mesh keeps all ten influences"
    );
    assert_eq!(skin.truncated, None);
    assert_eq!(skin.interpolation, Interpolation::Vertex);
    assert_eq!(skin.rows(), scene.meshes[body].positions.len());
    assert_skin_is_sane(skin, joints);

    // Nothing was dropped for having too many influences, and nothing was
    // dropped at all: 89 meshes in, 89 meshes out.
    assert!(
        !scene
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic, Diagnostic::InfluenceTruncated { .. })),
        "no mesh should have been truncated"
    );
    assert!(!scene.diagnostics.iter().any(|diagnostic| matches!(
        diagnostic,
        Diagnostic::MeshSkipped { .. } | Diagnostic::MeshNotSkinned { .. }
    )));
    for mesh in &scene.meshes {
        assert!(
            mesh.skin.influences <= MAX_INFLUENCES && mesh.skin.influences >= 1,
            "{} has {} influences",
            mesh.path,
            mesh.skin.influences
        );
        assert_skin_is_sane(&mesh.skin, joints);
    }
}

#[test]
fn human_female_geom_bind_transform_is_read_from_the_primvar() {
    let scene = human_female();
    let shoe = mesh_with(scene, "/LShoe/Body/ShoeBody_sbdv");
    let geom_bind = scene.meshes[shoe].skin.geom_bind;
    let (scale, _, translation) = geom_bind.to_scale_rotation_translation();
    assert!(
        (scale.x - 0.69).abs() < 1.0e-3
            && (scale.y - 0.69).abs() < 1.0e-3
            && (scale.z - 0.69).abs() < 1.0e-3,
        "scale {scale:?}"
    );
    assert!(
        scale.x < 0.7,
        "an identity geomBindTransform would leave the scale at 1"
    );
    assert!((translation.x).abs() < 1.0e-4);
    assert!((translation.y).abs() < 1.0e-4);
    assert!(
        (translation.z - (-1.473)).abs() < 1.0e-3,
        "z {translation:?}"
    );
}

#[test]
fn human_female_reports_every_lossy_bit() {
    let scene = human_female();

    // The clip speaks 536 blend shape channels and weights them once, at 101:
    // the expression the asset rests in, not zeros.
    let clip = &scene.clips[0];
    assert_eq!(clip.channels.len(), 536);
    assert_eq!(clip.channel_weights.len(), 536);
    assert!(
        clip.channels
            .iter()
            .any(|channel| channel == "HumanFemale:Anim:Face:Mouth:JawDrop"),
        "the channels are the face rig's own names"
    );
    assert_eq!(clip.channel_weights[0].times, vec![101.0]);
    let resting = (0..clip.channels.len())
        .filter(|channel| clip.rest_weight(*channel) != 0.0)
        .count();
    assert_eq!(resting, 59, "59 channels carry a rest weight");

    // 28 meshes point at blend shape targets; the body's are 342 of them.
    let meshes = scene
        .meshes
        .iter()
        .filter(|mesh| !mesh.blend_shapes.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 28, "the body and 27 face meshes");
    let body = meshes
        .iter()
        .find(|mesh| mesh.path.ends_with("/Body_sbdv"))
        .expect("the body mesh carries blend shapes");
    assert_eq!(body.blend_shapes.len(), 342, "342 targets on the body mesh");
    let total: usize = scene
        .meshes
        .iter()
        .map(|mesh| mesh.blend_shapes.len())
        .sum();
    assert_eq!(total, 1229, "1229 targets over the 28 meshes");
    let offsets: usize = scene
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter())
        .map(|shape| shape.offsets.len())
        .sum();
    assert_eq!(offsets, 515_298, "515298 point displacements");

    // Each target names a channel the clip has — by name, since a mesh's
    // list is one order and the clip's is another — and its two arrays line
    // up, moving only points the mesh has.
    for mesh in &scene.meshes {
        for shape in &mesh.blend_shapes {
            assert!(
                clip.channel_index(&shape.channel).is_some(),
                "{} names {} which the clip does not have",
                mesh.path,
                shape.channel
            );
            assert_eq!(shape.point_indices.len(), shape.offsets.len());
            assert!(shape
                .point_indices
                .iter()
                .all(|index| (*index as usize) < mesh.positions.len()));
        }
    }
    let body_first = body.blend_shapes[0].channel.clone();
    assert_ne!(
        clip.channel_index(&body_first),
        Some(0),
        "the body's first channel is not the clip's first"
    );

    // The asset authors no normals at all, so every mesh had them computed.
    let computed = scene
        .diagnostics
        .iter()
        .filter(|diagnostic| matches!(diagnostic, Diagnostic::NormalsComputed { .. }))
        .count();
    assert_eq!(
        computed,
        scene.meshes.len(),
        "every mesh had normals computed"
    );
    assert!(scene.meshes.iter().all(
        |mesh| mesh.normals.as_ref().map(|normals| normals.len()) == Some(mesh.positions.len())
    ));

    // Nothing was skipped, and no mesh fell back to a guessed skeleton.
    for diagnostic in &scene.diagnostics {
        assert!(
            !matches!(
                diagnostic,
                Diagnostic::MeshSkipped { .. }
                    | Diagnostic::MeshNotSkinned { .. }
                    | Diagnostic::SkeletonSkipped { .. }
                    | Diagnostic::ClipSkipped { .. }
                    | Diagnostic::GeomBindMissing { .. }
                    | Diagnostic::SkeletonInferred { .. }
                    | Diagnostic::JointSubsetUnknown { .. }
            ),
            "unexpected diagnostic: {diagnostic}"
        );
    }
}

#[test]
fn human_female_clip_samples_cover_the_authored_times() {
    let scene = human_female();
    let clip = &scene.clips[0];
    let times = clip.sample_times();
    assert_eq!(times.first(), Some(&0.0));
    assert_eq!(times.last(), Some(&129.0));
    assert_eq!(times.len(), 30);
    assert_eq!(clip.tracks.len(), clip.joints.len());
    for track in &clip.tracks {
        let check = |keys: &[f64], values: usize| {
            assert_eq!(keys.len(), values);
            assert!(
                keys.iter().all(|time| times.contains(time)),
                "a component is keyed at a time the clip's grid does not name"
            );
        };
        check(&track.translations.times, track.translations.values.len());
        check(&track.rotations.times, track.rotations.values.len());
        check(&track.scales.times, track.scales.values.len());
    }
    // Evaluating well past the last sample clamps to it.
    let early = scene.evaluate(0, -50.0);
    let start = scene.evaluate(0, 0.0);
    assert!(
        (early.world[0] - start.world[0])
            .to_cols_array()
            .iter()
            .all(|value| value.abs() < 1.0e-5)
    );
    let late = scene.evaluate(0, 500.0);
    let last = scene.evaluate(0, 129.0);
    assert!(
        (late.world[5] - last.world[5])
            .to_cols_array()
            .iter()
            .all(|value| value.abs() < 1.0e-5)
    );
}

#[test]
fn human_female_clip_is_smooth_across_its_keys_on_the_spline() {
    let scene = human_female();
    let clip = &scene.clips[0];
    let times = clip.sample_times();
    // A hair either side of a key. The velocity on both sides differs by the
    // acceleration times `2e-6`, which is far below a kink.
    let step = 1.0e-6;
    let mut worst = 0.0f64;
    let mut fastest = 0.0f64;
    for track in &clip.tracks {
        // On a key the curve is the key itself.
        for (index, time) in track.translations.times.iter().enumerate() {
            let pose = spline::pose(track, *time).expect("a pose");
            assert_eq!(pose.translation, track.translations.values[index]);
        }
        // And the velocity is continuous across every key of a component.
        for keys in [&track.translations.times, &track.rotations.times] {
            for (index, time) in keys.iter().enumerate() {
                if index == 0 || index + 1 == keys.len() {
                    continue;
                }
                let before = spline::rate(track, time - step).expect("a rate");
                let after = spline::rate(track, time + step).expect("a rate");
                for axis in 0..3 {
                    worst = worst.max((before.translation[axis] - after.translation[axis]).abs());
                    worst = worst.max((before.angular[axis] - after.angular[axis]).abs());
                    fastest = fastest
                        .max(before.translation[axis].abs())
                        .max(before.angular[axis].abs());
                }
            }
        }
    }
    // A kink would be a jump of the order of the speed itself, as it is when
    // keys are joined by straight lines. Measured on this clip: `4.4e-6`
    // against a top speed of `1.05`.
    assert!(
        worst < 1.0e-4 * fastest.max(1.0),
        "the velocity jumps by {worst} across a key, against a top speed of {fastest}"
    );

    // And between two keys the spline is not the straight line: halfway
    // through the clip, a walking joint is not where the line between its two
    // keys puts it.
    let keys = &clip.tracks[0].translations;
    let middle = (keys.times[14] + keys.times[15]) / 2.0;
    let spline = spline::pose(&clip.tracks[0], middle).expect("a pose");
    let gap = (0..3)
        .map(|axis| {
            let line = (keys.values[14][axis] + keys.values[15][axis]) / 2.0;
            (line - spline.translation[axis]).powi(2)
        })
        .sum::<f64>()
        .sqrt();
    assert!(gap > 1.0e-6, "the spline is the straight line: gap {gap}");

    // Between the samples the spline keeps a joint's offset from its parent
    // equal to its local translation, rotated. A rotation that left the unit
    // sphere would stretch the bones.
    let skeleton = &scene.skeletons[0];
    let steps = (times.len() - 1) * 4;
    for step in 0..=steps {
        let time = times[0] + (times[times.len() - 1] - times[0]) * step as f64 / steps as f64;
        let pose = scene.evaluate(0, time);
        for joint in 0..skeleton.joint_count() {
            let parent = skeleton.parents[joint];
            if parent < 0 {
                continue;
            }
            let local = pose.local[joint];
            let expected = (local.translation[0].powi(2)
                + local.translation[1].powi(2)
                + local.translation[2].powi(2))
            .sqrt() as f32;
            let measured =
                position(pose.world[joint]).distance(position(pose.world[parent as usize]));
            assert!(
                (measured - expected).abs() < 1.0e-3,
                "{} at t = {time}: {measured} against {expected}",
                skeleton.joints[joint]
            );
        }
    }
}

#[test]
fn keys_round_trip_through_a_saved_layer() {
    // Work on a copy: saving writes into the layer that owns the clip.
    let directory =
        std::env::temp_dir().join(format!("agent-usd-round-trip-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let target = directory.join("skin_character.usda");
    std::fs::copy(example(SKIN_CHARACTER), &target).expect("copy the asset");

    let before_rotation;
    let before_scale;
    {
        let stage = Stage::open(&target).expect("open the copy");
        let mut scene = CharacterScene::import(&stage).expect("import the copy");

        // A quarter turn about +Z on the second joint, at t = 5.
        let mut edit = scene.evaluate(0, 5.0).local[1];
        before_rotation = edit.rotation;
        before_scale = edit.scale;
        let half = 0.5f64.sqrt();
        edit.rotation = [half, 0.0, 0.0, half];
        let updates = std::collections::BTreeMap::from([("Root/Bone".to_string(), edit)]);

        let layer = scene.set_key(&stage, 0, 5.0, &updates).expect("set_key");
        assert!(!layer.0.is_empty(), "a layer was selected");
        assert!(scene.is_dirty());
        // The in-memory samples already show the edit, without re-reading USD.
        let immediate = scene.evaluate(0, 5.0).local[1];
        assert!(
            (immediate.rotation[0] - half).abs() < 1.0e-9,
            "{immediate:?}"
        );
        assert!((immediate.rotation[3] - half).abs() < 1.0e-9);

        scene.save(&stage).expect("save");
        assert!(!scene.is_dirty(), "saving clears the authored set");
    }

    // Reopen from disk: the key is there and nothing else moved.
    let stage = Stage::open(&target).expect("reopen");
    let scene = CharacterScene::import(&stage).expect("re-import");
    let edited = scene.evaluate(0, 5.0).local[1];
    assert!(
        (edited.rotation[0] - 0.5f64.sqrt()).abs() < 1.0e-5,
        "{edited:?}"
    );
    assert!(
        (edited.rotation[3] - 0.5f64.sqrt()).abs() < 1.0e-5,
        "{edited:?}"
    );
    assert_eq!(edited.translation, [0.0, 0.0, 1.0], "translation untouched");
    assert_eq!(edited.scale, before_scale, "scale untouched");
    assert_ne!(edited.rotation, before_rotation);

    // The joint the edit did not name, and the other sample time, are intact.
    let root = scene.evaluate(0, 5.0).local[0];
    assert_eq!(root.translation, [0.0, 0.0, 0.0]);
    assert!((root.rotation[0] - 1.0).abs() < 1.0e-6);
    let start = scene.evaluate(0, 0.0).local[1];
    assert!((start.rotation[0] - 1.0).abs() < 1.0e-6, "t = 0 untouched");
    let end = scene.evaluate(0, 10.0).local[1];
    assert!(
        end.rotation[2].abs() > 0.5,
        "the authored t = 10 half turn is still there: {end:?}"
    );

    // A time between the rotation keys becomes a key of its own rather than
    // being snapped to a neighbour.
    let between = scene.clips[0].sample_times();
    assert!(
        between.iter().any(|time| (*time - 5.0).abs() < 1.0e-9),
        "{between:?}"
    );
    assert_eq!(between.len(), 3, "{between:?}");

    std::fs::remove_dir_all(&directory).ok();
}

/// Two joints keyed at three times: `Root` rises a unit and comes back, and
/// `Root/Bone` turns a quarter turn about +Z and comes back. Half way through
/// the first segment a spline puts `Root` at `0.625` and the bone at `56.25°`,
/// where straight lines between the samples would give `0.5` and `45°`.
const THREE_KEYS: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0)],
            1: [(0, 0, 1), (0, 0, 0)],
            2: [(0, 0, 0), (0, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0)],
            1: [(1, 0, 0, 0), (0.70710678, 0, 0, 0.70710678)],
            2: [(1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1)]
    }
}
"#;

#[test]
fn a_key_writes_the_spline_for_the_joints_an_edit_does_not_name() {
    let directory =
        std::env::temp_dir().join(format!("agent-usd-spline-key-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let target = directory.join("three_keys.usda");
    std::fs::write(&target, THREE_KEYS).expect("write the asset");

    {
        let stage = Stage::open(&target).expect("open the fixture");
        let mut scene = CharacterScene::import(&stage).expect("import the fixture");
        let before = scene.evaluate(0, 0.5).local[0];
        assert!((before.translation[2] - 0.625).abs() < 1.0e-9, "{before:?}");

        // Lift `Root/Bone` a quarter unit at t = 0.5, between two samples.
        let mut edit = scene.evaluate(0, 0.5).local[1];
        edit.translation = [0.0, 0.0, 0.25];
        let updates = std::collections::BTreeMap::from([("Root/Bone".to_string(), edit)]);
        scene.set_key(&stage, 0, 0.5, &updates).expect("set_key");

        // `Root` was not named, and it is keyed with what the curve shows
        // there — not with the `0.5` a straight line between its keys gives.
        // The pose does not move.
        let root = scene.evaluate(0, 0.5).local[0];
        assert!((root.translation[2] - 0.625).abs() < 1.0e-9, "{root:?}");
        let clip = &scene.clips[0];
        assert_eq!(clip.sample_times(), vec![0.0, 0.5, 1.0, 2.0]);
        let keyed = clip.tracks[0].translations.values[1][2];
        assert!((keyed - 0.625).abs() < 1.0e-9, "{keyed}");
        // Only the component the edit touched got a key: the rotations are
        // still keyed at the clip's own three times.
        assert_eq!(clip.tracks[0].rotations.times, vec![0.0, 1.0, 2.0]);
        scene.save(&stage).expect("save");
    }

    // The file says the same.
    let stage = Stage::open(&target).expect("reopen");
    let scene = CharacterScene::import(&stage).expect("re-import");
    let root = scene.evaluate(0, 0.5).local[0];
    assert!((root.translation[2] - 0.625).abs() < 1.0e-6, "{root:?}");
    let bone = scene.evaluate(0, 0.5).local[1];
    assert!((bone.translation[2] - 0.25).abs() < 1.0e-6, "{bone:?}");
    // The edit left the rotation alone, so no rotation key was written: it is
    // still the spline through the three authored keys.
    let half = 56.25f64.to_radians() / 2.0;
    assert!((bone.rotation[0] - half.cos()).abs() < 1.0e-5, "{bone:?}");
    assert!((bone.rotation[3] - half.sin()).abs() < 1.0e-5, "{bone:?}");

    std::fs::remove_dir_all(&directory).ok();
}

/// A key is a point the curve is made to pass through, not only a value the
/// curve happens to have: over a stretch where a joint holds still, a bake
/// that wrote only what moved would leave the clip interpolating across the
/// stretch from the keys that move on either side of it.
#[test]
fn a_named_component_is_keyed_even_where_the_curve_has_its_value() {
    let directory =
        std::env::temp_dir().join(format!("agent-usd-held-key-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let target = directory.join("three_keys.usda");
    std::fs::write(&target, THREE_KEYS).expect("write the asset");

    {
        let stage = Stage::open(&target).expect("open the fixture");
        let mut scene = CharacterScene::import(&stage).expect("import the fixture");

        // `Root/Bone`'s translation is (0, 0, 0) over the whole clip, and the
        // curve has it at 0.5. An edit that writes the same value authors
        // nothing: there is nothing to save.
        let held = scene.evaluate(0, 0.5).local[1];
        assert_eq!(held.translation, [0.0, 0.0, 0.0]);
        let updates =
            std::collections::BTreeMap::from([("Root/Bone".to_string(), held)]);
        scene.set_key(&stage, 0, 0.5, &updates).expect("set_key");
        assert!(
            !scene.is_dirty(),
            "an edit that changes nothing authors nothing"
        );
        assert_eq!(
            scene.clips[0].tracks[1].translations.times,
            vec![0.0, 1.0, 2.0]
        );

        // Written by name, the component is keyed there whatever its value.
        scene
            .set_key_components(&stage, 0, 0.5, &updates, Components::TRANSLATION)
            .expect("set_key_components");
        assert!(scene.is_dirty());
        let track = &scene.clips[0].tracks[1];
        assert_eq!(track.translations.times, vec![0.0, 0.5, 1.0, 2.0]);
        assert_eq!(track.translations.values[1], [0.0, 0.0, 0.0]);
        // The components not named are left alone.
        assert_eq!(track.rotations.times, vec![0.0, 1.0, 2.0]);
        // The joint the write did not name is keyed with what its curve shows
        // there, so the pose does not move.
        let root = scene.evaluate(0, 0.5).local[0];
        assert!((root.translation[2] - 0.625).abs() < 1.0e-9, "{root:?}");

        scene.save(&stage).expect("save");
    }

    // The file says the same.
    let stage = Stage::open(&target).expect("reopen");
    let scene = CharacterScene::import(&stage).expect("re-import");
    assert_eq!(
        scene.clips[0].tracks[1].translations.times,
        vec![0.0, 0.5, 1.0, 2.0]
    );
    assert_eq!(
        scene.clips[0].tracks[1].rotations.times,
        vec![0.0, 1.0, 2.0]
    );
    let bone = scene.evaluate(0, 0.5).local[1];
    assert_eq!(bone.translation, [0.0, 0.0, 0.0]);

    std::fs::remove_dir_all(&directory).ok();
}

/// A clip whose `translations` are sampled five times, its `rotations` three,
/// and whose `scales` are one array with no times at all.
const SPLIT_TIMES: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0)],
            1: [(0, 0, 1), (0, 0, 0)],
            2: [(0, 0, 0), (0, 0, 0)],
            3: [(0, 0, 1), (0, 0, 0)],
            4: [(0, 0, 0), (0, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0)],
            2: [(1, 0, 0, 0), (0.70710678, 0, 0, 0.70710678)],
            4: [(1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1)]
    }
}
"#;

#[test]
fn import_reads_each_component_at_its_own_times() {
    let directory =
        std::env::temp_dir().join(format!("agent-usd-split-times-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let target = directory.join("split_times.usda");
    std::fs::write(&target, SPLIT_TIMES).expect("write the asset");
    let stage = Stage::open(&target).expect("open the fixture");
    let scene = CharacterScene::import(&stage).expect("import the fixture");

    // Each component keeps the times it was authored at — no key is invented
    // at a time another component is sampled at.
    let track = &scene.clips[0].tracks[0];
    assert_eq!(track.translations.times, vec![0.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(track.rotations.times, vec![0.0, 2.0, 4.0]);
    assert!(track.scales.times.is_empty());
    assert_eq!(track.scales.values, vec![[1.0, 1.0, 1.0]]);
    assert_eq!(scene.clips[0].sample_times(), vec![0.0, 1.0, 2.0, 3.0, 4.0]);

    // t = 1 is a translation key but no rotation key: the rotation is the
    // spline through its own three keys, `56.25°` — a key invented by
    // interpolating would have put the slerp midpoint, `45°`, there and dragged
    // the curve to it.
    let bone = scene.evaluate(0, 1.0).local[1];
    let half = 56.25f64.to_radians() / 2.0;
    assert!((bone.rotation[0] - half.cos()).abs() < 1.0e-6, "{bone:?}");
    assert!((bone.rotation[3] - half.sin()).abs() < 1.0e-6, "{bone:?}");

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn one_joints_world_is_the_chain_the_whole_pose_composes() {
    // `joint_world` is the cheap way to sample a joint along a clip, so it has
    // to be the pose's own number and not a lookalike: every joint of both
    // assets, on keys and between them, under skeleton transforms that are not
    // the identity. Bit for bit — it composes the same products in the same
    // order.
    for scene in [skin_character(), human_female()] {
        let joints = scene.skeletons[0].joints.len();
        for time in [0.0, 0.5, 3.7, 61.25, 129.0, -4.0, f64::NAN] {
            let pose = scene.evaluate(0, time);
            for (joint, world) in pose.world.iter().enumerate() {
                let alone = scene
                    .joint_world(0, joint, time)
                    .unwrap_or_else(|| panic!("joint {joint} at {time}"));
                assert_eq!(
                    alone, *world,
                    "{joint} at {time}: the chain alone and the whole pose disagree"
                );
            }
        }
        assert_eq!(scene.joint_world(0, joints, 0.0), None, "no such joint");
        assert_eq!(scene.joint_world(7, 0, 0.0), None, "no such skeleton");
    }
}

#[test]
fn the_walk_clip_plays_the_stage_range_not_its_stray_key() {
    // The file keys `translations` and `rotations` at `0`, then `101..129`,
    // and says its animation is `101..129`. The frame-0 sample is a rest pose
    // 101 frames before the walk: it stays in the clip — `evaluate` still holds
    // it outside the range — but it is not what plays.
    let scene = human_female();
    let clip = &scene.clips[0];
    assert_eq!(clip.stage_range, Some((101.0, 129.0)));
    assert_eq!(clip.time_range(), Some((0.0, 129.0)));
    assert_eq!(clip.playback_range(), Some((101.0, 129.0)));
    assert_eq!(clip.sample_times().len(), 30);
    let played = clip
        .sample_times()
        .into_iter()
        .filter(|time| (101.0..=129.0).contains(time))
        .count();
    assert_eq!(played, 29);

    // A stage that names no range plays its keys' own range.
    let small = skin_character();
    assert_eq!(small.clips[0].stage_range, None);
    assert_eq!(small.clips[0].playback_range(), small.clips[0].time_range());
}

#[test]
fn a_stage_range_inside_the_keys_clips_what_plays() {
    let directory =
        std::env::temp_dir().join(format!("agent-usd-stage-range-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let target = directory.join("stage_range.usda");
    std::fs::write(&target, STAGE_RANGE).expect("write the asset");
    let stage = Stage::open(&target).expect("open the fixture");
    let scene = CharacterScene::import(&stage).expect("import the fixture");

    let clip = &scene.clips[0];
    assert_eq!(clip.stage_range, Some((1.0, 3.0)));
    assert_eq!(clip.time_range(), Some((0.0, 4.0)));
    assert_eq!(clip.playback_range(), Some((1.0, 3.0)));
    // Every key is still there: the range decides what plays, not what exists.
    assert_eq!(clip.sample_times(), vec![0.0, 2.0, 4.0]);
    assert_eq!(scene.evaluate(0, 0.0).local[1].translation, [0.0, 0.0, 0.0]);

    std::fs::remove_dir_all(&directory).ok();
}

const STAGE_RANGE: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
    startTimeCode = 1
    endTimeCode = 3
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0)],
            2: [(0, 0, 0), (10, 0, 0)],
            4: [(0, 0, 0), (0, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1)]
    }
}
"#;

#[test]
fn human_female_static_reads_its_preview_surface_materials() {
    let path = example("HumanFemale.static.usdc");
    if !path.is_file() {
        return;
    }
    let stage = Stage::open(&path).expect("open static");
    let scene = CharacterScene::import(&stage).expect("import static");
    let textured = scene
        .meshes
        .iter()
        .filter(|mesh| {
            mesh.material
                .as_ref()
                .and_then(|hint| hint.base_color_texture.as_ref())
                .is_some()
        })
        .count();
    let factors = scene
        .meshes
        .iter()
        .filter(|mesh| {
            mesh.material
                .as_ref()
                .and_then(|hint| hint.base_color_factor)
                .is_some()
        })
        .count();
    assert!(textured > 10, "expected textured meshes, got {textured}");
    assert!(factors > 0, "flat UsdPreviewSurface colours carry factors");
    for mesh in &scene.meshes {
        if let Some(texture) = mesh
            .material
            .as_ref()
            .and_then(|hint| hint.base_color_texture.as_ref())
        {
            assert!(texture.file.ends_with(".png"), "{}", texture.file);
            assert!(texture.path.ends_with(".png"), "{}", texture.path);
            assert!(mesh.uvs.is_some(), "{} has UVs", mesh.path);
        }
    }
}
