//! The DAG of nodes: ids, inputs, `import` and `merge`.

use std::collections::HashMap;

use agent_animation_graph::{Animation, Graph, GraphConfig, Rig, Stack};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::Mat4;

fn translation(z: f64) -> Mat4 {
    Mat4::from_translation(glam::Vec3::new(0.0, 0.0, z as f32))
}

fn skeleton(
    path: &str,
    joints: &[&str],
    parents: &[i32],
    rest: &[f64],
    to_world: Mat4,
) -> SkeletonDef {
    SkeletonDef {
        path: path.to_owned(),
        joints: joints.iter().map(|name| (*name).to_owned()).collect(),
        parents: parents.to_vec(),
        bind: rest.iter().map(|z| translation(*z)).collect(),
        rest_local: rest.iter().map(|z| translation(*z)).collect(),
        to_world,
        clip: Some(format!("/{path}/Anim")),
    }
}

fn scene(definition: SkeletonDef, times: &[f64]) -> CharacterScene {
    let count = definition.joints.len();
    let mut tracks = vec![JointTrack::default(); count];
    tracks[0].translations = Keys {
        times: times.to_vec(),
        values: times.iter().map(|time| [0.0, 0.0, *time]).collect(),
    };
    let clip = ClipDef {
        path: definition.clip.clone().unwrap_or_default(),
        joints: definition.joints.clone(),
        tracks,
        channels: Vec::new(),
        channel_weights: Vec::new(),
        stage_range: None,
    };
    CharacterScene {
        skeletons: vec![definition],
        clips: vec![clip],
        meshes: Vec::new(),
        diagnostics: Vec::new(),
        clip_maps: vec![Some(ClipJointMap {
            clip: 0,
            joints: (0..count).map(Some).collect(),
        })],
        authored_layers: Default::default(),
    }
}

fn two_skeleton_scenes() -> (CharacterScene, CharacterScene) {
    let a = scene(
        skeleton("A", &["A0", "A1"], &[-1, 0], &[0.0, 1.0], Mat4::IDENTITY),
        &[0.0, 10.0],
    );
    let b = scene(
        skeleton(
            "B",
            &["B0"],
            &[-1],
            &[0.0],
            Mat4::from_translation(glam::Vec3::new(1.0, 2.0, 3.0)),
        ),
        &[5.0, 15.0],
    );
    (a, b)
}

fn merge_graph(order: &str) -> String {
    match order {
        "forward" => r#"{
          "times": { "start": 0, "end": 15, "step": 1 },
          "nodes": [
            { "id": "a", "type": "import", "asset": "a.usda" },
            { "id": "b", "type": "import", "asset": "b.usda" },
            { "id": "rig", "type": "merge", "inputs": ["a", "b"] }
          ]
        }"#
        .to_owned(),
        _ => r#"{
          "times": { "start": 0, "end": 15, "step": 1 },
          "nodes": [
            { "id": "rig", "type": "merge", "inputs": ["a", "b"] },
            { "id": "b", "type": "import", "asset": "b.usda" },
            { "id": "a", "type": "import", "asset": "a.usda" }
          ]
        }"#
        .to_owned(),
    }
}

fn compose(a: &CharacterScene, b: &CharacterScene, order: &str) -> Stack {
    let mut sources = HashMap::new();
    sources.insert("a".to_owned(), clone_scene(a));
    sources.insert("b".to_owned(), clone_scene(b));
    Graph::from_json(&merge_graph(order))
        .expect("the graph builds")
        .compose_with(sources)
        .expect("the graph composes")
}

/// `CharacterScene` has no Clone; rebuild one for a second use.
fn clone_scene(scene: &CharacterScene) -> CharacterScene {
    CharacterScene {
        skeletons: scene
            .skeletons
            .iter()
            .map(|definition| SkeletonDef {
                path: definition.path.clone(),
                joints: definition.joints.clone(),
                parents: definition.parents.clone(),
                bind: definition.bind.clone(),
                rest_local: definition.rest_local.clone(),
                to_world: definition.to_world,
                clip: definition.clip.clone(),
            })
            .collect(),
        clips: scene
            .clips
            .iter()
            .map(|clip| ClipDef {
                path: clip.path.clone(),
                joints: clip.joints.clone(),
                tracks: clip.tracks.clone(),
                channels: clip.channels.clone(),
                channel_weights: clip.channel_weights.clone(),
                stage_range: clip.stage_range,
            })
            .collect(),
        meshes: Vec::new(),
        diagnostics: Vec::new(),
        clip_maps: scene.clip_maps.clone(),
        authored_layers: Default::default(),
    }
}

#[test]
fn missing_id_and_missing_input_and_unknown_input_are_errors() {
    let missing_id = r#"{ "nodes": [{ "type": "freeze", "input": "a", "at": 0 }] }"#;
    assert!(GraphConfig::from_json(missing_id).is_err());

    let missing_input = r#"{ "nodes": [{ "id": "a", "type": "import", "asset": "a.usda" }, { "id": "f", "type": "freeze", "at": 0 }] }"#;
    assert!(GraphConfig::from_json(missing_input).is_err());

    let unknown_input =
        r#"{ "nodes": [{ "id": "f", "type": "freeze", "input": "nope", "at": 0 }] }"#;
    assert!(GraphConfig::from_json(unknown_input).is_err());

    let cycle = r#"{ "nodes": [
        { "id": "a", "type": "freeze", "input": "b", "at": 0 },
        { "id": "b", "type": "freeze", "input": "a", "at": 0 }
    ] }"#;
    assert!(GraphConfig::from_json(cycle).is_err());

    let merge_with_asset = r#"{ "nodes": [
        { "id": "a", "type": "import", "asset": "a.usda" },
        { "id": "b", "type": "import", "asset": "b.usda" },
        { "id": "m", "type": "merge", "inputs": ["a", "b"], "asset": "c.usda" }
    ] }"#;
    assert!(GraphConfig::from_json(merge_with_asset).is_err());

    let merge_one_input = r#"{ "nodes": [
        { "id": "a", "type": "import", "asset": "a.usda" },
        { "id": "m", "type": "merge", "inputs": ["a"] }
    ] }"#;
    assert!(GraphConfig::from_json(merge_one_input).is_err());

    let import_with_input = r#"{ "nodes": [
        { "id": "a", "type": "import", "asset": "a.usda", "input": "x" }
    ] }"#;
    assert!(GraphConfig::from_json(import_with_input).is_err());
}

/// The channels of two merged inputs are one list — the first's in order,
/// then whichever of the second's it does not already speak — and a name both
/// speak is one channel, keeping the first input's weights.
#[test]
fn merge_unions_the_channels_the_two_inputs_speak() {
    let (mut a, mut b) = two_skeleton_scenes();
    a.clips[0].channels = vec!["face:jaw".to_owned(), "face:smile".to_owned()];
    a.clips[0].channel_weights = vec![
        Keys {
            times: vec![0.0, 10.0],
            values: vec![0.0, 0.5],
        },
        Keys::constant(0.25),
    ];
    b.clips[0].channels = vec!["face:jaw".to_owned(), "face:blink".to_owned()];
    b.clips[0].channel_weights = vec![Keys::constant(0.9), Keys::constant(1.0)];

    let stack = compose(&a, &b, "forward");
    assert_eq!(
        stack.rig().channels(),
        &[
            "face:jaw".to_owned(),
            "face:smile".to_owned(),
            "face:blink".to_owned()
        ]
    );
    let channel = |name: &str| stack.rig().channel(name).expect(name);
    let jaw = channel("face:jaw");
    assert_eq!(stack.animation().channel(jaw, 0.0), 0.0);
    assert_eq!(stack.animation().channel(jaw, 10.0), 0.5);
    assert_eq!(stack.animation().channel(channel("face:smile"), 5.0), 0.25);
    assert_eq!(stack.animation().channel(channel("face:blink"), 5.0), 1.0);
    assert_eq!(
        stack.scene().clips[0].channels.len(),
        3,
        "the merged clip speaks them too, so a bake can write them"
    );
}

#[test]
fn merge_concatenates_skeletons_and_animations_and_folds_to_world() {
    let (a, b) = two_skeleton_scenes();
    let stack = compose(&a, &b, "forward");
    assert_eq!(stack.rig().skeleton().joints, vec!["A0", "A1", "B0"]);
    assert_eq!(stack.rig().skeleton().parents, vec![-1, 0, -1]);
    assert_eq!(stack.animation().tracks().len(), 3);
    assert_eq!(stack.animation().range(), Some((0.0, 15.0)));

    // B0 keeps its world place though its skeleton's to_world folded away.
    let original = Animation::of(&b, 0);
    let original_rig = Rig::new(b.skeletons[0].clone(), Default::default());
    for time in [5.0, 15.0] {
        let before = original.pose(&original_rig, time).world[0]
            .w_axis
            .truncate();
        let after = stack.animation().pose(stack.rig(), time).world[2]
            .w_axis
            .truncate();
        assert!(
            (before - after).length() < 1.0e-3,
            "at {time}: {before} vs {after}"
        );
    }
    assert_eq!(
        stack.times(),
        &[
            0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0
        ]
    );
}

#[test]
fn topological_order_does_not_depend_on_node_order() {
    let (a, b) = two_skeleton_scenes();
    let forward = compose(&a, &b, "forward");
    let shuffled = compose(&a, &b, "shuffled");
    assert_eq!(forward.animation(), shuffled.animation());
    assert_eq!(
        forward.rig().skeleton().joints,
        shuffled.rig().skeleton().joints
    );
}

/// A merged flow remembers which parts its joints came from, addresses them by
/// `import_id:joint`, and can slice its final animation back into each part's
/// own skeleton frame.
#[test]
fn a_merged_flow_keeps_its_parts_and_qualified_names() {
    let (a, b) = two_skeleton_scenes();
    let stack = compose(&a, &b, "forward");
    let parts = stack.flow().parts();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].id, "a");
    assert_eq!(parts[0].asset, "a.usda");
    assert_eq!(parts[0].skeleton, "A");
    assert_eq!(parts[0].joint_offset, 0);
    assert_eq!(parts[0].joint_count, 2);
    assert_eq!(parts[1].id, "b");
    assert_eq!(parts[1].skeleton, "B");
    assert_eq!(parts[1].joint_offset, 2);
    assert_eq!(parts[1].joint_count, 1);
    assert_eq!(parts[1].fold, b.skeletons[0].to_world);

    let rig = stack.rig();
    assert_eq!(rig.joint("a:A1"), Some(1));
    assert_eq!(
        rig.joint("a:A1").and_then(|joint| Some(rig.name(joint))),
        Some("A1")
    );
    assert_eq!(rig.joint("b:B0"), Some(2));
    assert_eq!(
        rig.joint("b:B0").and_then(|joint| Some(rig.name(joint))),
        Some("B0")
    );

    // The second part's animation, un-folded into its own skeleton frame,
    // evaluates to the world pose the original asset had.
    let sliced = stack
        .flow()
        .part_animation(1)
        .expect("the second part has an animation");
    assert_eq!(sliced.tracks().len(), 1);
    let original = Animation::of(&b, 0);
    let original_rig = Rig::new(b.skeletons[0].clone(), Default::default());
    let sliced_rig = Rig::new(b.skeletons[0].clone(), Default::default());
    for time in [5.0, 15.0] {
        let before = original.pose(&original_rig, time).world[0];
        let after = sliced.pose(&sliced_rig, time).world[0];
        assert!(
            (before.w_axis.truncate() - after.w_axis.truncate()).length() < 1.0e-3,
            "at {time}: {before:?} vs {after:?}"
        );
    }
}

#[test]
fn two_parts_with_the_same_joint_names_are_addressed_by_their_import_id() {
    let (a, b) = two_skeleton_scenes();
    let a = clone_scene(&a);
    let b = clone_scene(&b);
    // Two identical skeletons, as two copies of one character would be.
    let mut shared = clone_scene(&a);
    shared.skeletons[0].path = "B".to_owned();
    shared.clips[0].joints = vec!["A0".into(), "A1".into()];
    let stack = compose(&a, &shared, "forward");
    let rig = stack.rig();
    assert_eq!(
        rig.joint("A0"),
        Some(0),
        "an unqualified name stays the first part's"
    );
    assert_eq!(rig.joint("a:A0"), Some(0));
    assert_eq!(rig.joint("b:A0"), Some(2));
    assert_eq!(rig.joint("b:A1"), Some(3));
    let _ = b;
}
