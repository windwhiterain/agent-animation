//! `layers`: what each layer of a graph did, and what it asked for and did not
//! get.
//!
//! ```text
//! agent-animation-tool layers <asset> --graph <file|-> [--layer N] [--at T] [--json]
//! ```
//!
//! A layer is one node of a graph: it reads the animation the layers before it
//! left and writes the keys it changes. Without `--at` the command prints one
//! line per layer — how many keys it wrote, how many joints, the joint it held
//! farthest from where it found it and the one it turned the most, the corner
//! it added to a joint's path, the worst of each kind of target its solve did
//! not meet, and the soft bounds the answer leans on with the pull each puts
//! on the solve. With `--at T` it lists every residual the layer has at that
//! one sampled time, worst first: what the solve at that frame asked the
//! joints for, how far its answer ended from it, the weight each term is held
//! at and the pull that weight gives it.
//!
//! A residual is a target the solve did not pay for — a limb that cannot reach
//! what it was asked to reach stops where its bones and limits leave it, and
//! the shortfall is the number — or a constraint it met to its tolerance. A
//! soft bound is the third thing: an answer held by one sits a hair past it,
//! so the number it reports is small however much the bound is doing, and the
//! pull (`weight · error`) is what says whether it is doing anything at all.
//! It is the alternative to proving in advance that a graph can be solved: the
//! solve already runs, and what it could not do is what it reports.

use agent_animation_graph::{Graph, Rig, Stack};

use crate::arguments::Arguments;
use crate::asset::{Asset, read_graph};
use crate::report::{self, json_residual, json_extreme, short};

pub fn layers(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let source = arguments.first().ok_or("layers wants an asset")?;
    let asset = Asset::open(source, arguments.value("--skeleton"))?;
    let rig = asset.rig();
    let base = asset.animation();
    let path = arguments
        .value("--graph")
        .ok_or("layers wants --graph <file|->")?;
    let graph = Graph::from_json(&read_graph(path)?, &rig)?;
    let stack = graph.compose(&rig, &base)?;
    let times = graph.times(&base)?;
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
        return at_time(arguments, &rig, &stack, &graph, selected, at);
    }

    let summaries = report::summarize(&rig, &base, &stack, &graph, &times, selected);
    if arguments.flag("--json") {
        let json = serde_json::json!({
            "times": {"first": first, "last": last, "count": times.len()},
            "layers": summaries.iter().map(|summary| serde_json::json!({
                "index": summary.index,
                "kind": summary.kind,
                "keys": summary.keys,
                "written": summary.written.iter().map(|&joint| short(&rig, joint)).collect::<Vec<_>>(),
                "moved": summary.moved.map(|extreme| json_extreme(&rig, extreme)),
                "turned": summary.turned.map(|extreme| json_extreme(&rig, extreme)),
                "corner": summary.corner.map(|extreme| json_extreme(&rig, extreme)),
                "unmet": summary.unmet.iter().map(|residual| json_residual(&rig, residual)).collect::<Vec<_>>(),
                "held": summary.held.iter().map(|residual| json_residual(&rig, residual)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }

    println!(
        "{} layers over {} times {first}..{last}",
        summaries.len(),
        times.len()
    );
    for summary in &summaries {
        let mut line = format!(
            "{:>3} {:<12} {:>6} keys  written {:>2}",
            summary.index,
            summary.kind,
            summary.keys,
            summary.written.len()
        );
        // A layer that writes a handful of joints is named by them: which
        // joints a solve may move is what its author decided.
        if summary.written.len() <= 12 && !summary.written.is_empty() {
            line.push_str(&format!(
                " ({})",
                summary
                    .written
                    .iter()
                    .map(|&joint| short(&rig, joint))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        line.push_str(&report::motion(&rig, summary));
        println!("{line}");
        if let Some(unmet) = report::unmet(&rig, summary) {
            println!("      unmet: {unmet}");
        }
        if let Some(held) = report::held(&rig, summary) {
            println!("      held:  {held}");
        }
    }
    Ok(())
}

/// Every residual one layer has at one sampled time, worst first: what the
/// solve at that frame asked for and how far its answer ended from it.
fn at_time(
    arguments: &Arguments,
    rig: &Rig,
    stack: &Stack,
    graph: &Graph,
    selected: Option<usize>,
    at: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut reports = Vec::new();
    for (index, (layer, node)) in stack.layers().iter().zip(graph.nodes()).enumerate() {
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
        reports.push((index, node.kind(), residuals));
    }
    if arguments.flag("--json") {
        let json = serde_json::json!({
            "time": at,
            "layers": reports.iter().map(|(index, kind, residuals)| serde_json::json!({
                "index": index,
                "kind": kind,
                "residuals": residuals.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }
    if reports.is_empty() {
        println!("no layer has a residual at {at}");
        return Ok(());
    }
    println!("residuals at {at}, worst first, in the unit each kind is measured in");
    for (index, kind, residuals) in &reports {
        println!(
            " {index:>3} {kind:<12} {} residual{}",
            residuals.len(),
            if residuals.len() == 1 { "" } else { "s" }
        );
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
            println!("{}", line.trim_end());
        }
    }
    Ok(())
}
