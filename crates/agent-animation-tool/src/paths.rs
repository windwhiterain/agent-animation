//! `paths`: where a joint, a handle, or a bone as a layer left it is at every
//! time — as numbers an agent can read, and as a picture it can look at.
//!
//! A trajectory is read from the asset's own clip, from a graph's whole
//! stack, or — with `--layer` — from the animation as the layers before one
//! node left it, which is what that node's anchors are.

use agent_animation_graph::{Animation, Controllers, Graph, Rig, Times, world_position};
use glam::{Mat3, Vec3};

use crate::arguments::Arguments;
use crate::asset::{Asset, read_graph};
use crate::png::Canvas;

/// One trajectory: what it is called, and where it is at every sampled time.
struct Path {
    name: String,
    samples: Vec<(f64, Vec3)>,
}

/// The colours the trajectories are drawn in, in the order they are given.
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

pub fn paths(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let source = arguments.first().ok_or("paths wants an asset")?;
    let asset = Asset::open(source, arguments.value("--skeleton"))?;
    let rig = asset.rig();
    let base = asset.animation();

    // What the trajectories are read from: the clip itself, a graph's whole
    // stack, or — with `--layer` — the animation and the handles as the layers
    // before one node left them, which is what that node reads.
    let mut span = base.range();
    let (animation, handles) = match arguments.value("--graph") {
        Some(path) => {
            let graph = Graph::from_json(&read_graph(path)?, &rig)?;
            let stack = graph.compose(&rig, &base)?;
            let sampled = graph.times(&base)?;
            if let (Some(first), Some(last)) = (sampled.first(), sampled.last()) {
                span = Some((*first, *last));
            }
            let layers = stack.layers();
            let index = match arguments.value("--layer") {
                Some(layer) => layer.parse()?,
                None => layers.len(),
            };
            if index > layers.len() {
                return Err(format!(
                    "--layer {index} is past the last layer, {}",
                    layers.len()
                )
                .into());
            }
            let mut animation = base.clone();
            let mut handles = Controllers::new();
            for layer in &layers[..index] {
                animation.apply(&layer.delta);
                handles.extend(&layer.controllers);
            }
            (animation, Some(handles))
        }
        None => {
            if arguments.value("--layer").is_some() {
                return Err("--layer wants --graph".into());
            }
            (base.clone(), None)
        }
    };

    let times = times(arguments, &animation, span)?;
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
        return Err("the stretch holds no time".into());
    };
    let mut trajectories = Vec::new();
    for name in arguments.values("--joint") {
        let joint = rig
            .joint(name)
            .ok_or_else(|| format!("the rig has no joint {name}"))?;
        trajectories.push(Path {
            name: name.to_owned(),
            samples: times
                .iter()
                .map(|&time| (time, animation.pose(&rig, time).world[joint].w_axis.truncate()))
                .collect(),
        });
    }
    for name in arguments.values("--controller") {
        let handles = handles.as_ref().ok_or("--controller wants --graph")?;
        let samples = times
            .iter()
            .map(|&time| {
                let point = handles
                    .at(name, time)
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
        return Err("paths wants at least one of --joint, --controller".into());
    }

    let view = arguments.value("--view").unwrap_or("side");
    let (right, up) = axes(view, &rig, &animation, first)?;
    if arguments.flag("--json") {
        let json = serde_json::json!({
            "view": view,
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
        });
        println!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }

    println!(
        "{} trajectories over {} times {first}..{last}, in the {view} view",
        trajectories.len(),
        times.len()
    );
    for (index, path) in trajectories.iter().enumerate() {
        let (step, from, to) = largest_step(path);
        let color = COLORS[index % COLORS.len()];
        println!(
            "  {index:>2} #{:02x}{:02x}{:02x} {:<20} {:>4} samples  largest step {step:>8.3} from {from:.0} to {to:.0}",
            color[0],
            color[1],
            color[2],
            path.name,
            path.samples.len(),
        );
    }
    if let Some(out) = arguments.value("--out") {
        plot(&trajectories, right, up, out)?;
        println!("wrote {out}: one dot per sampled time, in the colours above");
    }
    Ok(())
}

/// The times to trace at: the stretch the animation is sampled over, one time
/// code apart, unless the command line says otherwise.
fn times(
    arguments: &Arguments,
    animation: &Animation,
    span: Option<(f64, f64)>,
) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let number = |name: &str| -> Result<Option<f64>, Box<dyn std::error::Error>> {
        arguments.value(name).map(str::parse).transpose().map_err(Into::into)
    };
    let (start, end) = span.ok_or("the clip has no keys to trace")?;
    Ok(Times {
        start: Some(number("--from")?.unwrap_or(start)),
        end: Some(number("--to")?.unwrap_or(end)),
        step: Some(number("--step")?.unwrap_or(1.0)),
    }
    .resolve(animation)?)
}

/// The two world directions a view reads a point along: the horizontal one and
/// the vertical one of the picture. `side`, `front` and `top` are the
/// character's own, taken from its root joint at `time`.
fn axes(
    view: &str,
    rig: &Rig,
    animation: &Animation,
    time: f64,
) -> Result<(Vec3, Vec3), Box<dyn std::error::Error>> {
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
            return Err(format!("--view is side, front, top, xy, xz or yz, not {other}").into());
        }
    })
}

/// The largest distance between two consecutive samples, and the times it is
/// between: what a jump is.
fn largest_step(path: &Path) -> (f32, f64, f64) {
    path.samples
        .windows(2)
        .map(|pair| (pair[1].1.distance(pair[0].1), pair[0].0, pair[1].0))
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .unwrap_or((0.0, 0.0, 0.0))
}

/// Draw every trajectory into one picture: a line through its samples, and a
/// dot at each of them, so a curve reads as a curve and a jump as a long
/// straight piece between two dots.
fn plot(paths: &[Path], right: Vec3, up: Vec3, out: &str) -> Result<(), Box<dyn std::error::Error>> {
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
    let mut bounds = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for (x, y) in projected.iter().flatten() {
        bounds = (bounds.0.min(*x), bounds.1.max(*x), bounds.2.min(*y), bounds.3.max(*y));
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
    canvas.write(out)
}
