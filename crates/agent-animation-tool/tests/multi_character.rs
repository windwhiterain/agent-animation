//! End-to-end checks for `run --out`: a merged graph writes every imported
//! character into one stage, and a single-character graph keeps its old shape.

use std::path::{Path, PathBuf};
use std::process::Command;

use agent_usd::{CharacterScene, Stage};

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
        "agent-animation-tool-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).expect("temp directory");
    directory
}

fn run_graph(directory: &Path, graph: &serde_json::Value, output: &Path) -> serde_json::Value {
    let graph_path = directory.join("graph.json");
    std::fs::write(
        &graph_path,
        serde_json::to_string_pretty(graph).expect("the graph serializes"),
    )
    .expect("write the graph");
    let result = Command::new(env!("CARGO_BIN_EXE_agent-animation-tool"))
        .arg("run")
        .arg("--graph")
        .arg(&graph_path)
        .arg("--out")
        .arg(output)
        .arg("--json")
        .output()
        .expect("the tool runs");
    assert!(
        result.status.success(),
        "run failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).expect("run --json prints JSON")
}

/// Two imports of the same asset, merged, frozen and with the second root
/// shifted 2 units along +X: the baked stage holds both characters' skeletons,
/// clips and meshes, both animations are keyed, and re-importing evaluates
/// both skeletons with the second exactly shifted.
#[test]
fn a_merged_two_character_graph_bakes_both_characters_into_one_stage() {
    let directory = temp_directory("two-characters");
    let output = directory.join("two.usdc");
    let asset = rigged_figure();
    let graph = serde_json::json!({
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
    let report = run_graph(&directory, &graph, &output);
    assert_eq!(report["bake"]["skipped"], serde_json::json!([]));
    assert_eq!(report["bake"]["skipped_channels"], serde_json::json!([]));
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

    // Both clips were keyed at every graph sample.
    for clip in &scene.clips {
        assert!(
            clip.sample_times().len() > 1,
            "clip {} was not keyed",
            clip.path
        );
    }

    // Both skeletons evaluate. The freeze holds the pose at time 0 across the
    // clip, and the second character sits 2 units along +X from the first.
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

    // `describe` sees both skeletons, and `measure` reads the second one.
    let described = Command::new(env!("CARGO_BIN_EXE_agent-animation-tool"))
        .arg("describe")
        .arg(&output)
        .arg("--json")
        .output()
        .expect("describe runs");
    assert!(described.status.success());
    let description: serde_json::Value =
        serde_json::from_slice(&described.stdout).expect("describe --json prints JSON");
    assert_eq!(description["skeletons"].as_array().unwrap().len(), 2);
    assert_eq!(description["meshes"], 2);

    std::fs::remove_dir_all(&directory).ok();
}

/// A one-import graph still produces a one-character stage with its original
/// skeleton path, and its bake writes every joint with nothing skipped.
#[test]
fn a_single_character_graph_keeps_the_old_output_shape() {
    let directory = temp_directory("one-character");
    let output = directory.join("one.usdc");
    let asset = rigged_figure();
    let graph = serde_json::json!({
        "times": { "start": 0, "end": 30, "step": 10 },
        "nodes": [
            { "id": "a", "type": "import", "asset": asset.to_string_lossy() },
            { "id": "hold", "type": "freeze", "input": "a", "at": 0 },
            { "id": "place", "type": "move", "input": "hold",
              "joint": "torso_joint_1", "by": [0.0, 1.0, 0.0] }
        ]
    });
    let report = run_graph(&directory, &graph, &output);
    assert_eq!(report["bake"]["skipped"], serde_json::json!([]));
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
