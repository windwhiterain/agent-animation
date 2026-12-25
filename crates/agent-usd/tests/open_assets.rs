//! The committed open-licence assets under `assets/`: they import as what
//! `assets/README.md` says they are. Unlike the `HumanFemale` tests beside this
//! one, these need no file outside the repository.

use std::path::PathBuf;

use agent_usd::{CharacterScene, Stage};

fn asset(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(relative)
}

fn import(relative: &str) -> CharacterScene {
    let stage =
        Stage::open(asset(relative)).unwrap_or_else(|error| panic!("open {relative}: {error}"));
    CharacterScene::import(&stage).unwrap_or_else(|error| panic!("import {relative}: {error}"))
}

#[test]
fn the_khronos_assets_import_one_skeleton_one_mesh_and_a_clip() {
    for (file, joints, range, points) in [
        ("khronos/Fox/Fox.walk.usdc", 24, (0.0, 17.0), 1728),
        ("khronos/Fox/Fox.run.usdc", 24, (0.0, 28.0), 1728),
        ("khronos/Fox/Fox.survey.usdc", 24, (0.0, 82.0), 1728),
        ("khronos/CesiumMan/CesiumMan.usdc", 19, (1.0, 48.0), 3273),
        ("khronos/RiggedFigure/RiggedFigure.usdc", 19, (0.0, 30.0), 370),
    ] {
        let scene = import(file);
        assert_eq!(scene.skeletons.len(), 1, "{file}: skeletons");
        assert_eq!(scene.skeletons[0].joint_count(), joints, "{file}: joints");
        assert_eq!(scene.clips.len(), 1, "{file}: clips");
        assert_eq!(
            scene.clips[0].stage_range,
            Some(range),
            "{file}: stage range"
        );
        assert_eq!(scene.meshes.len(), 1, "{file}: meshes");
        assert_eq!(scene.meshes[0].positions.len(), points, "{file}: points");
        assert!(scene.meshes[0].blend_shapes.is_empty(), "{file}: blend shapes");
        assert!(scene.clips[0].channels.is_empty(), "{file}: channels");
    }
}

#[test]
fn the_rocketbox_avatar_imports_its_face() {
    let scene = import("rocketbox/Female_Adult_13/Female_Adult_13.usdc");
    assert_eq!(scene.skeletons.len(), 1);
    assert_eq!(scene.skeletons[0].joint_count(), 80);
    assert_eq!(scene.clips.len(), 1);
    assert_eq!(scene.clips[0].stage_range, Some((1.0, 2.0)));
    assert_eq!(scene.meshes.len(), 1);

    let mesh = &scene.meshes[0];
    assert_eq!(mesh.positions.len(), 4734);
    assert_eq!(
        mesh.blend_shapes.len(),
        175,
        "every target resolves to a clip channel"
    );
    assert_eq!(scene.clips[0].channels.len(), 175);
    let offsets: usize = mesh
        .blend_shapes
        .iter()
        .map(|shape| shape.offsets.len())
        .sum();
    assert_eq!(offsets, 328_701, "the sparse offsets");
    assert!(
        mesh.blend_shapes
            .iter()
            .all(|shape| shape.point_indices.len() == shape.offsets.len())
    );

    for name in [
        "AK_09_EyeBlinkLeft",
        "AK_25_JawOpen",
        "AA_VI_01_PP",
        "AU_12_LipCornerPuller",
    ] {
        assert!(
            scene.clips[0].channel_index(name).is_some(),
            "missing channel {name}"
        );
    }
    for weights in &scene.clips[0].channel_weights {
        assert!(
            weights.values.iter().all(|weight| *weight == 0.0),
            "every channel of this avatar rests at 0"
        );
    }
}
