//! Authored curves vs operation-sampled curves in a composed stack.

use std::collections::HashMap;

use agent_animation_graph::{CurveComponent, CurveOrigin, Graph};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::Mat4;

fn scene() -> CharacterScene {
    let definition = SkeletonDef {
        path: "/Skel".to_owned(),
        joints: vec!["J".to_owned()],
        parents: vec![-1],
        bind: vec![Mat4::IDENTITY],
        rest_local: vec![Mat4::IDENTITY],
        to_world: Mat4::IDENTITY,
        clip: Some("/Anim".to_owned()),
    };
    let track = JointTrack {
        translations: Keys {
            times: vec![0.0, 2.5, 7.3, 10.0],
            values: vec![
                [0.0, 0.0, 0.0],
                [5.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                [30.0, 0.0, 0.0],
            ],
        },
        rotations: Keys::constant([1.0, 0.0, 0.0, 0.0]),
        scales: Keys::constant([1.0, 1.0, 1.0]),
    };
    let clip = ClipDef {
        path: "/Anim".to_owned(),
        joints: vec!["J".to_owned()],
        tracks: vec![track],
        channels: vec!["w".to_owned()],
        channel_weights: vec![Keys {
            times: vec![0.0, 2.5, 10.0],
            values: vec![0.0, 0.4, 1.0],
        }],
        stage_range: Some((0.0, 10.0)),
    };
    CharacterScene {
        skeletons: vec![definition],
        clips: vec![clip],
        meshes: Vec::new(),
        diagnostics: Vec::new(),
        clip_maps: vec![Some(ClipJointMap {
            clip: 0,
            joints: vec![Some(0)],
        })],
        authored_layers: Default::default(),
    }
}

fn compose(json: &str) -> agent_animation_graph::Stack {
    let mut sources = HashMap::new();
    sources.insert("char".to_owned(), scene());
    Graph::from_json(json)
        .expect("graph builds")
        .compose_with(sources)
        .expect("graph composes")
}

#[test]
fn a_step_grid_ignores_sparse_input_keys_and_touches_only_its_dofs() {
    let stack = compose(
        r#"{
          "times": { "start": 0, "end": 10, "step": 1 },
          "nodes": [
            { "id": "char", "type": "import", "asset": "mem.usda" },
            { "id": "hold", "type": "freeze", "input": "char", "at": 0 }
          ]
        }"#,
    );
    let expected: Vec<f64> = (0..=10).map(f64::from).collect();
    assert_eq!(stack.times(), expected.as_slice());

    // The touched translation curve is dense and uniform on the operation
    // grid — the base's non-grid keys 2.5 and 7.3 were not merged into it.
    let track = &stack.animation().tracks()[0];
    assert_eq!(track.translations.times, expected);
    assert_eq!(
        stack.animation().origin(0, CurveComponent::Translation),
        Some(CurveOrigin::Sampled)
    );
    // Freeze keys rotations too, so R is sampled even though the base R was
    // constant; the channel was never touched and stays sparse authored.
    assert_eq!(
        stack.animation().origin(0, CurveComponent::Rotation),
        Some(CurveOrigin::Sampled)
    );
    assert_eq!(
        stack.animation().channel_origin(0),
        Some(CurveOrigin::Authored)
    );
    assert_eq!(
        stack.animation().channel_tracks()[0].times,
        vec![0.0, 2.5, 10.0]
    );
}

#[test]
fn a_blendshape_operation_samples_channels_without_retiming_joint_curves() {
    let stack = compose(
        r#"{
          "times": { "start": 0, "end": 10, "step": 2 },
          "nodes": [
            { "id": "char", "type": "import", "asset": "mem.usda" },
            { "id": "face", "type": "blendshape", "input": "char",
              "channels": { "w": 0.75 } }
          ]
        }"#,
    );
    let expected = vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0];
    assert_eq!(stack.times(), expected.as_slice());
    assert_eq!(
        stack.animation().channel_origin(0),
        Some(CurveOrigin::Sampled)
    );
    assert_eq!(stack.animation().channel_tracks()[0].times, expected);
    for &t in &expected {
        assert!((stack.animation().channel(0, t) - 0.75).abs() < 1.0e-6);
    }

    // Joint translation was not part of this operation's delta: its sparse,
    // non-uniform authored curve survives verbatim.
    assert_eq!(
        stack.animation().origin(0, CurveComponent::Translation),
        Some(CurveOrigin::Authored)
    );
    assert_eq!(
        stack.animation().tracks()[0].translations.times,
        vec![0.0, 2.5, 7.3, 10.0]
    );
}
