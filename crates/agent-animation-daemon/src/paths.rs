//! `paths`: where a joint, a handle, or a bone as a layer left it is at every
//! time.

use agent_animation_graph::{Animation, Cache, Controllers, Rig, Times, Window, world_position};
use glam::{Mat3, Vec3};
use serde_json::Value;

use crate::args::Args;
use crate::asset::load_graph;
use crate::png::Canvas;

struct Path {
    name: String,
    samples: Vec<(f64, Vec3)>,
}

const COLORS: [[u8; 3]; 8] = [
    [0xff, 0x6b, 0x6b],
    [0x4d, 0xc3, 0xff],
    [0xff, 0xd1, 0x66],
    [0x7d, 0xe0, 0x8a],
    [0xc7, 0x92, 0xff],
    [0xff, 0x9e, 0x64],
    [0x64, 0xd8, 0xd0],
    [0xf0, 0x7d, 0xc0],
];

pub fn paths(args: &Args, cache: &mut Cache) -> Result<Value, String> {
    let graph_value = args
        .get("graph")
        .ok_or("paths wants graph (the graph imports its asset)")?;
    let graph = load_graph(graph_value)?;
    let node = args.string("node");
    let cached = args.cache_enabled();
    let stack = match (node.as_deref(), cached) {
        (Some(node), true) => graph.compose_until_cached(&Window::all(), node, cache),
        (Some(node), false) => graph.compose_until(&Window::all(), node),
        (None, true) => graph.compose_window_cached(&Window::all(), cache),
        (None, false) => graph.compose(),
    }
    .map_err(|error| error.to_string())?;

    let layers = stack.layers();
    let index: usize = args.usize("layer")?.unwrap_or(layers.len());
    if index > layers.len() {
        return Err(format!(
            "layer {index} is past the last layer, {}",
            layers.len()
        ));
    }
    let (animation, rig, handles): (Animation, &Rig, Controllers) = if index == layers.len() {
        (stack.animation().clone(), stack.rig(), stack.controllers())
    } else {
        (
            stack.layer_before(index).clone(),
            stack.layer_rig(index),
            stack.layer_controllers_before(index).clone(),
        )
    };
    let mut span = animation.range();
    let sampled = graph.times(&animation).map_err(|error| error.to_string())?;
    if let (Some(first), Some(last)) = (sampled.first(), sampled.last()) {
        span = Some((*first, *last));
    }
    let (start, end) = span.ok_or("the clip has no keys to trace")?;
    let times = Times {
        start: Some(args.f64("from")?.unwrap_or(start)),
        end: Some(args.f64("to")?.unwrap_or(end)),
        step: Some(args.f64("step")?.unwrap_or(1.0)),
    }
    .resolve(&animation)
    .map_err(|error| error.to_string())?;
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
        return Err("the stretch holds no time".into());
    };
    let mut trajectories = Vec::new();
    for name in args.strings("joint")? {
        let joint = rig
            .joint(&name)
            .ok_or_else(|| format!("the rig has no joint {name}"))?;
        trajectories.push(Path {
            name: name.clone(),
            samples: times
                .iter()
                .map(|&time| (time, animation.pose(rig, time).world[joint].w_axis.truncate()))
                .collect(),
        });
    }
    for name in args.strings("controller")? {
        let samples = times
            .iter()
            .map(|&time| {
                let point = handles
                    .at(&name, time)
                    .and_then(world_position)
                    .ok_or_else(|| format!("no controller {name} at time {time}"))?;
                Ok((time, point))
            })
            .collect::<Result<Vec<_>, String>>()?;
        trajectories.push(Path {
            name: format!("handle {name}"),
            samples,
        });
    }
    if trajectories.is_empty() {
        return Err("paths wants at least one of joint, controller".into());
    }

    let view = args.string("view").unwrap_or_else(|| "side".to_owned());
    let (right, up) = axes(&view, rig, &animation, first)?;
    if let Some(out) = args.string("out") {
        plot(&trajectories, right, up, &out)?;
    }
    Ok(serde_json::json!({
        "view": view,
        "first": first,
        "last": last,
        "cache": {"hits": stack.cache_hits(), "misses": stack.cache_misses()},
        "out": args.get("out").and_then(Value::as_str),
        "paths": trajectories
            .iter()
            .map(|path| serde_json::json!({
                "name": path.name,
                "samples": path
                    .samples
                    .iter()
                    .map(|(time, point)| serde_json::json!([time, point.to_array()]))
                    .collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
    }))
}

fn axes(
    view: &str,
    rig: &Rig,
    animation: &Animation,
    time: f64,
) -> Result<(Vec3, Vec3), String> {
    let parents = &rig.skeleton().parents;
    let root = (0..parents.len())
        .find(|&joint| !usize::try_from(parents[joint]).is_ok_and(|parent| parent < joint))
        .ok_or("the rig has no root joint")?;
    let linear = Mat3::from_mat4(animation.pose(rig, time).world[root]);
    let horizontal = |vector: Vec3| Vec3::new(vector.x, vector.y, 0.0).normalize_or_zero();
    let forward = horizontal(-(linear * Vec3::Y));
    let left = horizontal(linear * Vec3::X);
    Ok(match view {
        "side" => (forward, Vec3::Z),
        "front" => (left, Vec3::Z),
        "top" => (left, forward),
        "xy" => (Vec3::X, Vec3::Y),
        "xz" => (Vec3::X, Vec3::Z),
        "yz" => (Vec3::Y, Vec3::Z),
        other => {
            return Err(format!(
                "view is side, front, top, xy, xz or yz, not {other}"
            ));
        }
    })
}

fn plot(paths: &[Path], right: Vec3, up: Vec3, out: &str) -> Result<(), String> {
    const WIDTH: usize = 900;
    const HEIGHT: usize = 900;
    const MARGIN: f32 = 40.0;
    let projected: Vec<Vec<(f32, f32)>> = paths
        .iter()
        .map(|path| {
            path.samples
                .iter()
                .map(|(_, point)| (point.dot(right), point.dot(up)))
                .collect()
        })
        .collect();
    let mut bounds = (
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
    );
    for (x, y) in projected.iter().flatten() {
        bounds = (
            bounds.0.min(*x),
            bounds.1.max(*x),
            bounds.2.min(*y),
            bounds.3.max(*y),
        );
    }
    let scale = ((WIDTH as f32 - 2.0 * MARGIN) / (bounds.1 - bounds.0).max(1.0e-6))
        .min((HEIGHT as f32 - 2.0 * MARGIN) / (bounds.3 - bounds.2).max(1.0e-6));
    let pixel = |(x, y): (f32, f32)| {
        (
            MARGIN + (x - bounds.0) * scale,
            HEIGHT as f32 - MARGIN - (y - bounds.2) * scale,
        )
    };
    let mut canvas = Canvas::new(WIDTH, HEIGHT, [18, 22, 28]);
    for (index, points) in projected.iter().enumerate() {
        let color = COLORS[index % COLORS.len()];
        for pair in points.windows(2) {
            canvas.line(pixel(pair[0]), pixel(pair[1]), 2, color);
        }
        for point in points {
            canvas.dot(pixel(*point), 2.5, color);
        }
    }
    canvas.write(out).map_err(|error| error.to_string())
}
