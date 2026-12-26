//! `layers`: what each layer of a graph did, and what it asked for and did not
//! get.

use agent_animation_graph::{Cache, Rig, Stack};
use serde_json::Value;

use crate::args::Args;
use crate::asset::load_graph;
use crate::report::{self, json_extreme, json_residual, short};

pub fn layers(args: &Args, cache: &mut Cache) -> Result<Value, String> {
    let graph_value = args
        .get("graph")
        .ok_or("layers wants graph")?;
    let graph = load_graph(graph_value)?;
    let window = args.window()?;
    let node = args.string("node");
    let at = args.f64("at")?;
    // One time is answered on its own: `compose_at` solves only the nodes and
    // sampled times that time needs, and pulls an `ik_general` warm chain
    // along with it. A graph whose times carry no step is answered by the
    // whole composition, and a time its clock does not sample has no
    // residuals — the same answer as before, without solving anything.
    let demand = match at {
        Some(at) => match graph.clock_times(&window) {
            Ok(clock) if clock.iter().any(|time| (time - at).abs() <= 1.0e-6) => Some(at),
            Ok(_) => {
                return Ok(serde_json::json!({
                    "time": at,
                    "cache": {"hits": 0, "misses": 0},
                    "layers": [],
                }));
            }
            Err(_) => None,
        },
        None => None,
    };
    let cached = args.cache_enabled();
    let stack = match (demand, node.as_deref(), cached) {
        (Some(at), node, true) => graph.compose_at_cached(&window, node, &[at], cache),
        (Some(at), node, false) => graph.compose_at(&window, node, &[at]),
        (None, Some(node), true) => graph.compose_until_cached(&window, node, cache),
        (None, Some(node), false) => graph.compose_until(&window, node),
        (None, None, true) => graph.compose_window_cached(&window, cache),
        (None, None, false) => graph.compose_window(&window),
    }
    .map_err(|error| error.to_string())?;
    let times = stack.times();
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
        return Err("the graph samples no time".into());
    };
    let selected = match args.usize("layer")? {
        Some(index) => {
            if index >= stack.layers().len() {
                return Err(format!(
                    "layer {index} is past the last layer, {}",
                    stack.layers().len()
                ));
            }
            Some(index)
        }
        None => None,
    };
    if let Some(at) = at {
        return at_time(&stack, selected, at);
    }

    let summaries = report::summarize(&stack, times, selected);
    Ok(serde_json::json!({
        "times": {"first": first, "last": last, "count": times.len()},
        "cache": {"hits": stack.cache_hits(), "misses": stack.cache_misses()},
        "layers": summaries.iter().map(|summary| {
            let rig = stack.layer_rig(summary.index);
            serde_json::json!({
                "id": stack.ids().get(summary.index),
                "index": summary.index,
                "kind": summary.kind,
                "ms": stack
                    .layer_durations()
                    .get(summary.index)
                    .map_or(0.0, |duration| duration.as_secs_f64() * 1.0e3),
                "cached": stack.layer_cached(summary.index),
                "keys": summary.keys,
                "written": summary.written.iter().map(|&joint| short(rig, joint)).collect::<Vec<_>>(),
                "moved": summary.moved.map(|extreme| json_extreme(rig, extreme)),
                "turned": summary.turned.map(|extreme| json_extreme(rig, extreme)),
                "corner": summary.corner.map(|extreme| json_extreme(rig, extreme)),
                "unmet": summary.unmet.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
                "held": summary.held.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
                "residuals": stack.layers()[summary.index]
                    .residuals
                    .iter()
                    .map(|residual| json_residual(rig, residual))
                    .collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    }))
}

fn at_time(stack: &Stack, selected: Option<usize>, at: f64) -> Result<Value, String> {
    let mut reports = Vec::new();
    for (index, layer) in stack.layers().iter().enumerate() {
        if selected.is_some_and(|only| only != index) {
            continue;
        }
        let mut residuals = layer
            .residuals
            .iter()
            .filter(|residual| (residual.time - at).abs() <= 1.0e-6)
            .collect::<Vec<_>>();
        if residuals.is_empty() {
            continue;
        }
        residuals.sort_by(|left, right| right.error.total_cmp(&left.error));
        let kind = stack.kinds().get(index).copied().unwrap_or("node");
        reports.push((index, kind, residuals));
    }
    Ok(serde_json::json!({
        "time": at,
        "cache": {"hits": stack.cache_hits(), "misses": stack.cache_misses()},
        "layers": reports.iter().map(|(index, kind, residuals)| {
            let rig: &Rig = stack.layer_rig(*index);
            serde_json::json!({
                "id": stack.ids().get(*index),
                "index": index,
                "kind": kind,
                "cached": stack.layer_cached(*index),
                // How many sampled times this layer was solved at: one for a
                // pointwise node, and the chain up to the asked time for a
                // warm-started solve.
                "solved": stack.layer_times(*index).len(),
                "residuals": residuals.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    }))
}
