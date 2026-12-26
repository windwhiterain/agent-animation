//! `frame`: the whole evaluation of one frame — every joint's local and world
//! pose and every blend shape weight — from an asset or from a graph composed
//! at that one time.

use std::path::{Path, PathBuf};

use agent_animation_daemon::server::Server;
use serde_json::{Value, json};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root")
}

fn rigged_figure() -> PathBuf {
    workspace().join("assets/khronos/RiggedFigure/RiggedFigure.usdc")
}

fn dispatch(server: &mut Server, command: &str, args: Value) -> Value {
    server
        .dispatch(command, args)
        .unwrap_or_else(|error| panic!("{command} failed: {error}"))
}

fn joint<'a>(frame: &'a Value, name: &str) -> &'a Value {
    frame["skeleton"]["joints"]
        .as_array()
        .expect("a joints array")
        .iter()
        .find(|entry| entry["short"] == json!(name) || entry["qualified"] == json!(name))
        .unwrap_or_else(|| panic!("the frame has no joint {name}"))
}

fn translation(entry: &Value) -> [f64; 3] {
    let values = entry["world"]["translation"].as_array().expect("a translation");
    assert_eq!(values.len(), 3);
    [
        values[0].as_f64().unwrap(),
        values[1].as_f64().unwrap(),
        values[2].as_f64().unwrap(),
    ]
}

#[test]
fn a_frame_answers_every_joints_local_and_world_pose() {
    let asset = rigged_figure();
    let graph = json!({
        "times": { "start": 0, "end": 10, "step": 2 },
        "nodes": [
            { "id": "a", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "hold", "type": "freeze", "input": "a", "at": 0 },
            { "id": "place", "type": "move", "input": "hold", "joint": "torso_joint_1",
              "by": [[0.0, [0.0, 0.0, 0.0]], [10.0, [2.0, 0.0, 0.0]]] }
        ]
    });
    let mut server = Server::new();
    let described = dispatch(&mut server, "describe", json!({ "asset": asset.to_string_lossy() }));
    let joint_count = described["skeletons"][0]["joints"].as_array().unwrap().len();

    let at = |server: &mut Server, time: f64| {
        dispatch(server, "frame", json!({ "graph": graph, "time": time }))
    };
    let start = at(&mut server, 0.0);
    assert_eq!(start["time"], json!(0.0));
    assert_eq!(start["skeleton"]["path"], described["skeletons"][0]["path"]);
    assert_eq!(
        start["skeleton"]["joints"].as_array().unwrap().len(),
        joint_count
    );

    let torso = joint(&start, "torso_joint_1");
    assert_eq!(torso["part"], json!("a"));
    assert_eq!(torso["qualified"], json!("a:torso_joint_1"));
    assert!(joint(&start, "torso_joint_2")["parent"].is_string());
    assert_eq!(torso["local"]["rotation"].as_array().unwrap().len(), 4);
    assert_eq!(torso["local"]["translation"].as_array().unwrap().len(), 3);
    assert_eq!(torso["local"]["scale"].as_array().unwrap().len(), 3);
    let basis = torso["world"]["basis"].as_array().expect("a basis");
    assert_eq!(basis.len(), 3);
    assert!(basis.iter().all(|column| column.as_array().unwrap().len() == 3));

    // The move is a placement: the joint's world position carries it and its
    // local pose is the clip's own.
    let placed = at(&mut server, 10.0);
    let before = translation(joint(&start, "torso_joint_1"));
    let after = translation(joint(&placed, "torso_joint_1"));
    let moved = [after[0] - before[0], after[1] - before[1], after[2] - before[2]];
    assert!(
        (moved[0] - 2.0).abs() < 1.0e-3 && moved[1].abs() < 1.0e-3 && moved[2].abs() < 1.0e-3,
        "the move put the joint {moved:?} from where it was"
    );
    // The moved joint's own local translation is the placement; the child's
    // local pose stays the clip's.
    assert_eq!(
        joint(&placed, "torso_joint_2")["local"],
        joint(&start, "torso_joint_2")["local"]
    );
    // A child of the moved joint travels with it.
    let child_before = translation(joint(&start, "torso_joint_2"));
    let child_after = translation(joint(&placed, "torso_joint_2"));
    assert!((child_after[0] - child_before[0] - 2.0).abs() < 1.0e-3);

    // One joint, by any name it answers to.
    for name in ["torso_joint_1", "a:torso_joint_1", "torso_joint_1"] {
        let only = dispatch(
            &mut server,
            "frame",
            json!({ "graph": graph, "time": 10.0, "joint": [name] }),
        );
        assert_eq!(only["skeleton"]["joints"].as_array().unwrap().len(), 1);
        assert_eq!(only["skeleton"]["joints"][0]["qualified"], json!("a:torso_joint_1"));
    }
    assert!(
        server
            .dispatch("frame", json!({ "graph": graph, "time": 10.0, "joint": ["nope"] }))
            .is_err(),
        "an unknown joint is refused"
    );

    // Skinning matrices only when asked for.
    assert!(joint(&start, "torso_joint_1").get("skinning").is_none());
    let skinned = dispatch(
        &mut server,
        "frame",
        json!({ "graph": graph, "time": 0.0, "joint": ["torso_joint_1"], "skinning": true }),
    );
    let skin = skinned["skeleton"]["joints"][0]["skinning"].as_array().unwrap();
    assert_eq!(skin.len(), 4);
    assert!(skin.iter().all(|row| row.as_array().unwrap().len() == 4));

    // The node cache answers the same frame again.
    let again = at(&mut server, 10.0);
    assert!(
        again["cache"]["hits"].as_u64().unwrap_or(0) > 0,
        "the second frame of the same graph answered nothing from the cache: {}",
        again["cache"]
    );
}

#[test]
fn a_graph_authored_bone_is_a_joint_of_the_frame_and_is_left_out_of_a_bake() {
    let asset = rigged_figure();
    let graph = json!({
        "times": { "start": 0, "end": 10, "step": 5 },
        "nodes": [
            { "id": "a", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "t", "type": "bone", "joint": "Target", "at": [1.0, 2.0, 3.0] },
            { "id": "rig", "type": "merge", "inputs": ["a", "t"] },
            { "id": "hold", "type": "freeze", "input": "rig", "at": 0.0 },
            { "id": "spin", "type": "turn", "input": "hold", "joint": "t:Target",
              "axis": { "world": [0.0, 0.0, 1.0] }, "angle": [[0.0, 0.0], [10.0, 1.5707963]] }
        ]
    });
    let mut server = Server::new();
    let frame = dispatch(
        &mut server,
        "frame",
        json!({ "graph": graph, "time": 10.0, "joint": ["t:Target"] }),
    );
    let bone = &frame["skeleton"]["joints"][0];
    assert_eq!(bone["qualified"], json!("t:Target"));
    assert_eq!(bone["world"]["translation"], json!([1.0, 2.0, 3.0]));
    let basis = bone["world"]["basis"].as_array().unwrap();
    assert!(
        (basis[0][0].as_f64().unwrap()).abs() < 1.0e-4
            && (basis[0][1].as_f64().unwrap() - 1.0).abs() < 1.0e-4,
        "the turn did not reach the authored bone: {basis:?}"
    );

    // Baking writes the characters' assets only: the authored bone has no
    // asset file to be written into, and is left out.
    let directory = std::env::temp_dir().join(format!(
        "agent-animation-frame-bone-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let output = directory.join("baked.usdc");
    let report = dispatch(
        &mut server,
        "run_graph",
        json!({ "graph": graph, "out": output.to_string_lossy() }),
    );
    assert_eq!(report["bake"]["skipped"], json!([]));
    assert!(report["bake"]["keys"].as_u64().unwrap_or(0) > 0);
    assert!(output.is_file());
    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn an_assets_frame_answers_its_blend_shape_weights() {
    let asset = workspace().join("assets/vrm/Seed-san/Seed-san.usdc");
    let mut server = Server::new();
    let described = dispatch(&mut server, "describe", json!({ "asset": asset.to_string_lossy() }));
    let channels = described["clips"][0]["channels"]
        .as_array()
        .expect("the asset speaks blend shape channels");
    assert!(!channels.is_empty());
    let channel = channels[0]["name"].as_str().unwrap().to_owned();

    let frame = dispatch(
        &mut server,
        "frame",
        json!({ "asset": asset.to_string_lossy(), "time": 0.0 }),
    );
    let weights = frame["skeleton"]["blend_shapes"].as_array().unwrap();
    assert_eq!(weights.len(), channels.len());
    assert_eq!(weights[0]["name"], json!(channel));
    assert!(weights[0]["weight"].is_number());

    let only = dispatch(
        &mut server,
        "frame",
        json!({ "asset": asset.to_string_lossy(), "time": 0.0, "channel": [channel] }),
    );
    assert_eq!(only["skeleton"]["blend_shapes"].as_array().unwrap().len(), 1);
    assert_eq!(only["skeleton"]["blend_shapes"][0]["name"], json!(channel));
}
