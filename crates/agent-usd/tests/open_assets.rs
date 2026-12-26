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
        ("khronos/Fox/Fox.walk.usdc", 24, (1.0, 1.0), 1728),
        ("khronos/CesiumMan/CesiumMan.usdc", 19, (1.0, 1.0), 3273),        ("khronos/RiggedFigure/RiggedFigure.usdc", 19, (1.0, 1.0), 370),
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
    // Fox and CesiumMan carry a base-colour image; RiggedFigure has none.
    let fox = import("khronos/Fox/Fox.walk.usdc");
    let fox_texture = fox.meshes[0]
        .material
        .as_ref()
        .and_then(|hint| hint.base_color_texture.as_ref())
        .expect("Fox has a base-colour texture");
    assert!(fox_texture.file.ends_with("Image_0.png"), "{}", fox_texture.file);
    assert!(std::path::Path::new(&fox_texture.path).is_file(), "{}", fox_texture.path);
    assert!(fox_texture.srgb);
    assert_eq!(fox_texture.uv_primvar, "st");
    assert_eq!(fox_texture.scale, [1.0; 4]);
    assert_eq!(fox_texture.bias, [0.0; 4]);
    assert!(fox.meshes[0].uvs.as_ref().is_some_and(|uvs| uvs.len() == 1728));
    let cesium = import("khronos/CesiumMan/CesiumMan.usdc");
    let cesium_texture = cesium.meshes[0]
        .material
        .as_ref()
        .and_then(|hint| hint.base_color_texture.as_ref())
        .expect("CesiumMan has a base-colour texture");
    assert!(cesium_texture.file.ends_with("Image_0.jpg"), "{}", cesium_texture.file);
    assert!(std::path::Path::new(&cesium_texture.path).is_file());
    let rigged = import("khronos/RiggedFigure/RiggedFigure.usdc");
    assert!(
        rigged.meshes[0]
            .material
            .as_ref()
            .and_then(|hint| hint.base_color_texture.as_ref())
            .is_none(),
        "RiggedFigure ships no image map"
    );
}
#[test]
fn the_quaternius_bodies_import_with_their_hair_and_eyes() {
    for (file, points) in [
        ("quaternius/Superhero_Male/Superhero_Male.usdc", 9240usize),
        ("quaternius/Superhero_Female/Superhero_Female.usdc", 11924),
    ] {
        let scene = import(file);
        assert_eq!(scene.skeletons.len(), 1, "{file}: skeletons");
        assert_eq!(scene.skeletons[0].joint_count(), 65, "{file}: joints");
        assert_eq!(scene.clips.len(), 1, "{file}: clips");
        assert_eq!(
            scene.clips[0].stage_range,
            Some((1.0, 1.0)),
            "{file}: stage range"
        );
        assert_eq!(scene.meshes.len(), 4, "{file}: meshes");
        assert_eq!(
            scene.meshes.iter().map(|mesh| mesh.positions.len()).sum::<usize>(),
            points,
            "{file}: points"
        );
        assert!(
            scene.meshes.iter().all(|mesh| mesh.blend_shapes.is_empty()),
            "{file}: blend shapes"
        );
        assert!(scene.clips[0].channels.is_empty(), "{file}: channels");
        for mesh in &scene.meshes {
            assert!(
                mesh.material.as_ref().and_then(|hint| hint.display_color).is_some(),
                "{file}: {} has a displayColor",
                mesh.path
            );
            let texture = mesh
                .material
                .as_ref()
                .and_then(|hint| hint.base_color_texture.as_ref())
                .unwrap_or_else(|| panic!("{file}: {} has a texture", mesh.path));
            assert!(std::path::Path::new(&texture.path).is_file(), "{file}: {}", texture.path);
            assert!(mesh.uvs.is_some(), "{file}: {} has UVs", mesh.path);
        }
    }
}

#[test]
fn the_kaykit_adventurers_import_each_character() {
    for (file, meshes, points) in [
        ("kaykit/Knight/Knight.usdc", 8usize, 4276usize),
        ("kaykit/Mage/Mage.usdc", 8, 3806),
        ("kaykit/Rogue/Rogue.usdc", 7, 3567),
        ("kaykit/Barbarian/Barbarian.usdc", 8, 3924),
    ] {
        let scene = import(file);
        assert_eq!(scene.skeletons.len(), 1, "{file}: skeletons");
        assert_eq!(scene.skeletons[0].joint_count(), 41, "{file}: joints");
        assert_eq!(scene.clips.len(), 1, "{file}: clips");
        assert_eq!(
            scene.clips[0].stage_range,
            Some((1.0, 1.0)),
            "{file}: stage range"
        );
        assert_eq!(scene.meshes.len(), meshes, "{file}: meshes");
        assert_eq!(
            scene.meshes.iter().map(|mesh| mesh.positions.len()).sum::<usize>(),
            points,
            "{file}: points"
        );
        assert!(
            scene.meshes.iter().all(|mesh| mesh.blend_shapes.is_empty()),
            "{file}: blend shapes"
        );
        assert!(scene.clips[0].channels.is_empty(), "{file}: channels");
        for mesh in &scene.meshes {
            assert!(
                mesh.material.as_ref().and_then(|hint| hint.display_color).is_some(),
                "{file}: {} has a displayColor",
                mesh.path
            );
            let texture = mesh
                .material
                .as_ref()
                .and_then(|hint| hint.base_color_texture.as_ref())
                .unwrap_or_else(|| panic!("{file}: {} has the shared texture", mesh.path));
            assert!(std::path::Path::new(&texture.path).is_file(), "{file}: {}", texture.path);
            assert!(mesh.uvs.is_some(), "{file}: {} has UVs", mesh.path);
        }
    }
}

#[test]
fn the_seed_san_vrm_imports_its_43_face_channels() {
    let scene = import("vrm/Seed-san/Seed-san.usdc");
    assert_eq!(scene.skeletons.len(), 1);
    assert_eq!(scene.skeletons[0].joint_count(), 132);
    assert_eq!(scene.clips.len(), 1);
    assert_eq!(scene.clips[0].stage_range, Some((1.0, 1.0)));
    // The 5 source meshes are split by their `GeomSubset` materials into
    // render submeshes (the split never drops or duplicates a point).
    assert_eq!(scene.meshes.len(), 21);
    assert_eq!(
        scene
            .meshes
            .iter()
            .map(|mesh| mesh.positions.len())
            .sum::<usize>(),
        34059
    );
    let shapes: Vec<_> = scene
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter())
        .collect();
    let shape_channels: std::collections::BTreeSet<&str> = shapes
        .iter()
        .map(|shape| shape.channel.as_str())
        .collect();
    assert_eq!(shape_channels.len(), 43, "all 43 blend shape channels survive");
    assert_eq!(scene.clips[0].channels.len(), 43, "blend shape channels");
    let offsets: usize = shapes.iter().map(|shape| shape.offsets.len()).sum();
    assert_eq!(offsets, 32_095, "the sparse offsets");
    assert!(
        shapes
            .iter()
            .all(|shape| shape.point_indices.len() == shape.offsets.len())
    );
    assert!(
        scene
            .meshes
            .iter()
            .any(|mesh| mesh.material.as_ref().and_then(|m| m.base_color_texture.as_ref()).is_some()),
        "some Seed-san material carries a base-colour texture"
    );
    for name in ["blink_L", "face_happy", "lip_a", "mouse_open"] {
        assert!(
            scene.clips[0].channel_index(name).is_some(),
            "missing channel {name}"
        );
    }
    for weights in &scene.clips[0].channel_weights {
        assert!(
            weights.values.iter().all(|weight| *weight == 0.0),
            "every channel of Seed-san rests at 0"
        );
    }
    for mesh in &scene.meshes {
        assert!(
            mesh.material.as_ref().and_then(|hint| hint.display_color).is_some(),
            "{} has a displayColor",
            mesh.path
        );
    }
}

#[test]
fn the_rocketbox_avatar_imports_its_face() {
    let scene = import("rocketbox/Female_Adult_13/Female_Adult_13.usdc");
    assert_eq!(scene.skeletons.len(), 1);
    assert_eq!(scene.skeletons[0].joint_count(), 80);
    assert_eq!(scene.clips.len(), 1);
    assert_eq!(scene.clips[0].stage_range, Some((1.0, 1.0)));
    // One source mesh with three GeomSubset materials (body, head, opacity).
    assert_eq!(scene.meshes.len(), 3);
    // A point on the border of two material subsets is copied into each
    // submesh (26 border points), so the sum is 4734 + 26.
    assert_eq!(
        scene
            .meshes
            .iter()
            .map(|mesh| mesh.positions.len())
            .sum::<usize>(),
        4760
    );
    let shapes: Vec<_> = scene
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter())
        .collect();
    let shape_channels: std::collections::BTreeSet<&str> = shapes
        .iter()
        .map(|shape| shape.channel.as_str())
        .collect();
    // 175 clip channels survive; two of the source BlendShape targets have no
    // non-zero offsets at all, so 173 targets carry any geometry after the
    // material split.
    assert_eq!(
        shape_channels.len(),
        173,
        "every non-empty blend shape channel survives"
    );
    assert_eq!(scene.clips[0].channels.len(), 175);
    let offsets: usize = shapes.iter().map(|shape| shape.offsets.len()).sum();
    assert!(
        offsets >= 328_701,
        "the sparse offsets ({offsets}) were not reduced"
    );
    assert!(
        shapes
            .iter()
            .all(|shape| {
                shape.point_indices.len() == shape.offsets.len()
            })
    );
    for mesh in &scene.meshes {
        assert!(mesh.uvs.is_some(), "{} has UVs", mesh.path);
        assert!(
            mesh.material
                .as_ref()
                .and_then(|hint| hint.base_color_texture.as_ref())
                .is_some(),
            "{} has a base-colour texture",
            mesh.path
        );
    }

    for name in [        "AK_09_EyeBlinkLeft",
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
