//! USD skeletal-animation import, built directly on `openusd`.
//!
//! This crate owns the whole USD side of the pipeline: it opens a stage once,
//! decodes the skeletons, clips, meshes and skin bindings into plain Rust data,
//! and evaluates a skeleton pose at a time — each joint's translation and
//! rotation on the curve through its own keys, its scale linear — without
//! touching USD again. It does not know about rendering, editors or cameras.//!
//! Deliberately, it also does not use anyone else's skinning solver: the joint
//! hierarchy composition, the skinning matrices and the influence reduction are
//! this crate's own, because the upstream ones apply a skeleton's world
//! transform once per hierarchy level instead of once per pose. The convention
//! implemented here is
//!
//! ```text
//! chain[j]    = parent < 0 ? local[j] : chain[parent] * local[j]
//! world[j]    = to_world * chain[j]                 // `to_world` applied once
//! skinning[j] = world[j] * inverse(bind[j])         // column-vector order
//! ```
//!
//! with `bind[j]` in skeleton space, which is the space `geomBindTransform`
//! maps mesh points into.
//!
//! `openusd::usd::Stage` is `Rc`-backed, so [`Stage`] — and everything holding
//! one — is `!Send`. That is why the host that drives this crate stays
//! single-threaded.

use std::collections::BTreeMap;

use glam::Mat4;

mod author;
pub mod assemble;
pub mod camera;
mod diagnostics;
mod evaluate;
mod import;
mod math;
pub mod spline;
mod textures;
pub mod units;
mod weights;

pub use assemble::{append_asset, copy_asset};pub use diagnostics::{Diagnostic, ImportError};
pub use evaluate::skin_pose;
pub use spline::JointRate;pub use weights::{ReducedInfluences, reduce_influences};
/// The most joint influences per vertex the renderer's widest vertex format
/// accepts. Anything beyond this is dropped, heaviest first, and reported.
pub const MAX_INFLUENCES: u8 = 16;

/// The most joints one skeleton uniform can index.
pub const MAX_JOINTS: usize = 256;

/// An open USD stage.
///
/// Wraps `openusd`'s stage with the schema registry the typed views need. Holds
/// an `Rc`, so this type is `!Send`.
pub struct Stage {
    inner: openusd::usd::Stage,
    source: String,
}

impl Stage {
    /// Open a `.usda` / `.usdc` / `.usdz` file.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self, ImportError> {
        let path = path.as_ref();
        let source = path.to_string_lossy().into_owned();
        let inner = openusd::usd::Stage::builder()
            .schema_registry(openusd_schemas::schema_registry())
            .open(source.as_str())
            .map_err(|error| ImportError::Open {
                path: source.clone(),
                message: error.to_string(),
            })?;
        Ok(Self { inner, source })
    }

    /// The underlying `openusd` stage, for authoring that this crate does not
    /// wrap (yet).
    pub fn inner(&self) -> &openusd::usd::Stage {
        &self.inner
    }

    /// The path this stage was opened from.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// How many time codes the stage says make a second.
    pub fn time_codes_per_second(&self) -> f64 {
        self.inner.time_codes_per_second()
    }

    /// The stretch of the stage's animation: what a player plays by default.
    pub fn time_range(&self) -> (f64, f64) {
        (self.inner.start_time_code(), self.inner.end_time_code())
    }

    /// Set the stretch of the stage's animation, so a clip authored outside the
    /// range the asset shipped with plays as it was authored.
    pub fn set_time_range(&self, start: f64, end: f64) -> Result<(), ImportError> {
        if !(start.is_finite() && end.is_finite()) || end < start {
            return Err(ImportError::Time(if start.is_finite() { end } else { start }));
        }
        self.inner
            .set_start_time_code(start)
            .map_err(|error| ImportError::Usd(error.to_string()))?;
        self.inner
            .set_end_time_code(end)
            .map_err(|error| ImportError::Usd(error.to_string()))
    }
}

impl std::fmt::Debug for Stage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Stage")
            .field("source", &self.source)
            .finish()
    }
}

/// A joint's local transform, in USD's own conventions: translation in scene
/// units, rotation as a `(w, x, y, z)` quaternion, scale per axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointPose {
    pub translation: [f64; 3],
    pub rotation: [f64; 4],
    pub scale: [f64; 3],
}

impl JointPose {
    /// The pose that leaves a joint where its parent put it.
    pub const IDENTITY: JointPose = JointPose {
        translation: [0.0; 3],
        rotation: [1.0, 0.0, 0.0, 0.0],
        scale: [1.0; 3],
    };

    /// `T * R * S`, the joint-local matrix UsdSkel composes.
    pub fn matrix(&self) -> Mat4 {
        math::pose_matrix(self)
    }

    /// The pose a `T * R * S` matrix stands for.
    ///
    /// A mirrored joint is the trap: a decomposition cannot hand back a
    /// reflection, so the mirror is split between the rotation and the scale.
    /// This puts it back in the scale, which is where the rig had it — the one
    /// convention every consumer downstream is written for.
    pub fn from_matrix(matrix: Mat4) -> Self {
        math::pose_from_matrix(matrix)
    }
}

impl Default for JointPose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// The times one joint's three components are read at, for one clip time.
///
/// A time remap — a curve from clip time into a component's own parameter
/// space — gives a joint's translation and rotation a time each, and that is
/// what [`CharacterScene::evaluate_with`] asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComponentTimes {
    pub translation: f64,
    pub rotation: f64,
    pub scale: f64,
}

impl ComponentTimes {
    /// Every component at the clip's own time: no remap at all.
    pub const fn same(time: f64) -> Self {
        Self {
            translation: time,
            rotation: time,
            scale: time,
        }
    }
}

/// One evaluated frame of one skeleton.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkeletonPose {
    /// World-space joint transforms: the local chain lifted by the skeleton's
    /// own world transform, applied once.
    pub world: Vec<Mat4>,
    /// Per-joint `world * inverse(bind)` — what the renderer uploads.
    pub skinning: Vec<Mat4>,
    /// The joint-local poses this frame was built from.
    pub local: Vec<JointPose>,
}

/// A skeleton's topology, bind pose and rest pose, in skeleton space.
#[derive(Clone, Debug)]
pub struct SkeletonDef {
    /// Prim path of the `Skeleton`.
    pub path: String,
    /// Joint paths, parents before children (UsdSkel's canonical order).
    pub joints: Vec<String>,
    /// Parent index per joint, `-1` for a root.
    pub parents: Vec<i32>,
    /// `bindTransforms`, in skeleton space.
    pub bind: Vec<Mat4>,
    /// `restTransforms`, joint-local.
    pub rest_local: Vec<Mat4>,
    /// The skeleton prim's own local-to-world transform, applied once per pose.
    pub to_world: Mat4,
    /// Path of the clip bound through `skel:animationSource`, if any.
    pub clip: Option<String>,
}

impl SkeletonDef {
    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    /// Index of `joint` by exact path, then by last path component.
    pub fn joint_index(&self, joint: &str) -> Option<usize> {
        if let Some(index) = self.joints.iter().position(|name| name == joint) {
            return Some(index);
        }
        let short = joint.rsplit('/').next().unwrap_or(joint);
        self.joints
            .iter()
            .position(|name| name.rsplit('/').next() == Some(short))
    }
}

/// One component of a joint-local transform — translation, rotation or scale
/// — keyed at the times the clip authored it at.
///
/// A clip stores its three components as three arrays, each with its own
/// `timeSamples`: a component that is one value for the whole clip has no
/// times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys<V> {
    /// The times the component is keyed at, ascending.
    pub times: Vec<f64>,
    /// One value per entry in `times`; one value and no times for a component
    /// that never changes.
    pub values: Vec<V>,
}

impl<V> Keys<V> {
    /// A component that is `value` for the whole clip.
    pub fn constant(value: V) -> Self {
        Self {
            times: Vec::new(),
            values: vec![value],
        }
    }

    /// Put `value` at `time`, replacing the key already there if there is one.
    ///
    /// A component that was one value for the whole clip becomes keyed at
    /// `time`: it had no key to replace, and a key alongside its single value
    /// would leave the two arrays different lengths. Outside its keys a
    /// component is held at the nearest one, so before this key it reads as
    /// `value`.
    pub fn insert(&mut self, time: f64, value: V) {
        if self.times.is_empty() {
            self.values.clear();
        }
        let position = self.times.partition_point(|sample| *sample < time);
        match self.times.get(position) {
            Some(existing) if (existing - time).abs() <= 1.0e-9 => {
                if let Some(key) = self.values.get_mut(position) {
                    *key = value;
                }
            }
            _ => {
                self.times.insert(position, time);
                self.values.insert(position, value);
            }
        }
    }
}

/// One joint's keys: a time axis per component.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JointTrack {
    /// Translation keys.
    pub translations: Keys<[f64; 3]>,
    /// Rotation keys, in USD's `(w, x, y, z)` order.
    pub rotations: Keys<[f64; 4]>,
    /// Scale keys.
    pub scales: Keys<[f64; 3]>,
}

/// A `SkelAnimation`: joint order and, per joint, the three components' keys,
/// and the blend shape channels the clip's weights are for.
#[derive(Clone, Debug)]
pub struct ClipDef {
    /// Prim path of the `SkelAnimation`.
    pub path: String,
    /// Joint paths in the order the clip's arrays list them.
    pub joints: Vec<String>,
    /// Keys per joint, parallel to `joints`.
    pub tracks: Vec<JointTrack>,
    /// The blend shape channels by name, in the order `channel_weights` lists
    /// them: the animation's own list, which is what a weight is indexed by.
    pub channels: Vec<String>,
    /// One weight track per channel, parallel to `channels`.
    pub channel_weights: Vec<Keys<f32>>,
    /// The stage's authored `startTimeCode` / `endTimeCode`, when it names
    /// both: what the file says its animation plays. A clip may carry keys
    /// outside it — this asset does (`0` and then `101..129`), the stray first
    /// sample being a rest pose the walk does not start from.
    pub stage_range: Option<(f64, f64)>,
}

impl ClipDef {
    /// The joint's track, by clip joint index.
    pub fn track(&self, joint: usize) -> Option<&JointTrack> {
        self.tracks.get(joint)
    }

    /// A channel's index in this clip's channel list: what a weight, and a
    /// mesh's blend shape target, is resolved to. By name, never by position:
    /// a mesh lists only the channels its own targets are for, in its own
    /// order.
    pub fn channel_index(&self, name: &str) -> Option<usize> {
        self.channels.iter().position(|channel| channel == name)
    }

    /// The weight a channel holds at its first key: the expression the asset's
    /// rest sample carries, which a channel nobody keys keeps. Zero for a
    /// channel the clip does not key at all.
    pub fn rest_weight(&self, channel: usize) -> f32 {
        self.channel_weights
            .get(channel)
            .and_then(|keys| keys.values.first().copied())
            .unwrap_or(0.0)
    }
    /// Every time any component of any joint, or any channel weight, is keyed
    /// at: ascending and without repeats, the grid the clip's keys fall on.
    pub fn sample_times(&self) -> Vec<f64> {
        let mut times = Vec::new();
        for track in &self.tracks {
            times.extend_from_slice(&track.translations.times);
            times.extend_from_slice(&track.rotations.times);
            times.extend_from_slice(&track.scales.times);
        }
        for weights in &self.channel_weights {
            times.extend_from_slice(&weights.times);
        }
        times.sort_by(f64::total_cmp);
        times.dedup();
        times
    }
    /// The stretch of the clip that plays: the stage's own time-code range
    /// where it names one, cut down to the keys it actually has, and the
    /// keys' full range where the stage names none.
    ///
    /// Keys outside it are still in the clip — they are what `evaluate` holds
    /// outside the range — but nothing plays or draws them.
    pub fn playback_range(&self) -> Option<(f64, f64)> {
        let (first, last) = self.time_range()?;
        match self.stage_range {
            Some((start, end)) if end > start => {
                let start = first.max(start);
                let end = last.min(end);
                if end > start {
                    Some((start, end))
                } else {
                    // The stage's range and the keys do not meet; the keys are
                    // the only thing there is to play.
                    Some((first, last))
                }
            }
            _ => Some((first, last)),
        }
    }

    /// The first and last time the clip is keyed at, if any component is: a
    /// joint component or a channel weight.
    pub fn time_range(&self) -> Option<(f64, f64)> {
        let mut range: Option<(f64, f64)> = None;
        let mut see = |time: f64| {
            range = Some(match range {
                Some((first, last)) => (first.min(time), last.max(time)),
                None => (time, time),
            });
        };
        for track in &self.tracks {
            for times in [
                &track.translations.times,
                &track.rotations.times,
                &track.scales.times,
            ] {
                for time in times {
                    see(*time);
                }
            }
        }
        for weights in &self.channel_weights {
            for time in &weights.times {
                see(*time);
            }
        }
        range
    }}
/// How a mesh's joint influences are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// One influence set for the whole prim.
    Constant,
    /// One influence set per point.
    Vertex,
}

/// The authored `skinningMethod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinningMethod {
    ClassicLinear,
    DualQuaternion,
}

/// A skin binding, already reduced to at most [`MAX_INFLUENCES`] per element and
/// remapped to skeleton-global joint indices.
#[derive(Clone, Debug)]
pub struct SkinDef {
    /// Index into [`CharacterScene::skeletons`].
    pub skeleton: usize,
    /// `geomBindTransform`: mesh local space into skeleton space.
    pub geom_bind: Mat4,
    pub interpolation: Interpolation,
    /// Influences kept per element (`<= MAX_INFLUENCES`).
    pub influences: u8,
    /// `rows * influences` joint indices, each a skeleton-global index.
    pub joint_indices: Vec<u16>,
    /// `rows * influences` weights, normalised per row.
    pub joint_weights: Vec<f32>,
    pub method: SkinningMethod,
    /// Set when influences were dropped to fit the cap.
    pub truncated: Option<Truncation>,
}

impl SkinDef {
    /// How many rows (points, or one for a constant binding) the array holds.
    pub fn rows(&self) -> usize {
        if self.influences == 0 {
            0
        } else {
            self.joint_indices.len() / self.influences as usize
        }
    }
}

/// What was lost when influences were cut down to [`MAX_INFLUENCES`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Truncation {
    /// Influences per element before the cut.
    pub original: u8,
    /// Influences kept.
    pub kept: u8,
    /// The heaviest weight among those dropped.
    pub dropped_max_weight: f32,
}

/// How a `UsdUVTexture` repeats or clamps coordinates outside `[0, 1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextureWrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

/// One base-colour image map read from a material's `UsdUVTexture`.
///
/// Only the base-colour channel is read today: the file, the UV set it samples,
/// the output scale/bias, wrap modes and whether the file is sRGB-encoded. The
/// pixels themselves are loaded by the renderer; import never opens the image.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTexture {
    /// The file asset path as authored in the stage.
    pub file: String,
    /// The same path resolved against the stage's own directory when it is
    /// relative. This is what the renderer opens; `file` is kept for diagnostics.
    pub path: String,
    /// The primvar the texture's `st` reader names (usually `st`).
    pub uv_primvar: String,
    /// `UsdUVTexture` `inputs:scale` (default 1).
    pub scale: [f32; 4],
    /// `UsdUVTexture` `inputs:bias` (default 0).
    pub bias: [f32; 4],
    pub wrap_s: TextureWrap,
    pub wrap_t: TextureWrap,
    /// Whether the file stores sRGB-encoded colour that must be decoded to
    /// linear before lighting.
    pub srgb: bool,
}

impl Default for MaterialTexture {
    fn default() -> Self {
        Self {
            file: String::new(),
            path: String::new(),
            uv_primvar: "st".into(),
            scale: [1.0; 4],
            bias: [0.0; 4],
            wrap_s: TextureWrap::Repeat,
            wrap_t: TextureWrap::Repeat,
            srgb: true,
        }
    }
}

/// What a mesh's material says about its base colour.
///
/// `display_color` is the authored `primvars:displayColor` fallback.
/// `base_color_factor` is the constant `UsdPreviewSurface.diffuseColor`/`baseColor`
/// factor when the material authors one, and `base_color_texture` is the image
/// map when that input is connected to a `UsdUVTexture`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialHint {
    /// `primvars:displayColor` / `displayColor`, if authored.
    pub display_color: Option<[f32; 3]>,
    /// Constant `diffuseColor` / `baseColor` factor of a `UsdPreviewSurface`.
    pub base_color_factor: Option<[f32; 3]>,
    /// Base-colour image map, when the surface's colour input is connected to a
    /// `UsdUVTexture`.
    pub base_color_texture: Option<MaterialTexture>,
}
/// One blend shape target: how far one channel moves the points it moves.
///
/// The store is sparse the way USD's is: `offsets[i]` is what
/// `point_indices[i]` is displaced by, and a point no index names is not moved
/// by this shape at all. The offsets are in the mesh's own point space — the
/// space [`MeshDef::positions`] is in, before `geom_bind` lifts them to the
/// skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct BlendShapeDef {
    /// The channel this target is driven by, named as the mesh's own
    /// `skel:blendShapes` names it; a weight finds its channel through
    /// [`ClipDef::channel_index`], by name and never by position.
    pub channel: String,
    /// The points the target moves.
    pub point_indices: Vec<u32>,
    /// One displacement per entry of `point_indices`.
    pub offsets: Vec<[f32; 3]>,
}

/// One triangulated, skinned mesh.
#[derive(Clone, Debug)]
pub struct MeshDef {
    /// Prim path of the mesh.
    pub path: String,
    /// Points in the mesh's local (bind-time) space; `geom_bind` lifts them to
    /// skeleton space.
    pub positions: Vec<[f32; 3]>,
    /// Per-point normals: the authored `normals` where they match the point
    /// count, computed from the triangles otherwise (see
    /// [`Diagnostic::NormalsComputed`]).
    pub normals: Option<Vec<[f32; 3]>>,
    /// Per-point texture coordinates (`primvars:st` or the material's UV
    /// primvar), when the mesh authors one. A `faceVarying` primvar shares one
    /// vertex's coordinates: the first corner authored for that point wins.
    pub uvs: Option<Vec<[f32; 2]>>,
    /// Triangle list, three indices per triangle.
    pub indices: Vec<u32>,
    pub skin: SkinDef,
    pub material: Option<MaterialHint>,
    /// The mesh's blend shape targets: one per channel the mesh's
    /// `skel:blendShapes` names, in that order. Empty for a mesh without any.
    pub blend_shapes: Vec<BlendShapeDef>,
}
/// Which clip a skeleton evaluates from, and how their joint orders line up.
#[derive(Clone, Debug)]
pub struct ClipJointMap {
    /// Index into [`CharacterScene::clips`].
    pub clip: usize,
    /// Per skeleton joint, its index in the clip, or `None` where the clip does
    /// not animate it (rest pose applies).
    pub joints: Vec<Option<usize>>,
}

/// Layer that authored animation keys. Returned by [`CharacterScene::set_key`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LayerId(pub String);

/// Which of a joint's three components a key authoring writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Components {
    pub translation: bool,
    pub rotation: bool,
    pub scale: bool,
}

impl Components {
    /// The translation alone.
    pub const TRANSLATION: Self = Self {
        translation: true,
        rotation: false,
        scale: false,
    };
    /// The rotation alone.
    pub const ROTATION: Self = Self {
        translation: false,
        rotation: true,
        scale: false,
    };
    /// The scale alone.
    pub const SCALE: Self = Self {
        translation: false,
        rotation: false,
        scale: true,
    };
    /// All three.
    pub const ALL: Self = Self {
        translation: true,
        rotation: true,
        scale: true,
    };

    /// Whether any component is named.
    pub fn is_any(self) -> bool {
        self.translation || self.rotation || self.scale
    }
}
/// Everything imported from one stage.
pub struct CharacterScene {
    pub skeletons: Vec<SkeletonDef>,
    pub clips: Vec<ClipDef>,
    pub meshes: Vec<MeshDef>,
    pub diagnostics: Vec<Diagnostic>,
    /// Parallel to `skeletons`: each skeleton's clip and joint mapping.
    pub clip_maps: Vec<Option<ClipJointMap>>,
    /// Layers that [`CharacterScene::set_key`] authored into and
    /// [`CharacterScene::save`] has not saved yet.
    pub authored_layers: std::collections::BTreeSet<String>,
}

impl CharacterScene {
    /// Read a stage into plain data. One pass; nothing here reads USD again.
    pub fn import(stage: &Stage) -> Result<Self, ImportError> {
        import::import(stage.inner(), stage.source())
    }
    /// Evaluate one skeleton at `time` (in stage time codes). Each joint of an
    /// animated track is on the curve of the [`spline`] module: its translation
    /// and rotation splined through their own keys, its scale linear.
    ///
    /// An out-of-range index yields an empty pose rather than panicking; a
    /// skeleton without a clip evaluates at its rest pose.
    pub fn evaluate(&self, skeleton: usize, time: f64) -> SkeletonPose {
        evaluate::evaluate(self, skeleton, time)
    }

    /// Evaluate one skeleton at `time` with each joint's components read at
    /// the times `remap` names for it: `remap(joint, time)` answers the
    /// [`ComponentTimes`] that joint's translation, rotation and scale are
    /// sampled at. A joint the remap leaves at [`ComponentTimes::same`] is
    /// evaluated exactly as [`CharacterScene::evaluate`] evaluates it.
    pub fn evaluate_with<F>(&self, skeleton: usize, time: f64, remap: &F) -> SkeletonPose
    where
        F: Fn(usize, f64) -> ComponentTimes + ?Sized,
    {
        evaluate::evaluate_with(self, skeleton, time, remap)
    }

    /// The blend shape weights of the clip `skeleton` is bound to, at `time`,
    /// in the clip's own channel order: what a renderer applies to the meshes,
    /// each channel on the linear track through its keys. Empty for a skeleton
    /// whose clip has no channels.
    pub fn channel_weights(&self, skeleton: usize, time: f64) -> Vec<f32> {
        evaluate::channel_weights(self, skeleton, time)
    }

    /// The world transform of one joint at `time`: the chain from the
    /// skeleton's root down to that joint, lifted by the skeleton's own world
    /// transform.
    ///
    /// The same matrix `evaluate(skeleton, time).world[joint]` holds, composed
    /// without the joints that are not its ancestors — what sampling one
    /// joint's curve along a whole clip needs. `None` for an index that names
    /// no skeleton or no joint of it.
    pub fn joint_world(&self, skeleton: usize, joint: usize, time: f64) -> Option<Mat4> {
        evaluate::joint_world(self, skeleton, joint, time)
    }

    /// Author edited joint poses as keys at `time`, in the layer that owns the
    /// skeleton's clip, and keep the in-memory samples in step so the next
    /// evaluation sees the edit.
    ///
    /// The clip's other joints are written as the scene evaluates them at
    /// `time` — on the spline through the imported samples; only the joints
    /// named in `updates` change. `time` is authored as given — a time
    /// between existing samples becomes a new sample rather than being snapped
    /// to one — and only the components an edited joint actually changes are
    /// written there: an edit to a rotation leaves the translation's and the
    /// scale's curves alone. A key whose value the curve already has at that
    /// time is not written either; a caller that needs the curve *held* at a
    /// time wants [`CharacterScene::set_key_components`].
    pub fn set_key(
        &mut self,
        stage: &Stage,
        skeleton: usize,
        time: f64,
        updates: &BTreeMap<String, JointPose>,
    ) -> Result<LayerId, ImportError> {
        author::set_key(self, stage.inner(), skeleton, time, updates)
    }

    /// Author the joints in `updates` as keys at `time`, writing exactly the
    /// components `components` names — whether or not their values differ
    /// from what the curve has there.
    ///
    /// A key is more than a value: it is a point the curve is made to pass
    /// through, and the curve between the keys on either side is shaped by it.
    /// [`CharacterScene::set_key`] leaves out a component whose value did not
    /// move, which is right for an edit and wrong for a whole animation being
    /// written back: over a stretch where a joint holds still, no key would be
    /// written, and the clip would then interpolate across the stretch from
    /// the moving keys around it. This writes every key it is handed.
    pub fn set_key_components(
        &mut self,
        stage: &Stage,
        skeleton: usize,
        time: f64,
        updates: &BTreeMap<String, JointPose>,
        components: Components,
    ) -> Result<LayerId, ImportError> {
        author::set_key_components(self, stage.inner(), skeleton, time, updates, components)
    }
    /// Author blend shape weights at `time` as keys, in the layer that owns
    /// the skeleton's clip, and keep the in-memory weights in step.
    ///
    /// A weight is not a component of a joint: a clip stores every channel's
    /// weight in one array, so a key at a time writes that whole array — the
    /// channels `updates` names at the values it gives, every other channel as
    /// the clip already holds it at `time`. Each name is a channel of the
    /// clip's own list; a name the clip does not have is an error.
    pub fn set_channel_weights(
        &mut self,
        stage: &Stage,
        skeleton: usize,
        time: f64,
        updates: &BTreeMap<String, f32>,
    ) -> Result<LayerId, ImportError> {
        author::set_channel_weights(self, stage.inner(), skeleton, time, updates)
    }

    /// Save every layer [`set_key`](Self::set_key) touched.
    pub fn save(&mut self, stage: &Stage) -> Result<(), ImportError> {        author::save(self, stage.inner())
    }

    /// Whether any authored key has not been saved yet.
    pub fn is_dirty(&self) -> bool {
        !self.authored_layers.is_empty()
    }

    /// Diagnostics, one per lossy or surprising thing import had to do.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The skeleton a mesh's skin binds, if the index is in range.
    pub fn mesh_skeleton(&self, mesh: usize) -> Option<&SkeletonDef> {
        let index = self.meshes.get(mesh)?.skin.skeleton;
        self.skeletons.get(index)
    }
}

impl std::fmt::Debug for CharacterScene {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CharacterScene")
            .field("skeletons", &self.skeletons.len())
            .field("clips", &self.clips.len())
            .field("meshes", &self.meshes.len())
            .field("diagnostics", &self.diagnostics.len())
            .finish()
    }
}
