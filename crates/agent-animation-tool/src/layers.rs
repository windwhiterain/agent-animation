//! `layers`: what each layer of a graph did, and what it asked for and did not
//! get.
//!
//! ```text
//! agent-animation-tool layers --graph <file|-> [--layer N] [--at T] [--from T] [--to T] [--step S] [--skeleton <path>] [--json]
//! ```
//!
//! A layer is one step node of a graph (in topological order): it reads the
//! flow its `input` names and writes the keys it changes. Without `--at` the
//! command prints one line per layer — how many keys it wrote, how many
//! joints, the joint it held farthest from where it found it and the one it
//! turned the most, the corner it added to a joint's path, the worst of each
//! kind of target its solve did not meet, and the soft bounds the answer leans
//! on with the pull each puts on the solve. With `--at T` it lists every
//! residual the layer has at that one sampled time, worst first. `--at T`,
//! `--from T`, `--to T` and `--step S` also cut the times the graph is run
//! over, so one time costs one solve rather than the whole clip. The scenes
//! come from the graph's own `import` nodes. Each line names the node's `id`
//! and how long the node took to apply.

use agent_animation_graph::{Graph, Rig, Stack};

use crate::arguments::Arguments;
use crate::asset::read_graph;
use crate::report::{self, json_extreme, json_residual, short};

pub fn layers(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let path = arguments
        .value("--graph")
        .ok_or("layers wants --graph <file|->")?;
    let graph = Graph::from_json(&read_graph(path)?)?;
    let stack = graph.compose_window(&arguments.window()?)?;
    let times = stack.times();
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
        return Err("the graph samples no time".into());
    };
    let selected = match arguments.value("--layer") {
        Some(value) => {
            let index: usize = value.parse()?;
            if index >= stack.layers().len() {
                return Err(format!(
                    "--layer {index} is past the last layer, {}",
                    stack.layers().len()
                )
                .into());
            }
            Some(index)
        }
        None => None,
    };
    if let Some(value) = arguments.value("--at") {
        let at: f64 = value.parse()?;
        return at_time(arguments, &stack, selected, at);
    }

    let summaries = report::summarize(&stack, times, selected);
    if arguments.flag("--json") {
        let json = serde_json::json!({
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
                    // Every residual the layer has at every sampled time: an
                    // author reads the list it wants out of these, by kind, by
                    // joint, by time or by priority level.
                    "residuals": stack.layers()[summary.index]
                        .residuals
                        .iter()
                        .map(|residual| json_residual(rig, residual))
                        .collect::<Vec<_>>(),
                })
            }).collect::<Vec<_>>(),
        });
        say!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }

    say!(
        "{} layers over {} times {first}..{last}",
        summaries.len(),
        times.len()
    );
    for summary in &summaries {
        let rig = stack.layer_rig(summary.index);
        let id = stack.ids().get(summary.index).map(String::as_str).unwrap_or("");
        let ms = stack
            .layer_durations()
            .get(summary.index)
            .map_or(0.0, |duration| duration.as_secs_f64() * 1.0e3);
        let mut line = format!(
            "{:>3} {:<12} {:<10} {:>7.1} ms {:>6} keys  written {:>2}",
            summary.index,
            summary.kind,
            id,
            ms,
            summary.keys,
            summary.written.len()
        );
        if summary.written.len() <= 12 && !summary.written.is_empty() {
            line.push_str(&format!(
                " ({})",
                summary
                    .written
                    .iter()
                    .map(|&joint| short(rig, joint))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        line.push_str(&report::motion(rig, summary));
        say!("{line}");
        if let Some(unmet) = report::unmet(rig, summary) {
            say!("      unmet: {unmet}");
        }
        if let Some(held) = report::held(rig, summary) {
            say!("      held:  {held}");
        }
    }
    Ok(())
}

/// Every residual one layer has at one sampled time, worst first: what the
/// solve at that frame asked for and how far its answer ended from it.
fn at_time(
    arguments: &Arguments,
    stack: &Stack,
    selected: Option<usize>,
    at: f64,
) -> Result<(), Box<dyn std::error::Error>> {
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
    if arguments.flag("--json") {
        let json = serde_json::json!({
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
        });
        say!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }
    if reports.is_empty() {
        say!("no layer has a residual at {at}");
        return Ok(());
    }
    say!("residuals at {at}, worst first, in the unit each kind is measured in");
    for (index, kind, residuals) in &reports {
        let id = stack.ids().get(*index).map(String::as_str).unwrap_or("");
        say!(
            " {index:>3} {kind:<12} {id:<10} {} residual{}",
            residuals.len(),
            if residuals.len() == 1 { "" } else { "s" }
        );
        let rig = stack.layer_rig(*index);
        for residual in residuals {
            let mut line = format!(
                "       {:>10.4} {:<3} {:<18} {:<20}",
                residual.error,
                report::residual_unit(residual.kind),
                short(rig, residual.joint),
                report::residual_text(residual.kind),
            );
            if let Some(weight) = residual.weight {
                line.push_str(&format!(
                    "weight {weight:.4}, pulling {:.0}",
                    report::pull(residual)
                ));
            }
            if let Some(priority) = residual.priority {
                line.push_str(&format!(", level {priority}"));
            }
            say!("{}", line.trim_end());
        }
    }
    Ok(())
}
