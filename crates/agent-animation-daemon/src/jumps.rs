//! `jumps`: where a clip's motion is not a curve.

use std::collections::HashSet;

use agent_animation_graph::Times;
use glam::Vec3;
use serde_json::Value;

use crate::args::Args;
use crate::asset::Asset;
use crate::corner::corners;

struct Jump {
    joint: String,
    index: usize,
    at: usize,
    time: f64,
    change: f32,
    spike: f32,
    before: f32,
    after: f32,
}

pub fn jumps(args: &Args) -> Result<Value, String> {
    let path = args.required_string("asset", "jumps")?;
    let asset = Asset::open(&path, args.string("skeleton").as_deref())?;
    let rig = asset.rig();
    let animation = asset.animation();
    let (start, end) = animation
        .range()
        .ok_or("the clip has no keys to measure")?;
    let times = Times {
        start: Some(args.f64("from")?.unwrap_or(start)),
        end: Some(args.f64("to")?.unwrap_or(end)),
        step: Some(args.f64("step")?.unwrap_or(1.0)),
    }
    .resolve(&animation)
    .map_err(|error| error.to_string())?;
    let threshold = args.f32("threshold")?.unwrap_or(5.0);
    let poses = times
        .iter()
        .map(|&time| animation.pose(&rig, time))
        .collect::<Vec<_>>();
    let mut found = Vec::new();
    for (index, path) in rig.skeleton().joints.iter().enumerate() {
        let points = poses
            .iter()
            .map(|pose| pose.world[index].w_axis.truncate())
            .collect::<Vec<Vec3>>();
        for corner in corners(&points) {
            if corner.spike >= threshold {
                found.push(Jump {
                    joint: path.rsplit('/').next().unwrap_or(path).to_owned(),
                    index,
                    at: corner.at,
                    time: times[corner.at],
                    change: corner.change,
                    spike: corner.spike,
                    before: corner.before,
                    after: corner.after,
                });
            }
        }
    }
    let parents = &rig.skeleton().parents;
    let flagged = found
        .iter()
        .map(|jump| (jump.index, jump.at))
        .collect::<HashSet<_>>();
    found.retain(|jump| {
        let mut parent = parents[jump.index];
        while parent >= 0 {
            let above = parent as usize;
            if flagged.contains(&(above, jump.at)) {
                return false;
            }
            parent = parents[above];
        }
        true
    });
    found.sort_by(|left, right| right.spike.total_cmp(&left.spike));
    Ok(serde_json::json!(found
        .iter()
        .map(|jump| {
            serde_json::json!({
                "joint": jump.joint,
                "time": jump.time,
                "spike": jump.spike,
                "change": jump.change,
                "speed_before": jump.before,
                "speed_after": jump.after,
            })
        })
        .collect::<Vec<_>>()))
}
