//! `render_still` / `render_clip`: render through the animation daemon's
//! long-lived GPU renderer.
//!
//! The daemon keeps the last opened character and its GPU skin buffers warm,
//! so a creator can inspect a frame and change the graph without paying a cold
//! start for every look.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_animation::{Character, Evaluation};
use agent_animation_graph::{Cache, Graph as Composed, Stack, Window};
use agent_animation_render::{
    BoneLines, BoneStyle, CurveLines, SkinRenderer, name_matches,
};
use agent_renderer::{Graph, Resources, WgpuRenderer};
use agent_usd::{CharacterScene, SkeletonDef};
use glam::{Mat4, Vec3};
use serde_json::Value;

use crate::args::Args;
use crate::asset::load_graph;
use crate::overlay::{self, CurvesOption};

/// The vertical field of view the shot is rendered with, matching the viewport.
const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

pub struct RenderService {
    renderer: Option<WgpuRenderer>,
    loaded: Option<Loaded>,
}

/// What a render plays: an asset's own clip, or a graph's composed animation.
///
/// A graph never goes through USD: `import` reads the assets' USD, and the
/// animation the graph composes is what the renderer is handed, frame by
/// frame.
enum Playing {
    /// An asset opened from its USD; its clip is the clip.
    Asset(Character),
    /// A composed graph: its animation is the clip, and its scene is what the
    /// renderer builds its meshes, skin and blend shapes from.
    Graph { stack: Stack },
}

impl Playing {
    fn scene(&self) -> &CharacterScene {
        match self {
            Self::Asset(character) => character.scene(),
            Self::Graph { stack, .. } => stack.scene(),
        }
    }
}

/// What a render command was asked to render.
enum Target {
    Asset(String),
    Graph {
        graph: Composed,
        node: Option<String>,
        /// The graph document's identity, for the warm cache.
        key: String,
        /// The times asked for when the command answers a few on their own
        /// (`render_still`), so only what they need is composed.
        demand: Option<Vec<f64>>,
    },
}

impl Target {
    fn parse(args: &Args, command: &str, demand: Option<Vec<f64>>) -> Result<Self, String> {
        match (args.string("asset"), args.get("graph")) {
            (Some(asset), None) => Ok(Self::Asset(asset)),
            (None, Some(value)) => {
                let graph = load_graph(value)?;
                let node = args.string("node");
                let mut hasher = DefaultHasher::new();
                value.to_string().hash(&mut hasher);
                node.hash(&mut hasher);
                if let Some(times) = &demand {
                    for time in times {
                        time.to_bits().hash(&mut hasher);
                    }
                }
                Ok(Self::Graph {
                    graph,
                    node,
                    key: format!("graph:{:x}", hasher.finish()),
                    demand,
                })
            }
            (Some(_), Some(_)) => Err(format!("{command} takes asset or graph, not both")),
            (None, None) => Err(format!("{command} wants asset or graph")),
        }
    }

    fn key(&self) -> &str {
        match self {
            Self::Asset(asset) => asset,
            Self::Graph { key, .. } => key,
        }
    }
}

struct Loaded {
    /// The asset path, or the graph's identity, for the warm cache.
    key: String,
    width: u32,
    height: u32,
    modified: Option<std::time::SystemTime>,
    length: u64,
    playing: Playing,
    /// The stage's time codes per second: 24 when nothing names one.
    rate: f64,
    skin: SkinRenderer,
    bones: BoneLines,
    curves: CurveLines,
    resources: Resources,
    diagnostics: Vec<String>,
    /// What the node cache answered and what this composition had to solve.
    cache_hits: usize,
    cache_misses: usize,
}

impl Loaded {
    fn playing_key(&self) -> &str {
        &self.key
    }

    /// The frame at `time`: an asset's clip at that time, or the graph's
    /// animation evaluated there.
    fn evaluate(&mut self, time: f64) -> Evaluation {
        match &mut self.playing {
            Playing::Asset(character) => {
                character.set_time(time);
                character.evaluate()
            }
            Playing::Graph { stack, .. } => stack.animation().evaluation(stack.rig(), time),
        }
    }

    fn skeletons(&self) -> &[SkeletonDef] {
        match &self.playing {
            Playing::Asset(character) => character.skeletons(),
            Playing::Graph { stack, .. } => std::slice::from_ref(stack.rig().skeleton()),
        }
    }

    /// The camera bone as `(skeleton, joint)`, when this plays one.
    fn camera_joint(&self) -> Option<(usize, usize)> {
        match &self.playing {
            Playing::Asset(character) => character.camera_bone().map(|skeleton| (skeleton, 0)),
            Playing::Graph { stack, .. } => graph_camera(stack).map(|joint| (stack.skeleton(), joint)),
        }
    }

    /// The view-projection the camera bone gives at `time`.
    fn camera_view_projection(
        &mut self,
        time: f64,
        fov_y: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Option<Mat4> {
        match &mut self.playing {
            Playing::Asset(character) => {
                character.set_time(time);
                character.camera_view_projection(fov_y, aspect, near, far)
            }
            Playing::Graph { stack, .. } => {
                let joint = graph_camera(stack)?;
                let world = stack
                    .animation()
                    .pose(stack.rig(), time)
                    .world
                    .get(joint)
                    .copied()?;
                Some(agent_animation::camera::view_projection(
                    world, fov_y, aspect, near, far,
                ))
            }
        }
    }

    /// The stretch that plays: the clip's range, or the graph's.
    fn range(&self) -> Option<(f64, f64)> {
        match &self.playing {
            Playing::Asset(character) => played_range(character),
            Playing::Graph { stack, .. } => {
                stack.animation().range().or_else(|| match (stack.times().first(), stack.times().last()) {
                    (Some(first), Some(last)) => Some((*first, *last)),
                    _ => None,
                })
            }
        }
    }
}

/// The joint a graph's camera bone is, when the graph carries one: a part of
/// the rig with one joint named the camera joint (`camera_add`'s convention).
fn graph_camera(stack: &Stack) -> Option<usize> {
    let definition = stack.rig().skeleton();
    let is_camera = |joint: usize| {
        definition
            .joints
            .get(joint)
            .and_then(|name| name.rsplit('/').next())
            == Some(agent_usd::camera::CAMERA_JOINT)
    };
    stack
        .flow()
        .parts()
        .iter()
        .find_map(|part| (part.joint_count == 1 && is_camera(part.joint_offset)).then_some(part.joint_offset))
        .or_else(|| (definition.joints.len() == 1 && is_camera(0)).then_some(0))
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

    pub fn render_still(&mut self, args: &Args, cache: &mut Cache) -> Result<Value, String> {
        let out = args.required_string("out", "render_still")?;
        let shot = shot(args, 960, 720)?;
        let asked = args.f64("time")?;
        // A graph asked for one time answers only what that time needs
        // (`compose_at` pulls the chain an `ik_general` warm start depends on);
        // without a time the whole clock is composed to find the clip's middle.
        let target = Target::parse(args, "render_still", asked.map(|time| vec![time]))?;
        self.load(&target, shot.width, shot.height, cache, args.cache_enabled())?;
        let (hits, misses) = self.cache_counters();
        let time = match asked {
            Some(time) => time,
            None => self
                .loaded
                .as_ref()
                .and_then(|loaded| loaded.range())
                .map(|(start, end)| (start + end) / 2.0)
                .unwrap_or(0.0),
        };
        let output = Path::new(&out);
        let result = self.render_frames(&shot, &[time], FrameOut::Still(output))?;
        let mut value = serde_json::json!({
            "out": out,
            "time": time,
            "width": shot.width,
            "height": shot.height,
            "camera_bone": result.camera_bone,
            "diagnostics": result.diagnostics,
            "cache": {"hits": hits, "misses": misses},
        });
        if let Some(skeleton) = result.skeleton {
            value["skeleton"] = skeleton;
        }
        if let Some(curves) = result.curves {
            value["curves"] = curves;
        }
        Ok(value)
    }

    pub fn render_clip(&mut self, args: &Args, cache: &mut Cache) -> Result<Value, String> {
        let out = args.required_string("out", "render_clip")?;
        let shot = shot(args, 960, 720)?;
        let target = Target::parse(args, "render_clip", None)?;
        self.load(&target, shot.width, shot.height, cache, args.cache_enabled())?;
        let (hits, misses) = self.cache_counters();
        let loaded = self.loaded.as_ref().ok_or("the renderer loaded nothing")?;
        let (default_start, default_end) = loaded.range().ok_or("the clip has no stretch to play")?;
        let rate = loaded.rate;
        let start = args.f64("start")?.unwrap_or(default_start);
        let end = args.f64("end")?.unwrap_or(default_end);
        if !(end >= start) {
            return Err(format!("the clip range {start}..{end} is empty"));
        }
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
        let result = self.render_frames(&shot, &times, FrameOut::Directory(&directory))?;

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
            "cache": {"hits": hits, "misses": misses},
        });
        if let Some(skeleton) = result.skeleton {
            value["skeleton"] = skeleton;
        }
        if let Some(curves) = result.curves {
            value["curves"] = curves;
        }
        Ok(value)
    }

    /// What the node cache answered and what it had to solve for the render
    /// most recently loaded.
    fn cache_counters(&self) -> (usize, usize) {
        self.loaded
            .as_ref()
            .map_or((0, 0), |loaded| (loaded.cache_hits, loaded.cache_misses))
    }

    fn render_frames(
        &mut self,
        shot: &Shot,
        times: &[f64],
        target: FrameOut<'_>,
    ) -> Result<FrameReport, String> {
        if self.renderer.is_none() {
            self.renderer = Some(
                pollster::block_on(WgpuRenderer::new()).map_err(|error| error.to_string())?,
            );
        }
        let renderer = self.renderer.as_mut().expect("renderer is present");
        let loaded = self.loaded.as_mut().expect("the renderer loaded nothing");
        let (center, radius) = motion_bounds(loaded, times);
        let use_camera = !shot.no_camera && shot.eye.is_none() && loaded.camera_joint().is_some();
        let far = (radius * 4.0 + 100.0).max(100.0);
        let fixed = fixed_camera(center, radius, shot);
        let aspect = shot.width as f32 / shot.height as f32;
        if let Some(option) = &shot.curves {
            prepare_curves(loaded, shot, option, radius)?;
        }
        let skeleton_defs = loaded.skeletons().to_vec();
        let skeleton_report = shot.skeleton.as_ref().map(overlay::describe_skeleton);
        let curves_report = shot.curves.as_ref().map(overlay::describe_curves);
        let mut paths = Vec::with_capacity(times.len());
        for (index, &time) in times.iter().enumerate() {
            let evaluation = loaded.evaluate(time);
            let view_projection = if use_camera {
                loaded
                    .camera_view_projection(time, FOV_Y, aspect, 0.05, far)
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
                    bones, resources, ..
                } = &mut *loaded;
                bones.update(&skeleton_defs, &evaluation.skeletons, style)?;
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

    /// Open what the command renders: an asset from its USD, or a graph
    /// composed into its animation (no USD is written for it).
    fn load(
        &mut self,
        target: &Target,
        width: u32,
        height: u32,
        cache: &mut Cache,
        cached: bool,
    ) -> Result<(), String> {
        let (modified, length) = match target {
            Target::Asset(asset) => {
                let metadata = std::fs::metadata(asset).ok();
                (
                    metadata.as_ref().and_then(|meta| meta.modified().ok()),
                    metadata.as_ref().map(|meta| meta.len()).unwrap_or(0),
                )
            }
            Target::Graph { .. } => (None, 0),
        };
        let same = self.loaded.as_ref().is_some_and(|loaded| {
            loaded.playing_key() == target.key()
                && loaded.width == width
                && loaded.height == height
                && loaded.modified == modified
                && loaded.length == length
        });
        if same {
            return Ok(());
        }
        let (playing, cache_hits, cache_misses) = match target {
            Target::Asset(asset) => (
                Playing::Asset(Character::open(asset).map_err(|error| error.to_string())?),
                0,
                0,
            ),
            Target::Graph {
                graph,
                node,
                demand,
                ..
            } => {
                // A still asked for one time composes only what that time
                // needs — the keys around it, and the warm chain up to them —
                // whenever the graph's clock can plan that (its times carry a
                // step). A clip composes the whole clock once and is sampled
                // through its curves.
                let planned =
                    demand.is_some() && graph.clock_times(&Window::all()).is_ok();
                let composed = match (demand.as_ref(), planned, cached) {
                    (Some(times), true, true) => {
                        graph.compose_at_cached(&Window::all(), node.as_deref(), times, cache)
                    }
                    (Some(times), true, false) => {
                        graph.compose_at(&Window::all(), node.as_deref(), times)
                    }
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
                let (hits, misses) = (stack.cache_hits(), stack.cache_misses());
                (Playing::Graph { stack }, hits, misses)
            }
        };
        let mut skin = SkinRenderer::new();
        let mut resources = Resources::default();
        let report = skin
            .sync(playing.scene(), (width, height), &mut resources)
            .map_err(|error| error.to_string())?;
        let diagnostics = report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>();
        let rate = match &playing {
            Playing::Asset(_) => match target {
                Target::Asset(asset) => stage_rate(asset),
                Target::Graph { .. } => 24.0,
            },
            Playing::Graph { stack, .. } => stack
                .flow()
                .parts()
                .first()
                .and_then(|part| {
                    agent_usd::Stage::open(&part.asset)
                        .ok()
                        .map(|stage| stage.inner().time_codes_per_second())
                })
                .filter(|rate| rate.is_finite() && *rate > 0.0)
                .unwrap_or(24.0),
        };
        self.loaded = Some(Loaded {
            key: target.key().to_owned(),
            width,
            height,
            modified,
            length,
            playing,
            rate,
            skin,
            bones: BoneLines::new(3),
            curves: CurveLines::new(4),
            resources,
            diagnostics,
            cache_hits,
            cache_misses,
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
        playing, curves, ..
    } = loaded;
    let character = match playing {
        Playing::Asset(character) => character,
        Playing::Graph { .. } => {
            return Err(
                "the curves overlay is drawn from an asset's clip; render an asset, or ask for \
                 skeletons only"
                    .to_owned(),
            );
        }
    };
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

fn motion_bounds(loaded: &mut Loaded, times: &[f64]) -> (Vec3, f32) {
    let camera = loaded.camera_joint();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for &time in times {
        let evaluation = loaded.evaluate(time);
        for (index, pose) in evaluation.skeletons.iter().enumerate() {
            for (joint, matrix) in pose.world.iter().enumerate() {
                if camera == Some((index, joint)) {
                    continue;
                }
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
