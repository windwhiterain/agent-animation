//! The node cache: a node's answer kept by what it was worked out from.
//!
//! A node is keyed by its configuration, the flows it reads and the times it
//! is applied at; a rewritten asset is a new input. An edited graph reuses
//! every node before the edit and composes only what follows it.

use std::path::{Path, PathBuf};

use agent_animation_graph::{Cache, Graph, Stack, Window};
use agent_usd::{CharacterScene, Stage};

const JOINT: &str = "Hips";

struct Fixture {
    directory: PathBuf,
    asset: PathBuf,
}

fn fixture(name: &str) -> Fixture {
    let directory = std::env::temp_dir().join(format!(
        "agent-animation-graph-cache-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("temp directory");
    let asset = directory.join("HumanFemale.walk.usdc");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/HumanFemale.walk.usdc");
    std::fs::copy(&source, &asset).expect("copy the asset");
    Fixture { directory, asset }
}

fn json_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `import` -> `hold` (freeze) -> `up` (move +Y) -> `last` (move by `tail`).
fn graph(asset: &Path, up: &str, tail: &str) -> Graph {
    Graph::from_json(&format!(
        r#"{{
          "times": {{ "start": 101, "end": 104, "step": 1 }},
          "nodes": [
            {{ "id": "char", "type": "import", "asset": "{}" }},
            {{ "id": "hold", "type": "freeze", "input": "char", "at": 101 }},
            {{ "id": "up", "type": "move", "input": "hold", "joint": "{JOINT}", "by": {up} }},
            {{ "id": "last", "type": "move", "input": "up", "joint": "{JOINT}", "by": {tail} }}
          ]
        }}"#,
        json_path(asset)
    ))
    .expect("the graph builds")
}

fn cached_flags(stack: &Stack) -> Vec<bool> {
    (0..stack.layers().len())
        .map(|index| stack.layer_cached(index))
        .collect()
}

fn translation(stack: &Stack, time: f64) -> [f64; 3] {
    stack.animation().pose(stack.rig(), time).local[0].translation
}

fn same(left: &Stack, right: &Stack) {
    assert_eq!(left.ids(), right.ids());
    assert_eq!(left.times(), right.times());
    for time in left.times() {
        let (a, b) = (translation(left, *time), translation(right, *time));
        assert!(
            a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1.0e-9),
            "at {time} one composition put the joint at {a:?} and the other at {b:?}"
        );
    }
    assert_eq!(left.layers(), right.layers());
}

#[test]
fn a_second_composition_answers_every_node_from_the_cache() {
    let fixture = fixture("again");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();

    let first = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");
    assert_eq!(first.cache_hits(), 0);
    assert_eq!(first.cache_misses(), 4, "the import and three step nodes");
    assert_eq!(cached_flags(&first), [false, false, false]);

    let second = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes again");
    assert_eq!(second.cache_hits(), 4);
    assert_eq!(second.cache_misses(), 0);
    assert_eq!(cached_flags(&second), [true, true, true]);

    let fresh = graph
        .compose_window(&Window::all())
        .expect("the graph composes without a cache");
    same(&first, &fresh);
    same(&second, &fresh);
    let _ = &fixture.directory;
}

#[test]
fn changing_the_tail_reuses_the_prefix() {
    let fixture = fixture("tail");
    let before = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let after = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 9.0]");
    let mut cache = Cache::default();
    before
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");

    let stack = after
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the edited graph composes");
    // The import, the hold and `up` did not change: only `last` is composed.
    assert_eq!(cached_flags(&stack), [true, true, false]);
    assert_eq!(stack.cache_hits(), 3);
    assert_eq!(stack.cache_misses(), 1);

    let fresh = after
        .compose_window(&Window::all())
        .expect("the edited graph composes without a cache");
    same(&stack, &fresh);
}

#[test]
fn changing_a_middle_node_invalidates_what_reads_it() {
    let fixture = fixture("middle");
    let before = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let after = graph(&fixture.asset, "[0.0, 6.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    before
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");

    let stack = after
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the edited graph composes");
    // `up` changed and `last` reads it: everything after the hold composes.
    assert_eq!(cached_flags(&stack), [true, false, false]);
    assert_eq!(stack.cache_hits(), 2);
    assert_eq!(stack.cache_misses(), 2);

    let fresh = after
        .compose_window(&Window::all())
        .expect("the edited graph composes without a cache");
    same(&stack, &fresh);
}

#[test]
fn a_rewritten_asset_is_a_new_input() {
    let fixture = fixture("asset");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");
    // The same bytes with another modification time: the asset was written
    // again, so every node that read it composes again.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&fixture.asset)
        .expect("open the asset");
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .expect("restamp the asset");
    let stack = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes again");
    assert_eq!(stack.cache_hits(), 0);
    assert_eq!(cached_flags(&stack), [false, false, false]);
}

#[test]
fn a_node_asked_for_on_its_own_warms_the_whole_composition() {
    let fixture = fixture("until");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    graph
        .compose_until_cached(&Window::all(), "up", &mut cache)
        .expect("composing to `up` composes");

    let whole = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the whole graph composes");
    // `up` was answered on the whole clock, which is the clock the whole
    // composition hands it: it, its hold and the import are reused.
    assert_eq!(cached_flags(&whole), [true, true, false]);
    assert_eq!(whole.cache_hits(), 3);
    assert_eq!(whole.cache_misses(), 1);
}

#[test]
fn a_narrower_window_is_composed_afresh() {
    let fixture = fixture("window");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");

    let narrow = Window {
        from: Some(103.0),
        to: None,
        step: None,
    };
    let stack = graph
        .compose_window_cached(&narrow, &mut cache)
        .expect("the narrow window composes");
    // A step node's key carries the times it is applied at, so the steps are
    // composed again; the import has no times in its key and is reused.
    assert_eq!(cached_flags(&stack), [false, false, false]);
    assert_eq!(stack.cache_hits(), 1);
    assert_eq!(stack.cache_misses(), 3);
    let fresh = graph
        .compose_window(&narrow)
        .expect("the narrow window composes without a cache");
    same(&stack, &fresh);
}

#[test]
fn a_time_asked_for_again_is_answered_from_the_cache() {
    let fixture = fixture("at");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    let first = graph
        .compose_at_cached(&Window::all(), None, &[102.0], &mut cache)
        .expect("one time composes");
    assert_eq!(first.cache_hits(), 0);
    let second = graph
        .compose_at_cached(&Window::all(), None, &[102.0], &mut cache)
        .expect("the same time composes again");
    assert_eq!(cached_flags(&second), [true, true, true]);
    assert_eq!(second.cache_hits(), 4);
    assert_eq!(second.cache_misses(), 0);

    let fresh = graph
        .compose_at(&Window::all(), None, &[102.0])
        .expect("the time composes without a cache");
    same(&first, &fresh);
    same(&second, &fresh);
}

#[test]
fn a_cache_of_no_capacity_keeps_nothing() {
    let fixture = fixture("empty");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::new(0);
    graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");
    let stack = graph
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes again");
    assert_eq!(stack.cache_hits(), 0);
    assert_eq!(stack.cache_misses(), 4);
    assert!(cache.is_empty());
}

#[test]
fn a_cache_holds_no_more_than_its_capacity() {
    let fixture = fixture("capacity");
    let graph = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    // A cache of four holds the four nodes the graph has, and a second
    // composition is answered from it.
    let mut roomy = Cache::new(4);
    graph
        .compose_window_cached(&Window::all(), &mut roomy)
        .expect("the graph composes");
    assert_eq!(roomy.len(), 4);
    let again = graph
        .compose_window_cached(&Window::all(), &mut roomy)
        .expect("the graph composes again");
    assert_eq!(again.cache_hits(), 4);

    // A cache of two keeps two entries, and composes the graph again: the
    // nodes it recomposes from the front evict the ones it held behind it.
    let mut small = Cache::new(2);
    graph
        .compose_window_cached(&Window::all(), &mut small)
        .expect("the graph composes");
    assert_eq!(small.len(), 2, "four nodes were composed, two fit");
    let stack = graph
        .compose_window_cached(&Window::all(), &mut small)
        .expect("the graph composes again");
    assert_eq!(stack.cache_hits(), 0);
    assert_eq!(stack.cache_misses(), 4);
    assert_eq!(small.len(), 2);
}

#[test]
fn the_cache_reads_a_graph_written_as_json() {
    // The asset the fixture copied is a real stage, so the import is the node
    // the key of which carries the file: the same content from another path
    // is another input.
    let fixture = fixture("path");
    let other = fixture.directory.join("other.usdc");
    std::fs::copy(&fixture.asset, &other).expect("copy the asset again");
    let one = graph(&fixture.asset, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let two = graph(&other, "[0.0, 5.0, 0.0]", "[0.0, 0.0, 5.0]");
    let mut cache = Cache::default();
    one.compose_window_cached(&Window::all(), &mut cache)
        .expect("the graph composes");
    let stack = two
        .compose_window_cached(&Window::all(), &mut cache)
        .expect("the second graph composes");
    assert_eq!(stack.cache_hits(), 0);

    // Both import the same joint, so both compose to the same answer.
    let stage = Stage::open(&fixture.asset).expect("open the asset");
    let scene = CharacterScene::import(&stage).expect("import the asset");
    assert!(scene.skeletons[0].joints.iter().any(|joint| joint == JOINT));
}
