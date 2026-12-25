//! `run`: compose a graph written as JSON, and bake it into a copy of an
//! imported asset's scene when `--out` is given. Each layer is reported as
//! `layers` reports it.

use agent_animation::MainAxes;
use agent_animation_graph::{Flow, Graph, bake, world_position};
use agent_usd::{CharacterScene, Stage};

use crate::arguments::Arguments;
use crate::asset::read_graph;
use crate::report::{self, json_extreme, json_residual};

pub fn run(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let graph_path = arguments.value("--graph").ok_or("run wants --graph <file|->")?;
    let text = read_graph(graph_path)?;
    let graph = Graph::from_json(&text)?;
    let stack = graph.compose_window(&arguments.window()?)?;
    let times = stack.times();
    let range = stack.animation().range();
    let summaries = report::summarize(&stack, times, None);

    let bake_report = match arguments.value("--out") {
        Some(output) => Some(bake_out(&stack, arguments.value("--skeleton"), output, range)?),
        None => None,
    };

    if arguments.flag("--json") {
        let layers = stack
            .layers()
            .iter()
            .zip(&summaries)
            .map(|(layer, summary)| {
                let rig = stack.layer_rig(summary.index);
                serde_json::json!({
                    "id": stack.ids().get(summary.index),
                    "kind": summary.kind,
                    "ms": stack
                        .layer_durations()
                        .get(summary.index)
                        .map_or(0.0, |duration| duration.as_secs_f64() * 1.0e3),
                    "keys": layer.delta.key_count(),
                    "joints": layer.delta.joints().map(|(joint, _)| rig.name(joint)).collect::<Vec<_>>(),
                    "channels": layer.delta.channels().map(|(channel, _)| rig.channel_name(channel)).collect::<Vec<_>>(),
                    "controllers": layer.controllers.iter().map(|(name, _)| name).collect::<Vec<_>>(),
                    "moved": summary.moved.map(|extreme| json_extreme(rig, extreme)),
                    "turned": summary.turned.map(|extreme| json_extreme(rig, extreme)),
                    "corner": summary.corner.map(|extreme| json_extreme(rig, extreme)),
                    "unmet": summary.unmet.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
                    "held": summary.held.iter().map(|residual| json_residual(rig, residual)).collect::<Vec<_>>(),
                    "residuals": layer
                        .residuals
                        .iter()
                        .map(|residual| json_residual(rig, residual))
                        .collect::<Vec<_>>(),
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
        let bake = bake_report.map(|report| {
            serde_json::json!({
                "times": report.times,
                "keys": report.keys,
                "channel_keys": report.channel_keys,
                "skipped": report.skipped,
                "skipped_channels": report.skipped_channels,
            })
        });
        say!(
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

    let (Some(first), Some(last)) = (times.first(), times.last()) else {
        return Err("the graph samples no time".into());
    };
    say!(
        "composed {} layers over {} times {first}..{last}; the animation plays {range:?}",
        stack.layers().len(),
        times.len()
    );
    for summary in &summaries {
        let layer = &stack.layers()[summary.index];
        let layer_rig = stack.layer_rig(summary.index);
        let joints = layer
            .delta
            .joints()
            .map(|(joint, _)| layer_rig.name(joint))
            .collect::<Vec<_>>();
        let channels = layer
            .delta
            .channels()
            .map(|(channel, _)| layer_rig.channel_name(channel))
            .collect::<Vec<_>>();
        let handles = layer
            .controllers
            .iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        let id = stack.ids().get(summary.index).map(String::as_str).unwrap_or("");
        let ms = stack
            .layer_durations()
            .get(summary.index)
            .map_or(0.0, |duration| duration.as_secs_f64() * 1.0e3);
        say!(
            "  {index:>2} {kind:<9} {id:<10} {ms:>7.1} ms {keys:>6} keys  {joints}{channels}{handles}{motion}",
            kind = summary.kind,
            keys = layer.delta.key_count(),
            joints = joints.join(", "),
            channels = if channels.is_empty() {
                String::new()
            } else {
                format!("  channel {}", channels.join(", "))
            },
            handles = if handles.is_empty() {
                String::new()
            } else {
                format!("  -> {}", handles.join(", "))
            },
            motion = report::motion(layer_rig, summary),
            index = summary.index,
        );
        if let Some(unmet) = report::unmet(layer_rig, summary) {
            say!("      unmet: {unmet}");
        }
        if let Some(held) = report::held(layer_rig, summary) {
            say!("      held:  {held}");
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
        say!(
            "  handle {name}: {} at {first}, {} at {last}",
            at(*first),
            at(*last)
        );
    }
    if let Some(report) = bake_report {
        let target = arguments.value("--out").unwrap_or("");
        say!(
            "baked {} joint keys and {} channel keys at {} times into {target}; the stage plays {range:?}",
            report.keys, report.channel_keys, report.times
        );
        for joint in &report.skipped {
            say!("  the clip does not list {joint}, so its keys were not written");
        }
        for channel in &report.skipped_channels {
            say!("  the clip does not speak {channel}, so its weights were not written");
        }
    }
    Ok(())
}

/// Bake the final animation into a copy of the graph's imported scene: the
/// import whose skeleton `--skeleton` names, or the first import otherwise.
/// Extra joints from a merged rig are reported in `BakeReport::skipped`.
fn bake_out(
    stack: &agent_animation_graph::Stack,
    skeleton_filter: Option<&str>,
    output: &str,
    range: Option<(f64, f64)>,
) -> Result<agent_animation_graph::BakeReport, Box<dyn std::error::Error>> {
    let chosen: Option<(&String, &String, &Flow, usize)> = stack
        .imports()
        .iter()
        .find_map(|(id, asset, flow)| {
            let index = match skeleton_filter {
                Some(path) => flow
                    .scene
                    .skeletons
                    .iter()
                    .position(|definition| definition.path == path)?,
                None => flow.skeleton,
            };
            Some((id, asset, flow, index))
        })
        .or_else(|| {
            let (id, asset, flow) = stack.imports().first()?;
            Some((id, asset, flow, flow.skeleton))
        });

    let Some((_id, asset, _flow, skeleton)) = chosen else {
        return Err("run --out wants an import node in the graph to bake into".into());
    };

    // The source asset is never written to: everything happens in a copy.
    std::fs::copy(asset, output)?;
    if let Some(sidecar) = MainAxes::beside(asset) {
        std::fs::copy(&sidecar, MainAxes::sidecar(output))?;
    }
    let stage = Stage::open(output)?;
    let mut scene = CharacterScene::import(&stage)?;
    let report = bake(
        &mut scene,
        &stage,
        skeleton,
        stack.rig(),
        stack.animation(),
    )?;
    if let Some((start, end)) = range {
        stage.set_time_range(start, end)?;
    }
    scene.save(&stage)?;
    Ok(report)
}
