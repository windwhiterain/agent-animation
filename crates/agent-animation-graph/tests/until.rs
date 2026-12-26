//! `compose_until`: the flow one node holds, composing only what that node
//! reads.

use std::collections::HashMap;

use agent_animation_graph::{Graph, Stack, Window};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::Mat4;

/// One joint travelling along +X at one unit a time: `x = offset + t`.
fn scene(offset: f64, joint: &str) -> CharacterScene {
    let times: Vec<f64> = (0..=10).map(f64::from).collect();
    let definition = SkeletonDef {
        path: "/Skel".to_owned(),
        joints: vec![joint.to_owned()],
        parents: vec![-1],
        bind: vec![Mat4::IDENTITY],
        rest_local: vec![Mat4::IDENTITY],
        to_world: Mat4::IDENTITY,
        clip: Some("/Anim".to_owned()),
    };
    let track = JointTrack {
        translations: Keys {
            times: times.clone(),
            values: times.iter().map(|time| [offset + time, 0.0, 0.0]).collect(),
        },
        rotations: Keys::constant([1.0, 0.0, 0.0, 0.0]),
        scales: Keys::constant([1.0, 1.0, 1.0]),
    };
    let clip = ClipDef {
        path: "/Anim".to_owned(),
        joints: vec![joint.to_owned()],
        tracks: vec![track],
        channels: Vec::new(),
        channel_weights: Vec::new(),
        stage_range: None,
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

/// Two branches off one hold — `up` moves the joint +Y, `side` +Z — that only
/// come together in the `mix` at the end of the graph.
const NODES: &str = r#"{
  "times": { "start": 0, "end": 4, "step": 1 },
  "nodes": [
    { "id": "a", "type": "import", "asset": "a.usda" },
    { "id": "hold", "type": "freeze", "input": "a", "at": 0 },
    { "id": "up", "type": "move", "input": "hold", "joint": "J", "by": [0.0, 5.0, 0.0] },
    { "id": "side", "type": "move", "input": "hold", "joint": "J", "by": [0.0, 0.0, 5.0] },
    { "id": "joined", "type": "mix", "inputs": ["up", "side"],
      "clips": [ { "input": "side", "from": 0, "to": 4, "at": 0 } ] }
  ]
}"#;

fn graph() -> Graph {
    Graph::from_json(NODES).expect("the graph builds")
}

fn sources() -> HashMap<String, CharacterScene> {
    let mut sources = HashMap::new();
    sources.insert("a".to_owned(), scene(0.0, "J"));
    sources
}

fn until(node: &str) -> Result<Stack, String> {
    graph()
        .compose_until_with(&Window::all(), node, sources())
        .map_err(|error| error.to_string())
}

fn whole() -> Stack {
    Graph::from_json(NODES)
        .expect("the graph builds")
        .compose_with(sources())
        .expect("the graph composes")
}

fn ids(stack: &Stack) -> Vec<&str> {
    stack.ids().iter().map(String::as_str).collect()
}

fn translation(stack: &Stack, time: f64) -> [f64; 3] {
    stack.animation().pose(stack.rig(), time).local[0].translation
}

fn close(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(left, right)| (left - right).abs() < 1.0e-4)
}

#[test]
fn a_node_answers_only_what_it_reads_and_drops_the_other_branch() {
    let up = until("up").expect("composing to `up` composes");
    // `hold` and `up` are the whole subgraph: `side` is a sibling off the hold
    // and the mix at the end is past the node.
    assert_eq!(ids(&up), ["hold", "up"]);
    assert_eq!(up.times(), &[0.0, 1.0, 2.0, 3.0, 4.0]);
    for time in [0.0, 2.0, 4.0] {
        assert!(
            close(translation(&up, time), [0.0, 5.0, 0.0]),
            "at {time} the joint sits at {:?}",
            translation(&up, time)
        );
    }

    let side = until("side").expect("composing to `side` composes");
    assert_eq!(ids(&side), ["hold", "side"]);
    assert!(close(translation(&side, 1.0), [0.0, 0.0, 5.0]));
}

#[test]
fn the_node_holds_what_the_whole_graph_hands_it() {
    // `joined` reads both branches; the whole graph ends there.
    let joined = until("joined").expect("composing to `joined` composes");
    let all = whole();
    assert_eq!(ids(&joined), ids(&all));
    assert_eq!(joined.times(), all.times());
    for time in joined.times() {
        assert!(
            close(translation(&joined, *time), translation(&all, *time)),
            "at {time} the node holds {:?}, the whole graph {:?}",
            translation(&joined, *time),
            translation(&all, *time)
        );
    }
    // The mix cut covers the whole clock, so the side branch shows.
    assert!(close(translation(&joined, 2.0), [0.0, 0.0, 5.0]));
}

#[test]
fn an_import_node_answers_the_asset_clip_it_brings_in() {
    let imported = until("a").expect("composing to `a` composes");
    assert!(ids(&imported).is_empty());
    for time in [0.0, 2.0, 4.0] {
        assert!(
            close(translation(&imported, time), [time, 0.0, 0.0]),
            "at {time} the joint sits at {:?}",
            translation(&imported, time)
        );
    }
}

#[test]
fn a_node_the_graph_does_not_have_is_an_error_that_names_the_nodes_it_does() {
    let error = until("nope").expect_err("no node is called nope");
    assert!(error.contains("nope"), "the error says {error}");
    assert!(error.contains("joined"), "the error says {error}");
}
