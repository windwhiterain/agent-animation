//! Render a clip to a video file, one frame per clip time.
//!
//! ```text
//! cargo run -p agent-animation-host --example clip_video -- [asset.usdc] [--out clip.mp4]
//!     [--start 101] [--end 129] [--fps 24] [--step 1] [--width 960] [--height 720]
//!     [--yaw 0.65] [--pitch 0.25] [--eye x,y,z --target x,y,z]
//! ```
//!
//! `--eye` and `--target` place a fixed camera for a shot the motion does not
//! frame — a face close-up, say — overriding the yaw/pitch framing and any
//! camera bone.
//!
//! Each frame is the character at one clip time, rendered offscreen and piped to
//! `ffmpeg`. When the asset carries a **camera bone** — a one-joint skeleton
//! whose world transform is a camera, edited like any other bone — the video is
//! shot through it, so the camerawork its keys animate is what plays; without
//! one (or with `--no-camera`) the camera does not move and is framed on the
//! whole motion, so a foot that slides shows. `--fps` is the rate the video plays at and defaults
//! to the asset's own time-code rate; `--step` is the clip time between two
//! frames and defaults to one time code, so the clip plays as fast as the asset
//! says it does. Twice that plays it at double speed.
//!
//! Without `--start` / `--end` the clip's playback range is used, and without
//! `--fps` the stage's own time-code rate.

use std::path::Path;

use agent_animation::Character;
use agent_animation_host::VideoWriter;
use agent_animation_render::SkinRenderer;
use agent_renderer::{Resources, WgpuRenderer};
use glam::{Mat4, Vec3};

struct Options {
    asset: String,
    out: String,
    range: Option<(f64, f64)>,
    fps: Option<f64>,
    step: Option<f64>,
    width: u32,
    height: u32,
    yaw: f32,
    pitch: f32,
    no_camera: bool,
    /// A fixed eye and target: a close-up the motion does not frame, such as a
    /// face. Both together; they replace the camera bone and the yaw/pitch
    /// framing.
    eye: Option<Vec3>,
    target: Option<Vec3>,
}

const USAGE: &str = "usage: clip_video [asset.usdc] [--out clip.mp4] [--start 101] [--end 129] \
    [--fps 24] [--step 1] [--width 960] [--height 720] [--yaw 0.65] [--pitch 0.25] [--no-camera] \
    [--eye x,y,z --target x,y,z]";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = parse(std::env::args().skip(1))?;
    let mut character = Character::open(&options.asset)?;
    let (start, end) = match options.range {
        Some(range) => range,
        None => played_range(&character).ok_or("the asset has no clip to play")?,
    };
    if !(end >= start) {
        return Err(format!("the clip range {start}..{end} is empty").into());
    }
    let rate = stage_rate(&options.asset);
    let fps = options.fps.unwrap_or(rate);
    let step = options.step.unwrap_or(fps / rate);
    if !(step.is_finite() && step > 0.0) {
        return Err(format!("{step} is not a step in clip time").into());
    }
    let frames = ((end - start) / step).round() as usize + 1;
    let times = (0..frames)
        .map(|index| start + index as f64 * step)
        .collect::<Vec<_>>();

    let mut skin = SkinRenderer::new();
    let mut resources = Resources::default();
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    skin.sync(
        character.scene(),
        (options.width, options.height),
        &mut resources,
    )?;

    // A camera bone shoots the video through its animated transform; without
    // one the camera is fixed on the whole motion. Either way the far plane is
    // sized from the motion's bounds so nothing the camera sees is clipped.
    let (center, radius) = motion_bounds(&mut character, &times);
    let use_camera =
        !options.no_camera && options.eye.is_none() && character.camera_bone().is_some();
    let far = (radius * 4.0 + 100.0).max(100.0);
    let fixed = fixed_camera(center, radius, &options);
    let aspect = options.width as f32 / options.height as f32;
    if use_camera {
        println!("shooting through the camera bone");
    }
    let output = Path::new(&options.out);
    if let Some(directory) = output
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
    {
        std::fs::create_dir_all(directory)?;
    }
    let mut video = VideoWriter::spawn(output, options.width, options.height, fps)?;
    for time in &times {
        character.set_time(*time);
        let evaluation = character.evaluate();
        let view_projection = if use_camera {
            character
                .camera_view_projection(FOV_Y, aspect, 0.05, far)
                .unwrap_or(fixed)
        } else {
            fixed
        };
        skin.update_pose(&evaluation, view_projection, &mut resources)?;
        let png = renderer.render_png(skin.graph(), &resources, options.width, options.height)?;
        video.write_frame(&png)?;
    }
    let frames = video.frames();
    video.finish()?;
    println!(
        "wrote {}: {frames} frames of {}x{} at {fps} fps, clip {start}..{end} every {step} time codes",
        options.out, options.width, options.height,
    );
    Ok(())
}

fn parse(
    mut arguments: impl Iterator<Item = String>,
) -> Result<Options, Box<dyn std::error::Error>> {
    let mut options = Options {
        asset: "examples/HumanFemale.walk.usdc".to_owned(),
        out: ".dev/clip.mp4".to_owned(),
        range: None,
        fps: None,
        step: None,
        width: 960,
        height: 720,
        yaw: 0.65,
        pitch: 0.25,
        no_camera: false,
        eye: None,
        target: None,
    };
    let mut start = None;
    let mut end = None;
    while let Some(argument) = arguments.next() {
        let mut value = |name: &str| -> Result<String, Box<dyn std::error::Error>> {
            arguments
                .next()
                .ok_or_else(|| format!("{name} wants a value").into())
        };
        match argument.as_str() {
            "--out" => options.out = value("--out")?,
            "--start" => start = Some(value("--start")?.parse::<f64>()?),
            "--end" => end = Some(value("--end")?.parse::<f64>()?),
            "--fps" => options.fps = Some(value("--fps")?.parse()?),
            "--step" => options.step = Some(value("--step")?.parse()?),
            "--width" => options.width = value("--width")?.parse()?,
            "--height" => options.height = value("--height")?.parse()?,
            "--yaw" => options.yaw = value("--yaw")?.parse()?,
            "--pitch" => options.pitch = value("--pitch")?.parse()?,
            "--eye" => options.eye = Some(point(&value("--eye")?)?),
            "--target" => options.target = Some(point(&value("--target")?)?),
            "--no-camera" => options.no_camera = true,
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}").into());
            }
            other => options.asset = other.to_owned(),
        }
    }
    if start.is_some() != end.is_some() {
        return Err(format!("--start and --end come together\n{USAGE}").into());
    }
    if options.eye.is_some() != options.target.is_some() {
        return Err(format!("--eye and --target come together\n{USAGE}").into());
    }
    options.range = start.zip(end);
    Ok(options)
}

/// A point written `x,y,z`.
fn point(text: &str) -> Result<Vec3, Box<dyn std::error::Error>> {
    let parts = text
        .split(',')
        .map(str::trim)
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()?;
    match parts.as_slice() {
        [x, y, z] => Ok(Vec3::new(*x, *y, *z)),
        _ => Err(format!("{text} is not an x,y,z point").into()),
    }
}

/// The stretch of the selected clip that plays.
fn played_range(character: &Character) -> Option<(f64, f64)> {
    let selected = character.clip()?;
    character
        .clips()
        .iter()
        .find(|clip| clip.path == selected)?
        .playback_range()
}

/// The rate the asset says its time codes run at, and 24 where it says nothing.
fn stage_rate(asset: &str) -> f64 {
    agent_usd::Stage::open(asset)
        .ok()
        .map(|stage| stage.inner().time_codes_per_second())
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .unwrap_or(24.0)
}

/// The vertical field of view the video is shot with, matching the viewport.
const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

/// The centre and half-diagonal of every joint of every sampled frame: what a
/// fixed camera frames, and what sizes the far plane a camera bone draws with.
/// The camera bone's own joints are left out — a camera far down a track would
/// otherwise stretch the bounds to itself.
fn motion_bounds(character: &mut Character, times: &[f64]) -> (Vec3, f32) {
    let camera = character.camera_bone();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for time in times {
        character.set_time(*time);
        for (index, pose) in character.evaluate().skeletons.iter().enumerate() {
            if Some(index) == camera {
                continue;
            }
            for matrix in &pose.world {
                let point = matrix.w_axis.truncate();
                min = min.min(point);
                max = max.max(point);
            }
        }
    }
    if !min.is_finite() {
        return (Vec3::ZERO, 1.0);
    }
    ((min + max) * 0.5, min.distance(max) * 0.5)
}

/// A fixed camera that holds the whole motion, for an asset with no camera
/// bone (or `--no-camera`), or one placed at `--eye` looking at `--target` for
/// a shot the motion does not frame (a face close-up).
fn fixed_camera(center: Vec3, radius: f32, options: &Options) -> Mat4 {
    let (eye, target, distance) = match (options.eye, options.target) {
        (Some(eye), Some(target)) => (eye, target, eye.distance(target)),
        _ => {
            let distance = (radius / (FOV_Y * 0.5).tan() * 1.2).max(2.0);
            let eye = center
                + Vec3::new(
                    distance * options.yaw.sin() * options.pitch.cos(),
                    distance * options.yaw.cos() * options.pitch.cos(),
                    distance * options.pitch.sin(),
                );
            (eye, center, distance)
        }
    };
    let view = Mat4::look_at_rh(eye, target, Vec3::Z);
    let projection = Mat4::perspective_rh(
        FOV_Y,
        options.width as f32 / options.height as f32,
        0.05,
        (distance * 4.0 + 100.0).max(100.0),
    );
    projection * view
}
