//! `bone`: a joint the graph authors itself — a one-joint skeleton with no
//! asset behind it, merged into a rig and addressed, moved, turned and aimed
//! at like any other joint.

use std::collections::HashMap;

use agent_animation_graph::{Cache, Graph, Stack, Window};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::{Mat3, Mat4, Vec3};

fn translation(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// Four joints standing still: `Base`, `Upper` 1 above it, `Elbow` 0.3 below
/// that and `Wrist` 0.2 below that.
fn scene() -> CharacterScene {
    let joints = ["Base", "Upper", "Elbow", "Wrist"];
    let rest = [
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 1.0),
        (0.0, 0.0, -0.3),
        (0.0, 0.0, -0.2),
    ];
    let definition = SkeletonDef {
        path: "/Skel".to_owned(),
        joints: joints.iter().map(|name| (*name).to_owned()).collect(),
        parents: vec![-1, 0, 1, 2],
        bind: rest.iter().map(|&(x, y, z)| translation(x, y, z)).collect(),
        rest_local: rest.iter().map(|&(x, y, z)| translation(x, y, z)).collect(),
        to_world: Mat4::IDENTITY,
        clip: Some("/Anim".to_owned()),
    };
    let tracks = rest
        .iter()
        .map(|&(x, y, z)| JointTrack {
            translations: Keys::constant([x as f64, y as f64, z as f64]),
            rotations: Keys::constant([1.0, 0.0, 0.0, 0.0]),
            scales: Keys::constant([1.0, 1.0, 1.0]),
        })
        .collect();
    let clip = ClipDef {
        path: "/Anim".to_owned(),
        joints: joints.iter().map(|name| (*name).to_owned()).collect(),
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
            joints: (0..joints.len()).map(Some).collect(),
        })],
        authored_layers: Default::default(),
    }
}

fn sources() -> HashMap<String, CharacterScene> {
    let mut sources = HashMap::new();
    sources.insert("char".to_owned(), scene());
    sources
}

fn compose(nodes: &str) -> Stack {
    let json = format!(
        r#"{{
          "times": {{ "start": 0, "end": 10, "step": 5 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "mem.usda" }},
            {nodes}
          ]
        }}"#
    );
    Graph::from_json(&json)
        .expect("the graph builds")
        .compose_with(sources())
        .expect("the graph composes")
}

fn close(left: Vec3, right: Vec3) -> bool {
    (left - right).length() < 1.0e-4
}

fn close_basis(left: Mat3, right: Mat3) -> bool {
    left.to_cols_array()
        .iter()
        .zip(right.to_cols_array())
        .all(|(left, right)| (left - right).abs() < 1.0e-3)
}

#[test]
fn a_bone_node_is_a_joint_with_no_asset_behind_it() {
    let graph = Graph::from_json(
        r#"{
          "times": { "start": 0, "end": 10, "step": 5 },
          "nodes": [
            { "id": "t", "type": "bone", "joint": "Target",
              "at": [1.0, 2.0, 3.0],
              "basis": [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]] }
          ]
        }"#,
    )
    .expect("the graph builds");
    let stack = graph.compose().expect("the graph composes");
    let rig = stack.rig();
    let joint = rig.joint("t:Target").expect("the bone is a joint of the rig");
    let pose = stack.animation().pose(rig, 5.0);
    assert!(
        close(pose.world[joint].w_axis.truncate(), Vec3::new(1.0, 2.0, 3.0)),
        "the bone sits at {:?}",
        pose.world[joint].w_axis.truncate()
    );
    let wanted = Mat3::from_cols(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert!(
        close_basis(Mat3::from_mat4(pose.world[joint]), wanted),
        "the bone faces {:?}",
        Mat3::from_mat4(pose.world[joint]).to_cols_array()
    );
    // The bone holds its pose: no clip, no keys, a value of the graph alone.
    assert!(stack.animation().range().is_none());
}

#[test]
fn a_bone_merges_into_the_rig_and_can_be_turned_and_aimed_at() {
    let stack = compose(
        r#"{ "id": "t", "type": "bone", "joint": "Target", "at": [0.0, 0.0, 2.0] },
            { "id": "rig", "type": "merge", "inputs": ["char", "t"] },
            { "id": "spin", "type": "turn", "input": "rig", "joint": "t:Target",
              "axis": { "world": [0.0, 0.0, 1.0] }, "angle": [[0.0, 0.0], [10.0, 1.5707963]] },
            { "id": "face", "type": "pin", "input": "spin", "joint": "Base",
              "orientation": { "joint": "t:Target" } }"#,
    );
    let rig = stack.rig();
    let target = rig.joint("t:Target").expect("the target bone");
    let base = rig.joint("Base").expect("the character's root");
    let pose = stack.animation().pose(rig, 10.0);
    // The turn left the bone where it was and turns its basis a quarter turn.
    assert!(close(
        pose.world[target].w_axis.truncate(),
        Vec3::new(0.0, 0.0, 2.0)
    ));
    let quarter = Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2);
    assert!(
        close_basis(Mat3::from_mat4(pose.world[target]), quarter),
        "the target bone faces {:?}",
        Mat3::from_mat4(pose.world[target]).to_cols_array()
    );
    // The pin took the graph-authored bone's world orientation as its own.
    assert!(
        close_basis(
            Mat3::from_mat4(pose.world[base]),
            Mat3::from_mat4(pose.world[target])
        ),
        "Base faces {:?}, the target {:?}",
        Mat3::from_mat4(pose.world[base]).to_cols_array(),
        Mat3::from_mat4(pose.world[target]).to_cols_array()
    );
}

#[test]
fn a_bone_node_holds_several_joints_and_the_curves_they_move_on() {
    let graph = Graph::from_json(
        r#"{
          "times": { "start": 0, "end": 10, "step": 5 },
          "nodes": [
            { "id": "t", "type": "bone", "joints": [
              { "joint": "Wrist", "at": [0.0, 0.0, 2.0],
                "translation": [[0.0, [0.0, 0.0, 2.0]], [10.0, [1.0, 0.0, 2.0]]] },
              { "joint": "Pole", "parent": "Wrist", "at": [0.0, -0.5, 0.0],
                "rotation": [[0.0, [1.0, 0.0, 0.0, 0.0]], [10.0, [0.9238795, 0.0, 0.0, 0.3826834]]] }
            ] }
          ]
        }"#,
    )
    .expect("the graph builds");
    let stack = graph.compose().expect("the graph composes");
    let rig = stack.rig();
    let wrist = rig.joint("t:Wrist").expect("the parent joint");
    let pole = rig.joint("t:Pole").expect("the child joint");
    assert_eq!(rig.skeleton().parents[pole] as usize, wrist);
    // The curves are clip keys: the wrist is half way along its translation
    // at 5, and its child rides along.
    let middle = stack.animation().pose(rig, 5.0);
    assert!(
        close(middle.world[wrist].w_axis.truncate(), Vec3::new(0.5, 0.0, 2.0)),
        "the wrist is at {:?}",
        middle.world[wrist].w_axis.truncate()
    );
    assert!(
        close(middle.world[pole].w_axis.truncate(), Vec3::new(0.5, -0.5, 2.0)),
        "the pole is at {:?}",
        middle.world[pole].w_axis.truncate()
    );
    // The child's rotation curve turns it a quarter turn by 10.
    let end = stack.animation().pose(rig, 10.0);
    assert!(
        close_basis(
            Mat3::from_mat4(end.world[pole]),
            Mat3::from_rotation_z(std::f32::consts::FRAC_PI_4)
        ),
        "the pole faces {:?}",
        Mat3::from_mat4(end.world[pole]).to_cols_array()
    );
    assert_eq!(stack.animation().range(), Some((0.0, 10.0)));
}

#[test]
fn a_bone_nodes_parent_must_earn_its_place() {
    let graph = Graph::from_json(
        r#"{
          "nodes": [
            { "id": "t", "type": "bone", "joints": [
              { "joint": "Pole", "parent": "Wrist", "at": [0.0, -0.5, 0.0] },
              { "joint": "Wrist", "at": [0.0, 0.0, 2.0] }
            ] }
          ]
        }"#,
    );
    let error = graph
        .and_then(|graph| graph.compose())
        .expect_err("a parent after its child is refused");
    assert!(
        error.to_string().contains("Wrist"),
        "the error names the parent: {error}"
    );
    let graph = Graph::from_json(
        r#"{
          "nodes": [
            { "id": "t", "type": "bone", "joints": [
              { "joint": "Wrist", "translation": [[5.0, [0.0, 0.0, 1.0]], [1.0, [0.0, 0.0, 2.0]]] }
            ] }
          ]
        }"#,
    )
    .expect("the graph builds");
    let error = graph.compose().expect_err("keys that do not rise are refused");
    assert!(
        error.to_string().contains("rise"),
        "the error says the keys must rise: {error}"
    );
}

#[test]
fn the_node_cache_answers_a_bone_node_too() {    let graph = Graph::from_json(
        r#"{
          "times": { "start": 0, "end": 10, "step": 5 },
          "nodes": [
            { "id": "t", "type": "bone", "joint": "Target", "at": [0.0, 0.0, 2.0] },
            { "id": "move", "type": "move", "input": "t", "joint": "t:Target",
              "by": [[0.0, [0.0, 0.0, 0.0]], [10.0, [1.0, 0.0, 0.0]]] }
          ]
        }"#,
    )
    .expect("the graph builds");
    let mut cache = Cache::default();
    let first = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");
    assert!(first.cache_misses() >= 2);
    let second = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes again");
    assert_eq!(second.cache_hits(), first.cache_misses());
    assert_eq!(second.cache_misses(), 0);
}
