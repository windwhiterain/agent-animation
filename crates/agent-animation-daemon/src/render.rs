//! `render_still` / `render_clip`: render through the animation daemon's
//! long-lived GPU renderer.
//!
//! The daemon keeps the last opened character and its GPU skin buffers warm,
//! so a creator can inspect a frame and change the graph without paying a cold
//! start for every look.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_animation::Character;
use agent_animation_render::{
    BoneLines, BoneStyle, CurveLines, SkinRenderer, name_matches,
};
use agent_renderer::{Graph, Resources, WgpuRenderer};
use glam::{Mat4, Vec3};
use serde_json::Value;

use crate::args::Args;
use crate::overlay::{self, CurvesOption};

/// The vertical field of view the shot is rendered with, matching the viewport.
const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

pub struct RenderService {
    renderer: Option<WgpuRenderer>,
    loaded: Option<Loaded>,
}

struct Loaded {
    asset: String,
    width: u32,
    height: u32,
    modified: Option<std::time::SystemTime>,
    length: u64,
    character: Character,
    skin: SkinRenderer,
    bones: BoneLines,
    curves: CurveLines,
    resources: Resources,
    diagnostics: Vec<String>,
}

struct Shot {
    width: u32,
    height: u32,
    yaw: f32,
    pitch: f32,
    no_camera: bool,
    eye: Option<Vec3>,
    target: Option<Vec3>,
    /// Skeleton topology drawn over each frame, when the command asked for it.
    skeleton: Option<BoneStyle>,
    /// Joint trajectory curves drawn over each frame, when asked for.
    curves: Option<CurvesOption>,
}

enum FrameOut<'a> {
    Still(&'a Path),
    Directory(&'a Path),
}

impl RenderService {
    pub fn new() -> Self {
        Self {
            renderer: None,
            loaded: None,
        }
    }

    pub fn render_still(&mut self, args: &Args) -> Result<Value, String> {
        let asset = args.required_string("asset", "render_still")?;
        let out = args.required_string("out", "render_still")?;
        let shot = shot(args, 960, 720)?;
        let time = match args.f64("time")? {
            Some(time) => time,
            None => {
                let character = Character::open(&asset).map_err(|error| error.to_string())?;
                played_range(&character)
                    .map(|(start, end)| (start + end) / 2.0)
                    .unwrap_or(0.0)
            }
        };
        let output = Path::new(&out);
        let result = self.render_frames(&asset, &shot, &[time], FrameOut::Still(output))?;
        let mut value = serde_json::json!({
            "out": out,
            "time": time,
            "width": shot.width,
            "height": shot.height,
            "camera_bone": result.camera_bone,
            "diagnostics": result.diagnostics,
        });
        if let Some(skeleton) = result.skeleton {
            value["skeleton"] = skeleton;
        }
        if let Some(curves) = result.curves {
            value["curves"] = curves;
        }
        Ok(value)
    }

    pub fn render_clip(&mut self, args: &Args) -> Result<Value, String> {
        let asset = args.required_string("asset", "render_clip")?;
        let out = args.required_string("out", "render_clip")?;
        let shot = shot(args, 960, 720)?;
        let character = Character::open(&asset).map_err(|error| error.to_string())?;
        let (default_start, default_end) =
            played_range(&character).ok_or("the asset has no clip to play")?;
        let start = args.f64("start")?.unwrap_or(default_start);
        let end = args.f64("end")?.unwrap_or(default_end);
        if !(end >= start) {
            return Err(format!("the clip range {start}..{end} is empty"));
        }
        let rate = stage_rate(&asset);
        let fps = args.f64("fps")?.unwrap_or(rate);
        let step = args.f64("step")?.unwrap_or(fps / rate);
        if !(step.is_finite() && step > 0.0) {
            return Err(format!("{step} is not a step in clip time"));
        }
        let frames = ((end - start) / step).round() as usize + 1;
        let times = (0..frames)
            .map(|index| start + index as f64 * step)
            .collect::<Vec<_>>();

        let directory = temp_frame_dir();
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let result = self.render_frames(&asset, &shot, &times, FrameOut::Directory(&directory))?;

        let output = Path::new(&out);
        if let Some(parent) = output.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut video = VideoWriter::spawn(output, shot.width, shot.height, fps)
            .map_err(|error| error.to_string())?;
        for path in &result.paths {
            let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
            video
                .write_frame(&bytes)
                .map_err(|error| error.to_string())?;
        }
        let written = video.frames();
        video.finish().map_err(|error| error.to_string())?;
        let _ = std::fs::remove_dir_all(&directory);
        let mut value = serde_json::json!({
            "out": out,
            "frames": written,
            "width": shot.width,
            "height": shot.height,
            "fps": fps,
            "start": start,
            "end": end,
            "step": step,
            "camera_bone": result.camera_bone,
            "diagnostics": result.diagnostics,
        });
        if let Some(skeleton) = result.skeleton {
            value["skeleton"] = skeleton;
        }
        if let Some(curves) = result.curves {
            value["curves"] = curves;
        }
        Ok(value)
    }

    fn render_frames(
        &mut self,
        asset: &str,
        shot: &Shot,
        times: &[f64],
        target: FrameOut<'_>,
    ) -> Result<FrameReport, String> {
        self.load(asset, shot.width, shot.height)?;
        if self.renderer.is_none() {
            self.renderer = Some(
                pollster::block_on(WgpuRenderer::new()).map_err(|error| error.to_string())?,
            );
        }
        let renderer = self.renderer.as_mut().expect("renderer is present");
        let loaded = self.loaded.as_mut().expect("loaded just above");
        let (center, radius) = motion_bounds(&mut loaded.character, times);
        let use_camera =
            !shot.no_camera && shot.eye.is_none() && loaded.character.camera_bone().is_some();
        let far = (radius * 4.0 + 100.0).max(100.0);
        let fixed = fixed_camera(center, radius, shot);
        let aspect = shot.width as f32 / shot.height as f32;
        if let Some(option) = &shot.curves {
            prepare_curves(loaded, shot, option, radius)?;
        }
        let skeleton_report = shot.skeleton.as_ref().map(overlay::describe_skeleton);
        let curves_report = shot.curves.as_ref().map(overlay::describe_curves);
        let mut paths = Vec::with_capacity(times.len());
        for (index, &time) in times.iter().enumerate() {
            loaded.character.set_time(time);
            let evaluation = loaded.character.evaluate();
            let view_projection = if use_camera {
                loaded
                    .character
                    .camera_view_projection(FOV_Y, aspect, 0.05, far)
                    .unwrap_or(fixed)
            } else {
                fixed
            };
            loaded
                .skin
                .update_pose(&evaluation, view_projection, &mut loaded.resources)
                .map_err(|error| error.to_string())?;
            let mut passes = loaded.skin.graph().passes.clone();
            if let Some(style) = &shot.skeleton {
                let Loaded {
                    character,
                    bones,
                    resources,
                    ..
                } = &mut *loaded;
                bones.update(character.skeletons(), &evaluation.skeletons, style)?;
                let frame = bones.layer_frame_for(shot.width, shot.height, view_projection);
                bones.apply(&frame, resources);
                passes.extend(frame.color_passes);
            }
            if shot.curves.is_some() {
                let Loaded {
                    curves,
                    resources,
                    ..
                } = &mut *loaded;
                let frame = curves.layer_frame_for(shot.width, shot.height, view_projection);
                curves.apply(&frame, resources);
                passes.extend(frame.color_passes);
            }
            let graph = Graph { passes };
            let png = renderer
                .render_png(&graph, &loaded.resources, shot.width, shot.height)
                .map_err(|error| error.to_string())?;
            let path: PathBuf = match &target {
                FrameOut::Still(path) => path.to_path_buf(),
                FrameOut::Directory(directory) => directory.join(format!("frame-{index:05}.png")),
            };
            if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            std::fs::write(&path, &png).map_err(|error| error.to_string())?;
            paths.push(path);
        }
        Ok(FrameReport {
            paths,
            camera_bone: use_camera,
            diagnostics: loaded.diagnostics.clone(),
            skeleton: skeleton_report,
            curves: curves_report,
        })
    }

    fn load(&mut self, asset: &str, width: u32, height: u32) -> Result<(), String> {
        let metadata = std::fs::metadata(asset).ok();
        let modified = metadata.as_ref().and_then(|meta| meta.modified().ok());
        let length = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
        let same = self.loaded.as_ref().is_some_and(|loaded| {
            loaded.asset == asset
                && loaded.width == width
                && loaded.height == height
                && loaded.modified == modified
                && loaded.length == length
        });
        if same {
            return Ok(());
        }
        let character = Character::open(asset).map_err(|error| error.to_string())?;
        let mut skin = SkinRenderer::new();
        let mut resources = Resources::default();
        let report = skin
            .sync(character.scene(), (width, height), &mut resources)
            .map_err(|error| error.to_string())?;
        let diagnostics = report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>();
        self.loaded = Some(Loaded {
            asset: asset.to_owned(),
            width,
            height,
            modified,
            length,
            character,
            skin,
            bones: BoneLines::new(3),
            curves: CurveLines::new(4),
            resources,
            diagnostics,
        });
        Ok(())
    }
}

struct FrameReport {
    paths: Vec<PathBuf>,
    camera_bone: bool,
    diagnostics: Vec<String>,
    skeleton: Option<serde_json::Value>,
    curves: Option<serde_json::Value>,
}

/// Put the requested joints' curves on the character's curve sampler and into
/// the curve layer.
fn prepare_curves(
    loaded: &mut Loaded,
    shot: &Shot,
    option: &CurvesOption,
    radius: f32,
) -> Result<(), String> {
    let Loaded {
        character, curves, ..
    } = loaded;
    let definitions = character.skeletons();
    let index = match &option.skeleton {
        Some(name) => definitions
            .iter()
            .position(|definition| name_matches(name, &definition.path))
            .ok_or_else(|| {
                format!(
                    "the asset has no skeleton {name}; it has {}",
                    definitions
                        .iter()
                        .map(|definition| definition.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?,
        None => definitions
            .iter()
            .position(|definition| Some(definition.path.as_str()) == character.skeleton())
            .unwrap_or(0),
    };
    let definition = definitions
        .get(index)
        .ok_or("the asset has no skeleton to draw curves for")?;
    let mut joints = Vec::new();
    if option.joints.is_empty() {
        joints.extend(0..definition.joints.len());
    } else {
        let mut matched = vec![false; option.joints.len()];
        for (request, name) in option.joints.iter().enumerate() {
            for (joint, joint_name) in definition.joints.iter().enumerate() {
                if name_matches(name, joint_name) {
                    matched[request] = true;
                    if !joints.contains(&joint) {
                        joints.push(joint);
                    }
                }
            }
        }
        for (request, name) in option.joints.iter().enumerate() {
            if !matched[request] {
                return Err(format!("the selected skeleton has no joint {name}"));
            }
        }
    }
    // Size the stick arrow and dial in pixels the way the viewport does, so
    // the rotation and twist curves read whatever the asset's units or framing.
    let distance = match (shot.eye, shot.target) {
        (Some(eye), Some(target)) => eye.distance(target),
        _ => (radius / (FOV_Y * 0.5).tan() * 1.2).max(2.0),
    };
    let pixel = 2.0 * distance * (FOV_Y * 0.5).tan() / shot.height.max(1) as f32;
    let path = definition.path.clone();
    character.select_skeleton(Some(path));
    character.set_gizmo_lengths(62.0 * pixel, 30.0 * pixel);
    character.set_open_joints(joints);
    curves.update(character.curves(), &option.style);
    Ok(())
}

fn shot(args: &Args, default_width: u32, default_height: u32) -> Result<Shot, String> {
    let eye = args.point("eye")?.map(Vec3::from_array);
    let target = args.point("target")?.map(Vec3::from_array);
    if eye.is_some() != target.is_some() {
        return Err("eye and target come together".into());
    }
    Ok(Shot {
        width: args.usize("width")?.map(|value| value as u32).unwrap_or(default_width),
        height: args.usize("height")?.map(|value| value as u32).unwrap_or(default_height),
        yaw: args.f32("yaw")?.unwrap_or(0.65),
        pitch: args.f32("pitch")?.unwrap_or(0.25),
        no_camera: args.flag("no_camera"),
        eye,
        target,
        skeleton: overlay::parse_skeleton(args)?,
        curves: overlay::parse_curves(args)?,
    })
}

fn played_range(character: &Character) -> Option<(f64, f64)> {
    let selected = character.clip().and_then(|selected| {
        character
            .clips()
            .iter()
            .find(|clip| clip.path == selected)
            .and_then(|clip| clip.playback_range())
    });
    selected.or_else(|| {
        character
            .clips()
            .iter()
            .find_map(|clip| clip.playback_range())
    })
}

fn stage_rate(asset: &str) -> f64 {
    agent_usd::Stage::open(asset)
        .ok()
        .map(|stage| stage.inner().time_codes_per_second())
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .unwrap_or(24.0)
}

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

fn fixed_camera(center: Vec3, radius: f32, shot: &Shot) -> Mat4 {
    let (eye, target, distance) = match (shot.eye, shot.target) {
        (Some(eye), Some(target)) => (eye, target, eye.distance(target)),
        _ => {
            let distance = (radius / (FOV_Y * 0.5).tan() * 1.2).max(2.0);
            let eye = center
                + Vec3::new(
                    distance * shot.yaw.sin() * shot.pitch.cos(),
                    distance * shot.yaw.cos() * shot.pitch.cos(),
                    distance * shot.pitch.sin(),
                );
            (eye, center, distance)
        }
    };
    let view = Mat4::look_at_rh(eye, target, Vec3::Z);
    let projection = Mat4::perspective_rh(
        FOV_Y,
        shot.width as f32 / shot.height as f32,
        0.05,
        (distance * 4.0 + 100.0).max(100.0),
    );
    projection * view
}

fn temp_frame_dir() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "agent-animation-frames-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// An `ffmpeg` process fed one PNG per frame, writing one H.264 mp4.
struct VideoWriter {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Option<ChildStderr>,
    frames: u64,
    finished: bool,
}

impl VideoWriter {
    fn spawn(output: &Path, width: u32, height: u32, fps: f64) -> std::io::Result<Self> {
        if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("a {width}×{height} frame is not encodable; both extents must be even"),
            ));
        }
        if !fps.is_finite() || fps <= 0.0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{fps} is not a frame rate"),
            ));
        }
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args([
                "-f",
                "image2pipe",
                "-framerate",
                &fps.to_string(),
                "-c:v",
                "png",
                "-i",
                "pipe:0",
            ])
            .args([
                "-an",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-crf",
                "18",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "ffmpeg was not found on PATH; install it to write video",
                ),
                _ => error,
            })?;
        let stdin = child.stdin.take();
        let stderr = child.stderr.take();
        Ok(Self {
            child,
            stdin,
            stderr,
            frames: 0,
            finished: false,
        })
    }

    fn write_frame(&mut self, png: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("the video stream is already closed"))?;
        stdin.write_all(png)?;
        self.frames += 1;
        Ok(())
    }

    fn frames(&self) -> u64 {
        self.frames
    }

    fn finish(mut self) -> std::io::Result<()> {
        self.finished = true;
        self.stdin = None;
        let mut said = String::new();
        if let Some(mut stderr) = self.stderr.take() {
            stderr.read_to_string(&mut said)?;
        }
        let status = self.child.wait()?;
        if !status.success() {
            return Err(std::io::Error::other(format!(
                "ffmpeg failed: {}",
                said.trim()
            )));
        }
        Ok(())
    }
}

impl Drop for VideoWriter {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
