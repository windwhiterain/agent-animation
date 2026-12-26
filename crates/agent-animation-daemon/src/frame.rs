//! `frame`: the whole evaluation of one frame.
//!
//! A render answers a picture; this answers the evaluated pose the picture was
//! drawn from — every joint's local pose and world transform, every blend
//! shape weight — for an asset's own clip or for a graph composed at that one
//! time (only the times that time reads are composed, as a still does). A
//! joint is read by any name the rig answers to: its path, its short name, or
//! `<import id>:<short>` for a merged graph.

use agent_animation_graph::{Animation, Cache, Part, Pose, Rig, Window};
use agent_usd::{JointPose, SkeletonDef};
use glam::{Mat3, Mat4};
use serde_json::{Value, json};

use crate::args::Args;
use crate::asset::{Asset, load_graph};

pub fn frame(args: &Args, cache: &mut Cache) -> Result<Value, String> {
    match (args.string("asset"), args.get("graph")) {
        (Some(asset), None) => frame_asset(args, &asset),
        (None, Some(value)) => frame_graph(args, value, cache),
        (Some(_), Some(_)) => Err("frame takes asset or graph, not both".into()),
        (None, None) => Err("frame wants asset or graph".into()),
    }
}

fn frame_asset(args: &Args, asset: &str) -> Result<Value, String> {
    let opened = Asset::open(asset, args.string("skeleton").as_deref())?;
    let rig = opened.rig();
    let animation = opened.animation();
    let time = match args.f64("time")? {
        Some(time) => time,
        None => middle(&animation),
    };
    let mut report = evaluate(args, &rig, &animation, &[], time)?;
    report["cache"] = json!({"hits": 0, "misses": 0});
    Ok(report)
}

fn frame_graph(args: &Args, value: &Value, cache: &mut Cache) -> Result<Value, String> {
    let graph = load_graph(value)?;
    let node = args.string("node");
    let cached = args.cache_enabled();
    let asked = args.f64("time")?;
    // A time asked for on its own composes only what that time reads, the way
    // `render_still` does; without one the whole clock is composed to find the
    // clip's middle.
    let demanded = asked.map(|time| vec![time]);
    let planned = demanded.is_some() && graph.clock_times(&Window::all()).is_ok();
    let composed = match (demanded.as_deref(), planned, cached) {
        (Some(times), true, true) => {
            graph.compose_at_cached(&Window::all(), node.as_deref(), times, cache)
        }
        (Some(times), true, false) => graph.compose_at(&Window::all(), node.as_deref(), times),
        (_, _, true) => match node.as_deref() {
            Some(node) => graph.compose_until_cached(&Window::all(), node, cache),
            None => graph.compose_window_cached(&Window::all(), cache),
        },
        (_, _, false) => match node.as_deref() {
            Some(node) => graph.compose_until(&Window::all(), node),
            None => graph.compose_window(&Window::all()),
        },
    };
    let stack = composed.map_err(|error| error.to_string())?;
    let time = match asked {
        Some(time) => time,
        None => middle(stack.animation()),
    };
    let hits = stack.cache_hits();
    let misses = stack.cache_misses();
    let mut report = evaluate(args, stack.rig(), stack.animation(), stack.flow().parts(), time)?;
    report["cache"] = json!({"hits": hits, "misses": misses});
    Ok(report)
}

/// The middle of the stretch a clip plays, or the first sampled time when the
/// clip has no stretch at all.
fn middle(animation: &Animation) -> f64 {
    match animation.range() {
        Some((start, end)) => (start + end) / 2.0,
        None => animation.key_times().first().copied().unwrap_or(0.0),
    }
}

/// One evaluated frame of `rig`'s skeleton at `time`.
fn evaluate(
    args: &Args,
    rig: &Rig,
    animation: &Animation,
    parts: &[Part],
    time: f64,
) -> Result<Value, String> {
    let definition = rig.skeleton();
    let pose = animation.pose(rig, time);
    let wanted = wanted_joints(args, rig)?;
    let skinning = if args.flag("skinning") {
        Some(agent_usd::skin_pose(definition, &pose.local).skinning)
    } else {
        None
    };
    let joints = (0..definition.joints.len())
        .filter(|joint| wanted.as_ref().is_none_or(|list| list.contains(joint)))
        .map(|joint| joint_value(rig, definition, parts, &pose, skinning.as_deref(), joint))
        .collect::<Vec<_>>();
    let selected_channels = args.strings("channel")?;
    for name in &selected_channels {
        if !rig
            .channels()
            .iter()
            .any(|channel| channel_matches(name, channel))
        {
            return Err(format!("the rig has no blend shape channel {name}"));
        }
    }
    let blend_shapes = rig
        .channels()
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            selected_channels.is_empty()
                || selected_channels
                    .iter()
                    .any(|wanted| channel_matches(wanted, name))
        })
        .map(|(index, name)| {
            json!({
                "name": name,
                "weight": animation.channel(index, time),
            })
        })
        .collect::<Vec<_>>();
    let mut value = json!({
        "time": time,
        "skeleton": {
            "path": definition.path,
            "joints": joints,
            "blend_shapes": blend_shapes,
        },
        "diagnostics": [],
    });
    if let Some(range) = animation.range() {
        value["range"] = json!([range.0, range.1]);
    }
    Ok(value)
}

/// The joints the call asked for, in skeleton order, or `None` for all of
/// them — every name resolved the way the rig resolves them.
fn wanted_joints(args: &Args, rig: &Rig) -> Result<Option<Vec<usize>>, String> {
    let names = args.strings("joint")?;
    if names.is_empty() {
        return Ok(None);
    }
    let mut indices = Vec::with_capacity(names.len());
    for name in &names {
        let joint = rig
            .joint(name)
            .ok_or_else(|| format!("the rig has no joint {name}"))?;
        indices.push(joint);
    }
    indices.sort_unstable();
    indices.dedup();
    Ok(Some(indices))
}

fn joint_value(
    rig: &Rig,
    definition: &SkeletonDef,
    parts: &[Part],
    pose: &Pose,
    skinning: Option<&[Mat4]>,
    joint: usize,
) -> Value {
    let name = rig.name(joint);
    let short = name.rsplit('/').next().unwrap_or(name);
    let part = parts
        .iter()
        .find(|part| joint >= part.joint_offset && joint < part.joint_offset + part.joint_count);
    let parent = definition
        .parents
        .get(joint)
        .copied()
        .and_then(|parent| usize::try_from(parent).ok())
        .filter(|parent| *parent < definition.joints.len())
        .map(|parent| rig.name(parent).to_owned());
    let local = pose.local[joint];
    let world = pose.world[joint];
    let decomposed = JointPose::from_matrix(world);
    let basis = Mat3::from_mat4(world).to_cols_array_2d();
    let mut value = json!({
        "name": name,
        "short": short,
        "parent": parent,
        "local": {
            "translation": local.translation,
            "rotation": local.rotation,
            "scale": local.scale,
        },
        "world": {
            "translation": world.w_axis.truncate().to_array(),
            "rotation": decomposed.rotation,
            "scale": decomposed.scale,
            "basis": basis,
        },
    });
    if let Some(part) = part {
        value["part"] = json!(part.id);
        value["qualified"] = json!(format!("{}:{short}", part.id));
    }
    if let Some(skinning) = skinning {
        value["skinning"] = json!(skinning[joint].to_cols_array_2d());
    }
    value
}

fn channel_matches(wanted: &str, name: &str) -> bool {
    name == wanted
        || name.rsplit('/').next() == Some(wanted)
        || name.rsplit(':').next() == Some(wanted)
}
