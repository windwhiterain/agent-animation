//! `camera`: author a camera bone into an asset, and report the one it has.
//!
//! A camera bone is a one-joint skeleton whose world transform is a camera, so
//! it is edited and animated by exactly the tools that edit a character's bones:
//! `describe --skeleton <camera>` reads its rig, `run --graph <file> --skeleton
//! <camera>` drives it with `move`/`turn`/`aim` nodes and bakes the camerawork,
//! and `clip_video` shoots the video through it. `camera add` seeds the bone
//! with a still shot — framed on the motion the way `clip_video`'s fixed camera
//! frames it, or placed explicitly with `--eye`/`--target` — which the graph
//! then animates.

use agent_animation::MainAxes;
use agent_usd::{CharacterScene, JointPose, Stage};
use glam::Vec3;

use crate::arguments::Arguments;

const USAGE: &str = "usage:
  agent-animation-tool camera add <asset> --out <copy> [--eye x,y,z --target x,y,z]
      [--yaw R] [--pitch R] [--distance D] [--start T] [--end T]
  agent-animation-tool camera info <asset>";

/// The vertical field of view the seed framing assumes, matching the viewport.
const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

pub fn camera(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    match arguments.first() {
        Some("add") => add(arguments),
        Some("info") => info(arguments),
        Some(other) => Err(format!("unknown camera command {other}\n{USAGE}").into()),
        None => {
            say!("{USAGE}");
            Ok(())
        }
    }
}

fn add(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let asset = arguments.get(1).ok_or("camera add wants an asset")?;
    let out = arguments
        .value("--out")
        .ok_or("camera add wants --out <copy>; the source asset is never written")?;

    // Everything happens in a copy, the way `run --out` does.
    std::fs::copy(asset, out)?;
    if let Some(sidecar) = MainAxes::beside(asset) {
        std::fs::copy(&sidecar, MainAxes::sidecar(out))?;
    }
    let stage = Stage::open(out)?;
    let mut scene = CharacterScene::import(&stage)?;
    if agent_usd::camera::find(&scene).is_some() {
        return Err(format!("{out} already has a camera bone").into());
    }

    // The stretch the bone is keyed across: the clip's own playback range, or
    // the stretch named on the command line.
    let played = scene
        .skeletons
        .iter()
        .position(|skeleton| skeleton.clip.is_some())
        .and_then(|index| scene.clip_maps[index].as_ref())
        .and_then(|map| scene.clips[map.clip].playback_range());
    let (start, end) = match (arguments.value("--start"), arguments.value("--end")) {
        (Some(start), Some(end)) => (start.parse::<f64>()?, end.parse::<f64>()?),
        (None, None) => played.ok_or("the asset has no clip to play; give --start and --end")?,
        _ => return Err("--start and --end come together".into()),
    };
    let times = if end > start { vec![start, end] } else { vec![start] };

    let world = seed_world(&scene, arguments, start, end)?;
    let eye = world.w_axis.truncate();
    let pose = JointPose::from_matrix(world);
    let rig = agent_usd::camera::create(&stage, &mut scene, "/CameraRig", pose, &times)?;
    scene.save(&stage)?;

    say!("added camera bone {} (clip {}) to {out}", rig.skeleton, rig.clip);
    say!(
        "  keyed at {times:?}; eye ({:.2}, {:.2}, {:.2})",
        eye.x, eye.y, eye.z
    );
    say!("  animate it: run --graph <file> --skeleton {} --out <copy>", rig.skeleton);
    Ok(())
}

fn info(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let asset = arguments.get(1).ok_or("camera info wants an asset")?;
    let stage = Stage::open(asset)?;
    let scene = CharacterScene::import(&stage)?;
    let Some(index) = agent_usd::camera::find(&scene) else {
        say!("no camera bone");
        return Ok(());
    };
    let definition = &scene.skeletons[index];
    let clip = scene.clip_maps[index]
        .as_ref()
        .map(|map| &scene.clips[map.clip]);
    say!("camera bone: {}", definition.path);
    say!("  joint: {}", definition.joints.join(", "));
    match clip {
        Some(clip) => {
            say!("  clip: {}", clip.path);
            say!("  key times: {:?}", clip.sample_times());
            say!("  plays: {:?}", clip.playback_range());
        }
        None => say!("  clip: none"),
    }
    Ok(())
}

/// The world transform the camera bone is seeded with: an explicit `--eye` /
/// `--target`, or a framing of the motion the way `clip_video`'s fixed camera
/// frames it — `--yaw` / `--pitch` / `--distance` around the motion's centre.
fn seed_world(
    scene: &CharacterScene,
    arguments: &Arguments,
    start: f64,
    end: f64,
) -> Result<glam::Mat4, Box<dyn std::error::Error>> {
    let target = arguments.value("--target").map(parse_vec3).transpose()?;
    if let Some(eye) = arguments.value("--eye").map(parse_vec3).transpose()? {
        let target = target.unwrap_or(Vec3::ZERO);
        return Ok(agent_animation::camera::world_from_look_at(eye, target, Vec3::Z));
    }

    let (center, radius) = motion_bounds(scene, start, end);
    let target = target.unwrap_or(center);
    let yaw = arguments.value("--yaw").map(str::parse).transpose()?.unwrap_or(0.65f32);
    let pitch = arguments.value("--pitch").map(str::parse).transpose()?.unwrap_or(0.25f32);
    let distance = arguments
        .value("--distance")
        .map(str::parse)
        .transpose()?
        .unwrap_or_else(|| (radius / (FOV_Y * 0.5).tan() * 1.2).max(2.0));
    let eye = center
        + Vec3::new(
            distance * yaw.sin() * pitch.cos(),
            distance * yaw.cos() * pitch.cos(),
            distance * pitch.sin(),
        );
    Ok(agent_animation::camera::world_from_look_at(eye, target, Vec3::Z))
}

/// The centre and half-diagonal of the character's motion over a stretch: what
/// the seed framing holds. The camera bone is excluded — there is none yet.
fn motion_bounds(scene: &CharacterScene, start: f64, end: f64) -> (Vec3, f32) {
    let Some(skeleton) = scene
        .skeletons
        .iter()
        .position(|definition| definition.clip.is_some())
        .or((!scene.skeletons.is_empty()).then_some(0))
    else {
        return (Vec3::ZERO, 1.0);
    };
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let steps = 8;
    for step in 0..=steps {
        let time = start + (end - start) * step as f64 / steps as f64;
        for matrix in &scene.evaluate(skeleton, time).world {
            let point = matrix.w_axis.truncate();
            min = min.min(point);
            max = max.max(point);
        }
    }
    if !min.is_finite() {
        return (Vec3::ZERO, 1.0);
    }
    ((min + max) * 0.5, min.distance(max) * 0.5)
}

fn parse_vec3(text: &str) -> Result<Vec3, Box<dyn std::error::Error>> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 3 {
        return Err(format!("{text:?} is not x,y,z").into());
    }
    Ok(Vec3::new(
        parts[0].trim().parse()?,
        parts[1].trim().parse()?,
        parts[2].trim().parse()?,
    ))
}
