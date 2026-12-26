//! The blendshape node: channels in the animation, the node that keys them,
//! and the bake back into the clip.
//!
//! These tests read `examples/HumanFemale.walk.usdc`, the one asset that carries
//! a face: the CharacterScene import tests read it too.

use agent_animation::{FaceAliases, MainAxes};
use agent_animation_graph::{Animation, Graph, Rig, bake, describe};
use agent_usd::{CharacterScene, Stage};

const JAW: &str = "HumanFemale:Anim:Face:Mouth:JawDrop";
const LID: &str = "HumanFemale:Anim:Face:Eyes:LEye:Lids:TLidUD";
const LID_REST: f32 = 0.79;

struct Fixture {
    directory: std::path::PathBuf,
    path: std::path::PathBuf,
    stage: Stage,
    scene: CharacterScene,
}

fn fixture(name: &str) -> Fixture {
    let directory = std::env::temp_dir().join(format!(
        "agent-animation-graph-blendshape-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let path = directory.join("HumanFemale.walk.usdc");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/HumanFemale.walk.usdc");
    std::fs::copy(&source, &path).expect("copy the asset");
    let stage = Stage::open(&path).expect("open the copy");
    let scene = CharacterScene::import(&stage).expect("import the copy");
    Fixture {
        directory,
        path,
        stage,
        scene,
    }
}

fn graph(asset: &str, channels: &str) -> String {
    format!(
        r#"{{
          "times": {{ "start": 101, "end": 129, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "{asset}" }},
            {{ "id": "face", "type": "blendshape", "input": "char",
               "channels": {{ {channels} }} }}
          ]
        }}"#
    )
}

fn channel_index(rig: &Rig, name: &str) -> usize {
    rig.channel(name)
        .unwrap_or_else(|| panic!("the rig has no channel {name}"))
}

#[test]
fn the_asset_speaks_its_face_and_the_graph_reads_it() {
    let fixture = fixture("reads");
    let description = describe(
        &fixture.stage,
        &fixture.scene,
        &MainAxes::default(),
        &FaceAliases::default(),
    );
    let clip = &description.clips[0];
    assert_eq!(clip.channels.len(), 536, "the clip's blend shape channels");
    let resting = clip
        .channels
        .iter()
        .filter(|channel| channel.rest != 0.0)
        .count();
    assert_eq!(resting, 59, "59 channels carry a rest weight");
    assert_eq!(description.blend_shapes.len(), 28);
    assert_eq!(description.blend_shape_targets, 1229);

    // A channel nobody keys holds the expression the clip's rest sample
    // carries — it is not zero, and it does not drift.
    let rig = Rig::new(fixture.scene.skeletons[0].clone(), MainAxes::default())
        .with_channels(fixture.scene.clips[0].channels.clone());
    let animation = Animation::of(&fixture.scene, 0);
    let lid = channel_index(&rig, LID);
    assert!((animation.channel(lid, 101.0) - LID_REST).abs() < 1.0e-6);
    assert!((animation.channel(lid, 129.0) - LID_REST).abs() < 1.0e-6);

    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn a_blendshape_node_keys_the_channels_it_names_and_leaves_the_rest_alone() {
    let fixture = fixture("node");
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(
        &asset,
        &format!(r#""{JAW}": [[101, 0.0], [115, 0.6], [129, 0.0]]"#),
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let animation = stack.animation();

    let jaw = channel_index(rig, JAW);
    assert_eq!(animation.channel(jaw, 101.0), 0.0);
    assert!((animation.channel(jaw, 115.0) - 0.6).abs() < 1.0e-5);
    assert!((animation.channel(jaw, 122.0) - 0.3).abs() < 1.0e-3);
    assert_eq!(animation.channel(jaw, 129.0), 0.0);

    // The channel the node did not name keeps its rest weight at every time.
    let lid = channel_index(rig, LID);
    for time in [101.0, 115.0, 129.0] {
        assert!((animation.channel(lid, time) - LID_REST).abs() < 1.0e-6);
    }

    // It writes keys at every sampled time, and hands on no controllers.
    let layer = &stack.layers()[0];
    assert_eq!(layer.delta.channels().count(), 1);
    assert_eq!(
        layer
            .delta
            .channels()
            .next()
            .map(|(_, keys)| keys.times.len()),
        Some(29)
    );
    assert!(layer.controllers.is_empty());
    assert!(layer.residuals.is_empty());

    // The rig's joints and their tracks are what the clip had: 66 joints.
    assert_eq!(animation.tracks().len(), 66);
    assert_eq!(rig.skeleton().joints.len(), 66);

    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn a_channel_the_rig_does_not_have_is_an_error_and_names_the_nearest() {
    let fixture = fixture("unknown");
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(&asset, r#""HumanFemale:Anim:Face:Mouth:JawOpenTypo": 0.5"#);
    let error = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect_err("an unknown channel fails the node");
    assert!(
        error.to_string().contains("no blend shape channel"),
        "{error}"
    );
    assert!(error.to_string().contains("node face"), "{error}");
    std::fs::remove_dir_all(fixture.directory).ok();
}

/// The sidecar a driver's alias table lives in: `face.aliases` beside the
/// asset, the same file the axis rules and the time curves share.
fn write_sidecar(fixture: &Fixture, aliases: &str) {
    let sidecar = fixture.path.with_extension("axes.json");
    std::fs::write(
        sidecar,
        format!(r#"{{ "version": 1, "face": {{ "aliases": {{ {aliases} }} }} }}"#),
    )
    .expect("write the sidecar");
}

#[test]
fn an_alias_keys_the_channels_it_drives_at_its_own_scale() {
    let fixture = fixture("alias");
    write_sidecar(
        &fixture,
        &format!(
            r#"
            "jawOpen": [{{ "channel": "{JAW}", "scale": 1.0 }}],
            "blinkLeft": [{{ "channel": "{LID}", "scale": -0.5 }}]
            "#
        ),
    );
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(
        &asset,
        r#""jawOpen": [[101, 0.0], [115, 0.6], [129, 0.0]], "blinkLeft": 1.0"#,
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let animation = stack.animation();
    assert_eq!(rig.face().len(), 2, "the sidecar's aliases reach the rig");

    let jaw = channel_index(rig, JAW);
    assert!((animation.channel(jaw, 115.0) - 0.6).abs() < 1.0e-5);
    // The alias's scale is applied: 1.0 on the alias is -0.5 on the channel.
    let lid = channel_index(rig, LID);
    for time in [101.0, 115.0, 129.0] {
        assert!((animation.channel(lid, time) + 0.5).abs() < 1.0e-6);
    }
    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn an_alias_base_is_where_the_channel_sits_at_zero() {
    let fixture = fixture("base");
    // The lids rest at an expression, not at zero: an alias at 0 puts the
    // channel on its base, and the scale is what a weight of 1 changes.
    write_sidecar(
        &fixture,
        &format!(
            r#""eyeBlinkLeft": [{{ "channel": "{LID}", "base": {LID_REST}, "scale": -1.0 }}]"#
        ),
    );
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(
        &asset,
        r#""eyeBlinkLeft": [[101, 0.0], [115, 1.0], [129, 0.0]]"#,
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let animation = stack.animation();
    let lid = channel_index(rig, LID);
    assert!((animation.channel(lid, 101.0) - LID_REST).abs() < 1.0e-6);
    assert!((animation.channel(lid, 115.0) + (1.0 - LID_REST)).abs() < 1.0e-5);
    assert!((animation.channel(lid, 129.0) - LID_REST).abs() < 1.0e-6);
    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn two_aliases_that_share_a_channel_add_on_it() {
    let fixture = fixture("share");
    write_sidecar(
        &fixture,
        &format!(
            r#"
            "a": [{{ "channel": "{LID}", "base": {LID_REST}, "scale": -0.5 }}],
            "b": [{{ "channel": "{LID}", "base": {LID_REST}, "scale": -0.25 }}]
            "#
        ),
    );
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(&asset, r#""a": 1.0, "b": 1.0"#);
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let lid = channel_index(rig, LID);
    let value = stack.animation().channel(lid, 115.0);
    assert!((value - (LID_REST - 0.75)).abs() < 1.0e-5, "{value}");
    std::fs::remove_dir_all(fixture.directory).ok();
}

/// The alias table the example sidecar ships: all 52 ARKit names, each a row
/// onto channels the asset has, carrying an actual mesh target, and based at
/// the channel's rest weight so an alias at 0 leaves the rest expression.
#[test]
fn the_example_sidecar_maps_the_fifty_two_aliases_onto_the_asset() {
    let fixture = fixture("table");
    let sidecar = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/HumanFemale.walk.axes.json");
    let aliases = FaceAliases::load(&sidecar).expect("the example sidecar's face table");
    const ARKIT: [&str; 52] = [
        "browDownLeft",
        "browDownRight",
        "browInnerUp",
        "browOuterUpLeft",
        "browOuterUpRight",
        "cheekPuff",
        "cheekSquintLeft",
        "cheekSquintRight",
        "eyeBlinkLeft",
        "eyeBlinkRight",
        "eyeLookDownLeft",
        "eyeLookDownRight",
        "eyeLookInLeft",
        "eyeLookInRight",
        "eyeLookOutLeft",
        "eyeLookOutRight",
        "eyeLookUpLeft",
        "eyeLookUpRight",
        "eyeSquintLeft",
        "eyeSquintRight",
        "eyeWideLeft",
        "eyeWideRight",
        "jawForward",
        "jawLeft",
        "jawOpen",
        "jawRight",
        "mouthClose",
        "mouthDimpleLeft",
        "mouthDimpleRight",
        "mouthFrownLeft",
        "mouthFrownRight",
        "mouthFunnel",
        "mouthLeft",
        "mouthLowerDownLeft",
        "mouthLowerDownRight",
        "mouthPressLeft",
        "mouthPressRight",
        "mouthPucker",
        "mouthRight",
        "mouthRollLower",
        "mouthRollUpper",
        "mouthShrugLower",
        "mouthShrugUpper",
        "mouthSmileLeft",
        "mouthSmileRight",
        "mouthStretchLeft",
        "mouthStretchRight",
        "mouthUpperUpLeft",
        "mouthUpperUpRight",
        "noseSneerLeft",
        "noseSneerRight",
        "tongueOut",
    ];
    let mut names = aliases.names().collect::<Vec<_>>();
    names.sort_unstable();
    let mut expected = ARKIT.to_vec();
    expected.sort_unstable();
    assert_eq!(names, expected);
    let clip = &fixture.scene.clips[0];
    let moving = fixture
        .scene
        .meshes
        .iter()
        .flat_map(|mesh| mesh.blend_shapes.iter().map(|shape| shape.channel.as_str()))
        .collect::<std::collections::BTreeSet<_>>();
    for name in aliases.names() {
        let targets = aliases.targets(name).expect("a row");
        assert!(!targets.is_empty(), "{name} drives nothing");
        for target in targets {
            let channel = clip
                .channel_index(&target.channel)
                .unwrap_or_else(|| panic!("{name}: {} is not a channel", target.channel));
            let rest = clip.rest_weight(channel);
            assert!(
                (target.base - rest).abs() < 1.0e-4,
                "{name}: {} base {} is not its rest {rest}",
                target.channel,
                target.base
            );
            assert!(
                moving.contains(target.channel.as_str()),
                "{name}: {} moves no mesh",
                target.channel
            );
        }
    }
    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn a_from_file_carries_more_tracks_and_the_graph_key_wins() {
    let fixture = fixture("from");
    write_sidecar(
        &fixture,
        &format!(r#""jawOpen": [{{ "channel": "{JAW}", "scale": 1.0 }}]"#),
    );
    let track_file = fixture.directory.join("face_tracks.json");
    std::fs::write(
        &track_file,
        format!(r#"{{ "jawOpen": [[101, 0.0], [115, 0.8], [129, 0.0]], "{LID}": 0.25 }}"#),
    )
    .expect("write the tracks");
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let from = track_file.to_string_lossy().replace('\\', "/");
    let text = format!(
        r#"{{
          "times": {{ "start": 101, "end": 129, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "{asset}" }},
            {{ "id": "face", "type": "blendshape", "input": "char", "from": "{from}",
               "channels": {{ "jawOpen": 0.1 }} }}
          ]
        }}"#
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let jaw = channel_index(rig, JAW);
    // What the graph names is written after the file, so it wins.
    assert!((stack.animation().channel(jaw, 115.0) - 0.1).abs() < 1.0e-6);
    std::fs::remove_dir_all(fixture.directory).ok();
}

#[test]
fn a_bake_writes_the_weights_into_the_clip() {
    let mut fixture = fixture("bake");
    let asset = fixture.path.to_string_lossy().replace('\\', "/");
    let text = graph(
        &asset,
        &format!(r#""{JAW}": [[101, 0.0], [115, 0.6], [129, 0.0]]"#),
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig().clone();
    let animation = stack.animation().clone();
    let jaw = channel_index(&rig, JAW);

    let report = bake(&mut fixture.scene, &fixture.stage, 0, &rig, &animation).expect("bake");
    // The clip keys all 536 channels once, at 101, so a bake writes that array
    // there — 536 keys — and the jaw's key at each of the 28 times after it.
    assert_eq!(report.channel_keys, 536 + 28);
    assert!(report.skipped_channels.is_empty());
    assert!(
        (fixture.scene.clips[0].rest_weight(jaw) - 0.0).abs() < 1.0e-6,
        "the clip holds the first key"
    );
    fixture.scene.save(&fixture.stage).expect("save");

    // Re-opened, the file holds the weights the graph wrote.
    let stage = Stage::open(fixture.path.clone()).expect("reopen");
    let scene = CharacterScene::import(&stage).expect("re-import");
    let rig = Rig::new(scene.skeletons[0].clone(), MainAxes::default())
        .with_channels(scene.clips[0].channels.clone());
    let reopened = Animation::of(&scene, 0);
    let jaw = channel_index(&rig, JAW);
    assert!((reopened.channel(jaw, 115.0) - 0.6).abs() < 1.0e-5);
    assert_eq!(reopened.channel(jaw, 101.0), 0.0);
    assert!((reopened.channel(jaw, 122.0) - 0.3).abs() < 1.0e-3);
    // A channel the graph did not key is still at its rest weight.
    let lid = channel_index(&rig, LID);
    assert!((reopened.channel(lid, 115.0) - LID_REST).abs() < 1.0e-5);

    std::fs::remove_dir_all(fixture.directory).ok();
}
