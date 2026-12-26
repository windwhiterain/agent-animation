use std::collections::BTreeMap;
use std::error::Error;
use std::time::Instant;

use agent_animation::{AxisRule, Character, KEY_SCHEMA, MainAxes, SCHEMA_ID, TIME_SCHEMA};
use agent_animation_render::{
    BoneLines, BoneStyle, CurveLines, CurveStyle, ROTATION_COLOR, SkinRenderer, SyncReport,
    TRANSLATION_COLOR,
};
use agent_editor::{Color, Editor, GizmoStyle, InputEvent, PointerButton, Schema, View};
use agent_editor_host::LayerMount;
use agent_renderer::{Graph, RenderError, Resources, WgpuRenderer};
use agent_usd::Diagnostic;
use glam::{Mat4, Vec3};
use winit::event::{ElementState, MouseButton, WindowEvent};

use crate::input::input_from_window_event;

/// Bone lines read as scene, not as a handle: dim, thin, and behind the gizmos.
/// The viewport draws the hierarchy without joint markers.
const BONE_COLOR: [f32; 4] = [0.48, 0.54, 0.62, 1.0];
const BONE_WIDTH: f32 = 1.4;

/// Vertical field of view of [`Camera::view_projection`], in radians.
const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;

/// Radians of orbit per pixel of drag. An angle, so the same pixel is the same
/// turn whatever the distance.
const ORBIT_PER_PIXEL: f32 = 0.008;

/// Pitch stops just short of the poles, where `look_at` and its up vector
/// degenerate.
const PITCH_LIMIT: f32 = 1.45;

/// Wheel lines per unit of the dolly's exponent: a line adds `0.12` to the log
/// distance, so it is about 11% nearer or farther.
const ZOOM_PER_LINE: f32 = 0.12;

/// Time codes one pixel of a vertical scrub is worth: a 300-pixel drag crosses
/// 75 time codes, about a fifth of the example walk clip.
const SCRUB_CODES_PER_PIXEL: f64 = 0.25;

/// How far the cursor may wander between a press and its release for the two
/// to still be a click. A hand is never perfectly still, and a click that
/// nudged the joint it selected would author a key nobody asked for.
const CLICK_RADIUS: f32 = 4.0;

/// The ends of the dolly, in the exponent it lives in: `e^-3` m is the near
/// plane, and `e^7.6` m is about 2 km, far beyond any character. They are the
/// end of the zoom and not part of its feel, so the framing distance never
/// lands on one.
const MIN_LOG_DISTANCE: f32 = -3.0;
const MAX_LOG_DISTANCE: f32 = 7.6;

#[derive(Clone, Copy)]
struct Camera {
    yaw: f32,
    pitch: f32,
    /// Natural log of the distance to the target, in metres. The wheel adds to
    /// this and [`Camera::distance`] is `exp` of it: the dolly lives in log
    /// space so a notch is the same fraction of the way at any distance, and a
    /// notch out exactly undoes a notch in.
    log_distance: f32,
    target: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.25,
            log_distance: 6.0f32.ln(),
            target: Vec3::new(0.0, 0.0, 1.0),
        }
    }
}

impl Camera {
    /// The distance to the target that the exponent stands for.
    fn distance(self) -> f32 {
        self.log_distance.exp()
    }

    fn eye(self) -> Vec3 {
        let distance = self.distance();
        self.target
            + Vec3::new(
                distance * self.yaw.sin() * self.pitch.cos(),
                distance * self.yaw.cos() * self.pitch.cos(),
                distance * self.pitch.sin(),
            )
    }

    fn view_projection(self, width: u32, height: u32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Z);
        let projection = Mat4::perspective_rh(
            FOV_Y,
            width.max(1) as f32 / height.max(1) as f32,
            0.05,
            (self.distance() * 4.0 + 100.0).max(100.0),
        );
        projection * view
    }

    /// The world size of one pixel, at the target's depth.
    fn world_per_pixel(self, height: u32) -> f32 {
        2.0 * self.distance() * (FOV_Y * 0.5).tan() / height.max(1) as f32
    }

    /// The camera's right and up in world space — the plane a pan moves in.
    ///
    /// `eye` is `target + d·(sin yaw·cos pitch, cos yaw·cos pitch, sin pitch)`
    /// with `Z` up, so the view direction is exactly that negated and the two
    /// screen axes follow from it: `right` does not tilt with the pitch, and
    /// `up` is `cross(right, forward)`.
    fn screen_axes(self) -> (Vec3, Vec3) {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        (
            Vec3::new(-cos_yaw, sin_yaw, 0.0),
            Vec3::new(-sin_yaw * sin_pitch, -cos_yaw * sin_pitch, cos_pitch),
        )
    }

    /// Turn about the target. Answers whether the view actually moved.
    fn orbit(&mut self, dx: f32, dy: f32) -> bool {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return false;
        }
        self.yaw -= dx * ORBIT_PER_PIXEL;
        self.pitch = (self.pitch + dy * ORBIT_PER_PIXEL).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        true
    }

    /// Slide the target across the screen plane. Answers whether the view
    /// actually moved.
    ///
    /// The target travels the drag's distance measured at its own depth
    /// ([`Camera::world_per_pixel`]), in the opposite direction: the model
    /// follows the cursor, so the point under the pointer stays under it — one
    /// pixel of drag is one pixel of picture at the target's depth.
    ///
    /// Only the target moves: yaw, pitch and the distance are untouched, so a
    /// pan leaves the framing an orbit turns about exactly where it was, and a
    /// pan before or after an orbit is a pan of the same amount.
    fn pan(&mut self, dx: f32, dy: f32, height: u32) -> bool {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return false;
        }
        let (right, up) = self.screen_axes();
        // Screen y grows downwards, so a drag down lifts the camera up.
        let step = (right * -dx + up * dy) * self.world_per_pixel(height);
        if !step.is_finite() {
            return false;
        }
        self.target += step;
        true
    }

    /// Dolly along the view ray, and answer whether the view actually moved.
    ///
    /// The wheel adds to the exponent; the distance the frame uses is `exp` of
    /// it. A notch is therefore the same fraction of the way whether the
    /// character is an arm's length or a room away, and a notch out undoes a
    /// notch in — a distance multiplied by a factor per notch can promise
    /// neither in the last bit, and a fixed number of metres per notch crawls
    /// at the far end and stalls dead on its clamp.
    fn zoom(&mut self, lines: f32) -> bool {
        if !lines.is_finite() {
            return false;
        }
        let log_distance =
            (self.log_distance - lines * ZOOM_PER_LINE).clamp(MIN_LOG_DISTANCE, MAX_LOG_DISTANCE);
        if log_distance == self.log_distance {
            return false;
        }
        self.log_distance = log_distance;
        true
    }
}

/// What the next frame has to redo.
///
/// All four false means the frame on screen is still correct: [`AnimationApp::wants_redraw`]
/// answers false, the event loop stops asking for redraws, and the GPU does
/// nothing until something moves again (DESIGN §8.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Dirty {
    /// The pose changed — time moved, an edit was committed, a clip was
    /// selected: evaluate and rewrite the skeleton uniforms.
    pose: bool,
    /// The editor's controllers were rebuilt from a new evaluation. Always set
    /// together with `pose`; kept apart because the rebuild is the expensive
    /// half and does not happen for a camera-only frame.
    editor: bool,
    /// The skin has no resources yet, or the viewport changed shape: `sync`.
    structure: bool,
    /// The camera moved: `view_proj` needs rewriting, nothing else.
    camera: bool,
}

impl Dirty {
    fn any(self) -> bool {
        self.pose || self.editor || self.structure || self.camera
    }
}

/// The stretch of the clip playback runs over.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Playback {
    start: f64,
    end: f64,
    /// Wrap at `end` instead of stopping there.
    looping: bool,
}

impl Playback {
    /// The whole active clip, looping — what a walk cycle wants.
    ///
    /// The stage's own time-code range where it names one: the example walk
    /// carries a stray key at frame 0, and playing from there would spend 101
    /// frames drifting out of a rest pose before the walk began.
    fn whole_clip(character: &Character) -> Self {
        let (start, end) = character
            .clip()
            .and_then(|path| character.clips().iter().find(|clip| clip.path == path))
            .and_then(|clip| clip.playback_range())
            .unwrap_or((0.0, 0.0));
        Self {
            start,
            end,
            looping: true,
        }
    }

    /// `time` folded back into the range.
    fn wrap(self, time: f64) -> f64 {
        if self.end <= self.start {
            return time;
        }
        if !self.looping {
            return time.clamp(self.start, self.end);
        }
        let span = self.end - self.start;
        self.start + (time - self.start).rem_euclid(span)
    }
}

pub struct AnimationApp {
    character: Character,
    editor: Editor,
    skin: SkinRenderer,
    mount: LayerMount,
    /// The skeleton's own lines; the editor's controllers are relative to the
    /// rest pose now, so nothing there draws the hierarchy.
    bones: BoneLines,
    /// The {T, R} curves of the joint on screen. Their nodes are editor
    /// groups; this draws the lines between them.
    curves: CurveLines,
    resources: Resources,
    graph: Graph,
    camera: Camera,
    width: u32,
    height: u32,
    /// What the next frame still has to redo. Cleared as each frame handles it.
    dirty: Dirty,
    /// Set when an input event reached the app. The four flags say *what* a
    /// frame must redo; this one only says the editor's own output may differ
    /// from the last frame even though none of them moved (`Tab` cycles the
    /// snapped gizmo, a hover repaints a handle).
    needs_frame: bool,
    /// The viewport size the skin renderer last synced for, if it has.
    skin_size: Option<(u32, u32)>,
    /// What the last `sync` reported, for the smoke summary.
    sync_report: Option<SyncReport>,
    /// How many of the skin renderer's diagnostics have been reported already.
    skin_reported: usize,
    current_pick: Option<agent_editor::PickQuery>,
    last_cursor: Option<(f32, f32)>,
    /// Whether the secondary button is held right now.
    ///
    /// The orbit gesture is owned here rather than read back from the editor's
    /// `orbiting` flag: that flag is only cleared by a release event this window
    /// may never see, and a stale one turns the camera during every later drag.
    orbit: bool,
    /// Whether the middle button is held right now, for the same reason and on
    /// the same terms as [`AnimationApp::orbit`].
    pan: bool,
    /// `Space` is down: the pointer scrubs the clip's time instead of picking,
    /// dragging a controller or turning the camera.
    space: bool,
    /// A button was pressed while `space` was down, so releasing the key ends a
    /// scrub and not a tap: it does not play or pause.
    space_scrubbed: bool,
    /// A pointer button is down while `space` is down: the scrub is live.
    scrub: bool,
    /// The joints whose switches were on last, for `C` to bring back.
    last_open_joints: Vec<usize>,
    /// Where the primary button went down, while it is down. A cursor that
    /// has not left this spot yet is a click in progress, not a drag.
    press: Option<(f32, f32)>,
    playing: bool,
    /// Wall clock when the current playback run started, and the clip time it
    /// started from. `time = play_base + (now - play_started)`.
    play_started: Option<Instant>,
    play_base: f64,
    playback: Playback,
    exit_requested: bool,
    smoke: bool,
    smoke_checked: bool,
    control: bool,
    /// `V`: looking through the camera bone instead of the orbit camera. A
    /// preview of the shot — the view is the bone's, and nothing edits or turns
    /// the camera until it is off; the creator edits the bone's keys in the free
    /// orbit and presses `V` to watch the camerawork.
    look_through: bool,
}

impl AnimationApp {
    pub fn new(path: impl AsRef<std::path::Path>, smoke: bool) -> Result<Self, Box<dyn Error>> {
        let mut character = Character::open(path)?;
        let playback = Playback::whole_clip(&character);
        // A clip may be keyed before the stretch it plays (the walk carries a
        // rest sample at frame 0, the stage plays 101..129): open on the frame
        // that is played, not on one before it.
        character.set_time(playback.start);
        let schemas = BTreeMap::from([
            (SCHEMA_ID, Schema::new([Color::ORANGE, Color::PURPLE])),
            // A key point carries both controllers and takes the colour of the
            // one that is current: the position's, or the rotation's.
            (KEY_SCHEMA, Schema::new([TRANSLATION_COLOR, ROTATION_COLOR])),
            // A time curve's control point takes the colour of the controller
            // that is current: the parameter's, or the time's.
            (TIME_SCHEMA, Schema::new([Color::PURPLE, Color::GREEN])),
        ]);
        let mut editor = Editor::new(schemas).with_namespace(1);
        character.refresh_editor(&mut editor)?;
        let mount = LayerMount::new(editor.program());
        // Namespace 1 is the editor's and 2 is the skin renderer's; the bones
        // take 3 and the curves 4, so no two layers' resources can collide.
        let bones = BoneLines::new(3);
        let curves = CurveLines::new(4);
        let evaluation = character.evaluate();
        let mut camera = Camera::default();
        frame_skeleton(&mut camera, &evaluation, character.camera_bone());
        let app = Self {
            character,
            editor,
            skin: SkinRenderer::new(),
            mount,
            bones,
            curves,
            resources: Resources::default(),
            graph: Graph::default(),
            camera,
            width: 960,
            height: 720,
            dirty: Dirty {
                pose: true,
                editor: false,
                structure: true,
                camera: true,
            },
            needs_frame: false,
            skin_size: None,
            sync_report: None,
            skin_reported: 0,
            current_pick: None,
            last_cursor: None,
            space: false,
            space_scrubbed: false,
            scrub: false,
            last_open_joints: Vec::new(),
            press: None,
            orbit: false,
            pan: false,
            playing: false,
            play_started: None,
            play_base: 0.0,
            playback,
            exit_requested: false,
            smoke,
            smoke_checked: false,
            control: false,
            look_through: false,
        };
        app.report_import();
        Ok(app)
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    pub fn character(&self) -> &Character {
        &self.character
    }

    /// Replace the axis rule table, e.g. with one named on the command line.
    pub fn with_axes(mut self, axes: MainAxes) -> Self {
        self.character.set_axes(axes);
        self
    }

    /// One line saying which axis rules the frame is being edited with.
    pub fn axis_summary(&self) -> String {
        let axes = self.character.axes();
        let source = match self.character.axes_path() {
            Some(path) => path.display().to_string(),
            None => "built-in".to_owned(),
        };
        let default = match axes.default_rule() {
            AxisRule::ChildBone => "child bone",
            AxisRule::ParentBone => "parent bone",
            AxisRule::Vector(_) => "fixed vector",
        };
        format!(
            "axis rules: {source} — default {default}, {} joint overrides",
            axes.len()
        )
    }

    /// One line per joint: its rule and the axis it resolves to, in the bind
    /// pose. `--trace-axes` prints these.
    pub fn axis_table(&self) -> Vec<String> {
        let character = self.character();
        let Some(skeleton) = character.scene().skeletons.first() else {
            return Vec::new();
        };
        let axes = character.axes();
        skeleton
            .joints
            .iter()
            .enumerate()
            .map(|(joint, name)| {
                let rule = match axes.rule(name) {
                    AxisRule::ChildBone => "child".to_owned(),
                    AxisRule::ParentBone => "parent".to_owned(),
                    AxisRule::Vector(vector) => {
                        format!("{:.2} {:.2} {:.2}", vector.x, vector.y, vector.z)
                    }
                };
                let axis = axes
                    .axis(skeleton, joint)
                    .map(|axis| axis.normalize())
                    .unwrap_or(Vec3::ZERO);
                format!(
                    "{name:<44} {rule:>10}  {:>6.2} {:>6.2} {:>6.2}",
                    axis.x, axis.y, axis.z
                )
            })
            .collect()
    }

    /// The view this frame is drawn with.
    ///
    /// An IPC front-end needs it to project pick points of its own, and to show
    /// the daemon what the host asks for.
    pub fn view(&self) -> View {
        View {
            width: self.width,
            height: self.height,
            view_projection: self.shot_view_projection().to_cols_array(),
        }
    }

    /// The view the frame is drawn through: the camera bone's when `V` is
    /// looking through it, the orbit camera's otherwise. The far plane follows
    /// the orbit camera's distance so a shot framed on the motion is not clipped.
    fn shot_view_projection(&self) -> Mat4 {
        if self.look_through {
            let aspect = self.width.max(1) as f32 / self.height.max(1) as f32;
            let far = (self.camera.distance() * 4.0 + 100.0).max(100.0);
            if let Some(view_projection) =
                self.character
                    .camera_view_projection(FOV_Y, aspect, 0.05, far)
            {
                return view_projection;
            }
        }
        self.camera.view_projection(self.width, self.height)
    }

    /// The controller gizmo's style for the frame about to be drawn.
    ///
    /// `GizmoStyle` measures widths in pixels but *lengths* in world units,
    /// which assumes a character a couple of metres tall seen from a few metres
    /// away. This rig is 110 units tall and the camera frames it about 200 out,
    /// so a 0.7-unit arrow came out five pixels long while every joint's
    /// nine-pixel pick disc stayed its size: the viewport read as a pile of dots
    /// and no arrows. Sizing the lengths in pixels and converting them at the
    /// camera's own scale keeps the controller the same on screen at any zoom and
    /// at any asset scale — and the lines stay lines, not blobs.
    fn gizmo_style(&self) -> GizmoStyle {
        let pixel = self.camera.world_per_pixel(self.height);
        GizmoStyle {
            // Smaller pick dots: a joint per bone, and the arrow is the thing
            // that should catch the eye.
            point_radius: 2.5,
            outline_radius: 7.0,
            data_width: 2.0,
            guide_width: 1.0,
            axis_length: 24.0 * pixel,
            rail_length: 150.0 * pixel,
            arrow_length: 62.0 * pixel,
            arrow_head: 15.0 * pixel,
            dial_radius: 30.0 * pixel,
            swing_arc_radius: 46.0 * pixel,
            clock_radius: 34.0 * pixel,
            ..GizmoStyle::default()
        }
    }

    /// The orbit camera as `(yaw, pitch, distance in metres)`.
    pub fn camera(&self) -> (f32, f32, f32) {
        (self.camera.yaw, self.camera.pitch, self.camera.distance())
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The stretch of the clip playback runs over, as `(start, end)` seconds.
    /// Defaults to the active clip's first and last sample.
    pub fn playback_range(&self) -> (f64, f64) {
        (self.playback.start, self.playback.end)
    }

    /// Replace it. `end <= start` leaves the time alone instead of wrapping.
    pub fn set_playback_range(&mut self, start: f64, end: f64) {
        self.playback.start = start;
        self.playback.end = end;
    }

    pub fn is_looping(&self) -> bool {
        self.playback.looping
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.playback.looping = looping;
    }

    /// Whether the viewport needs another frame.
    ///
    /// False when nothing is dirty, nothing is playing and no pick is waiting:
    /// the runtime then stops asking for redraws and the window idles.
    pub fn wants_redraw(&self) -> bool {
        self.playing
            || self.dirty.any()
            || self.needs_frame
            || self.current_pick.is_some()
            || self.editor.interaction().pending_pick.is_some()
            || (self.smoke && !self.smoke_checked)
    }

    pub fn on_resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        if (width, height) == (self.width, self.height) && self.skin_size == Some((width, height)) {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        // The depth target and the graph are sized in pixels, and `view_proj`
        // depends on the aspect ratio.
        self.dirty.structure = true;
        self.dirty.camera = true;
        self.sync_skin();
        Ok(())
    }

    fn report(&mut self, context: &str, error: impl std::fmt::Display) {
        eprintln!("{context}: {error}");
    }

    /// One frame: redo only what the dirty flags ask for, then rebuild the
    /// graph the renderer draws.
    ///
    /// Public so an IPC front-end can run the host without a window: the frame
    /// the daemon draws is exactly the one this prepares.
    pub fn prepare_frame(&mut self) {
        self.playback_tick(Instant::now());
        // The gizmo's world lengths follow the zoom, and the rotation curve
        // rides the stick arrow at exactly the length the controller draws it:
        // one number for both, so they can never disagree.
        let style = self.gizmo_style();
        if self
            .character
            .set_gizmo_lengths(style.arrow_length, style.dial_radius)
        {
            // The rotation curve and its markers are drawn at the new lengths.
            self.dirty.editor = true;
        }
        if self.dirty.structure {
            self.sync_skin();
        }
        if self.dirty.pose || self.dirty.camera || self.dirty.structure {
            let evaluation = self.character.evaluate();
            let view_projection = self.shot_view_projection();
            if let Err(error) =
                self.skin
                    .update_pose(&evaluation, view_projection, &mut self.resources)
            {
                self.report("skin pose", error);
            }
            self.drain_skin_diagnostics();
            let definitions = self.character.skeletons();
            let poses = &evaluation.skeletons;
            if !definitions.is_empty() && !poses.is_empty() {
                let style = BoneStyle {
                    lines: true,
                    dots: false,
                    color: BONE_COLOR,
                    width: BONE_WIDTH,
                    ..BoneStyle::default()
                };
                let updated = self
                    .bones
                    .update(&definitions[..1], &poses[..1], &style);
                if let Err(error) = updated {
                    self.report("bones", error);
                }
            }
        }
        if self.dirty.editor {
            if let Err(error) = self.character.refresh_editor(&mut self.editor) {
                self.report("animation evaluation", error);
            }
            // The curves are sampled from the keys, not from the pose: they
            // move when a key does, or when another joint comes on screen. The
            // editor's own layer draws and picks the key and time handles, so
            // the curve layer draws only the lines here.
            self.curves.update(
                self.character.curves(),
                &CurveStyle {
                    nodes: false,
                    time_nodes: false,
                    ..CurveStyle::default()
                },
            );
        }
        if self.smoke && !self.smoke_checked && self.current_pick.is_none() {
            self.request_smoke_pick();
        }
        let view = self.view();
        self.editor.set_style(style);
        let frame = self.editor.layer_frame(view);
        self.mount.apply(&frame, &mut self.resources);
        let bone_frame = self.bones.layer_frame(view);
        self.bones.apply(&bone_frame, &mut self.resources);
        let curve_frame = self.curves.layer_frame(view);
        self.curves.apply(&curve_frame, &mut self.resources);
        let mut passes = self.skin.graph().passes.clone();
        passes.extend(bone_frame.color_passes.iter().cloned());
        passes.extend(curve_frame.color_passes.iter().cloned());
        passes.extend(frame.color_passes.iter().cloned());
        if frame.pick.is_some() {
            passes.extend(frame.id_passes.iter().cloned());
        }
        self.graph = Graph { passes };
        self.current_pick = frame.pick;
        self.dirty = Dirty::default();
        self.needs_frame = false;
    }

    /// Upload the static skin resources when the viewport changed shape, or on
    /// the first frame. Everything else about a frame is `update_pose`.
    fn sync_skin(&mut self) {
        let size = (self.width, self.height);
        if self.skin_size == Some(size) {
            return;
        }
        let first = self.skin_size.is_none();
        match self
            .skin
            .sync(self.character.scene(), size, &mut self.resources)
        {
            Ok(report) => {
                self.skin_size = Some(size);
                self.skin_reported = 0;
                // A freshly allocated skeleton uniform holds identity matrices,
                // so this frame still has to write the pose into it.
                self.dirty.pose = true;
                if first || report.meshes_skipped > 0 {
                    println!(
                        "skin sync: {} meshes uploaded, {} skipped, {} skeletons, {} diagnostics",
                        report.meshes_uploaded,
                        report.meshes_skipped,
                        report.skeletons,
                        report.diagnostics.len()
                    );
                }
                self.sync_report = Some(report);
            }
            Err(error) => self.report("skin sync", error),
        }
    }

    /// Print skin-renderer diagnostics once each; the renderer deduplicates them
    /// but does not know where they go.
    fn drain_skin_diagnostics(&mut self) {
        while self.skin_reported < self.skin.diagnostics().len() {
            let message = self.skin.diagnostics()[self.skin_reported].clone();
            self.skin_reported += 1;
            self.report("skin", message);
        }
    }

    /// One line per kind of import diagnostic, with the count and one example.
    fn report_import(&self) {
        // Notes from this run — the axis table, for now — come before the
        // asset's own import diagnostics.
        for note in self.character.notes() {
            println!("axis: {note}");
        }
        let diagnostics = &self.character.scene().diagnostics;
        if diagnostics.is_empty() {
            println!("import diagnostics: none");
            return;
        }
        let mut kinds: BTreeMap<&'static str, (usize, Option<&str>)> = BTreeMap::new();
        for diagnostic in diagnostics {
            let (kind, prim) = diagnostic_kind(diagnostic);
            let entry = kinds.entry(kind).or_insert((0, prim));
            entry.0 += 1;
        }
        println!(
            "import diagnostics: {} in {} kinds",
            diagnostics.len(),
            kinds.len()
        );
        for (kind, (count, prim)) in kinds {
            match prim {
                Some(prim) => println!("  {kind} x {count} (first: {prim})"),
                None => println!("  {kind} x {count}"),
            }
        }
    }

    fn begin_playback(&mut self, now: Instant) {
        self.playing = true;
        self.play_started = Some(now);
        self.play_base = self.character.time();
        self.dirty.pose = true;
        self.dirty.editor = true;
    }

    fn pause_playback(&mut self) {
        self.playing = false;
        self.play_started = None;
    }

    fn toggle_playback(&mut self, now: Instant) {
        if self.playing {
            self.pause_playback();
        } else {
            self.begin_playback(now);
        }
    }

    /// Start or stop wall-clock playback. A running playback keeps asking for
    /// frames; a paused one lets the window idle.
    pub fn toggle_playing(&mut self) {
        self.toggle_playback(Instant::now());
    }

    /// Move the character to where the wall clock says it should be, so a slow
    /// frame skips instead of playing in slow motion.
    fn playback_tick(&mut self, now: Instant) {
        let Some(started) = self.play_started else {
            return;
        };
        if !self.playing {
            return;
        }
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        self.character
            .set_time(self.playback.wrap(self.play_base + elapsed));
        self.dirty.pose = true;
        self.dirty.editor = true;
    }

    /// The pick the frame just prepared asks the renderer to read back.
    ///
    /// An IPC front-end resolves it with the daemon's texels instead of a
    /// renderer of its own.
    pub fn pending_pick(&self) -> Option<agent_editor::PickQuery> {
        self.current_pick
    }

    /// Hands a read-back pick region to the editor.
    pub fn resolve_pick(&mut self, region: &agent_editor::PickRegion) {
        self.editor.resolve_pick(region);
    }

    fn resolve_current_pick(&mut self, renderer: &WgpuRenderer) -> Result<(), RenderError> {
        let Some(query) = self.current_pick.take() else {
            return Ok(());
        };
        let region = self.mount.read_pick(renderer, &query)?;
        self.editor.resolve_pick(&region);
        Ok(())
    }

    /// What the editor's ID texture shows at `(x, y)`: the frame asks for a
    /// pick, the graph is drawn, and the texels come back through the mount.
    ///
    /// For the offscreen checks. The viewport resolves its picks after its own
    /// draw, with [`AnimationApp::resolve_pick`].
    pub fn pick_at(
        &mut self,
        renderer: &mut WgpuRenderer,
        x: u32,
        y: u32,
    ) -> Result<Option<agent_editor::Hit>, RenderError> {
        let radius = (self.editor.style().pick_radius * self.height as f32
            / self.editor.style().reference_height)
            .round()
            .max(1.0) as u32;
        self.editor.interaction_mut().request_pick(
            x.min(self.width.saturating_sub(1)),
            y.min(self.height.saturating_sub(1)),
            radius,
            self.width,
            self.height,
        );
        self.prepare_frame();
        renderer.render_png(&self.graph, &self.resources, self.width, self.height)?;
        let Some(query) = self.current_pick.take() else {
            return Ok(None);
        };
        let region = self.mount.read_pick(renderer, &query)?;
        self.editor.resolve_pick(&region);
        Ok(self.editor.interaction().snapped)
    }

    /// The pick the smoke asks for: the first group's switch, which is drawn on
    /// the joint it stands for.
    fn request_smoke_pick(&mut self) {
        let Some(group) = self.editor.groups().first() else {
            return;
        };
        let view = self.view();
        let clip =
            Mat4::from_cols_array(&view.view_projection) * group.position.translation.extend(1.0);
        if clip.w <= 0.0 {
            return;
        }
        let x = ((clip.x / clip.w * 0.5 + 0.5) * self.width as f32).round() as u32;
        let y = ((0.5 - clip.y / clip.w * 0.5) * self.height as f32).round() as u32;
        let radius = (self.editor.style().pick_radius * self.height as f32
            / self.editor.style().reference_height)
            .round()
            .max(1.0) as u32;
        self.editor.interaction_mut().request_pick(
            x.min(self.width.saturating_sub(1)),
            y.min(self.height.saturating_sub(1)),
            radius,
            self.width,
            self.height,
        );
    }

    pub fn on_input(&mut self, input: InputEvent) {
        self.needs_frame = true;
        // A release this window never saw would otherwise leave a gesture
        // running: losing the focus ends every gesture.
        if let InputEvent::FocusLost = input {
            self.orbit = false;
            self.pan = false;
            self.scrub = false;
            self.space = false;
            self.space_scrubbed = false;
            self.press = None;
            self.last_cursor = None;
        }
        if self.space {
            // `Space` is the scrub modifier: while it is down the pointer moves
            // the clip's time and nothing else — no pick, no controller drag,
            // no camera turn.
            match input {
                InputEvent::PointerButton { pressed, .. } => {
                    self.scrub = pressed;
                    self.press = None;
                    if pressed {
                        self.space_scrubbed = true;
                        // A scrub must not fight the clock for the pose.
                        self.pause_playback();
                        self.editor.interaction_mut().end_drag();
                    }
                }
                InputEvent::CursorMoved { x, y } => self.on_cursor_moved(x, y),
                _ => {}
            }
            return;
        }
        match input {
            InputEvent::PointerButton { button, pressed } => {
                self.on_pointer_button(button, pressed)
            }
            InputEvent::CursorMoved { x, y } => self.on_cursor_moved(x, y),
            InputEvent::Wheel { lines } => {
                if !self.look_through && self.camera.zoom(lines) {
                    self.dirty.camera = true;
                }
            }
            InputEvent::FocusLost | InputEvent::Key { .. } => {}
        }
        let view = self.view();
        let dragging = self.editor.interaction().dragging.is_some();
        // A cursor still inside the press's own few pixels is a click in
        // progress: the editor does not hear about it, so nothing moves. Once
        // it leaves, the drag starts from where the press was.
        let clicking = match (input, self.press) {
            (InputEvent::CursorMoved { x, y }, Some((press_x, press_y))) => {
                self.editor.interaction().dragging.is_some()
                    && (x - press_x).hypot(y - press_y) < CLICK_RADIUS
            }
            _ => false,
        };
        if clicking {
            return;
        }
        self.editor.on_input(input, view);
        if let InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        } = input
        {
            // A press on a switch turns that joint's points over, and the
            // switch is the editor's: the next refresh reads it and puts the
            // curves of the joint it names on screen.
            self.dirty.editor = true;
        }
        // The host owns the camera gestures; the editor mirrors them so that it
        // never picks or drags while the view turns or slides — and never turns
        // or slides behind a drag.
        // Looking through the camera bone is a preview: the editor picks and
        // drags nothing while the shot is on screen, the way it holds still
        // while the view turns.
        self.editor.interaction_mut().orbiting = self.orbit || self.pan || self.look_through;
        if self.editor.interaction().dragging.is_some() && self.playing {
            // A drag must not fight the clock for the pose.
            self.pause_playback();
        }
        if dragging
            && let Some(id) = self.editor.interaction().dragging
            && let Some(point) = self.editor.find_point(id).cloned()
            && let Err(error) = self.character.commit_editor(&point)
        {
            self.report("animation key edit", error);
        }
        if dragging {
            self.dirty.pose = true;
            self.dirty.editor = true;
        }
    }

    /// `V`: look through the camera bone, or back to the free orbit. A preview
    /// of the shot: while it is on the view is the bone's and nothing edits or
    /// turns the camera; the bone's keys are edited in the free orbit.
    fn toggle_look_through(&mut self) {
        if self.character.camera_bone().is_none() {
            self.report("camera", "no camera bone; press K to add one from this view");
            return;
        }
        self.look_through = !self.look_through;
        self.dirty.camera = true;
        self.needs_frame = true;
        println!(
            "{}",
            if self.look_through {
                "looking through the camera bone (V to edit)"
            } else {
                "free orbit (V previews the shot)"
            }
        );
    }

    /// `K`: add a camera bone seeded from the current view and edit it. The
    /// bone is a one-joint skeleton, so its switch, key points and curves are
    /// the ones every other bone has; `B` switches back to the character.
    fn create_camera_bone(&mut self) {
        if self.character.camera_bone().is_some() {
            // Already there: just edit it.
            self.character.select_camera_bone();
            self.look_through = false;
            self.dirty.editor = true;
            self.dirty.pose = true;
            self.needs_frame = true;
            return;
        }
        let world = agent_animation::camera::world_from_look_at(
            self.camera.eye(),
            self.camera.target,
            Vec3::Z,
        );
        match self.character.add_camera_bone(world) {
            Ok(()) => {
                self.look_through = false;
                self.dirty.structure = true;
                self.dirty.pose = true;
                self.dirty.editor = true;
                self.needs_frame = true;
                println!("camera bone added; editing it (B: character, V: preview the shot)");
            }
            Err(error) => self.report("add camera bone", error),
        }
    }

    /// `B`: edit the camera bone, or the character. The camera is a skeleton
    /// like any other, so selecting it puts its joint's switch and keys on
    /// screen; selecting the character puts the character's back.
    fn switch_edit_skeleton(&mut self) {
        if self.character.camera_bone().is_none() {
            self.report("camera", "no camera bone; press K to add one from this view");
            return;
        }
        if self.character.editing_camera() {
            let character = self
                .character
                .scene()
                .skeletons
                .iter()
                .find(|skeleton| !agent_usd::camera::is_camera(skeleton))
                .map(|skeleton| skeleton.path.clone());
            self.character.select_skeleton(character);
        } else {
            self.character.select_camera_bone();
        }
        self.dirty.editor = true;
        self.dirty.pose = true;
        self.needs_frame = true;
    }

    /// `C`: put every switch's points away, or bring back the joints that had
    /// them. The switches belong to the editor; this only asks for joints, and
    /// the next refresh builds the groups with exactly those on.
    fn toggle_curves(&mut self) {
        if self.character.open_joints().is_empty() {
            let joints = std::mem::take(&mut self.last_open_joints);
            self.character.set_open_joints(joints);
        } else {
            self.last_open_joints = self.character.open_joints().to_vec();
            self.character.set_open_joints(Vec::new());
        }
        self.dirty.editor = true;
        self.needs_frame = true;
    }

    /// One gesture owns the pointer: the last press wins.
    ///
    /// A press that may grab a controller cancels a camera gesture whose
    /// release never arrived, and a camera press cancels a drag that the press
    /// left armed, so a controller drag can never move the view as well. The
    /// two camera gestures cancel each other the same way: the button pressed
    /// last is the one the next move obeys.
    fn on_pointer_button(&mut self, button: PointerButton, pressed: bool) {
        // The cursor is where the press happened, so a camera gesture can move
        // from the very first drag: `last_cursor` is kept fresh by every hover,
        // and cleared only where the cursor may have jumped.
        match button {
            PointerButton::Secondary => {
                // The shot is the camera bone's; the orbit gesture is off while
                // it is on screen.
                if self.look_through {
                    return;
                }
                self.orbit = pressed;
                if pressed {
                    self.pan = false;
                    self.editor.interaction_mut().end_drag();
                }
            }
            PointerButton::Middle => {
                if self.look_through {
                    return;
                }
                self.pan = pressed;
                if pressed {
                    self.orbit = false;
                    self.editor.interaction_mut().end_drag();
                }
            }
            PointerButton::Primary => {
                self.press = if pressed { self.last_cursor } else { None };
                if pressed {
                    self.orbit = false;
                    self.pan = false;
                }
            }
        }
    }

    fn on_cursor_moved(&mut self, x: f32, y: f32) {
        let previous = self.last_cursor.replace((x, y));
        if self.scrub {
            // The vertical part of the drag moves the clip's time; sideways it
            // does nothing.
            if let Some((_, previous_y)) = previous {
                self.scrub_time(f64::from(y - previous_y));
            }
            return;
        }
        if !self.orbit && !self.pan {
            return;
        }
        let Some((previous_x, previous_y)) = previous else {
            return;
        };
        let (dx, dy) = (x - previous_x, y - previous_y);
        let moved = if self.pan {
            self.camera.pan(dx, dy, self.height)
        } else {
            self.camera.orbit(dx, dy)
        };
        if moved {
            self.dirty.camera = true;
        }
    }

    /// Move the clip's time by a vertical drag: `dy` pixels down is `dy` pixels'
    /// worth of time forward, kept inside the playback range.
    fn scrub_time(&mut self, dy: f64) {
        if !dy.is_finite() || dy == 0.0 {
            return;
        }
        let time = self.character.time() + dy * SCRUB_CODES_PER_PIXEL;
        let (start, end) = (self.playback.start, self.playback.end);
        self.character.set_time(if end > start {
            time.clamp(start, end)
        } else {
            time
        });
        self.dirty.pose = true;
        self.dirty.editor = true;
    }

    /// The `Space` key: holding it turns the pointer into a scrub of the clip's
    /// time, and a tap — pressed and released without a drag — plays or pauses.
    fn on_space_key(&mut self, pressed: bool) {
        if pressed {
            self.space = true;
            self.space_scrubbed = false;
            self.scrub = false;
            // The scrub owns the pointer from here: nothing else keeps moving.
            self.orbit = false;
            self.pan = false;
            self.editor.interaction_mut().orbiting = false;
            self.editor.interaction_mut().end_drag();
            return;
        }
        self.space = false;
        self.scrub = false;
        if !std::mem::take(&mut self.space_scrubbed) {
            self.toggle_playback(Instant::now());
        }
    }

    fn on_window_event(&mut self, event: &WindowEvent) {
        if let WindowEvent::ModifiersChanged(modifiers) = event {
            self.control = modifiers.state().control_key();
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && !event.repeat
            && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Space)
        {
            self.on_space_key(event.state == ElementState::Pressed);
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
            && let winit::keyboard::Key::Character(character) = &event.logical_key
            && character.eq_ignore_ascii_case("c")
        {
            self.toggle_curves();
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && let winit::keyboard::Key::Character(character) = &event.logical_key
            && character.eq_ignore_ascii_case("s")
            && self.control
        {
            // Saving writes layers; it changes nothing on screen, so it is not
            // allowed to make the window busy.
            if let Err(error) = self.character.save() {
                self.report("animation save", error);
            }
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
            && let winit::keyboard::Key::Character(character) = &event.logical_key
            && character.eq_ignore_ascii_case("v")
        {
            self.toggle_look_through();
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
            && let winit::keyboard::Key::Character(character) = &event.logical_key
            && character.eq_ignore_ascii_case("k")
        {
            self.create_camera_bone();
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
            && let winit::keyboard::Key::Character(character) = &event.logical_key
            && character.eq_ignore_ascii_case("b")
        {
            self.switch_edit_skeleton();
        }
        if let Some(input) = input_from_window_event(event) {
            self.on_input(input);
        }
        if matches!(
            event,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            }
        ) {
            self.pause_playback();
        }
    }
}

/// A diagnostic's kind and the prim it names, for grouping.
fn diagnostic_kind(diagnostic: &Diagnostic) -> (&'static str, Option<&str>) {
    match diagnostic {
        Diagnostic::MeshSkipped { path, .. } => ("MeshSkipped", Some(path)),
        Diagnostic::SkeletonSkipped { path, .. } => ("SkeletonSkipped", Some(path)),
        Diagnostic::SkeletonRepaired { path, .. } => ("SkeletonRepaired", Some(path)),
        Diagnostic::SkinningMethodUnsupported { path, .. } => {
            ("SkinningMethodUnsupported", Some(path))
        }
        Diagnostic::ClipSkipped { path, .. } => ("ClipSkipped", Some(path)),
        Diagnostic::ClipComponentLength { path, .. } => ("ClipComponentLength", Some(path)),
        Diagnostic::MeshNotSkinned { path } => ("MeshNotSkinned", Some(path)),
        Diagnostic::InfluenceTruncated { path, .. } => ("InfluenceTruncated", Some(path)),
        Diagnostic::NormalsComputed { path } => ("NormalsComputed", Some(path)),
        Diagnostic::BlendShapeNamesMismatch { mesh, .. } => ("BlendShapeNamesMismatch", Some(mesh)),
        Diagnostic::BlendShapeSkipped { mesh, .. } => ("BlendShapeSkipped", Some(mesh)),
        Diagnostic::BlendShapeChannelUnknown { mesh, .. } => {
            ("BlendShapeChannelUnknown", Some(mesh))
        }
        Diagnostic::BlendShapeInbetweens { path, .. } => ("BlendShapeInbetweens", Some(path)),
        Diagnostic::BlendShapeNormalsMissing { path, .. } => {
            ("BlendShapeNormalsMissing", Some(path))
        }
        Diagnostic::ClipChannelWeights { path, .. } => ("ClipChannelWeights", Some(path)),
        Diagnostic::JointSubsetRemapped { mesh, .. } => ("JointSubsetRemapped", Some(mesh)),
        Diagnostic::JointSubsetUnknown { mesh, .. } => ("JointSubsetUnknown", Some(mesh)),
        Diagnostic::GeomBindMissing { path } => ("GeomBindMissing", Some(path)),
        Diagnostic::SkeletonInferred { mesh, .. } => ("SkeletonInferred", Some(mesh)),
        Diagnostic::SkeletonWithoutClip { path } => ("SkeletonWithoutClip", Some(path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_editor::{Hit, PointId};
    use agent_renderer::{BufferId, Pass};
    use std::collections::BTreeSet;
    use std::time::Duration;

    fn fixture() -> AnimationApp {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        AnimationApp::new(path, false).unwrap()
    }

    /// Every buffer the skin renderer's graph names.
    fn skin_buffers(app: &AnimationApp) -> BTreeSet<BufferId> {
        app.skin
            .graph()
            .passes
            .iter()
            .filter_map(|pass| match pass {
                Pass::Draw(draw) => Some(draw),
                _ => None,
            })
            .flat_map(|draw| {
                draw.vertex_buffers
                    .iter()
                    .map(|binding| binding.buffer)
                    .chain(draw.index.iter().map(|index| index.buffer))
                    .chain(
                        draw.bind_groups
                            .iter()
                            .flat_map(|group| group.entries.iter().map(|entry| entry.buffer)),
                    )
            })
            .collect()
    }

    fn versions(app: &AnimationApp, ids: &BTreeSet<BufferId>) -> BTreeMap<BufferId, u64> {
        ids.iter()
            .map(|id| (*id, app.resources.buffer(*id).unwrap().version))
            .collect()
    }

    /// The per-skeleton uniform the first draw names in bind group 0.
    fn pose_uniform(app: &AnimationApp) -> BufferId {
        app.skin
            .graph()
            .passes
            .iter()
            .find_map(|pass| match pass {
                Pass::Draw(draw) => Some(draw.bind_groups[0].entries[0].buffer),
                _ => None,
            })
            .expect("the fixture draws at least one mesh")
    }

    #[test]
    fn editor_and_skin_resources_survive_multiple_frames() {
        let mut app = fixture();
        for _ in 0..3 {
            app.prepare_frame();
            app.graph.validate(&app.resources).unwrap();
        }
    }

    #[test]
    fn an_idle_app_asks_for_no_redraw() {
        let mut app = fixture();
        assert!(
            app.wants_redraw(),
            "the first frame has everything to upload"
        );
        app.prepare_frame();
        assert_eq!(app.dirty, Dirty::default());
        assert!(
            !app.wants_redraw(),
            "nothing dirty, nothing playing, no pick waiting: the window idles"
        );
    }

    #[test]
    fn playback_follows_the_wall_clock_not_the_frame_rate() {
        let mut app = fixture();
        app.prepare_frame();
        // A range wide enough that nothing wraps during the test.
        app.set_playback_range(0.0, 1000.0);
        app.character.set_time(0.0);

        let start = Instant::now();
        app.begin_playback(start);
        assert!(app.wants_redraw(), "playback keeps asking for frames");
        app.playback_tick(start + Duration::from_secs(2));
        let one_step = app.character.time();
        assert!(
            (one_step - 2.0).abs() < 1.0e-6,
            "two seconds of wall clock is two seconds of clip, got {one_step}"
        );

        // The same two seconds delivered as 120 frames of 1/60 s land on the
        // same time: the frame rate cannot change the animation's speed.
        app.character.set_time(0.0);
        app.begin_playback(start);
        for frame in 1..=120 {
            app.playback_tick(start + Duration::from_secs_f64(frame as f64 / 60.0));
        }
        let stepped = app.character.time();
        assert!(
            (stepped - one_step).abs() < 1.0e-9,
            "120 frames landed at {stepped}, one step at {one_step}"
        );
    }

    #[test]
    fn playback_wraps_at_the_end_of_its_range() {
        let mut app = fixture();
        app.set_playback_range(1.0, 3.0);
        assert!((app.playback.wrap(1.5) - 1.5).abs() < 1.0e-9);
        assert!(
            (app.playback.wrap(3.5) - 1.5).abs() < 1.0e-9,
            "wraps twice the span"
        );
        app.set_looping(false);
        assert!(
            (app.playback.wrap(9.0) - 3.0).abs() < 1.0e-9,
            "clamps instead"
        );
        // Nothing to wrap over leaves the time alone.
        app.set_playback_range(2.0, 2.0);
        assert!((app.playback.wrap(7.0) - 7.0).abs() < 1.0e-9);
    }

    #[test]
    fn the_playback_range_defaults_to_the_clip() {
        let app = fixture();
        let clip = app
            .character
            .clip()
            .and_then(|path| app.character.clips().iter().find(|clip| clip.path == path));
        let (start, end) = app.playback_range();
        match clip {
            Some(clip) => {
                // What the stage plays, which is its keys' range when it names
                // no range of its own.
                let (first, last) = clip.playback_range().unwrap_or((0.0, 0.0));
                assert_eq!(start, first);
                assert_eq!(end, last);
                assert!(end >= start);
                assert!(app.is_looping());
            }
            None => assert_eq!((start, end), (0.0, 0.0)),
        }
    }

    #[test]
    fn holding_space_turns_a_drag_into_a_scrub() {
        let mut app = fixture();
        app.prepare_frame();
        app.set_playback_range(0.0, 129.0);
        app.character.set_time(1.0);
        app.on_space_key(true);
        assert!(!app.is_playing(), "the key has not toggled anything yet");

        // Down 40 pixels at a quarter of a time code a pixel.
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        assert!(
            app.editor.interaction().dragging.is_none(),
            "space and a press scrub; they do not pick a controller"
        );
        app.on_input(InputEvent::CursorMoved { x: 10.0, y: 10.0 });
        app.on_input(InputEvent::CursorMoved { x: 12.0, y: 50.0 });
        let time = app.character.time();
        assert!((time - 11.0).abs() < 1.0e-6, "{time}");
        assert!(app.dirty.pose && app.dirty.editor, "the pose changed");
        assert!(!app.is_playing(), "a scrub pauses the clock");

        // The release and the key end the gesture; it was a scrub and not a
        // tap, so playback stays paused.
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: false,
        });
        app.on_space_key(false);
        assert!(!app.is_playing());
    }

    /// `K` grows a camera bone from the current view and edits it; `V` previews
    /// the shot through the bone (refusing the orbit gesture meanwhile); `B`
    /// switches back to the character; and the bone survives a save and reopen.
    #[test]
    fn a_camera_bone_is_added_previewed_and_kept() {
        let directory = std::env::temp_dir().join(format!(
            "agent-animation-host-camera-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let asset = directory.join("skin_character.usda");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        std::fs::copy(&source, &asset).unwrap();
        let mut app = AnimationApp::new(&asset, false).unwrap();
        app.prepare_frame();
        assert!(app.character.camera_bone().is_none());

        // K adds the bone, seeded from this view, and edits it.
        app.create_camera_bone();
        app.prepare_frame();
        assert!(app.character.camera_bone().is_some());
        assert!(app.character.editing_camera());
        assert!(!app.look_through);
        let seeded = app.shot_view_projection();

        // Move the orbit camera away, so the shot (the bone's) and the orbit
        // view are no longer the same picture.
        app.camera.orbit(200.0, 50.0);
        let orbit_now = app.camera.view_projection(app.width, app.height);
        let differs = |a: Mat4, b: Mat4| {
            a.to_cols_array()
                .iter()
                .zip(b.to_cols_array())
                .any(|(a, b)| (a - b).abs() > 1.0e-4)
        };
        assert!(differs(seeded, orbit_now));

        // V previews the bone's shot, not the moved orbit; the orbit gesture is
        // refused while the shot is on screen.
        app.toggle_look_through();
        assert!(app.look_through);
        let shot = app.shot_view_projection();
        assert!(differs(shot, orbit_now), "the preview is the bone's view");
        assert!(!differs(shot, seeded), "the bone still looks where it was seeded");
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Secondary,
            pressed: true,
        });
        assert!(!app.orbit, "the orbit gesture is off during the preview");
        app.toggle_look_through();
        assert!(!app.look_through);

        // B switches back to the character.
        app.switch_edit_skeleton();
        app.prepare_frame();
        assert!(!app.character.editing_camera());

        // The bone survives a save and reopen.
        app.character.save().unwrap();
        let reopened = AnimationApp::new(&asset, false).unwrap();
        assert!(reopened.character.camera_bone().is_some());

        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_tap_of_space_still_plays_and_pauses() {
        let mut app = fixture();
        app.on_space_key(true);
        app.on_space_key(false);
        assert!(app.is_playing(), "a tap starts playback");
        app.on_space_key(true);
        app.on_space_key(false);
        assert!(!app.is_playing(), "and a second tap stops it");
    }

    #[test]
    fn a_scrub_stops_at_the_ends_of_the_clip() {
        let mut app = fixture();
        app.set_playback_range(0.0, 10.0);
        app.on_space_key(true);
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        app.on_input(InputEvent::CursorMoved { x: 0.0, y: 0.0 });
        app.on_input(InputEvent::CursorMoved {
            x: 0.0,
            y: 10_000.0,
        });
        assert!((app.character.time() - 10.0).abs() < 1.0e-9);
        app.on_input(InputEvent::CursorMoved {
            x: 0.0,
            y: -10_000.0,
        });
        assert!(app.character.time().abs() < 1.0e-9);
    }

    #[test]
    fn a_camera_move_only_rewrites_the_pose() {
        let mut app = fixture();
        app.prepare_frame();
        app.prepare_frame();
        let buffers = skin_buffers(&app);
        assert!(!buffers.is_empty());
        let before = versions(&app, &buffers);
        let uniform = pose_uniform(&app);
        let revision = app.resources.buffer(uniform).unwrap().revision;

        app.on_input(InputEvent::Wheel { lines: 2.0 });
        assert_eq!(
            app.dirty,
            Dirty {
                camera: true,
                ..Dirty::default()
            },
            "the wheel moves the camera and nothing else"
        );
        assert!(app.wants_redraw());

        app.prepare_frame();
        assert_eq!(app.dirty, Dirty::default());
        assert_eq!(
            before,
            versions(&app, &buffers),
            "a camera move must not re-upload the skin"
        );
        assert!(
            app.resources.buffer(uniform).unwrap().revision > revision,
            "but it must rewrite the pose uniform"
        );
    }

    #[test]
    fn a_new_size_resyncs_but_a_repaint_does_not() {
        let mut app = fixture();
        app.prepare_frame();
        let buffers = skin_buffers(&app);
        let before = versions(&app, &buffers);

        app.on_resize(320, 200).unwrap();
        assert!(app.dirty.structure, "a resize re-syncs");
        assert!(app.wants_redraw());
        app.prepare_frame();
        assert_ne!(
            before,
            versions(&app, &buffers),
            "the depth target and the graph follow the new size"
        );
        assert_eq!(app.skin_size, Some((320, 200)));
        assert!(!app.wants_redraw(), "and then the window idles again");
    }

    fn right_button(app: &mut AnimationApp, pressed: bool) {
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Secondary,
            pressed,
        });
    }

    fn middle_button(app: &mut AnimationApp, pressed: bool) {
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Middle,
            pressed,
        });
    }

    fn move_to(app: &mut AnimationApp, x: f32, y: f32) {
        app.on_input(InputEvent::CursorMoved { x, y });
    }

    /// Where `point` lands on the viewport, in pixels — the host's own
    /// projection, the same one the smoke pick uses.
    fn screen_position(
        view: agent_editor::View,
        point: Vec3,
        width: u32,
        height: u32,
    ) -> (f32, f32) {
        let clip = Mat4::from_cols_array(&view.view_projection) * point.extend(1.0);
        (
            (clip.x / clip.w * 0.5 + 0.5) * width as f32,
            (0.5 - clip.y / clip.w * 0.5) * height as f32,
        )
    }

    #[test]
    fn a_wheel_line_scales_the_distance() {
        // The exponent takes the same step at any distance, so the same gesture
        // covers the same proportion of the way near and far — and never
        // crawls to nothing.
        let mut app = fixture();
        app.camera.log_distance = 2.0f32.ln();
        app.on_input(InputEvent::Wheel { lines: 1.0 });
        let near = app.camera.distance() / 2.0;
        app.camera.log_distance = 200.0f32.ln();
        app.on_input(InputEvent::Wheel { lines: 1.0 });
        let far = app.camera.distance() / 200.0;
        assert!(
            (near - far).abs() < 1.0e-5,
            "one line is one factor at any distance: {near} vs {far}"
        );
        assert!(near < 1.0, "a line towards the model dollies in: {near}");
    }

    #[test]
    fn a_notch_out_undoes_a_notch_in() {
        let mut app = fixture();
        let start = app.camera.log_distance;
        app.on_input(InputEvent::Wheel { lines: 1.0 });
        app.on_input(InputEvent::Wheel { lines: -1.0 });
        assert!(
            (app.camera.log_distance - start).abs() < 1.0e-6,
            "the wheel adds to an exponent, so the two notches cancel: {} vs {start}",
            app.camera.log_distance
        );
    }

    #[test]
    fn zooming_in_and_out_is_reversible() {
        let mut app = fixture();
        let start = app.camera.distance();
        for _ in 0..10 {
            app.on_input(InputEvent::Wheel { lines: 1.0 });
        }
        assert!(app.camera.distance() < start);
        for _ in 0..10 {
            app.on_input(InputEvent::Wheel { lines: -1.0 });
        }
        assert!(
            (app.camera.distance() - start).abs() < 1.0e-3,
            "ten lines out undo ten lines in, got {}",
            app.camera.distance()
        );
    }

    #[test]
    fn a_far_framed_camera_can_still_pull_back() {
        // The reported bug: a character big enough to frame itself past the old
        // fixed 30-metre clamp had its distance snapped to 30 by the first notch
        // and could then never be zoomed out again.
        let mut app = fixture();
        app.camera.log_distance = 60.0f32.ln();
        app.on_input(InputEvent::Wheel { lines: 1.0 });
        assert!(
            (app.camera.distance() - 60.0).abs() < 10.0,
            "one notch is one step, not a jump to a clamp: {}",
            app.camera.distance()
        );
        for _ in 0..4 {
            app.on_input(InputEvent::Wheel { lines: 1.0 });
        }
        for _ in 0..6 {
            app.on_input(InputEvent::Wheel { lines: -1.0 });
        }
        assert!(
            app.camera.distance() > 60.0,
            "the camera pulls back past where it started: {}",
            app.camera.distance()
        );
    }

    #[test]
    fn the_distance_stays_finite_and_positive() {
        let mut app = fixture();
        for _ in 0..500 {
            app.on_input(InputEvent::Wheel { lines: 3.0 });
        }
        assert_eq!(
            app.camera.log_distance,
            MIN_LOG_DISTANCE,
            "the dolly stops at the near plane, a little under {}",
            MIN_LOG_DISTANCE.exp()
        );
        assert!(app.camera.distance() > 0.0 && app.camera.distance().is_finite());
        for _ in 0..500 {
            app.on_input(InputEvent::Wheel { lines: -3.0 });
        }
        assert_eq!(app.camera.log_distance, MAX_LOG_DISTANCE);
        assert!(app.camera.distance().is_finite());
        // Nonsense from a device must not poison the camera for good.
        app.on_input(InputEvent::Wheel { lines: f32::NAN });
        assert!(app.camera.log_distance.is_finite());
    }

    #[test]
    fn orbiting_needs_the_secondary_button_held() {
        let mut app = fixture();
        let (yaw, pitch) = (app.camera.yaw, app.camera.pitch);
        move_to(&mut app, 100.0, 100.0);
        assert_eq!(
            (app.camera.yaw, app.camera.pitch),
            (yaw, pitch),
            "a move with no button turns nothing"
        );

        right_button(&mut app, true);
        move_to(&mut app, 120.0, 90.0);
        let orbited = (app.camera.yaw, app.camera.pitch);
        assert!(orbited != (yaw, pitch), "a held secondary button orbits");

        right_button(&mut app, false);
        move_to(&mut app, 300.0, 60.0);
        assert_eq!(
            (app.camera.yaw, app.camera.pitch),
            orbited,
            "and the release ends it"
        );
    }

    #[test]
    fn panning_needs_the_middle_button_held() {
        let mut app = fixture();
        let start = app.camera.target;
        let framing = (app.camera.yaw, app.camera.pitch, app.camera.distance());
        move_to(&mut app, 100.0, 100.0);
        assert_eq!(
            app.camera.target, start,
            "a move with no button slides nothing"
        );

        middle_button(&mut app, true);
        assert!(
            app.editor().interaction().orbiting,
            "the editor mirrors the pan, so it picks and drags nothing meanwhile"
        );
        move_to(&mut app, 140.0, 100.0);
        let slid = app.camera.target;
        assert!(slid != start, "a held middle button pans: {slid:?}");

        middle_button(&mut app, false);
        move_to(&mut app, 400.0, 320.0);
        assert_eq!(app.camera.target, slid, "and the release ends it");
        assert_eq!(
            (app.camera.yaw, app.camera.pitch, app.camera.distance()),
            framing,
            "a pan turns and dollies nothing"
        );
    }

    #[test]
    fn a_pan_keeps_the_picture_under_the_cursor_under_it() {
        // The pan is measured at the target's depth, so a point in the target's
        // own plane moves exactly as many pixels as the drag — the model follows
        // the cursor rather than veering off at a rate of its own.
        let mut app = fixture();
        let (right, up) = app.camera.screen_axes();
        let point = app.camera.target + right * 3.0 + up * 1.0;
        let before = screen_position(app.view(), point, app.width, app.height);

        middle_button(&mut app, true);
        move_to(&mut app, 100.0, 100.0);
        move_to(&mut app, 120.0, 85.0);
        let after = screen_position(app.view(), point, app.width, app.height);

        assert!(
            (after.0 - before.0 - 20.0).abs() < 0.01,
            "40 px of drag is 40 px of picture: {} -> {}",
            before.0,
            after.0
        );
        assert!(
            (after.1 - before.1 + 15.0).abs() < 0.01,
            "and up is up: {} -> {}",
            before.1,
            after.1
        );
    }

    #[test]
    fn the_last_press_owns_the_pointer() {
        let mut app = fixture();
        let key = open_key_point(&mut app, 0);
        move_to(&mut app, 480.0, 360.0);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(key)));
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        assert_eq!(app.editor().interaction().dragging, Some(key));

        // A middle press takes the pointer from the drag, so the view slides
        // without the controller moving too.
        middle_button(&mut app, true);
        assert_eq!(
            app.editor().interaction().dragging,
            None,
            "the pan takes the pointer from the drag"
        );
        let target = app.camera.target;
        move_to(&mut app, 500.0, 380.0);
        assert!(app.camera.target != target, "and slides the view");

        // A middle press whose release was lost, then a controller press: the
        // drag owns the pointer again and the view stops sliding.
        let target = app.camera.target;
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        move_to(&mut app, 560.0, 300.0);
        assert_eq!(app.camera.target, target, "the drag owns the pointer");
        assert!(
            !app.editor().interaction().orbiting,
            "and the editor neither skips the drag nor slides the view"
        );
    }

    #[test]
    fn dragging_a_controller_does_not_turn_the_camera() {
        let mut app = fixture();
        let key = open_key_point(&mut app, 0);
        move_to(&mut app, 480.0, 360.0);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(key)));
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        assert_eq!(
            app.editor().interaction().dragging,
            Some(key),
            "the press grabbed the controller"
        );
        let camera = (app.camera.yaw, app.camera.pitch, app.camera.distance());
        move_to(&mut app, 520.0, 380.0);
        assert_eq!(
            (app.camera.yaw, app.camera.pitch, app.camera.distance()),
            camera,
            "a controller drag moves the controller, not the view"
        );
    }

    #[test]
    fn a_controller_press_ends_an_orbit_whose_release_was_lost() {
        // A right press whose release never arrived used to leave the camera
        // orbiting for the rest of the session: the next controller drag turned
        // the view as well, which is the weird part of the report.
        let mut app = fixture();
        let key = open_key_point(&mut app, 0);
        right_button(&mut app, true);
        move_to(&mut app, 100.0, 100.0);
        move_to(&mut app, 130.0, 120.0);

        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(key)));
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed: true,
        });
        let camera = (app.camera.yaw, app.camera.pitch);
        move_to(&mut app, 160.0, 140.0);
        assert_eq!(
            (app.camera.yaw, app.camera.pitch),
            camera,
            "the drag owns the pointer"
        );
        assert!(
            !app.editor().interaction().orbiting,
            "and the editor neither orbits nor skips the drag"
        );
    }

    /// The world size of one pixel in `view`, measured by the editor's own
    /// camera rather than by the host's formula.
    fn world_per_pixel(view: agent_editor::View, point: Vec3) -> f32 {
        use agent_editor::CameraMath;
        let camera = agent_editor::ViewCamera::from_view(view);
        let depth = camera.depth_of(point);
        camera
            .screen_delta_to_world(1.0, 0.0, depth, view.height)
            .length()
    }

    /// The longest gizmo segment the editor would draw, in pixels.
    fn longest_gizmo_segment(app: &mut AnimationApp) -> f32 {
        let view = app.view();
        let projection = Mat4::from_cols_array(&view.view_projection);
        let frame = app.editor_mut().layer_frame(view);
        let bytes = frame
            .buffers
            .first()
            .expect("the gizmo geometry is uploaded")
            .bytes
            .clone();
        let mut longest = 0.0f32;
        for vertex in bytes
            .as_chunks::<{ agent_editor::VERTEX_STRIDE }>()
            .0
            .iter()
            .step_by(6)
        {
            let float = |at: usize| {
                f32::from_le_bytes([
                    vertex[at * 4],
                    vertex[at * 4 + 1],
                    vertex[at * 4 + 2],
                    vertex[at * 4 + 3],
                ])
            };
            // A vertex is position, colour, pick id, the segment's other end,
            // size, corner, kind — the other end starts at the 11th float, and
            // a round shape's two ends are its own centre, so it is no segment.
            let a = Vec3::new(float(0), float(1), float(2));
            let b = Vec3::new(float(11), float(12), float(13));
            longest = longest.max(pixels(projection, view.width, view.height, a, b));
        }
        longest
    }

    fn pixels(projection: Mat4, width: u32, height: u32, a: Vec3, b: Vec3) -> f32 {
        let project = |point: Vec3| {
            let clip = projection * point.extend(1.0);
            let w = clip.w.abs().max(1.0e-6);
            Vec3::new(
                (clip.x / w * 0.5 + 0.5) * width as f32,
                (0.5 - clip.y / w * 0.5) * height as f32,
                0.0,
            )
        };
        project(a).distance(project(b))
    }

    #[test]
    fn the_camera_gizmo_keeps_its_size_on_screen() {
        // The rig is 110 units tall and frames at about 200 out; a world-sized
        // arrow meant for a two-metre character came out five pixels long.
        let mut app = fixture();
        for distance in [2.0f32, 20.0, 196.886] {
            app.camera.log_distance = distance.ln();
            let style = app.gizmo_style();
            let view = app.view();
            let arrow_px = style.arrow_length / world_per_pixel(view, app.camera.target);
            assert!(
                (arrow_px - 62.0).abs() < 2.0,
                "at {distance} units the arrow is {arrow_px} px"
            );
        }
    }

    #[test]
    fn the_gizmo_is_drawn_where_it_can_be_seen() {
        let mut app = fixture();
        app.camera.log_distance = 196.886f32.ln();
        // A key point on its rotation: the arrow the host sizes in pixels.
        let key = open_key_point(&mut app, 0);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(key)));
        app.on_input(InputEvent::Key {
            key: agent_editor::Key::Tab,
            pressed: true,
        });

        app.editor_mut().set_style(GizmoStyle::default());
        let authored = longest_gizmo_segment(&mut app);
        let style = app.gizmo_style();
        app.editor_mut().set_style(style);
        let scaled = longest_gizmo_segment(&mut app);

        assert!(
            authored < 8.0,
            "the default's world-sized arrow is a few pixels: {authored}"
        );
        assert!(
            scaled > 40.0,
            "and the host's arrow is a line you can see: {scaled}"
        );
    }

    #[test]
    fn the_app_says_which_axis_rules_it_is_using() {
        // The sidecar beside the asset, the summary line, and the per-joint
        // table `--trace-axes` prints.
        let app = AnimationApp::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/HumanFemale.walk.usdc"),
            false,
        )
        .expect("open the rig");
        let summary = app.axis_summary();
        println!("{summary}");
        for line in app.axis_table().iter().take(4) {
            println!("  {line}");
        }
        assert!(
            summary.contains("HumanFemale.walk.axes.json") && summary.contains("3 joint overrides"),
            "{summary}"
        );
        let table = app.axis_table();
        assert!(table.len() > 60, "one line per joint, got {}", table.len());
        let line = |name: &str| {
            table
                .iter()
                .find(|line| line.starts_with(name))
                .unwrap_or_else(|| panic!("no line for {name}"))
                .clone()
        };
        let head = line("Hips/Torso/Chest/UpChest/Neck/Head ");
        assert!(head.contains("parent"), "{head}");
        assert!(line("Hips/Torso/Chest/UpChest/LShldr ").contains("child"));
    }

    #[test]
    fn a_lost_focus_ends_the_orbit() {
        let mut app = fixture();
        right_button(&mut app, true);
        move_to(&mut app, 10.0, 10.0);
        move_to(&mut app, 30.0, 30.0);
        app.on_input(InputEvent::FocusLost);
        let camera = (app.camera.yaw, app.camera.pitch);
        move_to(&mut app, 300.0, 300.0);
        assert_eq!(
            (app.camera.yaw, app.camera.pitch),
            camera,
            "a window that lost the release must not keep turning"
        );
    }

    #[test]
    fn a_lost_focus_ends_the_pan() {
        let mut app = fixture();
        middle_button(&mut app, true);
        move_to(&mut app, 10.0, 10.0);
        move_to(&mut app, 30.0, 30.0);
        app.on_input(InputEvent::FocusLost);
        let target = app.camera.target;
        move_to(&mut app, 300.0, 300.0);
        assert_eq!(
            app.camera.target, target,
            "a window that lost the release must not keep sliding"
        );
    }

    fn primary(app: &mut AnimationApp, pressed: bool) {
        app.on_input(InputEvent::PointerButton {
            button: PointerButton::Primary,
            pressed,
        });
    }

    /// Opens one joint's switch and hands back the point of its first key: the
    /// handle the curve offers, and the only thing a drag can move.
    fn open_key_point(app: &mut AnimationApp, joint: usize) -> PointId {
        app.prepare_frame();
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(PointId::new(joint as u32 + 1))));
        primary(app, true);
        primary(app, false);
        app.prepare_frame();
        assert_eq!(app.character().open_joints(), [joint], "the switch opened");
        app.character()
            .curves()
            .first()
            .and_then(|curves| curves.nodes.first())
            .map(|node| node.point.id)
            .expect("a key point")
    }

    /// The fixture's two joints: the root, and a bone one unit along +Z.
    fn joint_groups(app: &AnimationApp) -> usize {
        point_count(app.editor())
    }

    #[test]
    fn a_switch_click_puts_a_joints_curves_and_every_key_point_on_screen() {
        let mut app = fixture();
        app.prepare_frame();
        let root = app.editor().root().map(|root| root.id).unwrap();
        let bone = PointId::new(2);
        assert!(app.character().open_joints().is_empty());
        assert_eq!(app.curves.segment_count(), 0);
        assert_eq!(joint_groups(&app), 2, "the two joints, and no key points");

        // Hovering is not enough: a cursor on its way to a node crosses other
        // joints, and must not take the nodes away.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(root)));
        move_to(&mut app, 480.0, 360.0);
        assert!(app.character().open_joints().is_empty());

        // A press on the root's switch puts its points on screen.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(root)));
        primary(&mut app, true);
        primary(&mut app, false);
        assert!(app.dirty.editor, "the tree and the curves are rebuilt");
        app.prepare_frame();
        assert_eq!(
            app.character().open_joints(),
            [0],
            "the refresh read the switch"
        );
        // The root is keyed at 0 and 10 in both components: two key points,
        // three curves sampled in eight steps each (the root does not turn, so
        // neither its stick nor its twist travels), and a stick and a twist
        // line for each of the two rotation keys.
        assert_eq!(app.curves.segment_count(), 8 + 8 + 8 + 2 * 2);
        let curves = app.character().curves_of(0).expect("the root's curves");
        assert_eq!(curves.nodes.len(), 2);
        assert_eq!(curves.markers.len(), 2);
        assert_eq!(joint_groups(&app), 2 + 2, "two joints and two key points");
        assert!(
            app.editor()
                .groups()
                .iter()
                .find(|group| group.id == root)
                .is_some_and(|group| group.open),
            "and the switch says so"
        );

        // Hovering the other joint still does not switch; its switch does, and
        // it comes on beside the root's — a switch is its own.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(bone)));
        move_to(&mut app, 500.0, 300.0);
        assert_eq!(app.character().open_joints(), [0]);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(bone)));
        primary(&mut app, true);
        primary(&mut app, false);
        app.prepare_frame();
        assert_eq!(
            app.character().open_joints(),
            [0, 1],
            "the bone's switch came on beside the root's"
        );
        assert_eq!(joint_groups(&app), 2 + 2 + 2, "both joints' key points");
        assert!(
            app.editor()
                .groups()
                .iter()
                .find(|group| group.id == root)
                .is_some_and(|group| group.open),
            "and the root's switch is still on"
        );
        let curves = app.character().curves_of(1).expect("the bone's curves");
        for node in &curves.nodes {
            assert!(
                app.editor().find_point(node.point.id).is_some(),
                "every key point is a point the editor can pick"
            );
        }
    }

    #[test]
    fn the_rotation_curve_rides_the_stick_the_gizmo_draws() {
        let mut app = fixture();
        app.prepare_frame();
        // One number for the arrow and for the curve that rides it.
        assert_eq!(
            app.character().arrow_length(),
            app.gizmo_style().arrow_length
        );
        assert_eq!(app.character().dial_radius(), app.gizmo_style().dial_radius);

        // The arrow is sized in pixels, so dollying out lengthens it in the
        // world — and the curve is drawn on the longer stick, per the next
        // frame. A wheel line towards the model is `lines: 1`.
        let arrow = app.character().arrow_length();
        app.on_input(InputEvent::Wheel { lines: -6.0 });
        app.prepare_frame();
        let farther = app.character().arrow_length();
        assert!(
            farther > arrow,
            "a step out lengthens the arrow: {farther} vs {arrow}"
        );
        assert_eq!(farther, app.gizmo_style().arrow_length);
    }

    #[test]
    fn a_click_opens_a_switch_and_edits_nothing() {
        let mut app = fixture();
        app.prepare_frame();
        let root = app.editor().root().map(|root| root.id).unwrap();
        let before = app.character().scene().clips[0].tracks[0].clone();
        let moved = |app: &AnimationApp| {
            let track = &app.character().scene().clips[0].tracks[0];
            track.translations != before.translations || track.rotations != before.rotations
        };

        // The joint is its switch: pressing it hard enough to be a drag grabs
        // nothing and writes nothing.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(root)));
        move_to(&mut app, 480.0, 360.0);
        primary(&mut app, true);
        move_to(&mut app, 486.0, 360.0);
        primary(&mut app, false);
        assert!(!moved(&app), "a joint writes no key at the current time");
        assert!(!app.character().is_dirty());

        // A hand is never still: the cursor wanders two pixels between the
        // press on the switch and the release.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(root)));
        move_to(&mut app, 480.0, 360.0);
        primary(&mut app, true);
        move_to(&mut app, 482.0, 361.0);
        primary(&mut app, false);
        app.prepare_frame();
        assert_eq!(app.character().open_joints(), [0], "the click opened it");
        assert!(!moved(&app), "and the click itself wrote nothing");
        assert!(!app.character().is_dirty(), "no key was authored");
    }

    #[test]
    fn dragging_a_time_control_points_clock_retimes_the_curve_and_no_key() {
        let mut app = fixture();
        app.prepare_frame();
        let bone = PointId::new(2);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(bone)));
        primary(&mut app, true);
        primary(&mut app, false);
        app.prepare_frame();
        // The switch's second group of points: the time curves' control
        // points. A press on nothing asks the app to rebuild its groups, and
        // the switch stays on the group it was turned to.
        app.editor_mut()
            .groups_mut()
            .iter_mut()
            .find(|group| group.id == bone)
            .expect("the bone's group")
            .current = agent_editor::Index::new(1);
        app.editor_mut().interaction_mut().set_snapped(None);
        primary(&mut app, true);
        primary(&mut app, false);
        app.prepare_frame();
        let visible = app
            .editor()
            .groups()
            .iter()
            .find(|group| group.id == bone)
            .map(|group| group.visible().len())
            .unwrap_or(0);
        assert_eq!(
            visible, 4,
            "two translation and two rotation control points"
        );

        // The translation's second control point, at t = 10, on its clock.
        let node =
            agent_animation::time_point_id(1, agent_animation::TimeComponent::Translation, 1)
                .expect("a time id");
        let keys = |app: &AnimationApp| {
            app.character()
                .time_curves(1)
                .expect("the bone's time curves")
                .translation
                .keys
                .clone()
        };
        assert_eq!(
            keys(&app),
            vec![
                agent_animation::TimeKey {
                    time: 0.0,
                    parameter: 0.0
                },
                agent_animation::TimeKey {
                    time: 10.0,
                    parameter: 10.0
                }
            ]
        );
        app.editor_mut()
            .find_point_mut(node)
            .expect("the control point")
            .current_controller = agent_editor::Index::new(1);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(node)));
        move_to(&mut app, 480.0, 360.0);
        primary(&mut app, true);
        assert_eq!(app.editor().interaction().dragging, Some(node));
        // 24 pixels down is a tenth of the 240-pixel sweep, and so a tenth of
        // the ten time codes the clock is drawn over.
        move_to(&mut app, 480.0, 384.0);
        primary(&mut app, false);

        let after = keys(&app);
        assert!((after[1].time - 9.0).abs() < 1.0e-4, "{:?}", after[1]);
        assert_eq!(
            after[1].parameter, 10.0,
            "the clock is the time, not the parameter"
        );
        assert_eq!(after[0], keys(&app)[0], "and it is the only one that moved");
        // The clip's own keys are what they were: a time curve is a layer on
        // the curve, not an edit of it.
        assert_eq!(
            app.character().scene().clips[0].tracks[1]
                .translations
                .times,
            vec![0.0, 10.0]
        );
        // The curve as remapped is on screen beside the authored one — here
        // the bone does not move, so it is the same place, drawn twice.
        let curves = app.character().curves_of(1).expect("the bone's curves");
        assert!(!curves.remapped_translation.points.is_empty());
        assert!(curves.remapped_rotation.points.is_empty());
    }

    #[test]
    fn c_takes_the_curves_off_and_brings_them_back() {
        let mut app = fixture();
        app.prepare_frame();
        let bone = PointId::new(2);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(bone)));
        primary(&mut app, true);
        primary(&mut app, false);
        app.prepare_frame();
        // The bone's translation curve is sampled in eight steps; its stick
        // turns a quarter of the way round, which takes sixteen, for the swing
        // and the twist trail both; and each of its two rotation keys has a
        // stick and a twist line.
        assert_eq!(app.curves.segment_count(), 8 + 16 + 16 + 2 * 2);

        app.toggle_curves();
        assert!(app.character().open_joints().is_empty());
        app.prepare_frame();
        assert_eq!(app.curves.segment_count(), 0);
        assert_eq!(joint_groups(&app), 2, "the nodes went with the curves");

        // Off means off until something asks: a press on the joint itself is a
        // drag, not a switch, and puts nothing back.
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(bone)));
        primary(&mut app, true);
        primary(&mut app, false);
        assert!(app.character().open_joints().is_empty());

        // And back on: the joint that was there.
        app.toggle_curves();
        assert_eq!(app.character().open_joints(), [1]);
        app.prepare_frame();
        assert_eq!(joint_groups(&app), 2 + 2, "its two key points come back");
    }

    #[test]
    fn dragging_a_node_keys_the_nodes_time_and_not_the_current_one() {
        let mut app = fixture();
        app.prepare_frame();
        let bone = PointId::new(2);
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Switch(bone)));
        primary(&mut app, true);
        primary(&mut app, false);
        app.prepare_frame();
        // The bone's second key time, at t = 10; the clip is at t = 0.
        let node = agent_animation::node_point_id(1, 1).expect("a key id");
        let before = app.character().scene().clips[0].tracks[1].clone();
        assert_eq!(before.translations.times, vec![0.0, 10.0]);

        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(node)));
        move_to(&mut app, 480.0, 360.0);
        primary(&mut app, true);
        assert_eq!(app.editor().interaction().dragging, Some(node));
        move_to(&mut app, 520.0, 380.0);
        primary(&mut app, false);

        let track = &app.character().scene().clips[0].tracks[1];
        assert_ne!(
            track.translations.values[1], before.translations.values[1],
            "the key the node sits on moved"
        );
        assert_eq!(
            track.translations.values[0], before.translations.values[0],
            "the key at the current time did not"
        );
        assert_eq!(track.translations.times, before.translations.times);
        assert_eq!(
            track.rotations, before.rotations,
            "and no rotation key moved"
        );
        // The node is where the key now puts it, so the next frame draws it there.
        let curves = app.character().curves_of(1).expect("the bone's curves");
        let at_key = app
            .character()
            .scene()
            .joint_world(0, 1, 10.0)
            .expect("the bone")
            .w_axis
            .truncate();
        assert!((curves.nodes[1].position - at_key).length() < 1.0e-5);
    }
}

fn frame_skeleton(
    camera: &mut Camera,
    evaluation: &agent_animation::Evaluation,
    camera_bone: Option<usize>,
) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut count = 0usize;
    for (index, skeleton) in evaluation.skeletons.iter().enumerate() {
        // The camera bone is the viewpoint, not part of the motion framed: a
        // camera far down a track would otherwise stretch the bounds to itself.
        if Some(index) == camera_bone {
            continue;
        }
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
    // The exponent, so the framed view is inside the dolly's own range.
    camera.log_distance = (radius / (std::f32::consts::FRAC_PI_4 * 0.5).tan() * 1.2)
        .max(2.0)
        .ln()
        .clamp(MIN_LOG_DISTANCE, MAX_LOG_DISTANCE);
}

/// Every point in the tree, the ones inside an open group's switch included:
/// a key point is drawn only while the joint that holds it has its switch on.
/// Every editor point on screen: the tree's, and the points the open groups
/// show. A group's points are not the tree's children — the group holds them.
fn point_count(editor: &Editor) -> usize {
    let tree = editor
        .root()
        .map(|point| 1 + point.children.iter().map(count_point).sum::<usize>())
        .unwrap_or(0);
    let held: usize = editor
        .groups()
        .iter()
        .map(|group| group.visible().iter().map(count_point).sum::<usize>())
        .sum();
    tree + held
}

fn count_point(point: &agent_editor::Point) -> usize {
    1 + point.children.iter().map(count_point).sum::<usize>()
}

impl crate::runner::ViewportApp for AnimationApp {
    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn resources(&self) -> &Resources {
        &self.resources
    }

    fn ready(&self) -> bool {
        !self.graph.passes.is_empty()
    }

    fn wants_redraw(&self) -> bool {
        AnimationApp::wants_redraw(self)
    }

    fn on_resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        AnimationApp::on_resize(self, width, height)
    }

    fn on_event(&mut self, event: &WindowEvent) {
        self.on_window_event(event);
    }

    fn before_render(
        &mut self,
        _renderer: &mut WgpuRenderer,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        self.on_resize(width, height)?;
        self.prepare_frame();
        Ok(())
    }

    fn after_render(
        &mut self,
        renderer: &mut WgpuRenderer,
        _width: u32,
        _height: u32,
    ) -> Result<(), RenderError> {
        self.resolve_current_pick(renderer)?;
        if self.smoke && !self.smoke_checked {
            if self.editor.interaction().snapped.is_none() {
                return Err(RenderError::Surface(
                    "smoke pick did not resolve an editor group".into(),
                ));
            }
            self.smoke_checked = true;
            let (uploaded, skipped) = self
                .sync_report
                .as_ref()
                .map(|report| (report.meshes_uploaded, report.meshes_skipped))
                .unwrap_or((0, 0));
            println!(
                "smoke: rendered {} skinned meshes ({uploaded} uploaded, {skipped} skipped) \
                 with {} editor points, {} of them key points",
                self.skin.mesh_count(),
                point_count(&self.editor),
                self.character
                    .curves()
                    .iter()
                    .map(|curves| curves.nodes.len())
                    .sum::<usize>()
            );
            self.exit_requested = true;
        }
        Ok(())
    }

    fn should_exit(&self) -> bool {
        self.exit_requested
    }
}
