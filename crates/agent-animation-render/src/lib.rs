//! GPU linear-blend skinning for `agent-renderer`.
//!
//! The work is split the way a frame is:
//!
//! * [`SkinRenderer::sync`] runs when the *structure* changes — the first
//!   frame, a resize, a new mesh set. It uploads everything static (per-mesh
//!   vertex and index buffers, per-mesh material uniforms), allocates one
//!   uniform per skeleton, and rebuilds the graph. A mesh whose data cannot be
//!   used is left out with a diagnostic instead of failing the whole frame.
//! * [`SkinRenderer::update_pose`] runs every frame. It packs one uniform per
//!   skeleton and hands it to [`Resources::write_buffer`], so no GPU buffer is
//!   rebuilt, no bind group goes stale, and no static byte is touched again.
//!   A mesh whose blend shape weights moved also has its vertices rewritten
//!   here: the shapes are summed on the CPU into the points (the bindings are
//!   uniform buffers, and the character's targets are 6 MB), and the normals
//!   are recomputed from the morphed triangles.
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
    BindGroupBinding, BindGroupLayoutEntry, BindGroupLayoutSpec, BlendMode, BufferId, BufferUsage,
    ColorAttachment, CompareFunction, DepthAttachment, DepthState, DrawPass, Graph, IndexBinding,
    IndexFormat, LoadOp, Pass, PipelineId, PipelineSpec, PrimitiveTopology, RenderError, Resources,
    ShaderStages, Target, TextureFormat, TextureId, TextureUsage, UniformBinding, VertexAttribute,
    VertexBufferBinding, VertexBufferLayoutSpec, VertexFormat, VertexStepMode,
};
use agent_usd::{CharacterScene, Interpolation, MAX_JOINTS, MeshDef, SkeletonPose, SkinningMethod};
use glam::{Mat4, Vec3};
use thiserror::Error;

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
/// `geom_bind` + `geom_normal` + `base_color`: everything that never changes for
/// a mesh. This is `struct Material` in the shaders.
const MATERIAL_UNIFORM_SIZE: usize = 64 + 64 + 16;

/// Buffer ids are handed out from fixed slots so that a mesh's buffers keep
/// their identity across frames: slot `i` belongs to `scene.meshes[i]`.
const MESH_SLOT_BASE: u32 = 16;
/// Each mesh occupies a vertex, an index and a material slot, in that order.
const MESH_SLOT_STRIDE: u32 = 3;
/// The first id reserved for per-skeleton uniforms, above every mesh slot.
const SKELETON_SLOT_BASE: u32 = 1 << 15;
/// How many meshes the fixed slots hold before they would reach the skeleton
/// slots.
const MAX_MESHES: usize = ((SKELETON_SLOT_BASE - MESH_SLOT_BASE) / MESH_SLOT_STRIDE) as usize;
/// How many skeletons the fixed slots hold inside the namespace.
const MAX_SKELETONS: usize = (u16::MAX as usize) - SKELETON_SLOT_BASE as usize + 1;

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

/// A mesh that made it into the graph.
#[derive(Clone, Debug)]
struct MeshSlot {
    /// Index into [`CharacterScene::meshes`].
    source: usize,
    path: String,
    /// Index into [`TIERS`].
    tier: usize,
    /// Where the mesh's vertex buffer lives: what a morph rewrites.
    vertex_buffer: BufferId,
    /// The vertex bytes as last written.
    packed: Vec<u8>,
    /// The mesh's blend shapes, where it has any.
    morph: Option<Morph>,
}

/// One blend shape target as the renderer applies it: the channel in its
/// clip's channel list, and the points it moves by how much.
#[derive(Clone, Debug)]
struct MorphTarget {
    channel: usize,
    points: Vec<u32>,
    offsets: Vec<[f32; 3]>,
}

/// A mesh's blend shapes, summed on the CPU into the mesh's own vertices.
///
/// The renderer binds uniform buffers only, and a uniform cannot hold 515,298
/// displacements (or the 6 MB they take). A fixed-size per-vertex list is no
/// better: the body's worst point is moved by 64 channels, and 64 channels at
/// 16 bytes is a kilobyte of vertex format for every one of its 32,890 points.
/// So the sum is done here — over the channels whose weight is not zero, and
/// only when the weights moved — and the packed vertices are rewritten through
/// one [`Resources::write_buffer`] per mesh that changed.
#[derive(Clone, Debug)]
struct Morph {
    /// The skeleton whose clip's weights drive the shapes.
    skeleton: usize,
    targets: Vec<MorphTarget>,
    /// The mesh's points as imported.
    base: Vec<[f32; 3]>,
    /// Where the points are once the shapes are summed.
    morphed: Vec<[f32; 3]>,
    /// The triangles, to recompute the normals from the morphed points: the
    /// asset authors no `normalOffsets`, so a morphed normal is not known and
    /// is taken from the morphed surface.
    indices: Vec<u32>,
    /// The normals the last morph computed.
    normals: Vec<[f32; 3]>,
    /// Bytes per vertex in the packed buffer: position first, then normal.
    stride: usize,
    /// The weights the packed vertices were last morphed with.
    applied: Vec<f32>,
}

impl Morph {
    /// Sum the shapes the weights turn on into the mesh's points, recompute
    /// its normals and write both into the packed vertices.
    fn apply(&mut self, weights: &[f32], packed: &mut [u8]) {
        self.morphed.copy_from_slice(&self.base);
        for target in &self.targets {
            let Some(weight) = weights.get(target.channel).copied() else {
                continue;
            };
            if weight == 0.0 {
                continue;
            }
            for (point, offset) in target.points.iter().zip(&target.offsets) {
                let point = &mut self.morphed[*point as usize];
                point[0] += weight * offset[0];
                point[1] += weight * offset[1];
                point[2] += weight * offset[2];
            }
        }
        normals_of(&self.morphed, &self.indices, &mut self.normals);
        for (vertex, (position, normal)) in self.morphed.iter().zip(&self.normals).enumerate() {
            let at = vertex * self.stride;
            if at + 24 > packed.len() {
                break;
            }
            put_vec3(packed, at, *position);
            put_vec3(packed, at + 12, *normal);
        }
        self.applied.clear();
        self.applied.extend_from_slice(weights);
    }
}

/// The normal of every point, from the triangles: the area-weighted sum of the
/// triangles' face normals, normalised — what the importer computes for a mesh
/// that authors none.
fn normals_of(positions: &[[f32; 3]], indices: &[u32], normals: &mut Vec<[f32; 3]>) {
    normals.clear();
    normals.resize(positions.len(), [0.0; 3]);
    for triangle in indices.chunks_exact(3) {
        let [a, b, c] = [
            triangle[0] as usize,
            triangle[1] as usize,
            triangle[2] as usize,
        ];
        if a >= positions.len() || b >= positions.len() || c >= positions.len() {
            continue;
        }
        let edge = |from: usize, to: usize| {
            [
                positions[to][0] - positions[from][0],
                positions[to][1] - positions[from][1],
                positions[to][2] - positions[from][2],
            ]
        };
        let ab = edge(a, b);
        let ac = edge(a, c);
        let normal = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for vertex in [a, b, c] {
            for axis in 0..3 {
                normals[vertex][axis] += normal[axis];
            }
        }
    }
    for normal in normals.iter_mut() {
        let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        if length > 0.0 {
            for axis in 0..3 {
                normal[axis] /= length;
            }
        } else {
            *normal = [0.0, 0.0, 1.0];
        }
    }
}

fn put_vec3(bytes: &mut [u8], at: usize, value: [f32; 3]) {
    for (index, number) in value.iter().enumerate() {
        bytes[at + index * 4..at + index * 4 + 4].copy_from_slice(&number.to_le_bytes());
    }
}

/// The uniform one skeleton's pose is written into.
#[derive(Clone, Copy, Debug)]
struct SkeletonSlot {
    uniform: BufferId,
    joints: usize,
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
    /// changes. Per-mesh buffers and material uniforms are registered with
    /// [`Resources::insert_buffer`]; skeleton uniforms are allocated here and
    /// only ever rewritten afterwards, so a subsequent
    /// [`SkinRenderer::update_pose`] never changes a buffer's identity.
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

        let mut skeletons = 0;
        for (index, skeleton) in scene.skeletons.iter().enumerate() {
            self.skeleton_paths.push(skeleton.path.clone());
            if skeleton.joints.len() > MAX_JOINTS || index >= MAX_SKELETONS {
                self.diagnose(SkinRenderError::TooManyJoints(skeleton.path.clone()).to_string());
                self.skeletons.push(None);
                continue;
            }
            let uniform = skeleton_uniform_id(index);
            resources.insert_buffer(uniform, initial_skeleton_uniform(), BufferUsage::UNIFORM);
            self.skeletons.push(Some(SkeletonSlot {
                uniform,
                joints: skeleton.joints.len(),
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
            match build_mesh(index, mesh, &self.skeletons, channels, resources) {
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

    /// Write this frame's pose into every skeleton uniform, and the frame's
    /// blend shape weights into the vertices of every mesh they move.
    ///
    /// One [`Resources::write_buffer`] per skeleton, and one per mesh whose
    /// weights moved since the last frame; no buffer replaced, no bind group
    /// invalidated. The graph and every buffer's identity stay exactly as
    /// [`SkinRenderer::sync`] left them.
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
            let Some(slot) = self.skeletons[index] else {
                continue;
            };
            let Some(pose) = evaluation.skeletons.get(index) else {
                return Err(SkinRenderError::MissingPose(
                    self.skeleton_paths.get(index).cloned().unwrap_or_default(),
                    index,
                ));
            };
            if pose.skinning.len() != slot.joints {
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
            resources.write_buffer(slot.uniform, &self.pose_bytes)?;
        }
        // Blend shapes: a mesh whose weights are what it was last morphed with
        // is left alone.
        for slot in &mut self.meshes {
            let Some(morph) = slot.morph.as_mut() else {
                continue;
            };
            let weights = evaluation
                .weights
                .get(morph.skeleton)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            if weights == morph.applied.as_slice() {
                continue;
            }
            morph.apply(weights, &mut slot.packed);
            resources.write_buffer(slot.vertex_buffer, &slot.packed)?;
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

fn skeleton_uniform_id(index: usize) -> BufferId {
    BufferId::new((NAMESPACE << 16) | (SKELETON_SLOT_BASE + index as u32))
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
        .copied()
        .flatten()
        .ok_or_else(|| SkinRenderError::MissingSkeleton(mesh.path.clone(), skeleton))?;

    let tier = tier_index(mesh.skin.influences);
    let vertices = pack_vertices(mesh, TIERS[tier], slot.joints)?;
    let stride = 24 + 32 * (TIERS[tier] / 4) as usize;
    let morph = build_morph(mesh, channels, skeleton, stride);

    let mut indices = Vec::with_capacity(mesh.indices.len() * 4);
    for index in &mesh.indices {
        indices.extend_from_slice(&index.to_le_bytes());
    }

    let vertex_buffer = vertex_buffer_id(mesh_index);
    let index_buffer = index_buffer_id(mesh_index);
    let material_buffer = material_buffer_id(mesh_index);
    resources.insert_buffer(vertex_buffer, vertices.clone(), BufferUsage::VERTEX);
    resources.insert_buffer(index_buffer, indices, BufferUsage::INDEX);
    resources.insert_buffer(material_buffer, pack_material(mesh)?, BufferUsage::UNIFORM);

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
                entries: vec![UniformBinding {
                    binding: 0,
                    buffer: slot.uniform,
                    offset: 0,
                    size: None,
                }],
            },
            BindGroupBinding {
                entries: vec![UniformBinding {
                    binding: 0,
                    buffer: material_buffer,
                    offset: 0,
                    size: None,
                }],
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
            vertex_buffer,
            packed: vertices,
            morph,
        },
    ))
}

/// A mesh's blend shapes, resolved to channel indices of its clip: what
/// [`Morph::apply`] reads. `None` for a mesh with no target it can drive.
fn build_morph(
    mesh: &MeshDef,
    channels: &[String],
    skeleton: usize,
    stride: usize,
) -> Option<Morph> {
    let targets = mesh
        .blend_shapes
        .iter()
        .filter_map(|shape| {
            let channel = channels.iter().position(|name| name == &shape.channel)?;
            Some(MorphTarget {
                channel,
                points: shape.point_indices.clone(),
                offsets: shape.offsets.clone(),
            })
        })
        .collect::<Vec<_>>();
    if targets.is_empty() {
        return None;
    }
    let base = mesh.positions.clone();
    let normals = mesh
        .normals
        .clone()
        .unwrap_or_else(|| vec![[0.0, 0.0, 1.0]; base.len()]);
    Some(Morph {
        skeleton,
        targets,
        morphed: base.clone(),
        base,
        indices: mesh.indices.clone(),
        normals,
        stride,
        applied: Vec::new(),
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
    let mut bytes = Vec::with_capacity(vertex_count * (24 + 32 * groups));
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

/// Pack one mesh's static material uniform: `geom_bind`, its normal matrix, and
/// the base colour.
fn pack_material(mesh: &MeshDef) -> Result<Vec<u8>, SkinRenderError> {
    let geom_normal = normal_matrix(mesh.skin.geom_bind).ok_or_else(|| {
        SkinRenderError::SingularMatrix(format!("{}'s geomBindTransform", mesh.path))
    })?;
    let color = base_color(mesh);
    let mut bytes = vec![0u8; MATERIAL_UNIFORM_SIZE];
    let mut offset = write_matrix(&mut bytes, 0, mesh.skin.geom_bind);
    offset = write_matrix(&mut bytes, offset, geom_normal);
    write_vec4(&mut bytes, offset, [color[0], color[1], color[2], 1.0]);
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

/// The base colour a mesh is drawn with: its authored `primvars:displayColor`
/// where there is one, the pre-split placeholder otherwise.
///
/// Every mesh of the example character authors a colour (skin, hair, shirt,
/// skirt, shoes differ), which is the "materials may differ" case the per-mesh
/// material uniform exists for. Anything richer than a flat colour —
/// `UsdPreviewSurface`, textures, an external material library — is still open
/// (DESIGN §11.5); this function is the only place that decides.
fn base_color(mesh: &MeshDef) -> [f32; 3] {
    mesh.material
        .as_ref()
        .and_then(|material| material.display_color)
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
    let stride = 24 + 32 * groups;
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
    ];
    for group in 0..groups {
        attributes.push(VertexAttribute {
            location: 2 + group as u32,
            format: VertexFormat::Float32x4,
            offset: (24 + 16 * group) as u64,
        });
    }
    for group in 0..groups {
        attributes.push(VertexAttribute {
            location: (2 + groups + group) as u32,
            format: VertexFormat::Float32x4,
            offset: (24 + 16 * groups + 16 * group) as u64,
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
        // Group 0 is the per-skeleton uniform (dynamic), group 1 the per-mesh
        // material (static): one pose write serves every mesh of a skeleton.
        bind_group_layouts: vec![
            BindGroupLayoutSpec {
                entries: vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX_FRAGMENT,
                    min_binding_size: Some(SKELETON_UNIFORM_SIZE as u64),
                }],
            },
            BindGroupLayoutSpec {
                entries: vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX_FRAGMENT,
                    min_binding_size: Some(MATERIAL_UNIFORM_SIZE as u64),
                }],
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
            2 + group,
            group
        ));
    }
    for group in 0..groups {
        inputs.push_str(&format!(
            "    @location({}) weights{}: vec4<f32>,\n",
            2 + groups + group,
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
};

@group(0) @binding(0) var<uniform> skel: Skeleton;
@group(1) @binding(0) var<uniform> mat: Material;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
/* joint inputs */};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
};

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
    let skel_position = (mat.geom_bind * vec4<f32>(input.position, 1.0)).xyz;
    let skel_normal = (mat.geom_normal * vec4<f32>(input.normal, 0.0)).xyz;
    var position = vec3<f32>(0.0);
    var normal = vec3<f32>(0.0);
/* accumulate */    var output: VertexOutput;
    output.position = skel.view_proj * vec4<f32>(position, 1.0);
    output.normal = normalize(normal);
    output.color = mat.base_color.rgb;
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

// Group 1 is the per-mesh material, which this stage does not read: the vertex
// stage has already applied it. The binding is declared there, and the layout
// is shared by both stages, so nothing is missing here.

@group(0) @binding(0) var<uniform> skel: Skeleton;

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
};

@fragment
fn fragment_main(input: FragmentInput) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    let key = skel.key.xyz;
    let eye = skel.eye.xyz;
    let facing = max(dot(normal, eye), 0.0);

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
    let lit = input.color * radiance;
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
        // `geom_bind` + `geom_normal` + `base_color`.
        assert_eq!(MATERIAL_UNIFORM_SIZE, 144);
    }

    #[test]
    fn fixed_slots_do_not_overlap() {
        assert!(MAX_MESHES > 89, "the example character must fit");
        let last_mesh = (NAMESPACE << 16) | (mesh_slot(MAX_MESHES - 1) + 2);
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
        assert_eq!(24 + 32 * 1, 56);
        assert_eq!(24 + 32 * 2, 88);
        assert_eq!(24 + 32 * 4, 152);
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
            assert!(!fragment.contains("@group(1)"), "tier {tier}");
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

    /// The positions of a drawn mesh's vertices, read back out of its vertex
    /// buffer — what the morph wrote.
    fn positions_of(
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
        let stride = 24 + 32 * (TIERS[slot.tier] / 4) as usize;
        let bytes = &resources
            .buffers()
            .find(|(id, _)| *id == slot.vertex_buffer)
            .expect("the mesh's vertex buffer")
            .1
            .bytes;
        (0..vertices)
            .map(|vertex| {
                let at = vertex * stride;
                let read = |offset: usize| {
                    f32::from_le_bytes(bytes[at + offset..at + offset + 4].try_into().unwrap())
                };
                [read(0), read(4), read(8)]
            })
            .collect()
    }

    #[test]
    fn a_weight_moves_the_points_its_shape_names_and_nothing_else() {
        let (scene, _) = faced_scene();
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer.sync(&scene, (64, 64), &mut resources).unwrap();
        let before = positions_of(&resources, &renderer, 0, 4);
        assert_eq!(before[0], [0.0, 0.0, 0.0]);

        let evaluation = |time: f64| Evaluation {
            skeletons: vec![scene.evaluate(0, time)],
            weights: vec![scene.channel_weights(0, time)],
            time,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation(0.5), Mat4::IDENTITY, &mut resources)
            .unwrap();
        let half = positions_of(&resources, &renderer, 0, 4);
        // The two points the shape names rose by half the shape's offset...
        assert_eq!(half[0], [0.0, 0.0, 0.5]);
        assert_eq!(half[1], [1.0, 0.0, 0.5]);
        // ...and the two it does not name are where they were.
        assert_eq!(half[2], [1.0, 1.0, 0.0]);
        assert_eq!(half[3], [0.0, 1.0, 0.0]);

        // The same weights on the next frame rewrite nothing.
        let revision = |resources: &Resources| {
            resources
                .buffers()
                .find(|(id, _)| *id == vertex_buffer_id(0))
                .unwrap()
                .1
                .revision
        };
        let seen = revision(&resources);
        renderer
            .update_pose(&evaluation(0.5), Mat4::IDENTITY, &mut resources)
            .unwrap();
        assert_eq!(revision(&resources), seen, "the same weights, no write");

        // Weight 0 puts the points back.
        renderer
            .update_pose(&evaluation(0.0), Mat4::IDENTITY, &mut resources)
            .unwrap();
        assert_eq!(positions_of(&resources, &renderer, 0, 4), before);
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
        // all, and must not be rewritten whatever the weights say.
        let plain = character
            .scene()
            .meshes
            .iter()
            .position(|mesh| mesh.blend_shapes.is_empty())
            .expect("a mesh without blend shapes");
        let plain_before = positions_of(&resources, &renderer, plain, character.scene().meshes[plain].positions.len());
        let body = character
            .scene()
            .meshes
            .iter()
            .position(|mesh| mesh.path.ends_with("/Body_sbdv"))
            .expect("the body mesh");
        let body_before = positions_of(&resources, &renderer, body, character.scene().meshes[body].positions.len());

        let mut weights = character.scene().channel_weights(0, 0.0);
        let jaw = character.scene().clips[0]
            .channel_index("HumanFemale:Anim:Face:Mouth:JawDrop")
            .expect("the jaw channel");
        weights[jaw] = 1.0;
        let evaluation = Evaluation {
            skeletons: vec![character.scene().evaluate(0, 0.0)],
            weights: vec![weights],
            time: 0.0,
            diagnostics: Vec::new(),
        };
        renderer
            .update_pose(&evaluation, Mat4::IDENTITY, &mut resources)
            .unwrap();

        let body_after = positions_of(&resources, &renderer, body, character.scene().meshes[body].positions.len());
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
        assert_eq!(
            positions_of(&resources, &renderer, plain, character.scene().meshes[plain].positions.len()),
            plain_before,
            "a mesh with no blend shapes is never morphed"
        );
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
                        (24 + 32 * (*tier / 4)) as u64,
                        "tier {tier} stride"
                    );
                    assert_eq!(
                        layout.attributes.len(),
                        2 + 2 * (*tier / 4) as usize,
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
        });
        let bytes = pack_material(&mesh).unwrap();
        assert_eq!(bytes.len(), MATERIAL_UNIFORM_SIZE);
        let read =
            |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        assert_eq!(read(MATERIAL_UNIFORM_SIZE - 16), 0.1);
        assert_eq!(read(MATERIAL_UNIFORM_SIZE - 12), 0.2);
        assert_eq!(read(MATERIAL_UNIFORM_SIZE - 8), 0.3);
        assert_eq!(read(MATERIAL_UNIFORM_SIZE - 4), 1.0, "opaque");
        assert_eq!(read(12 * 4), 0.0, "geom_bind's translation");
        assert_eq!(read(64), 1.0, "the normal matrix's leading term");
        assert_eq!(base_color(&mesh), [0.1, 0.2, 0.3]);

        mesh.material = None;
        assert_eq!(base_color(&mesh), FALLBACK_BASE_COLOR);
        mesh.material = Some(agent_usd::MaterialHint {
            display_color: None,
        });
        assert_eq!(base_color(&mesh), FALLBACK_BASE_COLOR);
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
        assert_eq!(layout.array_stride, 152);
        assert_eq!(
            resources.buffer(body_vertex_buffer).unwrap().bytes.len(),
            character.scene().meshes[body_index].positions.len() * 152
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
    fn a_whole_frame_of_the_example_character_writes_only_poses() {
        let character = open("HumanFemale.walk.usdc");
        let mut resources = Resources::default();
        let mut renderer = SkinRenderer::new();
        renderer
            .sync(character.scene(), (960, 720), &mut resources)
            .unwrap();
        let versions: BTreeMap<BufferId, u64> = resources
            .buffers()
            .map(|(id, buffer)| (id, buffer.version))
            .collect();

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

        let after: BTreeMap<BufferId, u64> = resources
            .buffers()
            .map(|(id, buffer)| (id, buffer.version))
            .collect();
        assert_eq!(versions, after, "three poses, not one buffer replaced");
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
}
