//! `ik_2bone`: where the limb is solved, what it leaves to the rest of the
//! graph, and the one roll the solve owns.

use std::collections::HashMap;

use agent_animation_graph::{Graph, Stack};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::{Mat3, Mat4, Quat, Vec3};

fn translation(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// A straight arm: `Upper` at (0, 0, 1), `Elbow` 0.3 below it, `Wrist` 0.2
/// below that, every joint's rest rotation the identity.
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

fn compose(nodes: &str) -> Stack {
    let mut sources = HashMap::new();
    sources.insert("char".to_owned(), scene());
    let json = format!(
        r#"{{
          "times": {{ "start": 0, "end": 2, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "mem.usda" }},
            {{ "id": "hold", "type": "freeze", "input": "char", "at": 0 }}
            {nodes}
          ]
        }}"#
    );
    Graph::from_json(&json)
        .expect("graph builds")
        .compose_with(sources)
        .expect("graph composes")
}

/// The arm reaches for a point inside its reach, the elbow pushed to +Y.
const ARM: &str = r#", { "id": "arm", "type": "ik_2bone", "input": "hold",
      "root": "Upper", "middle": "Elbow", "end": "Wrist",
      "target": { "point": [0.15, 0.0, 0.88] },
      "pole": { "direction": [0.0, 1.0, 0.0] } }"#;

const TARGET: Vec3 = Vec3::new(0.15, 0.0, 0.88);

fn close(left: Vec3, right: Vec3) -> bool {
    (left - right).length() < 1.0e-4
}

fn basis(matrix: Mat4) -> Mat3 {
    Mat3::from_mat4(matrix)
}

fn close_basis(left: Mat3, right: Mat3) -> bool {
    left.to_cols_array()
        .iter()
        .zip(right.to_cols_array())
        .all(|(left, right)| (left - right).abs() < 1.0e-3)
}

#[test]
fn the_end_sits_at_the_target_and_keeps_the_orientation_the_animation_gave_it() {
    let stack = compose(ARM);
    let pose = stack.animation().pose(stack.rig(), 0.0);
    // The wrist is where the target put it.
    assert!(
        close(pose.world[3].w_axis.truncate(), TARGET),
        "the wrist sits at {:?}, not at the target",
        pose.world[3].w_axis.truncate()
    );
    // The solve is two bones: the hand is a point it aims at, so its own
    // rotation is still the identity the clip gave it — and it turns with the
    // forearm it hangs off.
    assert_eq!(pose.local[3].rotation, [1.0, 0.0, 0.0, 0.0]);
    assert!(close_basis(basis(pose.world[3]), basis(pose.world[2])));
}

#[test]
fn a_pin_after_the_solve_authors_the_hand_orientation_and_leaves_the_wrist_alone() {
    // A proper rotation: +X to +Y, +Y to +Z, +Z to +X.
    let nodes = format!(
        r#"{ARM},
            {{ "id": "face", "type": "pin", "input": "arm", "joint": "Wrist",
               "orientation": {{ "world": [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]] }} }}"#
    );
    let stack = compose(&nodes);
    let pose = stack.animation().pose(stack.rig(), 0.0);
    let wanted = Mat3::from_cols(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert!(
        close(pose.world[3].w_axis.truncate(), TARGET),
        "the pin moved the wrist to {:?}",
        pose.world[3].w_axis.truncate()
    );
    assert!(
        close_basis(basis(pose.world[3]), wanted),
        "the hand faces {:?}",
        basis(pose.world[3]).to_cols_array()
    );
}

#[test]
fn a_pin_reference_keeps_the_hand_where_the_clip_held_it() {
    let nodes = format!(
        r#"{ARM},
            {{ "id": "face", "type": "pin", "input": "arm", "joint": "Wrist",
               "orientation": "reference" }}"#
    );
    let stack = compose(&nodes);
    let pose = stack.animation().pose(stack.rig(), 0.0);
    assert!(close(pose.world[3].w_axis.truncate(), TARGET));
    // The reference is the wrist's world basis at the first sampled time of
    // the animation the pin reads — the solve's own, since it comes after it.
    let solved = compose(ARM);
    let held = solved.animation().pose(solved.rig(), 0.0);
    assert!(close_basis(basis(pose.world[3]), basis(held.world[3])));
}

#[test]
fn an_orientation_rolls_the_middle_about_its_bone_and_moves_nothing() {
    let plain = compose(ARM);
    let quarter = std::f32::consts::FRAC_PI_2;
    let a = plain.animation().pose(plain.rig(), 0.0);
    let bone = (a.world[3].w_axis.truncate() - a.world[2].w_axis.truncate()).normalize();
    // The orientation a quarter turn around the forearm from the solved one:
    // the roll the two bone directions leave the middle joint free.
    let turned = Mat3::from_quat(Quat::from_axis_angle(bone, quarter)) * basis(a.world[2]);
    let columns = turned.to_cols_array_2d();
    let rolled = compose(&format!(
        r#", {{ "id": "arm", "type": "ik_2bone", "input": "hold",
      "root": "Upper", "middle": "Elbow", "end": "Wrist",
      "target": {{ "point": [0.15, 0.0, 0.88] }},
      "pole": {{ "direction": [0.0, 1.0, 0.0] }},
      "orientation": {{ "world": [{:?}, {:?}, {:?}] }} }}"#,
        columns[0], columns[1], columns[2]
    ));
    let b = rolled.animation().pose(rolled.rig(), 0.0);
    // The wrist did not move: the roll is a direction the target cannot see.
    assert!(
        close(a.world[3].w_axis.truncate(), b.world[3].w_axis.truncate()),
        "the orientation moved the wrist from {:?} to {:?}",
        a.world[3].w_axis.truncate(),
        b.world[3].w_axis.truncate()
    );
    assert!(close(b.world[3].w_axis.truncate(), TARGET));
    // The root is untouched; the forearm is turned a quarter about its bone.
    assert!(close_basis(basis(a.world[1]), basis(b.world[1])));
    assert!(
        close_basis(basis(b.world[2]), turned),
        "the forearm faces {:?}, not {:?}",
        basis(b.world[2]).to_cols_array(),
        turned.to_cols_array()
    );
    // The hand rides round with the forearm: its own local rotation is still
    // the clip's identity.
    assert_eq!(b.local[3].rotation, [1.0, 0.0, 0.0, 0.0]);
}

#[test]
fn a_target_bone_says_which_way_the_middle_joint_faces() {
    // `Base` is the target bone: its own world orientation is the identity at
    // every time, so the elbow is rolled as close to the clip's rest facing
    // as the two solved directions allow — the trace of the basis, the sum of
    // its columns' dots with the identity's, is as large as a roll can make it.
    let plain = compose(ARM);
    let graph = format!(
        r#"{ARM},
            {{ "id": "face", "type": "ik_2bone", "input": "hold",
               "root": "Upper", "middle": "Elbow", "end": "Wrist",
               "target": {{ "point": [0.15, 0.0, 0.88] }},
               "pole": {{ "direction": [0.0, 1.0, 0.0] }},
               "orientation": {{ "joint": "Base" }} }}"#
    );
    let solved = compose(&graph);
    let a = plain.animation().pose(plain.rig(), 0.0);
    let b = solved.animation().pose(solved.rig(), 0.0);
    assert!(close(a.world[3].w_axis.truncate(), b.world[3].w_axis.truncate()));
    let fit = |matrix: Mat4| {
        let columns = Mat3::from_mat4(matrix).to_cols_array_2d();
        columns[0][0] + columns[1][1] + columns[2][2]
    };
    assert!(
        fit(b.world[2]) >= fit(a.world[2]) - 1.0e-4,
        "the target bone did not turn the elbow closer to its facing: {:?} against {:?}",
        Mat3::from_mat4(b.world[2]).to_cols_array(),
        Mat3::from_mat4(a.world[2]).to_cols_array()
    );
    // The wrist is still at the target and the hand still rides the forearm.
    assert!(close(b.world[3].w_axis.truncate(), TARGET));
}
