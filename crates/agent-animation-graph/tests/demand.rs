//! `compose_at`: answering a time (or a few) on their own.
//!
//! Each node is applied only at the times answering the requested ones needs,
//! pulled back along what the node reads: a warm-started solve pulls the times
//! before it, a reference orientation pulls the clip's first sampled time, a
//! `freeze` pulls the one time it holds, a `mix` pulls the time its cuts read.
//! What comes out at the requested time is what the whole composition gives.

use std::collections::HashMap;

use agent_animation_graph::{Graph, Stack, Window};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::{Mat4, Vec3};

/// Three joints in a chain under J0, 1 apart, standing still along +Z.
fn chain_scene() -> CharacterScene {
    let joints = ["J0", "J1", "J2"];
    let rest = [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
    let times: Vec<f64> = (0..=6).map(f64::from).collect();
    let translate = |[x, y, z]: [f32; 3]| Mat4::from_translation(Vec3::new(x, y, z));
    let definition = SkeletonDef {
        path: "/Skel".to_owned(),
        joints: joints.iter().map(|name| (*name).to_owned()).collect(),
        parents: vec![-1, 0, 1],
        bind: rest
            .iter()
            .map(|&[x, y, z]| translate([x as f32, y as f32, z as f32]))
            .collect(),
        rest_local: rest
            .iter()
            .map(|&[x, y, z]| translate([x as f32, y as f32, z as f32]))
            .collect(),
        to_world: Mat4::IDENTITY,
        clip: Some("/Anim".to_owned()),
    };
    let tracks = rest
        .iter()
        .map(|&[x, y, z]| JointTrack {
            translations: Keys {
                times: times.clone(),
                values: times.iter().map(|_| [x, y, z]).collect(),
            },
            rotations: Keys::constant([1.0, 0.0, 0.0, 0.0]),
            scales: Keys::constant([1.0, 1.0, 1.0]),
        })
        .collect();
    let clip = ClipDef {
        path: "/Anim".to_owned(),
        joints: joints.iter().map(|name| (*name).to_owned()).collect(),
        tracks,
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
            joints: (0..joints.len()).map(Some).collect(),
        })],
        authored_layers: Default::default(),
    }
}

fn graph(nodes: &str) -> Graph {
    Graph::from_json(&format!(
        r#"{{
          "times": {{ "start": 0, "end": 6, "step": 1 }},
          "nodes": [
            {{ "id": "a", "type": "import", "asset": "a.usda" }}
            {nodes}
          ]
        }}"#
    ))
    .expect("the graph builds")
}

fn sources() -> HashMap<String, CharacterScene> {
    let mut sources = HashMap::new();
    sources.insert("a".to_owned(), chain_scene());
    sources
}

fn whole(graph: &Graph) -> Stack {
    graph.compose_with(sources()).expect("the graph composes")
}

fn at(graph: &Graph, time: f64) -> Stack {
    graph
        .compose_at_with(&Window::all(), None, &[time], sources())
        .expect("the demand composes")
}

/// The ids of the layers, in order.
fn ids(stack: &Stack) -> Vec<&str> {
    stack.ids().iter().map(String::as_str).collect()
}

/// The sampled times each layer was applied at, by node id.
fn applied(stack: &Stack) -> Vec<(&str, Vec<f64>)> {
    stack
        .ids()
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), stack.layer_times(index).to_vec()))
        .collect()
}

fn close(left: Vec3, right: Vec3) -> bool {
    (left - right).length() < 1.0e-4
}

/// Every joint of `left` makes the pose `right` makes at `time`.
fn same_pose(left: &Stack, right: &Stack, time: f64) -> bool {
    let a = left.animation().pose(left.rig(), time);
    let b = right.animation().pose(right.rig(), time);
    a.local.iter().zip(&b.local).all(|(a, b)| {
        a.translation
            .iter()
            .zip(&b.translation)
            .all(|(a, b)| (a - b).abs() < 1.0e-4)
            && a.rotation
                .iter()
                .zip(&b.rotation)
                .all(|(a, b)| (a - b).abs() < 1.0e-4)
    })
}

const HOLD: &str = r#", { "id": "hold", "type": "freeze", "input": "a", "at": 0.0 }"#;

#[test]
fn a_pointwise_graph_answers_the_one_time_it_is_asked_for() {
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 5.0, 0.0]]] }},
            {{ "id": "turn", "type": "turn", "input": "up", "joint": "J1",
               "axis": {{ "world": [1.0, 0.0, 0.0] }},
               "angle": [[0.0, 0.0], [6.0, 0.5]] }}"#
    ));
    let demand = at(&graph, 4.0);
    assert_eq!(demand.times(), &[4.0]);
    assert_eq!(ids(&demand), ["hold", "up", "turn"]);
    for (id, times) in applied(&demand) {
        assert_eq!(times, vec![4.0], "layer {id} was applied at {times:?}");
    }
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.0));
}

const SOLVE: &str = r#", { "id": "arm", "type": "ik_general", "input": "hold",
      "parameters": ["J0", "J1"],
      "targets": [ { "joint": "J2", "position": { "point": [0.6, 0.0, 1.4] }, "weight": 1.0 } ],
      "iterations": 64 }"#;

#[test]
fn a_warm_started_solve_pulls_the_chain_of_times_before_it() {
    let graph = graph(&format!(
        r#"{HOLD}{SOLVE},
            {{ "id": "after", "type": "move", "input": "arm", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 1.0, 0.0]]] }}"#
    ));
    let demand = at(&graph, 4.0);
    assert_eq!(ids(&demand), ["hold", "arm", "after"]);
    // The solve's answer at 4 follows from the times before it, so it — and
    // what it reads — is applied at every sampled time up to 4, in order; the
    // pointwise node after it is applied at 4 alone.
    let times: Vec<_> = applied(&demand).into_iter().collect();
    assert_eq!(
        times,
        vec![
            ("hold", vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            ("arm", vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            ("after", vec![4.0]),
        ]
    );
    // And the answer is the whole composition's answer at that time.
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.0));
}

#[test]
fn a_solve_that_carries_nothing_between_times_is_answered_at_one_time() {
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "arm", "type": "ik_general", "input": "hold",
               "parameters": ["J0", "J1"],
               "targets": [ {{ "joint": "J2", "position": {{ "point": [0.6, 0.0, 1.4] }}, "weight": 1.0 }} ],
               "iterations": 64, "warm_start": false }}"#
    ));
    let demand = at(&graph, 4.0);
    assert_eq!(
        applied(&demand),
        vec![("hold", vec![4.0]), ("arm", vec![4.0])]
    );
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.0));
}

#[test]
fn a_freeze_off_the_grid_reads_the_keys_around_it() {
    // `freeze` at 0.5 reads a pose the animation has between two sampled
    // times: a spline read, which reads the keys 0, 1 and 2 and nothing else.
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 5.0, 0.0]]] }},
            {{ "id": "still", "type": "freeze", "input": "up", "at": 0.5 }}"#
    ));
    let demand = at(&graph, 4.0);
    assert_eq!(
        applied(&demand),
        vec![
            ("hold", vec![0.0, 1.0, 2.0]),
            ("up", vec![0.0, 1.0, 2.0]),
            ("still", vec![4.0]),
        ]
    );
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.0));
}

#[test]
fn a_reference_orientation_reads_the_clips_first_sampled_pose() {
    // `pin` with `orientation: reference` holds the pose the joint has at the
    // clip's first sampled time — 0, not the 4 that was asked for.
    let before = format!(
        r#"{HOLD},
            {{ "id": "up", "type": "turn", "input": "hold", "joint": "J0",
               "axis": {{ "world": [0.0, 1.0, 0.0] }},
               "angle": [[0.0, 0.0], [6.0, 0.8]] }}"#
    );
    let pinned = graph(&format!(
        r#"{before},
            {{ "id": "keep", "type": "pin", "input": "up", "joint": "J1",
               "orientation": "reference" }}"#
    ));
    let turned = graph(&before);
    let demand = at(&pinned, 4.0);
    assert_eq!(
        applied(&demand),
        vec![
            ("hold", vec![0.0, 4.0]),
            ("up", vec![0.0, 4.0]),
            ("keep", vec![4.0]),
        ]
    );
    let all = whole(&pinned);
    assert!(same_pose(&demand, &all, 4.0));
    // The pinned joint's own axis: the pose the clip had at 0, not at 4.
    let axis = |stack: &Stack, time: f64| -> Vec3 {
        let pose = stack.animation().pose(stack.rig(), time);
        let matrix = pose.world[1];
        Vec3::new(matrix.x_axis.x, matrix.x_axis.y, matrix.x_axis.z)
    };
    let before_pin = whole(&turned);
    assert!(close(axis(&demand, 4.0), axis(&before_pin, 0.0)));
    assert!(!close(axis(&demand, 4.0), axis(&before_pin, 4.0)));
}

#[test]
fn a_mix_pulls_the_times_its_cuts_read() {
    // The cut plays 2..5 of the branch at 1: output time t reads the branch
    // at t + 1 — sampled times for sampled times, so only those are pulled.
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 5.0, 0.0]]] }},
            {{ "id": "shot", "type": "mix", "inputs": ["hold", "up"],
               "clips": [ {{ "input": "up", "from": 2.0, "to": 5.0, "at": 1.0 }} ] }}"#
    ));
    let demand = at(&graph, 3.0);
    assert_eq!(ids(&demand), ["hold", "up"]);
    // The base plays at 3; the cut reads the branch at 4, and the branch reads
    // the hold at 4.
    assert_eq!(
        applied(&demand),
        vec![("hold", vec![3.0, 4.0]), ("up", vec![4.0])]
    );
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 3.0));
}

#[test]
fn a_stretched_cut_off_the_grid_reads_the_keys_around_the_cut() {
    // Stretch 2 maps output 4 to the branch's 3.5 — between sampled times, so
    // the branch is composed at the keys 3.5 is read out of: 2, 3, 4 and 5.
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 5.0, 0.0]]] }},
            {{ "id": "shot", "type": "mix", "inputs": ["hold", "up"],
               "clips": [ {{ "input": "up", "from": 2.0, "to": 4.0, "at": 1.0, "stretch": 2.0 }} ] }}"#
    ));
    let demand = at(&graph, 4.0);
    assert_eq!(
        applied(&demand),
        vec![
            ("hold", vec![2.0, 3.0, 4.0, 5.0]),
            ("up", vec![2.0, 3.0, 4.0, 5.0]),
        ]
    );
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.0));
}

#[test]
fn a_time_between_samples_is_answered_from_the_keys_around_it() {
    // The clock steps by 1; 4.5 falls between 4 and 5, so the target is
    // composed at 3, 4, 5 and 6 — the keys a curve reads 4.5 out of — and the
    // pose at 4.5 is the one the whole composition gives there.
    let graph = graph(&format!(
        r#"{HOLD},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "J0",
               "by": [[0.0, [0.0, 0.0, 0.0]], [6.0, [0.0, 5.0, 0.0]]] }}"#
    ));
    let demand = at(&graph, 4.5);
    assert_eq!(demand.times(), &[4.5]);
    assert_eq!(
        applied(&demand),
        vec![
            ("hold", vec![3.0, 4.0, 5.0, 6.0]),
            ("up", vec![3.0, 4.0, 5.0, 6.0]),
        ]
    );
    let all = whole(&graph);
    assert!(same_pose(&demand, &all, 4.5));
    // Before the first key or after the last the clip is held, so the one key
    // is the whole answer.
    let after = at(&graph, 6.5);
    assert_eq!(applied(&after).first(), Some(&("hold", vec![6.0])));
    assert!(same_pose(&after, &all, 6.5));
}

#[test]
fn a_graph_without_a_step_is_not_answered_one_time_at_a_time() {
    let graph = Graph::from_json(
        r#"{ "times": { "start": 0, "end": 6 },
             "nodes": [ { "id": "a", "type": "import", "asset": "a.usda" } ] }"#,
    )
    .expect("the graph builds");
    let error = graph
        .compose_at_with(&Window::all(), None, &[0.0], sources())
        .expect_err("no step: its sampled times are the clip's own keys");
    assert!(error.to_string().contains("step"), "{error}");
}
