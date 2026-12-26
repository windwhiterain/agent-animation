//! `layers`: what each layer of a graph did, and what it asked for and did not
//! get.

use agent_animation_graph::{Rig, Stack};
use serde_json::Value;

use crate::args::Args;
use crate::asset::load_graph;
use crate::report::{self, json_extreme, json_residual, short};

pub fn layers(args: &Args) -> Result<Value, String> {
    let graph_value = args
        .get("graph")
        .ok_or("layers wants graph")?;
    let graph = load_graph(graph_value)?;
    let stack = graph
        .compose_window(&args.window()?)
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
    if let Some(at) = args.f64("at")? {
        return at_time(&stack, selected, at);
    }

    let summaries = report::summarize(&stack, times, selected);
    Ok(serde_json::json!({
        "times": {"first": first, "last": last, "count": times.len()},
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
        "layers": reports.iter().map(|(index, kind, residuals)| {
            let rig: &Rig = stack.layer_rig(*index);
            serde_json::json!({
                "id": stack.ids().get(*index),
                "index": index,
                "kind": kind,
                "residuals": residuals.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    }))
}
