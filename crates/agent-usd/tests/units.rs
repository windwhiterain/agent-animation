//! Unit conversion of the repository's real character assets: lengths scale
//! with the units, everything that is not a length keeps its value and shape.

use std::path::{Path, PathBuf};

use agent_usd::units::{convert, read, USD_DEFAULT_METERS_PER_UNIT};
use agent_usd::{CharacterScene, Stage};
use glam::Mat4;

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn asset(relative: &str) -> PathBuf {
    repository().join("assets").join(relative)
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "agent-usd-units-it-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("temp directory");
    directory
}

fn scaled_matrix(matrix: Mat4, factor: f32) -> Mat4 {
    let mut expected = matrix;
    expected.w_axis.x *= factor;
    expected.w_axis.y *= factor;
    expected.w_axis.z *= factor;
    expected
}

fn close_matrix(left: Mat4, right: Mat4) -> bool {
    left.to_cols_array()
        .into_iter()
        .zip(right.to_cols_array())
        .all(|(left, right)| (left - right).abs() <= 1.0e-4 * (1.0 + right.abs()))
}

#[test]
fn rocketbox_conversion_preserves_rig_clip_and_blend_shapes() {
    let source = asset("rocketbox/Female_Adult_13/Female_Adult_13.usdc");
    let directory = scratch("rocketbox");
    let output = directory.join("rocketbox_m.usdc");

    let conversion = convert(&source, &output, 1.0).expect("convert");
    assert!((conversion.from_meters_per_unit - 0.01).abs() < 1.0e-12);
    assert!((conversion.to_meters_per_unit - 1.0).abs() < 1.0e-12);
    assert!((conversion.scale - 0.01).abs() < 1.0e-12);
    assert!(conversion.skipped.is_empty(), "{:?}", conversion.skipped);
    assert!(conversion.attributes_scaled > 175, "the 175 blend shapes plus the rig");

    let before_stage = Stage::open(&source).expect("open source");
    let before_units = read(&before_stage).expect("units");
    let before = CharacterScene::import(&before_stage).expect("import source");
    let after_stage = Stage::open(&output).expect("open output");
    let after_units = read(&after_stage).expect("units");
    assert!(after_units.authored);
    assert!((after_units.meters_per_unit - 1.0).abs() < 1.0e-12);
    assert_eq!(after_units.up_axis, before_units.up_axis);
    let after = CharacterScene::import(&after_stage).expect("import output");
    let mut textured = 0usize;
    for mesh in &after.meshes {
        if let Some(texture) = mesh
            .material
            .as_ref()
            .and_then(|material| material.base_color_texture.as_ref())
        {
            assert!(
                std::path::Path::new(&texture.path).is_file(),
                "converted stage texture {} should be copied beside the output",
                texture.path
            );
            textured += 1;
        }
    }
    assert!(textured >= 3, "the three Rocketbox submeshes carry textures");

    let s = 0.01f32;
    assert_eq!(after.skeletons.len(), before.skeletons.len());
    let (a, b) = (&before.skeletons[0], &after.skeletons[0]);
    assert_eq!(b.joints, a.joints);
    assert_eq!(b.parents, a.parents);
    assert_eq!(b.path, a.path);
    assert_eq!(b.clip, a.clip);
    assert_eq!(b.bind.len(), a.bind.len());
    for (left, right) in a.bind.iter().zip(&b.bind) {
        assert!(close_matrix(scaled_matrix(*left, s), *right), "bind");
    }
    for (left, right) in a.rest_local.iter().zip(&b.rest_local) {
        assert!(close_matrix(scaled_matrix(*left, s), *right), "rest");
    }
    assert!(close_matrix(scaled_matrix(a.to_world, s), b.to_world));

    assert_eq!(after.meshes.len(), before.meshes.len());
    assert_eq!(
        after
            .meshes
            .iter()
            .map(|mesh| mesh.positions.len())
            .sum::<usize>(),
        4760
    );
    for (mesh_a, mesh_b) in before.meshes.iter().zip(&after.meshes) {
        assert_eq!(mesh_b.path, mesh_a.path);
        assert_eq!(mesh_b.positions.len(), mesh_a.positions.len());
        assert_eq!(mesh_b.indices, mesh_a.indices);
        for (left, right) in mesh_a.positions.iter().zip(&mesh_b.positions) {
            for axis in 0..3 {
                assert!(
                    (left[axis] * s - right[axis]).abs() <= 1.0e-4 * (1.0 + right[axis].abs()),
                    "point {left:?} vs {right:?}"
                );
            }
        }
        assert!(close_matrix(
            scaled_matrix(mesh_a.skin.geom_bind, s),
            mesh_b.skin.geom_bind
        ));
        assert_eq!(mesh_b.skin.joint_indices, mesh_a.skin.joint_indices);
        assert_eq!(mesh_b.skin.joint_weights, mesh_a.skin.joint_weights);
    }

    // The 175 blend shape channels and every sparse offset survive, scaled.
    assert_eq!(before.clips[0].channels.len(), 175);
    assert_eq!(after.clips[0].channels, before.clips[0].channels);
    assert_eq!(after.clips[0].channel_weights.len(), 175);
    for (left, right) in before.clips[0]
        .channel_weights
        .iter()
        .zip(&after.clips[0].channel_weights)
    {
        assert_eq!(left.values, right.values);
        assert_eq!(left.times, right.times);
    }
    let offsets_before: usize = before
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter())
        .map(|shape| shape.offsets.len())
        .sum();
    let offsets_after: usize = after
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter())
        .map(|shape| shape.offsets.len())
        .sum();
    assert!(offsets_before >= 328_701);
    assert_eq!(offsets_after, offsets_before);
    for (mesh_a, mesh_b) in before.meshes.iter().zip(&after.meshes) {
        assert_eq!(mesh_b.blend_shapes.len(), mesh_a.blend_shapes.len());
        for (shape_a, shape_b) in mesh_a.blend_shapes.iter().zip(&mesh_b.blend_shapes) {
            assert_eq!(shape_b.channel, shape_a.channel);
            assert_eq!(shape_b.point_indices, shape_a.point_indices);
            for (left, right) in shape_a.offsets.iter().zip(&shape_b.offsets) {
                for axis in 0..3 {
                    assert!(
                        (left[axis] * s - right[axis]).abs()
                            <= 1.0e-4 * (1.0 + right[axis].abs()),
                        "offset {left:?} vs {right:?}"
                    );
                }
            }
        }
    }

    // The static clip's translations are lengths; its rotations and scales are not.
    let (clip_a, clip_b) = (&before.clips[0], &after.clips[0]);
    assert_eq!(clip_b.tracks.len(), clip_a.tracks.len());
    for (track_a, track_b) in clip_a.tracks.iter().zip(&clip_b.tracks) {
        assert_eq!(track_b.rotations.values, track_a.rotations.values);
        assert_eq!(track_b.scales.values, track_a.scales.values);
        for (left, right) in track_a.translations.values.iter().zip(&track_b.translations.values) {
            for axis in 0..3 {
                assert!(
                    (left[axis] * s as f64 - right[axis]).abs()
                        <= 1.0e-4 * (1.0 + right[axis].abs()),
                    "translation {left:?} vs {right:?}"
                );
            }
        }
    }

    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn every_open_asset_converts_to_metres_and_back_without_losing_its_rig() {
    let cases = [
        ("khronos/Fox/Fox.walk.usdc", 0.01),
        ("khronos/CesiumMan/CesiumMan.usdc", 1.0),
        ("rocketbox/Female_Adult_13/Female_Adult_13.usdc", 0.01),
        ("quaternius/Superhero_Female/Superhero_Female.usdc", 1.0),
        ("kaykit/Barbarian/Barbarian.usdc", 1.0),
        ("vrm/Seed-san/Seed-san.usdc", 1.0),
    ];
    let directory = scratch("all");
    for (index, (relative, expected_unit)) in cases.into_iter().enumerate() {
        let source = asset(relative);
        if !source.is_file() {
            eprintln!("skipping {relative}: not present");
            continue;
        }
        let stage = Stage::open(&source).expect("open");
        let units = read(&stage).expect("units");
        assert!(
            (units.meters_per_unit - expected_unit).abs() < 1.0e-9,
            "{relative}: {}",
            units.meters_per_unit
        );
        let before = CharacterScene::import(&stage).expect("import");
        let metres = directory.join(format!("{index}_m.usdc"));
        let cm = directory.join(format!("{index}_cm.usdc"));
        convert(&source, &metres, 1.0).expect("to metres");
        convert(&metres, &cm, 0.01).expect("to centimetres");
        let back = CharacterScene::import(&Stage::open(&cm).expect("open back")).expect("import back");
        let factor = expected_unit as f32 * 100.0;
        assert_eq!(back.skeletons.len(), before.skeletons.len(), "{relative}");
        for (a, b) in before.skeletons.iter().zip(&back.skeletons) {
            assert_eq!(b.joints, a.joints, "{relative}");
            assert_eq!(b.parents, a.parents, "{relative}");
            for (left, right) in a.bind.iter().zip(&b.bind) {
                assert!(close_matrix(scaled_matrix(*left, factor), *right), "{relative} bind");
            }
        }
        assert_eq!(back.meshes.len(), before.meshes.len(), "{relative}");
        for (a, b) in before.meshes.iter().zip(&back.meshes) {
            assert_eq!(b.positions.len(), a.positions.len(), "{relative}");
            assert_eq!(b.blend_shapes.len(), a.blend_shapes.len(), "{relative}");
            for (left, right) in a.positions.iter().zip(&b.positions) {
                for axis in 0..3 {
                    assert!(
                        (left[axis] * factor - right[axis]).abs()
                            <= 2.0e-3 * (1.0 + right[axis].abs()),
                        "{relative} point {left:?} vs {right:?}"
                    );
                }
            }
        }
    }
    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn an_asset_without_meters_per_unit_reads_as_usd_default_centimetres() {
    let source = repository().join("examples/HumanFemale.static.usdc");
    if !source.is_file() {
        return;
    }
    let stage = Stage::open(&source).expect("open");
    let units = read(&stage).expect("units");
    assert!((units.meters_per_unit - USD_DEFAULT_METERS_PER_UNIT).abs() < 1.0e-12);
    let _ = Path::new(&source);
}
