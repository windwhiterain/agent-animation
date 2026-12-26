//! End-to-end checks for the daemon's run_graph / describe / units commands:
//! a merged graph writes every imported character into one stage, a camera
//! bone in the same asset is keyed in place, and converted assets merge.

use std::path::{Path, PathBuf};

use agent_animation_daemon::server::Server;
use agent_usd::{CharacterScene, Stage};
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

fn temp_directory(tag: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "agent-animation-daemon-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::remove_dir_all(&directory).ok();
    std::fs::create_dir_all(&directory).expect("temp directory");
    directory
}

fn dispatch(server: &mut Server, command: &str, args: Value) -> Value {
    server
        .dispatch(command, args)
        .unwrap_or_else(|error| panic!("{command} failed: {error}"))
}

fn run_graph(server: &mut Server, graph: &Value, output: &Path) -> Value {
    dispatch(
        server,
        "run_graph",
        json!({ "graph": graph, "out": output.to_string_lossy() }),
    )
}

#[test]
fn a_merged_two_character_graph_bakes_both_characters_into_one_stage() {
    let directory = temp_directory("two-characters");
    let output = directory.join("two.usdc");
    let asset = rigged_figure();
    let graph = json!({
        "times": { "start": 0, "end": 30, "step": 10 },
        "nodes": [
            { "id": "a", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "b", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "rig", "type": "merge", "inputs": ["a", "b"] },
            { "id": "hold", "type": "freeze", "input": "rig", "at": 0 },
            { "id": "place_b", "type": "move", "input": "hold",
              "joint": "b:torso_joint_1", "by": [2.0, 0.0, 0.0] }
        ]
    });
    let mut server = Server::new();
    let report = run_graph(&mut server, &graph, &output);
    assert_eq!(report["bake"]["skipped"], json!([]));
    assert_eq!(report["bake"]["skipped_channels"], json!([]));
    assert!(report["bake"]["keys"].as_u64().unwrap_or(0) > 0);
    assert!(output.is_file());
    assert!(std::fs::metadata(&output).expect("the output exists").len() > 0);

    let stage = Stage::open(&output).expect("open the baked stage");
    let scene = CharacterScene::import(&stage).expect("import the baked stage");
    assert_eq!(scene.skeletons.len(), 2);
    assert_eq!(scene.clips.len(), 2);
    assert_eq!(scene.meshes.len(), 2);
    assert_eq!(scene.skeletons[0].path, "/Z_UP/Armature/Armature");
    assert_eq!(scene.skeletons[1].path, "/b/Z_UP/Armature/Armature");
    assert_eq!(scene.clips[0].path, "/Z_UP/Armature/Armature/Anim_0");
    assert_eq!(scene.clips[1].path, "/b/Z_UP/Armature/Armature/Anim_0");
    assert_eq!(scene.meshes[0].skin.skeleton, 0);
    assert_eq!(scene.meshes[1].skin.skeleton, 1);
    assert!(scene.clip_maps[0].is_some());
    assert!(scene.clip_maps[1].is_some());
    for clip in &scene.clips {
        assert!(
            clip.sample_times().len() > 1,
            "clip {} was not keyed",
            clip.path
        );
    }

    let first_start = scene.evaluate(0, 0.0);
    let second_start = scene.evaluate(1, 0.0);
    let first_later = scene.evaluate(0, 30.0);
    let second_later = scene.evaluate(1, 30.0);
    assert_eq!(first_start.world.len(), second_start.world.len());
    assert!(first_start.world.len() > 1);
    let shift = second_start.world[0].w_axis.truncate() - first_start.world[0].w_axis.truncate();
    assert!(
        (shift.x - 2.0).abs() < 1.0e-3 && shift.y.abs() < 1.0e-3 && shift.z.abs() < 1.0e-3,
        "the second root is not offset by 2 on X: {shift:?}"
    );
    for (joint, (first, second)) in first_later.world.iter().zip(&second_later.world).enumerate() {
        let expected = first.w_axis.truncate() + glam::Vec3::X * 2.0;
        let actual = second.w_axis.truncate();
        assert!(
            (actual - expected).length() < 1.0e-3,
            "joint {joint} at 30: {actual:?} against {expected:?}"
        );
    }
    for (first, later) in first_start.world.iter().zip(&first_later.world) {
        assert!(
            (first.w_axis.truncate() - later.w_axis.truncate()).length() < 1.0e-3,
            "the freeze did not hold the first character still"
        );
    }

    let described = dispatch(
        &mut server,
        "describe",
        json!({ "asset": output.to_string_lossy() }),
    );
    assert_eq!(described["skeletons"].as_array().unwrap().len(), 2);
    assert_eq!(described["meshes"], 2);

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_single_character_graph_keeps_the_old_output_shape() {
    let directory = temp_directory("one-character");
    let output = directory.join("one.usdc");
    let asset = rigged_figure();
    let graph = json!({
        "times": { "start": 0, "end": 30, "step": 10 },
        "nodes": [
            { "id": "a", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "hold", "type": "freeze", "input": "a", "at": 0 },
            { "id": "place", "type": "move", "input": "hold",
              "joint": "torso_joint_1", "by": [0.0, 1.0, 0.0] }
        ]
    });
    let mut server = Server::new();
    let report = run_graph(&mut server, &graph, &output);
    assert_eq!(report["bake"]["skipped"], json!([]));
    let stage = Stage::open(&output).expect("open the baked stage");
    let scene = CharacterScene::import(&stage).expect("import the baked stage");
    assert_eq!(scene.skeletons.len(), 1);
    assert_eq!(scene.clips.len(), 1);
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.skeletons[0].path, "/Z_UP/Armature/Armature");
    assert_eq!(scene.meshes[0].skin.skeleton, 0);
    let pose = scene.evaluate(0, 0.0);
    assert!(pose.world.len() > 1);

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn a_camera_bone_in_the_same_asset_is_keyed_in_place() {
    let directory = temp_directory("camera-bone");
    let output = directory.join("camera.usdc");
    let copy = directory.join("with_camera.usdc");
    let asset = rigged_figure();
    let mut server = Server::new();
    dispatch(
        &mut server,
        "camera_add",
        json!({
            "asset": asset.to_string_lossy(),
            "out": copy.to_string_lossy(),
            "yaw": 0.65,
            "pitch": 0.25,
            "distance": 2.0,
            "start": 0.0,
            "end": 30.0,
        }),
    );
    let graph = json!({
        "times": { "start": 0, "end": 30, "step": 10 },
        "nodes": [
            { "id": "a", "type": "import", "asset": copy.to_string_lossy() },
            { "id": "cam", "type": "import", "asset": copy.to_string_lossy(),
              "skeleton": "/CameraRig/Camera" },
            { "id": "rig", "type": "merge", "inputs": ["a", "cam"] },
            { "id": "hold", "type": "freeze", "input": "rig", "at": 0 },
            { "id": "orbit", "type": "pivot", "input": "hold", "joint": "cam:Camera",
              "about": { "point": [0.0, 0.0, 1.0] }, "axis": [0.0, 0.0, 1.0],
              "angle": [[0.0, 0.0], [30.0, 0.6]] }
        ]
    });
    let report = run_graph(&mut server, &graph, &output);
    assert_eq!(report["bake"]["skipped"], json!([]));
    assert!(report["bake"]["keys"].as_u64().unwrap_or(0) > 0);

    let stage = Stage::open(&output).expect("open the baked stage");
    let scene = CharacterScene::import(&stage).expect("import the baked stage");
    assert_eq!(scene.skeletons.len(), 2, "the asset was copied twice");
    assert_eq!(scene.skeletons[0].path, "/Z_UP/Armature/Armature");
    assert_eq!(scene.skeletons[1].path, "/CameraRig/Camera");
    assert!(
        scene
            .clips
            .iter()
            .find(|clip| clip.path.contains("CameraAnim"))
            .map(|clip| clip.sample_times().len() > 2)
            .unwrap_or(false),
        "the camera clip was not keyed"
    );
    let camera = agent_usd::camera::find(&scene).expect("the baked stage keeps its camera bone");
    assert_eq!(scene.skeletons[camera].path, "/CameraRig/Camera");
    let start = scene.evaluate(camera, 0.0).world[0].w_axis.truncate();
    let end = scene.evaluate(camera, 30.0).world[0].w_axis.truncate();
    assert!(
        (end - start).length() > 1.0e-2,
        "the camera bone did not move: {start:?} -> {end:?}"
    );

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn converted_asset_beside_the_graph_merges_and_bakes_with_a_metres_asset() {
    let directory = temp_directory("units-merge");
    let source = workspace().join("assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc");
    let converted = directory.join("rocketbox_m.usdc");
    let converted_str = converted.to_string_lossy().into_owned();
    let mut server = Server::new();

    let info = dispatch(
        &mut server,
        "units",
        json!({ "asset": source.to_string_lossy() }),
    );
    assert!(info["metersPerUnit"].as_f64().unwrap() < 0.05);
    assert!(info["unit"].as_str().unwrap().contains("centimet"));

    let report = dispatch(
        &mut server,
        "units",
        json!({ "asset": source.to_string_lossy(), "out": converted_str, "to": "m" }),
    );
    assert_eq!(report["metersPerUnit"]["to"].as_f64(), Some(1.0));
    assert!((report["metersPerUnit"]["scale"].as_f64().unwrap() - 0.01).abs() < 1.0e-12);
    assert!(report["attributesScaled"].as_u64().unwrap() > 175);
    assert!(converted.is_file());

    let graph = directory.join("graph.json");
    let cesium = workspace().join("assets/khronos/CesiumMan/CesiumMan.usdc");
    let graph_text = json!({
        "times": { "start": 1, "end": 12, "step": 1 },
        "nodes": [
            { "id": "a", "type": "import", "asset": cesium.to_string_lossy() },
            { "id": "b", "type": "import", "asset": "rocketbox_m.usdc" },
            { "id": "ha", "type": "freeze", "input": "a", "at": 1 },
            { "id": "hb", "type": "freeze", "input": "b", "at": 1 },
            { "id": "both", "type": "merge", "inputs": ["ha", "hb"] }
        ]
    })
    .to_string();
    std::fs::write(&graph, &graph_text).expect("write graph");
    let merged = directory.join("merged.usdc");
    let merged_str = merged.to_string_lossy().into_owned();
    let bake = dispatch(
        &mut server,
        "run_graph",
        json!({ "graph": graph.to_string_lossy(), "out": merged_str }),
    );
    assert_eq!(bake["bake"]["skipped"].as_array().unwrap().len(), 0, "{bake}");
    assert!(bake["bake"]["keys"].as_u64().unwrap() > 0);
    assert!(merged.is_file());

    let description = dispatch(
        &mut server,
        "describe",
        json!({ "asset": merged_str }),
    );
    assert_eq!(description["meshes"].as_u64(), Some(4));
    let stage = Stage::open(&merged).expect("open merged");
    let scene = CharacterScene::import(&stage).expect("import merged");
    let mut textured = 0usize;
    for mesh in &scene.meshes {
        if let Some(texture) = mesh
            .material
            .as_ref()
            .and_then(|material| material.base_color_texture.as_ref())
        {
            assert!(
                Path::new(&texture.path).is_file(),
                "merged texture {} should be reachable",
                texture.path
            );
            textured += 1;
        }
    }
    assert!(textured >= 4, "both characters keep their base-colour textures");
    assert_eq!(description["skeletons"].as_array().unwrap().len(), 2);

    std::fs::remove_dir_all(&directory).ok();
}
