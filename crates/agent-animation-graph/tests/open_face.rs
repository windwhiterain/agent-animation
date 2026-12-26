//! The open-licence face under `assets/rocketbox/Female_Adult_13`: its 175
//! blend shape channels, keyed by the channel names the asset itself carries,
//! with no alias table. Needs no external asset.

use agent_animation::{FaceAliases, MainAxes};
use agent_animation_graph::{Graph, describe};
use agent_usd::{CharacterScene, Stage};

const ASSET: &str = "assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc";

fn asset_path() -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(ASSET)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn the_open_face_describes_its_channels_as_they_are() {
    let asset = asset_path();
    let stage = Stage::open(&asset).expect("open the asset");
    let scene = CharacterScene::import(&stage).expect("import the asset");
    let description = describe(
        &stage,
        &scene,
        &MainAxes::default(),
        &FaceAliases::default(),
    );

    assert_eq!(description.time_range, (1.0, 1.0));
    assert_eq!(description.skeletons.len(), 1);
    assert_eq!(description.skeletons[0].joints.len(), 80);
    assert_eq!(description.clips[0].channels.len(), 175);
    // The source mesh has three GeomSubset materials, so it imports as three
    // submeshes that together carry all 175 channel targets.
    assert_eq!(description.blend_shapes.len(), 3);
    let targets: usize = description
        .blend_shapes
        .iter()
        .map(|mesh| mesh.targets)
        .sum();
    let offsets: usize = description
        .blend_shapes
        .iter()
        .map(|mesh| mesh.offsets)
        .sum();
    assert!(targets >= 175, "every target resolves to a clip channel");
    assert!(offsets >= 328_701, "the sparse offsets survive");
    assert!(
        description.face_aliases.is_empty(),
        "the asset ships no sidecar, so there are no aliases"
    );
    let names: Vec<&str> = description.clips[0]
        .channels
        .iter()
        .map(|channel| channel.name.as_str())
        .collect();
    for channel in [
        "AK_03_BrowInnerUp",
        "AK_09_EyeBlinkLeft",
        "AK_25_JawOpen",
        "AA_VI_01_PP",
        "AU_12_LipCornerPuller",
    ] {
        assert!(names.contains(&channel), "missing channel {channel}");
    }
    assert!(
        !description
            .diagnostics
            .iter()
            .any(|line| line.contains("skipped") || line.contains("unknown")),
        "{:?}",
        description.diagnostics
    );
}

#[test]
fn a_graph_keys_the_open_face_by_its_own_channel_names() {
    let asset = asset_path();
    let text = format!(
        r#"{{
          "times": {{ "start": 1, "end": 5, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "{asset}" }},
            {{ "id": "face", "type": "blendshape", "input": "char", "channels": {{
              "AK_09_EyeBlinkLeft": [[1, 0], [2, 0], [3, 1], [4, 1], [5, 0]],
              "AK_25_JawOpen": [[1, 0], [3, 0.6], [5, 0]]
            }} }}
          ]
        }}"#
    );
    let stack = Graph::from_json(&text)
        .expect("the graph builds")
        .compose()
        .expect("the graph composes");
    let rig = stack.rig();
    let animation = stack.animation();

    assert!(rig.face().is_empty(), "no alias table is read or invented");
    let blink = rig.channel("AK_09_EyeBlinkLeft").expect("blink channel");
    let jaw = rig.channel("AK_25_JawOpen").expect("jaw channel");
    let smile = rig.channel("AK_45_MouthSmileRight").expect("smile channel");

    assert_eq!(animation.channel(blink, 1.0), 0.0);
    assert!((animation.channel(blink, 3.0) - 1.0).abs() < 1.0e-6);
    assert_eq!(animation.channel(blink, 5.0), 0.0);
    assert_eq!(animation.channel(jaw, 1.0), 0.0);
    assert!((animation.channel(jaw, 3.0) - 0.6).abs() < 1.0e-5);
    assert_eq!(animation.channel(jaw, 5.0), 0.0);

    // A channel the node does not name keeps its rest weight (0 on this asset).
    for time in [1.0, 3.0, 5.0] {
        assert_eq!(animation.channel(smile, time), 0.0);
    }
}
