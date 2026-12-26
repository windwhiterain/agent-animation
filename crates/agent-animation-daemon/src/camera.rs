//! `camera_add` / `camera_info`: author a camera bone into a copy of an asset,
//! and report the bone an asset carries.

use agent_animation::MainAxes;
use agent_usd::{CharacterScene, JointPose, Stage};
use glam::Vec3;
use serde_json::Value;

use crate::args::Args;

const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

pub fn camera_add(args: &Args) -> Result<Value, String> {
    let asset = args.required_string("asset", "camera_add")?;
    let out = args.required_string("out", "camera_add")?;
    agent_usd::copy_asset(&asset, &out).map_err(|error| error.to_string())?;
    if let Some(sidecar) = MainAxes::beside(&asset) {
        std::fs::copy(&sidecar, MainAxes::sidecar(&out)).map_err(|error| error.to_string())?;
    }
    let stage = Stage::open(&out).map_err(|error| error.to_string())?;
    let mut scene = CharacterScene::import(&stage).map_err(|error| error.to_string())?;
    if agent_usd::camera::find(&scene).is_some() {
        return Err(format!("{out} already has a camera bone"));
    }
    let played = scene
        .skeletons
        .iter()
        .position(|skeleton| skeleton.clip.is_some())
        .and_then(|index| scene.clip_maps[index].as_ref())
        .and_then(|map| scene.clips[map.clip].playback_range());
    let (start, end) = match (args.f64("start")?, args.f64("end")?) {
        (Some(start), Some(end)) => (start, end),
        (None, None) => played.ok_or("the asset has no clip to play; give start and end")?,
        _ => return Err("start and end come together".into()),
    };
    let times = if end > start {
        vec![start, end]
    } else {
        vec![start]
    };
    let world = seed_world(&scene, args, start, end)?;
    let eye = world.w_axis.truncate();
    let pose = JointPose::from_matrix(world);
    let rig = agent_usd::camera::create(&stage, &mut scene, "/CameraRig", pose, &times)
        .map_err(|error| error.to_string())?;
    scene.save(&stage).map_err(|error| error.to_string())?;
    Ok(serde_json::json!({
        "out": out,
        "skeleton": rig.skeleton,
        "clip": rig.clip,
        "keyed_at": times,
        "eye": eye.to_array(),
    }))
}

pub fn camera_info(args: &Args) -> Result<Value, String> {
    let asset = args.required_string("asset", "camera_info")?;
    let stage = Stage::open(&asset).map_err(|error| error.to_string())?;
    let scene = CharacterScene::import(&stage).map_err(|error| error.to_string())?;
    let Some(index) = agent_usd::camera::find(&scene) else {
        return Ok(serde_json::json!({ "has_camera": false }));
    };
    let definition = &scene.skeletons[index];
    let clip = scene.clip_maps[index]
        .as_ref()
        .map(|map| &scene.clips[map.clip]);
    Ok(serde_json::json!({
        "has_camera": true,
        "skeleton": definition.path,
        "joint": definition.joints.first(),
        "clip": clip.map(|clip| clip.path.clone()),
        "key_times": clip.map(|clip| clip.sample_times()),
        "plays": clip.and_then(|clip| clip.playback_range()),
    }))
}

fn seed_world(scene: &CharacterScene, args: &Args, start: f64, end: f64) -> Result<glam::Mat4, String> {
    let target = args.point("target")?.map(Vec3::from_array);
    if let Some(eye) = args.point("eye")?.map(Vec3::from_array) {
        let target = target.unwrap_or(Vec3::ZERO);
        return Ok(agent_animation::camera::world_from_look_at(eye, target, Vec3::Z));
    }
    let (center, radius) = motion_bounds(scene, start, end);
    let target = target.unwrap_or(center);
    let yaw = args.f32("yaw")?.unwrap_or(0.65);
    let pitch = args.f32("pitch")?.unwrap_or(0.25);
    let distance = args
        .f32("distance")?
        .unwrap_or_else(|| (radius / (FOV_Y * 0.5).tan() * 1.2).max(2.0));
    let eye = center
        + Vec3::new(
            distance * yaw.sin() * pitch.cos(),
            distance * yaw.cos() * pitch.cos(),
            distance * pitch.sin(),
        );
    Ok(agent_animation::camera::world_from_look_at(eye, target, Vec3::Z))
}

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
