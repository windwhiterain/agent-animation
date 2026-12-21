//! `jumps`: where a clip's motion is not a curve. A joint whose speed changes
//! abruptly between two steps has a corner in its trajectory, and the size of
//! that change is how sharp the corner is — the same thing a picture of the
//! trajectory shows, as a number for every joint at once.
//!
//! Two numbers say it. `change` is how much the velocity stepped at that time:
//! large all the way through a fast stretch, because the joint is accelerating
//! there. `spike` is how far that step stands out of the steps around it: small
//! while the acceleration runs on smoothly, as large as the step itself where
//! the velocity breaks. A corner is a spike; a whip is not.
//!
//! A joint that jumps because the joint it hangs from jumped is not a jump of
//! its own: a hand that turns about a planted wrist carries every finger with
//! it. Only the joint at the root of a jump is kept, so what is listed is what
//! moved first and the rest can be read off the skeleton from it.

use std::collections::HashSet;

use agent_animation_graph::{Animation, Times};
use glam::Vec3;

use crate::arguments::Arguments;
use crate::asset::Asset;

/// One abrupt change of speed: which joint, at what time, how much the speed
/// changed, how far that stands out of the steps around it, and the speeds on
/// either side of it.
struct Jump {
    joint: String,
    index: usize,
    /// Which of the times read this is.
    at: usize,
    time: f64,
    change: f32,
    spike: f32,
    before: f32,
    after: f32,
}

pub fn jumps(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let path = arguments.first().ok_or("jumps wants an asset")?;
    let asset = Asset::open(path, arguments.value("--skeleton"))?;
    let rig = asset.rig();
    let animation = asset.animation();
    let times = times(arguments, &animation)?;
    let threshold: f32 = arguments
        .value("--threshold")
        .map(str::parse)
        .transpose()?
        .unwrap_or(5.0);
    // One pose per time, read once: every joint's place is taken from it.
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
        // Five points give the step at the middle one and the steps on either
        // side of it, which is what a spike is measured against.
        for (step, points) in points.windows(5).enumerate() {
            let steps = points.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<Vec3>>();
            let changes = steps.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<Vec3>>();
            let spike = (changes[1] - (changes[0] + changes[2]) * 0.5).length();
            if spike >= threshold {
                found.push(Jump {
                    joint: path.rsplit('/').next().unwrap_or(path).to_owned(),
                    index,
                    at: step + 2,
                    time: times[step + 2],
                    change: changes[1].length(),
                    spike,
                    before: steps[1].length(),
                    after: steps[2].length(),
                });
            }
        }
    }
    let carried = found.len();
    // A joint that jumps because one above it jumped at the same time is not
    // listed: what is left is the joint each jump starts at.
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

    if arguments.flag("--json") {
        let json = found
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
            .collect::<Vec<_>>();
        println!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }

    println!(
        "{} jumps at or above {threshold:.3} over {} times, sharpest first; {} more were carried by a joint above them",
        found.len(),
        times.len(),
        carried - found.len()
    );
    println!(
        "  {:<20} {:>8}  {:>10}  {:>10}  {:>12}  {:>12}",
        "joint", "time", "spike", "change", "speed before", "speed after"
    );
    for jump in &found {
        println!(
            "  {:<20} {:>8.2}  {:>10.3}  {:>10.3}  {:>12.3}  {:>12.3}",
            jump.joint, jump.time, jump.spike, jump.change, jump.before, jump.after
        );
    }
    Ok(())
}

/// The times to read at: the stretch that plays, one time code apart, unless
/// the command line says otherwise.
fn times(
    arguments: &Arguments,
    animation: &Animation,
) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let number = |name: &str| -> Result<Option<f64>, Box<dyn std::error::Error>> {
        arguments.value(name).map(str::parse).transpose().map_err(Into::into)
    };
    let (start, end) = animation
        .range()
        .ok_or("the clip has no keys to read")?;
    Ok(Times {
        start: Some(number("--from")?.unwrap_or(start)),
        end: Some(number("--to")?.unwrap_or(end)),
        step: Some(number("--step")?.unwrap_or(1.0)),
    }
    .resolve(animation)?)
}
