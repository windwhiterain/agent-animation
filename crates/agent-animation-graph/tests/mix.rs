//! `mix`: cuts of clips placed on one clock and blended into one clip.

use std::collections::HashMap;

use agent_animation_graph::{Graph, Stack};
use agent_usd::{CharacterScene, ClipDef, ClipJointMap, JointTrack, Keys, SkeletonDef};
use glam::Mat4;

/// One joint travelling along +X at one unit a time: `x = offset + t`, its
/// blend shape channel `w = t / 10`.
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
        channels: vec!["w".to_owned()],
        channel_weights: vec![Keys {
            times: times.clone(),
            values: times.iter().map(|time| (time / 10.0) as f32).collect(),
        }],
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

fn compose(nodes: &str) -> Result<Stack, String> {
    let mut sources = HashMap::new();
    sources.insert("a".to_owned(), scene(0.0, "J"));
    sources.insert("b".to_owned(), scene(100.0, "J"));
    sources.insert("k".to_owned(), scene(0.0, "K"));
    Graph::from_json(&format!(
        r#"{{
          "times": {{ "start": 0, "end": 6, "step": 1 }},
          "nodes": [
            {{ "id": "a", "type": "import", "asset": "a.usda" }},
            {{ "id": "b", "type": "import", "asset": "b.usda" }},
            {{ "id": "k", "type": "import", "asset": "k.usda" }}
            {nodes}
          ]
        }}"#
    ))
    .and_then(|graph| graph.compose_with(sources))
    .map_err(|error| error.to_string())
}

/// The x of the joint and the weight of its channel at an output time.
fn at(stack: &Stack, time: f64) -> (f64, f32) {
    let pose = stack.animation().pose(stack.rig(), time);
    (
        pose.local[0].translation[0],
        stack.animation().channel(0, time),
    )
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 1.0e-4
}

const CUT: &str = r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "at": 0 } ] }"#;

#[test]
fn a_mix_is_the_stretch_its_cuts_cover_with_the_first_input_in_the_gaps() {
    let stack = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "at": 0 },
                         { "input": "b", "from": 2, "to": 4, "at": 4 } ] }"#,
    )
    .expect("the mix composes");
    // The clip is what the cuts cover: 0..6, sampled only there.
    assert_eq!(stack.times(), &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    // Inside a cut: b read at 2, 3, 4.
    assert!(close(at(&stack, 0.0).0, 102.0));
    assert!(close(at(&stack, 1.0).0, 103.0));
    assert!(close(at(&stack, 2.0).0, 104.0));
    // In the gap between them: a, at the output's own time.
    assert!(close(at(&stack, 3.0).0, 3.0));
    // The second cut starts where it was placed.
    assert!(close(at(&stack, 4.0).0, 102.0));
    assert!(close(at(&stack, 6.0).0, 104.0));
}

#[test]
fn a_cut_spans_what_its_stretch_covers_and_not_the_whole_clock() {
    let stack = compose(CUT).expect("the mix composes");
    // One cut of two time codes is a clip of two time codes.
    assert_eq!(stack.times(), &[0.0, 1.0, 2.0]);
    assert!(close(at(&stack, 0.0).0, 102.0));
    assert!(close(at(&stack, 1.0).0, 103.0));
    assert!(close(at(&stack, 2.0).0, 104.0));
}

#[test]
fn a_cut_stretches_over_the_span_it_is_given() {
    let stack = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "at": 0, "stretch": 2 } ] }"#,
    )
    .expect("the mix composes");
    // stretch 2 halves the speed: b 2..4 plays over 0..4, and that is the clip.
    assert_eq!(stack.times(), &[0.0, 1.0, 2.0, 3.0, 4.0]);
    assert!(close(at(&stack, 0.0).0, 102.0));
    assert!(close(at(&stack, 2.0).0, 103.0));
    assert!(close(at(&stack, 4.0).0, 104.0));

    let duration = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "at": 0, "duration": 4 } ] }"#,
    )
    .expect("the mix composes");
    for time in [0.0, 2.0, 4.0] {
        assert!(close(at(&duration, time).0, at(&stack, time).0));
    }
}

#[test]
fn a_stretch_is_cut_out_worked_on_and_cut_back_in() {
    // Cut 2..4 of a out onto a clock of its own, move it, then lay the whole
    // timeline back together with the worked stretch where it belongs.
    let stack = compose(
        r#",
            { "id": "cut", "type": "mix", "inputs": ["a"],
              "clips": [ { "input": "a", "from": 2, "to": 4, "at": 0 } ] },
            { "id": "worked", "type": "move", "input": "cut", "joint": "J",
              "by": [0.0, 5.0, 0.0] },
            { "id": "back", "type": "mix", "inputs": ["a", "worked"],
              "clips": [ { "input": "a", "from": 0, "to": 6, "at": 0 },
                         { "input": "worked", "from": 0, "to": 2, "at": 2, "blend": [1, 3] } ] }"#,
    )
    .expect("the graph composes");
    assert_eq!(stack.times(), &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    // The worked stretch is the cut one, with its offset, back at 2..4.
    let pose = stack.animation().pose(stack.rig(), 3.0);
    assert!(close(pose.local[0].translation[0], 3.0));
    assert!(
        (pose.local[0].translation[1] - 5.0).abs() < 0.25,
        "y was {}",
        pose.local[0].translation[1]
    );
    // Outside it, the clip a plays untouched.
    let far = stack.animation().pose(stack.rig(), 6.0);
    assert!(close(far.local[0].translation[0], 6.0));
    assert!(far.local[0].translation[1].abs() < 1.0e-4);
}

#[test]
fn a_blend_window_eases_a_cut_in_over_what_is_under_it() {
    let stack = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 6, "at": 0,
                           "blend": { "from": 0, "to": 4, "ease": "linear" } } ] }"#,
    )
    .expect("the mix composes");
    // Weight 0 at the start of the window: still a.
    assert!(close(at(&stack, 0.0).0, 0.0));
    // Half way: half of a(2) = 2 and half of b(4) = 104.
    let (x, w) = at(&stack, 2.0);
    assert!(close(x, 53.0), "x was {x}");
    assert!((w - 0.3).abs() < 1.0e-4, "channel was {w}");
    // Weight 1 at its end: b read at 6 = 106, channel 0.6.
    let (x, w) = at(&stack, 4.0);
    assert!(close(x, 106.0));
    assert!((w - 0.6).abs() < 1.0e-4);
}

#[test]
fn a_smooth_window_holds_at_rest_at_both_ends() {
    let stack = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 6, "at": 0, "blend": [0, 4] } ] }"#,
    )
    .expect("the mix composes");
    assert!(close(at(&stack, 0.0).0, 0.0));
    // smoothstep(0.5) is still half.
    let (x, _) = at(&stack, 2.0);
    assert!(close(x, 53.0), "x was {x}");
    // A quarter in: smoothstep(0.25) = 0.15625, not 0.25.
    let (x, _) = at(&stack, 1.0);
    let wanted = 1.0 + (103.0 - 1.0) * (0.25f64 * 0.25 * (3.0 - 2.0 * 0.25));
    assert!(close(x, wanted), "x was {x}, not {wanted}");
}

#[test]
fn a_cut_starts_where_the_one_before_it_ended_and_can_fade_back_to_the_first_input() {
    let stack = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [
                { "input": "b", "from": 0, "to": 2 },
                { "input": "a", "from": 2, "to": 8, "blend": [1, 3] }
              ] }"#,
    )
    .expect("the mix composes");
    // The first cut is placed at the first sampled time, the second after it.
    assert!(close(at(&stack, 0.0).0, 100.0));
    assert!(close(at(&stack, 1.0).0, 101.0));
    // Half way back to a: a(2) = 2 over the first cut's b(2) = 102.
    let (x, _) = at(&stack, 2.0);
    assert!(close(x, 52.0), "x was {x}");
    assert!(close(at(&stack, 3.0).0, 3.0));
    assert!(close(at(&stack, 6.0).0, 6.0));
}

#[test]
fn what_a_mix_delivers_is_a_clip_the_next_node_reads() {
    let stack = compose(&format!(
        r#"{CUT},
            {{ "id": "hop", "type": "move", "input": "m", "joint": "J",
               "by": [0.0, 5.0, 0.0] }}"#
    ))
    .expect("the mix composes");
    let pose = stack.animation().pose(stack.rig(), 0.0);
    assert!(close(pose.local[0].translation[0], 102.0));
    assert!(close(pose.local[0].translation[1], 5.0));
    // The clip the mix cut together spans its cuts, and the node after it
    // reads no time outside that.
    assert_eq!(stack.animation().range(), Some((0.0, 2.0)));
    assert_eq!(stack.times(), &[0.0, 1.0, 2.0]);
}

#[test]
fn a_cut_must_name_one_of_the_mixs_inputs() {
    let error = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "at": 0 } ] }"#,
    )
    .err()
    .expect("an input outside the list is refused");
    assert!(error.contains("not one of its inputs"), "{error}");
}

#[test]
fn a_cut_refuses_a_stretch_and_a_duration_together() {
    let error = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "stretch": 2, "duration": 4 } ] }"#,
    )
    .err()
    .expect("stretch and duration are one or the other");
    assert!(error.contains("stretch or duration"), "{error}");
}

#[test]
fn a_cut_refuses_a_window_that_does_not_rise() {
    let error = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "b"],
              "clips": [ { "input": "b", "from": 2, "to": 4, "blend": [4, 0] } ] }"#,
    )
    .err()
    .expect("a blend window must rise");
    assert!(error.contains("blend window"), "{error}");
}

#[test]
fn clips_of_two_rigs_cannot_be_cut_together() {
    let error = compose(
        r#",
            { "id": "m", "type": "mix", "inputs": ["a", "k"],
              "clips": [ { "input": "k", "from": 2, "to": 4, "at": 0 } ] }"#,
    )
    .err()
    .expect("two rigs cannot be mixed");
    assert!(error.contains("one rig"), "{error}");
}
