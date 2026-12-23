//! `run`: compose a graph written as JSON, and bake it into a copy of the
//! asset when one is asked for. Each layer is reported as `layers` reports it:
//! what it wrote, how far it moved it, the corner it added, and what its solve
//! asked for and did not get.

use agent_animation::MainAxes;
use agent_animation_graph::{Graph, bake, world_position};

use crate::arguments::Arguments;
use crate::asset::{Asset, read_graph};
use crate::report::{self, json_extreme, json_residual};

pub fn run(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let source = arguments.first().ok_or("run wants an asset")?;
    let graph_path = arguments.value("--graph").ok_or("run wants --graph <file|->")?;
    let text = read_graph(graph_path)?;

    // The source is never written to: with `--out` everything happens in a
    // copy of it, sidecar and all.
    let target = match arguments.value("--out") {
        Some(output) => {
            std::fs::copy(source, output)?;
            if let Some(sidecar) = MainAxes::beside(source) {
                std::fs::copy(&sidecar, MainAxes::sidecar(output))?;
            }
            output
        }
        None => source,
    };
    let mut asset = Asset::open(target, arguments.value("--skeleton"))?;
    let rig = asset.rig();
    let base = asset.animation();
    let graph = Graph::from_json(&text, &rig)?;
    let stack = graph.compose(&rig, &base)?;
    let times = graph.times(&base)?;
    let range = stack.animation().range();
    let summaries = report::summarize(&rig, &base, &stack, &graph, &times, None);

    let report = match arguments.value("--out") {
        Some(_) => {
            let report = bake(&mut asset.scene, &asset.stage, asset.skeleton, &rig, stack.animation())?;
            if let Some((start, end)) = range {
                asset.stage.set_time_range(start, end)?;
            }
            asset.scene.save(&asset.stage)?;
            Some(report)
        }
        None => None,
    };

    if arguments.flag("--json") {
        let layers = stack
            .layers()
            .iter()
            .zip(graph.nodes())
            .zip(&summaries)
            .map(|((layer, node), summary)| {
                serde_json::json!({
                    "kind": node.kind(),
                    "keys": layer.delta.key_count(),
                    "joints": layer.delta.joints().map(|(joint, _)| rig.name(joint)).collect::<Vec<_>>(),
                    "controllers": layer.controllers.iter().map(|(name, _)| name).collect::<Vec<_>>(),
                    "moved": summary.moved.map(|extreme| json_extreme(&rig, extreme)),
                    "turned": summary.turned.map(|extreme| json_extreme(&rig, extreme)),
                    "corner": summary.corner.map(|extreme| json_extreme(&rig, extreme)),
                    "unmet": summary.unmet.iter().map(|residual| json_residual(&rig, residual)).collect::<Vec<_>>(),
                    "held": summary.held.iter().map(|residual| json_residual(&rig, residual)).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        let controllers = stack
            .controllers()
            .iter()
            .map(|(name, samples)| {
                let at = samples
                    .iter()
                    .map(|(time, controllers)| {
                        serde_json::json!([
                            time,
                            world_position(controllers).map(|point| point.to_array())
                        ])
                    })
                    .collect::<Vec<_>>();
                (name.to_owned(), serde_json::json!(at))
            })
            .collect::<serde_json::Map<String, serde_json::Value>>();
        let bake = report.map(|report| {
            serde_json::json!({
                "times": report.times,
                "keys": report.keys,
                "skipped": report.skipped,
            })
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "times": times,
                "range": range,
                "layers": layers,
                "controllers": controllers,
                "bake": bake,
            }))?
        );
        return Ok(());
    }

    let (first, last) = match (times.first(), times.last()) {
        (Some(first), Some(last)) => (*first, *last),
        _ => return Err("the graph samples no time".into()),
    };
    println!(
        "composed {} layers over {} times {first}..{last}; the animation plays {range:?}",
        stack.layers().len(),
        times.len()
    );
    for summary in &summaries {
        let layer = &stack.layers()[summary.index];
        let joints = layer
            .delta
            .joints()
            .map(|(joint, _)| rig.name(joint))
            .collect::<Vec<_>>();
        let handles = layer
            .controllers
            .iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        println!(
            "  {index:>2} {:<9} {:>6} keys  {}{}{}",
            summary.kind,
            layer.delta.key_count(),
            joints.join(", "),
            if handles.is_empty() {
                String::new()
            } else {
                format!("  -> {}", handles.join(", "))
            },
            report::motion(&rig, summary),
            index = summary.index,
        );
        if let Some(unmet) = report::unmet(&rig, summary) {
            println!("      unmet: {unmet}");
        }
        if let Some(held) = report::held(&rig, summary) {
            println!("      held:  {held}");
        }
    }
    let handles = stack.controllers();
    for (name, _) in handles.iter() {
        let at = |time: f64| {
            handles
                .at(name, time)
                .and_then(world_position)
                .map(|point| format!("({:.2}, {:.2}, {:.2})", point.x, point.y, point.z))
                .unwrap_or_else(|| "no position".to_owned())
        };
        println!(
            "  handle {name}: {} at {first}, {} at {last}",
            at(first),
            at(last)
        );
    }
    if let Some(report) = report {
        println!(
            "baked {} keys at {} times into {target}; the stage plays {range:?}",
            report.keys, report.times
        );
        for joint in &report.skipped {
            println!("  the clip does not list {joint}, so its keys were not written");
        }
    }
    Ok(())
}
