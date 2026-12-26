//! `run_graph`: compose a graph written as JSON, and bake it into a copy of an
//! imported asset's scene when an output path is given.

use agent_animation::MainAxes;
use agent_animation_graph::{Cache, Rig, bake, world_position};
use agent_usd::{CharacterScene, Stage};
use serde_json::Value;

use crate::args::Args;
use crate::asset::load_graph;
use crate::report::{self, json_extreme, json_residual};

pub fn run_graph(args: &Args, cache: &mut Cache) -> Result<Value, String> {
    let graph_value = args.get("graph").ok_or("run_graph wants graph")?;
    let graph = load_graph(graph_value)?;
    let window = args.window()?;
    // `node` names the node whose clip to answer: only what that node reads is
    // composed, and with `out` it is that node's clip that is baked.
    let node = args.string("node");
    let cached = args.cache_enabled();
    let stack = match (node.as_deref(), cached) {
        (Some(node), true) => graph.compose_until_cached(&window, node, cache),
        (Some(node), false) => graph.compose_until(&window, node),
        (None, true) => graph.compose_window_cached(&window, cache),
        (None, false) => graph.compose_window(&window),
    }
    .map_err(|error| error.to_string())?;
    let times = stack.times();
    let range = stack.animation().range();
    let summaries = report::summarize(&stack, times, None);

    let bake_report = match args.string("out") {
        Some(output) => Some(
            bake_out(
                &stack,
                args.string("skeleton").as_deref(),
                &output,
                range,
            )
            .map_err(|error| error.to_string())?,
        ),
        None => None,
    };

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
                "cached": stack.layer_cached(summary.index),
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
    Ok(serde_json::json!({
        "times": times,
        "range": range,
        "layers": layers,
        "controllers": controllers,
        "bake": bake,
        "cache": {"hits": stack.cache_hits(), "misses": stack.cache_misses()},
    }))
}

fn bake_out(
    stack: &agent_animation_graph::Stack,
    skeleton_filter: Option<&str>,
    output: &str,
    range: Option<(f64, f64)>,
) -> Result<agent_animation_graph::BakeReport, Box<dyn std::error::Error>> {
    let flow = stack.flow();
    let parts = flow.parts();
    // A `bone` node's part stands for a bone the graph authored itself: it
    // has no asset file, so it has nowhere to be baked and is left out of the
    // copy.
    let real = |part: &agent_animation_graph::Part| !part.asset.is_empty();
    if !parts.iter().any(real) {
        return Err("run_graph --out wants an import node in the graph to bake into".into());
    }
    let base = skeleton_filter
        .and_then(|path| {
            parts
                .iter()
                .position(|part| part.skeleton == path && real(part))
        })
        .or_else(|| parts.iter().position(real))
        .unwrap_or(0);

    agent_usd::copy_asset(&parts[base].asset, output)?;
    if let Some(sidecar) = MainAxes::beside(&parts[base].asset) {
        std::fs::copy(&sidecar, MainAxes::sidecar(output))?;
    }
    let asset_key = |path: &str| {
        std::fs::canonicalize(path).unwrap_or_else(|_| std::path::PathBuf::from(path))
    };
    let mut copies: Vec<(std::path::PathBuf, Option<String>, Vec<String>)> = vec![(
        asset_key(&parts[base].asset),
        None,
        vec![parts[base].skeleton.clone()],
    )];
    let mut prefixes: Vec<Option<String>> = vec![None; parts.len()];
    for (index, part) in parts.iter().enumerate() {
        if index == base || !real(part) {
            continue;
        }
        let key = asset_key(&part.asset);
        if let Some((_, prefix, skeletons)) = copies.iter_mut().find(|(asset, _, skeletons)| {
            *asset == key && !skeletons.contains(&part.skeleton)
        }) {
            prefixes[index] = prefix.clone();
            skeletons.push(part.skeleton.clone());
            continue;
        }
        let prefix = agent_usd::append_asset(output, &part.asset, &part.id)?;
        prefixes[index] = Some(prefix.clone());
        copies.push((key, Some(prefix), vec![part.skeleton.clone()]));
    }

    let stage = Stage::open(output)?;
    let mut scene = CharacterScene::import(&stage)?;
    let mut total = agent_animation_graph::BakeReport::default();
    let order = std::iter::once(base)
        .chain((0..parts.len()).filter(|index| *index != base && real(&parts[*index])));
    for index in order {
        let part = &parts[index];
        let output_path = match &prefixes[index] {
            Some(prefix) => format!("{prefix}{}", part.skeleton),
            None => part.skeleton.clone(),
        };
        let source = scene
            .skeletons
            .iter()
            .position(|definition| definition.path == output_path)
            .ok_or_else(|| format!("the baked stage has no skeleton {output_path}"))?;
        let target = if parts.len() == 1 {
            skeleton_filter
                .and_then(|path| scene.skeletons.iter().position(|definition| definition.path == path))
                .unwrap_or(source)
        } else {
            source
        };
        let rig = rig_for(&scene, source);
        let animation = flow
            .part_animation(index)
            .ok_or("the final flow has no such imported character")?;
        let report = bake(&mut scene, &stage, target, &rig, &animation)?;
        total.times = total.times.max(report.times);
        total.keys += report.keys;
        total.channel_keys += report.channel_keys;
        total.skipped.extend(report.skipped);
        total.skipped_channels.extend(report.skipped_channels);
    }
    total.skipped.sort();
    total.skipped.dedup();
    total.skipped_channels.sort();
    total.skipped_channels.dedup();
    if let Some((start, end)) = range {
        stage.set_time_range(start, end)?;
    }
    scene.save(&stage)?;
    Ok(total)
}

fn rig_for(scene: &CharacterScene, skeleton: usize) -> Rig {
    let channels = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .and_then(|map| scene.clips.get(map.clip))
        .map(|clip| clip.channels.clone())
        .unwrap_or_default();
    Rig::new(scene.skeletons[skeleton].clone(), MainAxes::default()).with_channels(channels)
}
