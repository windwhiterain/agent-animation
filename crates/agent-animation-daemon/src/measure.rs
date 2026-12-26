//! `measure`: numbers over a stretch of a clip.

use agent_animation_graph::{Animation, Measure, Times};
use serde_json::Value;

use crate::args::Args;
use crate::asset::Asset;

pub fn measure(args: &Args) -> Result<Value, String> {
    let path = args.required_string("asset", "measure")?;
    let asset = Asset::open(&path, args.string("skeleton").as_deref())?;
    let rig = asset.rig();
    let animation = asset.animation();
    let measures = measures(args)?;
    let times = times(args, &animation)?;
    let measurements = measures
        .iter()
        .map(|measure| agent_animation_graph::measure(&rig, &animation, measure, &times))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    serde_json::to_value(measurements).map_err(|error| error.to_string())
}

fn measures(args: &Args) -> Result<Vec<Measure>, String> {
    let mut measures = Vec::new();
    for value in args.strings("distance")? {
        let (joint, point) = split(&value, ':', "distance")?;
        measures.push(Measure::Distance {
            joint: joint.to_owned(),
            to: [number(point, 0)?, number(point, 1)?, number(point, 2)?],
        });
    }
    for value in args.strings("height")? {
        let (joint, ground) = split(&value, ':', "height")?;
        measures.push(Measure::Height {
            joint: joint.to_owned(),
            ground: ground
                .parse()
                .map_err(|error| format!("height: {error}"))?,
        });
    }
    for value in args.strings("between")? {
        let (a, b) = split(&value, ':', "between")?;
        measures.push(Measure::Between {
            a: a.to_owned(),
            b: b.to_owned(),
        });
    }
    for value in args.strings("angle")? {
        let mut parts = value.splitn(3, ':');
        let a = parts.next().unwrap_or_default();
        let b = parts.next().ok_or("angle wants <a>:<b>:<c>")?;
        let c = parts.next().ok_or("angle wants <a>:<b>:<c>")?;
        measures.push(Measure::Angle {
            a: a.to_owned(),
            b: b.to_owned(),
            c: c.to_owned(),
        });
    }
    for value in args.strings("channel")? {
        measures.push(Measure::Weight { channel: value });
    }
    if measures.is_empty() {
        return Err(
            "measure wants at least one of distance, height, between, angle, channel".into(),
        );
    }
    Ok(measures)
}

fn times(args: &Args, animation: &Animation) -> Result<Vec<f64>, String> {
    let (start, end) = animation
        .range()
        .ok_or("the clip has no keys to measure")?;
    Times {
        start: Some(args.f64("from")?.unwrap_or(start)),
        end: Some(args.f64("to")?.unwrap_or(end)),
        step: Some(args.f64("step")?.unwrap_or(1.0)),
    }
    .resolve(animation)
    .map_err(|error| error.to_string())
}

fn split<'a>(value: &'a str, separator: char, name: &str) -> Result<(&'a str, &'a str), String> {
    value
        .split_once(separator)
        .ok_or_else(|| format!("{name} wants two parts separated by {separator}"))
}

fn number(point: &str, index: usize) -> Result<f32, String> {
    point
        .split(',')
        .nth(index)
        .ok_or_else(|| "a point is <x>,<y>,<z>".to_owned())?
        .parse()
        .map_err(|error| format!("a point is <x>,<y>,<z>: {error}"))
}
