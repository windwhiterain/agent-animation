//! Per-stage timings for one skinned frame.
//!
//! ```text
//! cargo run -p agent-animation-host --example profile
//! ```
//!
//! Opens the example character and drives the host's frame path for ten frames
//! against a real `WgpuRenderer` and an offscreen target:
//!
//! ```text
//! sync (first frame only) → evaluate → update_pose → editor.layer_frame
//!   → mount.apply → render_surface
//! ```
//!
//! The point is the split between the first frame and the ones after it: a
//! steady frame writes one uniform per skeleton and must not rebuild a single
//! GPU buffer (`last_buffer_sync().recreated == 0`) or a single bind group
//! (`bind groups` stops growing after the first frame).
//!
//! Meshes are drawn in their authored `primvars:displayColor`, one material
//! uniform per mesh, which is what makes the per-mesh material binding worth
//! its keep: 89 meshes, dozens of colours, one upload each.

use std::collections::BTreeMap;
use std::error::Error;
use std::time::{Duration, Instant};

use agent_animation::{Character, SCHEMA_ID};
use agent_animation_host::{AnimationApp, ViewportApp};
use agent_animation_render::SkinRenderer;
use agent_editor::{Color, Editor, Schema, View};
use agent_editor_host::LayerMount;
use agent_renderer::{Graph, Resources, SurfaceTarget, WgpuRenderer};
use glam::{Mat4, Vec3};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 720;
const FRAMES: usize = 10;
const FPS: f64 = 24.0;

#[derive(Clone, Copy)]
struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.25,
            distance: 6.0,
            target: Vec3::new(0.0, 0.0, 1.0),
        }
    }
}

impl Camera {
    fn eye(self) -> Vec3 {
        self.target
            + Vec3::new(
                self.distance * self.yaw.sin() * self.pitch.cos(),
                self.distance * self.yaw.cos() * self.pitch.cos(),
                self.distance * self.pitch.sin(),
            )
    }

    fn view_projection(self, width: u32, height: u32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Z);
        let projection = Mat4::perspective_rh(
            std::f32::consts::FRAC_PI_4,
            width.max(1) as f32 / height.max(1) as f32,
            0.05,
            (self.distance * 4.0 + 100.0).max(100.0),
        );
        projection * view
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_string());

    let started = Instant::now();
    let mut character = Character::open(&path)?;
    let imported = started.elapsed();

    let schemas = BTreeMap::from([(SCHEMA_ID, Schema::new([Color::ORANGE, Color::PURPLE]))]);
    let mut editor = Editor::new(schemas).with_namespace(1);
    character.refresh_editor(&mut editor)?;
    let mut mount = LayerMount::new(editor.program());

    let evaluation = character.evaluate();
    let mut camera = Camera::default();
    frame_skeleton(&mut camera, &evaluation);

    let mut skin = SkinRenderer::new();
    let mut resources = Resources::default();
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    let texture = renderer.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("profile target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view_target = texture.create_view(&wgpu::TextureViewDescriptor::default());

    println!(
        "import: {:.1} ms ({} meshes, {} skeletons, {} clips)",
        millis(imported),
        character.scene().meshes.len(),
        character.scene().skeletons.len(),
        character.scene().clips.len(),
    );

    let mut steady = Timings::default();
    let mut first: Option<Timings> = None;
    let mut synced = false;
    for frame in 0..FRAMES {
        let time = frame as f64 / FPS;
        character.set_time(time);

        let start = Instant::now();
        let evaluation = character.evaluate();
        let evaluate = start.elapsed();

        let start = Instant::now();
        if !synced {
            let report = skin.sync(character.scene(), (WIDTH, HEIGHT), &mut resources)?;
            println!(
                "sync: {} meshes uploaded, {} skipped, {} skeletons, {} diagnostics",
                report.meshes_uploaded,
                report.meshes_skipped,
                report.skeletons,
                report.diagnostics.len()
            );
            synced = true;
        }
        let sync = start.elapsed();

        let view_projection = camera.view_projection(WIDTH, HEIGHT);
        let start = Instant::now();
        skin.update_pose(&evaluation, view_projection, &mut resources)?;
        let update_pose = start.elapsed();

        let view = View {
            width: WIDTH,
            height: HEIGHT,
            view_projection: view_projection.to_cols_array(),
        };
        let start = Instant::now();
        let layer = editor.layer_frame(view);
        let layer_frame = start.elapsed();

        let start = Instant::now();
        mount.apply(&layer, &mut resources);
        let apply = start.elapsed();

        let mut passes = skin.graph().passes.clone();
        passes.extend(layer.color_passes.iter().cloned());
        if layer.pick.is_some() {
            passes.extend(layer.id_passes.iter().cloned());
        }
        let graph = Graph { passes };

        let target = SurfaceTarget {
            view: &view_target,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width: WIDTH,
            height: HEIGHT,
        };
        let start = Instant::now();
        renderer.render_surface(&graph, &resources, &target)?;
        let render = start.elapsed();

        let buffer_sync = renderer.last_buffer_sync();
        let timings = Timings {
            evaluate,
            update_pose,
            layer_frame,
            apply,
            render,
        };
        match first {
            None => first = Some(timings),
            Some(_) => steady.add(timings),
        }
        println!(
            "frame {frame:2}: evaluate {:>6.2} ms | sync {:>7.2} ms | update_pose {:>5.3} ms | \
             layer_frame {:>5.2} ms | apply {:>5.2} ms | render_surface {:>6.2} ms | \
             buffers recreated {} rewritten {} | bind groups {} | passes {} ({} skin)",
            millis(evaluate),
            millis(sync),
            millis(update_pose),
            millis(layer_frame),
            millis(apply),
            millis(render),
            buffer_sync.recreated,
            buffer_sync.rewritten,
            renderer.bind_groups_created(),
            graph.passes.len(),
            skin.graph().passes.len(),
        );
    }

    let steady = steady.mean((FRAMES - 1).max(1));
    let first = first.unwrap_or_default();
    println!(
        "first frame: render_surface {:.2} ms | steady frame: evaluate {:.2} ms, \
         update_pose {:.3} ms, layer_frame {:.2} ms, apply {:.2} ms, render_surface {:.2} ms",
        millis(first.render),
        millis(steady.evaluate),
        millis(steady.update_pose),
        millis(steady.layer_frame),
        millis(steady.apply),
        millis(steady.render),
    );

    host_path(&path)?;
    Ok(())
}

/// The host's own frame path: [`AnimationApp`] with its dirty flags and its
/// wall-clock playback, driven offscreen.
///
/// A playing app must keep asking for frames and keep every buffer it already
/// uploaded; a paused one must stop asking altogether.
fn host_path(path: &str) -> Result<(), Box<dyn Error>> {
    let mut app = AnimationApp::new(path, false)?;
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    let texture = renderer.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("profile host target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let target = SurfaceTarget {
        view: &view,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        width: WIDTH,
        height: HEIGHT,
    };

    println!("host path: one first frame, then {FRAMES} played frames, then a pause");
    let start = Instant::now();
    app.before_render(&mut renderer, WIDTH, HEIGHT)?;
    let prepare = start.elapsed();
    renderer.render_surface(app.graph(), app.resources(), &target)?;
    app.after_render(&mut renderer, WIDTH, HEIGHT)?;
    let sync = renderer.last_buffer_sync();
    println!(
        "host frame  0: prepare {:>6.2} ms | buffers recreated {} rewritten {} | bind groups {}",
        millis(prepare),
        sync.recreated,
        sync.rewritten,
        renderer.bind_groups_created(),
    );

    app.toggle_playing();
    let playback_started = Instant::now();
    println!(
        "host: playback range {:.2}..{:.2} s, looping {}",
        app.playback_range().0,
        app.playback_range().1,
        app.is_looping()
    );
    let mut total = Duration::ZERO;
    for frame in 1..=FRAMES {
        let start = Instant::now();
        app.before_render(&mut renderer, WIDTH, HEIGHT)?;
        let prepare = start.elapsed();
        let start = Instant::now();
        renderer.render_surface(app.graph(), app.resources(), &target)?;
        let render = start.elapsed();
        app.after_render(&mut renderer, WIDTH, HEIGHT)?;
        total += prepare + render;
        let sync = renderer.last_buffer_sync();
        println!(
            "host frame {frame:2}: prepare {:>6.2} ms | render_surface {:>6.2} ms | \
             buffers recreated {} rewritten {} | bind groups {} | clip time {:.3} s | wants_redraw {}",
            millis(prepare),
            millis(render),
            sync.recreated,
            sync.rewritten,
            renderer.bind_groups_created(),
            app.character().time(),
            app.wants_redraw(),
        );
    }
    println!(
        "host: {:.2} ms per played frame on average; {} frames of wall clock advanced the clip \
         to {:.3} s",
        millis(total) / FRAMES as f32,
        FRAMES,
        app.character().time(),
    );

    app.toggle_playing();
    app.before_render(&mut renderer, WIDTH, HEIGHT)?;
    app.after_render(&mut renderer, WIDTH, HEIGHT)?;
    println!(
        "host: paused, wants_redraw = {} (after {} ms of playback)",
        app.wants_redraw(),
        millis(playback_started.elapsed()),
    );
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Timings {
    evaluate: Duration,
    update_pose: Duration,
    layer_frame: Duration,
    apply: Duration,
    render: Duration,
}

impl Timings {
    fn add(&mut self, other: Self) {
        self.evaluate += other.evaluate;
        self.update_pose += other.update_pose;
        self.layer_frame += other.layer_frame;
        self.apply += other.apply;
        self.render += other.render;
    }

    fn mean(self, frames: usize) -> Self {
        let frames = frames.max(1) as u32;
        Self {
            evaluate: self.evaluate / frames,
            update_pose: self.update_pose / frames,
            layer_frame: self.layer_frame / frames,
            apply: self.apply / frames,
            render: self.render / frames,
        }
    }
}

fn millis(duration: Duration) -> f32 {
    duration.as_secs_f32() * 1000.0
}

fn frame_skeleton(camera: &mut Camera, evaluation: &agent_animation::Evaluation) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut count = 0;
    for skeleton in &evaluation.skeletons {
        for matrix in &skeleton.world {
            let point = matrix.w_axis.truncate();
            min = min.min(point);
            max = max.max(point);
            count += 1;
        }
    }
    if count == 0 {
        return;
    }
    let center = (min + max) * 0.5;
    let radius = min.distance(max) * 0.5;
    camera.target = center;
    camera.distance = (radius / (std::f32::consts::FRAC_PI_4 * 0.5).tan() * 1.2).max(2.0);
}
