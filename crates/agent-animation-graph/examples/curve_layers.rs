//! Two kinds of curves in one graph: hand-authored sparse non-uniform curves
//! (`time -> parameter -> value`) and dense uniform curves sampled by operation
//! nodes at their own fixed `step`, stacked layer by layer in value space.
//!
//! ```text
//! cargo run -p agent-animation-graph --example curve_layers -- [source.usdc]
//! ```
//!
//! Nothing is written to disk: the graph runs on an in-memory scene, and the
//! example checks the curve-model invariants with `assert`s.

use std::collections::HashMap;

use agent_animation_graph::{
    Animation, CurveComponent, CurveOrigin, Delta, Graph, TimeCurve, TimeKey, Times,
    animated_skeleton,
};
use agent_usd::{Stage, spline};

const JAW: &str = "HumanFemale:Anim:Face:Mouth:JawDrop";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_owned());
    let stage = Stage::open(&source)?;
    let scene = agent_usd::CharacterScene::import(&stage)?;
    let skeleton = animated_skeleton(&scene).ok_or("the asset has no animated skeleton")?;
    let hip = scene.skeletons[skeleton]
        .joint_index("Hips")
        .ok_or("the skeleton has no Hips")?;
    let foot = scene.skeletons[skeleton]
        .joint_index("LFoot")
        .ok_or("the skeleton has no LFoot")?;
    let clip_index = scene.clip_maps[skeleton]
        .as_ref()
        .map(|map| map.clip)
        .ok_or("the skeleton has no clip")?;
    let jaw = scene.clips[clip_index]
        .channels
        .iter()
        .position(|name| name == JAW)
        .ok_or("the clip has no JawDrop channel")?;

    // ── 1. Hand-authored curve: sparse non-uniform parameter keys plus its
    //       own `time -> parameter` curve. Manual edits never resample it. ──
    let mut authored = Animation::of(&scene, skeleton);
    let original_channel_times = authored.channel_tracks()[jaw].times.clone();
    let mut manual = Delta::new();
    manual.key_channel(jaw, 113.4, 0.55);
    authored.apply(&manual);
    assert_eq!(authored.channel_origin(jaw), Some(CurveOrigin::Authored));
    assert!(authored.channel_tracks()[jaw].times.contains(&113.4));
    assert_eq!(
        authored.channel_tracks()[jaw].times.len(),
        original_channel_times.len() + 1,
        "manual authoring inserts one key, not a uniform grid"
    );

    let remap = TimeCurve {
        keys: vec![
            TimeKey {
                time: 101.0,
                parameter: 101.0,
            },
            TimeKey {
                time: 107.5,
                parameter: 104.0,
            },
            TimeKey {
                time: 115.0,
                parameter: 121.0,
            },
            TimeKey {
                time: 129.0,
                parameter: 129.0,
            },
        ],
    };
    authored.set_channel_time_curve(jaw, remap.clone());
    println!("authored curve {JAW} (keys stay parameter-space):");
    println!("  clip t   parameter u   weight");
    for t in [101.0, 105.0, 110.0, 115.0, 122.0, 129.0] {
        let u = remap.at(t);
        let value = authored.channel(jaw, t);
        let from_keys = spline::weight(&authored.channel_tracks()[jaw], u).unwrap_or(0.0);
        assert!((value - from_keys).abs() < 1.0e-6);
        println!("  {t:6.1}   {u:12.3}   {value:6.3}");
    }

    // ── 2. Operations on a fixed uniform grid (`step = 1`). Their inputs are
    //       sparse non-uniform curves with knots OFF the integer grid (106.4,
    //       109.5, 117.9, ...); those knots are sampled, never merged into the
    //       operation's sampling times or the output curve's timeline. ──
    let json = format!(
        r#"{{
          "times": {{ "start": 101, "end": 129, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "in-memory.usdc" }},
            {{ "id": "face", "type": "blendshape", "input": "char",
               "channels": {{ "{JAW}": [[101, 0.05], [106.4, 0.7], [117.9, 0.2], [129, 0.9]] }} }},
            {{ "id": "hips", "type": "move", "input": "face", "joint": "Hips",
               "by": [[101, [0, 0, 0]], [109.5, [3.0, -8.0, 0]], [123.75, [1.0, -3.0, 0]], [129, [0, 0, 0]]] }}
          ]
        }}"#
    );
    let mut sources = HashMap::new();
    sources.insert("char".to_owned(), scene);
    let stack = Graph::from_json(&json)?.compose_with(sources)?;

    let expected_grid: Vec<f64> = (101..=129).map(f64::from).collect();
    assert_eq!(
        stack.times(),
        expected_grid.as_slice(),
        "uniform solve grid"
    );

    let before = stack.layer_before(0);
    let after = stack.animation();
    let hip_t_before = before.tracks()[hip].translations.times.clone();
    let foot_t_before = before.tracks()[foot].translations.times.clone();

    // Touched curves are dense and uniform on the operation grid.
    assert_eq!(after.channel_origin(jaw), Some(CurveOrigin::Sampled));
    assert_eq!(after.channel_tracks()[jaw].times, expected_grid);
    assert_eq!(
        after.origin(hip, CurveComponent::Translation),
        Some(CurveOrigin::Sampled)
    );
    assert_eq!(after.tracks()[hip].translations.times, expected_grid);

    // Untouched curves keep their sparse, non-uniform authored timelines —
    // per curve, not per joint: Hips' R and another joint's T are still authored.
    assert_eq!(
        after.origin(hip, CurveComponent::Rotation),
        Some(CurveOrigin::Authored)
    );
    assert_eq!(
        after.origin(foot, CurveComponent::Translation),
        Some(CurveOrigin::Authored)
    );
    assert_eq!(after.tracks()[foot].translations.times, foot_t_before);

    let summary = after.curve_summary();
    println!(
        "\nafter blendshape -> move: {} sampled curves, {} still-authored curves",
        summary.sampled, summary.authored
    );
    println!(
        "Hips translation keys: {} sparse authored -> {} uniform sampled (101..=129)",
        hip_t_before.len(),
        after.tracks()[hip].translations.times.len()
    );
    println!(
        "LFoot translation keys unchanged: {} keys, still {:?}",
        after.tracks()[foot].translations.times.len(),
        after.origin(foot, CurveComponent::Translation).unwrap()
    );

    // ── 3. Reading the stacked result at yet another uniform resolution:
    //       the reporting grid is strict too, never unioned with the dense
    //       curve's 29 keys or the sparse curve's old key times. ──
    let report_times = Times {
        start: Some(101.0),
        end: Some(129.0),
        step: Some(4.0),
    }
    .resolve(after)?;
    assert_eq!(
        report_times,
        vec![101.0, 105.0, 109.0, 113.0, 117.0, 121.0, 125.0, 129.0]
    );
    println!("\nreading the result at uniform step 4:");
    println!("  time     jaw   Hips x   Hips y");
    for t in &report_times {
        let pose = after.local(stack.rig(), hip, *t);
        println!(
            "  {t:4.0}   {:6.3}   {:6.2}   {:6.2}",
            after.channel(jaw, *t),
            pose.translation[0],
            pose.translation[1]
        );
    }
    Ok(())
}
