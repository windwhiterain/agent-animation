//! GPU linear-blend skinning and blend shapes for `agent-renderer`.
//!
//! The work is split the way a frame is:
//!
//! * [`SkinRenderer::sync`] runs when the *structure* changes — the first
//!   frame, a resize, a new mesh set. It uploads everything static (per-mesh
//!   vertex and index buffers, per-mesh material uniforms, and the sparse
//!   blendshape tables a vertex shader reads), allocates one uniform and one
//!   weight storage buffer per skeleton, and rebuilds the graph. A mesh whose
//!   data cannot be used is left out with a diagnostic instead of failing the
//!   whole frame.
//! * [`SkinRenderer::update_pose`] runs every frame. It packs one uniform per
//!   skeleton and one blend shape weight vector per skeleton and hands them to
//!   [`Resources::write_buffer`], so no GPU buffer is rebuilt, no bind group
//!   goes stale, and no static byte is touched again. The morph itself — the
//!   weighted sum of the targets and the normals recomputed from the morphed
//!   triangles — runs in the vertex shader from the static storage buffers;
//!   the CPU never rewrites a vertex.
//!
//! Both write into the caller's [`Resources`]: this crate owns no resources of
//! its own, so a host can draw skinning and its editor layers from one set.
//! `view_proj` lives in the skeleton uniform, so a camera move is also just one
//! write per skeleton.
//!
//! Three vertex formats cover 4, 8 and 16 influences per vertex; each has its
//! own pipeline, generated from one template with the influence count
//! substituted.

use agent_animation::Evaluation;
use agent_renderer_core::{
    BindGroupBinding, BindGroupLayoutEntry, BindGroupLayoutSpec, BlendMode, BufferBindingType,
    BufferId, BufferUsage, ColorAttachment, CompareFunction, DepthAttachment, DepthState,
    DrawPass, Graph, IndexBinding, IndexFormat, LoadOp, Pass, PipelineId, PipelineSpec,
    PrimitiveTopology, RenderError, Resources, ShaderStages, Target, TextureFormat, TextureId,
    TextureUsage, UniformBinding, VertexAttribute, VertexBufferBinding, VertexBufferLayoutSpec,
    VertexFormat, VertexStepMode,
};
use agent_usd::{
    CharacterScene, Interpolation, MAX_JOINTS, MaterialTexture, MeshDef, SkeletonPose,
    SkinningMethod, TextureWrap,
};
use glam::{Mat4, Vec3};
use thiserror::Error;

mod bones;
mod curves;
mod layer;
mod texture;

pub use bones::{
    BoneLines, BoneReport, BoneStyle, DEFAULT_COLOR, DEFAULT_RADIUS, DEFAULT_WIDTH, name_matches,
};
pub use curves::{
    CURVE_WIDTH, CurveLines, CurveStyle, KEY_NODE_COLOR, NODE_RADIUS, ROTATION_COLOR, SPOKE_WIDTH,
    TIME_NODE_COLOR, TRANSLATION_COLOR,
};

const NAMESPACE: u32 = 2;
const DEPTH: TextureId = TextureId::new((NAMESPACE << 16) | 1);
/// One pipeline per influence tier, in [`TIERS`] order.
const PIPELINES: [PipelineId; 3] = [
    PipelineId::new((NAMESPACE << 16) | 2),
    PipelineId::new((NAMESPACE << 16) | 3),
    PipelineId::new((NAMESPACE << 16) | 4),
];
/// Influences per vertex each pipeline carries: the vertex format is chosen by
/// rounding a mesh's influence count up to one of these.
const TIERS: [u8; 3] = [4, 8, 16];

/// `view_proj` + `key` + `eye`, then one 128-byte record per joint slot.
///
/// This is the layout of `struct Skeleton` in the shaders: a `mat4x4` is 64
/// bytes at offset 0, the two `vec4`s follow at 64 and 80, and the `array`
/// starts at 96 (its element alignment is 16).
const SKELETON_HEADER_SIZE: usize = 64 + 16 + 16;
/// One joint record: the skinning matrix and its normal matrix.
const SKIN_SIZE: usize = 128;
/// The whole per-skeleton uniform: everything that changes between frames.
const SKELETON_UNIFORM_SIZE: usize = SKELETON_HEADER_SIZE + MAX_JOINTS * SKIN_SIZE;
/// `geom_bind` + `geom_normal` + `base_color` + the morph/texture flag pack +
/// texture scale, bias and wrap: everything that never changes for a mesh.
/// This is `struct Material` in the shaders.
const MATERIAL_UNIFORM_SIZE: usize = 64 + 64 + 16 + 16 + 16 + 16 + 16;
/// One sparse blendshape entry: position delta (12 bytes) and channel (4).
/// This is `struct MorphEntry` in the vertex shader.
const MORPH_ENTRY_SIZE: usize = 16;
/// One vertex's morph metadata: the range of its entries, the range of its
/// incident triangles, and its base position. This is `struct VertexMorph`.
const MORPH_VERTEX_SIZE: usize = 32;

/// Buffer ids are handed out from fixed slots so that a mesh's buffers keep
/// their identity across frames: slot `i` belongs to `scene.meshes[i]`.
const MESH_SLOT_BASE: u32 = 16;
/// Each mesh occupies a vertex, an index, a material and the three storage
/// buffers of its blendshapes, in that order.
const MESH_SLOT_STRIDE: u32 = 6;
/// The first id reserved for per-skeleton buffers, above every mesh slot.
const SKELETON_SLOT_BASE: u32 = 1 << 14;
/// The first id reserved for decoded base-colour textures (RGBA8 storage
/// buffers), above the skeleton slots.
const TEXTURE_SLOT_BASE: u32 = 1 << 15;
/// How many texture buffers the fixed slots hold before the namespace is full.
const MAX_TEXTURES: usize = u16::MAX as usize + 1 - TEXTURE_SLOT_BASE as usize;
/// Each skeleton occupies its pose uniform and its blend shape weights.
const SKELETON_SLOT_STRIDE: u32 = 2;
/// How many meshes the fixed slots hold before they would reach the skeleton
/// slots.
const MAX_MESHES: usize = ((SKELETON_SLOT_BASE - MESH_SLOT_BASE) / MESH_SLOT_STRIDE) as usize;
/// How many skeletons the fixed slots hold inside the namespace.
const MAX_SKELETONS: usize =
    (u16::MAX as usize - SKELETON_SLOT_BASE as usize + 1) / SKELETON_SLOT_STRIDE as usize;

/// The storage buffer a mesh without blendshape targets binds for all three of
/// its morph entries. The shader never reads them: `Material::morph` is zero.
const EMPTY_STORAGE: BufferId = BufferId::new((NAMESPACE << 16) | 2);
/// One `VertexMorph`, the largest minimum binding size any morph entry asks
/// for, so the dummy satisfies every declared minimum.
const EMPTY_STORAGE_SIZE: usize = MORPH_VERTEX_SIZE;

/// The index buffer is also read as a storage array when a morphed normal
/// walks the mesh's triangles.
const INDEX_AND_STORAGE: BufferUsage = BufferUsage {
    vertex: false,
    index: true,
    uniform: false,
    storage: true,
    copy_dst: true,
};

/// Where the key light sits in the camera's own frame: `x` right, `y` up, `z`
/// back along the viewing direction, so the light turns with the view instead
/// of standing still in the world.
///
/// Above, to the left, and a little behind the eye — the classic three-quarter
/// key. A light exactly at the eye flattens every surface it can see, and a
/// light pinned to the world leaves the far half of an orbit unlit; this angle
/// keeps a face modelled from any yaw without turning into a headlight.
const KEY_IN_VIEW: Vec3 = Vec3::new(-0.42, 0.55, 0.72);
/// The diffuse a surface square-on to the key receives.
const KEY_INTENSITY: f32 = 1.05;
/// The fill rides the eye itself: the diffuse it gives a surface facing the
/// camera. It is what keeps a silhouette readable against the background.
const FILL_INTENSITY: f32 = 0.28;
/// The colour used when a mesh authored no `displayColor`: the tint the stage
/// drew everything with before the per-mesh material slot existed.
const FALLBACK_BASE_COLOR: [f32; 3] = [0.68, 0.5, 1.0];

/// The two directions that change with the camera, packed for `struct Skeleton`
/// in the shaders.
///
/// Everything else about the look — the sky/ground ambience, the wrap that
/// softens the terminator, the rim, the specular, the exposure — is a constant
/// in the fragment shader, beside the arithmetic that reads it. Only what
/// follows the camera crosses from the CPU each frame.
#[derive(Clone, Copy, Debug)]
struct LightRig {
    /// Toward the key light, unit and world space, in `xyz`; its intensity in
    /// `w`.
    key: [f32; 4],
    /// Toward the eye, unit and world space, in `xyz`; the fill's intensity in
    /// `w`.
    eye: [f32; 4],
}

impl LightRig {
    /// Place the rig for a frame drawn with `view_projection`.
    ///
    /// The clip matrix is the only camera a frame carries, and the light has to
    /// ride the camera, so the camera is recovered from the matrix rather than
    /// asked for: no host can then forget to move the light when it orbits.
    ///
    /// `inverse(projection · view)` is `inverse(view) · inverse(projection)`,
    /// whose first two columns are the camera's right and up axes scaled by the
    /// projection's own two factors — normalising them drops the projection and
    /// leaves the world rotation. Those axes are right-handed, so `right × up`
    /// is the way the camera looks *from* and the view direction runs the other
    /// way, into the scene.
    fn from_view_projection(view_projection: Mat4) -> Self {
        let (right, up) = camera_axes(view_projection).unwrap_or((Vec3::X, Vec3::Y));
        // A right × up that is not a direction at all (a projection that
        // collapsed the screen to a point) falls back to a camera looking down
        // `-Z`, which is what an identity clip matrix means.
        let forward = match right.cross(up).try_normalize() {
            Some(back) => -back,
            None => Vec3::NEG_Z,
        };
        let key = match (right * KEY_IN_VIEW.x + up * KEY_IN_VIEW.y - forward * KEY_IN_VIEW.z)
            .try_normalize()
        {
            Some(key) => key,
            None => Vec3::NEG_Z,
        };
        Self {
            key: [key.x, key.y, key.z, KEY_INTENSITY],
            eye: [-forward.x, -forward.y, -forward.z, FILL_INTENSITY],
        }
    }
}

/// The camera's right and up axes in world space, or `None` when the clip
/// matrix is singular or degenerate.
fn camera_axes(view_projection: Mat4) -> Option<(Vec3, Vec3)> {
    let inverse = view_projection.inverse();
    if !inverse.is_finite() {
        return None;
    }
    let right = inverse.x_axis.truncate().try_normalize()?;
    let up = inverse.y_axis.truncate().try_normalize()?;
    Some((right, up))
}

#[derive(Debug, Error)]
pub enum SkinRenderError {
    #[error("mesh {0} has no triangles to draw")]
    EmptyMesh(String),
    #[error("mesh {0} has a triangle index outside its point list")]
    BadIndex(String),
    #[error("mesh {0} uses unsupported dual-quaternion skinning")]
    DualQuaternion(String),
    #[error("mesh {0} has malformed skin weights")]
    Weights(String),
    #[error("mesh {0} names joint {1}, but its skeleton has only {2}")]
    JointIndex(String, u16, usize),
    #[error("mesh {0} binds skeleton {1}, which sync could not allocate a uniform for")]
    MissingSkeleton(String, usize),
    #[error("mesh {0} binds skeleton {1}, which this frame did not evaluate")]
    MissingPose(String, usize),
    #[error("skeleton {0} has more joints than the {MAX_JOINTS} its uniform holds")]
    TooManyJoints(String),
    #[error("skeleton {0}'s evaluated pose does not match the joints it was synced with")]
    PoseMismatch(String),
    #[error("the scene has {0} meshes, more than the fixed buffer slots hold")]
    TooManyMeshes(usize),
    #[error("{0} is singular or non-finite")]
    SingularMatrix(String),
    #[error("update_pose was called before sync")]
    NotSynced,
    #[error("agent-renderer rejected a resource write: {0}")]
    Resource(#[from] RenderError),
    #[error("agent-renderer graph is invalid: {0}")]
    Graph(String),
}

/// What one [`SkinRenderer::sync`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Meshes whose buffers were uploaded and whose draw is in the graph.
    pub meshes_uploaded: usize,
    /// Meshes left out, one diagnostic each in [`SyncReport::diagnostics`].
    pub meshes_skipped: usize,
    /// Skeletons that got a uniform this sync.
    pub skeletons: usize,
    /// Every skip and every degraded path, in the order they were found.
    pub diagnostics: Vec<String>,
}

/// One decoded base-colour image uploaded as a storage buffer.
#[derive(Clone, Debug)]
struct LoadedTexture {
    buffer: BufferId,
    width: u32,
    height: u32,
}

/// The texture parameters one mesh's material uniform and bind group carry.
#[derive(Clone, Copy, Debug)]
struct MeshMaterialTexture {
    buffer: BufferId,
    width: u32,
    height: u32,
    scale: [f32; 4],
    bias: [f32; 4],
    wrap_s: f32,
    wrap_t: f32,
    srgb: bool,
}

impl MeshMaterialTexture {
    fn from_material(texture: &MaterialTexture, loaded: &LoadedTexture) -> Self {
        Self {
            buffer: loaded.buffer,
            width: loaded.width,
            height: loaded.height,
            scale: texture.scale,
            bias: texture.bias,
            wrap_s: wrap_code(texture.wrap_s),
            wrap_t: wrap_code(texture.wrap_t),
            srgb: texture.srgb,
        }
    }
}

fn wrap_code(wrap: TextureWrap) -> f32 {
    match wrap {
        TextureWrap::Repeat => 0.0,
        TextureWrap::Clamp => 1.0,
        TextureWrap::Mirror => 2.0,
    }
}

/// A mesh that made it into the graph.
#[derive(Clone, Debug)]
struct MeshSlot {
    /// Index into [`CharacterScene::meshes`].
    source: usize,
    path: String,
    /// Index into [`TIERS`].
    tier: usize,
}

/// The bytes of a mesh's three static blendshape buffers.
struct MorphData {
    entries: Vec<u8>,
    vertices: Vec<u8>,
    incident: Vec<u8>,
}

/// The pose uniform and the blendshape weights one skeleton writes each frame.
#[derive(Clone, Debug)]
struct SkeletonSlot {
    uniform: BufferId,
    weights: BufferId,
    joints: usize,
    /// How many blend shape channels the skeleton's clip has.
    channels: usize,
    /// The weights last uploaded into `weights`, one per channel, so a frame
    /// that leaves them where they are writes nothing.
    applied: Vec<f32>,
}

/// Persistent CPU-side graph for one skinned character.
///
/// The renderer owns no resources: [`SkinRenderer::sync`] and
/// [`SkinRenderer::update_pose`] write into the [`Resources`] they are given,
/// and the graph they produce names buffers by id, so it stays valid while
/// those ids stay registered.
pub struct SkinRenderer {
    graph: Graph,
    meshes: Vec<MeshSlot>,
    /// Parallel to the scene's skeletons; `None` where a skeleton was skipped.
    skeletons: Vec<Option<SkeletonSlot>>,
    /// Parallel to `skeletons`, for diagnostics.
    skeleton_paths: Vec<String>,
    diagnostics: Vec<String>,
    synced: bool,
    size: (u32, u32),
    /// Reused by [`SkinRenderer::update_pose`], so a frame allocates nothing.
    pose_bytes: Vec<u8>,
    /// Reused by [`SkinRenderer::update_pose`] for one skeleton's weights.
    weight_bytes: Vec<u8>,
}

impl SkinRenderer {
    pub fn new() -> Self {
        Self {
            graph: Graph::default(),
            meshes: Vec::new(),
            skeletons: Vec::new(),
            skeleton_paths: Vec::new(),
            diagnostics: Vec::new(),
            synced: false,
            size: (0, 0),
            pose_bytes: vec![0; SKELETON_UNIFORM_SIZE],
            weight_bytes: Vec::new(),
        }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// How many meshes the graph draws (not how many the scene has).
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// How many skeletons [`SkinRenderer::update_pose`] writes each frame.
    pub fn skeleton_count(&self) -> usize {
        self.skeletons.iter().flatten().count()
    }

    /// What the graph draws: each drawn mesh's index in
    /// [`CharacterScene::meshes`], its prim path, and the influences per vertex
    /// its pipeline carries.
    pub fn meshes(&self) -> impl Iterator<Item = (usize, &str, usize)> {
        self.meshes
            .iter()
            .map(|slot| (slot.source, slot.path.as_str(), TIERS[slot.tier] as usize))
    }

    /// Every skip and degraded path found so far, deduplicated. Cleared by
    /// [`SkinRenderer::sync`].
    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    /// Whether [`SkinRenderer::update_pose`] may be called.
    pub fn is_synced(&self) -> bool {
        self.synced
    }

    /// The size the depth target and the graph were built for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Upload everything static for `scene` and rebuild the graph.
    ///
    /// Call this on the first frame, on a resize, and whenever the mesh set
    /// changes. Per-mesh buffers, material uniforms and the sparse blendshape
    /// storage are registered with [`Resources::insert_buffer`]; skeleton
    /// uniforms and weight buffers are allocated here and only ever rewritten
    /// afterwards, so a subsequent [`SkinRenderer::update_pose`] never changes
    /// a buffer's identity.
    ///
    /// A mesh that cannot be drawn (malformed weights, an out-of-range joint
    /// index, a singular `geomBindTransform`, dual-quaternion skinning, no
    /// triangles) is skipped and reported; the rest of the scene still renders.
    pub fn sync(
        &mut self,
        scene: &CharacterScene,
        size: (u32, u32),
        resources: &mut Resources,
    ) -> Result<SyncReport, SkinRenderError> {
        let size = (size.0.max(1), size.1.max(1));
        if scene.meshes.len() > MAX_MESHES {
            return Err(SkinRenderError::TooManyMeshes(scene.meshes.len()));
        }

        self.diagnostics.clear();
        self.meshes.clear();
        self.skeletons.clear();
        self.skeleton_paths.clear();
        self.synced = false;
        self.size = size;

        for (index, tier) in TIERS.iter().enumerate() {
            resources.insert_pipeline(PIPELINES[index], pipeline(*tier));
        }
        resources.insert_texture(
            DEPTH,
            size.0,
            size.1,
            TextureFormat::Depth32Float,
            TextureUsage::RENDER_ATTACHMENT,
        );
        resources.insert_buffer(
            EMPTY_STORAGE,
            vec![0u8; EMPTY_STORAGE_SIZE],
            BufferUsage::STORAGE,
        );

        let mut skeletons = 0;
        for (index, skeleton) in scene.skeletons.iter().enumerate() {
            self.skeleton_paths.push(skeleton.path.clone());
            if skeleton.joints.len() > MAX_JOINTS || index >= MAX_SKELETONS {
                self.diagnose(SkinRenderError::TooManyJoints(skeleton.path.clone()).to_string());
                self.skeletons.push(None);
                continue;
            }
            let channels = scene
                .clip_maps
                .get(index)
                .and_then(|map| map.as_ref())
                .and_then(|map| scene.clips.get(map.clip))
                .map(|clip| clip.channels.len())
                .unwrap_or(0);
            let uniform = skeleton_uniform_id(index);
            let weights = skeleton_weights_id(index);
            resources.insert_buffer(uniform, initial_skeleton_uniform(), BufferUsage::UNIFORM);
            resources.insert_buffer(
                weights,
                vec![0u8; channels.max(1) * 4],
                BufferUsage::STORAGE,
            );
            self.skeletons.push(Some(SkeletonSlot {
                uniform,
                weights,
                joints: skeleton.joints.len(),
                channels,
                applied: vec![0.0; channels],
            }));
            skeletons += 1;
        }

        let mut passes = vec![Pass::Clear {
            color_targets: vec![ColorAttachment {
                target: Target::Surface,
                load: LoadOp::Clear,
                clear_value: [0.035, 0.045, 0.065, 1.0],
            }],
            depth: Some(DepthAttachment {
                target: DEPTH,
                load: LoadOp::Clear,
                clear_value: 1.0,
            }),
        }];
        let mut uploaded = 0;
        let mut skipped = 0;
        let mut textures: std::collections::BTreeMap<String, LoadedTexture> =
            std::collections::BTreeMap::new();
        let mut next_texture_slot = TEXTURE_SLOT_BASE;
        for (index, mesh) in scene.meshes.iter().enumerate() {
            // The channels of the clip the mesh's skeleton is bound to: what a
            // blend shape target's name resolves to.
            let channels: &[String] = scene
                .clip_maps
                .get(mesh.skin.skeleton)
                .and_then(|map| map.as_ref())
                .and_then(|map| scene.clips.get(map.clip))
                .map(|clip| clip.channels.as_slice())
                .unwrap_or(&[]);

            let material_texture = match mesh
                .material
                .as_ref()
                .and_then(|material| material.base_color_texture.as_ref())
            {
                Some(texture) => {
                    let has_uvs = mesh
                        .uvs
                        .as_ref()
                        .is_some_and(|uvs| uvs.len() == mesh.positions.len());
                    if !has_uvs {
                        self.diagnose(format!(
                            "mesh {} names base colour texture {} but has no matching UVs; \
                             its flat colour is used",
                            mesh.path, texture.file
                        ));
                        None
                    } else {
                        let key = texture.path.clone();
                        if let Some(loaded) = textures.get(&key) {
                            Some(MeshMaterialTexture::from_material(texture, loaded))
                        } else {
                            match texture::load(std::path::Path::new(&texture.path)) {
                                Ok(decoded) => {
                                    if next_texture_slot as usize
                                        >= TEXTURE_SLOT_BASE as usize + MAX_TEXTURES
                                    {
                                        self.diagnose(
                                            "too many distinct base colour textures; the rest \
                                             fall back to their flat colour"
                                                .to_owned(),
                                        );
                                        None
                                    } else {
                                        let buffer = texture_buffer_id(next_texture_slot);
                                        next_texture_slot += 1;
                                        resources.insert_buffer(
                                            buffer,
                                            decoded.packed(),
                                            BufferUsage::STORAGE,
                                        );
                                        let loaded = LoadedTexture {
                                            buffer,
                                            width: decoded.width,
                                            height: decoded.height,
                                        };
                                        let material =
                                            MeshMaterialTexture::from_material(texture, &loaded);
                                        textures.insert(key, loaded);
                                        Some(material)
                                    }
                                }
                                Err(error) => {
                                    self.diagnose(format!(
                                        "mesh {}: base colour texture {} could not be read \
                                         ({error}); its flat colour is used",
                                        mesh.path, texture.file
                                    ));
                                    None
                                }
                            }
                        }
                    }
                }
                None => None,
            };

            match build_mesh(
                index,
                mesh,
                &self.skeletons,
                channels,
                material_texture.as_ref(),
                resources,
            ) {
                Ok((draw, slot)) => {
                    passes.push(Pass::Draw(draw));
                    self.meshes.push(slot);
                    uploaded += 1;
                }
                Err(error) => {
                    skipped += 1;
                    self.diagnose(error.to_string());
                }
            }
        }

        let graph = Graph { passes };
        graph
            .validate(resources)
            .map_err(|error| SkinRenderError::Graph(error.to_string()))?;
        self.graph = graph;
        self.synced = true;
        Ok(SyncReport {
            meshes_uploaded: uploaded,
            meshes_skipped: skipped,
            skeletons,
            diagnostics: self.diagnostics.clone(),
        })
    }

    /// Write this frame's pose into every skeleton uniform and this frame's
    /// blend shape weights into every skeleton's weight storage buffer.
    ///
    /// At most one [`Resources::write_buffer`] for the pose and one for the
    /// weights per skeleton whose weights moved since the last frame; no
    /// buffer is replaced, no bind group goes stale, and the graph and every
    /// buffer's identity stay exactly as [`SkinRenderer::sync`] left them.
    /// The vertex buffer is never rewritten: the shapes are evaluated in the
    /// vertex shader.
    pub fn update_pose(
        &mut self,
        evaluation: &Evaluation,
        view_projection: Mat4,
        resources: &mut Resources,
    ) -> Result<(), SkinRenderError> {
        if !self.synced {
            return Err(SkinRenderError::NotSynced);
        }
        // One rig per frame: the light rides the camera, and every skeleton in
        // the frame is lit by the same one.
        let light = LightRig::from_view_projection(view_projection);
        for index in 0..self.skeletons.len() {
            let Some(slot) = self.skeletons[index].as_ref() else {
                continue;
            };
            let uniform = slot.uniform;
            let joints = slot.joints;
            let weights_buffer = slot.weights;
            let channels = slot.channels;
            let Some(pose) = evaluation.skeletons.get(index) else {
                return Err(SkinRenderError::MissingPose(
                    self.skeleton_paths.get(index).cloned().unwrap_or_default(),
                    index,
                ));
            };
            if pose.skinning.len() != joints {
                return Err(SkinRenderError::PoseMismatch(
                    self.skeleton_paths.get(index).cloned().unwrap_or_default(),
                ));
            }
            let degraded = pack_skeleton(&mut self.pose_bytes, pose, view_projection, &light);
            if degraded > 0 {
                let path = self.skeleton_paths.get(index).cloned().unwrap_or_default();
                self.diagnose(format!(
                    "skeleton {path} has {degraded} joints whose skinning matrix is singular; \
                     they are shaded with identity normals"
                ));
            }
            resources.write_buffer(uniform, &self.pose_bytes)?;

            if channels == 0 {
                continue;
            }
            let provided = evaluation
                .weights
                .get(index)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let unchanged = self.skeletons[index].as_ref().is_some_and(|slot| {
                slot.applied.len() == channels
                    && slot
                        .applied
                        .iter()
                        .enumerate()
                        .all(|(channel, value)| {
                            *value == provided.get(channel).copied().unwrap_or(0.0)
                        })
            });
            if unchanged {
                continue;
            }
            self.weight_bytes.clear();
            self.weight_bytes.reserve(channels * 4);
            for channel in 0..channels {
                let value = provided.get(channel).copied().unwrap_or(0.0);
                self.weight_bytes.extend_from_slice(&value.to_le_bytes());
            }
            resources.write_buffer(weights_buffer, &self.weight_bytes)?;
            if let Some(slot) = self.skeletons[index].as_mut() {
                slot.applied.clear();
                slot.applied.extend(
                    (0..channels).map(|channel| provided.get(channel).copied().unwrap_or(0.0)),
                );
            }
        }
        Ok(())
    }

    fn diagnose(&mut self, message: String) {
        if !self.diagnostics.iter().any(|seen| *seen == message) {
            self.diagnostics.push(message);
        }
    }
}

impl Default for SkinRenderer {
    fn default() -> Self {
        Self::new()
    }
}

fn mesh_slot(index: usize) -> u32 {
    MESH_SLOT_BASE + index as u32 * MESH_SLOT_STRIDE
}

fn vertex_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | mesh_slot(index))
}

fn index_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (mesh_slot(index) + 1))
}

fn material_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (mesh_slot(index) + 2))
}

fn morph_entries_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (mesh_slot(index) + 3))
}

fn morph_vertices_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (mesh_slot(index) + 4))
}

fn incident_buffer_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (mesh_slot(index) + 5))
}

fn skeleton_uniform_id(index: usize) -> BufferId {
    BufferId::new(
        (NAMESPACE << 16) | (SKELETON_SLOT_BASE + index as u32 * SKELETON_SLOT_STRIDE),
    )
}

fn skeleton_weights_id(index: usize) -> BufferId {
    BufferId::new(
        (NAMESPACE << 16)
            | (SKELETON_SLOT_BASE + index as u32 * SKELETON_SLOT_STRIDE + 1),
    )
}

fn texture_buffer_id(slot: u32) -> BufferId {
    BufferId::new((NAMESPACE << 16) | slot)
}

fn tier_index(influences: u8) -> usize {
    TIERS
        .iter()
        .position(|tier| influences <= *tier)
        .unwrap_or(TIERS.len() - 1)
}

/// Register one mesh's buffers and build its draw pass.
fn build_mesh(
    mesh_index: usize,
    mesh: &MeshDef,
    skeletons: &[Option<SkeletonSlot>],
    channels: &[String],
    texture: Option<&MeshMaterialTexture>,
    resources: &mut Resources,
) -> Result<(DrawPass, MeshSlot), SkinRenderError> {
    if mesh.skin.method == SkinningMethod::DualQuaternion {
        return Err(SkinRenderError::DualQuaternion(mesh.path.clone()));
    }
    if mesh.positions.is_empty() || mesh.indices.is_empty() || mesh.indices.len() % 3 != 0 {
        return Err(SkinRenderError::EmptyMesh(mesh.path.clone()));
    }
    if mesh
        .indices
        .iter()
        .any(|index| *index as usize >= mesh.positions.len())
    {
        return Err(SkinRenderError::BadIndex(mesh.path.clone()));
    }
    let skeleton = mesh.skin.skeleton;
    let slot = skeletons
        .get(skeleton)
        .and_then(|slot| slot.as_ref())
        .ok_or_else(|| SkinRenderError::MissingSkeleton(mesh.path.clone(), skeleton))?;
    let skeleton_uniform = slot.uniform;
    let skeleton_weights = slot.weights;
    let joints = slot.joints;

    let tier = tier_index(mesh.skin.influences);
    let vertices = pack_vertices(mesh, TIERS[tier], joints)?;
    let morph_data = build_morph(mesh, channels);
    let has_morph = morph_data.is_some();

    let mut indices = Vec::with_capacity(mesh.indices.len() * 4);
    for index in &mesh.indices {
        indices.extend_from_slice(&index.to_le_bytes());
    }

    let vertex_buffer = vertex_buffer_id(mesh_index);
    let index_buffer = index_buffer_id(mesh_index);
    let material_buffer = material_buffer_id(mesh_index);
    resources.insert_buffer(vertex_buffer, vertices, BufferUsage::VERTEX);
    resources.insert_buffer(index_buffer, indices, INDEX_AND_STORAGE);
    resources.insert_buffer(
        material_buffer,
        pack_material(mesh, has_morph, texture)?,
        BufferUsage::UNIFORM,
    );

    let (morph_entries, morph_vertices, morph_incident) = match morph_data {
        Some(data) => {
            let entries = morph_entries_buffer_id(mesh_index);
            let vertices = morph_vertices_buffer_id(mesh_index);
            let incident = incident_buffer_id(mesh_index);
            resources.insert_buffer(entries, data.entries, BufferUsage::STORAGE);
            resources.insert_buffer(vertices, data.vertices, BufferUsage::STORAGE);
            resources.insert_buffer(incident, data.incident, BufferUsage::STORAGE);
            (entries, vertices, incident)
        }
        None => (EMPTY_STORAGE, EMPTY_STORAGE, EMPTY_STORAGE),
    };

    let draw = DrawPass {
        pipeline: PIPELINES[tier],
        vertex_buffers: vec![VertexBufferBinding {
            slot: 0,
            buffer: vertex_buffer,
        }],
        index: Some(IndexBinding {
            buffer: index_buffer,
            format: IndexFormat::Uint32,
            count: mesh.indices.len() as u32,
        }),
        bind_groups: vec![
            BindGroupBinding {
                entries: vec![
                    UniformBinding {
                        binding: 0,
                        buffer: skeleton_uniform,
                        offset: 0,
                        size: None,
                    },
                    UniformBinding {
                        binding: 1,
                        buffer: skeleton_weights,
                        offset: 0,
                        size: None,
                    },
                ],
            },
            BindGroupBinding {
                entries: vec![
                    UniformBinding {
                        binding: 0,
                        buffer: material_buffer,
                        offset: 0,
                        size: None,
                    },
                    UniformBinding {
                        binding: 1,
                        buffer: texture
                            .map(|texture| texture.buffer)
                            .unwrap_or(EMPTY_STORAGE),
                        offset: 0,
                        size: None,
                    },
                ],
            },
            BindGroupBinding {
                entries: vec![
                    UniformBinding {
                        binding: 0,
                        buffer: morph_entries,
                        offset: 0,
                        size: None,
                    },
                    UniformBinding {
                        binding: 1,
                        buffer: morph_vertices,
                        offset: 0,
                        size: None,
                    },
                    UniformBinding {
                        binding: 2,
                        buffer: morph_incident,
                        offset: 0,
                        size: None,
                    },
                    UniformBinding {
                        binding: 3,
                        buffer: index_buffer,
                        offset: 0,
                        size: None,
                    },
                ],
            },
        ],
        color_targets: vec![ColorAttachment {
            target: Target::Surface,
            load: LoadOp::Load,
            clear_value: [0.0; 4],
        }],
        depth: Some(DepthAttachment {
            target: DEPTH,
            load: LoadOp::Load,
            clear_value: 1.0,
        }),
        vertex_count: mesh.positions.len() as u32,
        instance_count: 1,
    };
    Ok((
        draw,
        MeshSlot {
            source: mesh_index,
            path: mesh.path.clone(),
            tier,
        },
    ))
}

/// Build the static storage tables one mesh's vertex shader reads for its
/// blendshapes: the sparse (channel, offset) entries, the per-vertex ranges
/// with each base position, and each vertex's incident triangles (for the
/// normals the asset does not author). `None` when no target names a channel
/// of the mesh's clip or no target moves a point.
fn build_morph(mesh: &MeshDef, channels: &[String]) -> Option<MorphData> {
    let vertex_count = mesh.positions.len();
    let mut targets: Vec<(usize, &[u32], &[[f32; 3]])> = Vec::new();
    for shape in &mesh.blend_shapes {
        let Some(channel) = channels.iter().position(|name| name == &shape.channel) else {
            continue;
        };
        targets.push((
            channel,
            shape.point_indices.as_slice(),
            shape.offsets.as_slice(),
        ));
    }
    if targets.is_empty() {
        return None;
    }

    // Each vertex's incident triangles, in triangle order.
    let mut incident_counts = vec![0u32; vertex_count];
    for triangle in mesh.indices.chunks_exact(3) {
        for corner in triangle {
            let vertex = *corner as usize;
            incident_counts[vertex] = incident_counts[vertex].saturating_add(1);
        }
    }
    let mut incident_starts = vec![0u32; vertex_count];
    let mut incident_total = 0u32;
    for vertex in 0..vertex_count {
        incident_starts[vertex] = incident_total;
        incident_total = incident_total.saturating_add(incident_counts[vertex]);
    }
    let mut incident = vec![0u32; incident_total as usize];
    let mut cursor = incident_starts.clone();
    for (triangle_index, triangle) in mesh.indices.chunks_exact(3).enumerate() {
        for corner in triangle {
            let vertex = *corner as usize;
            let at = cursor[vertex] as usize;
            cursor[vertex] += 1;
            incident[at] = triangle_index as u32;
        }
    }

    // One entry per (channel, point) a target moves; a point a single target
    // names twice gets the sum of its offsets, as the CPU sum did.
    let mut counts = vec![0u32; vertex_count];
    let mut delta = vec![[0.0f32; 3]; vertex_count];
    let mut seen = vec![0u32; vertex_count];
    let mut touched: Vec<u32> = Vec::new();
    let mut pending: Vec<(u32, u32, [f32; 3])> = Vec::new();
    for (stamp, (channel, points, offsets)) in targets.iter().enumerate() {
        let stamp = stamp as u32 + 1;
        touched.clear();
        for (point, offset) in points.iter().zip(offsets.iter()) {
            let point = *point as usize;
            if point >= vertex_count {
                continue;
            }
            if seen[point] != stamp {
                seen[point] = stamp;
                touched.push(point as u32);
                delta[point] = *offset;
            } else {
                delta[point][0] += offset[0];
                delta[point][1] += offset[1];
                delta[point][2] += offset[2];
            }
        }
        for &point in &touched {
            counts[point as usize] = counts[point as usize].saturating_add(1);
            pending.push((point, *channel as u32, delta[point as usize]));
        }
    }
    let entries_count: u32 = counts.iter().copied().sum();
    if entries_count == 0 {
        return None;
    }
    let mut entry_starts = vec![0u32; vertex_count];
    let mut total = 0u32;
    for vertex in 0..vertex_count {
        entry_starts[vertex] = total;
        total += counts[vertex];
    }
    let mut entries = vec![0u8; entries_count as usize * MORPH_ENTRY_SIZE];
    let mut entry_cursor = entry_starts.clone();
    for (point, channel, offset) in pending {
        let vertex = point as usize;
        let at = entry_cursor[vertex] as usize * MORPH_ENTRY_SIZE;
        entry_cursor[vertex] += 1;
        for axis in 0..3 {
            entries[at + axis * 4..at + axis * 4 + 4]
                .copy_from_slice(&offset[axis].to_le_bytes());
        }
        entries[at + 12..at + 16].copy_from_slice(&channel.to_le_bytes());
    }

    let mut vertices = vec![0u8; vertex_count * MORPH_VERTEX_SIZE];
    for vertex in 0..vertex_count {
        let at = vertex * MORPH_VERTEX_SIZE;
        vertices[at..at + 4].copy_from_slice(&entry_starts[vertex].to_le_bytes());
        vertices[at + 4..at + 8].copy_from_slice(&counts[vertex].to_le_bytes());
        vertices[at + 8..at + 12].copy_from_slice(&incident_starts[vertex].to_le_bytes());
        vertices[at + 12..at + 16].copy_from_slice(&incident_counts[vertex].to_le_bytes());
        for axis in 0..3 {
            vertices[at + 16 + axis * 4..at + 16 + axis * 4 + 4]
                .copy_from_slice(&mesh.positions[vertex][axis].to_le_bytes());
        }
    }

    let mut incident_bytes = Vec::with_capacity(incident.len() * 4);
    for triangle in incident {
        incident_bytes.extend_from_slice(&triangle.to_le_bytes());
    }

    Some(MorphData {
        entries,
        vertices,
        incident: incident_bytes,
    })
}

/// Pack one mesh's vertices into the layout `tier` expects: position, normal,
/// then `tier / 4` `vec4` joint groups and `tier / 4` `vec4` weight groups.
/// Influences beyond the mesh's own count are padded with zero weights.
fn pack_vertices(mesh: &MeshDef, tier: u8, joints: usize) -> Result<Vec<u8>, SkinRenderError> {
    let skin = &mesh.skin;
    let influences = skin.influences as usize;
    if influences == 0 || influences > tier as usize {
        return Err(SkinRenderError::Weights(mesh.path.clone()));
    }
    let vertex_count = mesh.positions.len();
    let rows = match skin.interpolation {
        Interpolation::Constant => 1,
        Interpolation::Vertex => vertex_count,
    };
    let expected = rows * influences;
    if skin.joint_indices.len() != expected || skin.joint_weights.len() != expected {
        return Err(SkinRenderError::Weights(mesh.path.clone()));
    }
    if let Some(index) = skin
        .joint_indices
        .iter()
        .find(|index| **index as usize >= joints)
    {
        return Err(SkinRenderError::JointIndex(
            mesh.path.clone(),
            *index,
            joints,
        ));
    }

    let groups = (tier / 4) as usize;
    let normals = mesh.normals.as_deref().unwrap_or(&[]);
    let uvs = mesh.uvs.as_deref().unwrap_or(&[]);
    let mut bytes = Vec::with_capacity(vertex_count * (32 + 32 * groups));
    for vertex in 0..vertex_count {
        let row = match skin.interpolation {
            Interpolation::Constant => 0,
            Interpolation::Vertex => vertex,
        };
        push_f32(&mut bytes, mesh.positions[vertex]);
        push_f32(
            &mut bytes,
            normals.get(vertex).copied().unwrap_or([0.0, 0.0, 1.0]),
        );
        push_f32(&mut bytes, uvs.get(vertex).copied().unwrap_or([0.0, 0.0]));
        for slot in 0..tier as usize {
            if slot < influences {
                let source = row * influences + slot;
                push_f32(&mut bytes, [skin.joint_indices[source] as f32]);
            } else {
                push_f32(&mut bytes, [0.0]);
            }
        }
        for slot in 0..tier as usize {
            if slot < influences {
                let source = row * influences + slot;
                push_f32(&mut bytes, [skin.joint_weights[source]]);
            } else {
                push_f32(&mut bytes, [0.0]);
            }
        }
    }
    Ok(bytes)
}

/// Pack one mesh's static material uniform: `geom_bind`, its normal matrix,
/// the base colour, the morph/texture flag pack, and the texture scale, bias
/// and wrap. `morph.x` is 1 when the vertex shader evaluates blend shapes,
/// `morph.y` is 1 when the fragment shader samples a base-colour texture, and
/// `morph.z`/`morph.w` are that texture's width and height.
fn pack_material(
    mesh: &MeshDef,
    has_morph: bool,
    texture: Option<&MeshMaterialTexture>,
) -> Result<Vec<u8>, SkinRenderError> {
    let geom_normal = normal_matrix(mesh.skin.geom_bind).ok_or_else(|| {
        SkinRenderError::SingularMatrix(format!("{}'s geomBindTransform", mesh.path))
    })?;
    let color = if texture.is_some() {
        mesh.material
            .as_ref()
            .and_then(|material| material.base_color_factor)
            .unwrap_or([1.0, 1.0, 1.0])
    } else {
        base_color(mesh)
    };
    let mut bytes = vec![0u8; MATERIAL_UNIFORM_SIZE];
    let mut offset = write_matrix(&mut bytes, 0, mesh.skin.geom_bind);
    offset = write_matrix(&mut bytes, offset, geom_normal);
    offset = write_vec4(&mut bytes, offset, [color[0], color[1], color[2], 1.0]);
    offset = write_vec4(
        &mut bytes,
        offset,
        [
            if has_morph { 1.0 } else { 0.0 },
            if texture.is_some() { 1.0 } else { 0.0 },
            texture.map_or(0.0, |texture| texture.width as f32),
            texture.map_or(0.0, |texture| texture.height as f32),
        ],
    );
    let (scale, bias, wrap) = match texture {
        Some(texture) => (
            texture.scale,
            texture.bias,
            [
                texture.wrap_s,
                texture.wrap_t,
                if texture.srgb { 1.0 } else { 0.0 },
                0.0,
            ],
        ),
        None => ([1.0; 4], [0.0; 4], [0.0; 4]),
    };
    offset = write_vec4(&mut bytes, offset, scale);
    offset = write_vec4(&mut bytes, offset, bias);
    write_vec4(&mut bytes, offset, wrap);
    Ok(bytes)
}

/// The content a skeleton uniform holds before its first pose is written, so
/// that the graph can be validated the moment `sync` returns.
fn initial_skeleton_uniform() -> Vec<u8> {
    let mut bytes = vec![0u8; SKELETON_UNIFORM_SIZE];
    pack_skeleton(
        &mut bytes,
        &SkeletonPose::default(),
        Mat4::IDENTITY,
        &LightRig::from_view_projection(Mat4::IDENTITY),
    );
    bytes
}

/// The flat base colour a mesh is drawn with when it has no base-colour
/// texture: its `UsdPreviewSurface` `baseColorFactor` where authored, else
/// `primvars:displayColor`, else the pre-split placeholder.
fn base_color(mesh: &MeshDef) -> [f32; 3] {
    mesh.material
        .as_ref()
        .and_then(|material| material.base_color_factor.or(material.display_color))
        .unwrap_or(FALLBACK_BASE_COLOR)
}

/// Fill one skeleton uniform. Returns how many joint records had a singular
/// skinning matrix (their normal matrix is then the identity).
fn pack_skeleton(
    bytes: &mut [u8],
    pose: &SkeletonPose,
    view_projection: Mat4,
    light: &LightRig,
) -> usize {
    assert_eq!(bytes.len(), SKELETON_UNIFORM_SIZE);
    let mut offset = write_matrix(bytes, 0, view_projection);
    offset = write_vec4(bytes, offset, light.key);
    offset = write_vec4(bytes, offset, light.eye);
    let mut singular = 0;
    for joint in 0..MAX_JOINTS {
        let matrix = pose.skinning.get(joint).copied().unwrap_or(Mat4::IDENTITY);
        offset = write_matrix(bytes, offset, matrix);
        let normal = match normal_matrix(matrix) {
            Some(normal) => normal,
            None => {
                singular += 1;
                Mat4::IDENTITY
            }
        };
        offset = write_matrix(bytes, offset, normal);
    }
    debug_assert_eq!(offset, SKELETON_UNIFORM_SIZE);
    singular
}

/// The inverse transpose of the matrix's linear part, which is what a normal has
/// to be transformed by. Translation does not matter: normals are directions.
fn normal_matrix(matrix: Mat4) -> Option<Mat4> {
    let determinant = matrix.determinant();
    if !determinant.is_finite() || determinant.abs() <= 1.0e-12 {
        return None;
    }
    let inverse = matrix.inverse();
    if !inverse.is_finite() {
        return None;
    }
    Some(inverse.transpose())
}

fn push_f32<const N: usize>(bytes: &mut Vec<u8>, value: [f32; N]) {
    for value in value {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn write_matrix(bytes: &mut [u8], offset: usize, matrix: Mat4) -> usize {
    for (index, value) in matrix.to_cols_array().iter().enumerate() {
        let start = offset + index * 4;
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
    offset + 64
}

fn write_vec4(bytes: &mut [u8], offset: usize, value: [f32; 4]) -> usize {
    for (index, value) in value.iter().enumerate() {
        let start = offset + index * 4;
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
    offset + 16
}

fn pipeline(tier: u8) -> PipelineSpec {
    let groups = (tier / 4) as usize;
    let stride = 32 + 32 * groups;
    let mut attributes = vec![
        VertexAttribute {
            location: 0,
            format: VertexFormat::Float32x3,
            offset: 0,
        },
        VertexAttribute {
            location: 1,
            format: VertexFormat::Float32x3,
            offset: 12,
        },
        VertexAttribute {
            location: 2,
            format: VertexFormat::Float32x2,
            offset: 24,
        },
    ];
    for group in 0..groups {
        attributes.push(VertexAttribute {
            location: 3 + group as u32,
            format: VertexFormat::Float32x4,
            offset: (32 + 16 * group) as u64,
        });
    }
    for group in 0..groups {
        attributes.push(VertexAttribute {
            location: (3 + groups + group) as u32,
            format: VertexFormat::Float32x4,
            offset: (32 + 16 * groups + 16 * group) as u64,
        });
    }
    let (vertex_shader, fragment_shader) = shaders(tier);
    PipelineSpec {
        vertex_shader,
        fragment_shader,
        vertex_entry_point: "vertex_main".into(),
        fragment_entry_point: "fragment_main".into(),
        vertex_buffer_layouts: vec![VertexBufferLayoutSpec {
            array_stride: stride as u64,
            step_mode: VertexStepMode::Vertex,
            attributes,
        }],
        // Group 0 is the per-skeleton data: the pose uniform and the blend
        // shape weights. Group 1 is the per-mesh material uniform. Group 2 is
        // the per-mesh blendshape tables: sparse entries, per-vertex ranges
        // with base positions, incident triangles, and the index buffer bound
        // as storage so the normal recomputation can name a triangle's corners.
        bind_group_layouts: vec![
            BindGroupLayoutSpec {
                entries: vec![
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        binding_type: BufferBindingType::Uniform,
                        min_binding_size: Some(SKELETON_UNIFORM_SIZE as u64),
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(4),
                    },
                ],
            },
            BindGroupLayoutSpec {
                entries: vec![
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        binding_type: BufferBindingType::Uniform,
                        min_binding_size: Some(MATERIAL_UNIFORM_SIZE as u64),
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::FRAGMENT,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(4),
                    },
                ],
            },
            BindGroupLayoutSpec {
                entries: vec![
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(MORPH_ENTRY_SIZE as u64),
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(MORPH_VERTEX_SIZE as u64),
                    },
                    BindGroupLayoutEntry {
                        binding: 2,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(4),
                    },
                    BindGroupLayoutEntry {
                        binding: 3,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(4),
                    },
                ],
            },
        ],
        topology: PrimitiveTopology::TriangleList,
        depth: Some(DepthState {
            write_enabled: true,
            compare: CompareFunction::Less,
        }),
        color_target_blends: vec![BlendMode::Opaque],
    }
}

/// One shader template, with the influence count substituted in. `tier` is 4, 8
/// or 16, so the vertex feeds itself in `tier / 4` `vec4` joint groups and the
/// same number of weight groups.
fn shaders(tier: u8) -> (String, String) {
    let groups = (tier / 4) as usize;
    let mut inputs = String::new();
    for group in 0..groups {
        inputs.push_str(&format!(
            "    @location({}) joints{}: vec4<f32>,\n",
            3 + group,
            group
        ));
    }
    for group in 0..groups {
        inputs.push_str(&format!(
            "    @location({}) weights{}: vec4<f32>,\n",
            3 + groups + group,
            group
        ));
    }
    let mut accumulate = String::new();
    for group in 0..groups {
        for lane in ["x", "y", "z", "w"] {
            accumulate.push_str(&format!(
                "    accumulate(i32(input.joints{group}.{lane}), input.weights{group}.{lane}, \
                 skel_position, skel_normal, &position, &normal);\n"
            ));
        }
    }
    let vertex = VERTEX_TEMPLATE
        .replace("/* joint inputs */", &inputs)
        .replace("/* accumulate */", &accumulate);
    let fragment = FRAGMENT_TEMPLATE.to_string();
    (vertex, fragment)
}

const VERTEX_TEMPLATE: &str = r#"
struct Skin {
    transform: mat4x4<f32>,
    normal: mat4x4<f32>,
};

struct Skeleton {
    view_proj: mat4x4<f32>,
    key: vec4<f32>,
    eye: vec4<f32>,
    skins: array<Skin, 256>,
};

struct Material {
    geom_bind: mat4x4<f32>,
    geom_normal: mat4x4<f32>,
    base_color: vec4<f32>,
    // x: blendshapes on; y: base-colour texture on; z/w: texture width/height.
    morph: vec4<f32>,
    tex_scale: vec4<f32>,
    tex_bias: vec4<f32>,
    // x: wrapS (0 repeat, 1 clamp, 2 mirror); y: wrapT; z: sRGB flag.
    tex_wrap: vec4<f32>,
};

// One sparse displacement in the mesh's own point space, before `geom_bind`.
struct MorphEntry {
    offset: vec3<f32>,
    channel: u32,
};

// What one point of a mesh needs to evaluate the shapes: the range of its
// entries, the range of its incident triangles, and its base position.
struct VertexMorph {
    entries: vec2<u32>,
    triangles: vec2<u32>,
    position: vec4<f32>,
};

@group(0) @binding(0) var<uniform> skel: Skeleton;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(1) @binding(0) var<uniform> mat: Material;
@group(2) @binding(0) var<storage, read> morph_entries: array<MorphEntry>;
@group(2) @binding(1) var<storage, read> mesh_vertices: array<VertexMorph>;
@group(2) @binding(2) var<storage, read> incident_triangles: array<u32>;
@group(2) @binding(3) var<storage, read> triangles: array<u32>;

struct VertexInput {
    @builtin(vertex_index) vertex_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
/* joint inputs */};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn morphed_position(vertex: u32) -> vec3<f32> {
    var position = mesh_vertices[vertex].position.xyz;
    let range = mesh_vertices[vertex].entries;
    let end = range.x + range.y;
    for (var index = range.x; index < end; index = index + 1u) {
        let entry = morph_entries[index];
        position = position + entry.offset * weights[entry.channel];
    }
    return position;
}

// The asset authors no `normalOffsets`, so a morphed normal is not known: it
// is recomputed from the morphed triangles with the importer's own rule (the
// area-weighted sum of incident face normals, normalised, falling back to +Z).
fn morphed_normal(vertex: u32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let range = mesh_vertices[vertex].triangles;
    let end = range.x + range.y;
    for (var index = range.x; index < end; index = index + 1u) {
        let corner = incident_triangles[index] * 3u;
        let a = morphed_position(triangles[corner]);
        let b = morphed_position(triangles[corner + 1u]);
        let c = morphed_position(triangles[corner + 2u]);
        sum = sum + cross(b - a, c - a);
    }
    let magnitude = length(sum);
    if (magnitude > 0.0) {
        return sum / magnitude;
    }
    return vec3<f32>(0.0, 0.0, 1.0);
}

fn accumulate(
    joint: i32,
    weight: f32,
    skel_position: vec3<f32>,
    skel_normal: vec3<f32>,
    position: ptr<function, vec3<f32>>,
    normal: ptr<function, vec3<f32>>,
) {
    if (weight <= 0.0) {
        return;
    }
    let index = u32(max(joint, 0));
    *position = *position + (skel.skins[index].transform * vec4<f32>(skel_position, 1.0)).xyz * weight;
    *normal = *normal + (skel.skins[index].normal * vec4<f32>(skel_normal, 0.0)).xyz * weight;
}

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    var base_position = input.position;
    var base_normal = input.normal;
    if (mat.morph.x > 0.5) {
        base_position = morphed_position(input.vertex_index);
        base_normal = morphed_normal(input.vertex_index);
    }
    let skel_position = (mat.geom_bind * vec4<f32>(base_position, 1.0)).xyz;
    let skel_normal = (mat.geom_normal * vec4<f32>(base_normal, 0.0)).xyz;
    var position = vec3<f32>(0.0);
    var normal = vec3<f32>(0.0);
/* accumulate */    var output: VertexOutput;
    output.position = skel.view_proj * vec4<f32>(position, 1.0);
    output.normal = normalize(normal);
    output.color = mat.base_color.rgb;
    output.uv = input.uv;
    return output;
}
"#;

const FRAGMENT_TEMPLATE: &str = r#"
struct Skin {
    transform: mat4x4<f32>,
    normal: mat4x4<f32>,
};

struct Skeleton {
    view_proj: mat4x4<f32>,
    key: vec4<f32>,
    eye: vec4<f32>,
    skins: array<Skin, 256>,
};

struct Material {
    geom_bind: mat4x4<f32>,
    geom_normal: mat4x4<f32>,
    base_color: vec4<f32>,
    morph: vec4<f32>,
    tex_scale: vec4<f32>,
    tex_bias: vec4<f32>,
    tex_wrap: vec4<f32>,
};

@group(0) @binding(0) var<uniform> skel: Skeleton;
@group(1) @binding(0) var<uniform> mat: Material;
// The base-colour image, decoded to RGBA8 and packed one texel per u32 in a
// storage buffer; `mat.morph.y` says whether this mesh has one.
@group(1) @binding(1) var<storage, read> texels: array<u32>;

// The look of the stage, in one place: only `skel.key` and `skel.eye` move
// between frames, so everything that does not is written here, beside the
// arithmetic that reads it.

// How much of the key a surface turned away from it still keeps, as a fraction
// of the light it would get head-on. This soft-wraps the terminator: the turn
// from light to shade becomes a gradient instead of a hard line, and nothing
// facing away from the key is pure black.
const WRAP: f32 = 0.35;
// A key slightly warmer than the sky it is balanced against.
const KEY_TINT = vec3<f32>(1.0, 0.98, 0.95);
// Ambient from above and from below. The hemisphere is what gives the dark side
// its gradient: the same surface turns from sky-lit to ground-lit as it tilts,
// so shade is never one flat value.
const SKY = vec3<f32>(0.22, 0.26, 0.33);
const GROUND = vec3<f32>(0.10, 0.09, 0.085);
// The camera-side fill, cool like the sky it stands in for.
const FILL_TINT = vec3<f32>(0.80, 0.86, 1.0);
// A grazing edge on the silhouette, and a restrained highlight: a rounded cheek
// needs something to separate it from a flat plane.
const RIM: f32 = 0.30;
const RIM_TINT = vec3<f32>(0.55, 0.65, 0.85);
const SPECULAR: f32 = 0.12;
const SHININESS: f32 = 40.0;
// The exposure the composed linear colour is tone-mapped with.
const EXPOSURE: f32 = 1.5;

struct FragmentInput {
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    let low = color / 12.92;
    let high = pow((color + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, color <= vec3<f32>(0.04045));
}

fn wrap_index(value: i32, size: i32, mode: f32) -> u32 {
    if (mode > 1.5) {
        let period = size * 2;
        var wrapped = value % period;
        if (wrapped < 0) {
            wrapped = wrapped + period;
        }
        if (wrapped >= size) {
            wrapped = period - 1 - wrapped;
        }
        return u32(wrapped);
    }
    if (mode > 0.5) {
        return u32(clamp(value, 0, size - 1));
    }
    var wrapped = value % size;
    if (wrapped < 0) {
        wrapped = wrapped + size;
    }
    return u32(wrapped);
}

fn mirror_coordinate(value: f32) -> f32 {
    let folded = value - 2.0 * floor(value * 0.5);
    return select(2.0 - folded, folded, folded <= 1.0);
}

fn map_uv(uv: vec2<f32>, wrap: vec2<f32>) -> vec2<f32> {
    var result = uv;
    if (wrap.x > 0.5 && wrap.x < 1.5) {
        result.x = clamp(result.x, 0.0, 1.0);
    } else if (wrap.x > 1.5) {
        result.x = mirror_coordinate(result.x);
    }
    if (wrap.y > 0.5 && wrap.y < 1.5) {
        result.y = clamp(result.y, 0.0, 1.0);
    } else if (wrap.y > 1.5) {
        result.y = mirror_coordinate(result.y);
    }
    return result;
}

fn fetch_texel(x: i32, y: i32, size: vec2<i32>, wrap: vec2<f32>) -> vec4<f32> {
    let px = wrap_index(x, size.x, wrap.x);
    let py = wrap_index(y, size.y, wrap.y);
    let word = texels[py * u32(size.x) + px];
    return vec4<f32>(
        f32(word & 0xffu),
        f32((word >> 8u) & 0xffu),
        f32((word >> 16u) & 0xffu),
        f32((word >> 24u) & 0xffu),
    ) / 255.0;
}

fn sample_base_color(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(i32(mat.morph.z), i32(mat.morph.w));
    let wrap = mat.tex_wrap.xy;
    // USD texture coordinates put v = 0 at the bottom; image rows start at the
    // top, so flip v before sampling.
    let mapped = map_uv(vec2<f32>(uv.x, 1.0 - uv.y), wrap);
    let position = mapped * vec2<f32>(f32(size.x), f32(size.y)) - vec2<f32>(0.5);
    let base = vec2<i32>(i32(floor(position.x)), i32(floor(position.y)));
    let frac = fract(position);
    let c00 = fetch_texel(base.x, base.y, size, wrap);
    let c10 = fetch_texel(base.x + 1, base.y, size, wrap);
    let c01 = fetch_texel(base.x, base.y + 1, size, wrap);
    let c11 = fetch_texel(base.x + 1, base.y + 1, size, wrap);
    let top = mix(c00, c10, frac.x);
    let bottom = mix(c01, c11, frac.x);
    var sampled = mix(top, bottom, frac.y);
    if (mat.tex_wrap.z > 0.5) {
        sampled = vec4<f32>(srgb_to_linear(sampled.rgb), sampled.a);
    }
    return sampled * mat.tex_scale + mat.tex_bias;
}

@fragment
fn fragment_main(input: FragmentInput) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    let key = skel.key.xyz;
    let eye = skel.eye.xyz;
    let facing = max(dot(normal, eye), 0.0);

    var albedo = input.color;
    if (mat.morph.y > 0.5) {
        albedo = albedo * sample_base_color(input.uv).rgb;
    }

    // Key: Lambert, softened by `WRAP`.
    let lambert = max((dot(normal, key) + WRAP) / (1.0 + WRAP), 0.0);
    var radiance = KEY_TINT * (skel.key.w * lambert);

    // Ambient: a hemisphere about the stage's up axis (`Z`, which is the up the
    // camera already orbits about), blended by how much the surface faces up.
    radiance += mix(GROUND, SKY, normal.z * 0.5 + 0.5);

    // Fill from the eye: whatever the camera can see keeps some light, however
    // it is turned to the key.
    radiance += FILL_TINT * (skel.eye.w * facing);

    // Rim and the key's highlight.
    radiance += RIM_TINT * (RIM * pow(1.0 - facing, 3.0));
    let halfway = normalize(key + eye);
    radiance += vec3<f32>(SPECULAR * pow(max(dot(normal, halfway), 0.0), SHININESS) * lambert);

    // Exposure with a soft shoulder: it lifts the midtones and rolls the
    // highlights off, so nothing is crushed to black and nothing burns to a
    // flat white. The target is sRGB, so the encode is the hardware's job.
    let lit = albedo * radiance;
    return vec4<f32>(vec3<f32>(1.0) - exp(-lit * EXPOSURE), 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use agent_usd::{ClipDef, ClipJointMap, Keys, SkeletonDef, SkinDef, Truncation};
    use glam::Vec3;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    fn example(name: &str) -> PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name)
    }

    fn open(name: &str) -> agent_animation::Character {
        agent_animation::Character::open(example(name)).expect("the example stage opens")
    }

    /// One skeleton with two joints, at the origin, in bind pose.
    fn skeleton(path: &str) -> SkeletonDef {
        SkeletonDef {
            path: path.into(),
            joints: vec![format!("{path}/j0"), format!("{path}/j1")],
            parents: vec![-1, 0],
            bind: vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::Y)],
            rest_local: vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::Y)],
            to_world: Mat4::IDENTITY,
            clip: None,
        }
    }

    /// A quad (four points, two triangles) skinned by both joints, with
    /// `influences` slots per vertex (2 used, the rest zero-weighted).
    fn quad(path: &str, influences: u8) -> MeshDef {
        let corners = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let mut joint_indices = Vec::new();
        let mut joint_weights = Vec::new();
        for _ in 0..corners.len() {
            joint_indices.extend_from_slice(&[0, 1]);
            joint_weights.extend_from_slice(&[0.75, 0.25]);
            for slot in 2..influences {
                joint_indices.push(0);
                joint_weights.push(if slot == 0 { 1.0 } else { 0.0 });
            }
        }
        MeshDef {
            path: path.into(),
            positions: corners.to_vec(),
            normals: Some(vec![[0.0, 0.0, 1.0]; corners.len()]),
            uvs: None,
            indices: vec![0, 1, 2, 0, 2, 3],
            skin: SkinDef {
                skeleton: 0,
                geom_bind: Mat4::IDENTITY,
                interpolation: Interpolation::Vertex,
                influences,
                joint_indices,
                joint_weights,
                method: SkinningMethod::ClassicLinear,
                truncated: None::<Truncation>,
            },
            material: None,
            blend_shapes: Vec::new(),
        }
    }

    fn scene_with(skeletons: Vec<SkeletonDef>, meshes: Vec<MeshDef>) -> CharacterScene {
        CharacterScene {
            clip_maps: vec![None; skeletons.len()],
            skeletons,
            clips: Vec::<ClipDef>::new(),
            meshes,
            diagnostics: Vec::new(),
            authored_layers: Default::default(),
        }
    }

    /// A one-skeleton, `meshes`-mesh scene at its rest pose.
    fn synthetic(meshes: usize) -> (CharacterScene, Evaluation) {
        let scene = scene_with(
            vec![skeleton("/Skeleton")],
            (0..meshes)
                .map(|index| quad(&format!("/Quad{index}"), 2))
                .collect(),
        );
        let evaluation = Evaluation {
            skeletons: vec![scene.evaluate(0, 0.0)],
            weights: vec![Vec::new()],
            time: 0.0,
            diagnostics: Vec::new(),
        };
        (scene, evaluation)
    }

    fn snapshot(resources: &Resources) -> BTreeMap<BufferId, (u64, u64)> {
        resources
            .buffers()
            .map(|(id, buffer)| (id, (buffer.version, buffer.revision)))
            .collect()
    }

    fn skeleton_uniforms(renderer: &SkinRenderer) -> BTreeSet<BufferId> {
        renderer
            .skeletons
            .iter()
            .flatten()
            .map(|slot| slot.uniform)
            .collect()
    }

    #[test]
    fn uniform_layout_matches_the_shader_struct() {
        assert_eq!(std::mem::size_of::<Mat4>(), 64);
        // `view_proj` (64) + `key` (16) + `eye` (16), then 256 records.
        assert_eq!(SKELETON_HEADER_SIZE, 96);
        assert_eq!(SKIN_SIZE, 128);
        assert_eq!(SKELETON_UNIFORM_SIZE, 96 + 256 * 128);
        // `geom_bind` + `geom_normal` + `base_color` + the morph/texture pack
        // + texture scale, bias and wrap.
        assert_eq!(MATERIAL_UNIFORM_SIZE, 208);
        assert_eq!(MORPH_ENTRY_SIZE, 16);
        assert_eq!(MORPH_VERTEX_SIZE, 32);
    }

    #[test]
    fn fixed_slots_do_not_overlap() {
        assert!(MAX_MESHES > 89, "the example character must fit");
        let last_mesh =
            (NAMESPACE << 16) | (mesh_slot(MAX_MESHES - 1) + MESH_SLOT_STRIDE - 1);
        let first_skeleton = skeleton_uniform_id(0).0;
        assert!(
            last_mesh < first_skeleton,
            "mesh slots must stay below the skeleton slots"
        );
        assert_eq!(first_skeleton & 0xFFFF, SKELETON_SLOT_BASE);
        assert_eq!(first_skeleton >> 16, NAMESPACE);
        // The ids a scene of this size hands out are stable across syncs.
        assert_eq!(vertex_buffer_id(0), vertex_buffer_id(0));
        assert_ne!(vertex_buffer_id(0), index_buffer_id(0));
        assert_ne!(material_buffer_id(1), vertex_buffer_id(1));
        assert_ne!(morph_entries_buffer_id(0), morph_vertices_buffer_id(0));
        assert_ne!(morph_vertices_buffer_id(0), incident_buffer_id(0));
        assert_ne!(skeleton_uniform_id(0), skeleton_weights_id(0));
        assert!(skeleton_weights_id(MAX_SKELETONS - 1).0 >> 16 == NAMESPACE);
        assert!(skeleton_weights_id(MAX_SKELETONS - 1).0 & 0xFFFF <= u16::MAX as u32);
    }

    #[test]
    fn skeleton_uniform_bytes_sit_where_the_shader_reads_them() {
        let pose = SkeletonPose {
            world: vec![Mat4::IDENTITY],
            skinning: vec![
                Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
                    * Mat4::from_scale(Vec3::new(4.0, 1.0, 1.0)),
            ],
            local: Vec::new(),
        };
        let mut bytes = vec![0u8; SKELETON_UNIFORM_SIZE];
        let view_projection = Mat4::from_scale(Vec3::splat(2.0));
        let light = LightRig::from_view_projection(view_projection);
        let singular = pack_skeleton(&mut bytes, &pose, view_projection, &light);
        assert_eq!(singular, 0);

        let read =
            |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        // `view_proj` occupies the first matrix.
        assert_eq!(read(0), 2.0);
        assert_eq!(read(5 * 4), 2.0);
        // `key` and `eye` follow at 64 and 80.
        assert_eq!(read(64), light.key[0]);
        assert_eq!(read(64 + 3 * 4), KEY_INTENSITY);
        assert_eq!(read(80 + 3 * 4), FILL_INTENSITY);
        // The first joint record starts at 96: its transform, then its normals.
        assert_eq!(read(96 + 0), 4.0);
        assert_eq!(read(96 + 12 * 4), 1.0);
        assert_eq!(read(96 + 13 * 4), 2.0);
        assert_eq!(read(96 + 14 * 4), 3.0);
        assert_eq!(
            read(96 + 64 + 12 * 4),
            0.0,
            "a normal matrix has no translation"
        );
        assert_eq!(read(96 + 64), 0.25, "and is the inverse transpose");
        // Slots past the pose are identity, so a stale index moves nothing.
        let unused = 96 + 200 * 128;
        assert_eq!(read(unused), 1.0);
        assert_eq!(read(unused + 12 * 4), 0.0);
    }

    #[test]
    fn the_key_light_turns_with_the_camera() {
        // The same camera two ways: the rig is built here straight from the
        // camera's own geometry, which is an independent answer from the one
        // the matrix is read for.
        let target = Vec3::new(0.0, 0.0, 1.0);
        let orbit = |yaw: f32| {
            let eye = target + Vec3::new(yaw.sin() * 4.0, yaw.cos() * 4.0, 1.2);
            let forward = (target - eye).normalize();
            let right = forward.cross(Vec3::Z).normalize();
            let up = right.cross(forward);
            let view_projection =
                Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.5, 0.05, 100.0)
                    * Mat4::look_at_rh(eye, target, Vec3::Z);
            let rig = LightRig::from_view_projection(view_projection);
            let world = Vec3::new(rig.key[0], rig.key[1], rig.key[2]);
            let expected =
                (right * KEY_IN_VIEW.x + up * KEY_IN_VIEW.y - forward * KEY_IN_VIEW.z).normalize();
            assert!(
                (world - expected).length() < 1.0e-5,
                "the key direction is the camera's, in world space"
            );
            let eye_dir = Vec3::new(rig.eye[0], rig.eye[1], rig.eye[2]);
            assert!(
                (eye_dir + forward).length() < 1.0e-5,
                "the fill sits at the eye"
            );
            assert!(world.dot(eye_dir) < 0.95, "the key is not a headlight");
            // The light in the camera's own frame: `x` right, `y` up, `z` back.
            let in_view = Vec3::new(world.dot(right), world.dot(up), -world.dot(forward));
            (world, in_view)
        };

        let (first_world, first_view) = orbit(0.0);
        for yaw in [0.9, 1.9, 3.0, -2.4] {
            let (world, in_view) = orbit(yaw);
            // The look is the same from every orbit ...
            assert!(
                (in_view - first_view).length() < 1.0e-5,
                "yaw {yaw}: the key keeps its place in the camera's frame"
            );
            // ... because the light itself turns with the camera.
            assert!(
                (world - first_world).length() > 0.1,
                "yaw {yaw}: the key moved in the world"
            );
        }
    }

    #[test]
    fn a_singular_clip_matrix_still_gives_a_usable_rig() {
        for matrix in [Mat4::ZERO, Mat4::from_scale(Vec3::new(1.0, 0.0, 1.0))] {
            let rig = LightRig::from_view_projection(matrix);
            let key = Vec3::new(rig.key[0], rig.key[1], rig.key[2]);
            let eye = Vec3::new(rig.eye[0], rig.eye[1], rig.eye[2]);
            assert!(key.is_finite() && (key.length() - 1.0).abs() < 1.0e-5);
            assert!(eye.is_finite() && (eye.length() - 1.0).abs() < 1.0e-5);
            assert_eq!(rig.key[3], KEY_INTENSITY);
            assert_eq!(rig.eye[3], FILL_INTENSITY);
        }
    }

    #[test]
    fn the_shader_reads_the_two_directions_the_cpu_packs() {
        let (vertex, fragment) = shaders(4);
        for shader in [&vertex, &fragment] {
            assert!(shader.contains("key: vec4<f32>"));
            assert!(shader.contains("eye: vec4<f32>"));
        }
        assert!(fragment.contains("skel.key.xyz"));
        assert!(fragment.contains("skel.eye.xyz"));
    }

    #[test]
    fn tiers_have_the_documented_strides() {
        assert_eq!(32 + 32 * 1, 64);
        assert_eq!(32 + 32 * 2, 96);
        assert_eq!(32 + 32 * 4, 160);
        assert_eq!(tier_index(1), 0);
        assert_eq!(tier_index(4), 0);
        assert_eq!(tier_index(5), 1);
        assert_eq!(tier_index(8), 1);
        assert_eq!(tier_index(10), 2);
        assert_eq!(tier_index(16), 2);
    }

    #[test]
    fn shaders_grow_with_the_influence_count() {
        for tier in TIERS {
            let groups = (tier / 4) as usize;
            let (vertex, fragment) = shaders(tier);
            // A joint group and a weight group per four influences, all `vec4`
            // (position and normal are `vec3`).
            let input_block = vertex
                .split("struct VertexInput")
                .nth(1)
                .and_then(|rest| rest.split("struct VertexOutput").next())
                .unwrap_or_default();
            assert_eq!(
                input_block.matches("vec4<f32>").count(),
                2 * groups,
                "tier {tier}"
            );
            // Every slot of every group is read exactly once.
            assert_eq!(
                vertex.matches("input.joints").count(),
                tier as usize,
                "tier {tier}"
            );
            assert_eq!(
                vertex.matches("input.weights").count(),
                tier as usize,
                "tier {tier}"
            );
            assert!(!vertex.contains("/*"), "tier {tier} left a placeholder");
            assert!(fragment.contains("fragment_main"), "tier {tier}");
            // The pose comes from group 0 in both stages; the mesh's static
            // data comes from group 1, which only the vertex stage reads.
            assert!(vertex.contains("@group(0) @binding(0)"), "tier {tier}");
            assert!(fragment.contains("@group(0) @binding(0)"), "tier {tier}");
            assert!(vertex.contains("@group(1) @binding(0)"), "tier {tier}");
            assert!(fragment.contains("@group(1) @binding(0)"), "tier {tier}");
            assert!(fragment.contains("@group(1) @binding(1)"), "tier {tier}");
        }
    }

    #[test]
    fn builds_a_valid_skinned_graph_from_the_example_character() {
        let character = open("skin_character.usda");
        let evaluation = character.evaluate();
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer
            .sync(character.scene(), (64, 64), &mut resources)
            .unwrap();
        assert_eq!(report.meshes_uploaded, 1);
        assert_eq!(report.meshes_skipped, 0);
        assert_eq!(report.skeletons, 1);
        assert_eq!(renderer.mesh_count(), 1);
        assert_eq!(renderer.graph().passes.len(), 2);
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
        renderer.graph().validate(&resources).unwrap();
    }

    /// A stage with two skeletons and a mesh on each uploads every skeleton
    /// uniform and every mesh, and one pose update rewrites both skeletons.
    #[test]
    fn two_skeletons_and_their_meshes_draw_together() {
        let first = skeleton("/A");
        let second = skeleton("/B");
        let mut first_mesh = quad("/FirstMesh", 2);
        first_mesh.skin.skeleton = 0;
        let mut second_mesh = quad("/SecondMesh", 2);
        second_mesh.skin.skeleton = 1;
        let scene = scene_with(vec![first, second], vec![first_mesh, second_mesh]);
        let evaluation = Evaluation {
            skeletons: vec![scene.evaluate(0, 0.0), scene.evaluate(1, 0.0)],
            weights: vec![Vec::new(), Vec::new()],
            time: 0.0,
            diagnostics: Vec::new(),
        };
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.skeletons, 2);
        assert_eq!(report.meshes_uploaded, 2);
        assert_eq!(report.meshes_skipped, 0);
        assert_eq!(renderer.skeleton_count(), 2);
        assert_eq!(renderer.mesh_count(), 2);
        assert_eq!(renderer.graph().passes.len(), 3);

        let uniforms = skeleton_uniforms(&renderer);
        assert_eq!(uniforms.len(), 2);
        let before = snapshot(&resources);
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
        let after = snapshot(&resources);
        for uniform in uniforms {
            assert_ne!(
                before[&uniform].1, after[&uniform].1,
                "skeleton uniform {uniform:?} was not rewritten"
            );
        }
        renderer.graph().validate(&resources).unwrap();
    }

    #[test]
    fn update_pose_before_sync_is_refused() {
        let (_, evaluation) = synthetic(1);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let error = renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap_err();
        assert!(matches!(error, SkinRenderError::NotSynced));
        assert!(!renderer.is_synced());
    }

    #[test]
    fn only_skeleton_uniforms_change_between_poses() {
        let (scene, evaluation) = synthetic(2);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        let uniforms = skeleton_uniforms(&renderer);
        assert_eq!(uniforms.len(), 1);
        let sizes: BTreeMap<BufferId, usize> = resources
            .buffers()
            .map(|(id, buffer)| (id, buffer.bytes.len()))
            .collect();

        let before = snapshot(&resources);
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
        let first = snapshot(&resources);
        renderer
            .update_pose(
                &evaluation,
                Mat4::from_scale(Vec3::splat(3.0)),
                &mut resources,
            )
            .unwrap();
        let second = snapshot(&resources);

        assert_eq!(before.len(), second.len(), "no buffer appeared or vanished");
        for (id, (version, _)) in &before {
            assert_eq!(
                second[id].0, *version,
                "buffer {id:?} changed identity across two poses"
            );
        }
        for (id, (_, revision)) in &before {
            let changed = first[id].1 != *revision;
            assert_eq!(
                changed,
                uniforms.contains(id),
                "only skeleton uniforms may be rewritten"
            );
        }
        let rewritten = before
            .keys()
            .filter(|id| first[id].1 != before[id].1)
            .count();
        assert_eq!(
            rewritten,
            renderer.skeleton_count(),
            "one write per skeleton"
        );
        for id in &uniforms {
            assert_eq!(
                sizes[id], SKELETON_UNIFORM_SIZE,
                "a pose write must fill the whole uniform"
            );
            assert_eq!(
                resources.buffer(*id).unwrap().bytes.len(),
                SKELETON_UNIFORM_SIZE
            );
        }
        // The second pose moved nothing but the revisions of those uniforms.
        let moved: Vec<BufferId> = before
            .keys()
            .filter(|id| second[id].1 != first[id].1)
            .copied()
            .collect();
        assert_eq!(moved.len(), renderer.skeleton_count());
        assert!(moved.iter().all(|id| uniforms.contains(id)));
        // And the camera really did reach the shader's `view_proj`.
        let uniform = resources.buffer(*uniforms.iter().next().unwrap()).unwrap();
        let scale = f32::from_le_bytes(uniform.bytes[0..4].try_into().unwrap());
        assert_eq!(scale, 3.0);
    }

    #[test]
    fn two_poses_leave_the_graph_unchanged() {
        let (scene, evaluation) = synthetic(2);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        let before = renderer.graph().clone();
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
        let after_first = renderer.graph().clone();
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
        assert_eq!(before, after_first);
        assert_eq!(before, renderer.graph().clone());
    }

    #[test]
    fn a_broken_mesh_is_skipped_and_the_rest_still_draw() {
        let mut scene = scene_with(
            vec![skeleton("/Skeleton")],
            vec![quad("/Good", 2), quad("/Broken", 2), quad("/AlsoGood", 2)],
        );
        // One weight short: the row count no longer matches the influence list.
        scene.meshes[1].skin.joint_weights.pop();

        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.meshes_skipped, 1);
        assert_eq!(report.meshes_uploaded, 2);
        assert!(report.diagnostics[0].contains("malformed skin weights"));
        assert!(report.diagnostics[0].contains("/Broken"));
        assert_eq!(renderer.mesh_count(), 2);
        assert_eq!(
            renderer.graph().passes.len(),
            3,
            "clear + the two healthy meshes"
        );
        renderer.graph().validate(&resources).unwrap();

        let evaluation = Evaluation {
            skeletons: vec![scene.evaluate(0, 0.0)],
            weights: vec![Vec::new()],
            time: 0.0,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();
    }

    /// A scene of one quad whose blend shape lifts two of its four points, and
    /// a clip with one channel that goes from 0 at time 0 to 1 at time 1.
    fn faced_scene() -> (CharacterScene, [f32; 3]) {
        let mut mesh = quad("/Quad", 2);
        mesh.blend_shapes = vec![agent_usd::BlendShapeDef {
            channel: "face:lift".to_owned(),
            point_indices: vec![0, 1],
            offsets: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        }];
        let mut scene = scene_with(vec![skeleton("/Skeleton")], vec![mesh]);
        scene.clips.push(ClipDef {
            path: "/Skeleton/Anim".into(),
            joints: Vec::new(),
            tracks: Vec::new(),
            channels: vec!["face:lift".to_owned()],
            channel_weights: vec![Keys {
                times: vec![0.0, 1.0],
                values: vec![0.0, 1.0],
            }],
            stage_range: None,
        });
        scene.clip_maps[0] = Some(ClipJointMap {
            clip: 0,
            joints: vec![None; 2],
        });
        (scene, [0.0, 0.0, 0.0])
    }

    fn buffer_bytes(resources: &Resources, id: BufferId) -> &[u8] {
        let (_, buffer) = resources
            .buffers()
            .find(|(candidate, _)| *candidate == id)
            .expect("the buffer is registered");
        &buffer.bytes
    }

    fn read_u32(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn read_f32(bytes: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    /// The base positions of a drawn mesh's vertices, read out of its vertex
    /// buffer. A blendshape never rewrites these.
    fn vertex_positions_of(
        resources: &Resources,
        renderer: &SkinRenderer,
        source: usize,
        vertices: usize,
    ) -> Vec<[f32; 3]> {
        let slot = renderer
            .meshes
            .iter()
            .find(|slot| slot.source == source)
            .expect("the mesh is drawn");
        let stride = 32 + 32 * (TIERS[slot.tier] / 4) as usize;
        let bytes = buffer_bytes(resources, vertex_buffer_id(slot.source));
        (0..vertices)
            .map(|vertex| {
                let at = vertex * stride;
                [read_f32(bytes, at), read_f32(bytes, at + 4), read_f32(bytes, at + 8)]
            })
            .collect()
    }

    /// Evaluate a mesh's blendshape storage tables the way its vertex shader
    /// does: the weighted sum of the entries, and the normals recomputed from
    /// the morphed triangles.
    fn shader_morph(
        resources: &Resources,
        source: usize,
        weights: &[f32],
    ) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let entries = buffer_bytes(resources, morph_entries_buffer_id(source));
        let vertices = buffer_bytes(resources, morph_vertices_buffer_id(source));
        let incident = buffer_bytes(resources, incident_buffer_id(source));
        let indices = buffer_bytes(resources, index_buffer_id(source));
        let vertex_count = vertices.len() / MORPH_VERTEX_SIZE;
        let position_of = |vertex: usize| -> [f32; 3] {
            let at = vertex * MORPH_VERTEX_SIZE;
            let mut position = [
                read_f32(vertices, at + 16),
                read_f32(vertices, at + 20),
                read_f32(vertices, at + 24),
            ];
            let start = read_u32(vertices, at) as usize;
            let count = read_u32(vertices, at + 4) as usize;
            for index in start..start + count {
                let entry = index * MORPH_ENTRY_SIZE;
                let weight = weights[read_u32(entries, entry + 12) as usize];
                for axis in 0..3 {
                    position[axis] += weight * read_f32(entries, entry + axis * 4);
                }
            }
            position
        };
        let positions: Vec<[f32; 3]> = (0..vertex_count).map(position_of).collect();
        let normals: Vec<[f32; 3]> = (0..vertex_count)
            .map(|vertex| {
                let at = vertex * MORPH_VERTEX_SIZE;
                let start = read_u32(vertices, at + 8) as usize;
                let count = read_u32(vertices, at + 12) as usize;
                let mut sum = [0.0f32; 3];
                for index in start..start + count {
                    let triangle = read_u32(incident, index * 4) as usize * 3;
                    let a = positions[read_u32(indices, triangle * 4) as usize];
                    let b = positions[read_u32(indices, (triangle + 1) * 4) as usize];
                    let c = positions[read_u32(indices, (triangle + 2) * 4) as usize];
                    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    sum[0] += ab[1] * ac[2] - ab[2] * ac[1];
                    sum[1] += ab[2] * ac[0] - ab[0] * ac[2];
                    sum[2] += ab[0] * ac[1] - ab[1] * ac[0];
                }
                let magnitude =
                    (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
                if magnitude > 0.0 {
                    [sum[0] / magnitude, sum[1] / magnitude, sum[2] / magnitude]
                } else {
                    [0.0, 0.0, 1.0]
                }
            })
            .collect();
        (positions, normals)
    }

    #[test]
    fn a_weight_moves_the_points_its_shape_names_and_nothing_else() {
        let (scene, _) = faced_scene();
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (64, 64), &mut resources).unwrap();

        assert_eq!(
            buffer_bytes(&resources, morph_entries_buffer_id(0)).len() / MORPH_ENTRY_SIZE,
            2,
            "one entry per point the shape names"
        );
        let base = vertex_positions_of(&resources, &renderer, 0, 4);
        assert_eq!(base[0], [0.0, 0.0, 0.0]);
        // The vertex buffer stays the base mesh: nothing morphs on the CPU.
        let vertex_revision = resources.buffer(vertex_buffer_id(0)).unwrap().revision;

        let evaluation = |time: f64| Evaluation {
            skeletons: vec![scene.evaluate(0, time)],
            weights: vec![scene.channel_weights(0, time)],
            time,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation(0.5), Mat4::IDENTITY, &mut resources)
            .unwrap();
        assert_eq!(
            resources.buffer(vertex_buffer_id(0)).unwrap().revision,
            vertex_revision,
            "update_pose never rewrites a vertex buffer"
        );
        let weights = scene.channel_weights(0, 0.5);
        let weights_buffer = skeleton_weights_id(0);
        assert_eq!(
            read_f32(buffer_bytes(&resources, weights_buffer), 0),
            0.5,
            "the frame's weights went into the skeleton's weight storage"
        );
        let (half, normals) = shader_morph(&resources, 0, &weights);
        // The two points the shape names rose by half the shape's offset...
        assert_eq!(half[0], [0.0, 0.0, 0.5]);
        assert_eq!(half[1], [1.0, 0.0, 0.5]);
        // ...and the two it does not name are where they were.
        assert_eq!(half[2], [1.0, 1.0, 0.0]);
        assert_eq!(half[3], [0.0, 1.0, 0.0]);
        for normal in normals {
            let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            assert!((length - 1.0).abs() < 1.0e-5, "normal {normal:?} is normalised");
        }

        // The same weights on the next frame rewrite nothing.
        let seen = resources.buffer(weights_buffer).unwrap().revision;
        renderer
            .update_pose(&evaluation(0.5), Mat4::IDENTITY, &mut resources)
            .unwrap();
        assert_eq!(
            resources.buffer(weights_buffer).unwrap().revision,
            seen,
            "the same weights, no write"
        );

        // Weight 0 puts the points back.
        renderer
            .update_pose(&evaluation(0.0), Mat4::IDENTITY, &mut resources)
            .unwrap();
        let (restored, _) = shader_morph(&resources, 0, &scene.channel_weights(0, 0.0));
        assert_eq!(restored, base);
    }

    #[test]
    fn the_human_female_face_moves_and_a_mesh_without_shapes_does_not() {
        let character = open("HumanFemale.walk.usdc");
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer
            .sync(character.scene(), (64, 64), &mut resources)
            .unwrap();

        // The body mesh carries the face; some other mesh carries no shape at
        // all, and gets no blendshape tables.
        let plain = character
            .scene()
            .meshes
            .iter()
            .position(|mesh| mesh.blend_shapes.is_empty())
            .expect("a mesh without blend shapes");
        assert!(
            resources.buffer(morph_entries_buffer_id(plain)).is_err(),
            "a mesh with no blend shapes gets no morph storage"
        );
        let body = character
            .scene()
            .meshes
            .iter()
            .position(|mesh| mesh.path.ends_with("/Body_sbdv"))
            .expect("the body mesh");
        assert!(
            buffer_bytes(&resources, morph_entries_buffer_id(body)).len() / MORPH_ENTRY_SIZE > 0,
            "the body's resolved targets are uploaded as sparse entries"
        );

        let rest_weights = character.scene().channel_weights(0, 0.0);
        let (body_before, _) = shader_morph(&resources, body, &rest_weights);
        let plain_vertex_revision = resources.buffer(vertex_buffer_id(plain)).unwrap().revision;
        let body_vertex_revision = resources.buffer(vertex_buffer_id(body)).unwrap().revision;

        let mut weights = rest_weights.clone();
        let jaw = character.scene().clips[0]
            .channel_index("HumanFemale:Anim:Face:Mouth:JawDrop")
            .expect("the jaw channel");
        weights[jaw] = 1.0;
        let evaluation = Evaluation {
            skeletons: vec![character.scene().evaluate(0, 0.0)],
            weights: vec![weights.clone()],
            time: 0.0,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();

        let (body_after, body_normals) = shader_morph(&resources, body, &weights);
        let moved = body_before
            .iter()
            .zip(&body_after)
            .filter(|(before, after)| {
                before
                    .iter()
                    .zip(after.iter())
                    .any(|(left, right)| (left - right).abs() > 1.0e-6)
            })
            .count();
        assert!(moved > 0, "the jaw weight moves the body mesh");
        assert!(
            moved < body_before.len(),
            "and not every point of it: {moved} of {}",
            body_before.len()
        );
        assert_eq!(body_normals.len(), body_before.len());
        assert_eq!(
            resources.buffer(vertex_buffer_id(plain)).unwrap().revision,
            plain_vertex_revision,
            "a mesh with no blend shapes is never morphed"
        );
        assert_eq!(
            resources.buffer(vertex_buffer_id(body)).unwrap().revision,
            body_vertex_revision,
            "the body's vertices stay in its static buffer"
        );
        // The plain mesh binds the dummy storage, so its material keeps the
        // morph flag off.
        let material = buffer_bytes(&resources, material_buffer_id(plain));
        assert_eq!(read_f32(material, 144), 0.0);
        let body_material = buffer_bytes(&resources, material_buffer_id(body));
        assert_eq!(read_f32(body_material, 144), 1.0);
    }

    #[test]
    fn a_mesh_with_an_out_of_range_joint_is_skipped() {
        let mut scene = scene_with(vec![skeleton("/Skeleton")], vec![quad("/Quad", 2)]);
        scene.meshes[0].skin.joint_indices[0] = 200;
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.meshes_skipped, 1);
        assert!(report.diagnostics[0].contains("names joint 200"));
        assert_eq!(renderer.graph().passes.len(), 1, "the clear pass alone");
        renderer.graph().validate(&resources).unwrap();
    }

    #[test]
    fn a_singular_geom_bind_is_skipped() {
        let mut scene = scene_with(vec![skeleton("/Skeleton")], vec![quad("/Quad", 2)]);
        scene.meshes[0].skin.geom_bind = Mat4::ZERO;
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.meshes_skipped, 1);
        assert!(report.diagnostics[0].contains("singular"));
    }

    #[test]
    fn all_three_tiers_validate() {
        for (tier_slot, tier) in TIERS.iter().enumerate() {
            let scene = scene_with(vec![skeleton("/Skeleton")], vec![quad("/Quad", *tier)]);
            let mut resources = Resources::default();
            let mut renderer = SkinRenderer::new();
            let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
            assert_eq!(report.meshes_uploaded, 1, "tier {tier}");
            assert!(report.diagnostics.is_empty(), "tier {tier}");
            assert_eq!(renderer.meshes[0].tier, tier_slot, "tier {tier}");
            renderer.graph().validate(&resources).unwrap();
            match renderer.graph().passes[1] {
                Pass::Draw(ref draw) => {
                    assert_eq!(draw.pipeline, PIPELINES[tier_slot], "tier {tier}");
                    let spec = resources.pipeline(draw.pipeline).unwrap();
                    let layout = &spec.vertex_buffer_layouts[0];
                    assert_eq!(
                        layout.array_stride,
                        (32 + 32 * (*tier / 4)) as u64,
                        "tier {tier} stride"
                    );
                    assert_eq!(
                        layout.attributes.len(),
                        3 + 2 * (*tier / 4) as usize,
                        "tier {tier} attribute count"
                    );
                }
                _ => panic!("the second pass of tier {tier} must be its draw"),
            }
            let evaluation = Evaluation {
                skeletons: vec![scene.evaluate(0, 0.0)],
                weights: vec![Vec::new()],
                time: 0.0,
                diagnostics: Vec::new(),
            };
            renderer
                .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
                .unwrap();
        }
    }

    #[test]
    fn a_resize_rebuilds_the_depth_target_but_not_the_meshes_it_draws() {
        let (scene, _) = synthetic(1);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        let vertex = vertex_buffer_id(0);
        let before = resources.buffer(vertex).unwrap().version;
        renderer.sync(&scene, (128, 96), &mut resources).unwrap();
        assert_ne!(
            resources.buffer(vertex).unwrap().version,
            before,
            "a sync re-registers the static buffers"
        );
        assert_eq!(renderer.size(), (128, 96));
        assert_eq!(resources.texture(DEPTH).unwrap().width, 128);
        assert_eq!(resources.texture(DEPTH).unwrap().height, 96);
    }

    #[test]
    fn normal_matrix_inverts_non_uniform_scale() {
        let scale = Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0));
        let normal = normal_matrix(scale).expect("invertible");
        // A normal along +X shrinks by the scale factor rather than growing.
        let mapped = normal.transform_vector3(Vec3::X);
        assert!((mapped - Vec3::new(0.5, 0.0, 0.0)).length() < 1.0e-6);
        assert!(normal_matrix(Mat4::ZERO).is_none());
    }

    #[test]
    fn the_material_uniform_carries_the_authored_colour() {
        // An authored `displayColor` wins; a mesh without one keeps the
        // pre-split placeholder.
        let mut mesh = quad("/Quad", 2);
        mesh.material = Some(agent_usd::MaterialHint {
            display_color: Some([0.1, 0.2, 0.3]),
            ..Default::default()
        });
        let bytes = pack_material(&mesh, false, None).unwrap();
        assert_eq!(bytes.len(), MATERIAL_UNIFORM_SIZE);
        let read =
            |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        assert_eq!(read(128), 0.1);
        assert_eq!(read(132), 0.2);
        assert_eq!(read(136), 0.3);
        assert_eq!(read(140), 1.0, "opaque");
        assert_eq!(read(144), 0.0, "no blend shapes");
        assert_eq!(read(148), 0.0, "no texture");
        assert_eq!(read(12 * 4), 0.0, "geom_bind's translation");
        assert_eq!(read(64), 1.0, "the normal matrix's leading term");
        assert_eq!(base_color(&mesh), [0.1, 0.2, 0.3]);
        let morphed = pack_material(&mesh, true, None).unwrap();
        let morph_flag = f32::from_le_bytes(morphed[144..148].try_into().unwrap());
        assert_eq!(morph_flag, 1.0);

        mesh.material = None;
        assert_eq!(base_color(&mesh), FALLBACK_BASE_COLOR);
        mesh.material = Some(agent_usd::MaterialHint {
            display_color: None,
            ..Default::default()
        });
        assert_eq!(base_color(&mesh), FALLBACK_BASE_COLOR);
    }

    fn write_test_png(path: &std::path::Path, pixels: &[u8], width: u32, height: u32) {
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(pixels).unwrap();
        }
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn a_base_colour_texture_is_decoded_shared_and_bound() {
        let directory = std::env::temp_dir().join(format!(
            "agent-animation-render-texture-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("colour.png");
        write_test_png(&path, &[255, 0, 0, 255, 0, 255, 0, 255], 2, 1);

        let mut first = quad("/First", 2);
        first.uvs = Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        first.material = Some(agent_usd::MaterialHint {
            display_color: Some([0.1, 0.2, 0.3]),
            base_color_texture: Some(agent_usd::MaterialTexture {
                path: path.to_string_lossy().into_owned(),
                file: "colour.png".into(),
                scale: [1.0, 1.0, 1.0, 1.0],
                ..Default::default()
            }),
            ..Default::default()
        });
        let mut second = quad("/Second", 2);
        second.uvs = first.uvs.clone();
        second.material = first.material.clone();
        let scene = scene_with(vec![skeleton("/Skeleton")], vec![first, second]);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.meshes_uploaded, 2);
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);

        // The same file is decoded once and both meshes bind it.
        let texture_id = texture_buffer_id(TEXTURE_SLOT_BASE);
        assert_eq!(resources.buffer(texture_id).unwrap().bytes.len(), 8);
        for (index, mesh) in scene.meshes.iter().enumerate() {
            let material = buffer_bytes(&resources, material_buffer_id(index));
            assert_eq!(read_f32(material, 148), 1.0, "mesh {index} has a texture");
            assert_eq!(read_f32(material, 152), 2.0, "mesh {index} width");
            assert_eq!(read_f32(material, 156), 1.0, "mesh {index} height");
            match &renderer.graph().passes[index + 1] {
                Pass::Draw(draw) => {
                    assert_eq!(draw.bind_groups[1].entries[1].buffer, texture_id);
                }
                _ => panic!("expected a draw pass"),
            }
        }
        renderer.graph().validate(&resources).unwrap();
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_missing_texture_falls_back_to_the_flat_colour() {
        let mut mesh = quad("/Quad", 2);
        mesh.uvs = Some(vec![[0.0, 0.0]; 4]);
        mesh.material = Some(agent_usd::MaterialHint {
            display_color: Some([0.1, 0.2, 0.3]),
            base_color_texture: Some(agent_usd::MaterialTexture {
                path: "definitely/missing/texture.png".into(),
                file: "texture.png".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        let scene = scene_with(vec![skeleton("/Skeleton")], vec![mesh]);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.meshes_uploaded, 1);
        assert!(
            report.diagnostics.iter().any(|line| line.contains("could not be read")),
            "{:?}",
            report.diagnostics
        );
        let material = buffer_bytes(&resources, material_buffer_id(0));
        assert_eq!(read_f32(material, 148), 0.0, "texture is off");
        assert!((read_f32(material, 128) - 0.1).abs() < 1.0e-6);
    }

    #[test]
    fn the_example_character_draws_its_own_colours() {
        // The point of the per-mesh material uniform: 89 meshes with different
        // colours, not 89 that share one placeholder.
        let character = open("HumanFemale.walk.usdc");
        let colours: BTreeSet<[u32; 3]> = character
            .scene()
            .meshes
            .iter()
            .map(|mesh| {
                let colour = base_color(mesh);
                [
                    (colour[0] * 1000.0) as u32,
                    (colour[1] * 1000.0) as u32,
                    (colour[2] * 1000.0) as u32,
                ]
            })
            .collect();
        assert!(
            colours.len() > 10,
            "the character has {} distinct mesh colours",
            colours.len()
        );
        assert!(
            !colours.contains(&[
                (FALLBACK_BASE_COLOR[0] * 1000.0) as u32,
                (FALLBACK_BASE_COLOR[1] * 1000.0) as u32,
                (FALLBACK_BASE_COLOR[2] * 1000.0) as u32,
            ]),
            "every mesh authors a colour, so the placeholder must not be used"
        );
    }

    #[test]
    fn every_mesh_draws_and_the_body_uses_the_widest_tier() {
        let character = open("HumanFemale.walk.usdc");
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer
            .sync(character.scene(), (960, 720), &mut resources)
            .unwrap();
        assert_eq!(
            report.meshes_uploaded,
            character.scene().meshes.len(),
            "every imported mesh should draw: {:?}",
            report.diagnostics
        );
        assert_eq!(report.meshes_skipped, 0);
        assert_eq!(renderer.mesh_count(), 89);
        assert_eq!(renderer.graph().passes.len(), 1 + 89);

        let (body_index, body_path, body_tier) = renderer
            .meshes
            .iter()
            .find(|slot| slot.path.to_lowercase().contains("body"))
            .map(|slot| (slot.source, slot.path.clone(), slot.tier))
            .unwrap_or_else(|| {
                let listing: Vec<(usize, &str, u8)> = renderer
                    .meshes
                    .iter()
                    .map(|slot| {
                        (
                            slot.source,
                            slot.path.as_str(),
                            character.scene().meshes[slot.source].skin.influences,
                        )
                    })
                    .collect();
                panic!("no Body mesh; meshes: {listing:?}")
            });
        assert_eq!(
            character.scene().meshes[body_index].skin.influences,
            10,
            "the fixture is the 10-influence body ({body_path})"
        );
        assert_eq!(body_tier, 2, "10 influences round up to the 16 tier");
        let body_vertex_buffer = vertex_buffer_id(body_index);
        let draw = renderer
            .graph()
            .passes
            .iter()
            .find_map(|pass| match pass {
                Pass::Draw(draw) if draw.vertex_buffers[0].buffer == body_vertex_buffer => {
                    Some(draw)
                }
                _ => None,
            })
            .expect("the body's draw is in the graph");
        assert_eq!(draw.pipeline, PIPELINES[2]);
        // The widest tier's layout is what the body's vertices were packed for.
        let layout = &resources
            .pipeline(draw.pipeline)
            .unwrap()
            .vertex_buffer_layouts[0];
        assert_eq!(layout.array_stride, 160);
        assert_eq!(
            resources.buffer(body_vertex_buffer).unwrap().bytes.len(),
            character.scene().meshes[body_index].positions.len() * 160
        );

        // Every tier the scene needs is declared by some pipeline in the graph.
        let tiers: BTreeSet<usize> = renderer.meshes.iter().map(|slot| slot.tier).collect();
        for tier in &tiers {
            assert!(
                renderer.graph().passes.iter().any(
                    |pass| matches!(pass, Pass::Draw(draw) if draw.pipeline == PIPELINES[*tier])
                )
            );
        }
        renderer.graph().validate(&resources).unwrap();
    }

    #[test]
    fn a_whole_frame_of_the_example_character_rewrites_no_static_buffer() {
        let character = open("HumanFemale.walk.usdc");
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer
            .sync(character.scene(), (960, 720), &mut resources)
            .unwrap();
        let before = snapshot(&resources);

        for time in [0.0, 1.0 / 24.0, 2.0 / 24.0] {
            let evaluation = character.scene().evaluate(0, time);
            let evaluation = Evaluation {
                skeletons: vec![evaluation],
                weights: vec![character.scene().channel_weights(0, time)],
                time,
                diagnostics: Vec::new(),
            };
            renderer
                .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
                .unwrap();
        }

        let after = snapshot(&resources);
        assert_eq!(before.len(), after.len(), "no buffer appeared or vanished");
        let dynamic: BTreeSet<BufferId> = [skeleton_uniform_id(0), skeleton_weights_id(0)]
            .into_iter()
            .collect();
        for (id, (version, revision)) in &before {
            assert_eq!(after[id].0, *version, "three poses, not one buffer replaced");
            if after[id].1 != *revision {
                assert!(
                    dynamic.contains(id),
                    "static buffer {id:?} was rewritten by a pose update"
                );
            }
        }
    }

    #[test]
    fn too_many_joints_skips_only_that_skeleton() {
        let mut big = skeleton("/TooMany");
        big.joints = (0..=MAX_JOINTS).map(|index| format!("j{index}")).collect();
        big.parents = vec![-1; MAX_JOINTS + 1];
        big.bind = vec![Mat4::IDENTITY; MAX_JOINTS + 1];
        big.rest_local = vec![Mat4::IDENTITY; MAX_JOINTS + 1];
        let scene = scene_with(vec![skeleton("/Skeleton"), big], vec![quad("/Quad", 2)]);
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        let report = renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        assert_eq!(report.skeletons, 1, "only the healthy skeleton is usable");
        assert_eq!(report.meshes_uploaded, 1, "the quad still draws");
        assert!(
            report
                .diagnostics
                .iter()
                .any(|line| line.contains("more joints than"))
        );
    }

    #[test]
    fn the_generated_pipeline_compiles_and_renders_a_gpu_morph() {
        let (scene, _) = faced_scene();
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (32, 32), &mut resources).unwrap();
        let Ok(mut gpu) = pollster::block_on(agent_renderer::WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let view_projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 10.0)
            * Mat4::look_at_rh(
                Vec3::new(0.5, 0.5, 2.0),
                Vec3::new(0.5, 0.5, 0.0),
                Vec3::Y,
            );
        let evaluation = |time: f64| Evaluation {
            skeletons: vec![scene.evaluate(0, time)],
            weights: vec![scene.channel_weights(0, time)],
            time,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation(0.0), view_projection, &mut resources)
            .unwrap();
        let rest = gpu
            .render_png(renderer.graph(), &resources, 32, 32)
            .expect("the generated pipeline compiles and draws the rest pose");
        renderer
            .update_pose(&evaluation(0.5), view_projection, &mut resources)
            .unwrap();
        let morphed = gpu
            .render_png(renderer.graph(), &resources, 32, 32)
            .expect("the morph shader draws the lifted quad");
        assert_ne!(
            rest, morphed,
            "the weight changed what the vertex shader drew"
        );
    }
}
