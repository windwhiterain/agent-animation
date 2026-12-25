//! USD skeletal animation loading and agent-editor integration.
//!
//! USD decoding, pose evaluation and key authoring live in `agent-usd`. This
//! crate picks a skeleton and a clip, maps the evaluated skeleton into
//! `agent-editor` points without giving the editor a transform hierarchy —
//! every joint gets a world position and every controller gets its own context —
//! and hands edited controller data back as joint keys.

mod axes;
pub mod camera;
mod curve;
pub mod face;
mod time;

pub use axes::{AxisRule, MainAxes};
pub use face::{AliasTarget, FaceAliases};
pub use curve::{
    Curve, CurveNode, JointCurves, KEY_SCHEMA, KeyMarkers, TIME_SCHEMA, TimeNode, TwistCurve,
    curve_node_of, joint_controllers, joint_of, node_point_id, time_node_of, time_point_id,
};
pub use time::{NEIGHBOURHOOD, TimeComponent, TimeCurve, TimeCurves, TimeKey};

use std::cell::Cell;
use std::collections::BTreeMap;

use agent_editor::{DataEnum, Editor, Group, Index, Point, PointId, PointSet, R3, SchemaId};
use agent_usd::{
    CharacterScene, ClipDef, ComponentTimes, ImportError, JointPose, SkeletonDef, SkeletonPose,
    Stage,
};
use curve::{quat, rest_rotation, rest_translation};
use glam::{Mat4, Vec3};
use thiserror::Error;

/// The schema a joint's own point names: a colour per controller, R3 then SO3.
pub const SCHEMA_ID: SchemaId = SchemaId::new(1);

#[derive(Debug, Error)]
pub enum AnimationError {
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error("no animation clip is selected")]
    NoClip,
    #[error("no skeleton is selected")]
    NoSkeleton,
    #[error("skeleton {0} has no joints")]
    EmptySkeleton(String),
    #[error("joint {0} was not found in the active clip")]
    MissingJoint(String),
    #[error("joint {joint} has no key {key} to edit")]
    MissingKey { joint: String, key: usize },
    #[error("axis table: {0}")]
    Axes(String),
    #[error("time curves: {0}")]
    TimeCurves(String),
    #[error("sidecar {path}: {message}")]
    Sidecar {
        path: std::path::PathBuf,
        message: String,
    },
}

/// One evaluated frame: what changes between frames, and nothing else. The
/// meshes and skin bindings are static and live in [`Character::scene`].
#[derive(Clone, Debug)]
pub struct Evaluation {
    /// One entry per skeleton in the scene, parallel to
    /// [`CharacterScene::skeletons`].
    pub skeletons: Vec<SkeletonPose>,
    /// One entry per skeleton in the scene, parallel to `skeletons`: the blend
    /// shape weights of the clip that skeleton is bound to, in the clip's own
    /// channel order. Empty for a skeleton whose clip speaks no channels.
    pub weights: Vec<Vec<f32>>,
    pub time: f64,
    pub diagnostics: Vec<String>,
}

/// An open character: one USD stage plus its imported scene.
pub struct Character {
    stage: Stage,
    scene: CharacterScene,
    skeleton: Option<usize>,
    clip: Option<String>,
    time: f64,
    diagnostics: Vec<String>,
    /// What this run wants to say about the asset beyond its import — an axis
    /// table naming joints that do not exist, for now.
    notes: Vec<String>,
    /// Which way each joint's stick points; empty means derive it.
    axes: MainAxes,
    /// The sidecar the rules came from, if any — for saying so out loud.
    axes_path: Option<std::path::PathBuf>,
    /// The joints whose switches are on, ascending: every one of them has its
    /// {T, R} curves sampled and its key points out. One switch does not close
    /// another — they are independent, as the editor's groups are.
    open_joints: Vec<usize>,
    /// Their curves, resampled whenever a key one of them depends on changes.
    curves: Vec<JointCurves>,
    /// Every clip's time curves, by clip path and then joint path. Keeping the
    /// paths rather than skeleton indices lets a clip keep its own remap when
    /// the selected clip or skeleton changes.
    time_curves: BTreeMap<String, BTreeMap<String, TimeCurves>>,
    /// The (clip path, joint path) pairs whose time curves this session has
    /// put on screen: the only ones a save rewrites in the sidecar.
    time_touched: std::collections::BTreeSet<(String, String)>,
    /// The clip selected when an old, unpartitioned sidecar was opened. Its
    /// legacy table is migrated into this clip on the first time-curve save.
    legacy_time_clip: Option<String>,
    /// Whether a time curve has been edited since the sidecar last saw it.
    time_dirty: bool,
    /// The switches the last [`Character::refresh_editor`] wrote: what the
    /// editor holds, which is how the next one tells a switch the pointer
    /// turned from a state the app itself chose.
    editor_open: Vec<usize>,
    /// How many times they have been resampled.
    curve_revision: Cell<u64>,
    /// How long the arrow the SO3 controller draws is — the rotation curve
    /// rides it, and the swing markers are its tip. The host sizes it in
    /// pixels.
    arrow_length: f32,
    /// The radius of that controller's dial: where a rotation key's twist
    /// marker sits. Also the host's to size.
    dial_radius: f32,
}

impl Character {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self, AnimationError> {
        let path = path.as_ref();
        let stage = Stage::open(path)?;
        let scene = CharacterScene::import(&stage)?;
        let skeleton = (!scene.skeletons.is_empty()).then_some(0);
        let clip = skeleton.and_then(|index| {
            scene
                .clip_maps
                .get(index)
                .and_then(|map| map.as_ref())
                .map(|map| scene.clips[map.clip].path.clone())
        });
        // An asset may ship its axis rules — and the time curves a session
        // saved — beside it; without one every joint falls back to the bone it
        // drives and plays as authored.
        let sidecar = MainAxes::beside(path);
        let sidecar_text = match &sidecar {
            Some(sidecar) => Some(std::fs::read_to_string(sidecar).map_err(|error| {
                AnimationError::Axes(format!("{}: {error}", sidecar.display()))
            })?),
            None => None,
        };
        let axes = match &sidecar_text {
            Some(text) => MainAxes::from_json(text).map_err(AnimationError::Axes)?,
            None => MainAxes::default(),
        };
        let time::SavedTimeCurves { legacy, mut clips } = match &sidecar_text {
            Some(text) => time::from_sidecar(text).map_err(AnimationError::TimeCurves)?,
            None => time::SavedTimeCurves {
                legacy: BTreeMap::new(),
                clips: BTreeMap::new(),
            },
        };
        // An old sidecar had one table, for the clip selected when it was
        // saved. Attach it to that clip, without overwriting a current-format
        // entry if both shapes are present.
        if let Some(clip) = &clip {
            let table = clips.entry(clip.clone()).or_default();
            for (name, curves) in legacy {
                table.entry(name).or_insert(curves);
            }
        }
        let legacy_time_clip = clip.clone();
        let diagnostics = scene
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>();
        let mut notes = Vec::new();
        // The sidecar names joints by path, so what it says survives a
        // re-import; a name the selected clip's skeleton does not answer to
        // is said out loud and left alone.
        if let Some(skeleton_index) = skeleton
            && let Some(definition) = scene.skeletons.get(skeleton_index)
        {
            for name in axes.unknown(definition) {
                notes.push(format!(
                    "the axis table names {name:?}, which no joint of {} answers to",
                    definition.path
                ));
            }
            if let Some(table) = clip.as_deref().and_then(|clip| clips.get(clip)) {
                for name in table.keys() {
                    if !definition.joints.contains(name) {
                        notes.push(format!(
                            "the time curves of {clip:?} name {name:?}, which no joint of {} answers to",
                            definition.path
                        ));
                    }
                }
            }
        }
        Ok(Self {
            stage,
            scene,
            skeleton,
            clip,
            time: 0.0,
            diagnostics,
            notes,
            axes,
            axes_path: sidecar,
            open_joints: Vec::new(),
            curves: Vec::new(),
            time_curves: clips,
            time_touched: std::collections::BTreeSet::new(),
            time_dirty: false,
            legacy_time_clip,
            editor_open: Vec::new(),
            curve_revision: Cell::new(0),
            arrow_length: agent_editor::GizmoStyle::default().arrow_length,
            dial_radius: agent_editor::GizmoStyle::default().dial_radius,
        })
    }

    /// Replace the axis rule table, e.g. with one loaded from an explicit path.
    pub fn with_axes(mut self, axes: MainAxes) -> Self {
        self.set_axes(axes);
        self
    }

    /// Replace the axis rule table in place.
    pub fn set_axes(&mut self, axes: MainAxes) {
        self.axes = axes;
        self.axes_path = None;
        // The rotation curve is drawn along the stick the rules pick.
        self.rebuild_curves();
    }

    /// The sidecar the rules were read from, if the asset shipped one.
    pub fn axes_path(&self) -> Option<&std::path::Path> {
        self.axes_path.as_deref()
    }

    /// The axis rule table in force.
    pub fn axes(&self) -> &MainAxes {
        &self.axes
    }

    /// What this run wants to say beyond the asset's import diagnostics.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The imported scene: skeletons, clips and the static mesh/skin data.
    pub fn scene(&self) -> &CharacterScene {
        &self.scene
    }

    pub fn source(&self) -> &str {
        self.stage.source()
    }

    pub fn clips(&self) -> &[ClipDef] {
        &self.scene.clips
    }

    pub fn skeletons(&self) -> &[SkeletonDef] {
        &self.scene.skeletons
    }

    pub fn clip(&self) -> Option<&str> {
        self.clip.as_deref()
    }

    pub fn skeleton(&self) -> Option<&str> {
        let index = self.skeleton?;
        self.scene.skeletons.get(index).map(|def| def.path.as_str())
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Whether there is anything to save: an authored key, or a time curve
    /// the sidecar has not seen.
    pub fn is_dirty(&self) -> bool {
        self.scene.is_dirty() || self.time_dirty
    }

    /// Diagnostics collected when the stage was imported.
    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    pub fn select_clip(&mut self, path: Option<String>) {
        let Some(path) = path else {
            return;
        };
        let Some(clip) = self.scene.clips.iter().position(|clip| clip.path == path) else {
            return;
        };
        if let Some(skeleton) = self.skeleton
            && let Some(definition) = self.scene.skeletons.get(skeleton)
        {
            let joints = definition
                .joints
                .iter()
                .map(|joint| {
                    self.scene.clips[clip]
                        .joints
                        .iter()
                        .position(|name| name == joint)
                })
                .collect();
            self.scene.clip_maps[skeleton] = Some(agent_usd::ClipJointMap { clip, joints });
        }
        self.clip = Some(path);
        // The selected clip's own time curves are used by the next rebuild;
        // entries for every other clip stay untouched.
        self.rebuild_curves();
    }

    pub fn select_skeleton(&mut self, path: Option<String>) {
        let Some(path) = path else {
            return;
        };
        let Some(index) = self
            .scene
            .skeletons
            .iter()
            .position(|skeleton| skeleton.path == path)
        else {
            return;
        };
        self.skeleton = Some(index);
        self.clip = self
            .scene
            .clip_maps
            .get(index)
            .and_then(|map| map.as_ref())
            .map(|map| self.scene.clips[map.clip].path.clone());
        // Time curves are keyed by paths, so another skeleton can use the
        // same clip without inheriting indices from the previous skeleton.
        self.rebuild_curves();
    }

    /// The joints whose {T, R} curves are on screen, ascending.
    pub fn open_joints(&self) -> &[usize] {
        &self.open_joints
    }

    /// Put these joints' points on screen — and only these. A switch that was
    /// already on and is not in the list goes off; one that is stays on. A
    /// joint the selected skeleton does not have leaves the screen as it was.
    pub fn set_open_joints(&mut self, joints: impl IntoIterator<Item = usize>) {
        let Some(definition) = self
            .skeleton
            .and_then(|index| self.scene.skeletons.get(index))
        else {
            return;
        };
        let mut wanted = joints.into_iter().collect::<Vec<_>>();
        if wanted.iter().any(|joint| *joint >= definition.joints.len()) {
            return;
        }
        wanted.sort_unstable();
        wanted.dedup();
        if wanted == self.open_joints {
            return;
        }
        self.open_joints = wanted;
        self.rebuild_curves();
    }

    /// Put one joint's curves on screen, or none.
    pub fn set_curve_joint(&mut self, joint: Option<usize>) {
        self.set_open_joints(joint.into_iter().collect::<Vec<_>>());
    }

    /// The curves on screen, one entry per open joint: both components sampled
    /// in the world, with a controller on every node.
    pub fn curves(&self) -> &[JointCurves] {
        &self.curves
    }

    /// The curves of one open joint, if its switch is on.
    pub fn curves_of(&self, joint: usize) -> Option<&JointCurves> {
        self.curves.iter().find(|curves| curves.joint == joint)
    }

    /// The time curves of one joint in the selected clip. `None` for a joint
    /// whose curves have never been on screen — it plays as authored.
    pub fn time_curves(&self, joint: usize) -> Option<&TimeCurves> {
        let (clip, name) = self.time_key(joint)?;
        self.time_curves.get(&clip)?.get(&name)
    }

    /// The sidecar paths of one joint in the selected clip and skeleton.
    fn time_key(&self, joint: usize) -> Option<(String, String)> {
        let clip = self.clip.clone()?;
        let definition = self
            .skeleton
            .and_then(|index| self.scene.skeletons.get(index))?;
        let name = definition.joints.get(joint)?.clone();
        Some((clip, name))
    }

    /// How many times the curves on screen have been resampled. It moves when
    /// a key is authored, or the clip, the skeleton or the axis rules change —
    /// never when only the time moves.
    pub fn curve_revision(&self) -> u64 {
        self.curve_revision.get()
    }

    /// How long the SO3 controller's stick arrow is drawn.
    pub fn arrow_length(&self) -> f32 {
        self.arrow_length
    }

    /// The radius of that controller's dial, where a twist marker sits.
    pub fn dial_radius(&self) -> f32 {
        self.dial_radius
    }

    /// The two gizmo lengths the curves are drawn with: the stick arrow the
    /// rotation curve rides and the dial its twist markers sit on. They are the
    /// editor's `GizmoStyle`, which the host sizes in pixels — so a zoom moves
    /// the curves with the gizmos. Answers whether that changed them; the host
    /// then wants a frame.
    ///
    /// The default is `agent-editor`'s own style.
    pub fn set_gizmo_lengths(&mut self, arrow: f32, dial: f32) -> bool {
        let usable = |length: f32| length.is_finite() && length > 0.0;
        if !usable(arrow) || !usable(dial) {
            return false;
        }
        if arrow == self.arrow_length && dial == self.dial_radius {
            return false;
        }
        self.arrow_length = arrow;
        self.dial_radius = dial;
        self.rebuild_curves();
        true
    }

    /// Resample the curves on screen. Everything a curve depends on changes
    /// through a `&mut` method that ends here: the keys, the clip, the
    /// skeleton, the axis rules, the length of the stick.
    fn rebuild_curves(&mut self) {
        let Self {
            scene,
            skeleton,
            clip,
            open_joints,
            axes,
            arrow_length,
            dial_radius,
            curves,
            time_curves,
            time_touched,
            curve_revision,
            ..
        } = self;
        *curves = match skeleton {
            Some(skeleton) => open_joints
                .iter()
                .map(|joint| {
                    let definition = &scene.skeletons[*skeleton];
                    let name = &definition.joints[*joint];
                    let mut seeded = TimeCurves::default();
                    let time = match clip.as_deref() {
                        Some(clip) => {
                            time_touched.insert((clip.to_owned(), name.clone()));
                            time_curves
                                .entry(clip.to_owned())
                                .or_default()
                                .entry(name.clone())
                                .or_default()
                        }
                        None => &mut seeded,
                    };
                    curve::build(
                        scene,
                        *skeleton,
                        *joint,
                        axes,
                        *arrow_length,
                        *dial_radius,
                        time,
                    )
                })
                .collect(),
            None => Vec::new(),
        };
        curve_revision.set(curve_revision.get().saturating_add(1));
    }

    pub fn set_time(&mut self, time: f64) {
        if time.is_finite() {
            self.time = time;
        }
    }

    /// Evaluate every skeleton at the current time. Reads no USD. Every joint
    /// of an animated track is on the Catmull-Rom spline through the clip's
    /// samples — see [`agent_usd::spline`] — read at the time its own time
    /// curve names for it, which is the clip's own time until one is edited.
    pub fn evaluate(&self) -> Evaluation {
        let skeletons = (0..self.scene.skeletons.len())
            .map(|index| match self.skeleton {
                // Only the selected skeleton's joints have time curves: the
                // editor edits that one.
                Some(selected) if selected == index => {
                    self.scene.evaluate_with(index, self.time, &self.remap())
                }
                _ => self.scene.evaluate(index, self.time),
            })
            .collect();
        // A blend shape weight has no time curve of its own: it is read at the
        // clip's time, on the linear track through its keys.
        let weights = (0..self.scene.skeletons.len())
            .map(|index| self.scene.channel_weights(index, self.time))
            .collect();
        Evaluation {
            skeletons,
            weights,
            time: self.time,
            diagnostics: self.diagnostics.clone(),
        }
    }

    /// The time each component of each joint is read at for a clip time: the
    /// joint's own time curves where it has any, the clip's own time
    /// everywhere else. Scale is never remapped.
    fn remap(&self) -> impl Fn(usize, f64) -> ComponentTimes + '_ {
        let clip = self.clip.as_deref();
        let definition = self
            .skeleton
            .and_then(|index| self.scene.skeletons.get(index));
        move |joint, time| {
            let name = definition.and_then(|definition| definition.joints.get(joint));
            let curves = name.and_then(|name| {
                clip.and_then(|clip| self.time_curves.get(clip))
                    .and_then(|table| table.get(name))
            });
            match curves {
                Some(curves) => ComponentTimes {
                    translation: curves.translation.at(time),
                    rotation: curves.rotation.at(time),
                    scale: time,
                },
                None => ComponentTimes::same(time),
            }
        }
    }

    /// Rebuild the editor's selected skeleton from the evaluated pose. Existing
    /// per-point controller indices are preserved.
    ///
    /// Every joint the clip keys carries a group on it, and the points of the
    /// joint whose switch is on are the key points of its curves. The editor
    /// draws and picks a point wherever in the tree it sits — nothing here is a
    /// transform hierarchy — so a key point is as selectable as the joint it
    /// keys, at its own key's time rather than the current one.
    ///
    /// The switches are the editor's to turn; this reads the one that changed
    /// since the last refresh and points [`Character::curve_joint`] at it, so
    /// clicking a joint's switch is all it takes for its keys to come out.
    pub fn refresh_editor(&mut self, editor: &mut Editor) -> Result<(), AnimationError> {
        self.follow_switches(editor);
        let previous = controller_indices(editor.root(), editor.groups());
        // Which group of points each switch was showing. `Tab` on a switch
        // turns between the joint's key points and its time curves' control
        // points, and a rebuild must not put it back.
        let currents = editor
            .groups()
            .iter()
            .map(|group| (group.id, group.current))
            .collect::<BTreeMap<_, _>>();
        let (mut tree, mut groups) = self.editor_tree()?;
        restore_controller_indices(&mut tree, &mut groups, &previous);
        for group in &mut groups {
            if let Some(current) = currents.get(&group.id)
                && current.0 < group.sets.len()
            {
                group.current = *current;
            }
        }
        editor.set_root(tree);
        editor.set_groups(groups);
        self.editor_open = self.open_joints.clone();
        Ok(())
    }

    /// Reads the switches the pointer turned since the last refresh.
    ///
    /// Every switch is its own: one that is on stays on until it is turned off
    /// again, whatever else is opened. So the app's open set is just the set of
    /// switches the editor has on — and since the app writes that same set back
    /// on the next refresh, reading it again changes nothing.
    fn follow_switches(&mut self, editor: &Editor) {
        let mut open = editor
            .open_groups()
            .iter()
            .filter_map(|id| joint_of(*id))
            .collect::<Vec<_>>();
        open.sort_unstable();
        // What the editor holds is what the last refresh wrote unless the
        // pointer turned something since; a set the app chose itself is left
        // alone.
        if open == self.editor_open {
            return;
        }
        self.set_open_joints(open);
    }

    /// Convert the key point a drag edited back to a joint-local key and author
    /// it into the active clip. Scale is preserved from the evaluated pose.
    ///
    /// **Only a key point is a key.** A joint's own point is its switch — the
    /// bool that shows its key points — so it authors nothing and answers
    /// `false`: nothing edits a joint at the current time, only the keys its
    /// curves are made of.
    ///
    /// Only the edited key's joint is written. A key for every joint would
    /// rewrite each local from the editor's f32 *world* copy — and `parent⁻¹ ·
    /// world` rooted at identity drops whatever transform sits above the
    /// skeleton's root, so the hips lost their own rotation and every joint
    /// below them jumped: one drag moved the whole body.
    ///
    /// A key point keys the time of the key it sits on, and writes the
    /// component that curve is drawn from.
    ///
    /// **A time control point writes its time curve.** Its R3 is the
    /// parameter — the handle's projection onto the curve — and its R1 the
    /// time; see [`Character::commit_time_node`].
    pub fn commit_editor(&mut self, point: &Point) -> Result<bool, AnimationError> {
        let index = self.skeleton.ok_or(AnimationError::NoSkeleton)?;
        if let Some((joint, component, key)) = curve::time_node_of(point.id) {
            return self.commit_time_node(index, joint, component, key, point);
        }
        let definition = self
            .scene
            .skeletons
            .get(index)
            .ok_or(AnimationError::NoSkeleton)?
            .clone();
        let Some((joint, key)) = curve_node_of(point.id) else {
            return Ok(false);
        };
        let time = self
            .node_time(index, joint, key)
            .ok_or_else(|| AnimationError::MissingKey {
                joint: definition
                    .joints
                    .get(joint)
                    .cloned()
                    .unwrap_or_else(|| format!("#{joint}")),
                key,
            })?;
        let pose = self.scene.evaluate(index, time);
        let mut updates = BTreeMap::new();
        if let Some((joint, local)) = edited_pose(joint, point, &definition, &pose) {
            updates.insert(definition.joints[joint].clone(), local);
        }
        if updates.is_empty() {
            return Ok(false);
        }
        self.scene.set_key(&self.stage, index, time, &updates)?;
        // A key moved, and the nodes around it moved with it.
        self.rebuild_curves();
        Ok(true)
    }

    /// Convert the time control point a drag edited back into its time curve.
    ///
    /// **R1 is the time**: the value the clock's hand is at, kept between the
    /// control points on either side of this one, so a control point can be
    /// retimed but never pass its neighbours — the time curve stays a function
    /// of time. **R3 is the parameter**: the handle's place in the world,
    /// projected onto the neighbourhood of the curve it rides, so the handle
    /// slides along the curve instead of leaving it. A controller the drag
    /// did not touch writes nothing.
    fn commit_time_node(
        &mut self,
        skeleton: usize,
        joint: usize,
        component: TimeComponent,
        key: usize,
        point: &Point,
    ) -> Result<bool, AnimationError> {
        let name = self
            .scene
            .skeletons
            .get(skeleton)
            .and_then(|definition| definition.joints.get(joint).cloned())
            .unwrap_or_else(|| format!("#{joint}"));
        let missing = || AnimationError::MissingKey {
            joint: name.clone(),
            key,
        };
        let Some((start, end)) = curve::played_range(&self.scene, skeleton, joint) else {
            return Err(missing());
        };
        // The curve the handle rides, as it is now: the one on screen, or
        // sampled here for a control point whose switch went off mid-drag.
        let Some(clip) = self.clip.clone() else {
            return Err(missing());
        };
        let time_curves = self
            .time_curves
            .entry(clip.clone())
            .or_default()
            .entry(name.clone())
            .or_default();
        let built = match self.curves.iter().find(|curves| curves.joint == joint) {
            Some(curves) => curves.clone(),
            None => curve::build(
                &self.scene,
                skeleton,
                joint,
                &self.axes,
                self.arrow_length,
                self.dial_radius,
                time_curves,
            ),
        };
        let time_curve = built.time.get(component);
        let Some(stored) = time_curve.keys.get(key).copied() else {
            return Err(missing());
        };
        let mut time = stored.time;
        let mut parameter = stored.parameter;
        for controller in &point.controllers {
            match controller.data {
                DataEnum::R1 { data, .. } => {
                    // What the build put in this controller, in the same f32:
                    // a clock nobody turned writes nothing.
                    if data.value == stored.time as f32 {
                        continue;
                    }
                    let before = key
                        .checked_sub(1)
                        .map_or(start, |index| time_curve.keys[index].time);
                    let after = time_curve
                        .keys
                        .get(key + 1)
                        .map_or(end, |neighbour| neighbour.time);
                    // A hair inside the neighbours, so two control points
                    // never share a time.
                    let gap = (after - before) * 1.0e-3;
                    if after - before > 2.0 * gap {
                        time = f64::from(data.value).clamp(before + gap, after - gap);
                    }
                }
                DataEnum::R3 { context, data } => {
                    // The build's own value is zero: the handle on the curve.
                    if data.translation == Vec3::ZERO {
                        continue;
                    }
                    let handle = context.to_world(data.translation);
                    let trajectory = match component {
                        TimeComponent::Translation => &built.translation,
                        TimeComponent::Rotation => &built.rotation,
                    };
                    let span = match (trajectory.parameters.first(), trajectory.parameters.last()) {
                        (Some(first), Some(last)) => last - first,
                        _ => 0.0,
                    };
                    // The curve itself, at a parameter: the joint's place, or
                    // the tip of its stick.
                    let scene = &self.scene;
                    let (axes, arrow, dial) = (&self.axes, self.arrow_length, self.dial_radius);
                    let at = |parameter: f64| match component {
                        TimeComponent::Translation => scene
                            .joint_world(skeleton, joint, parameter)
                            .map(|world| world.w_axis.truncate()),
                        TimeComponent::Rotation => {
                            curve::swing_at(scene, skeleton, joint, axes, arrow, dial, parameter)
                        }
                    };
                    // The projection is f32 arithmetic on f32 samples: a
                    // handle that did not really leave its place comes back a
                    // hair off, and a hair is not a change.
                    let projected = curve::project_parameter(
                        &trajectory.parameters,
                        &trajectory.points,
                        at,
                        handle,
                        stored.parameter,
                        NEIGHBOURHOOD * span,
                    );
                    if (projected - stored.parameter).abs() > 1.0e-6 * span {
                        parameter = projected;
                    }
                }
                DataEnum::SO3 { .. } => {}
            }
        }
        if time == stored.time && parameter == stored.parameter {
            return Ok(false);
        }
        self.time_curves
            .get_mut(&clip)
            .and_then(|table| table.get_mut(&name))
            .expect("the time curve was opened above")
            .get_mut(component)
            .keys[key] = TimeKey { time, parameter };
        self.time_touched.insert((clip, name));
        // The time curve moved, and so did the curve that is read through it.
        self.time_dirty = true;
        self.rebuild_curves();
        Ok(true)
    }

    /// The time a key point's key is authored at, read from the keys as they
    /// are now — the point's point says which key, not when.
    fn node_time(&self, skeleton: usize, joint: usize, key: usize) -> Option<f64> {
        let map = self.scene.clip_maps.get(skeleton)?.as_ref()?;
        let slot = map.joints.get(joint)?.as_ref()?;
        let clip = self.scene.clips.get(map.clip)?;
        let track = clip.tracks.get(*slot)?;
        curve::key_times(track, clip.playback_range())
            .get(key)
            .copied()
    }

    /// Save every USD layer the authored keys touch, and the time curves into
    /// the asset's sidecar.
    ///
    /// The sidecar is the file the axis rules live in: the one the asset
    /// shipped, or `name.axes.json` beside it for an asset that shipped none.
    /// Only the (clip, joint) pairs whose curves have been on screen this
    /// session are rewritten in it — a joint whose curve is the identity again
    /// takes its entry out — and what it says about every other clip, every
    /// other joint, and the axis rules are left as they are.
    pub fn save(&mut self) -> Result<(), AnimationError> {
        self.scene.save(&self.stage)?;
        self.save_time_curves()
    }

    fn save_time_curves(&mut self) -> Result<(), AnimationError> {
        if self.time_touched.is_empty() {
            return Ok(());
        }
        let mut by_clip = BTreeMap::<String, BTreeMap<String, TimeCurves>>::new();
        for (clip, name) in &self.time_touched {
            if let Some(curves) = self.time_curves.get(clip).and_then(|table| table.get(name)) {
                by_clip
                    .entry(clip.clone())
                    .or_default()
                    .insert(name.clone(), curves.clone());
            }
        }
        let path = self
            .axes_path
            .clone()
            .unwrap_or_else(|| MainAxes::sidecar(self.stage.source()));
        let (text, created) = match std::fs::read_to_string(&path) {
            Ok(text) => (text, false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => ("{}".to_owned(), true),
            Err(error) => {
                return Err(AnimationError::Sidecar {
                    path,
                    message: error.to_string(),
                });
            }
        };
        let mut sidecar: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| AnimationError::Sidecar {
                path: path.clone(),
                message: error.to_string(),
            })?;
        if created && let Some(object) = sidecar.as_object_mut() {
            object.insert("version".to_owned(), serde_json::json!(1));
        }
        let before = sidecar.clone();
        for (clip, joints) in by_clip {
            time::write_into(
                &mut sidecar,
                &clip,
                &joints,
                self.legacy_time_clip.as_deref(),
            );
        }
        if sidecar == before {
            self.time_dirty = false;
            return Ok(());
        }
        let mut text =
            serde_json::to_string_pretty(&sidecar).map_err(|error| AnimationError::Sidecar {
                path: path.clone(),
                message: error.to_string(),
            })?;
        text.push('\n');
        // Beside it first, then renamed over it: a reader never sees half a file.
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text).map_err(|error| AnimationError::Sidecar {
            path: path.clone(),
            message: error.to_string(),
        })?;
        std::fs::rename(&temporary, &path).map_err(|error| AnimationError::Sidecar {
            path: path.clone(),
            message: error.to_string(),
        })?;
        self.time_dirty = false;
        Ok(())
    }

    fn selected(&self) -> Result<(&SkeletonDef, SkeletonPose), AnimationError> {
        let index = self.skeleton.ok_or(AnimationError::NoSkeleton)?;
        let definition = self
            .scene
            .skeletons
            .get(index)
            .ok_or(AnimationError::NoSkeleton)?;
        if definition.joints.is_empty() {
            return Err(AnimationError::EmptySkeleton(definition.path.clone()));
        }
        Ok((
            definition,
            self.scene.evaluate_with(index, self.time, &self.remap()),
        ))
    }

    /// The editor's contents: the rig as a tree of points, and one group per
    /// joint — the switch that shows that joint's key points.
    fn editor_tree(&self) -> Result<(Point, Vec<Group>), AnimationError> {
        let (definition, pose) = self.selected()?;
        let mut children = vec![Vec::new(); definition.joints.len()];
        for (index, parent) in definition.parents.iter().enumerate() {
            if *parent >= 0 && (*parent as usize) < children.len() {
                children[*parent as usize].push(index);
            }
        }
        let roots = definition
            .parents
            .iter()
            .enumerate()
            .filter_map(|(index, parent)| (*parent < 0).then_some(index))
            .collect::<Vec<_>>();
        let build = Build {
            skeleton: definition,
            pose: &pose,
            children: &children,
            axes: &self.axes,
            curves: &self.curves,
        };
        let mut groups = Vec::new();
        let mut points = roots
            .into_iter()
            .map(|root| {
                // A root hangs from the skeleton's own place in the world.
                build_point(&build, root, definition.to_world, &mut groups)
            })
            .collect::<Vec<Point>>();
        let mut first = points
            .first()
            .cloned()
            .ok_or_else(|| AnimationError::EmptySkeleton(definition.path.clone()))?;
        for point in points.drain(1..) {
            first = first.with_child(point);
        }
        Ok((first, groups))
    }
}

/// Everything one editor tree is built from that does not change from joint to
/// joint.
struct Build<'a> {
    skeleton: &'a SkeletonDef,
    pose: &'a SkeletonPose,
    children: &'a [Vec<usize>],
    axes: &'a MainAxes,
    /// The curves on screen, one entry per open joint.
    curves: &'a [JointCurves],
}

/// One joint's editor point.
///
/// `parent_world` is the parent's world transform — the skeleton's own, for a
/// root. The controllers are the ones a key point carries too (see
/// [`curve::controllers`]): R3 is the joint's translation *minus its rest
/// translation*, zero at rest, in the parent's own coordinates; SO3 is the
/// joint's rotation relative to rest.
///
/// The curves on screen are the ones of [`Character::curve_joint`]: where that
/// is this joint, its key points are the points of this joint's group, and its
/// switch is on.
///
/// A joint is its switch and nothing else — the group is a bool, and the only
/// thing it opens is the list of key points. So every joint carries one, even
/// though the key points exist only for the joint on screen: a switch has to
/// exist before it can be clicked, and nothing else in a joint may be dragged
/// or write a key.
fn build_point(
    build: &Build<'_>,
    joint: usize,
    parent_world: Mat4,
    groups: &mut Vec<Group>,
) -> Point {
    let local = build
        .pose
        .local
        .get(joint)
        .copied()
        .unwrap_or(JointPose::IDENTITY);
    // The translation is taken from the evaluated world matrix: it stays exact
    // under a mirror, which a composed sum would not.
    let position = build.pose.world[joint].w_axis.truncate();
    let id = PointId::new(joint as u32 + 1);
    // The joint is data only: nothing of it is drawn or picked. What a hand uses
    // is the group below — the switch on the joint, and the key points it shows.
    let mut point = Point::new(
        id,
        SCHEMA_ID,
        R3::new(position),
        curve::joint_controllers(build.skeleton, joint, build.axes, local, parent_world),
    )
    .without_handle();
    point.current_controller = Index::new(1);
    // One group per joint, at the joint's own place, holding two groups of
    // points: the joint's key points, and the control points of its two time
    // curves. `Tab` on the switch turns between them.
    let curves = build.curves.iter().find(|curves| curves.joint == joint);
    let key_points = curves
        .map(|curves| {
            curves
                .nodes
                .iter()
                .map(|node| node.point.clone())
                .collect::<Vec<Point>>()
        })
        .unwrap_or_default();
    let time_points = curves
        .map(|curves| {
            curves
                .time_nodes
                .iter()
                .map(|node| node.point.clone())
                .collect::<Vec<Point>>()
        })
        .unwrap_or_default();
    let sets = vec![PointSet::new(key_points), PointSet::new(time_points)];
    groups.push(match curves {
        Some(_) => Group::opened(id, SCHEMA_ID, R3::new(position), sets),
        None => Group::new(id, SCHEMA_ID, R3::new(position), sets),
    });
    for child in &build.children[joint] {
        point = point.with_child(build_point(build, *child, build.pose.world[joint], groups));
    }
    point
}

/// The joint-local pose the point's controller data stands for, as
/// `(joint index, pose)`.
///
/// Each controller's writeback is the inverse of what [`build_point`] did to it,
/// through the frame the point itself carries — `context.rotation`, the axes the
/// editor drew the value in — rather than a frame re-derived from the skeleton.
/// Re-deriving is how the two ends drift apart: the editor shows one thing, the
/// key gets another, and nothing fails until someone drags a mirrored joint.
///
/// The R3 data is the joint's translation read in the parent's editor frame; the
/// SO3 data is the joint's world *orientation* — the product of proper rotations
/// from `to_world` down, the same one [`build_point`] put there — so the local is
/// just `parent_orientation⁻¹ · orientation`. Going through the world matrix
/// instead (`parent⁻¹ · world`) reads a rotation out of a reflection for the
/// mirrored joints of a rig and quietly changes their twist.
///
/// A node on one of the joint's curves carries the controller of the component
/// it keys and nothing else, so the other components come from `pose` — which
/// is the pose at the key's time.
fn edited_pose(
    joint: usize,
    point: &Point,
    skeleton: &SkeletonDef,
    pose: &SkeletonPose,
) -> Option<(usize, JointPose)> {
    if joint >= skeleton.joints.len() {
        return None;
    }
    let posed = pose
        .local
        .get(joint)
        .copied()
        .unwrap_or(JointPose::IDENTITY);
    let mut local = posed;
    let rest_t = rest_translation(skeleton, joint);
    let rest_t32 = Vec3::from_array(rest_t.map(|value| value as f32));
    let rest_q = quat(rest_rotation(skeleton, joint));
    for controller in &point.controllers {
        match controller.data {
            DataEnum::R3 { data, .. } => {
                // What the build put in this controller, in the same f32: a
                // controller the drag did not touch writes nothing, so a
                // position point never round-trips a rotation (or the other
                // way) into the clip.
                let built =
                    Vec3::from_array(posed.translation.map(|value| value as f32)) - rest_t32;
                if data.translation == built {
                    continue;
                }
                // A displacement from rest in the parent's own coordinates, so
                // the key is rest plus it: no frame, no conversion, nothing
                // that can disagree with what the build put in the point.
                local.translation = [
                    rest_t[0] + data.translation.x as f64,
                    rest_t[1] + data.translation.y as f64,
                    rest_t[2] + data.translation.z as f64,
                ];
            }
            DataEnum::SO3 { data, .. } => {
                // The build's own value, and the same test: `q` and `-q` are
                // one rotation, so both count as untouched.
                let built = rest_q.conjugate() * quat(posed.rotation);
                let untouched = (data.rotation - built).length() < 1.0e-6
                    || (data.rotation + built).length() < 1.0e-6;
                if untouched {
                    continue;
                }
                // The data is the joint's own rotation relative to rest, so the
                // key is rest composed with it — no frame, no half turn.
                let [x, y, z, w] = (rest_q * data.rotation).normalize().to_array();
                local.rotation = [w as f64, x as f64, y as f64, z as f64];
            }
            // A number is not a pose: a time control point is routed to its
            // time curve long before this, and writes nothing here.
            DataEnum::R1 { .. } => {}
        }
    }
    Some((joint, local))
}

fn controller_indices(root: Option<&Point>, groups: &[Group]) -> BTreeMap<PointId, Index> {
    let mut indices = BTreeMap::new();
    if let Some(root) = root {
        collect_controller_indices(root, &mut indices);
    }
    for group in groups {
        for set in &group.sets {
            for point in &set.points {
                collect_controller_indices(point, &mut indices);
            }
        }
    }
    indices
}

fn collect_controller_indices(point: &Point, indices: &mut BTreeMap<PointId, Index>) {
    let mut stack = vec![point];
    while let Some(point) = stack.pop() {
        indices.insert(point.id, point.current_controller);
        stack.extend(point.children.iter());
    }
}

fn restore_controller_indices(
    root: &mut Point,
    groups: &mut [Group],
    indices: &BTreeMap<PointId, Index>,
) {
    restore_controller_index(root, indices);
    for group in groups {
        for set in &mut group.sets {
            for point in &mut set.points {
                restore_controller_index(point, indices);
            }
        }
    }
}

fn restore_controller_index(point: &mut Point, indices: &BTreeMap<PointId, Index>) {
    if let Some(index) = indices.get(&point.id) {
        point.current_controller = *index;
    }
    for child in &mut point.children {
        restore_controller_index(child, indices);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use agent_editor::{Frame, Hit, R1Context, SO3, SO3Context};
    use glam::{Mat3, Quat, Vec3};

    use super::*;

    fn example(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name)
    }

    #[test]
    fn evaluates_the_human_female_bone_lengths() {
        let character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        character.skeleton.as_ref().expect("a skeleton is selected");
        let evaluation = character.evaluate();
        assert_eq!(evaluation.skeletons.len(), 1);
        let pose = &evaluation.skeletons[0];
        let definition = &character.scene.skeletons[0];
        assert_eq!(pose.world.len(), 66);

        let length = |joint: usize| {
            let parent = definition.parents[joint];
            pose.world[joint]
                .w_axis
                .truncate()
                .distance(pose.world[parent as usize].w_axis.truncate())
        };
        let torso = definition.joint_index("Torso").expect("Torso");
        let finger = definition.joint_index("LIndexMid").expect("LIndexMid");
        assert!((length(torso) - 0.3056).abs() < 1.0e-3, "{}", length(torso));
        assert!(
            (length(finger) - 2.8972).abs() < 1.0e-3,
            "{}",
            length(finger)
        );
    }

    #[test]
    fn evaluation_is_a_pure_memory_operation() {
        let character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        // Warm up, then time a frame: no USD read happens here any more, so a
        // frame is far below the 418 ms the stage-reading version cost.
        let _ = character.evaluate();
        let start = std::time::Instant::now();
        for _ in 0..10 {
            let _ = character.evaluate();
        }
        let per_frame = start.elapsed() / 10;
        assert!(
            per_frame < std::time::Duration::from_millis(5),
            "one frame took {per_frame:?}"
        );
    }

    #[test]
    fn samples_are_joined_by_the_spline() {
        // `Root/Bone` rises a unit and turns a quarter turn about +Z, then is
        // back where it started: three keys that a spline rounds off.
        const RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0)],
            1: [(0, 0, 0), (0, 0, 1)],
            2: [(0, 0, 0), (0, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0)],
            1: [(1, 0, 0, 0), (0.70710678, 0, 0, 0.70710678)],
            2: [(1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1)]
    }
}
"#;
        let (mut character, _editor, _target, directory) = rig("curve", RIG);
        let bone = |character: &Character| character.evaluate().skeletons[0].local[1];
        let about_z = |degrees: f32| Quat::from_axis_angle(Vec3::Z, degrees.to_radians());

        // Half way through the first segment. The spline leaves the first key
        // at the slope of the chord to the middle one — one unit, or a quarter
        // turn, per time code — and arrives at the middle key with no slope at
        // all, since its two neighbours are level. So it is ahead of the
        // straight line, which would be `0.5` up and `45°` turned:
        // `0.125 · 1 + 0.5 · 1 = 0.625` up, and
        // `0.125 · 90° + 0.5 · 90° = 56.25°` turned.
        character.set_time(0.5);
        let spline = bone(&character);
        assert!((spline.translation[2] - 0.625).abs() < 1.0e-6, "{spline:?}");
        assert!((quat(spline.rotation).dot(about_z(56.25))).abs() > 1.0 - 1.0e-5);

        // And it goes through the keys themselves.
        for (time, height, degrees) in [(0.0, 0.0, 0.0), (1.0, 1.0, 90.0), (2.0, 0.0, 0.0)] {
            character.set_time(time);
            let pose = bone(&character);
            assert!((pose.translation[2] - height).abs() < 1.0e-6, "{pose:?}");
            assert!((quat(pose.rotation).dot(about_z(degrees))).abs() > 1.0 - 1.0e-5);
        }
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn editor_groups_follow_the_skeleton() {
        let mut character = Character::open(example("skin_character.usda")).expect("open");
        let mut editor = Editor::new(BTreeMap::from([(
            SCHEMA_ID,
            agent_editor::Schema::new([agent_editor::Color::ORANGE]),
        )]));
        character.refresh_editor(&mut editor).expect("refresh");
        let root = editor.root().expect("a root point");
        assert_eq!(root.children.len(), 1, "Root/Bone hangs off Root");
        assert_eq!(root.controllers.len(), 2, "R3 and SO3 controllers");
    }

    #[test]
    fn dragging_one_joint_leaves_the_others_alone() {
        // A skeleton whose root sits under a rotated parent, so its world is not
        // its local — the ingredient `parent⁻¹ · world` needs and the old
        // writeback dropped: it keyed every joint from identity downwards, gave
        // the root its *world* as a local, and the whole body jumped.
        let directory =
            std::env::temp_dir().join(format!("agent-animation-drag-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("rig.usda");
        std::fs::write(&target, ROTATED_ROOT_RIG).expect("write the asset");

        let mut character = Character::open(&target).expect("open the copy");
        let mut editor = Editor::new(BTreeMap::from([(
            SCHEMA_ID,
            agent_editor::Schema::new([agent_editor::Color::ORANGE, agent_editor::Color::PURPLE]),
        )]));
        // The middle joint is a switch, so what a hand can grab is the key
        // point its switch opens.
        let key = open_key_point(&mut character, &mut editor, 1);
        let before = character.evaluate().skeletons[0].clone();
        assert!(
            quat(before.local[0].rotation)
                .angle_between(Quat::from_mat3(&Mat3::from_mat4(before.world[0])))
                > 1.0e-3,
            "the premise: the root's world is not its local, the rig sits under a rotated parent"
        );

        // `Tab` the key point to its rotation, and swing it a little.
        let view = agent_editor::View {
            width: 960,
            height: 720,
            view_projection: agent_editor::OrbitCamera::default()
                .view_projection(960, 720)
                .to_cols_array(),
        };
        editor.on_input(
            agent_editor::InputEvent::CursorMoved { x: 480.0, y: 360.0 },
            view,
        );
        editor
            .interaction_mut()
            .set_snapped(Some(Hit::Point(key.id)));
        editor.on_input(
            agent_editor::InputEvent::Key {
                key: agent_editor::Key::Tab,
                pressed: true,
            },
            view,
        );
        editor.on_input(
            agent_editor::InputEvent::PointerButton {
                button: agent_editor::PointerButton::Primary,
                pressed: true,
            },
            view,
        );
        for step in 1..=3 {
            editor.on_input(
                agent_editor::InputEvent::CursorMoved {
                    x: 480.0 + 12.0 * step as f32,
                    y: 360.0,
                },
                view,
            );
        }
        let dragged = editor
            .find_point(key.id)
            .cloned()
            .expect("the dragged point");
        assert!(character.commit_editor(&dragged).expect("commit"));

        let after = character.evaluate().skeletons[0].clone();
        assert!(
            (quat(before.local[1].rotation).angle_between(quat(after.local[1].rotation))) > 1.0e-3,
            "the dragged joint moved"
        );
        for joint in [0, 2] {
            assert_eq!(
                before.local[joint].rotation, after.local[joint].rotation,
                "joint {joint} was not dragged, so its local key must not be rewritten"
            );
            assert_eq!(
                before.local[joint].translation,
                after.local[joint].translation
            );
        }
        assert!(
            before.world[0]
                .w_axis
                .truncate()
                .distance(after.world[0].w_axis.truncate())
                < 1.0e-4,
            "and the root keeps its place"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    /// Three joints under a SkelRoot that is translated and rotated, so
    /// `SkeletonDef::to_world` is not the identity.
    const ROTATED_ROOT_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)

def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    double3 xformOp:translate = (5, 0, 0)
    double3 xformOp:rotateXYZ = (0, 0, 35)
    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:rotateXYZ"]
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (1, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (1, 2, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (1, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 2, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (1, 0, 0), (0, 2, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1), (1, 1, 1)]
    }
}
"#;

    /// The twist angle of a point's SO3 delta in its context, in radians.
    fn twist(editor: &Editor, id: PointId) -> f32 {
        let point = editor.find_point(id).expect("a point");
        let Some(controller) = point.current_controller() else {
            return f32::NAN;
        };
        match &controller.data {
            DataEnum::SO3 { context, data } => data.decompose_in(context).angle,
            DataEnum::R3 { .. } | DataEnum::R1 { .. } => f32::NAN,
        }
    }

    /// The bone a point's SO3 drives, in the world.
    fn bone(editor: &Editor, id: PointId) -> Vec3 {
        let (context, edited) = so3(editor, id);
        (context.linear * (edited * context.axis)).normalize_or_zero()
    }

    /// A point's SO3 context and data.
    fn so3(editor: &Editor, id: PointId) -> (SO3Context, Quat) {
        let point = editor.find_point(id).expect("a point");
        match &point
            .current_controller()
            .expect("a current controller")
            .data
        {
            DataEnum::SO3 { context, data } => (*context, data.rotation),
            DataEnum::R3 { .. } | DataEnum::R1 { .. } => {
                panic!("the fixture's current controller is SO3")
            }
        }
    }

    /// Opens a written fixture and refreshes the editor from it.
    fn rig(name: &str, text: &str) -> (Character, Editor, std::path::PathBuf, std::path::PathBuf) {
        let directory =
            std::env::temp_dir().join(format!("agent-animation-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join(format!("{name}.usda"));
        std::fs::write(&target, text).expect("write the asset");
        let character = Character::open(&target).expect("open the copy");
        (character, fresh_editor(), target, directory)
    }

    fn fresh_editor() -> Editor {
        Editor::new(BTreeMap::from([(
            SCHEMA_ID,
            agent_editor::Schema::new([agent_editor::Color::ORANGE, agent_editor::Color::PURPLE]),
        )]))
    }

    #[test]
    fn the_controller_axis_follows_the_stick_not_the_rig_axes() {
        // Bones on +X and +Y, and the clip sitting on its rest pose: the
        // controller's Z has to be the stick (the bone the joint drives), and
        // at rest there is nothing to swing.
        let (mut character, mut editor, _target, directory) = rig("lbones", L_BONE_RIG);
        character.refresh_editor(&mut editor).expect("refresh");

        for (joint, stick) in [(0u32, Vec3::X), (1, Vec3::Y), (2, Vec3::Y)] {
            let (context, data) = so3(&editor, PointId::new(joint + 1));
            assert!(
                (context.linear * context.axis - stick).length() < 1.0e-3,
                "joint {joint}: the context's Z is the stick, got {:?}",
                context.linear * context.axis
            );
            assert!(
                // f32: the joint frame from the chain and the one out of the
                // bind matrix agree to about a milliradian.
                SO3::new(data).decompose_in(&context).angle.abs() < 3.0e-3,
                "joint {joint}: the rest pose has no swing, got {} rad",
                SO3::new(data).decompose_in(&context).angle
            );
        }
        // The middle joint's rule is derived: the bone it drives, not the bone
        // that arrives (which is +X here).
        assert!(
            (so3(&editor, PointId::new(2)).0.linear * so3(&editor, PointId::new(2)).0.axis
                - Vec3::X)
                .length()
                > 0.5,
            "the parent bone is not what a child-bone rule picks"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn an_axis_rule_can_point_a_joint_along_its_parent_bone() {
        let (character, mut editor, _target, directory) = rig("lbones-parent", L_BONE_RIG);
        let axes = MainAxes::from_json(r#"{ "joints": { "Root/Bone": { "bone": "parent" } } }"#)
            .expect("the table parses");
        let mut character = character.with_axes(axes);
        character.refresh_editor(&mut editor).expect("refresh");

        let (context, data) = so3(&editor, PointId::new(2));
        assert!(
            (context.linear * context.axis - Vec3::X).length() < 1.0e-3,
            "the elbow follows the upper arm: {:?}",
            context.linear * context.axis
        );
        assert!(
            SO3::new(data).decompose_in(&context).angle.abs() < 3.0e-3,
            "still no swing at rest"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn an_axis_rule_can_give_an_explicit_world_axis() {
        let (character, mut editor, _target, directory) = rig("lbones-vector", L_BONE_RIG);
        let axes = MainAxes::from_json(r#"{ "joints": { "Root/Bone": { "vector": [0, 0, 1] } } }"#)
            .expect("the table parses");
        let mut character = character.with_axes(axes);
        character.refresh_editor(&mut editor).expect("refresh");

        let (context, _) = so3(&editor, PointId::new(2));
        assert!(
            (context.linear * context.axis - Vec3::Z).length() < 1.0e-3,
            "an explicit vector is used as given: {:?}",
            context.linear * context.axis
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_human_rig_ships_the_axes_its_bones_need() {
        // The sidecar beside the asset: the head follows its neck (its own bones
        // lead to the eyes), the elbows follow the upper arm, and everything else
        // follows the bone it drives — which puts the shoulders' stick along the
        // horizontal upper arm, as a T-pose asks for.
        let character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        let skeleton = &character.scene().skeletons[0];
        let axes = character.axes();
        let axis = |name: &str| {
            let joint = skeleton
                .joints
                .iter()
                .position(|joint| joint == name)
                .unwrap_or_else(|| panic!("no joint {name}"));
            axes.axis(skeleton, joint)
                .unwrap_or_else(|| panic!("no axis for {name}"))
                .normalize()
        };

        assert_eq!(
            axes.rule("Hips/Torso/Chest/UpChest/Neck/Head"),
            AxisRule::ParentBone
        );
        assert!(
            (axis("Hips/Torso/Chest/UpChest/Neck/Head") - Vec3::Z).length() < 0.1,
            "the head's stick is up the neck: {:?}",
            axis("Hips/Torso/Chest/UpChest/Neck/Head")
        );

        let shoulder = axis("Hips/Torso/Chest/UpChest/RShldr");
        assert!(
            shoulder.z.abs() < 0.2 && shoulder.x.abs() > 0.8,
            "the shoulder's stick is the horizontal upper arm: {shoulder:?}"
        );
        assert!(
            (axis("Hips/Torso/Chest/UpChest/LShldr") + shoulder).length() < 0.3,
            "and the two shoulders mirror each other"
        );
    }

    #[test]
    fn the_stick_is_mounted_in_the_parent_not_in_the_world() {
        // Rotate only the root: the bone below it swings, and the stick has to
        // swing with it — mounted in the world it would keep pointing where the
        // limb was at rest, which is what "the axis still points outwards" was.
        let tilted = L_BONE_RIG
            .replace(
                "0: [(1, 0, 0, 0), (1, 0, 0, 0), (1, 0, 0, 0)]",
                "0: [(0.707107, 0, 0, 0.707107), (1, 0, 0, 0), (1, 0, 0, 0)]",
            )
            .replace(
                "0: [(0, 0, 0), (2, 0, 0), (0, 3, 0)]",
                "0: [(0, 0, 0), (2, 0, 0), (0, 3, 0)]",
            );
        let (mut character, mut editor, _target, directory) = rig("lbones-tilted", &tilted);
        character.refresh_editor(&mut editor).expect("refresh");

        // The root turned a quarter turn about Z, so the stick (+Y at rest) now
        // points along -X.
        let (context, data) = so3(&editor, PointId::new(2));
        assert!(
            SO3::new(data).decompose_in(&context).angle.abs() < 3.0e-3,
            "the joint did not move relative to its parent, so it has no swing: {} rad",
            SO3::new(data).decompose_in(&context).angle
        );
        let stick = context.linear * context.axis;
        assert!(
            (stick + Vec3::X).length() < 0.05,
            "and its stick came along with the parent: {stick:?}"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_swing_drag_keeps_the_twist_even_on_a_mirrored_joint() {
        // A rig's right side carries `scale = [-1, -1, -1]`, which makes the
        // joint's world matrix a reflection. A rotation read out of that matrix
        // disagrees with the product of the rig's own rotations, so writing the
        // edited world back as `parent⁻¹ · world` turned some of the swing into
        // twist: 0.2 rad per drag on this asset.
        let directory =
            std::env::temp_dir().join(format!("agent-animation-mirror-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("mirrored.usda");
        std::fs::write(&target, MIRRORED_RIG).expect("write the asset");

        let mut character = Character::open(&target).expect("open the copy");
        let mut editor = Editor::new(BTreeMap::from([(
            SCHEMA_ID,
            agent_editor::Schema::new([agent_editor::Color::ORANGE]),
        )]));
        character.refresh_editor(&mut editor).expect("refresh");

        let view = agent_editor::View {
            width: 960,
            height: 720,
            view_projection: agent_editor::OrbitCamera::default()
                .view_projection(960, 720)
                .to_cols_array(),
        };
        // The fixture gives a twist to joints 1 and 2 only; the root sits at
        // rest, which is the premise the assertion below needs.
        for joint in [1u32, 2] {
            let id = PointId::new(joint + 1);
            let before = twist(&editor, id);
            assert!(
                before.abs() > 0.1,
                "the fixture has a twist to keep: {before}"
            );

            editor.on_input(
                agent_editor::InputEvent::CursorMoved { x: 480.0, y: 360.0 },
                view,
            );
            editor.interaction_mut().set_snapped(Some(Hit::Point(id)));
            editor.on_input(
                agent_editor::InputEvent::PointerButton {
                    button: agent_editor::PointerButton::Primary,
                    pressed: true,
                },
                view,
            );
            editor.on_input(
                agent_editor::InputEvent::CursorMoved { x: 505.0, y: 372.0 },
                view,
            );
            let dragged = twist(&editor, id);
            assert!(
                (dragged - before).abs() < 1.0e-5,
                "no key held is swing only: {before} -> {dragged}"
            );

            let point = editor.find_point(id).cloned().expect("the dragged point");
            character.commit_editor(&point).expect("commit");
            character.refresh_editor(&mut editor).expect("refresh");
            let committed = twist(&editor, id);
            assert!(
                (committed - before).abs() < 1.0e-4,
                "and the key it authored keeps it: {before} -> {committed}"
            );
            editor.on_input(
                agent_editor::InputEvent::PointerButton {
                    button: agent_editor::PointerButton::Primary,
                    pressed: false,
                },
                view,
            );
        }
        std::fs::remove_dir_all(&directory).ok();
    }

    /// Two right-side joints mirrored with `scale = (-1, -1, -1)` (the same trick
    /// as the human rig), with the bones on the joints' own X and a twist about
    /// X on each — so the twist is about the stick, wherever the rig put it.
    const MIRRORED_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)

def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Right", "Root/Right/Tip"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (-1, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (2, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Right", "Root/Right/Tip"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (1, 0, 0), (2, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (0.955336, 0.295520, 0, 0), (0.980067, 0.198669, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (-1, -1, -1), (1, 1, 1)]
    }
}
"#;

    /// An L-shaped chain: the parent bone of `Root/Bone` runs along +X, the bone
    /// it drives along +Y — so a rule table has something to choose between.
    const L_BONE_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)

def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (2, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (2, 3, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (2, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 3, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (2, 0, 0), (0, 3, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1), (1, 1, 1)]
    }
}
"#;

    #[test]
    fn edited_controller_data_reaches_the_usd_stage() {
        let directory =
            std::env::temp_dir().join(format!("agent-animation-commit-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("skin_character.usda");
        std::fs::copy(example("skin_character.usda"), &target).expect("copy the asset");

        {
            let mut character = Character::open(&target).expect("open the copy");
            let mut editor = Editor::new(BTreeMap::from([(
                SCHEMA_ID,
                agent_editor::Schema::new([agent_editor::Color::ORANGE]),
            )]));
            // The second joint's key point: the handle that edits that key.
            let key = open_key_point(&mut character, &mut editor, 1);

            // Turn it a quarter turn about +Z, the way a SO3 controller drag
            // leaves it.
            {
                let point = editor.find_point_mut(key.id).expect("the key point");
                let controller = point.controllers.get_mut(1).expect("an SO3 controller");
                if let DataEnum::SO3 { data, .. } = &mut controller.data {
                    *data = SO3::new(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
                }
            }
            let point = editor.find_point(key.id).cloned().expect("the key point");

            assert!(
                character.commit_editor(&point).expect("commit"),
                "the key point authored its key"
            );
            assert!(character.is_dirty(), "the commit authored a key");
            let pose = character.evaluate();
            let local = pose.skeletons[0].local[1];
            // USD order is (w, x, y, z).
            assert!(
                (local.rotation[0] - 0.5f64.sqrt()).abs() < 1.0e-5,
                "{local:?}"
            );
            assert!(
                (local.rotation[3] - 0.5f64.sqrt()).abs() < 1.0e-5,
                "{local:?}"
            );
            character.save().expect("save");
            assert!(!character.is_dirty(), "saving clears the authored set");
        }

        let reopened = Character::open(&target).expect("reopen");
        let local = reopened.evaluate().skeletons[0].local[1];
        assert!(
            (local.rotation[0] - 0.5f64.sqrt()).abs() < 1.0e-5,
            "{local:?}"
        );
        assert!(
            (local.rotation[3] - 0.5f64.sqrt()).abs() < 1.0e-5,
            "{local:?}"
        );
        assert_eq!(local.scale, [1.0, 1.0, 1.0], "scale untouched");
        std::fs::remove_dir_all(&directory).ok();
    }

    /// The R3 segment a point shows ends on the joint it belongs to.
    ///
    /// The editor draws data `E` in context `C` as `C · E`. On a mirrored joint
    /// the parent's frame and the parent's own coordinates differ by a
    /// reflection, so a run that hands the rig's raw translation to the editor
    /// draws the segment somewhere else: on this fixture it ended at `x = +3`
    /// while the joint sat at `x = -1`, and a drag along a handle sent the joint
    /// the other way.
    fn assert_r3_segments_end_on_their_joints(character: &Character, editor: &Editor) {
        let pose = character.evaluate();
        let pose = &pose.skeletons[0];
        let mut stack = vec![editor.root().expect("a root point").clone()];
        let mut seen = 0;
        while let Some(point) = stack.pop() {
            let joint = (point.id.0 - 1) as usize;
            let truth = pose.world[joint].w_axis.truncate();
            assert!(
                (point.position.translation - truth).length() < 1.0e-3,
                "the point the editor picks is the joint: {} {:?} vs {truth:?}",
                character.scene.skeletons[0].joints[joint],
                point.position.translation
            );
            for controller in &point.controllers {
                if let DataEnum::R3 { context, data } = controller.data {
                    let shown = context.to_world(data.translation);
                    assert!(
                        (shown - truth).length() < 1.0e-3,
                        "{}: the R3 segment ends at {shown:?}, the joint is at {truth:?}",
                        character.scene.skeletons[0].joints[joint]
                    );
                    seen += 1;
                }
            }
            stack.extend(point.children.iter().cloned());
        }
        assert!(seen > 0, "the rig has R3 controllers to check");
    }

    /// The equation the new controller context rests on.
    ///
    /// `linear = parent linear · rest rotation · scale` is a constant per joint,
    /// and `edited = rest rotation⁻¹ · local rotation` is the joint's own motion.
    /// Their product, with the joint's own scale between them, must be the    /// joint's current world basis — that is what makes
    /// "edited is the rig's own delta" true rather than a proxy, and what lets the
    /// editor draw and drag in one frame. It holds while the joint's own scale is
    /// uniform, which is the only thing `linear` cannot carry (a non-uniform one
    /// would have to be a field of its own).
    fn assert_linear_times_edited_is_the_world(character: &Character) {
        let (definition, pose) = character.selected().expect("selected");
        let mut checked = 0;
        for joint in 0..definition.joints.len() {
            let rest = JointPose::from_matrix(definition.rest_local[joint]);
            let scale = Mat3::from_diagonal(Vec3::from_array(rest.scale.map(|value| value as f32)));
            let rest_rotation = quat(rest.rotation);
            let parent = match usize::try_from(definition.parents[joint]) {
                Ok(parent) if parent < joint => Mat3::from_mat4(pose.world[parent]),
                _ => Mat3::from_mat4(definition.to_world),
            };
            // The rotation part and the joint's own scale, kept apart: the edit
            // goes between them, because a joint turns its scale with it.
            let linear = parent * Mat3::from_quat(rest_rotation);
            let edited = rest_rotation.conjugate() * quat(pose.local[joint].rotation);
            let shown = linear * Mat3::from_quat(edited) * scale;
            let world = Mat3::from_mat4(pose.world[joint]);
            let error = (shown - world)
                .to_cols_array()
                .iter()
                .fold(0.0f32, |worst, value| worst.max(value.abs()));
            assert!(
                error < 1.0e-3,
                "{}: linear·edited·scale is {error} off the world basis",
                definition.joints[joint]
            );
            checked += 1;
        }
        assert!(checked > 0, "the rig has joints to check");
    }

    #[test]
    fn the_rest_frame_times_the_joint_delta_is_the_world_basis() {
        // Clip-driven, on a rig whose right side is mirrored.
        let human = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        assert_linear_times_edited_is_the_world(&human);

        // Rest-driven: the whole pose comes back through the decomposition.
        let (rest, _editor, _target, directory) = rig("delta-identity", NO_CLIP_MIRRORED_RIG);
        assert_linear_times_edited_is_the_world(&rest);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// Every joint's swing follows the cursor — on both sides of a mirrored rig.
    ///
    /// This is the property the SO3 refactor must keep: it currently holds
    /// because the whole path is a conjugation (`C⁻¹·E`, tilt, `C·…`), so a
    /// mirror cannot flip it. When the data becomes the joint's own delta and
    /// the frame carries the rig's linear map, the same test is the proof that
    /// the new mapping did not turn the swing around.
    #[test]
    fn a_swing_drag_moves_every_bone_towards_the_cursor() {
        let mut character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        let mut editor = fresh_editor();
        character.refresh_editor(&mut editor).expect("refresh");
        let camera = agent_editor::OrbitCamera::default();
        let view = agent_editor::View {
            width: 960,
            height: 720,
            view_projection: camera.view_projection(960, 720).to_cols_array(),
        };
        let (dx, dy) = (18.0, -14.0);
        let mut checked = 0;
        let joints = character
            .skeletons()
            .first()
            .map(|s| s.joints.len())
            .unwrap_or(0);
        for joint in 0..joints {
            // The joint is a switch; what a hand swings is the key point its
            // switch opens, read at that key's time.
            let key = open_key_point(&mut character, &mut editor, joint);
            let pose = character.evaluate();
            let pose = &pose.skeletons[0];
            let id = key.id;
            // A key point reads as its position; `Tab` gives it the rotation,
            // which is what swings the bone.
            editor.on_input(
                agent_editor::InputEvent::CursorMoved { x: 480.0, y: 360.0 },
                view,
            );
            editor.interaction_mut().set_snapped(Some(Hit::Point(id)));
            editor.on_input(
                agent_editor::InputEvent::Key {
                    key: agent_editor::Key::Tab,
                    pressed: true,
                },
                view,
            );
            let origin = pose.world[joint].w_axis.truncate();
            let depth = agent_editor::CameraMath::depth_of(&camera, origin);
            let wanted =
                agent_editor::CameraMath::screen_delta_to_world(&camera, dx, dy, depth, 720);
            let bone = self::bone(&editor, id);
            let perpendicular = wanted - bone * wanted.dot(bone);
            if perpendicular.length() < 1.0e-3 {
                // The bone already points at the cursor: a swing cannot follow
                // it, and there is nothing to check.
                continue;
            }
            editor.on_input(
                agent_editor::InputEvent::CursorMoved { x: 480.0, y: 360.0 },
                view,
            );
            editor.interaction_mut().set_snapped(Some(Hit::Point(id)));
            editor.on_input(
                agent_editor::InputEvent::PointerButton {
                    button: agent_editor::PointerButton::Primary,
                    pressed: true,
                },
                view,
            );
            editor.on_input(
                agent_editor::InputEvent::CursorMoved {
                    x: 480.0 + dx,
                    y: 360.0 + dy,
                },
                view,
            );
            let moved = self::bone(&editor, id) - bone;
            editor.on_input(
                agent_editor::InputEvent::PointerButton {
                    button: agent_editor::PointerButton::Primary,
                    pressed: false,
                },
                view,
            );
            let alignment = moved
                .normalize_or_zero()
                .dot(perpendicular.normalize_or_zero());
            assert!(
                alignment > 0.9,
                "joint {joint}: the bone went {alignment:.2} along the cursor's perpendicular"
            );
            checked += 1;
        }
        // The rest point their bones at the cursor already, where a swing has
        // nothing to follow. The key points sit at the walk's first played key,
        // where rather more of them do.
        assert!(checked > 20, "only {checked} joints had a swing to check");
    }

    /// A reflection cannot be a rotation, so `glam` splits it: the rotation comes
    /// back with a half turn about X folded in, and the X scale carries the sign.
    /// `HALF_TURN_X` in this file is that fold, not a guess about where a rig puts
    /// its bones — if glam ever changes the convention, this is the test that says
    /// so, and the frame/writeback pairs are the ones that break.
    #[test]
    fn a_non_uniform_joint_scale_still_composes() {
        // A joint turns its own scale with it, so the edit must be composed
        // between the rotation and the scale. Folded into one matrix the two
        // would only agree when the scale is uniform.
        let skewed = NO_CLIP_MIRRORED_RIG.replace(
            "((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1))",
            "((-2, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1))",
        );
        let (mut character, mut editor, _target, directory) = rig("skewed", &skewed);
        character.refresh_editor(&mut editor).expect("refresh");
        let rest = JointPose::from_matrix(character.scene.skeletons[0].rest_local[1]);
        assert!(
            (rest.scale[0].abs() - rest.scale[1].abs()).abs() > 0.5,
            "the premise: the joint's scale is not uniform: {:?}",
            rest.scale
        );
        assert_linear_times_edited_is_the_world(&character);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_mirror_is_decomposed_as_a_half_turn_about_x() {
        let rotation = Quat::from_rotation_y(0.3) * Quat::from_rotation_x(0.2);
        let mirrored = Mat4::from_quat(rotation) * Mat4::from_scale(Vec3::new(-1.0, -1.0, -1.0));
        let (scale, decomposed, _) = mirrored.to_scale_rotation_translation();
        assert!(
            (scale - Vec3::new(-1.0, 1.0, 1.0)).length() < 1.0e-6,
            "the sign lands on X alone: {scale:?}"
        );
        assert!(
            (rotation * Quat::from_xyzw(1.0, 0.0, 0.0, 0.0)).angle_between(decomposed) < 1.0e-6,
            "and a half turn comes out of the rotation"
        );
    }

    /// The editor's frame for a joint is the rotation its world matrix reports —
    /// however that pose was produced.
    ///
    /// There are two ways into `pose.local`: a clip's own quaternions, and a rest
    /// matrix squeezed back into `T * R * S`. They disagree by half a turn on a
    /// mirrored joint unless the decomposition puts the mirror back where the rig
    /// had it, and half a turn is exactly what a rigger notices: the arrow points
    /// backwards at rest, before anything has been dragged.
    fn assert_the_frame_is_the_world_rotation(character: &Character, editor: &Editor) {
        let pose = character.evaluate();
        let pose = &pose.skeletons[0];
        let definition = &character.scene.skeletons[0];
        // Nothing is animating these rigs: every joint's edited rotation must be
        // the identity, and its rest basis must still be the rig's true one.
        for joint in 0..definition.joints.len() {
            let id = PointId::new(joint as u32 + 1);
            let (context, edited) = so3(editor, id);
            let swing = SO3::new(edited).decompose_in(&context);
            assert!(
                swing.angle.to_degrees().abs() < 0.2,
                "{}: {:.1} deg of swing at rest",
                definition.joints[joint],
                swing.angle.to_degrees()
            );
            let rest = JointPose::from_matrix(definition.rest_local[joint]);
            // At rest the context's own basis is the rig's basis.
            let shown = context.rest();
            let error = (shown - Mat3::from_mat4(pose.world[joint]))
                .to_cols_array()
                .iter()
                .fold(0.0f32, |worst, value| worst.max(value.abs()));
            assert!(
                error < 1.0e-2,
                "{}: the context is not the rig's own basis ({error})",
                definition.joints[joint]
            );
        }
    }
    #[test]
    fn a_rest_pose_mirror_does_not_turn_into_a_swing() {
        // No clip: every joint is the rest pose, so every one comes back through
        // the matrix decomposition rather than out of a quaternion track.
        let (mut character, mut editor, _target, directory) =
            rig("rest-mirrored", NO_CLIP_MIRRORED_RIG);
        character.refresh_editor(&mut editor).expect("refresh");
        assert_the_frame_is_the_world_rotation(&character, &editor);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_mirrored_skeleton_world_does_not_turn_into_a_swing() {
        // The mirror can sit above the skeleton too (`to_world`), not only in a
        // joint's scale. Both end up in the chain's parity, so both used to pick
        // up a second half turn.
        let mirrored = NO_CLIP_MIRRORED_RIG.replace(
            "    def Skeleton \"Rig\"",
            "    matrix4d xformOp:transform = ((-1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
    uniform token[] xformOpOrder = [\"xformOp:transform\"]
    def Skeleton \"Rig\"",
        );
        let (mut character, mut editor, _target, directory) = rig("mirrored-world", &mirrored);
        character.refresh_editor(&mut editor).expect("refresh");
        assert!(
            character.scene.skeletons[0].to_world.determinant() < 0.0,
            "the premise: the skeleton's place in the world is mirrored"
        );
        assert_the_frame_is_the_world_rotation(&character, &editor);
        std::fs::remove_dir_all(&directory).ok();
    }

    const NO_CLIP_MIRRORED_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)

def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Right", "Root/Right/Tip"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (-1, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, -1, 0), (1, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (2, 0, 0, 1))
        ]
    }
}
"#;

    #[test]
    fn the_r3_segment_ends_on_its_joint() {
        let mut human = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        let mut editor = fresh_editor();
        human.refresh_editor(&mut editor).expect("refresh");
        assert_r3_segments_end_on_their_joints(&human, &editor);

        let (mut mirrored, mut editor, _target, directory) = rig("r3-segment", MIRRORED_RIG);
        mirrored.refresh_editor(&mut editor).expect("refresh");
        assert_r3_segments_end_on_their_joints(&mirrored, &editor);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A drag on one of a joint's key points moves the joint by exactly what
    /// the handle asked for, in the world — and the key it authors keeps it
    /// there.
    ///
    /// This is the half the R3 mirror bug failed: the handle said `+x` in the
    /// controller's frame and the joint went `-x` in the world, on every joint of
    /// a mirrored limb (the whole right side of this rig).
    fn assert_a_drag_lands_where_it_points(
        character: &mut Character,
        editor: &mut Editor,
        joint: usize,
        delta: Vec3,
    ) {
        let key = open_key_point(character, editor, joint);
        let before = character.evaluate().skeletons[0].clone();
        let mut point = editor
            .find_point(key.id)
            .cloned()
            .expect("the dragged point");
        let controller = point
            .controllers
            .iter_mut()
            .find_map(|controller| match &mut controller.data {
                DataEnum::R3 { context, data } => Some((*context, data)),
                DataEnum::SO3 { .. } | DataEnum::R1 { .. } => None,
            })
            .expect("an R3 controller");
        let (frame, data) = controller;
        data.drag(delta, agent_editor::AxisConstraint::X, Quat::IDENTITY);
        // The promise: a step of `delta` in the controller's frame moves the
        // joint by the frame's own map of it — a reflection on a mirrored rig.
        let promised = frame.vector(delta);

        assert!(
            character.commit_editor(&point).expect("commit"),
            "the key point authored its key"
        );
        let after = character.evaluate().skeletons[0].clone();
        let moved = after.world[joint].w_axis.truncate() - before.world[joint].w_axis.truncate();
        assert!(
            (moved - promised).length() < 1.0e-3,
            "{}: the handle asked for {promised:?}, the joint went {moved:?}",
            character.scene.skeletons[0].joints[joint]
        );
        // And the parent did not come along for the ride: only this joint moved.
        assert!(moved.length() > 1.0e-3, "the drag moved something");
    }

    #[test]
    fn a_drag_moves_the_joint_where_the_handle_points() {
        let delta = Vec3::X * 0.05;

        let (mut mirrored, mut editor, _target, directory) = rig("r3-drag", MIRRORED_RIG);
        mirrored.refresh_editor(&mut editor).expect("refresh");
        // The joint under the mirrored parent, and a joint under a plain one.
        assert_a_drag_lands_where_it_points(&mut mirrored, &mut editor, 2, delta);
        assert_a_drag_lands_where_it_points(&mut mirrored, &mut editor, 1, delta);
        std::fs::remove_dir_all(&directory).ok();

        let directory = std::env::temp_dir().join(format!(
            "agent-animation-r3-drag-human-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("HumanFemale.walk.usdc");
        std::fs::copy(example("HumanFemale.walk.usdc"), &target).expect("copy the asset");
        let mut human = Character::open(&target).expect("open the copy");
        let mut editor = fresh_editor();
        human.refresh_editor(&mut editor).expect("refresh");
        let arm = human.scene.skeletons[0]
            .joints
            .iter()
            .position(|name| name == "Hips/Torso/Chest/UpChest/RShldr/RArm")
            .expect("the right arm");
        assert_a_drag_lands_where_it_points(&mut human, &mut editor, arm, delta);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// `Root/Bone` travels along Y and swings its bone — a child one unit along
    /// +Z — a quarter turn about X. The two components are keyed at their own
    /// times: translation at 0, 1 and 2, rotation at 0 and 2.
    const CURVE_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 1, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 1, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0), (0, 0, 1)],
            1: [(0, 0, 0), (0, 2, 0), (0, 0, 1)],
            2: [(0, 0, 0), (0, 0, 0), (0, 0, 1)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0), (1, 0, 0, 0)],
            2: [(1, 0, 0, 0), (0.70710678, 0.70710678, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1), (1, 1, 1)]
    }
}
"#;

    /// The same rig with a second animation prim. It is discovered as another
    /// clip even though the skeleton's authored animation source is the first.
    fn two_clip_rig() -> String {
        CURVE_RIG.replace(
            "    def SkelAnimation \"Anim\"\n",
            r#"    def SkelAnimation "Other"
    {
        uniform token[] joints = ["Root", "Root/Bone", "Root/Bone/Tip"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (3, 0, 0), (0, 0, 1)],
            1: [(0, 0, 0), (3, 2, 0), (0, 0, 1)],
            2: [(0, 0, 0), (3, 0, 0), (0, 0, 1)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0), (1, 0, 0, 0)],
            2: [(1, 0, 0, 0), (0.70710678, 0, 0, 0.70710678), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1), (1, 1, 1)]
    }

    def SkelAnimation "Anim"
"#,
        )
    }

    /// The node points of the curves on screen, in the order the tree holds    /// them: translation keys, then rotation keys.
    fn nodes(character: &Character) -> Vec<Point> {
        character
            .curves()
            .iter()
            .flat_map(|curves| curves.nodes.iter().map(|node| node.point.clone()))
            .collect()
    }

    /// Opens one joint's switch and hands back its first key point, with the
    /// clip moved to that key's time: the handle a curve offers, and the only
    /// thing that edits a key.
    fn open_key_point(character: &mut Character, editor: &mut Editor, joint: usize) -> Point {
        character.set_curve_joint(Some(joint));
        let node = character
            .curves()
            .first()
            .and_then(|curves| curves.nodes.first())
            .cloned()
            .expect("a key point");
        character.set_time(node.time);
        character.refresh_editor(editor).expect("refresh");
        node.point
    }

    #[test]
    fn a_curve_runs_through_every_one_of_its_keys() {
        let (mut character, _editor, _target, directory) = rig("curve-nodes", CURVE_RIG);
        character.set_curve_joint(Some(1));
        // The arrow and dial the controller draws, at lengths this test chooses.
        character.set_gizmo_lengths(1.0, 0.5);
        let curves = character.curves_of(1).expect("the bone's curves");
        assert_eq!(curves.joint, 1);
        let (translation, rotation) = (&curves.translation, &curves.rotation);

        // One point per key time: three, because translation is keyed at 0, 1
        // and 2 and rotation at 0 and 2.
        assert_eq!(
            curves
                .nodes
                .iter()
                .map(|node| node.time)
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0]
        );
        // The markers are the rotation keys' swing and twist.
        assert_eq!(
            curves
                .markers
                .iter()
                .map(|markers| markers.time)
                .collect::<Vec<_>>(),
            vec![0.0, 2.0]
        );

        // A point is the joint at its key's time — T is where the joint is.
        let close = |left: Vec3, right: Vec3| {
            assert!((left - right).length() < 1.0e-4, "{left} vs {right}")
        };
        close(curves.nodes[0].position, Vec3::ZERO);
        close(curves.nodes[1].position, Vec3::new(0.0, 2.0, 0.0));
        close(curves.nodes[2].position, Vec3::ZERO);

        // R is the trail of the stick arrow: one unit out along it here, which
        // a quarter turn about X takes from +Z to -Y.
        close(
            *rotation.points.first().expect("a first point"),
            Vec3::new(0.0, 0.0, 1.0),
        );
        close(
            *rotation.points.last().expect("a last point"),
            Vec3::new(0.0, -1.0, 0.0),
        );
        let reach = 1.0;
        close(curves.markers[0].swing, Vec3::new(0.0, 0.0, reach));
        close(curves.markers[1].swing, Vec3::new(0.0, -reach, 0.0));
        // The swing marker is on the curve, and the twist marker on the dial —
        // half a unit out, at the twist angle (identity here, so on `u`).
        for markers in &curves.markers {
            assert!((markers.swing.distance(markers.position) - reach).abs() < 1.0e-4);
            assert!((markers.twist.distance(markers.position) - 0.5).abs() < 1.0e-4);
            assert_eq!(markers.twist_angle, 0.0);
        }

        // The curves are sampled between the keys: eight steps a translation
        // segment, and a tenth of a radian a step for the quarter turn. The
        // twist trail is sampled with the swing, so it has one point per step
        // and one angle per point.
        assert_eq!(translation.points.len(), 2 * 8 + 1);
        assert_eq!(rotation.points.len(), 16 + 1);
        assert_eq!(curves.twist.points.len(), rotation.points.len());
        assert_eq!(curves.twist.angles.len(), curves.twist.points.len());
        assert_eq!(curves.twist.angles[0], 0.0);
        assert!(curves.twist.angles.iter().all(|angle| angle.is_finite()));
        // The trail starts and ends on the keys' twist markers.
        close(
            *curves.twist.points.first().expect("a twist"),
            curves.markers[0].twist,
        );
        close(
            *curves.twist.points.last().expect("a twist"),
            curves.markers[curves.markers.len() - 1].twist,
        );
        // Half way, at t = 1, the joint is at its middle translation key and
        // the stick is half way through its turn: `45°` about X.
        close(translation.points[8], Vec3::new(0.0, 2.0, 0.0));
        let half = std::f32::consts::FRAC_1_SQRT_2;
        close(
            rotation.points[8],
            Vec3::new(0.0, 2.0 - reach * half, reach * half),
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn every_key_point_is_a_controller_for_its_own_time() {
        let (mut character, _editor, _target, directory) = rig("curve-controllers", CURVE_RIG);
        character.set_curve_joint(Some(1));
        character.set_gizmo_lengths(1.0, 0.5);
        let curves = character.curves_of(1).expect("the bone's curves");

        for (key, node) in curves.nodes.iter().enumerate() {
            assert_eq!(node.point.id, node_point_id(1, key).expect("an id"));
            assert_eq!(node.point.position.translation, node.position);
            assert_eq!(node.point.controllers.len(), 2, "R3 and SO3, as the joint");
            assert_eq!(
                node.point.current_controller,
                Index::new(0),
                "a position point"
            );

            // The R3 handle the editor draws for it ends on the point.
            let DataEnum::R3 { context, data } = node.point.controllers[0].data else {
                panic!("the first controller is R3")
            };
            assert!((context.to_world(data.translation) - node.position).length() < 1.0e-5);

            // Its SO3 draws the stick this key has: the swing marker is the
            // arrow's tip, so the marker and the controller agree.
            let DataEnum::SO3 { context, data } = node.point.controllers[1].data else {
                panic!("the second controller is SO3")
            };
            let stick = (context.world(data.rotation) * context.axis).normalize_or_zero();
            let swing = curves
                .markers
                .iter()
                .find(|markers| markers.time == node.time);
            if let Some(markers) = swing {
                let offset = markers.swing - markers.position;
                assert!((offset.normalize_or_zero() - stick).length() < 1.0e-4);
                assert!((offset.length() - 1.0).abs() < 1.0e-4);
            }
        }
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn dragging_a_translation_point_moves_that_key_and_no_other() {
        let (mut character, _editor, _target, directory) = rig("curve-drag-t", CURVE_RIG);
        character.set_curve_joint(Some(1));
        // Somewhere else on the clip: the point keys its own time, not this one.
        character.set_time(0.5);
        let before = character.scene().clips[0].tracks[1].clone();
        // The point at t = 1: the middle of the three key times.
        let node = character.curves()[0].nodes[1].clone();
        assert_eq!(node.time, 1.0);
        let mut point = node.point.clone();
        let DataEnum::R3 { context, mut data } = point.controllers[0].data else {
            panic!("an R3 controller")
        };
        let delta = Vec3::new(0.5, 0.0, -0.25);
        data.drag(
            delta,
            agent_editor::AxisConstraint::default(),
            Quat::IDENTITY,
        );
        point.controllers[0].data = DataEnum::R3 { context, data };
        let promised = context.vector(delta);

        character.commit_editor(&point).expect("commit the point");

        let track = &character.scene().clips[0].tracks[1];
        assert_eq!(track.translations.values[1], [0.5, 2.0, -0.25]);
        assert_eq!(track.translations.times, before.translations.times);
        assert_eq!(track.translations.values[0], before.translations.values[0]);
        assert_eq!(track.translations.values[2], before.translations.values[2]);
        // A translation key says nothing about rotation: no key is invented.
        assert_eq!(track.rotations, before.rotations);
        assert!(character.is_dirty());

        // The point sits where the key now puts the joint, the curve runs
        // through it, and the pose at the key's time agrees.
        let curves = &character.curves()[0];
        let moved = &curves.nodes[1];
        assert!((moved.position - (node.position + promised)).length() < 1.0e-5);
        assert_eq!(curves.translation.points[8], moved.position);
        let at_key = character.scene().evaluate(0, 1.0).world[1]
            .w_axis
            .truncate();
        assert!((at_key - moved.position).length() < 1.0e-5);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn dragging_a_rotation_point_turns_the_joint_at_that_key() {
        let (mut character, _editor, _target, directory) = rig("curve-drag-r", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let before = character.scene().clips[0].tracks[1].clone();
        // The point at t = 2, where the rotation is keyed.
        let node = character.curves()[0].nodes[2].clone();
        assert_eq!(node.time, 2.0);
        let mut point = node.point.clone();
        // `Tab` to the rotation, as the editor does.
        point.current_controller = Index::new(1);
        let DataEnum::SO3 { context, mut data } = point.controllers[1].data else {
            panic!("an SO3 controller")
        };
        // Swing the stick — at -Y now — all the way onto +X.
        data.swing_towards_in(&context, Vec3::X, 1.0);
        point.controllers[1].data = DataEnum::SO3 { context, data };

        character.commit_editor(&point).expect("commit the point");

        let track = &character.scene().clips[0].tracks[1];
        assert_eq!(
            track.translations, before.translations,
            "no translation key moved"
        );
        assert_eq!(track.rotations.times, before.rotations.times);
        assert_eq!(track.rotations.values[0], before.rotations.values[0]);
        assert_ne!(track.rotations.values[1], before.rotations.values[1]);

        // The marker has followed the stick: from the point, a step along +X.
        let curves = &character.curves()[0];
        let markers = curves
            .markers
            .iter()
            .find(|markers| markers.time == 2.0)
            .expect("the key's markers");
        let offset = markers.swing - markers.position;
        assert!((offset.normalize_or_zero() - Vec3::X).length() < 1.0e-4);
        assert!(offset.length() > 0.0, "and it is still a step out");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_switch_shows_its_joints_key_points_and_closes_only_itself() {
        let (mut character, mut editor, _target, directory) = rig("curve-tree", CURVE_RIG);
        assert!(character.curves().is_empty(), "no joint is on screen yet");
        character.refresh_editor(&mut editor).expect("refresh");

        // One group per joint, at the joint, each holding two groups of points
        // — the key points and the time curves' control points, both empty
        // until its switch is turned.
        let group_of = |editor: &Editor, joint: u32| -> agent_editor::Group {
            editor
                .groups()
                .iter()
                .find(|group| group.id == PointId::new(joint + 1))
                .cloned()
                .expect("the joint's group")
        };
        for joint in 0..3u32 {
            let group = group_of(&editor, joint);
            assert_eq!(group.sets.len(), 2, "keys, and the time curves' points");
            assert!(!group.open, "and it starts closed");
            assert!(group.visible().is_empty());
        }
        // The joint itself is data only: it is not a handle.
        assert!(
            !editor
                .root()
                .expect("a root")
                .find(PointId::new(2))
                .expect("the bone")
                .handle,
            "a joint draws nothing of its own"
        );
        assert!(character.open_joints().is_empty());

        // Clicking the bone's switch: the editor turns it, the app follows —
        // the curves are sampled, and the key points come out of the group.
        assert!(editor.toggle_group(PointId::new(2)));
        character.refresh_editor(&mut editor).expect("refresh");
        assert_eq!(character.open_joints(), [1]);
        let bone_nodes = nodes(&character)
            .iter()
            .map(|point| point.id)
            .collect::<Vec<_>>();
        assert_eq!(bone_nodes.len(), 3, "one point per key time");
        let bone = group_of(&editor, 1);
        assert!(bone.open, "the switch is on");
        assert_eq!(bone.visible().len(), 3);
        for id in &bone_nodes {
            assert!(bone.find(*id).is_some(), "every key point is in the group");
            assert_eq!(joint_of(*id), Some(1));
        }

        // Another joint's switch does not close it: a switch is its own, so the
        // root comes on screen beside the bone, both showing their key points.
        assert!(editor.toggle_group(PointId::new(1)));
        character.refresh_editor(&mut editor).expect("refresh");
        assert_eq!(character.open_joints(), [0, 1]);
        assert!(group_of(&editor, 1).open, "the bone's switch stayed on");
        let root = group_of(&editor, 0);
        assert!(root.open);
        assert_eq!(root.visible().len(), 3);
        for id in &bone_nodes {
            assert!(bone.find(*id).is_some());
        }
        assert_eq!(nodes(&character).len(), 3 + 3, "both joints' key points");

        // Turning the root's switch off leaves the bone's alone.
        assert!(editor.toggle_group(PointId::new(1)));
        character.refresh_editor(&mut editor).expect("refresh");
        assert_eq!(character.open_joints(), [1]);
        assert!(!group_of(&editor, 0).open);
        assert!(group_of(&editor, 1).open, "the bone is still on");
        assert_eq!(nodes(&character).len(), 3);

        // A joint the skeleton does not have leaves the screen as it was: a
        // switch on nothing is not a click.
        character.set_curve_joint(Some(1));
        character.set_curve_joint(Some(99));
        assert_eq!(character.open_joints(), [1]);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_curves_are_resampled_only_when_a_key_moves() {
        let (mut character, mut editor, _target, directory) = rig("curve-cache", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let sampled = character.curve_revision();

        // Time moving is what playback does, every frame: it changes no key.
        for time in [0.25, 1.0, 1.75] {
            character.set_time(time);
            character.refresh_editor(&mut editor).expect("refresh");
            assert_eq!(character.curve_revision(), sampled);
        }

        // A key moving does.
        let point = nodes(&character)[1].clone();
        character.commit_editor(&point).expect("commit");
        assert_eq!(character.curve_revision(), sampled + 1);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A stage whose animation is frames 1–3 while its keys are at 0, 2 and 4:
    /// the played range begins and ends between keys.
    const PLAYED_RANGE_RIG: &str = r#"#usda 1.0
(
    defaultPrim = "Character"
    metersPerUnit = 1
    upAxis = "Z"
    startTimeCode = 1
    endTimeCode = 3
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>

    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        uniform matrix4d[] bindTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
        uniform matrix4d[] restTransforms = [
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1)),
            ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))
        ]
    }

    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root", "Root/Bone"]
        float3[] translations.timeSamples = {
            0: [(0, 0, 0), (0, 0, 0)],
            2: [(0, 0, 0), (10, 0, 0)],
            4: [(0, 0, 0), (0, 0, 0)]
        }
        quatf[] rotations.timeSamples = {
            0: [(1, 0, 0, 0), (1, 0, 0, 0)]
        }
        half3[] scales = [(1, 1, 1), (1, 1, 1)]
    }
}
"#;

    #[test]
    fn a_curve_runs_over_the_played_range_and_only_its_keys_are_nodes() {
        let (mut character, _editor, _target, directory) = rig("curve-played", PLAYED_RANGE_RIG);
        character.set_curve_joint(Some(1));
        let curves = character.curves_of(1).expect("the bone's curves");

        // One key time of three is played; it is the only point.
        assert_eq!(curves.nodes.len(), 1);
        let node = &curves.nodes[0];
        assert_eq!(node.time, 2.0);
        assert!((node.position - Vec3::new(10.0, 0.0, 0.0)).length() < 1.0e-5);
        // The rotation is one key at 0, outside the played range: no curve and
        // no markers.
        assert!(curves.markers.is_empty());
        assert!(curves.rotation.points.is_empty());
        assert!(curves.twist.points.is_empty());

        // The curve starts and ends with the played range, not with the keys:
        // frames 1 and 3 are between the keys at 0, 2 and 4.
        let scene = character.scene();
        for (time, point) in [
            (
                1.0,
                curves.translation.points.first().expect("a first point"),
            ),
            (3.0, curves.translation.points.last().expect("a last point")),
        ] {
            let world = scene.joint_world(0, 1, time).expect("the bone");
            assert!((*point - world.w_axis.truncate()).length() < 1.0e-5);
        }
        assert!(
            curves
                .translation
                .points
                .iter()
                .any(|point| (*point - node.position).length() < 1.0e-5),
            "the curve goes through the node"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_node_for_a_key_that_is_gone_is_refused() {
        let (mut character, _editor, _target, directory) = rig("curve-missing", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let mut point = nodes(&character)[0].clone();
        point.id = node_point_id(1, 99).expect("an id");
        assert!(matches!(
            character.commit_editor(&point),
            Err(AnimationError::MissingKey { .. })
        ));
        assert!(!character.is_dirty(), "nothing was written");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_walk_clip_puts_a_node_on_every_key_of_the_foot() {
        let mut character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        let joint = character.scene().skeletons[0]
            .joint_index("Hips/LLeg/LKnee/LFoot")
            .expect("the left foot");
        // The foot's keys, and the length of the bone its stick follows: the
        // toes, 6.6 units. The rotation curve is drawn well inside that.
        let (track, bone) = {
            let scene = character.scene();
            let skeleton = &scene.skeletons[0];
            let map = scene.clip_maps[0].as_ref().expect("a clip");
            let track = scene.clips[map.clip].tracks[map.joints[joint].expect("animated")].clone();
            let bone = character
                .axes()
                .axis(skeleton, joint)
                .expect("the foot's stick")
                .length();
            (track, bone)
        };

        character.set_curve_joint(Some(joint));
        character.set_gizmo_lengths(2.0, 0.5);
        let curves = character.curves_of(joint).expect("the foot's curves");
        // The clip's keys reach back to frame 0, and the stage's own range is
        // 101..129: the stray first key is a rest pose the walk does not start
        // from, so it is drawn nowhere and the walk's 29 frames are the curves.
        assert_eq!(track.translations.times.first(), Some(&0.0));
        assert_eq!(track.translations.times.len(), 30);
        let played = &track.translations.times[1..];
        assert_eq!(curves.nodes.len(), 29);
        assert_eq!(curves.markers.len(), 29);

        // A point is the joint at its key's time; its swing marker is two units
        // out along the stick — on the curve — and its twist marker half a unit
        // out on the dial.
        let scene = character.scene();
        for (node, time) in curves.nodes.iter().zip(played) {
            assert_eq!(node.time, *time);
            let world = scene.joint_world(0, joint, *time).expect("the foot");
            assert!((node.position - world.w_axis.truncate()).length() < 1.0e-3);
        }
        for markers in &curves.markers {
            let swing = markers.swing - markers.position;
            assert!((swing.length() - 2.0).abs() < 1.0e-3, "{swing:?}");
            assert!(swing.length() < bone, "inside the {bone}-unit bone");
            let twist = markers.twist - markers.position;
            assert!((twist.length() - 0.5).abs() < 1.0e-3, "{twist:?}");
        }
        // The walk closes on itself: no tail to a pose outside the range. The
        // last key is an authored copy of the first, and it carries the few
        // thousandths the walk's own samples round to; the stray key was nine
        // units away, which is what this rules out.
        for points in [&curves.translation.points, &curves.rotation.points] {
            let first = points.first().expect("a curve");
            let last = points.last().expect("a curve");
            assert!(
                first.distance(*last) < 0.05,
                "a closed loop, got {first:?} .. {last:?}"
            );
        }
        // A walk: the foot goes somewhere, and the bone swings.
        assert!(curves.translation.points.len() > 200);
        assert!(curves.rotation.points.len() > 200);
        let extent = |points: &[Vec3]| {
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for point in points {
                min = min.min(*point);
                max = max.max(*point);
            }
            max - min
        };
        let travelled = extent(&curves.translation.points);
        assert!(travelled.length() > 20.0, "the foot travels: {travelled:?}");
        let lifted = extent(&curves.rotation.points);
        assert!(lifted.length() > 10.0, "and its toes lift: {lifted:?}");
        // The twist trail is sampled beside the swing's, on the dial.
        assert_eq!(curves.twist.points.len(), curves.rotation.points.len());
        assert_eq!(curves.twist.angles.len(), curves.twist.points.len());
        let turned: f32 = curves
            .twist
            .angles
            .iter()
            .fold(0.0f32, |most, angle| most.max(angle.abs()));
        assert!(turned > 0.0, "the foot rolls about its stick: {turned}");
        for markers in &curves.markers {
            let twist = markers.twist - markers.position;
            assert!((twist.length() - 0.5).abs() < 1.0e-3);
        }
    }

    /// The time curves' control points on screen, in the order the tree holds
    /// them: the translation curve's, then the rotation's.
    fn time_points(character: &Character) -> Vec<Point> {
        character
            .curves()
            .iter()
            .flat_map(|curves| curves.time_nodes.iter().map(|node| node.point.clone()))
            .collect()
    }

    /// The control point as the editor holds it once its R3 handle has been
    /// dragged to `handle` in the world.
    fn handle_at(node: &TimeNode, handle: Vec3) -> Point {
        let mut point = node.point.clone();
        let DataEnum::R3 { context, data } = &mut point.controllers[0].data else {
            panic!("the parameter's controller is R3")
        };
        data.translation = context.to_frame(handle);
        point
    }

    /// The control point as the editor holds it once its R1 clock's hand has
    /// been dragged to `value`.
    fn clock_at(node: &TimeNode, value: f32) -> Point {
        let mut point = node.point.clone();
        let DataEnum::R1 { data, .. } = &mut point.controllers[1].data else {
            panic!("the time's controller is R1")
        };
        data.value = value;
        point
    }

    #[test]
    fn a_time_curve_starts_as_the_identity_with_a_control_point_on_every_key() {
        let (mut character, _editor, _target, directory) = rig("time-seed", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let curves = character.curves_of(1).expect("the bone's curves");

        // One control point per key of the component it rides, each at its own
        // time: the translation has three keys, the rotation two.
        assert!(curves.time.translation.is_identity());
        assert!(curves.time.rotation.is_identity());
        assert_eq!(curves.time.translation.keys.len(), 3);
        assert_eq!(curves.time.rotation.keys.len(), 2);
        // The identity is the curve as authored: nothing is drawn beside it.
        assert!(curves.remapped_translation.points.is_empty());
        assert!(curves.remapped_rotation.points.is_empty());
        assert!(curves.remapped_twist.points.is_empty());

        assert_eq!(curves.time_nodes.len(), 5);
        for node in &curves.time_nodes {
            assert_eq!(node.time, node.parameter, "the identity");
            assert_eq!(
                node.point.id,
                time_point_id(1, node.component, node.index).expect("an id")
            );
            assert_eq!(
                time_node_of(node.point.id),
                Some((1, node.component, node.index))
            );
            // On the curve, at its parameter: the translation's control points
            // are where the joint is at that key, the rotation's where the
            // stick's tip is.
            let sampled = match node.component {
                TimeComponent::Translation => &curves.translation,
                TimeComponent::Rotation => &curves.rotation,
            };
            let index = sampled
                .parameters
                .iter()
                .position(|parameter| *parameter == node.parameter)
                .expect("a sample at the key");
            assert_eq!(node.position, sampled.points[index]);
            assert_eq!(node.point.position.translation, node.position);

            // Two controllers: the parameter, as a handle the build leaves on
            // the curve, and the time, as a clock over the played range.
            assert_eq!(node.point.controllers.len(), 2);
            assert_eq!(node.point.current_controller, Index::new(0));
            let DataEnum::R3 { context, data } = node.point.controllers[0].data else {
                panic!("the parameter's controller is R3")
            };
            assert_eq!(context, Frame::new(node.position, Mat3::IDENTITY));
            assert_eq!(data.translation, Vec3::ZERO);
            let DataEnum::R1 { context, data } = node.point.controllers[1].data else {
                panic!("the time's controller is R1")
            };
            assert_eq!(context, R1Context::new(0.0, 2.0));
            assert_eq!(data.value, node.time as f32);
        }
        // The translation's control points stand where its keys do — in
        // another group of points, so no two handles share a pixel.
        let keys = curves
            .nodes
            .iter()
            .map(|node| node.position)
            .collect::<Vec<_>>();
        for node in curves
            .time_nodes
            .iter()
            .filter(|node| node.component == TimeComponent::Translation)
        {
            assert!(
                keys.iter().any(|key| key.distance(node.position) < 1.0e-5),
                "{:?}",
                node.position
            );
        }
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_time_control_points_r3_slides_it_along_the_curve() {
        let (mut character, _editor, _target, directory) = rig("time-parameter", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let node = character.curves_of(1).expect("curves").time_nodes[0].clone();
        assert_eq!(
            (node.component, node.index, node.time, node.parameter),
            (TimeComponent::Translation, 0, 0.0, 0.0)
        );
        assert!(
            node.position.length() < 1.0e-6,
            "the bone starts at the origin"
        );

        // The handle is dragged a unit up the way the curve goes, and comes
        // back as the parameter of the point on the curve nearest to it — but
        // only as far as the neighbourhood reaches, a tenth of the curve's two
        // time codes on either side.
        let revision = character.curve_revision();
        let handle = Vec3::new(0.0, 1.0, 0.0);
        assert!(
            character
                .commit_editor(&handle_at(&node, handle))
                .expect("commit")
        );
        let moved = character.curves_of(1).expect("curves").time_nodes[0].clone();
        assert!(
            (moved.parameter - 0.2).abs() < 1.0e-6,
            "{}",
            moved.parameter
        );
        assert_eq!(moved.time, 0.0, "the clock was not touched");
        // It is on the curve: the handle is put back exactly where the curve
        // is at that parameter.
        let world = character
            .scene()
            .joint_world(0, 1, moved.parameter)
            .expect("the bone");
        assert_eq!(moved.position, world.w_axis.truncate());
        let DataEnum::R3 { data, .. } = moved.point.controllers[0].data else {
            panic!("the parameter's controller is R3")
        };
        assert_eq!(data.translation, Vec3::ZERO);
        assert_eq!(character.curve_revision(), revision + 1);

        // The next step of the same drag goes further: the neighbourhood has
        // moved with the control point.
        assert!(
            character
                .commit_editor(&handle_at(&moved, handle))
                .expect("commit")
        );
        let moved = character.curves_of(1).expect("curves").time_nodes[0].clone();
        assert!(
            moved.parameter > 0.4 && moved.parameter < 0.41,
            "{}",
            moved.parameter
        );

        // A handle dragged off the curve sideways leaves the parameter where
        // it is: its projection is the foot of the perpendicular, and nothing
        // is written.
        let sideways = moved.position + Vec3::new(5.0, 0.0, 0.0);
        assert!(
            !character
                .commit_editor(&handle_at(&moved, sideways))
                .expect("commit")
        );
        assert_eq!(
            character.curves_of(1).expect("curves").time_nodes[0].parameter,
            moved.parameter
        );

        // The neighbourhood is not the whole curve: from the key in the
        // middle, a handle nearer to the far side of the loop still lands on
        // the near side.
        let middle = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            character
                .commit_editor(&handle_at(&middle, Vec3::new(0.0, 1.5, 0.0)))
                .expect("commit")
        );
        let stayed = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            stayed.parameter > 0.8 - 1.0e-9 && stayed.parameter < 1.2 + 1.0e-9,
            "{}",
            stayed.parameter
        );
        assert!((stayed.parameter - 0.5).abs() > 0.2, "not the far side");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_time_control_points_r1_retimes_it_between_its_neighbours() {
        let (mut character, _editor, _target, directory) = rig("time-clock", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let node = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert_eq!((node.time, node.parameter), (1.0, 1.0));
        let position = node.position;

        // The clock's hand dragged half a time code on: the control point
        // applies half a code later, and still reads the same parameter — so
        // it stays where it is on the curve.
        assert!(
            character
                .commit_editor(&clock_at(&node, 1.5))
                .expect("commit")
        );
        let moved = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert_eq!((moved.time, moved.parameter), (1.5, 1.0));
        assert_eq!(moved.position, position, "the same place on the curve");
        assert_eq!(
            character
                .time_curves(1)
                .expect("the bone's time curves")
                .translation
                .keys[1]
                .time,
            1.5
        );

        // It cannot pass its neighbours: the next control point is at 2 and
        // the one before at 0, and it stops a hair short of either.
        assert!(
            character
                .commit_editor(&clock_at(&moved, 2.0))
                .expect("commit")
        );
        let stopped = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!((stopped.time - 1.998).abs() < 1.0e-9, "{}", stopped.time);
        assert!(
            character
                .commit_editor(&clock_at(&stopped, -5.0))
                .expect("commit")
        );
        let stopped = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!((stopped.time - 0.002).abs() < 1.0e-9, "{}", stopped.time);

        // A control point nobody touched writes nothing.
        let revision = character.curve_revision();
        assert!(!character.commit_editor(&stopped.point).expect("commit"));
        assert_eq!(character.curve_revision(), revision);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_pose_is_read_where_the_time_curve_says() {
        let (mut character, _editor, _target, directory) = rig("time-pose", CURVE_RIG);
        character.set_curve_joint(Some(1));
        // Retime the translation: its first control point reads the curve a
        // little past 0.4 when the clip is at 0.
        let node = character.curves_of(1).expect("curves").time_nodes[0].clone();
        let handle = Vec3::new(0.0, 1.0, 0.0);
        assert!(
            character
                .commit_editor(&handle_at(&node, handle))
                .expect("commit")
        );
        let node = character.curves_of(1).expect("curves").time_nodes[0].clone();
        assert!(
            character
                .commit_editor(&handle_at(&node, handle))
                .expect("commit")
        );
        let curves = character.curves_of(1).expect("curves");
        let parameter = curves.time_nodes[0].parameter;
        assert!(parameter > 0.4 && parameter < 0.41, "{parameter}");
        let remapped = curves.remapped_translation.clone();
        let time = curves.time.translation.clone();
        let original_start = curves.translation.points[0];
        let rotation_is_drawn_twice = !curves.remapped_rotation.points.is_empty();

        // The pose at the clip's start is the curve at that parameter.
        character.set_time(0.0);
        let evaluated = character.evaluate();
        let expected = character
            .scene()
            .joint_world(0, 1, parameter)
            .expect("the bone");
        assert!(
            (evaluated.skeletons[0].world[1].w_axis.truncate() - expected.w_axis.truncate())
                .length()
                < 1.0e-4
        );
        // The rotation has a time curve of its own, and it is the identity:
        // the stick is where it was authored.
        assert_eq!(
            evaluated.skeletons[0].local[1].rotation,
            [1.0, 0.0, 0.0, 0.0]
        );

        // The remapped curve is drawn beside the original: every sample is
        // where the original curve is at the parameter the time curve names
        // for it, and it starts past the original's own start.
        assert!(!remapped.points.is_empty());
        assert_eq!(remapped.parameters.len(), remapped.points.len());
        assert!((remapped.parameters[0] - parameter).abs() < 1.0e-12);
        assert!(
            remapped.points[0].distance(original_start) > 0.5,
            "it does not start where the original does"
        );
        for (parameter, point) in remapped.parameters.iter().zip(&remapped.points) {
            let world = character
                .scene()
                .joint_world(0, 1, *parameter)
                .expect("the bone");
            assert!(point.distance(world.w_axis.truncate()) < 1.0e-4);
        }
        // Only the translation was retimed, so only its curve is drawn twice.
        assert!(!rotation_is_drawn_twice);
        assert!(time.at(1.0) == 1.0 && time.at(2.0) == 2.0);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_rotation_is_read_through_its_own_time_curve() {
        let (mut character, _editor, _target, directory) = rig("time-rotation", CURVE_RIG);
        character.set_curve_joint(Some(1));
        // The rotation's control points are the two rotation keys, at 0 and 2.
        // Dragging the second one's clock back to 1 makes the turn happen by 1.
        let node = character.curves_of(1).expect("curves").time_nodes[4].clone();
        assert_eq!(
            (node.component, node.time, node.parameter),
            (TimeComponent::Rotation, 2.0, 2.0)
        );
        assert!(
            character
                .commit_editor(&clock_at(&node, 1.0))
                .expect("commit")
        );
        let curves = character.curves_of(1).expect("curves");
        let rotation_is_drawn_twice = !curves.remapped_rotation.points.is_empty();
        let translation_is_drawn_twice = !curves.remapped_translation.points.is_empty();
        assert_eq!(
            curves.time.rotation.keys,
            vec![
                TimeKey {
                    time: 0.0,
                    parameter: 0.0
                },
                TimeKey {
                    time: 1.0,
                    parameter: 2.0
                }
            ]
        );
        // Half way to it the stick has turned half way: a quarter turn about
        // X, where the authored curve turns half a turn between 0 and 2.
        character.set_time(0.5);
        let evaluated = character.evaluate();
        let [w, x, y, z] = evaluated.skeletons[0].local[1].rotation;
        let (sin, cos) = std::f64::consts::FRAC_PI_8.sin_cos();
        assert!(
            (w - cos).abs() < 1.0e-6 && (x - sin).abs() < 1.0e-6,
            "{w} {x}"
        );
        assert!(y.abs() < 1.0e-9 && z.abs() < 1.0e-9);
        // The translation's time curve is untouched: the bone is where its own
        // curve says at the clip's own time — a quarter of the way up its
        // arch, which rises two units by the middle key.
        assert!(
            (evaluated.skeletons[0].local[1].translation[1] - 1.25).abs() < 1.0e-9,
            "{:?}",
            evaluated.skeletons[0].local[1].translation
        );
        assert!(rotation_is_drawn_twice);
        assert!(!translation_is_drawn_twice);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_time_control_points_are_the_switchs_second_group_and_stay_on_it() {
        let (mut character, mut editor, _target, directory) = rig("time-sets", CURVE_RIG);
        character.refresh_editor(&mut editor).expect("refresh");
        assert!(editor.toggle_group(PointId::new(2)));
        character.refresh_editor(&mut editor).expect("refresh");
        let group = |editor: &Editor| {
            editor
                .groups()
                .iter()
                .find(|group| group.id == PointId::new(2))
                .cloned()
                .expect("the bone's group")
        };
        // The switch shows the keys; its second group of points is the time
        // curves' control points.
        assert_eq!(group(&editor).current, Index::new(0));
        assert_eq!(group(&editor).visible().len(), 3);
        assert_eq!(group(&editor).sets[1].points.len(), 5);
        let points = time_points(&character);
        for point in &points {
            assert!(editor.find_point(point.id).is_some(), "{:?}", point.id);
        }

        // `Tab` on the switch turns to them, and a refresh — which rebuilds
        // every group — leaves the switch where it was put.
        editor
            .groups_mut()
            .iter_mut()
            .find(|group| group.id == PointId::new(2))
            .expect("the bone's group")
            .current = Index::new(1);
        character.set_time(0.5);
        character.refresh_editor(&mut editor).expect("refresh");
        assert_eq!(group(&editor).current, Index::new(1));
        let visible = group(&editor)
            .visible()
            .iter()
            .map(|point| point.id)
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            points.iter().map(|point| point.id).collect::<Vec<_>>()
        );

        // Putting the joint's curves away does not throw its time curves away.
        character.set_open_joints(Vec::new());
        assert!(character.curves().is_empty());
        assert!(
            character
                .time_curves(1)
                .expect("the bone's time curves")
                .translation
                .is_identity()
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_time_control_point_that_is_gone_is_refused() {
        let (mut character, _editor, _target, directory) = rig("time-missing", CURVE_RIG);
        character.set_curve_joint(Some(1));
        let mut point = character.curves_of(1).expect("curves").time_nodes[0]
            .point
            .clone();
        point.id = time_point_id(1, TimeComponent::Rotation, 99).expect("an id");
        assert!(matches!(
            character.commit_editor(&point),
            Err(AnimationError::MissingKey { .. })
        ));
        // A control point whose switch went off is still its time curve's —
        // the edit in flight finds it — and an untouched one writes nothing.
        let point = character.curves_of(1).expect("curves").time_nodes[0]
            .point
            .clone();
        character.set_open_joints(Vec::new());
        assert!(!character.commit_editor(&point).expect("commit"));
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn the_walk_clip_seeds_a_time_control_point_on_every_key_of_the_foot() {
        let mut character = Character::open(example("HumanFemale.walk.usdc")).expect("open");
        let joint = character.scene().skeletons[0]
            .joint_index("Hips/LLeg/LKnee/LFoot")
            .expect("the left foot");
        character.set_curve_joint(Some(joint));
        let curves = character.curves_of(joint).expect("the foot's curves");
        assert!(curves.time.translation.is_identity());
        assert!(curves.time.rotation.is_identity());
        assert_eq!(curves.time.translation.keys.len(), 29);
        assert_eq!(curves.time.rotation.keys.len(), 29);
        assert_eq!(curves.time_nodes.len(), 58);
        for node in &curves.time_nodes {
            let sampled = match node.component {
                TimeComponent::Translation => &curves.translation,
                TimeComponent::Rotation => &curves.rotation,
            };
            let index = sampled
                .parameters
                .iter()
                .position(|parameter| *parameter == node.parameter)
                .expect("a sample at the key");
            assert_eq!(node.position, sampled.points[index]);
            let DataEnum::R1 { context, .. } = node.point.controllers[1].data else {
                panic!("the time's controller is R1")
            };
            assert_eq!(context, R1Context::new(101.0, 129.0));
        }
        assert!(curves.remapped_translation.points.is_empty());
        assert!(curves.remapped_rotation.points.is_empty());
    }

    /// Writes an asset and the sidecar beside it, and opens it.
    fn rig_with_sidecar(name: &str, sidecar: &str) -> (Character, std::path::PathBuf, PathBuf) {
        let directory =
            std::env::temp_dir().join(format!("agent-animation-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join(format!("{name}.usda"));
        std::fs::write(&target, CURVE_RIG).expect("write the asset");
        std::fs::write(target.with_extension("axes.json"), sidecar).expect("write the sidecar");
        let character = Character::open(&target).expect("open");
        (character, target, directory)
    }

    #[test]
    fn each_clip_keeps_its_own_time_curves_across_switches_and_saves() {
        let text = two_clip_rig();
        let (mut character, _editor, target, directory) = rig("time-clips", &text);
        assert_eq!(character.clip(), Some("/Character/Anim"));
        assert_eq!(character.clips().len(), 2);

        character.set_curve_joint(Some(1));
        let node = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            character
                .commit_editor(&clock_at(&node, 1.5))
                .expect("commit")
        );
        let walk = character.time_curves(1).expect("walk remap").clone();

        character.select_clip(Some("/Character/Other".to_owned()));
        let other = character.time_curves(1).expect("other remap").clone();
        assert!(
            other.translation.is_identity(),
            "another clip starts as authored"
        );
        assert_ne!(other, walk);
        let node = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            character
                .commit_editor(&clock_at(&node, 0.5))
                .expect("commit")
        );
        let other = character.time_curves(1).expect("other remap").clone();
        assert_ne!(other, walk);

        character.select_clip(Some("/Character/Anim".to_owned()));
        assert_eq!(character.time_curves(1), Some(&walk));
        character.select_clip(Some("/Character/Other".to_owned()));
        assert_eq!(character.time_curves(1), Some(&other));

        character.save().expect("save");
        let sidecar = target.with_extension("axes.json");
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&sidecar).expect("sidecar"))
                .expect("json");
        assert_eq!(
            value["time"]["clips"]["/Character/Anim"]["Root/Bone"]["translation"],
            serde_json::json!([[0.0, 0.0], [1.5, 1.0], [2.0, 2.0]])
        );
        assert_eq!(
            value["time"]["clips"]["/Character/Other"]["Root/Bone"]["translation"],
            serde_json::json!([[0.0, 0.0], [0.5, 1.0], [2.0, 2.0]])
        );

        let mut reopened = Character::open(&target).expect("reopen");
        reopened.set_curve_joint(Some(1));
        assert_eq!(reopened.curves_of(1).expect("curves").time, walk);
        reopened.select_clip(Some("/Character/Other".to_owned()));
        assert_eq!(reopened.curves_of(1).expect("curves").time, other);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_saved_time_curve_comes_back_when_the_asset_is_reopened() {
        let (mut character, _editor, target, directory) = rig("time-save", CURVE_RIG);
        character.set_curve_joint(Some(1));
        // The middle control point of the translation, half a time code later,
        // and the first one reading the curve a little past 0.4 at the start.
        let node = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            character
                .commit_editor(&clock_at(&node, 1.5))
                .expect("commit")
        );
        let handle = Vec3::new(0.0, 1.0, 0.0);
        for _ in 0..2 {
            let node = character.curves_of(1).expect("curves").time_nodes[0].clone();
            assert!(
                character
                    .commit_editor(&handle_at(&node, handle))
                    .expect("commit")
            );
        }
        let saved = character.time_curves(1).expect("time curves").clone();
        assert!(!saved.translation.is_identity());
        assert!(character.is_dirty(), "the sidecar has not seen it");

        character.save().expect("save");
        assert!(!character.is_dirty());

        // The sidecar is beside the asset, and names the joint by its path.
        // The rotation's curve is the identity, and is not written.
        let sidecar = target.with_extension("axes.json");
        let text = std::fs::read_to_string(&sidecar).expect("a sidecar");
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(value["version"], 1);
        assert_eq!(
            value["time"]["clips"]["/Character/Anim"]["Root/Bone"]["translation"],
            serde_json::json!([
                [0.0, saved.translation.keys[0].parameter],
                [1.5, 1.0],
                [2.0, 2.0]
            ])
        );
        assert!(
            value["time"]["clips"]["/Character/Anim"]["Root/Bone"]
                .get("rotation")
                .is_none()
        );

        // Reopened, the joint's translation curve is what was saved — its
        // rotation had no entry, and is seeded from its keys when the joint's
        // curves come on screen.
        let mut reopened = Character::open(&target).expect("reopen");
        assert_eq!(
            reopened.time_curves(1).expect("time curves").translation,
            saved.translation
        );
        assert!(!reopened.is_dirty(), "what the file says is not unsaved");
        reopened.set_curve_joint(Some(1));
        let curves = reopened.curves_of(1).expect("curves");
        assert_eq!(curves.time, saved);
        assert_eq!(curves.time_nodes.len(), 5);
        assert!(curves.time.rotation.is_identity(), "seeded from its keys");
        reopened.set_time(0.0);
        let expected = reopened
            .scene()
            .joint_world(0, 1, saved.translation.keys[0].parameter)
            .expect("the bone");
        let evaluated = reopened.evaluate();
        assert!(
            (evaluated.skeletons[0].world[1].w_axis.truncate() - expected.w_axis.truncate())
                .length()
                < 1.0e-4
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn an_asset_that_ships_time_curves_opens_with_them() {
        let (mut character, _target, directory) = rig_with_sidecar(
            "time-ship",
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "joints": { "Root/Bone": { "bone": "parent" } },
                "time": {
                    "Root/Bone": { "translation": [[0, 0.5], [1, 1], [2, 2]] },
                    "Root": { "rotation": [[0, 1], [2, 2]] },
                    "Nope": { "translation": [[0, 0]] }
                }
            }"#,
        );
        assert_eq!(
            character
                .time_curves(1)
                .expect("the bone's time curves")
                .translation
                .keys[0]
                .parameter,
            0.5
        );
        assert_eq!(
            character
                .time_curves(0)
                .expect("the root's time curves")
                .rotation
                .keys
                .len(),
            2
        );
        // A joint this skeleton does not have is said out loud, and left alone.
        assert!(
            character.notes().iter().any(|note| note.contains("Nope")),
            "{:?}",
            character.notes()
        );
        assert!(!character.is_dirty());
        // The axis rules beside them are read as they always were.
        assert_eq!(character.axes().rule("Root/Bone"), AxisRule::ParentBone);
        // And the pose follows the shipped curve: at the clip's start the bone
        // is where it is at 0.5.
        character.set_time(0.0);
        let expected = character.scene().joint_world(0, 1, 0.5).expect("the bone");
        let evaluated = character.evaluate();
        assert!(
            (evaluated.skeletons[0].world[1].w_axis.truncate() - expected.w_axis.truncate())
                .length()
                < 1.0e-4
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_sidecar_whose_time_curves_are_not_curves_is_refused() {
        for (name, sidecar) in [
            (
                "time-broken",
                r#"{ "version": 1, "time": { "Root/Bone": { "translation": [[1, 1], [1, 2]] } } }"#,
            ),
            ("time-version", r#"{ "version": 2, "time": {} }"#),
        ] {
            let directory =
                std::env::temp_dir().join(format!("agent-animation-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&directory).expect("temp directory");
            let target = directory.join(format!("{name}.usda"));
            std::fs::write(&target, CURVE_RIG).expect("write the asset");
            std::fs::write(target.with_extension("axes.json"), sidecar).expect("write the sidecar");
            // The first is a time curve that is not a function of time; the
            // second is a sidecar no version of this loader reads.
            let error = match Character::open(&target) {
                Err(error) => error,
                Ok(_) => panic!("{name} was accepted"),
            };
            assert!(
                matches!(
                    error,
                    AnimationError::TimeCurves(_) | AnimationError::Axes(_)
                ),
                "{name}: {error}"
            );
            std::fs::remove_dir_all(&directory).ok();
        }
    }

    #[test]
    fn saving_leaves_the_other_joints_and_the_axis_rules_alone() {
        let (mut character, target, directory) = rig_with_sidecar(
            "time-merge",
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "joints": { "Root/Bone": { "bone": "parent" } },
                "time": { "Root": { "translation": [[0, 0], [1, 1], [2, 2]] } }
            }"#,
        );
        // Nothing on screen, nothing to save: the file is not even opened.
        let sidecar = target.with_extension("axes.json");
        let before = std::fs::read_to_string(&sidecar).expect("a sidecar");
        character.save().expect("save");
        assert_eq!(
            std::fs::read_to_string(&sidecar).expect("a sidecar"),
            before
        );

        // The bone's curves come on screen and one control point is retimed.
        character.set_curve_joint(Some(1));
        let node = character.curves_of(1).expect("curves").time_nodes[1].clone();
        assert!(
            character
                .commit_editor(&clock_at(&node, 1.5))
                .expect("commit")
        );
        character.save().expect("save");

        let text = std::fs::read_to_string(&sidecar).expect("a sidecar");
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        // The axis rules are as they were, and so is the root's curve: this
        // session never put the root's curves on screen.
        assert_eq!(value["default"]["bone"], "child");
        assert_eq!(value["joints"]["Root/Bone"]["bone"], "parent");
        assert_eq!(
            value["time"]["clips"]["/Character/Anim"]["Root"]["translation"],
            serde_json::json!([[0, 0], [1, 1], [2, 2]])
        );
        // The bone's translation is written; its rotation is the identity, and
        // is not.
        assert_eq!(
            value["time"]["clips"]["/Character/Anim"]["Root/Bone"]["translation"],
            serde_json::json!([[0.0, 0.0], [1.5, 1.0], [2.0, 2.0]])
        );
        assert!(
            value["time"]["clips"]["/Character/Anim"]["Root/Bone"]
                .get("rotation")
                .is_none()
        );
        std::fs::remove_dir_all(&directory).ok();
    }
}
