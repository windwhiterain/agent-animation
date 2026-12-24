//! The DAG of nodes: ids, inputs, `import` and `merge`.

use std::collections::HashMap;

use agent_animation_graph::{Animation, Graph, GraphConfig, Rig, Stack};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::Mat4;

fn translation(z: f64) -> Mat4 {
    Mat4::from_translation(glam::Vec3::new(0.0, 0.0, z as f32))
}

fn skeleton(path: &str, joints: &[&str], parents: &[i32], rest: &[f64], to_world: Mat4) -> SkeletonDef {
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

    let unknown_input = r#"{ "nodes": [{ "id": "f", "type": "freeze", "input": "nope", "at": 0 }] }"#;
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
        let before = original.pose(&original_rig, time).world[0].w_axis.truncate();
        let after = stack.animation().pose(stack.rig(), time).world[2].w_axis.truncate();
        assert!(
            (before - after).length() < 1.0e-3,
            "at {time}: {before} vs {after}"
        );
    }
    assert_eq!(
        stack.times(),
        &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0]
    );
}

#[test]
fn topological_order_does_not_depend_on_node_order() {
    let (a, b) = two_skeleton_scenes();
    let forward = compose(&a, &b, "forward");
    let shuffled = compose(&a, &b, "shuffled");
    assert_eq!(forward.animation(), shuffled.animation());
    assert_eq!(forward.rig().skeleton().joints, shuffled.rig().skeleton().joints);
}
